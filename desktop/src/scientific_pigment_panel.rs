//! Explicit local pigment-mixture reference. The coefficient samples are
//! either authored virtual inputs or user-declared measured K/S in mm^-1.
//! Physical pigment identity is not inferred from RGB, a Munsell chip, or
//! a single reflectance. The sole optional painting action returns an
//! in-gamut sRGB preview to the ordinary native color owner. Separately,
//! the four exact sources can prepare an immutable spectral palette for
//! an explicit fresh material-owner operation; this panel never binds it.

use crate::colours::munsell_picker::{
    NumericRefusal, SetupRefusal, numeric_field_with_limit_width, setup_field_with_width, setup_value_refusal,
};
use egui::{Color32, ComboBox, Rect, Sense, Stroke, TextEdit, Ui, pos2, vec2};
use menrva_core::{
    munsell::{
        measurement::{Backing as MeasuredBacking, Geometry, Method, Origin as MeasureOrigin, Uv},
        spectral::{Illuminant, Observer, Official, Reflectance, read_file},
    },
    pigment_mixture::{self as mix, DisplayReference, FilmResult, Mixture, Origin, Portion, Protocol, Spectrum, Units},
    spectral_palette::{self as palette, Palette, Slot},
    tr,
};
use std::sync::Arc;

mod backing_layers;
mod coherent_film;
mod concentration_basis;
mod conditioning;
mod fluorescence;
mod fluorescence_lifetime;
mod hiding_contrast;

const SLOTS: usize = 4;
const PALETTE_DEPTH_BYTES: usize = 32;
const PALETTE_DEPTH_OWNER: &str = "pigment palette depth number"; // i18n: literal — stable widget identity.
const GROUND_SETUP_OWNER: &str = "pigment backing setup id"; // i18n: literal — stable widget identity.
#[derive(Clone, Copy, PartialEq, Eq)]
enum StagedIme {
    Preedit,
    Cancel,
    Commit,
}
/// Native IME preedit may temporarily change its TextBuffer. It is not
/// an admitted numeric scale or setup declaration until the complete
/// commit. Preserve the preceding text and native selection/undo state.
struct EditComposition<R> {
    original: String,
    refusal: Option<R>,
    state: egui::text_edit::TextEditState,
    undo: egui::util::undoer::Undoer<(egui::text::CCursorRange, String)>,
}
impl<R: Copy> EditComposition<R> {
    fn capture(ctx: &egui::Context, id: egui::Id, text: &str, refusal: Option<R>) -> Self {
        let state = TextEdit::load_state(ctx, id).unwrap_or_default();
        let undo = state.undoer();
        Self { original: text.to_owned(), refusal, state, undo }
    }
    fn restore(self, ctx: &egui::Context, id: egui::Id, text: &mut String) {
        *text = self.original;
        let mut state = self.state;
        state.set_undoer(self.undo);
        TextEdit::store_state(ctx, id, state);
        ctx.request_repaint();
    }
}

struct StagedFieldEdit {
    response: egui::Response,
    committed: bool,
    interrupted: bool,
}

/// The setup and optical-depth fields share the same whole-composition
/// custody. A valid-looking preedit is never preparation or confirmation.
fn complete_staged_field<R: Copy>(
    ui: &mut Ui,
    name: &str,
    owner: &str,
    value: &mut String,
    refusal: &mut Option<R>,
    composing: &mut Option<EditComposition<R>>,
    draw: impl FnOnce(&mut Ui, &str, &mut String, &mut Option<R>, &str) -> egui::Response,
) -> StagedFieldEdit {
    let id = ui.make_persistent_id((owner, name));
    let focused = ui.memory(|m| m.has_focus(id));
    let (has_preedit, terminal) = ui.input(|i| {
        let mut preedit = false;
        let mut terminal = None;
        for event in &i.events {
            match event {
                egui::Event::Ime(egui::ImeEvent::Preedit { text, .. }) => {
                    if text.is_empty() {
                        terminal = Some(StagedIme::Cancel);
                    } else if text != "\n" && text != "\r" {
                        preedit = true;
                        terminal = Some(StagedIme::Preedit);
                    }
                }
                egui::Event::Ime(egui::ImeEvent::Commit(text)) if text != "\n" && text != "\r" => {
                    // Pinned egui also treats an empty Commit as a
                    // platform spelling of composition cancellation.
                    terminal = Some(if text.is_empty() { StagedIme::Cancel } else { StagedIme::Commit });
                }
                _ => {}
            }
        }
        (preedit, terminal)
    });
    let snapshot =
        (has_preedit && composing.is_none()).then(|| EditComposition::capture(ui.ctx(), id, value, *refusal));
    let response = draw(ui, name, value, refusal, owner);
    let targeted = focused || (response.has_focus() && response.changed());
    if targeted && composing.is_none() {
        *composing = snapshot;
    }
    let interrupted = refusal.is_some() || composing.is_some();
    let mut committed = false;
    if refusal.is_some() {
        if let Some(composition) = composing.take() {
            // The complete-edit buffer refused the offer; discard any
            // preceding successful preedit as well.
            composition.restore(ui.ctx(), id, value);
        }
    } else if composing.is_some() {
        if targeted && terminal == Some(StagedIme::Commit) {
            *composing = None;
            committed = true;
        } else if ((targeted && terminal == Some(StagedIme::Cancel)) || !response.has_focus())
            && let Some(composition) = composing.take()
        {
            *refusal = composition.refusal;
            composition.restore(ui.ctx(), id, value);
        }
    } else {
        committed = response.changed();
    }
    StagedFieldEdit { response, committed, interrupted }
}

const MODEL_MEDIUM: &str = "Authored virtual common medium (fixed state)";
const MODEL_METHOD: &str = "Same synthetic coefficient-volume basis";
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum GroundMode {
    #[default]
    Ideal,
    Imported,
}

/// Frozen import provenance, aligned with the evaluated positive-volume
/// constituents, not reconstructed from a later draft or numeric equality.
#[derive(Clone, Debug, PartialEq, Eq)]
struct EvaluatedSource {
    slot: usize,
    kind: EvaluatedSourceKind,
}
#[derive(Clone, Debug, PartialEq, Eq)]
enum EvaluatedSourceKind {
    Csv { bytes: usize, sha256: String },
    VirtualSnapshotV1 { profile: u8 },
}
impl EvaluatedSource {
    fn capture(slot: usize, source: &Slot) -> Result<Self, String> {
        let kind = match source.source() {
            palette::SlotSource::Csv(bytes) => EvaluatedSourceKind::Csv {
                bytes: bytes.len(),
                // Reuse the finite-backing worksheet's exact original
                // admitted-byte hash; never hash reserialized coefficients.
                sha256: mix::backing_layers::csv_source_sha256(source)
                    .ok_or_else(|| tr("Admitted coefficient source identity unavailable.").to_owned())?,
            },
            palette::SlotSource::VirtualSnapshotV1 { profile } => {
                EvaluatedSourceKind::VirtualSnapshotV1 { profile: *profile }
            }
        };
        Ok(Self { slot, kind })
    }
    fn text(&self) -> String {
        match &self.kind {
            EvaluatedSourceKind::Csv { bytes, sha256 } => format!(
                "Evaluated source slot {}: exact admitted coefficient CSV ({bytes} bytes, SHA-256 {sha256})\n", // i18n: literal — canonical scientific clipboard source receipt.
                self.slot + 1
            ),
            EvaluatedSourceKind::VirtualSnapshotV1 { profile } => format!(
                "Evaluated source slot {}: original virtual snapshot V1, profile {profile}\n", // i18n: literal — canonical scientific clipboard source receipt.
                self.slot + 1
            ),
        }
    }
    fn show(&self, ui: &mut Ui) {
        match &self.kind {
            EvaluatedSourceKind::Csv { bytes, sha256 } => {
                ui.small(format!(
                    "{} {} · {} · {} {} · SHA-256 {sha256}",
                    tr("Evaluated source slot"),
                    self.slot + 1,
                    tr("Exact admitted coefficient CSV"),
                    bytes,
                    tr("bytes")
                ));
            }
            EvaluatedSourceKind::VirtualSnapshotV1 { profile } => {
                ui.small(format!(
                    "{} {} · {} {profile}",
                    tr("Evaluated source slot"),
                    self.slot + 1,
                    tr("Original virtual snapshot V1, profile")
                ));
            }
        }
    }
}

/// An immutable bounded selection, distinct from the currently admitted
/// backing. Confirmation belongs to these exact bytes and the declared
/// method/origin, never a reusable checkbox across file selections.
struct PendingGround {
    name: String,
    bytes: Box<[u8]>,
    sha256: String,
    confirmation: Option<GroundConfirmation>,
}
struct GroundConfirmation {
    method: Method,
    origin: MeasureOrigin,
}

struct Report {
    mixture: Mixture,
    sources: Vec<EvaluatedSource>,
    film: FilmResult,
    ground: Spectrum,
    display: Option<DisplayReference>,
    display_error: Option<String>,
}
/// A copied numerical receipt is an exact f64 text round trip, not a
/// display precision or a measurement uncertainty. Choose the shorter
/// of Rust's shortest decimal and exponential numeric representations;
/// keep genuine zero (and the stored sign of a zero) distinct from any
/// representable nonzero coefficient or film/ground loss.
fn receipt_number(value: f64) -> String {
    let decimal = value.to_string();
    let exponent = format!("{value:e}");
    if exponent.len() < decimal.len() { exponent } else { decimal }
}

impl Report {
    fn text(&self, light: Option<&Illuminant>, observer: Option<&Observer>, ground_description: &str) -> String {
        let p = self.mixture.protocol();
        let mut text = format!(
            "Spectral pigment-mixture reference (not a real pigment identification or calibrated surface)\n{}\n{}\nMedium/state: {}\nProtocol: {}\nThickness: {}\nGround: {}\nNumeric text round-trips stored f64 values; not measurement precision.\n", // i18n: literal — canonical scientific clipboard receipt.
            p.origin().label(),
            p.units().label(),
            p.medium_state(),
            p.method_id(),
            receipt_number(self.film.thickness),
            ground_description
        );
        for (c, source) in self.mixture.components().iter().zip(&self.sources) {
            text.push_str(&format!(
                "Constituent: {} · normalized volume fraction {} · {:?}\n", // i18n: literal — canonical scientific clipboard receipt.
                c.pigment.name(),
                receipt_number(c.volume_fraction),
                match c.pigment.route() {
                    mix::Route::ExplicitCoefficients => "explicit source coefficients",
                    mix::Route::ImportedCsv => "imported coefficient CSV",
                    mix::Route::FittedDrawdown(_) => "two-backing fitted coefficients",
                }
            ));
            text.push_str(&source.text());
        }
        if let Some(l) = light {
            text.push_str(&format!("Light: {}\n", l.receipt().description()));
        }
        if let Some(o) = observer {
            text.push_str(&format!("Observer: {}\n", o.receipt().description()));
        }
        if let Some(d) = self.display {
            text.push_str(&format!(
                "Sampled relative XYZ (Yw=100): {:?}\nSampled white: {:?}\nBradford corrected D65 XYZ: {:?}\nLinear sRGB before clipping: {:?}\nDisplay #{:06X} · {}\n",
                d.sampled.object,d.sampled.white,d.adapted_xyz,d.linear_srgb,d.rgb,
                if d.in_gamut{"in sRGB model gamut"}else{"clipped preview only"}
            ));
        } else {
            text.push_str("No authorized standard sRGB preview from these inputs.\n");
        }
        text.push_str("nm\tK_mix\tS_mix\tground reflectance\tmodel reflection\tfilm absorption\tground absorption");
        for c in self.mixture.components() {
            text.push_str(&format!("\t{} K\t{} S", c.pigment.name(), c.pigment.name()));
        }
        text.push('\n');
        let c = self.mixture.coefficients();
        for (i, nm) in mix::wavelengths().into_iter().enumerate() {
            let (Some(k), Some(s), Some(g), Some(r), Some(a), Some(b)) = (
                c.absorption().get(i),
                c.scattering().get(i),
                self.ground.get(i),
                self.film.reflectance.get(i),
                self.film.film_absorption.get(i),
                self.film.backing_absorption.get(i),
            ) else {
                continue;
            };
            text.push_str(&nm.to_string());
            for value in [*k, *s, *g, *r, *a, *b] {
                text.push('\t');
                text.push_str(&receipt_number(value));
            }
            for component in self.mixture.components() {
                let c = component.pigment.coefficients();
                if let (Some(k), Some(s)) = (c.absorption().get(i), c.scattering().get(i)) {
                    text.push('\t');
                    text.push_str(&receipt_number(*k));
                    text.push('\t');
                    text.push_str(&receipt_number(*s));
                }
            }
            text.push('\n');
        }
        text
    }
}

#[cfg(test)]
std::thread_local! {
    // Actual owned draft protocols, and UTF-8 label payload bytes copied.
    static DRAFT_PROTOCOL_OWNERS: std::cell::Cell<[usize; 2]> = const { std::cell::Cell::new([0, 0]) };
}
fn own_draft_protocol(draft: mix::ProtocolDraft<'_>) -> Protocol {
    let protocol = draft.into_owned();
    #[cfg(test)]
    DRAFT_PROTOCOL_OWNERS.with(|n| {
        let [owners, bytes] = n.get();
        n.set([owners + 1, bytes + protocol.medium_state().len() + protocol.method_id().len()]);
    });
    protocol
}
pub(crate) struct PigmentPanel {
    origin: Origin,
    medium: String,
    method: String,
    confirmed: bool,
    protocol: Option<Protocol>,
    pigments: [Option<Slot>; SLOTS],
    weights: [f64; SLOTS],
    thickness: f64,
    finite_backing_panel: backing_layers::LayerPanel,
    coherent_film: coherent_film::CoherentFilmPanel,
    #[cfg(test)]
    finite_backing_rect: Option<Rect>,
    light_bytes: Option<Arc<[u8]>>,
    observer_bytes: Option<Arc<[u8]>>,
    palette_depth: String,
    palette_depth_refusal: Option<NumericRefusal>,
    palette_depth_composition: Option<EditComposition<NumericRefusal>>,
    prepared: Option<Arc<Palette>>,
    palette_status: Option<String>,
    ground_mode: GroundMode,
    ideal_ground: f64,
    ground: Option<Reflectance>,
    ground_geometry: Geometry,
    ground_uv: Uv,
    ground_setup: String,
    ground_setup_refusal: Option<SetupRefusal>,
    ground_setup_composition: Option<EditComposition<SetupRefusal>>,
    ground_origin: MeasureOrigin,
    ground_pending: Option<PendingGround>,
    ground_notice: Option<String>,
    light: Option<Illuminant>,
    observer: Option<Observer>,
    report: Option<Report>,
    status: Option<String>,
    conditioning: conditioning::ConditioningPanel,
    fluorescence: fluorescence::FluorescencePanel,
    lifetime: fluorescence_lifetime::LifetimePanel,
    basis: concentration_basis::BasisPanel,
    hiding: hiding_contrast::HidingPanel,
    #[cfg(test)]
    ground_header_rect: Option<Rect>,
    #[cfg(test)]
    ground_choose_rect: Option<Rect>,
    #[cfg(test)]
    ground_discard_rect: Option<Rect>,
    #[cfg(test)]
    ground_confirm_rect: Option<Rect>,
    #[cfg(test)]
    ground_setup_rect: Option<Rect>,
    #[cfg(test)]
    ground_setup_id: Option<egui::Id>,
    #[cfg(test)]
    ground_import_rect: Option<Rect>,
    #[cfg(test)]
    conditioning_rect: Option<Rect>,
    #[cfg(test)]
    former_protocol_ownership: bool,
    #[cfg(test)]
    protocol_header_rect: Option<Rect>,
    #[cfg(test)]
    protocol_accept_rect: Option<Rect>,
    #[cfg(test)]
    protocol_confirm_rect: Option<Rect>,
    #[cfg(test)]
    calculate_rect: Option<Rect>,
    #[cfg(test)]
    apply_rect: Option<Rect>,
    #[cfg(test)]
    copy_rect: Option<Rect>,
    #[cfg(test)]
    solo_rect: Option<Rect>,
    #[cfg(test)]
    solo_rects: [Option<Rect>; SLOTS],
    #[cfg(test)]
    depth_rect: Option<Rect>,
    #[cfg(test)]
    depth_id: Option<egui::Id>,
    #[cfg(test)]
    prepare_rect: Option<Rect>,
    #[cfg(test)]
    clear_cie_rect: Option<Rect>,
    #[cfg(test)]
    clear_slot_rect: Option<Rect>,
}
impl Default for PigmentPanel {
    fn default() -> Self {
        let mut p = Self {
            origin: Origin::Model,
            medium: MODEL_MEDIUM.into(),
            method: MODEL_METHOD.into(),
            confirmed: true,
            protocol: None,
            pigments: Default::default(),
            weights: [1., 1., 0., 0.],
            thickness: 0.6,
            finite_backing_panel: Default::default(),
            coherent_film: Default::default(),
            #[cfg(test)]
            finite_backing_rect: None,
            ground_mode: GroundMode::Ideal,
            ideal_ground: 0.90,
            ground: None,
            ground_geometry: Geometry::Unknown,
            ground_uv: Uv::Unknown,
            ground_setup: String::new(),
            ground_setup_refusal: None,
            ground_setup_composition: None,
            ground_origin: MeasureOrigin::Synthetic,
            ground_pending: None,
            ground_notice: None,
            light: None,
            observer: None,
            report: None,
            status: None,
            conditioning: Default::default(),
            fluorescence: Default::default(),
            lifetime: Default::default(),
            basis: Default::default(),
            hiding: Default::default(),
            #[cfg(test)]
            ground_header_rect: None,
            #[cfg(test)]
            ground_choose_rect: None,
            #[cfg(test)]
            ground_discard_rect: None,
            #[cfg(test)]
            ground_confirm_rect: None,
            #[cfg(test)]
            ground_setup_rect: None,
            #[cfg(test)]
            ground_setup_id: None,
            #[cfg(test)]
            ground_import_rect: None,
            #[cfg(test)]
            conditioning_rect: None,
            #[cfg(test)]
            former_protocol_ownership: false,
            #[cfg(test)]
            protocol_header_rect: None,
            #[cfg(test)]
            protocol_accept_rect: None,
            #[cfg(test)]
            protocol_confirm_rect: None,
            light_bytes: None,
            observer_bytes: None,
            palette_depth: "1".into(),
            palette_depth_refusal: None,
            palette_depth_composition: None,
            prepared: None,
            palette_status: None,
            #[cfg(test)]
            calculate_rect: None,
            #[cfg(test)]
            apply_rect: None,
            #[cfg(test)]
            copy_rect: None,
            #[cfg(test)]
            solo_rect: None,
            #[cfg(test)]
            solo_rects: [None; SLOTS],
            #[cfg(test)]
            depth_rect: None,
            #[cfg(test)]
            depth_id: None,
            #[cfg(test)]
            prepare_rect: None,
            #[cfg(test)]
            clear_cie_rect: None,
            #[cfg(test)]
            clear_slot_rect: None,
        };
        p.synthetic();
        p
    }
}
fn example(i: usize, p: &Protocol) -> Option<Slot> {
    Slot::virtual_snapshot(u8::try_from(i).ok()?, p.clone()).ok()
}
fn source_label(name: &str) -> String {
    // The actual chosen file's basename; no path leakage or fake material
    // label. Strip control characters only for presentation.
    name.chars().filter(|c| !c.is_control()).take(100).collect()
}

impl PigmentPanel {
    fn changed(&mut self) {
        self.report = None;
        self.status = None;
    }
    // Mixture quantities/backing are merely study controls. Only changes to
    // the exact four-slot identity, protocol, CIE sources or depth invalidate
    // the independent prepared immutable material palette.
    fn palette_changed(&mut self) {
        self.prepared = None;
        self.palette_status = None;
    }
    fn depth_scale(&self) -> Option<f64> {
        if self.palette_depth_refusal.is_some()
            || self.palette_depth_composition.is_some()
            || self.palette_depth.len() > PALETTE_DEPTH_BYTES
            || self.palette_depth.chars().any(char::is_control)
        {
            return None;
        }
        self.palette_depth
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|v| v.is_finite() && (palette::MIN_DEPTH_SCALE..=palette::MAX_DEPTH_SCALE).contains(v))
    }
    fn palette_ready(&self) -> bool {
        self.protocol_current()
            && self.pigments.iter().all(Option::is_some)
            && self.depth_scale().is_some()
            && self.light_bytes.is_some()
            && self.observer_bytes.is_some()
            && self.light.as_ref().is_some_and(|l| l.receipt().official() == Some(Official::D65))
            && self.observer.as_ref().is_some_and(|o| o.verified_cie() == Some(Official::Cie1931))
    }
    pub(crate) fn prepared_palette(&self) -> Option<Arc<Palette>> {
        if self.palette_ready() { self.prepared.clone() } else { None }
    }
    fn prepare_palette(&mut self) -> Result<(), String> {
        if !self.palette_ready() {
            return Err(tr("Four compatible slots, exact standard files and valid depth scale are required.").into());
        }
        let [Some(a), Some(b), Some(c), Some(d)] = &self.pigments else {
            return Err(tr("Four complete material slots are required.").into());
        };
        let scale = self.depth_scale().ok_or_else(|| tr("Invalid optical depth scale").to_owned())?;
        let light = self.light_bytes.as_deref().ok_or_else(|| tr("Original D65 bytes unavailable").to_owned())?;
        let observer =
            self.observer_bytes.as_deref().ok_or_else(|| tr("Original 1931 bytes unavailable").to_owned())?;
        let admitted = Palette::new([a.clone(), b.clone(), c.clone(), d.clone()], scale, light, observer)
            .map_err(|e| e.to_string())?;
        // Only successful complete validation replaces the local draft.
        self.prepared = Some(Arc::new(admitted));
        Ok(())
    }
    fn synthetic(&mut self) {
        let Ok(p) = Protocol::new(Units::VirtualInverseLength, Origin::Model, MODEL_MEDIUM, MODEL_METHOD) else {
            return;
        };
        self.origin = Origin::Model;
        self.medium = MODEL_MEDIUM.into();
        self.method = MODEL_METHOD.into();
        self.confirmed = true;
        self.pigments = std::array::from_fn(|i| example(i, &p));
        self.protocol = Some(p);
        self.weights = [1., 1., 0., 0.];
        self.thickness = 0.6;
        self.palette_depth = "1".into();
        self.palette_depth_refusal = None;
        self.palette_depth_composition = None;
        self.palette_changed();
        self.changed();
    }
    fn draft_protocol(&self) -> Option<mix::ProtocolDraft<'_>> {
        if !self.confirmed {
            return None;
        }
        let units = if self.origin == Origin::Model { Units::VirtualInverseLength } else { Units::PerMillimeter };
        Protocol::draft(units, self.origin, &self.medium, &self.method).ok()
    }
    fn protocol_current(&self) -> bool {
        #[cfg(test)]
        if self.former_protocol_ownership {
            return self
                .draft_protocol()
                .map(own_draft_protocol)
                .as_ref()
                .is_some_and(|p| self.protocol.as_ref() == Some(p));
        }
        self.draft_protocol().is_some_and(|d| self.protocol.as_ref().is_some_and(|p| d.matches(p)))
    }
    fn can_apply_protocol(&self) -> bool {
        #[cfg(test)]
        if self.former_protocol_ownership {
            return self.draft_protocol().map(own_draft_protocol).is_some() && !self.protocol_current();
        }
        self.draft_protocol().is_some_and(|d| self.protocol.as_ref().is_none_or(|p| !d.matches(p)))
    }
    fn accept_protocol(&mut self) {
        let Some(draft) = self.draft_protocol() else {
            return;
        };
        if self.protocol.as_ref().is_some_and(|p| draft.matches(p)) {
            return;
        }
        let p = own_draft_protocol(draft);
        self.protocol = Some(p);
        self.pigments = Default::default();
        self.weights = [0.; SLOTS];
        self.changed();
        self.thickness = if self.origin == Origin::Model { 0.6 } else { 0.050 };
        // A measured declaration needs its own explicit screen-depth
        // assumption; do not reuse the unrelated study thickness.
        self.palette_depth = if self.origin == Origin::Model { "1".into() } else { String::new() };
        self.palette_depth_refusal = None;
        self.palette_depth_composition = None;
        self.palette_changed();
        self.status = Some(tr("New protocol; import its own compatible coefficient tables.").into());
    }
    fn import_coefficients(&mut self, i: usize, name: &str, bytes: &[u8]) -> Result<(), String> {
        if !self.protocol_current() {
            return Err(tr("Apply the explicit protocol before importing.").into());
        }
        let p = self.protocol.clone().ok_or_else(|| tr("No admitted protocol").to_owned())?;
        let slot = self.pigments.get_mut(i).ok_or_else(|| tr("Unknown pigment slot").to_owned())?;
        let weight = self.weights.get_mut(i).ok_or_else(|| tr("Unknown pigment slot").to_owned())?;
        let was_empty = slot.is_none();
        // A loaded constituent's amount belongs to the user's mixture,
        // not the next successfully admitted coefficient file. Capture
        // dormancy before replacement; failed admission changes neither
        // the study nor the independent four-slot preparation.
        let dormant_replacement = !was_empty && *weight == 0.;
        let admitted = Slot::csv(&source_label(name), p, bytes).map_err(|e| e.to_string())?;
        *slot = Some(admitted);
        if was_empty && *weight == 0. {
            *weight = 1.;
        }
        self.palette_changed();
        if dormant_replacement {
            // Mixture::new excludes zero-volume sources and the frozen
            // positive source receipts also exclude them. The calculated
            // main mixture remains exact. The separate recipe is invalidated;
            // detached studies using this slot own their historical receipts.
            self.status = Some(tr("Replaced inactive coefficient source; its zero amount and current mixture are unchanged. Prepare the four-slot material palette again if needed.").into());
        } else {
            self.changed();
            self.status = Some(tr("Admitted; calculate the updated mixture.").into());
        }
        Ok(())
    }
    fn stage_ground_choice(&mut self, choice: Option<Result<(String, Vec<u8>), String>>) -> Option<Result<(), String>> {
        let choice = choice?; // Cancel leaves selection and admitted backing intact.
        // An actual new selection, including a read failure, cannot inherit
        // a prior declaration. File bytes are captured once at selection;
        // later Import admits exactly these immutable bytes, never a reopen.
        self.ground_pending = None;
        Some(choice.and_then(|(name, bytes)| {
            let sha256 =
                menrva_core::munsell::spectral::bounded_source_sha256(&bytes).map_err(|e| e.message().to_owned())?;
            self.ground_pending = Some(PendingGround {
                name: source_label(&name),
                bytes: bytes.into_boxed_slice(),
                sha256,
                confirmation: None,
            });
            Ok(())
        }))
    }
    fn clear_ground_confirmation(&mut self) {
        if let Some(pending) = &mut self.ground_pending {
            pending.confirmation = None;
        }
    }
    fn ground_setup_ready(&self) -> bool {
        self.ground_setup_composition.is_none()
            && self.ground_setup_refusal.is_none()
            && setup_value_refusal(&self.ground_setup).is_none()
    }
    fn ground_method(&self) -> Result<Method, String> {
        if self.ground_setup_composition.is_some() {
            return Err(tr("Finish or cancel the backing setup composition before confirming or importing.").into());
        }
        if !self.ground_setup_ready() {
            return Err(tr("Correct the refused complete backing setup edit before confirming or importing.").into());
        }
        let method = Method::new(self.ground_geometry, MeasuredBacking::Opaque, self.ground_uv, &self.ground_setup)
            .map_err(|e| e.message().to_owned())?;
        if !method.complete() {
            return Err(tr("Declare complete geometry, UV, setup and bounded opaque backing first.").into());
        }
        Ok(method)
    }
    fn confirm_ground(&mut self) -> Result<(), String> {
        self.clear_ground_confirmation();
        let method = self.ground_method()?;
        let pending =
            self.ground_pending.as_mut().ok_or_else(|| tr("Select exact backing CSV bytes first.").to_owned())?;
        pending.confirmation = Some(GroundConfirmation { method, origin: self.ground_origin });
        Ok(())
    }
    fn import_ground(&mut self) -> Result<(), String> {
        let method = match self.ground_method() {
            Ok(method) => method,
            Err(e) => {
                self.clear_ground_confirmation();
                return Err(e);
            }
        };
        let pending =
            self.ground_pending.as_mut().ok_or_else(|| tr("Select exact backing CSV bytes first.").to_owned())?;
        // Consume scope on every attempted admission, including malformed
        // CSV or an altered declaration. A new attempt needs confirmation.
        let confirmed = pending.confirmation.take().ok_or_else(|| {
            tr("Confirm the selected backing bytes and current declaration before importing.").to_owned()
        })?;
        if confirmed.method != method || confirmed.origin != self.ground_origin {
            return Err(tr("The backing declaration changed. Confirm this exact selection again.").into());
        }
        let value = Reflectance::from_csv(&pending.name, &pending.bytes, method, self.ground_origin, true)
            .map_err(|e| e.message().to_owned())?;
        self.ground = Some(value);
        self.ground_mode = GroundMode::Imported;
        self.ground_pending = None;
        self.changed();
        Ok(())
    }
    fn import_light(&mut self, name: &str, bytes: &[u8]) -> Result<(), String> {
        let l = Illuminant::from_csv(&source_label(name), bytes).map_err(|e| e.message().to_owned())?;
        if l.receipt().official() != Some(Official::D65) {
            return Err(tr("Not the exact official CIE D65 table; no display proof admitted.").into());
        }
        self.light_bytes = Some(Arc::from(bytes));
        self.light = Some(l);
        self.palette_changed();
        self.changed();
        Ok(())
    }
    fn import_observer(&mut self, name: &str, bytes: &[u8]) -> Result<(), String> {
        let o = Observer::from_csv(&source_label(name), bytes).map_err(|e| e.message().to_owned())?;
        if o.verified_cie() != Some(Official::Cie1931) {
            return Err(tr("Not the exact original CIE 1931 2° table; no display proof admitted.").into());
        }
        self.observer_bytes = Some(Arc::from(bytes));
        self.observer = Some(o);
        self.palette_changed();
        self.changed();
        Ok(())
    }
    fn pick_bytes(title: &str) -> Option<Result<(String, Vec<u8>), String>> {
        let (path, name) = crate::files::pick_path(title)?;
        Some(read_file(&path).map(|b| (name, b)).map_err(|e| e.message().to_owned()))
    }
    fn notice(&mut self, result: Result<(), String>) {
        self.status = Some(match result {
            Ok(()) => tr("Admitted; calculate the updated mixture.").into(),
            Err(e) => e,
        });
    }
    fn ready(&self) -> bool {
        self.protocol_current()
            && self.pigments.iter().zip(self.weights).any(|(p, w)| p.is_some() && w > 0.)
            && self.pigments.iter().zip(self.weights).all(|(p, w)| p.is_some() || w == 0.)
            && (self.ground_mode == GroundMode::Ideal || self.ground.is_some())
    }
    fn ground_now(&self) -> Option<Spectrum> {
        match self.ground_mode {
            GroundMode::Ideal => Some([self.ideal_ground; mix::N]),
            GroundMode::Imported => self.ground.as_ref().map(|s| *s.values()),
        }
    }
    fn ground_description(&self) -> String {
        match self.ground_mode {
            GroundMode::Ideal => {
                format!(
                    "Authored ideal uniform passive backing fraction {}; not measured", // i18n: literal — canonical scientific clipboard receipt.
                    receipt_number(self.ideal_ground)
                )
            }
            GroundMode::Imported => {
                self.ground.as_ref().map(|g| g.description()).unwrap_or_else(|| "No admitted backing spectrum".into())
            }
        }
    }
    fn calculate(&mut self) {
        self.report = None;
        if !self.ready() {
            self.status = Some(tr("No complete admitted mixture.").into());
            return;
        }
        let result = (|| -> Result<Report, String> {
            // Both the original portions and frozen source receipts
            // traverse the same slot/weight snapshot in the same order.
            // Include zero/invalid portions in Mixture::new exactly as
            // before; only its admitted positive-volume constituents
            // get a receipt, including noncontiguous slot identities.
            let slots = self
                .pigments
                .iter()
                .zip(self.weights)
                .enumerate()
                .filter_map(|(index, (p, volume))| p.as_ref().map(|slot| (index, slot, volume)));
            let portions: Vec<_> =
                slots.clone().map(|(_, slot, volume)| Portion { pigment: slot.pigment(), volume }).collect();
            let mixture = Mixture::new(&portions).map_err(|e| e.to_string())?;
            let mut components = mixture.components().iter();
            let sources = slots
                .filter(|(_, _, volume)| *volume > 0.)
                .map(|(index, slot, _)| {
                    // Mixture preserves input order and exact pigment data.
                    // Refuse attribution rather than associate a changed
                    // component layout with another slot's source receipt.
                    if !components.next().is_some_and(|c| &c.pigment == slot.pigment()) {
                        return Err(tr("Evaluated mixture source order did not match its admitted slots.").to_owned());
                    }
                    EvaluatedSource::capture(index, slot)
                })
                .collect::<Result<Vec<_>, _>>()?;
            if components.next().is_some() {
                return Err(tr("Evaluated mixture source order did not match its admitted slots.").into());
            }
            let ground = self.ground_now().ok_or_else(|| tr("No ground").to_owned())?;
            let film = mixture.film(self.thickness, &ground).map_err(|e| e.to_string())?;
            let mut report = Report { mixture, sources, film, ground, display: None, display_error: None };
            if let (Some(l), Some(o)) = (&self.light, &self.observer) {
                // In addition to admission, verify the exact typed owner at
                // each calculation. Never trust a user filename or label.
                if l.receipt().official() == Some(Official::D65) && o.verified_cie() == Some(Official::Cie1931) {
                    match mix::relative_response(&report.film.reflectance, l.values(), o.values())
                        .and_then(mix::d65_display_reference)
                    {
                        Ok(d) => report.display = Some(d),
                        Err(e) => report.display_error = Some(e.to_string()),
                    }
                }
            }
            Ok(report)
        })();
        match result {
            Ok(report) => {
                self.report = Some(report);
                self.status = None;
            }
            Err(e) => self.status = Some(e),
        }
    }

    #[cfg(test)]
    pub(crate) fn fixture_original_pair(
        &mut self,
        light: &std::path::Path,
        observer: &std::path::Path,
    ) -> Result<(), String> {
        self.weights = [0., 0., 1., 0.];
        let l = read_file(light).map_err(|e| e.message().to_owned())?;
        let o = read_file(observer).map_err(|e| e.message().to_owned())?;
        self.import_light("Original official D65", &l)?;
        self.import_observer("Original official 1931 2 degree", &o)?;
        Ok(())
    }
    #[cfg(test)]
    pub(crate) fn fixture_rgb(&self) -> Option<u32> {
        let d = self.report.as_ref()?.display?;
        d.in_gamut.then_some(d.rgb)
    }
    #[cfg(test)]
    pub(crate) fn fixture_apply_rect(&self) -> Option<Rect> {
        self.apply_rect
    }
    #[cfg(test)]
    pub(crate) fn fixture_calculate_rect(&self) -> Option<Rect> {
        self.calculate_rect
    }
    #[cfg(test)]
    pub(crate) fn fixture_prepare_rect(&self) -> Option<Rect> {
        self.prepare_rect
    }

    fn palette_ui(&mut self, ui: &mut Ui) {
        ui.separator();
        ui.strong(tr("Four-slot spectral material palette"));
        ui.small(tr("Prepare an immutable, ordered full-spectrum material recipe for deliberate use on a fresh spectral material layer. All four source slots above are required, including slots with zero study volume. Study volume, backing, thickness and preview RGB are not part of this material recipe. Nothing is installed or painted here."));
        ui.small(tr("The prepared palette retains actual coefficient sources and both original CIE files. Each material slot follows the numbered source above, not a guessed pigment name."));
        let units = if self.protocol.as_ref().is_some_and(|p| p.units() == Units::PerMillimeter) {
            tr("mm")
        } else {
            tr("virtual length")
        };
        ui.horizontal_wrapped(|ui| {
            let name = format!("{} ({units})", tr("Assumed optical depth per 8192 stored volume quanta"));
            let edit = complete_staged_field(
                ui,
                &name,
                PALETTE_DEPTH_OWNER,
                &mut self.palette_depth,
                &mut self.palette_depth_refusal,
                &mut self.palette_depth_composition,
                |ui, name, value, refused, owner| {
                    numeric_field_with_limit_width(ui, name, value, refused, owner, PALETTE_DEPTH_BYTES, 92.)
                },
            );
            #[cfg(test)]
            {
                self.depth_rect = Some(edit.response.rect);
                self.depth_id = Some(edit.response.id);
            }
            if edit.interrupted {
                self.palette_status = None;
            }
            if edit.committed {
                self.palette_changed();
            }
        });
        ui.small(tr("Allowed 0.000001–8. This is an explicit model scale, not a calibrated physical thickness of a brushstroke or a screen pixel."));
        let count = self.pigments.iter().flatten().count();
        if count != SLOTS {
            ui.label(format!("{} {count}/{SLOTS}", tr("Admitted material slots:")));
        }
        if self.light_bytes.is_none() || self.observer_bytes.is_none() {
            ui.small(tr("Both exact original CIE inputs are required above."));
        }
        if self.palette_depth_composition.is_some() {
            ui.small(tr("Finish or cancel the optical depth composition before preparing a palette."));
        } else if self.palette_depth_refusal.is_some() {
            ui.small(tr("Correct the refused complete depth edit before preparing or using a palette. The previous numeric draft is retained."));
        } else if self.depth_scale().is_none() {
            ui.small(tr("Enter a finite optical depth within the stated range."));
        }
        let prepare = ui.add_enabled(self.palette_ready(), egui::Button::new(tr("Prepare immutable palette")));
        #[cfg(test)]
        {
            self.prepare_rect = Some(prepare.rect);
        }
        if prepare.clicked() {
            self.palette_status = Some(match self.prepare_palette() {
                Ok(()) => tr("Prepared locally. Install only through the explicit fresh material-layer action.").into(),
                Err(e) => e,
            });
        }
        if let Some(status) = &self.palette_status {
            ui.label(status);
        }
        if let Some(p) = self.prepared_palette() {
            let hex = p.id().hex();
            ui.small(format!("{} {hex}", tr("Canonical palette identity:")));
            for (i, slot) in p.slots().iter().enumerate() {
                ui.small(format!("{} · {}", i + 1, slot.name()));
            }
            if ui.button(tr("Copy palette identity")).clicked() {
                ui.ctx().copy_text(hex);
            }
        }
    }

    pub(crate) fn show(&mut self, ui: &mut Ui, allow_preview_color: bool) -> Option<u32> {
        #[cfg(test)]
        {
            self.calculate_rect = None;
            self.apply_rect = None;
            self.copy_rect = None;
            self.solo_rect = None;
            self.depth_rect = None;
            self.prepare_rect = None;
            self.clear_cie_rect = None;
            self.clear_slot_rect = None;
            self.protocol_header_rect = None;
            self.protocol_accept_rect = None;
            self.protocol_confirm_rect = None;
        }
        ui.heading(tr("Spectral Pigment Lab"));
        ui.label(tr("Separate wavelength-dependent absorption K and scattering S, mixed as declared volume parts. Finite homogeneous diffuse films: not real paint identification, calibrated pigment chemistry, bristle or oil-storage state. Nothing is painted by this study."));
        ui.small(tr("The original synthetic set is a numerical illustration, not a catalog of physical artist pigments. For your own measured coefficients use an independently determined compatible preparation and separate K/S, never RGB or a single opaque reflectance."));
        if ui.button(tr("Load original synthetic set (replace pigment slots)")).clicked() {
            self.synthetic();
        }
        let _conditioning = ui.collapsing(tr("Two-backing inverse conditioning"), |ui| self.conditioning.show(ui));
        #[cfg(test)]
        {
            self.conditioning_rect = Some(_conditioning.header_response.rect);
        }

        let _protocol_ui = ui.collapsing(tr("Create or change common pigment protocol"),|ui|{
            let mut dirty=false;
            let prior_origin=self.origin;
            ui.horizontal_wrapped(|ui|{
                dirty|=ui.selectable_value(&mut self.origin,Origin::Model,tr("Virtual model")).changed();
                dirty|=ui.selectable_value(&mut self.origin,Origin::DeclaredMeasured,tr("Declared measured / mm")).changed();
            });
            if prior_origin!=self.origin {
                self.medium.clear();self.method.clear();self.confirmed=false;dirty=true;
            }
            ui.small(if self.origin==Origin::Model{tr("Virtual K,S and thickness")}else{tr("Effective K,S in mm⁻¹; positive thickness in mm; declarations are not device-verified.")});
            let medium_changed=field(ui,tr("Common binder/formulation/film state"),&mut self.medium,128);
            let method_changed=field(ui,tr("Common preparation, concentration basis & measurement/model protocol"),&mut self.method,128);
            if medium_changed||method_changed{self.confirmed=false;dirty=true;}
            let confirm=ui.checkbox(&mut self.confirmed,tr("Confirm compatible passive diffuse, nonfluorescent, non-emissive constituents and explicit volume-part basis."));
            #[cfg(test)]{self.protocol_confirm_rect=Some(confirm.rect);}
            dirty|=confirm.changed();
            if dirty{self.palette_changed();self.changed();}
            let apply=ui.add_enabled(self.can_apply_protocol(),egui::Button::new(tr("Apply protocol and clear pigment slots")));
            #[cfg(test)]{self.protocol_accept_rect=Some(apply.rect);}
            if apply.clicked(){self.accept_protocol();}
        });
        #[cfg(test)]
        {
            self.protocol_header_rect = Some(_protocol_ui.header_response.rect);
        }
        if let Some(p) = &self.protocol {
            ui.small(format!(
                "{} · {}\n{} · {}",
                p.origin().label(),
                p.units().label(),
                p.medium_state(),
                p.method_id()
            ));
            ui.small(format!(
                "CSV: {} · {}",
                p.units().csv_header(),
                tr("81 exact ascending 5 nm rows, 380–780; no extrapolation")
            ));
        }
        if !self.protocol_current() {
            ui.label(tr("Unapplied draft: calculate, preview use and material palette unavailable until the common protocol is applied."));
        }

        ui.separator();
        ui.strong(tr("Constituents · relative volume parts"));
        for i in 0..SLOTS {
            // Each slot owns the actual source and its amount. The full
            // slot list is bounded (four); never infer absent samples.
            let label = self
                .pigments
                .get(i)
                .and_then(Option::as_ref)
                .map_or_else(|| tr("No source").to_owned(), |p| p.name().to_owned());
            let active = self.pigments.get(i).is_some_and(Option::is_some);
            ui.push_id(("mixture source", i), |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(format!("{} · {label}", i + 1));
                    if ui.add_enabled(self.protocol_current(), egui::Button::new(tr("Import K/S CSV"))).clicked()
                        && let Some(chosen) = Self::pick_bytes(tr("Choose actual local pigment K/S table"))
                    {
                        let outcome = chosen.and_then(|(name, bytes)| self.import_coefficients(i, &name, &bytes));
                        if let Err(e) = outcome {
                            self.notice(Err(e));
                        }
                    }
                    let clear = ui.add_enabled(active, egui::Button::new(tr("Clear")));
                    #[cfg(test)]
                    if i == 0 {
                        self.clear_slot_rect = Some(clear.rect);
                    }
                    if clear.clicked() {
                        if let Some(s) = self.pigments.get_mut(i) {
                            *s = None;
                        }
                        if let Some(w) = self.weights.get_mut(i) {
                            *w = 0.;
                        }
                        self.palette_changed();
                        self.changed();
                    }
                });
                ui.horizontal_wrapped(|ui| {
                    if let Some(w) = self.weights.get_mut(i)
                        && ui
                            .add_enabled(
                                active,
                                egui::DragValue::new(w).range(0.0..=10000.).speed(0.05).suffix(tr(" vol parts")),
                            )
                            .changed()
                    {
                        self.changed();
                    }
                    let solo = ui.add_enabled(active, egui::Button::new(tr("Solo sample")));
                    #[cfg(test)]
                    {
                        self.solo_rects[i] = Some(solo.rect);
                        if i == 0 {
                            self.solo_rect = Some(solo.rect);
                        }
                    }
                    if solo.clicked() {
                        for (n, w) in self.weights.iter_mut().enumerate() {
                            *w = if n == i { 1. } else { 0. };
                        }
                        self.changed();
                    }
                });
            });
        }
        if ui.button(tr("Equal parts for loaded samples")).clicked() {
            for (w, p) in self.weights.iter_mut().zip(&self.pigments) {
                *w = if p.is_some() { 1. } else { 0. };
            }
            self.changed();
        }
        let units = if self.protocol.as_ref().is_some_and(|p| p.units() == Units::PerMillimeter) {
            tr("mm")
        } else {
            tr("virtual length")
        };
        if ui
            .add(
                egui::DragValue::new(&mut self.thickness)
                    .range(0.0..=mix::MAX_THICKNESS)
                    .speed(0.001)
                    .prefix(tr("Film thickness "))
                    .suffix(format!(" {units}")),
            )
            .changed()
        {
            self.changed();
        }

        ui.separator();
        ui.strong(tr("Opaque backing"));
        ui.horizontal_wrapped(|ui| {
            let before = self.ground_mode;
            ui.selectable_value(&mut self.ground_mode, GroundMode::Ideal, tr("Ideal uniform"));
            ui.add_enabled_ui(self.ground.is_some(), |ui| {
                ui.selectable_value(&mut self.ground_mode, GroundMode::Imported, tr("Imported spectrum"));
            });
            if self.ground_mode != before {
                self.changed();
            }
        });
        if self.ground_mode == GroundMode::Ideal {
            ui.small(tr("Ideal wavelength-independent reflectance fraction, not measured paint or an RGB ground."));
            ui.horizontal_wrapped(|ui| {
                for (word, value) in [(tr("Black"), 0.), (tr("Mid"), 0.5), (tr("White"), 1.)] {
                    if ui.button(word).clicked() {
                        self.ideal_ground = value;
                        self.changed();
                    }
                }
                if ui.add(egui::DragValue::new(&mut self.ideal_ground).range(0.0..=1.).speed(0.01)).changed() {
                    self.changed();
                }
            });
        } else if let Some(g) = &self.ground {
            ui.small(g.description());
        }
        let ground_import = ui.collapsing(tr("Import actual declared/model ground spectrum"),|ui|{
            ui.small(tr("Original strict reflectance CSV, fraction or percent, same 81-point grid. Declare actual ground preparation and geometry; the application does not verify measurement hardware."));
            let choose_file=ui.button(tr("Choose backing CSV for review"));
            #[cfg(test)]{self.ground_choose_rect=Some(choose_file.rect);}
            if choose_file.clicked()&&let Some(result)=self.stage_ground_choice(Self::pick_bytes(tr("Choose local backing spectrum"))){
                self.ground_notice=Some(match result{
                    Ok(())=>tr("Exact backing bytes selected for review; not admitted yet.").into(),
                    Err(e)=>e,
                });
            }
            if let Some(p)=&self.ground_pending{
                ui.strong(tr("Selected backing source (not admitted yet)"));
                ui.small(format!("{} · {} {} · SHA-256 {}",p.name,p.bytes.len(),tr("bytes"),p.sha256));
                ui.small(tr("Import uses exactly this frozen local byte snapshot. Choose again to review different or changed file bytes."));
                let _discard=ui.button(tr("Discard staged backing"));
                #[cfg(test)]{self.ground_discard_rect=Some(_discard.rect);}
                if _discard.clicked(){self.ground_pending=None;self.ground_notice=None;}
            }
            let prior=(self.ground_geometry,self.ground_uv,self.ground_setup.clone(),self.ground_origin);
            choose(ui,"pigment_ground_geometry",&mut self.ground_geometry,&Geometry::ALL,Geometry::label);
            choose(ui,"pigment_ground_uv",&mut self.ground_uv,&Uv::ALL,Uv::label);
            let width=(ui.available_width()-8.).max(80.);
            let setup=complete_staged_field(
                ui,tr("Backing setup ID"),GROUND_SETUP_OWNER,
                &mut self.ground_setup,&mut self.ground_setup_refusal,&mut self.ground_setup_composition,
                |ui,name,value,refused,owner| setup_field_with_width(ui,name,value,refused,owner,width),
            );
            #[cfg(test)]{
                self.ground_setup_rect=Some(setup.response.rect);
                self.ground_setup_id=Some(setup.response.id);
            }
            ui.horizontal_wrapped(|ui|{
                ui.selectable_value(&mut self.ground_origin,MeasureOrigin::Declared,tr("Declared measured"));
                ui.selectable_value(&mut self.ground_origin,MeasureOrigin::Synthetic,tr("Synthetic"));
            });
            if prior.0!=self.ground_geometry||prior.1!=self.ground_uv||prior.2!=self.ground_setup||prior.3!=self.ground_origin||setup.committed||setup.interrupted||setup.response.changed(){
                self.clear_ground_confirmation();
                self.ground_notice=None;
            }
            if self.ground_setup_composition.is_some(){
                ui.small(tr("Finish or cancel the backing setup composition before confirming or importing."));
            }else if !self.ground_setup_ready(){
                ui.small(tr("Correct the refused complete backing setup edit before confirming or importing."));
            }
            let ready=self.ground_pending.is_some()&&self.ground_setup_ready();
            let mut confirmed=self.ground_pending.as_ref().is_some_and(|p|p.confirmation.is_some());
            let confirm=ui.add_enabled(ready,egui::Checkbox::new(&mut confirmed,tr("Confirm these selected bytes are passive opaque nonfluorescent non-emissive backing under this declaration.")));
            #[cfg(test)]{self.ground_confirm_rect=Some(confirm.rect);}
            if confirm.changed(){
                if confirmed{
                    self.ground_notice=Some(match self.confirm_ground(){
                        Ok(())=>tr("Confirmed these exact selected bytes and declaration; import still validates the CSV.").into(),
                        Err(e)=>e,
                    });
                }else{self.clear_ground_confirmation();self.ground_notice=None;}
            }
            ui.small(tr("A new selection or changed declaration requires fresh confirmation. Failed replacement leaves the admitted backing unchanged."));
            let import=ui.add_enabled(ready,egui::Button::new(tr("Import confirmed backing CSV")));
            #[cfg(test)]{self.ground_import_rect=Some(import.rect);}
            if import.clicked(){
                let result=self.import_ground();
                self.ground_notice=Some(match result{
                    Ok(())=>tr("Backing admitted; calculate the updated mixture.").into(),
                    Err(e)=>e,
                });
            }
            if let Some(notice)=&self.ground_notice{ui.small(notice);}
            if ui.add_enabled(self.ground.is_some(),egui::Button::new(tr("Remove imported backing"))).clicked(){
                self.ground=None;self.ground_mode=GroundMode::Ideal;self.ground_pending=None;self.ground_notice=None;self.changed();
            }
        });
        #[cfg(test)]
        {
            self.ground_header_rect = Some(ground_import.header_response.rect);
        }
        #[cfg(not(test))]
        let _ = ground_import;

        let _backing_layers = ui.collapsing(tr("Finite spectral backing layers"), |ui| {
            let current = self.protocol_current();
            let support = backing_layers::GroundRef::current(self.ground_mode, self.ideal_ground, self.ground.as_ref());
            self.finite_backing_panel.show(ui, current, &self.pigments, support);
        });
        #[cfg(test)]
        {
            self.finite_backing_rect = Some(_backing_layers.header_response.rect);
        }

        ui.separator();
        ui.strong(tr("Explicit standard display reference"));
        ui.small(tr("The model curve is available without colorimetric tables. For an sRGB swatch/paint color, import the two original CIE files below. Hash-verified original source tables only; no invented RGB-to-spectrum coefficients or assumed illuminant. Data not fetched by the application."));
        ui.horizontal_wrapped(|ui| {
            ui.hyperlink_to(tr("Official D65 dataset"), "https://doi.org/10.25039/CIE.DS.hjfjmt59");
            ui.hyperlink_to(tr("Official 1931 2° dataset"), "https://doi.org/10.25039/CIE.DS.xvudnb9b");
        });
        if ui.button(tr("Import original CIE D65 CSV")).clicked()
            && let Some(chosen) = Self::pick_bytes(tr("Choose original CIE D65 standard illuminant"))
        {
            let outcome = chosen.and_then(|(name, bytes)| self.import_light(&name, &bytes));
            self.notice(outcome);
        }
        if let Some(l) = &self.light {
            ui.small(l.receipt().description());
        }
        if ui.button(tr("Import original CIE 1931 2° CSV")).clicked()
            && let Some(chosen) = Self::pick_bytes(tr("Choose original CIE 2 degree functions"))
        {
            let outcome = chosen.and_then(|(name, bytes)| self.import_observer(&name, &bytes));
            self.notice(outcome);
        }
        if let Some(o) = &self.observer {
            ui.small(o.receipt().description());
        }
        let clear_cie =
            ui.add_enabled(self.light.is_some() || self.observer.is_some(), egui::Button::new(tr("Clear CIE inputs")));
        #[cfg(test)]
        {
            self.clear_cie_rect = Some(clear_cie.rect);
        }
        if clear_cie.clicked() {
            self.light = None;
            self.observer = None;
            self.light_bytes = None;
            self.observer_bytes = None;
            self.palette_changed();
            self.changed();
        }
        self.coherent_film.show(ui, self.light.as_ref(), self.observer.as_ref());
        self.palette_ui(ui);
        ui.separator();
        let calculate = ui.add_enabled(self.ready(), egui::Button::new(tr("Calculate spectral mixture")));
        #[cfg(test)]
        {
            self.calculate_rect = Some(calculate.rect);
        }
        if calculate.clicked() {
            self.calculate();
        }
        if let Some(status) = &self.status {
            ui.label(status);
        }
        self.fluorescence.show(
            ui,
            self.report.as_ref().map(|r| &r.film.reflectance),
            self.light.as_ref(),
            self.observer.as_ref(),
        );
        self.lifetime.show(ui);
        let basis_admitted = self.protocol_current();
        self.basis.show(ui, basis_admitted, &self.pigments);
        self.hiding.show(ui, self.report.as_ref(), self.light.as_ref(), self.observer.as_ref());
        let Some(report) = &self.report else {
            return None;
        };
        ui.strong(tr("Calculated spectral film"));
        for (item, source) in report.mixture.components().iter().zip(&report.sources) {
            ui.small(format!("{}  ·  {:.3}%", item.pigment.name(), item.volume_fraction * 100.));
            source.show(ui);
        }
        ui.small(tr("Evaluated CSV source bytes identify the admitted file, not the pigment, measurement accuracy or calibration."));
        plot(ui, &report.ground, &report.film.reflectance);
        ui.small(tr("Solid line: modeled film reflectance. Muted line: independently chosen opaque backing. One sample each 5 nm; no human-perception weighting of the curve."));
        if let Some(e) = &report.display_error {
            ui.label(e);
        }
        if let Some(d) = report.display {
            ui.horizontal_wrapped(|ui| {
                let (r, _) = ui.allocate_exact_size(vec2(72., 44.), Sense::hover());
                let [rr, g, b] = [16, 8, 0].map(|s| ((d.rgb >> s) & 255) as u8);
                ui.painter().rect_filled(
                    r,
                    4.,
                    crate::colours::srgb([f32::from(rr) / 255., f32::from(g) / 255., f32::from(b) / 255.]),
                );
                if !d.in_gamut {
                    ui.painter().line_segment([r.left_bottom(), r.right_top()], Stroke::new(2., Color32::WHITE));
                    ui.painter().line_segment([r.left_top(), r.right_bottom()], Stroke::new(2., Color32::BLACK));
                }
                ui.label(format!(
                    "#{:06X} · {}",
                    d.rgb,
                    if d.in_gamut { tr("sRGB preview") } else { tr("Outside sRGB · clipped display preview only") }
                ));
            });
            let numbers = |v: [f64; 3]| format!("{:.7}  {:.7}  {:.7}", v[0], v[1], v[2]);
            ui.label(format!("{} {}", tr("Native sampled relative XYZ (Yw=100)"), numbers(d.sampled.object)));
            ui.label(format!("{} {}", tr("Sampled perfect-diffuser white"), numbers(d.sampled.white)));
            ui.small(format!("{} {}", tr("Bradford-corrected D65 XYZ"), numbers(d.adapted_xyz)));
            ui.small(format!("{} {}", tr("Linear sRGB before clipping"), numbers(d.linear_srgb)));
        } else {
            ui.label(tr("No standard swatch until both exact CIE files have been admitted and calculation succeeds."));
        }
        let copy = ui.button(tr("Copy model, source and spectral table"));
        #[cfg(test)]
        {
            self.copy_rect = Some(copy.rect);
        }
        if copy.clicked() {
            ui.ctx().copy_text(report.text(self.light.as_ref(), self.observer.as_ref(), &self.ground_description()));
        }
        let useable = allow_preview_color && report.display.is_some_and(|d| d.in_gamut);
        let apply = ui.add_enabled(useable, egui::Button::new(tr("Use preview color (next sRGB paint color)")));
        #[cfg(test)]
        {
            self.apply_rect = Some(apply.rect);
        }
        if !useable {
            ui.small(tr("Requires exact in-sRGB numerical preview and an idle native sRGB paint canvas. No clipped-color, mask, non-sRGB profile, text or physical-material apply."));
        } else {
            ui.small(tr("Only your next sRGB brush color changes on explicit click, including existing RGB Live Oil. No paint is laid and no spectral or measured material is installed."));
        }
        if useable && apply.clicked() {
            return report.display.map(|d| d.rgb);
        }
        None
    }
}

fn field(ui: &mut Ui, name: &str, text: &mut String, bound: usize) -> bool {
    ui.label(name);
    ui.add(TextEdit::singleline(text).char_limit(bound).desired_width((ui.available_width() - 8.).max(80.))).changed()
}
fn choose<T: Copy + PartialEq>(ui: &mut Ui, id: &str, value: &mut T, items: &[T], label: impl Fn(T) -> &'static str) {
    ComboBox::from_id_salt(id).selected_text(label(*value)).show_ui(ui, |ui| {
        for &item in items {
            ui.selectable_value(value, item, label(item));
        }
    });
}
fn plot(ui: &mut Ui, background: &Spectrum, reflection: &Spectrum) {
    let (frame, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(40., 780.), 170.), Sense::hover());
    let r = Rect::from_min_max(frame.min + vec2(26., 10.), frame.max - vec2(10., 25.));
    let p = ui.painter().with_clip_rect(frame.intersect(ui.clip_rect()));
    let ink = ui.visuals().text_color();
    for y in [0., 0.25, 0.5, 0.75, 1.] {
        let at = r.bottom() - r.height() * y;
        p.line_segment([pos2(r.left(), at), pos2(r.right(), at)], Stroke::new(0.8, ink.gamma_multiply(0.25)));
        p.text(
            pos2(r.left() - 3., at),
            egui::Align2::RIGHT_CENTER,
            format!("{y:.2}"),
            egui::FontId::proportional(9.),
            ink,
        );
    }
    let x = |i: usize| r.left() + r.width() * i as f32 / (mix::N - 1) as f32;
    for (i, n) in [(0, "380"), (40, "580"), (80, "780 nm")] {
        p.text(pos2(x(i), r.bottom() + 4.), egui::Align2::CENTER_TOP, n, egui::FontId::proportional(10.), ink);
    }
    let curve = |samples: &Spectrum, stroke: Stroke| {
        for (i, (a, b)) in samples.iter().zip(samples.iter().skip(1)).enumerate() {
            let a = pos2(x(i), r.bottom() - r.height() * (*a as f32));
            let b = pos2(x(i + 1), r.bottom() - r.height() * (*b as f32));
            p.line_segment([a, b], stroke);
        }
    };
    curve(background, Stroke::new(1., ink.gamma_multiply(0.5)));
    curve(reflection, Stroke::new(2., Color32::from_rgb(88, 166, 218)));
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, OutputCommand, PointerButton, Pos2, RawInput};
    fn frame(
        ctx: &Context,
        p: &mut PigmentPanel,
        allow: bool,
        events: Vec<Event>,
    ) -> (Option<u32>, Vec<OutputCommand>) {
        let mut selected = None;
        let mut output = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 2400.))),
                events,
                ..Default::default()
            },
            |ui| selected = p.show(ui, allow),
        );
        let drew = !output.shapes.is_empty();
        output.textures_delta.clear();
        assert!(drew);
        (selected, output.platform_output.commands)
    }
    fn click(ctx: &Context, p: &mut PigmentPanel, allow: bool, r: Rect) -> (Option<u32>, Vec<OutputCommand>) {
        let at = r.center();
        let events = |pressed| {
            vec![
                Event::PointerMoved(at),
                Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ]
        };
        assert_eq!(frame(ctx, p, allow, events(true)).0, None);
        let result = frame(ctx, p, allow, events(false));
        let _ = frame(ctx, p, allow, vec![]);
        result
    }

    #[test]
    fn native_pigment_protocol_borrowed_warm_gates_and_exact_changed_admission() {
        let contexts = [Context::default(), Context::default()];
        for ctx in &contexts {
            crate::look::install_fonts_now(ctx);
            ctx.all_styles_mut(|s| s.animation_time = 0.);
            ctx.options_mut(|s| s.max_passes = std::num::NonZeroUsize::new(1).unwrap());
        }
        let mut panels = [PigmentPanel::default(), PigmentPanel::default()];
        panels[0].former_protocol_ownership = true;
        for p in &mut panels {
            p.calculate();
            assert!(p.report.is_some());
        }
        let initial = panels[1].protocol.clone();
        let sources = panels[1].pigments.clone();
        let report = panels[1].report.as_ref().unwrap().film.reflectance;
        let weights = panels[1].weights;
        let time = std::cell::Cell::new(0.);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1100., 2600.));
        let pair = |panels: &mut [PigmentPanel; 2], events: Vec<Event>| {
            time.set(time.get() + 1. / 60.);
            let out: [(egui::FullOutput, _, _, [usize; 2]); 2] = std::array::from_fn(|i| {
                DRAFT_PROTOCOL_OWNERS.with(|n| n.set([0, 0]));
                let mut output = contexts[i].run_ui(
                    RawInput {
                        screen_rect: Some(screen),
                        time: Some(time.get()),
                        events: events.clone(),
                        ..Default::default()
                    },
                    |ui| assert_eq!(panels[i].show(ui, true), None),
                );
                // Compare the real painter commands without a screen painter.
                let uploads = std::mem::take(&mut output.textures_delta.set);
                let frees = std::mem::take(&mut output.textures_delta.free);
                assert!(output.textures_delta.is_empty());
                (output, uploads, frees, DRAFT_PROTOCOL_OWNERS.with(std::cell::Cell::get))
            });
            let [(old, old_uploads, old_frees, old_work), (current, uploads, frees, now)] = out;
            assert_eq!(old.shapes, current.shapes);
            assert!(old_uploads == uploads, "actual pigment protocol texture upload commands");
            assert_eq!(old_frees, frees, "actual pigment protocol texture free commands");
            assert_eq!(old.platform_output.commands, current.platform_output.commands);
            let [a, b] = panels.each_ref();
            assert_eq!(a.protocol, b.protocol);
            assert_eq!((&a.medium, &a.method, a.confirmed, a.origin), (&b.medium, &b.method, b.confirmed, b.origin));
            assert_eq!(a.pigments, b.pigments);
            assert_eq!(
                (a.weights, a.thickness, &a.palette_depth, &a.status),
                (b.weights, b.thickness, &b.palette_depth, &b.status)
            );
            assert_eq!(a.report.as_ref().map(|r| r.film.reflectance), b.report.as_ref().map(|r| r.film.reflectance));
            (old_work, now)
        };
        let click = |panels: &mut [PigmentPanel; 2], at: Pos2| {
            let pointer = |pressed| {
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
            pair(panels, vec![Event::PointerMoved(at)]);
            pair(panels, pointer(true));
            pair(panels, pointer(false))
        };
        pair(&mut panels, vec![]);
        pair(&mut panels, vec![]);
        let at = panels[1].protocol_header_rect.unwrap().center();
        click(&mut panels, at);
        pair(&mut panels, vec![Event::PointerGone]);
        assert!(panels[1].protocol_accept_rect.is_some());
        let mut work = [0, 0];
        let bytes_per = MODEL_MEDIUM.len() + MODEL_METHOD.len();
        for _ in 0..120 {
            let ([old_count, old_bytes], new_work) = pair(&mut panels, vec![]);
            // One current-warning gate, four import buttons, two
            // palette readiness queries, one calculate gate, one basis
            // gate, and two former opened Apply candidate constructions.
            assert_eq!(old_count, 11);
            assert_eq!(old_bytes, old_count * bytes_per);
            assert_eq!(new_work, [0, 0]);
            work[0] += old_count;
            work[1] += old_bytes;
        }
        assert_eq!(work, [1_320, 109_560]);
        let same = &panels[1];
        assert_eq!(same.protocol, initial);
        assert_eq!(same.pigments, sources);
        assert_eq!(same.weights, weights);
        assert_eq!(same.report.as_ref().unwrap().film.reflectance, report);
        // A direct exact admission is a no-op too; no freshly constructed
        // Protocol may clear current sources, quantities or report.
        DRAFT_PROTOCOL_OWNERS.with(|n| n.set([0, 0]));
        panels[1].accept_protocol();
        assert_eq!(DRAFT_PROTOCOL_OWNERS.with(std::cell::Cell::get), [0, 0]);
        assert_eq!(panels[1].pigments, sources);
        assert_eq!(panels[1].report.as_ref().unwrap().film.reflectance, report);

        // The complete borrowed validation refuses invalid or unconfirmed
        // drafts, and normalized equivalent strings do not change owners.
        for p in &mut panels {
            p.medium = format!("\u{2003}{} ", MODEL_MEDIUM);
            p.method = format!(" {}\u{00a0}", MODEL_METHOD);
            p.confirmed = true;
            assert!(p.protocol_current());
            assert!(!p.can_apply_protocol());
        }
        pair(&mut panels, vec![]);
        for p in &mut panels {
            p.medium.clear();
            p.confirmed = true;
            assert!(!p.protocol_current());
            assert!(!p.can_apply_protocol());
            p.accept_protocol();
            assert_eq!(p.protocol, initial);
            assert_eq!(p.pigments, sources);
        }
        let (_, now) = pair(&mut panels, vec![]);
        assert_eq!(now, [0, 0]);
        for p in &mut panels {
            p.origin = Origin::DeclaredMeasured;
            p.medium = "  Whole constituent medium  ".into();
            p.method = "Declared measured geometry".into();
            p.confirmed = false;
            assert!(!p.can_apply_protocol());
        }
        let (_, now) = pair(&mut panels, vec![]);
        assert_eq!(now, [0, 0]);
        assert_eq!(panels[1].pigments, sources);
        let at = panels[1].protocol_confirm_rect.unwrap().center();
        let (_, now) = click(&mut panels, at);
        assert_eq!(now, [0, 0]);
        assert!(panels[1].confirmed);
        assert!(panels[1].can_apply_protocol());
        assert!(!panels[1].protocol_current());
        // Actual native Apply: only this accepted new declaration owns its
        // two labels and clears the old slot/quantity/preview owners.
        let at = panels[1].protocol_accept_rect.unwrap().center();
        let (_, admitted) = click(&mut panels, at);
        assert_eq!(admitted, [1, "Whole constituent medium".len() + "Declared measured geometry".len()]);
        let p = &panels[1];
        let owned = p.protocol.as_ref().unwrap();
        assert_eq!(owned.units(), Units::PerMillimeter);
        assert_eq!(owned.origin(), Origin::DeclaredMeasured);
        assert_eq!(owned.medium_state(), "Whole constituent medium");
        assert_eq!(owned.method_id(), "Declared measured geometry");
        assert!(p.protocol_current());
        assert!(!p.can_apply_protocol());
        assert!(p.pigments.iter().all(Option::is_none));
        assert_eq!(p.weights, [0.; SLOTS]);
        assert_eq!(p.thickness, 0.050);
        assert!(p.palette_depth.is_empty());
        assert!(p.report.is_none());
        assert!(p.prepared_palette().is_none());
        let (_, now) = pair(&mut panels, vec![]);
        assert_eq!(now, [0, 0]);
        eprintln!(
            "NATIVE PIGMENT EXACT BORROWED PROTOCOL WARM GATES AND CHANGED ADMISSION; FORMER OWNERS {} / {} LABEL BYTES, CURRENT ZERO",
            work[0], work[1]
        );
    }

    #[test]
    fn native_hiding_contrast_opt_in_preserves_calculated_mixture() {
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        let mut p = PigmentPanel::default();
        for _ in 0..3 {
            let _ = frame(&ctx, &mut p, true, vec![]);
        }
        let at = p.calculate_rect.unwrap();
        assert_eq!(click(&ctx, &mut p, true, at).0, None);
        let mixture = p.report.as_ref().unwrap().mixture.clone();
        let film = p.report.as_ref().unwrap().film.clone();
        let slots = p.pigments.clone();
        let weights = p.weights;
        let at = p.hiding.fixture_enable_rect().unwrap();
        assert_eq!(click(&ctx, &mut p, true, at).0, None);
        assert!(
            matches!(p.hiding.fixture_study().reach,mix::hiding_contrast::Reach::Bracket{first,..} if first.depth_milli==24500)
        );
        assert_eq!(p.report.as_ref().unwrap().mixture, mixture);
        assert_eq!(p.report.as_ref().unwrap().film, film);
        assert_eq!(p.pigments, slots);
        assert_eq!(p.weights, weights);
        assert!(p.prepared_palette().is_none());
    }

    #[test]
    #[ignore = "needs original local CIE D65 and 1931 2° files via PROCRAFT_PIGMENT_D65_CSV and PROCRAFT_PIGMENT_CMF_CSV"]
    fn native_hiding_contrast_real_cie_source_and_frozen_replacement() {
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        let mut p = PigmentPanel::default();
        let l = std::env::var_os("PROCRAFT_PIGMENT_D65_CSV").unwrap();
        let o = std::env::var_os("PROCRAFT_PIGMENT_CMF_CSV").unwrap();
        p.fixture_original_pair(std::path::Path::new(&l), std::path::Path::new(&o)).unwrap();
        let mut csv = String::from("wavelength_nm,k_virtual,s_virtual\n");
        for nm in mix::wavelengths() {
            csv.push_str(&format!("{nm},0,2\n"));
        }
        p.import_coefficients(0, "Uniform scattering fixture.csv", csv.as_bytes()).unwrap();
        p.weights = [1., 0., 0., 0.];
        p.changed();
        // This panel can be tall with verified-source descriptions open;
        // use a real sufficiently tall harness viewport.
        let run = |p: &mut PigmentPanel, events: Vec<Event>| {
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200., 4200.))),
                    events,
                    ..Default::default()
                },
                |ui| assert_eq!(p.show(ui, true), None),
            );
            out.textures_delta.clear();
            out
        };
        let click = |p: &mut PigmentPanel, r: Rect| {
            let at = r.center();
            let pointer = |pressed| {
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
            let _ = run(p, pointer(true));
            let out = run(p, pointer(false));
            let _ = run(p, vec![]);
            out
        };
        for _ in 0..3 {
            let _ = run(&mut p, vec![]);
        }
        let at = p.calculate_rect.unwrap();
        click(&mut p, at);
        let source = p.report.as_ref().unwrap().mixture.clone();
        let at = p.hiding.fixture_enable_rect().unwrap();
        click(&mut p, at);
        let at = p.hiding.fixture_current_rect().unwrap();
        click(&mut p, at);
        let at = p.hiding.fixture_evaluate_rect().unwrap();
        click(&mut p, at);
        let s = p.hiding.fixture_study().clone();
        let mix::hiding_contrast::Reach::Bracket { below, first } = s.reach else {
            panic!("actual source hiding bracket");
        };
        assert_eq!(first.depth_milli, below.depth_milli + 1);
        assert!((24500..=24501).contains(&first.depth_milli));
        assert!(first.meets && !below.meets && first.exact.is_none());
        assert_eq!(p.report.as_ref().unwrap().mixture, source);
        let copy = |p: &mut PigmentPanel| {
            let at = p.hiding.fixture_copy_rect().unwrap();
            click(p, at)
                .platform_output
                .commands
                .into_iter()
                .find_map(|c| match c {
                    OutputCommand::CopyText(t) => Some(t),
                    _ => None,
                })
                .unwrap()
        };
        let receipt = copy(&mut p);
        assert!(receipt.contains("Uniform scattering fixture.csv"));
        assert!(receipt.contains(p.light.as_ref().unwrap().receipt().sha256()));
        assert!(receipt.contains(p.observer.as_ref().unwrap().receipt().sha256()));
        p.import_coefficients(0, "Changed current source.csv", csv.as_bytes()).unwrap();
        assert!(p.report.is_none());
        let _ = run(&mut p, vec![]);
        let at = p.hiding.fixture_evaluate_rect().unwrap();
        click(&mut p, at);
        assert_eq!(p.hiding.fixture_study(), &s);
        assert_eq!(copy(&mut p), receipt);
    }

    #[test]
    fn native_mass_volume_basis_opt_in_preserves_main_mixture() {
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut p = PigmentPanel::default();
        for _ in 0..3 {
            assert_eq!(frame(&ctx, &mut p, true, vec![]).0, None);
        }
        let at = p.calculate_rect.unwrap();
        assert_eq!(click(&ctx, &mut p, true, at).0, None);
        let slots = p.pigments.clone();
        let weights = p.weights;
        let original = p.report.as_ref().unwrap().mixture.clone();
        let film = p.report.as_ref().unwrap().film.clone();
        let at = p.basis.fixture_enable_rect().unwrap();
        assert_eq!(click(&ctx, &mut p, true, at).0, None);
        for _ in 0..4 {
            assert_eq!(frame(&ctx, &mut p, true, vec![]).0, None);
        }
        let basis = p.basis.fixture_study();
        assert_eq!(basis.mass_as_volume_proxy.parts.values(), [1, 1]);
        assert_eq!(basis.density_converted.parts.values(), [2, 1]);
        assert_eq!(p.pigments, slots);
        assert_eq!(p.weights, weights);
        assert_eq!(p.report.as_ref().unwrap().mixture, original);
        assert_eq!(p.report.as_ref().unwrap().film, film);
        assert!(p.prepared_palette().is_none());
    }

    #[test]
    fn native_lifetime_gate_route_preserves_spectral_pigment_owner() {
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut p = PigmentPanel::default();
        for _ in 0..3 {
            assert_eq!(frame(&ctx, &mut p, true, vec![]).0, None);
        }
        let r = p.calculate_rect.unwrap();
        assert_eq!(click(&ctx, &mut p, true, r).0, None);
        let slots = p.pigments.clone();
        let protocol = p.protocol.clone();
        let weights = p.weights;
        let film = p.report.as_ref().unwrap().film.clone();
        assert!(p.fluorescence.evidence().0.is_none());
        let r = p.lifetime.fixture_enable_rect().unwrap();
        assert_eq!(click(&ctx, &mut p, true, r).0, None);
        for _ in 0..4 {
            assert_eq!(frame(&ctx, &mut p, true, vec![]).0, None);
        }
        assert_eq!(p.lifetime.fixture_report(), mix::fluorescence_lifetime::evaluate(Default::default()).unwrap());
        assert_eq!(p.pigments, slots);
        assert_eq!(p.protocol, protocol);
        assert_eq!(p.weights, weights);
        assert_eq!(p.report.as_ref().unwrap().film, film);
        assert!(p.prepared_palette().is_none());
        assert!(p.fluorescence.evidence().0.is_none());
    }

    #[test]
    fn native_inverse_conditioning_collapsed_route_preserves_pigment_owner() {
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut p = PigmentPanel::default();
        for _ in 0..3 {
            assert_eq!(frame(&ctx, &mut p, true, vec![]).0, None);
        }
        let r = p.calculate_rect.unwrap();
        assert_eq!(click(&ctx, &mut p, true, r).0, None);
        let contents = p.pigments.clone();
        let weights = p.weights;
        let protocol = p.protocol.clone();
        let before = p.report.as_ref().unwrap().film.clone();
        assert!(p.conditioning.fixture_report().is_none());
        let r = p.conditioning_rect.unwrap();
        assert_eq!(click(&ctx, &mut p, true, r).0, None);
        for _ in 0..12 {
            assert_eq!(frame(&ctx, &mut p, true, vec![]).0, None);
        }
        let r = p.conditioning.evaluate_rect.unwrap();
        assert_eq!(click(&ctx, &mut p, true, r).0, None);
        assert_eq!(p.conditioning.fixture_report().unwrap().bands.len(), mix::N);
        assert_eq!(p.pigments, contents);
        assert_eq!(p.weights, weights);
        assert_eq!(p.protocol, protocol);
        assert_eq!(p.report.as_ref().unwrap().film, before);
        assert!(p.prepared_palette().is_none());
    }

    #[test]
    fn native_finite_backing_layer_route_preserves_independent_mixture_owner() {
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut p = PigmentPanel::default();
        for _ in 0..3 {
            assert_eq!(frame(&ctx, &mut p, true, vec![]).0, None);
        }
        let r = p.calculate_rect.unwrap();
        assert_eq!(click(&ctx, &mut p, true, r).0, None);
        let slots = p.pigments.clone();
        let weights = p.weights;
        let protocol = p.protocol.clone();
        let thickness = p.thickness;
        let film = p.report.as_ref().unwrap().film.clone();
        assert!(p.finite_backing_panel.fixture_study().is_none());
        let r = p.finite_backing_rect.unwrap();
        assert_eq!(click(&ctx, &mut p, true, r).0, None);
        for _ in 0..12 {
            assert_eq!(frame(&ctx, &mut p, true, vec![]).0, None);
        }
        let r = p.finite_backing_panel.evaluate_rect.unwrap();
        assert_eq!(click(&ctx, &mut p, true, r).0, None);
        assert_eq!(p.finite_backing_panel.fixture_study().unwrap().bands.len(), mix::N);
        let ground = backing_layers::GroundRef::current(p.ground_mode, p.ideal_ground, p.ground.as_ref());
        assert!(p.finite_backing_panel.fixture_current(p.protocol_current(), &p.pigments, ground));
        assert_eq!(p.pigments, slots);
        assert_eq!(p.weights, weights);
        assert_eq!(p.protocol, protocol);
        assert_eq!(p.thickness, thickness);
        assert_eq!(p.report.as_ref().unwrap().film, film);
        assert!(p.prepared_palette().is_none());
        p.ideal_ground = 0.23;
        p.changed();
        let _ = frame(&ctx, &mut p, true, vec![]);
        let ground = backing_layers::GroundRef::current(p.ground_mode, p.ideal_ground, p.ground.as_ref());
        assert!(!p.finite_backing_panel.fixture_current(p.protocol_current(), &p.pigments, ground));
        assert_eq!(p.finite_backing_panel.fixture_study().unwrap().bands.len(), mix::N);
    }

    fn fake_light() -> Vec<u8> {
        let mut s = String::from("wavelength_nm,relative_spd\n");
        for nm in mix::wavelengths() {
            s.push_str(&format!("{nm},1\n"));
        }
        s.into_bytes()
    }
    fn fake_observer() -> Vec<u8> {
        let mut s = String::from("wavelength_nm,x_bar,y_bar,z_bar\n");
        for nm in mix::wavelengths() {
            s.push_str(&format!("{nm},1,1,1\n"));
        }
        s.into_bytes()
    }
    #[test]
    fn spectral_pigment_receipt_number_roundtrips_exact_finite_values() {
        assert_eq!(receipt_number(0.), "0");
        assert_eq!(receipt_number(-0.), "-0");
        assert_eq!(receipt_number(1e-16), "1e-16");
        assert_eq!(format!("{:.15}", 1e-16).parse::<f64>().unwrap(), 0.);
        assert_eq!(format!("{:.12}", 1e-13).parse::<f64>().unwrap(), 0.);
        for n in [
            0.,
            -0.,
            1e-16,
            1.0000000000000002e-16,
            1.2345678901234567,
            f64::from_bits(1),
            f64::MIN_POSITIVE,
            1e6,
            f64::MAX,
        ] {
            let text = receipt_number(n);
            assert_eq!(text.parse::<f64>().unwrap().to_bits(), n.to_bits());
        }
        assert!(receipt_number(f64::from_bits(1)).len() < 16);
        eprintln!("NATIVE PIGMENT EXACT NUMERIC RECEIPT POSITIVE AND TRUE ZERO EXECUTED");
    }

    #[test]
    fn native_pigment_backing_exact_selection_confirmation_and_refused_replacement() {
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        let mut p = PigmentPanel::default();
        let csv = |value: &str| {
            let mut t = String::from("wavelength_nm,reflectance_fraction\n");
            for nm in mix::wavelengths() {
                t.push_str(&format!("{nm},{value}\n"));
            }
            t.into_bytes()
        };
        let a = csv("0.25");
        let b = csv("0.75");
        let c = csv("0.5");
        let sha_a = "dd2340c08cfefceda93c32efc50c0a75758ffbef3fbaccd06f25c65668e89a09";
        let sha_b = "a25eaa7296408c86f04c950f33364aeef9720201e676fdff8cafa22e5741f8c8";
        let sha_c = "d4434c1c60e93bda90918eaaea1a24cfcb73d73e5b642f2ba9820eb1508b2f93";
        let select = |p: &mut PigmentPanel, bytes: &[u8]| {
            p.stage_ground_choice(Some(Ok(("Same support.csv".into(), bytes.to_vec())))).unwrap().unwrap()
        };
        let settle = |p: &mut PigmentPanel| {
            for _ in 0..14 {
                assert_eq!(frame(&ctx, p, true, vec![]).0, None);
            }
        };
        let copy = |p: &mut PigmentPanel| {
            let at = p.copy_rect.unwrap();
            click(&ctx, p, true, at)
                .1
                .into_iter()
                .find_map(|c| match c {
                    OutputCommand::CopyText(t) => Some(t),
                    _ => None,
                })
                .unwrap()
        };
        let calculate = |p: &mut PigmentPanel| {
            settle(p);
            let at = p.calculate_rect.unwrap();
            assert_eq!(click(&ctx, p, true, at).0, None);
        };
        let confirm = |p: &mut PigmentPanel| {
            settle(p);
            let at = p.ground_confirm_rect.unwrap();
            assert_eq!(click(&ctx, p, true, at).0, None);
        };
        let import = |p: &mut PigmentPanel| {
            settle(p);
            let at = p.ground_import_rect.unwrap();
            assert_eq!(click(&ctx, p, true, at).0, None);
        };
        p.ground_geometry = Geometry::FortyFive0;
        p.ground_uv = Uv::Controlled;
        p.ground_setup = "Actual authored support setup".into();
        p.ground_origin = MeasureOrigin::Synthetic;
        settle(&mut p);
        let at = p.ground_header_rect.unwrap();
        click(&ctx, &mut p, true, at);
        select(&mut p, &a);
        settle(&mut p);
        assert_eq!(p.ground_pending.as_ref().unwrap().sha256, sha_a);
        assert!(p.ground_pending.as_ref().unwrap().confirmation.is_none());
        import(&mut p);
        assert!(p.ground.is_none());
        confirm(&mut p);
        assert!(p.ground_pending.as_ref().unwrap().confirmation.is_some());
        import(&mut p);
        assert!(p.ground_pending.is_none());
        assert_eq!(p.ground.as_ref().unwrap().receipt().sha256(), sha_a);
        calculate(&mut p);
        let old = p.ground.clone().unwrap();
        let old_film = p.report.as_ref().unwrap().film.clone();
        let receipt = copy(&mut p);
        assert!(receipt.contains(sha_a));
        // New bytes with identical name and admitted declaration need
        // fresh confirmation. Even an unsuccessful import leaves the
        // actual main report and existing admitted backing unchanged.
        select(&mut p, &b);
        assert_eq!(p.ground_pending.as_ref().unwrap().sha256, sha_b);
        import(&mut p);
        assert_eq!(p.ground.as_ref(), Some(&old));
        assert_eq!(p.report.as_ref().unwrap().film, old_film);
        assert_eq!(copy(&mut p), receipt);
        confirm(&mut p);
        // Direct declaration edit before any UI frame cannot slip past
        // the import owner's exact method comparison.
        p.ground_setup = "Different authored setup".into();
        assert!(p.import_ground().is_err());
        assert!(p.ground_pending.as_ref().unwrap().confirmation.is_none());
        assert_eq!(copy(&mut p), receipt);
        confirm(&mut p);
        assert!(p.stage_ground_choice(None).is_none()); // Native chooser cancellation.
        assert!(p.ground_pending.as_ref().unwrap().confirmation.is_some());
        assert_eq!(p.ground_pending.as_ref().unwrap().sha256, sha_b);
        // Further source selection consumes the reviewed byte identity.
        select(&mut p, &c);
        assert_eq!(p.ground_pending.as_ref().unwrap().sha256, sha_c);
        assert!(p.ground_pending.as_ref().unwrap().confirmation.is_none());
        assert!(p.import_ground().is_err());
        settle(&mut p);
        let at = p.ground_discard_rect.unwrap();
        click(&ctx, &mut p, true, at);
        assert!(p.ground_pending.is_none());
        assert_eq!(copy(&mut p), receipt);
        select(&mut p, &b);
        confirm(&mut p);
        let failed = p.stage_ground_choice(Some(Err("fixture read refusal".into()))).unwrap();
        assert!(failed.is_err() && p.ground_pending.is_none());
        assert_eq!(copy(&mut p), receipt);
        select(&mut p, b"wavelength_nm,reflectance_fraction\n380,0.75\n");
        confirm(&mut p);
        import(&mut p);
        assert!(p.ground_pending.as_ref().unwrap().confirmation.is_none());
        assert_eq!(p.ground.as_ref(), Some(&old));
        assert_eq!(copy(&mut p), receipt);
        select(&mut p, &b);
        confirm(&mut p);
        import(&mut p);
        assert!(p.ground_pending.is_none() && p.report.is_none());
        assert_eq!(p.ground.as_ref().unwrap().receipt().sha256(), sha_b);
        assert_eq!(p.ground.as_ref().unwrap().values()[0], 0.75);
        assert_eq!(p.ground.as_ref().unwrap().method().setup(), "Different authored setup");
        calculate(&mut p);
        let replacement = copy(&mut p);
        assert!(replacement.contains(sha_b) && !replacement.contains(sha_a));
        assert_ne!(p.report.as_ref().unwrap().film, old_film);
    }

    #[test]
    fn native_pigment_backing_setup_complete_edit_confirmation_and_ime() {
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        let mut p = PigmentPanel::default();
        let csv = |value: &str| {
            let mut text = String::from("wavelength_nm,reflectance_fraction\n");
            for nm in mix::wavelengths() {
                text.push_str(&format!("{nm},{value}\n"));
            }
            text.into_bytes()
        };
        let settle = |p: &mut PigmentPanel| {
            for _ in 0..14 {
                assert_eq!(frame(&ctx, p, true, vec![]).0, None);
            }
        };
        let key = |pressed| Event::Key {
            key: egui::Key::A,
            physical_key: Some(egui::Key::A),
            pressed,
            repeat: false,
            modifiers: Modifiers { ctrl: true, command: true, ..Modifiers::NONE },
        };
        let select_all = |p: &mut PigmentPanel| {
            let at = p.ground_setup_rect.unwrap();
            assert_eq!(click(&ctx, p, true, at).0, None);
            let _ = frame(&ctx, p, true, vec![key(true), key(false)]);
        };
        let confirm = |p: &mut PigmentPanel| {
            settle(p);
            let at = p.ground_confirm_rect.unwrap();
            assert_eq!(click(&ctx, p, true, at).0, None);
        };
        let import = |p: &mut PigmentPanel| {
            settle(p);
            let at = p.ground_import_rect.unwrap();
            assert_eq!(click(&ctx, p, true, at).0, None);
        };
        let copy = |p: &mut PigmentPanel| {
            settle(p);
            let at = p.copy_rect.unwrap();
            click(&ctx, p, true, at)
                .1
                .into_iter()
                .find_map(|c| match c {
                    OutputCommand::CopyText(text) => Some(text),
                    _ => None,
                })
                .expect("actual admitted mixture clipboard")
        };
        let prefix = "界".repeat(96);
        let too_long_a = format!("{prefix}甲");
        let too_long_b = format!("{prefix}乙");
        assert_ne!(too_long_a, too_long_b);
        assert_eq!(prefix.chars().count(), 96);
        assert_eq!(prefix.len(), 288);
        assert_eq!(too_long_a.chars().take(96).collect::<String>(), prefix);
        assert_eq!(too_long_b.chars().take(96).collect::<String>(), prefix);
        p.ground_geometry = Geometry::FortyFive0;
        p.ground_uv = Uv::Controlled;
        p.ground_setup = prefix.clone();
        p.ground_origin = MeasureOrigin::Synthetic;
        let a = csv("0.25");
        let b = csv("0.75");
        p.stage_ground_choice(Some(Ok(("Support.csv".into(), a)))).unwrap().unwrap();
        p.confirm_ground().unwrap();
        p.import_ground().unwrap();
        p.calculate();
        let admitted = p.ground.clone().unwrap();
        let previous = p.report.as_ref().unwrap().film.clone();
        settle(&mut p);
        let at = p.ground_header_rect.unwrap();
        assert_eq!(click(&ctx, &mut p, true, at).0, None);
        p.stage_ground_choice(Some(Ok(("Support.csv".into(), b)))).unwrap().unwrap();
        let saved = copy(&mut p);
        confirm(&mut p);
        assert!(p.ground_pending.as_ref().unwrap().confirmation.is_some());
        select_all(&mut p);
        let id = p.ground_setup_id.unwrap();
        let selected = TextEdit::load_state(&ctx, id).unwrap().cursor.char_range().unwrap();
        assert!(!selected.is_empty());
        // Distinct full identifiers must not both admit their shared
        // 96-scalar prefix. Native text and selection survive rejection.
        for token in [&too_long_a, &too_long_b] {
            assert_eq!(frame(&ctx, &mut p, true, vec![Event::Paste(token.clone())]).0, None);
            assert_eq!(p.ground_setup, prefix);
            assert_eq!(p.ground_setup_refusal, Some(SetupRefusal::Length));
            assert_eq!(TextEdit::load_state(&ctx, id).unwrap().cursor.char_range(), Some(selected));
            assert!(p.ground_pending.as_ref().unwrap().confirmation.is_none());
            assert!(p.confirm_ground().is_err() && p.import_ground().is_err());
            assert_eq!(p.ground.as_ref(), Some(&admitted));
            assert_eq!(p.report.as_ref().unwrap().film, previous);
        }
        let _ = frame(&ctx, &mut p, true, vec![Event::Paste("instrument\tsetup".into())]);
        assert_eq!(p.ground_setup, prefix);
        assert_eq!(p.ground_setup_refusal, Some(SetupRefusal::Control));
        confirm(&mut p);
        import(&mut p);
        assert!(p.ground_pending.as_ref().unwrap().confirmation.is_none());
        assert_eq!(copy(&mut p), saved);

        let corrected = "語".repeat(96);
        select_all(&mut p);
        let _ = frame(&ctx, &mut p, true, vec![Event::Paste(corrected.clone())]);
        assert_eq!(p.ground_setup, corrected);
        assert!(p.ground_setup_refusal.is_none() && p.ground_setup_ready());
        assert!(p.ground_pending.as_ref().unwrap().confirmation.is_none());
        confirm(&mut p);
        assert_eq!(p.ground_pending.as_ref().unwrap().confirmation.as_ref().unwrap().method.setup(), corrected);
        select_all(&mut p);
        let _ = frame(
            &ctx,
            &mut p,
            true,
            vec![Event::Ime(egui::ImeEvent::Preedit { text: "valid-looking draft".into(), active_range_chars: None })],
        );
        assert_eq!(p.ground_setup, "valid-looking draft");
        assert!(p.ground_setup_composition.is_some());
        assert!(p.ground_pending.as_ref().unwrap().confirmation.is_none());
        assert!(p.ground_method().is_err() && p.confirm_ground().is_err() && p.import_ground().is_err());
        let _ = frame(&ctx, &mut p, true, vec![Event::Ime(egui::ImeEvent::Commit(too_long_b))]);
        assert_eq!(p.ground_setup, corrected);
        assert_eq!(p.ground_setup_refusal, Some(SetupRefusal::Length));
        assert!(p.ground_setup_composition.is_none());
        assert!(p.ground_pending.as_ref().unwrap().confirmation.is_none());
        assert_eq!(copy(&mut p), saved);

        // A successful complete commit is merely a new draft. A cancelled
        // preedit restores it, but never resurrects source confirmation.
        select_all(&mut p);
        let _ = frame(&ctx, &mut p, true, vec![Event::Paste(corrected.clone())]);
        assert!(p.ground_setup_ready());
        confirm(&mut p);
        assert!(p.ground_pending.as_ref().unwrap().confirmation.is_some());
        select_all(&mut p);
        let _ = frame(
            &ctx,
            &mut p,
            true,
            vec![Event::Ime(egui::ImeEvent::Preedit { text: "cancel this".into(), active_range_chars: None })],
        );
        let _ = frame(
            &ctx,
            &mut p,
            true,
            vec![Event::Ime(egui::ImeEvent::Preedit { text: String::new(), active_range_chars: None })],
        );
        assert_eq!(p.ground_setup, corrected);
        assert!(p.ground_setup_ready());
        assert!(p.ground_pending.as_ref().unwrap().confirmation.is_none());
        assert_eq!(copy(&mut p), saved);
        confirm(&mut p);
        select_all(&mut p);
        let _ = frame(
            &ctx,
            &mut p,
            true,
            vec![Event::Ime(egui::ImeEvent::Preedit {
                text: "another cancelled draft".into(),
                active_range_chars: None,
            })],
        );
        let _ = frame(&ctx, &mut p, true, vec![Event::Ime(egui::ImeEvent::Commit(String::new()))]);
        assert_eq!(p.ground_setup, corrected);
        assert!(p.ground_setup_ready());
        assert!(p.ground_pending.as_ref().unwrap().confirmation.is_none());
        confirm(&mut p);
        select_all(&mut p);
        let _ = frame(
            &ctx,
            &mut p,
            true,
            vec![Event::Ime(egui::ImeEvent::Preedit { text: "complete this".into(), active_range_chars: None })],
        );
        let _ = frame(&ctx, &mut p, true, vec![Event::Ime(egui::ImeEvent::Commit(corrected.clone()))]);
        assert_eq!(p.ground_setup, corrected);
        assert!(p.ground_setup_ready());
        assert!(p.ground_pending.as_ref().unwrap().confirmation.is_none());
        assert_eq!(copy(&mut p), saved);
        confirm(&mut p);
        p.ground_origin = MeasureOrigin::Declared;
        assert!(p.import_ground().is_err(), "origin changed after exact selected-source confirmation");
        assert_eq!(copy(&mut p), saved);
        confirm(&mut p);
        import(&mut p);
        assert!(p.ground_pending.is_none() && p.report.is_none());
        let new = p.ground.as_ref().unwrap();
        assert_eq!(new.values()[0], 0.75);
        assert_eq!(new.method().setup(), corrected);
        assert_eq!(new.origin(), MeasureOrigin::Declared);
        assert_eq!(new.receipt().sha256(), "a25eaa7296408c86f04c950f33364aeef9720201e676fdff8cafa22e5741f8c8");
        assert_ne!(new, &admitted);
        p.calculate();
        let current = copy(&mut p);
        assert!(current.contains("a25eaa7296408c86f04c950f33364aeef9720201e676fdff8cafa22e5741f8c8"));
        assert!(!current.contains("dd2340c08cfefceda93c32efc50c0a75758ffbef3fbaccd06f25c65668e89a09"));
        assert_ne!(p.report.as_ref().unwrap().film, previous);
        eprintln!("NATIVE BACKING COMPLETE UNICODE SETUP PASTE IME AND ONE-USE DECLARATION EXECUTED");
    }

    #[test]
    fn native_pigment_dormant_slot_replacement_preserves_solo_and_calculated_receipt() {
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        let mut p = PigmentPanel::default();
        let mut csv = String::from("wavelength_nm,k_virtual,s_virtual\n");
        for nm in mix::wavelengths() {
            csv.push_str(&format!("{nm},0.25,1.5\n"));
        }
        let calculate = |p: &mut PigmentPanel| {
            for _ in 0..3 {
                let _ = frame(&ctx, p, true, vec![]);
            }
            let r = p.calculate_rect.unwrap();
            assert_eq!(click(&ctx, p, true, r).0, None);
        };
        let copy = |p: &mut PigmentPanel| {
            for _ in 0..2 {
                let _ = frame(&ctx, p, true, vec![]);
            }
            let r = p.copy_rect.unwrap();
            click(&ctx, p, true, r)
                .1
                .into_iter()
                .find_map(|c| match c {
                    OutputCommand::CopyText(t) => Some(t),
                    _ => None,
                })
                .unwrap()
        };
        for _ in 0..3 {
            let _ = frame(&ctx, &mut p, true, vec![]);
        }
        let r = p.solo_rects[1].unwrap();
        assert_eq!(click(&ctx, &mut p, true, r).0, None);
        assert_eq!(p.weights, [0., 1., 0., 0.]);
        calculate(&mut p);
        let initial = p.report.as_ref().unwrap();
        let mixture = initial.mixture.clone();
        let film = initial.film.clone();
        let receipt = copy(&mut p);
        assert!(receipt.contains("Evaluated source slot 2: original virtual snapshot V1, profile 1"));
        assert!(!receipt.contains("Evaluated source slot 4:"));
        let old = p.pigments[3].clone();
        let refused = p.import_coefficients(3, "Rejected", b"not a table");
        assert!(refused.is_err());
        assert_eq!(p.pigments[3], old);
        assert_eq!(p.weights, [0., 1., 0., 0.]);
        assert_eq!(copy(&mut p), receipt);
        p.import_coefficients(3, "New dormant source.csv", csv.as_bytes()).unwrap();
        assert_ne!(p.pigments[3], old);
        assert_eq!(p.weights, [0., 1., 0., 0.]);
        assert_eq!(p.report.as_ref().unwrap().mixture, mixture);
        assert_eq!(p.report.as_ref().unwrap().film, film);
        assert_eq!(copy(&mut p), receipt);
        calculate(&mut p);
        assert_eq!(p.report.as_ref().unwrap().mixture, mixture);
        assert_eq!(p.report.as_ref().unwrap().film, film);
        assert_eq!(copy(&mut p), receipt);
        // Genuinely empty slot initialization remains distinct. Clear the
        // dormant first slot using its real native source action.
        let r = p.clear_slot_rect.unwrap();
        assert_eq!(click(&ctx, &mut p, true, r).0, None);
        assert!(p.pigments[0].is_none());
        p.import_coefficients(0, "First admission into empty slot.csv", csv.as_bytes()).unwrap();
        assert_eq!(p.weights, [1., 1., 0., 0.]);
        assert!(p.report.is_none());
        calculate(&mut p);
        assert!(copy(&mut p).contains("Evaluated source slot 1: exact admitted coefficient CSV"));
        // A genuine active replacement leaves the authored nonzero weight
        // intact but invalidates the previous optical result.
        p.import_coefficients(1, "Active replacement.csv", csv.as_bytes()).unwrap();
        assert_eq!(p.weights, [1., 1., 0., 0.]);
        assert!(p.report.is_none());
    }

    #[test]
    fn native_pigment_mixture_frozen_positive_slot_csv_identity_equal_numbers() {
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        let mut p = PigmentPanel::default();
        // Two different original CSV byte encodings, exactly equal parsed
        // K/S, source labels and protocol; the third remains zero-volume.
        let csv = |k: &str, s: &str| {
            let mut t = String::from("wavelength_nm,k_virtual,s_virtual\n");
            for nm in mix::wavelengths() {
                t.push_str(&format!("{nm},{k},{s}\n"));
            }
            t
        };
        let a = csv("1", "3");
        let b = csv("1.0", "3.0");
        let other = csv("2", "5");
        let sha_a = "378755005a7be8d5ceb7d45ad2f2f60ea40e243ccf566e367b771420c35aa364";
        let sha_b = "f3fbb9c30f582f0c83c2868d36c4e8693c012c4b710640c66adcd34401415df7";
        let sha_other = "6313c7efed13cf307cc4f98d65e7e5cc3ddd549917448b63b820e41513638513";
        assert_eq!((a.len(), b.len(), other.len()), (682, 1006, 682));
        p.import_coefficients(1, "Same coefficient.csv", a.as_bytes()).unwrap();
        p.import_coefficients(2, "Noncontributing.csv", other.as_bytes()).unwrap();
        p.weights = [0., 2., 0., 3.];
        p.changed();
        let evaluate = |p: &mut PigmentPanel| {
            for _ in 0..3 {
                assert_eq!(frame(&ctx, p, true, vec![]).0, None);
            }
            let at = p.calculate_rect.unwrap();
            assert_eq!(click(&ctx, p, true, at).0, None);
        };
        let copy = |p: &mut PigmentPanel| -> String {
            let at = p.copy_rect.unwrap();
            let (applied, commands) = click(&ctx, p, true, at);
            assert_eq!(applied, None);
            commands
                .into_iter()
                .find_map(|c| match c {
                    OutputCommand::CopyText(s) => Some(s),
                    _ => None,
                })
                .expect("actual native mixture clipboard")
        };
        let visible = |p: &mut PigmentPanel, token: &str| {
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 2400.))),
                    ..Default::default()
                },
                |ui| assert_eq!(p.show(ui, true), None),
            );
            let found = out.shapes.iter().any(|s| match &s.shape {
                egui::Shape::Text(t) => {
                    t.galley.text().contains(token) && s.clip_rect.contains(t.pos + t.galley.size() / 2.)
                }
                _ => false,
            });
            out.textures_delta.clear();
            found
        };
        evaluate(&mut p);
        let r = p.report.as_ref().unwrap();
        assert_eq!(
            r.sources,
            [
                EvaluatedSource { slot: 1, kind: EvaluatedSourceKind::Csv { bytes: 682, sha256: sha_a.into() } },
                EvaluatedSource { slot: 3, kind: EvaluatedSourceKind::VirtualSnapshotV1 { profile: 3 } },
            ]
        );
        let old_mix = r.mixture.clone();
        let old_film = r.film.clone();
        assert!(visible(&mut p, sha_a));
        assert!(!visible(&mut p, sha_other));
        let first = copy(&mut p);
        assert!(first.contains(&format!(
            "Evaluated source slot 2: exact admitted coefficient CSV (682 bytes, SHA-256 {sha_a})\n"
        )));
        assert!(first.contains("Evaluated source slot 4: original virtual snapshot V1, profile 3\n"));
        assert!(!first.contains("Evaluated source slot 3:"));
        assert!(!first.contains(sha_other));
        let old_slot = p.pigments[1].clone();
        let invalid = p.import_coefficients(1, "Replacement.csv", b"wavelength_nm,k_virtual,s_virtual\n380,1,3\n");
        assert!(invalid.is_err());
        p.notice(invalid);
        assert_eq!(p.pigments[1], old_slot);
        assert_eq!(p.report.as_ref().unwrap().film, old_film);
        assert!(visible(&mut p, sha_a));
        assert_eq!(copy(&mut p), first);
        // Replacement is valid and changes actual source bytes without
        // altering any accepted pigment number or display name.
        p.import_coefficients(1, "Same coefficient.csv", b.as_bytes()).unwrap();
        assert!(p.report.is_none());
        evaluate(&mut p);
        let r = p.report.as_ref().unwrap();
        assert_eq!(r.mixture, old_mix);
        assert_eq!(r.film, old_film);
        assert_eq!(
            r.sources,
            [
                EvaluatedSource { slot: 1, kind: EvaluatedSourceKind::Csv { bytes: 1006, sha256: sha_b.into() } },
                EvaluatedSource { slot: 3, kind: EvaluatedSourceKind::VirtualSnapshotV1 { profile: 3 } },
            ]
        );
        assert!(visible(&mut p, sha_b));
        assert!(!visible(&mut p, sha_a));
        let second = copy(&mut p);
        assert_ne!(first, second);
        assert!(second.contains(&format!(
            "Evaluated source slot 2: exact admitted coefficient CSV (1006 bytes, SHA-256 {sha_b})\n"
        )));
        assert!(!second.contains(sha_a) && !second.contains(sha_other));
        let numeric_rows = |t: &str| {
            t.lines().filter(|l| !l.starts_with("Evaluated source slot ")).map(str::to_owned).collect::<Vec<_>>()
        };
        assert_eq!(numeric_rows(&first), numeric_rows(&second));
        // Now both numerically equal same-name sources contribute, in
        // noncontiguous slots rather than being collapsed by name/value.
        p.import_coefficients(3, "Same coefficient.csv", a.as_bytes()).unwrap();
        evaluate(&mut p);
        let r = p.report.as_ref().unwrap();
        assert_eq!(r.mixture.components()[0].pigment, r.mixture.components()[1].pigment);
        assert!(visible(&mut p, sha_a));
        assert!(visible(&mut p, sha_b));
        let third = copy(&mut p);
        assert!(third.contains(&format!(
            "Evaluated source slot 2: exact admitted coefficient CSV (1006 bytes, SHA-256 {sha_b})\n"
        )));
        assert!(third.contains(&format!(
            "Evaluated source slot 4: exact admitted coefficient CSV (682 bytes, SHA-256 {sha_a})\n"
        )));
        assert!(!third.contains(sha_other));
        assert!(p.prepared_palette().is_none());
    }

    #[test]
    fn native_spectral_pigment_subnormal_weighted_mixture_exact_coefficients_receipts_and_copy() {
        use std::fmt::Write as _;
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        let mut p = PigmentPanel::default();
        let m = f64::from_bits(1);
        let largest = f64::MIN_POSITIVE.next_down();
        let mut a = String::from("wavelength_nm,k_virtual,s_virtual\n");
        let mut b = String::from("wavelength_nm,k_virtual,s_virtual\n");
        let mut dormant = String::from("wavelength_nm,k_virtual,s_virtual\n");
        for (i, nm) in mix::wavelengths().into_iter().enumerate() {
            let (ak, as_, bk, bs) = match i % 6 {
                0 => (m, m, m, m),
                1 => (m, 5. * m, 5. * m, m),
                2 => (largest, largest, largest, largest),
                3 => (0.25, m, 0.75, m),
                4 => (m, 2., 0., 4.),
                _ => (0., 0., 0., 0.),
            };
            let _ = writeln!(a, "{nm},{ak:.17e},{as_:.17e}");
            let _ = writeln!(b, "{nm},{bk:.17e},{bs:.17e}");
            let _ = writeln!(dormant, "{nm},100,100");
        }
        p.import_coefficients(0, "Minimum represented source A", a.as_bytes()).unwrap();
        p.import_coefficients(1, "Dormant source", dormant.as_bytes()).unwrap();
        p.import_coefficients(2, "Minimum represented source B", b.as_bytes()).unwrap();
        p.weights = [1., 0., 1., 0.];
        p.thickness = 1.;
        p.ideal_ground = 0.;
        p.changed();
        let sources = p.pigments.clone();
        let before = p.weights;
        for _ in 0..3 {
            assert_eq!(frame(&ctx, &mut p, true, vec![]).0, None);
        }
        let at = p.calculate_rect.unwrap();
        assert_eq!(click(&ctx, &mut p, true, at).0, None);
        let report = p.report.as_ref().expect("actual native mixture including admitted tiny sources");
        let expected = |i: usize| match i % 6 {
            0 => [m, m],
            1 => [3. * m, 3. * m],
            2 => [largest, largest],
            3 => [0.5, m],
            4 => [0., 3.],
            _ => [0., 0.],
        };
        let c = report.mixture.coefficients();
        for i in 0..mix::N {
            assert_eq!([c.absorption()[i], c.scattering()[i]].map(f64::to_bits), expected(i).map(f64::to_bits));
        }
        assert_eq!(report.mixture.components().len(), 2);
        assert_eq!(report.sources.iter().map(|s| s.slot).collect::<Vec<_>>(), vec![0, 2]);
        assert_eq!(&report.mixture.components()[0].pigment, sources[0].as_ref().unwrap().pigment());
        assert_eq!(&report.mixture.components()[1].pigment, sources[2].as_ref().unwrap().pigment());
        assert_eq!(report.mixture.components()[0].volume_fraction, 0.5);
        assert_eq!(report.mixture.components()[1].volume_fraction, 0.5);
        assert!(report.mixture.coefficients().infinite_reflectance()[0].is_some());
        assert_eq!(report.film.bands[0].absorption, m);
        assert_eq!(report.film.bands[1].absorption, 3. * m);
        assert_eq!(report.film.bands[5].absorption, 0.);
        let sha_a = menrva_core::munsell::spectral::bounded_source_sha256(a.as_bytes()).unwrap();
        let sha_b = menrva_core::munsell::spectral::bounded_source_sha256(b.as_bytes()).unwrap();
        let sha_d = menrva_core::munsell::spectral::bounded_source_sha256(dormant.as_bytes()).unwrap();
        let at = p.copy_rect.unwrap();
        let (colour, commands) = click(&ctx, &mut p, true, at);
        assert_eq!(colour, None);
        let receipt = commands
            .iter()
            .find_map(|c| match c {
                OutputCommand::CopyText(s) => Some(s),
                _ => None,
            })
            .expect("actual mixture receipt clipboard");
        assert!(receipt.contains(&sha_a) && receipt.contains(&sha_b));
        assert!(!receipt.contains(&sha_d));
        let mut rows = receipt.lines().skip_while(|l| !l.starts_with("nm\tK_mix\tS_mix"));
        rows.next().unwrap();
        let copied = rows
            .enumerate()
            .map(|(i, row)| {
                let cells = row.split('\t').collect::<Vec<_>>();
                assert_eq!(cells[0].parse::<u16>().unwrap(), mix::wavelengths()[i]);
                [cells[1].parse::<f64>().unwrap(), cells[2].parse::<f64>().unwrap()]
            })
            .collect::<Vec<_>>();
        assert_eq!(copied.len(), mix::N);
        for (i, row) in copied.into_iter().enumerate() {
            assert_eq!(row.map(f64::to_bits), expected(i).map(f64::to_bits));
        }
        assert_eq!(p.weights, before);
        assert_eq!(p.pigments, sources);
        eprintln!("NATIVE EXACT SUBNORMAL WEIGHTED MIXTURE SOURCE COEFFICIENTS AND 81-ROW CLIPBOARD EXECUTED");
    }

    #[test]
    fn native_spectral_pigment_tiny_source_and_mix_all_81_rows_exact_clipboard() {
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        let mut panel = PigmentPanel::default();
        // Original numerical tables entered via the actual strict K/S
        // importer, not a fabricated Report or rounded display strings.
        let mut a = String::from("wavelength_nm,k_virtual,s_virtual\n");
        let mut b = String::from("wavelength_nm,k_virtual,s_virtual\n");
        for (i, nm) in mix::wavelengths().into_iter().enumerate() {
            let k = match i % 4 {
                0 => "0",
                1 => "1e-16",
                2 => "1.0000000000000002e-16",
                _ => "-0",
            };
            let s = match i % 3 {
                0 => "0",
                1 => "2e-16",
                _ => "0.12345678901234567",
            };
            a.push_str(&format!("{nm},{k},{s}\n"));
            b.push_str(&format!("{nm},0,1.2345678901234567\n"));
        }
        panel.import_coefficients(0, "Tiny input A", a.as_bytes()).unwrap();
        panel.import_coefficients(1, "Tiny input B", b.as_bytes()).unwrap();
        panel.weights = [1., 1e-16, 0., 0.];
        panel.thickness = 1e-13;
        panel.ideal_ground = 1e-16;
        panel.changed();
        let slots = panel.pigments.clone();
        let weights = panel.weights;
        for _ in 0..3 {
            assert_eq!(frame(&ctx, &mut panel, true, vec![]).0, None);
        }
        let at = panel.calculate_rect.unwrap();
        assert_eq!(click(&ctx, &mut panel, true, at).0, None);
        let r = panel.report.as_ref().expect("valid tiny K/S actual native model");
        assert!(r.display.is_none());
        assert_eq!(r.film.thickness.to_bits(), 1e-13_f64.to_bits());
        assert_eq!(r.mixture.components().len(), 2);
        assert_eq!(r.mixture.components()[1].volume_fraction.to_bits(), 1e-16_f64.to_bits());
        assert_eq!(r.ground[0].to_bits(), 1e-16_f64.to_bits());
        assert_eq!(r.mixture.coefficients().absorption()[1].to_bits(), 1e-16_f64.to_bits());
        assert_eq!(r.mixture.coefficients().absorption()[0].to_bits(), 0_f64.to_bits());
        assert!(r.film.film_absorption[1] > 0. && r.film.film_absorption[1] < 1e-15);
        // In the independent thin-loss limit, K*d = 1e-29; both
        // scattering and backing return are negligible here.
        assert!((r.film.film_absorption[1] - 1e-29).abs() < 1e-41);
        assert_eq!(r.film.film_absorption[0].to_bits(), 0_f64.to_bits());
        assert_eq!(r.mixture.components()[0].pigment.coefficients().absorption()[3].to_bits(), (-0_f64).to_bits());
        let original_film = r.film.clone();
        let original_mix = r.mixture.clone();
        let original_ground = r.ground;
        let copy = panel.copy_rect.unwrap();
        let (applied, commands) = click(&ctx, &mut panel, true, copy);
        assert_eq!(applied, None);
        let text = commands
            .iter()
            .find_map(|c| match c {
                OutputCommand::CopyText(s) => Some(s.as_str()),
                _ => None,
            })
            .expect("actual native clipboard command");
        let read = |v: &str| v.parse::<f64>().expect("round-trip numeric field").to_bits();
        let thickness = text.lines().find_map(|l| l.strip_prefix("Thickness: ")).unwrap();
        assert_eq!(read(thickness), original_film.thickness.to_bits());
        let ground = text
            .lines()
            .find_map(|l| l.strip_prefix("Ground: Authored ideal uniform passive backing fraction "))
            .unwrap();
        let (ground, _) = ground.split_once("; not measured").unwrap();
        assert_eq!(read(ground), original_ground[0].to_bits());
        let fractions: Vec<_> = text
            .lines()
            .filter_map(|l| {
                let (_, v) = l.split_once(" · normalized volume fraction ")?;
                Some(read(v.split_once(" · ")?.0))
            })
            .collect();
        assert_eq!(
            fractions,
            original_mix.components().iter().map(|c| c.volume_fraction.to_bits()).collect::<Vec<_>>()
        );
        let mut rows = text.lines().skip_while(|l| !l.starts_with("nm\tK_mix\tS_mix"));
        assert_eq!(rows.next().unwrap().split('\t').count(), 11);
        let c = original_mix.coefficients();
        let components = original_mix.components();
        let mut raw_a = a.lines().skip(1);
        let mut raw_b = b.lines().skip(1);
        for (i, nm) in mix::wavelengths().into_iter().enumerate() {
            let row = rows.next().expect("all 81 actual spectral rows");
            let cells: Vec<_> = row.split('\t').collect();
            assert_eq!(cells.len(), 11);
            assert_eq!(cells[0].parse::<u16>().unwrap(), nm);
            let a = components[0].pigment.coefficients();
            let b = components[1].pigment.coefficients();
            let expected = [
                c.absorption()[i],
                c.scattering()[i],
                original_ground[i],
                original_film.reflectance[i],
                original_film.film_absorption[i],
                original_film.backing_absorption[i],
                a.absorption()[i],
                a.scattering()[i],
                b.absorption()[i],
                b.scattering()[i],
            ];
            let input_a = raw_a.next().unwrap().split(',').collect::<Vec<_>>();
            let input_b = raw_b.next().unwrap().split(',').collect::<Vec<_>>();
            assert_eq!(read(cells[7]), read(input_a[1]));
            assert_eq!(read(cells[8]), read(input_a[2]));
            assert_eq!(read(cells[9]), read(input_b[1]));
            assert_eq!(read(cells[10]), read(input_b[2]));
            for (j, (actual, want)) in cells[1..].iter().zip(expected).enumerate() {
                assert_eq!(read(actual), want.to_bits(), "wavelength {nm}, column {j}");
            }
            if i == 1 {
                assert_eq!(cells[1], "1e-16");
                assert_ne!(read(cells[5]), 0_f64.to_bits());
            }
            if i == 0 {
                assert_eq!(cells[1], "0");
                assert_eq!(cells[5], "0");
            }
            if i == 3 {
                assert_eq!(cells[7], "-0");
            }
        }
        assert!(rows.next().is_none() && raw_a.next().is_none() && raw_b.next().is_none());
        assert_eq!(panel.pigments, slots);
        assert_eq!(panel.weights, weights);
        assert_eq!(panel.report.as_ref().unwrap().film, original_film);
        assert_eq!(panel.report.as_ref().unwrap().mixture, original_mix);
        assert!(panel.prepared_palette().is_none());
        eprintln!("NATIVE PIGMENT EXACT 81-BAND ACTUAL CLIPBOARD RECEIPT PRESERVED TINY AND ZERO VALUES EXECUTED");
    }

    #[test]
    fn native_spectral_pigment_actual_virtual_mixture_curve_copy_and_no_fake_cie_apply() {
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut panel = PigmentPanel::default();
        assert!(panel.pigments.iter().all(Option::is_some));
        assert!(panel.report.is_none());
        assert!(panel.import_light("Official D65", &fake_light()).is_err());
        assert!(panel.import_observer("Official CIE 1931", &fake_observer()).is_err());
        for _ in 0..3 {
            assert_eq!(frame(&ctx, &mut panel, true, vec![]).0, None);
        }
        let r = panel.calculate_rect.unwrap();
        assert_eq!(click(&ctx, &mut panel, true, r).0, None);
        let report = panel.report.as_ref().unwrap();
        assert_eq!(report.mixture.components().len(), 2);
        assert!(report.display.is_none());
        let mixed = report.film.reflectance;
        assert!(mixed.windows(2).any(|w| w[0] != w[1]));
        let expected = report.text(None, None, &panel.ground_description());
        let r = panel.copy_rect.unwrap();
        let (applied, commands) = click(&ctx, &mut panel, true, r);
        assert_eq!(applied, None);
        assert!(commands.iter().any(|c| matches!(c,OutputCommand::CopyText(s) if s==&expected)));
        let r = panel.apply_rect.unwrap();
        assert_eq!(click(&ctx, &mut panel, true, r).0, None, "no unverified CIE or guessed RGB applies");
        let r = panel.solo_rect.unwrap();
        assert_eq!(click(&ctx, &mut panel, true, r).0, None);
        assert!(panel.report.is_none());
        let r = panel.calculate_rect.unwrap();
        assert_eq!(click(&ctx, &mut panel, true, r).0, None);
        let now = panel.report.as_ref().unwrap();
        assert_eq!(now.mixture.components().len(), 1);
        assert_ne!(now.film.reflectance, mixed);
        let before = now.film.reflectance;
        assert!(panel.import_coefficients(0, "bad", b"RGB,258").is_err());
        assert_eq!(
            panel.report.as_ref().unwrap().film.reflectance,
            before,
            "failed import retained prior actual source"
        );
    }

    #[test]
    fn native_coherent_film_opt_in_angle_controls_and_no_paint_or_standard_guess() {
        use mix::coherent_film::{self as coherent, Axis, Input};
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut p = PigmentPanel::default();
        p.calculate();
        let original = p.report.as_ref().unwrap().film.reflectance;
        let (weights, thickness) = (p.weights, p.thickness);
        for _ in 0..3 {
            assert_eq!(frame(&ctx, &mut p, true, vec![]).0, None);
        }
        assert_eq!(p.coherent_film.evidence().3, [0, 0]);
        assert_eq!(p.coherent_film.evidence().1, None);
        let at = p.coherent_film.button_rect(0).unwrap();
        assert_eq!(click(&ctx, &mut p, true, at).0, None);
        let (input, result, preview, builds) = p.coherent_film.evidence();
        assert_eq!(input, Input::default());
        assert_eq!(result.unwrap().as_ref().unwrap(), &coherent::compare(input).unwrap());
        assert_eq!(preview, None);
        assert_eq!(builds, [1, 0]);
        let at = p.coherent_film.button_rect(1).unwrap();
        assert_eq!(click(&ctx, &mut p, true, at).0, None);
        let (input, result, _, builds) = p.coherent_film.evidence();
        assert_eq!(input.film.thickness_nm, 0.);
        let zero = result.unwrap().as_ref().unwrap().a.axis(Axis::S).reflected();
        assert!(zero.iter().all(|v| *v == zero[0]));
        assert_eq!(builds, [2, 0]);
        let at = p.coherent_film.button_rect(3).unwrap();
        assert_eq!(click(&ctx, &mut p, true, at).0, None);
        let (input, result, _, builds) = p.coherent_film.evidence();
        assert_eq!(input.incidence[0], input.incidence[1]);
        let r = result.unwrap().as_ref().unwrap();
        assert_eq!(r.a, r.b);
        assert_eq!(builds, [3, 0]);
        let at = p.coherent_film.button_rect(2).unwrap();
        assert_eq!(click(&ctx, &mut p, true, at).0, None);
        assert_eq!(p.coherent_film.evidence().0, Input::default());
        assert_eq!(p.coherent_film.evidence().3, [4, 0]);
        let at = p.coherent_film.button_rect(5).unwrap();
        assert_eq!(click(&ctx, &mut p, true, at).0, None);
        assert_eq!(p.coherent_film.evidence().3, [4, 0]);
        let at = p.coherent_film.button_rect(7).unwrap();
        assert_eq!(click(&ctx, &mut p, true, at).0, None);
        assert_eq!(p.coherent_film.evidence().3, [4, 0]);
        let at = p.coherent_film.button_rect(0).unwrap();
        assert_eq!(click(&ctx, &mut p, true, at).0, None);
        assert_eq!(p.coherent_film.evidence().1, None);
        assert_eq!(p.coherent_film.evidence().2, None);
        assert_eq!(p.coherent_film.evidence().3, [4, 0]);
        assert_eq!(p.report.as_ref().unwrap().film.reflectance, original);
        assert_eq!((p.weights, p.thickness), (weights, thickness));
        assert!(p.prepared_palette().is_none());
    }

    #[test]
    #[ignore = "needs original local CIE D65 and 1931 2° files via PROCRAFT_PIGMENT_D65_CSV and PROCRAFT_PIGMENT_CMF_CSV"]
    fn native_coherent_film_real_cie_reference_clear_and_axis_cache() {
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut p = PigmentPanel::default();
        let light = std::env::var_os("PROCRAFT_PIGMENT_D65_CSV").unwrap();
        let observer = std::env::var_os("PROCRAFT_PIGMENT_CMF_CSV").unwrap();
        p.import_light("CIE D65 original", &read_file(std::path::Path::new(&light)).unwrap()).unwrap();
        p.import_observer("CIE 1931 original", &read_file(std::path::Path::new(&observer)).unwrap()).unwrap();
        for _ in 0..3 {
            assert_eq!(frame(&ctx, &mut p, true, vec![]).0, None);
        }
        let at = p.coherent_film.button_rect(0).unwrap();
        assert_eq!(click(&ctx, &mut p, true, at).0, None);
        let result = p.coherent_film.evidence().2.unwrap().unwrap();
        assert_eq!((result[0].reflected.rgb, result[1].reflected.rgb), (0x427f8f, 0x377393));
        assert_eq!(p.coherent_film.evidence().3, [1, 1]);
        let at = p.coherent_film.button_rect(4).unwrap();
        assert_eq!(click(&ctx, &mut p, true, at).0, None);
        assert_eq!(p.coherent_film.evidence().3, [1, 2]);
        assert_eq!(p.coherent_film.evidence().2.unwrap().unwrap()[1].reflected.rgb, 0x5193b5);
        let at = p.coherent_film.button_rect(7).unwrap();
        assert_eq!(click(&ctx, &mut p, true, at).0, None);
        assert_eq!(p.coherent_film.evidence().3, [1, 2]);
        let selected = p.coherent_film.evidence().2;
        assert!(p.import_light("Misleading D65", &fake_light()).is_err());
        assert_eq!(frame(&ctx, &mut p, true, vec![]).0, None);
        assert_eq!(p.coherent_film.evidence().2, selected);
        let at = p.clear_cie_rect.unwrap();
        assert_eq!(click(&ctx, &mut p, true, at).0, None);
        assert!(p.coherent_film.evidence().2.is_none());
        assert!(p.coherent_film.evidence().1.unwrap().is_ok());
        assert_eq!(p.coherent_film.evidence().3, [1, 2]);
        assert!(p.prepared_palette().is_none());
    }

    #[test]
    fn native_spectral_palette_panel_requires_complete_explicit_source_and_scale() {
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut p = PigmentPanel::default();
        assert!(p.pigments.iter().all(Option::is_some));
        for _ in 0..3 {
            assert_eq!(frame(&ctx, &mut p, true, vec![]).0, None);
        }
        let r = p.prepare_rect.unwrap();
        assert_eq!(click(&ctx, &mut p, true, r).0, None);
        assert!(p.prepared_palette().is_none(), "no fabricated standard preview or palette");
        assert!(p.prepare_palette().is_err());
        assert!(p.import_light("Misleading D65", &fake_light()).is_err());
        assert!(p.import_observer("Misleading observer", &fake_observer()).is_err());
        assert!(p.light_bytes.is_none() && p.observer_bytes.is_none());
        assert_eq!(p.depth_scale(), Some(1.));
        p.origin = Origin::DeclaredMeasured;
        p.medium = "Declared compatible test medium".into();
        p.method = "Declared test setup".into();
        p.confirmed = true;
        assert!(!p.protocol_current());
        p.accept_protocol();
        assert!(p.protocol_current() && p.pigments.iter().all(Option::is_none));
        assert!(
            p.depth_scale().is_none(),
            "new measured depth must be explicitly specified, not reused from study thickness"
        );
        assert_eq!(p.thickness, 0.050);
        assert!(p.prepared_palette().is_none());
    }

    fn replace_depth(ctx: &Context, p: &mut PigmentPanel, text: &str) {
        let r = p.depth_rect.unwrap();
        assert_eq!(click(ctx, p, true, r).0, None);
        let mods = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
        assert_eq!(
            frame(
                ctx,
                p,
                true,
                vec![
                    Event::Key {
                        key: egui::Key::A,
                        physical_key: Some(egui::Key::A),
                        pressed: true,
                        repeat: false,
                        modifiers: mods
                    },
                    Event::Key {
                        key: egui::Key::A,
                        physical_key: Some(egui::Key::A),
                        pressed: false,
                        repeat: false,
                        modifiers: mods
                    },
                    Event::Text(text.into()),
                ]
            )
            .0,
            None
        );
        assert_eq!(p.palette_depth, text);
    }

    fn select_depth_all(ctx: &Context, p: &mut PigmentPanel) {
        let r = p.depth_rect.unwrap();
        click(ctx, p, true, r);
        let mods = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
        let _ = frame(
            ctx,
            p,
            true,
            vec![
                Event::Key {
                    key: egui::Key::A,
                    physical_key: Some(egui::Key::A),
                    pressed: true,
                    repeat: false,
                    modifiers: mods,
                },
                Event::Key {
                    key: egui::Key::A,
                    physical_key: Some(egui::Key::A),
                    pressed: false,
                    repeat: false,
                    modifiers: mods,
                },
            ],
        );
    }

    #[test]
    fn native_spectral_palette_depth_complete_paste_and_ime_token_refusal() {
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        let mut p = PigmentPanel::default();
        for _ in 0..3 {
            let _ = frame(&ctx, &mut p, true, vec![]);
        }
        let token = "8.000000000000000000000000000000e-6";
        assert_eq!(token.len(), 35);
        assert_eq!(token[..32].parse::<f64>().unwrap(), 8.);
        assert_eq!(token.parse::<f64>().unwrap(), 8e-6);
        select_depth_all(&ctx, &mut p);
        let id = p.depth_id.unwrap();
        let selected = TextEdit::load_state(&ctx, id).unwrap().cursor.char_range().unwrap();
        assert!(!selected.is_empty());
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 2400.))),
                events: vec![Event::Paste(token.into())],
                ..Default::default()
            },
            |ui| assert_eq!(p.show(ui, true), None),
        );
        fn refused_label(shape: &egui::Shape) -> bool {
            match shape {
                egui::Shape::Text(t) => t.galley.text().contains("35 UTF-8 bytes"),
                egui::Shape::Vec(children) => children.iter().any(refused_label),
                _ => false,
            }
        }
        assert!(out.shapes.iter().any(|s| refused_label(&s.shape)));
        out.textures_delta.clear();
        assert_eq!(p.palette_depth, "1");
        assert_eq!(p.palette_depth_refusal, Some(NumericRefusal::Length(35)));
        assert_eq!(TextEdit::load_state(&ctx, id).unwrap().cursor.char_range(), Some(selected));
        assert!(p.depth_scale().is_none());
        select_depth_all(&ctx, &mut p);
        let _ = frame(&ctx, &mut p, true, vec![Event::Paste("8e-6".into())]);
        assert_eq!(p.palette_depth, "8e-6");
        assert_eq!(p.palette_depth_refusal, None);
        assert_eq!(p.depth_scale(), Some(8e-6));
        select_depth_all(&ctx, &mut p);
        let _ = frame(
            &ctx,
            &mut p,
            true,
            vec![Event::Ime(egui::ImeEvent::Preedit { text: "8".into(), active_range_chars: None })],
        );
        assert_eq!(p.palette_depth, "8");
        assert!(p.palette_depth_composition.is_some());
        assert!(p.depth_scale().is_none());
        let _ = frame(&ctx, &mut p, true, vec![Event::Ime(egui::ImeEvent::Commit(token.into()))]);
        assert_eq!(p.palette_depth, "8e-6");
        assert_eq!(p.palette_depth_refusal, Some(NumericRefusal::Length(35)));
        assert!(p.palette_depth_composition.is_none());
        assert!(p.depth_scale().is_none());
        select_depth_all(&ctx, &mut p);
        let _ = frame(&ctx, &mut p, true, vec![Event::Ime(egui::ImeEvent::Commit("8e-7".into()))]);
        assert_eq!(p.palette_depth, "8e-7");
        assert_eq!(p.palette_depth_refusal, None);
        assert!(p.depth_scale().is_none()); // Valid grammar, below admitted range.
        // Small offer that would take the total beyond the bound must
        // likewise roll back the complete native insertion transaction.
        let near = format!("0.000001{}", "0".repeat(23));
        assert_eq!(near.len(), 31);
        replace_depth(&ctx, &mut p, &near);
        assert_eq!(p.depth_scale(), Some(1e-6));
        let key = |pressed| Event::Key {
            key: egui::Key::End,
            physical_key: Some(egui::Key::End),
            pressed,
            repeat: false,
            modifiers: Modifiers::NONE,
        };
        let _ = frame(&ctx, &mut p, true, vec![key(true), key(false), Event::Text("00".into())]);
        assert_eq!(p.palette_depth, near);
        assert_eq!(p.palette_depth_refusal, Some(NumericRefusal::Length(33)));
        assert!(p.depth_scale().is_none());
        replace_depth(&ctx, &mut p, "8e-6");
        assert_eq!(p.depth_scale(), Some(8e-6));
        assert!(p.palette_depth_refusal.is_none());
    }

    #[test]
    #[ignore = "needs original local CIE D65 and 1931 2° files via PROCRAFT_PIGMENT_D65_CSV and PROCRAFT_PIGMENT_CMF_CSV"]
    fn native_spectral_palette_depth_refused_token_blocks_real_prepare_without_overwriting_prior() {
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        let mut p = PigmentPanel::default();
        let light = std::env::var_os("PROCRAFT_PIGMENT_D65_CSV").unwrap();
        let observer = std::env::var_os("PROCRAFT_PIGMENT_CMF_CSV").unwrap();
        p.fixture_original_pair(std::path::Path::new(&light), std::path::Path::new(&observer)).unwrap();
        for _ in 0..3 {
            let _ = frame(&ctx, &mut p, true, vec![]);
        }
        let prepare = |p: &mut PigmentPanel| {
            let at = p.prepare_rect.unwrap();
            assert_eq!(click(&ctx, p, true, at).0, None);
        };
        prepare(&mut p);
        let original = p.prepared_palette().unwrap();
        assert_eq!(original.depth_scale(), 1.);
        select_depth_all(&ctx, &mut p);
        let _ = frame(&ctx, &mut p, true, vec![Event::Paste("8.000000000000000000000000000000e-6".into())]);
        assert_eq!(p.palette_depth, "1");
        assert!(p.palette_depth_refusal.is_some());
        assert!(!p.palette_ready() && p.prepared_palette().is_none());
        assert!(Arc::ptr_eq(p.prepared.as_ref().unwrap(), &original));
        prepare(&mut p);
        assert!(p.prepare_palette().is_err());
        assert!(Arc::ptr_eq(p.prepared.as_ref().unwrap(), &original));
        replace_depth(&ctx, &mut p, "8e-6");
        assert!(p.prepared.is_none());
        prepare(&mut p);
        let small = p.prepared_palette().unwrap();
        assert_eq!(small.depth_scale(), 8e-6);
        assert_eq!(original.depth_scale(), 1.);
        assert_ne!(small.id(), original.id());
        select_depth_all(&ctx, &mut p);
        let _ = frame(
            &ctx,
            &mut p,
            true,
            vec![Event::Ime(egui::ImeEvent::Preedit { text: "8".into(), active_range_chars: None })],
        );
        assert!(p.palette_depth_composition.is_some());
        assert!(!p.palette_ready() && p.prepared_palette().is_none());
        assert!(Arc::ptr_eq(p.prepared.as_ref().unwrap(), &small));
        let _ = frame(
            &ctx,
            &mut p,
            true,
            vec![Event::Ime(egui::ImeEvent::Commit("8.000000000000000000000000000000e-6".into()))],
        );
        assert!(p.prepared_palette().is_none());
        assert!(Arc::ptr_eq(p.prepared.as_ref().unwrap(), &small));
        assert_eq!(p.palette_depth, "8e-6");
        select_depth_all(&ctx, &mut p);
        let _ = frame(&ctx, &mut p, true, vec![Event::Ime(egui::ImeEvent::Commit("8e-7".into()))]);
        assert!(p.palette_depth_refusal.is_none());
        assert!(p.depth_scale().is_none() && p.prepared.is_none());
        prepare(&mut p);
        assert!(p.prepared_palette().is_none());
    }

    #[test]
    #[ignore = "needs original local CIE D65 and 1931 2° files via PROCRAFT_PIGMENT_D65_CSV and PROCRAFT_PIGMENT_CMF_CSV"]
    fn native_spectral_palette_panel_actual_prepare_immutable_four_slots_and_invalidation() {
        use palette::SlotSource;
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut p = PigmentPanel::default();
        let light = std::env::var_os("PROCRAFT_PIGMENT_D65_CSV").unwrap();
        let observer = std::env::var_os("PROCRAFT_PIGMENT_CMF_CSV").unwrap();
        let d65 = read_file(std::path::Path::new(&light)).unwrap();
        let cmf = read_file(std::path::Path::new(&observer)).unwrap();
        let mut csv = format!("{}\n", Units::VirtualInverseLength.csv_header());
        for nm in mix::wavelengths() {
            csv.push_str(&format!("{nm},0.25,1.5\n"));
        }
        let csv = csv.into_bytes();
        p.import_light("Original D65", &d65).unwrap();
        p.import_observer("Original 1931", &cmf).unwrap();
        p.import_coefficients(3, "Actual user-named virtual sample", &csv).unwrap();
        p.weights = [1., 0., 0., 0.];
        for _ in 0..3 {
            assert_eq!(frame(&ctx, &mut p, true, vec![]).0, None);
        }
        assert!(p.report.is_none() && p.prepared_palette().is_none());
        let r = p.prepare_rect.unwrap();
        assert_eq!(click(&ctx, &mut p, true, r).0, None);
        let original = p.prepared_palette().unwrap();
        assert_eq!(original.depth_scale(), 1.);
        assert_eq!(original.original_d65(), d65.as_slice());
        assert_eq!(original.original_1931(), cmf.as_slice());
        for (i, slot) in original.slots().iter().enumerate() {
            assert_eq!(Some(slot), p.pigments.get(i).and_then(Option::as_ref));
        }
        assert_eq!(original.slots().get(3).unwrap().name(), "Actual user-named virtual sample");
        assert!(
            matches!(original.slots().get(3).unwrap().source(),SlotSource::Csv(bytes) if bytes.as_ref()==csv.as_slice())
        );
        for (i, slot) in original.slots().iter().take(3).enumerate() {
            assert_eq!(slot.source(), &SlotSource::VirtualSnapshotV1 { profile: u8::try_from(i).unwrap() });
        }
        assert_eq!(Palette::decode(original.wire()).unwrap().id(), original.id());
        assert!(p.report.is_none(), "prepare is independent from calculate and never returns RGB");
        // Study-only amount, thickness and backing do not replace the recipe.
        p.weights = [0., 1., 0., 0.];
        p.thickness = 0.2;
        p.ideal_ground = 0.2;
        p.changed();
        assert!(Arc::ptr_eq(&p.prepared_palette().unwrap(), &original));
        let r = p.solo_rect.unwrap();
        assert_eq!(click(&ctx, &mut p, true, r).0, None);
        assert!(Arc::ptr_eq(&p.prepared_palette().unwrap(), &original));
        assert!(p.import_coefficients(3, "invalid", b"rgb").is_err());
        assert!(p.import_light("Misleading official name", &fake_light()).is_err());
        assert!(p.import_observer("Misleading official name", &fake_observer()).is_err());
        assert!(Arc::ptr_eq(&p.prepared_palette().unwrap(), &original));
        // Real text field invalidates old local preparation on every change.
        replace_depth(&ctx, &mut p, "NaN");
        assert!(p.depth_scale().is_none() && p.prepared_palette().is_none());
        let r = p.prepare_rect.unwrap();
        assert_eq!(click(&ctx, &mut p, true, r).0, None);
        assert!(p.prepared_palette().is_none());
        replace_depth(&ctx, &mut p, "0.75");
        assert_eq!(p.depth_scale(), Some(0.75));
        let r = p.prepare_rect.unwrap();
        assert_eq!(click(&ctx, &mut p, true, r).0, None);
        let scaled = p.prepared_palette().unwrap();
        assert_eq!(scaled.depth_scale(), 0.75);
        assert_ne!(original.id(), scaled.id());
        assert_eq!(scaled.slots(), original.slots());
        assert_eq!(original.depth_scale(), 1., "previously returned immutable Arc cannot be altered");
        // A dormant replacement must clear the four-slot preparation
        // even though the solo mixture and calculated film are unchanged.
        let r = p.calculate_rect.unwrap();
        assert_eq!(click(&ctx, &mut p, true, r).0, None);
        let before_dormant = p.report.as_ref().unwrap().film.clone();
        assert_eq!(p.weights, [1., 0., 0., 0.]);
        p.import_coefficients(3, "Renamed explicit source", &csv).unwrap();
        assert_eq!(p.weights, [1., 0., 0., 0.]);
        assert_eq!(p.report.as_ref().unwrap().film, before_dormant);
        assert!(p.prepared_palette().is_none());
        let _ = frame(&ctx, &mut p, true, vec![]);
        let r = p.prepare_rect.unwrap();
        assert_eq!(click(&ctx, &mut p, true, r).0, None);
        let replaced = p.prepared_palette().unwrap();
        assert_ne!(scaled.id(), replaced.id());
        p.import_light("Original D65 again", &d65).unwrap();
        assert!(
            p.prepared_palette().is_none(),
            "even a successful identical source re-admission invalidates the local draft"
        );
        let _ = frame(&ctx, &mut p, true, vec![]);
        let r = p.prepare_rect.unwrap();
        assert_eq!(click(&ctx, &mut p, true, r).0, None);
        assert_eq!(p.prepared_palette().unwrap().id(), replaced.id());
        // Native Clear on one real constituent rejects a partial palette.
        let r = p.clear_slot_rect.unwrap();
        assert_eq!(click(&ctx, &mut p, true, r).0, None);
        assert!(p.pigments.first().unwrap().is_none() && p.prepared_palette().is_none());
        assert!(p.prepare_palette().is_err());
        p.synthetic();
        let _ = frame(&ctx, &mut p, true, vec![]);
        let r = p.prepare_rect.unwrap();
        assert_eq!(click(&ctx, &mut p, true, r).0, None);
        assert!(p.prepared_palette().is_some());
        let r = p.clear_cie_rect.unwrap();
        assert_eq!(click(&ctx, &mut p, true, r).0, None);
        assert!(p.light.is_none() && p.observer.is_none() && p.light_bytes.is_none() && p.observer_bytes.is_none());
        assert!(p.prepared_palette().is_none() && p.prepare_palette().is_err());
        assert_eq!(
            original.original_d65(),
            d65.as_slice(),
            "an already returned immutable recipe owns its original receipt"
        );
        assert_eq!(original.original_1931(), cmf.as_slice());
        // Protocol transition must expire the independent ordered source
        // receipt even if the standard-light pair is subsequently retained.
        p.import_light("Original D65", &d65).unwrap();
        p.import_observer("Original 1931", &cmf).unwrap();
        let _ = frame(&ctx, &mut p, true, vec![]);
        let r = p.prepare_rect.unwrap();
        assert_eq!(click(&ctx, &mut p, true, r).0, None);
        assert!(p.prepared_palette().is_some());
        p.origin = Origin::DeclaredMeasured;
        p.medium = "Second compatible medium".into();
        p.method = "Second explicit test protocol".into();
        p.confirmed = true;
        assert!(p.prepared_palette().is_none(), "draft protocol mismatch cannot escape through the accessor");
        p.accept_protocol();
        assert!(p.pigments.iter().all(Option::is_none) && p.prepared.is_none() && p.depth_scale().is_none());
        assert!(p.light_bytes.is_some() && p.observer_bytes.is_some());
    }

    #[test]
    fn native_visible_fluorescence_passive_parent_current_source_and_stale_refusal() {
        use mix::fluorescence::{self as fluor, Light, Settings};
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut p = PigmentPanel::default();
        for _ in 0..3 {
            assert_eq!(frame(&ctx, &mut p, true, vec![]).0, None);
        }
        assert_eq!(p.fluorescence.evidence().2, [0, 0]);
        let at = p.fluorescence.button_rect(0).unwrap();
        assert_eq!(click(&ctx, &mut p, true, at).0, None);
        let light = Light::synthetic(&[1.; mix::N]).unwrap();
        let expected = fluor::compare(&[0.25; mix::N], &light, Settings::default()).unwrap();
        assert_eq!(p.fluorescence.evidence().0, Some(&Ok(expected)));
        assert_eq!(p.fluorescence.evidence().1, None);
        assert_eq!(p.fluorescence.evidence().2, [1, 0]);
        let at = p.fluorescence.button_rect(2).unwrap();
        assert_eq!(click(&ctx, &mut p, true, at).0, None);
        assert!(p.report.is_none() && p.fluorescence.evidence().0.is_none());
        let at = p.calculate_rect.unwrap();
        assert_eq!(click(&ctx, &mut p, true, at).0, None);
        let base = p.report.as_ref().unwrap().film.reflectance;
        let weights = p.weights;
        let expected = fluor::compare(&base, &light, Settings::default()).unwrap();
        let actual = p.fluorescence.evidence().0.unwrap().as_ref().unwrap();
        assert_eq!(actual, &expected);
        assert_eq!(actual.b().budget.emitted, 0.);
        assert_eq!(p.fluorescence.evidence().2, [2, 0]);
        let at = p.fluorescence.button_rect(5).unwrap();
        assert_eq!(click(&ctx, &mut p, true, at).0, None);
        let actual = p.fluorescence.evidence().0.unwrap().as_ref().unwrap();
        assert_eq!(actual.a().outgoing(), actual.a().elastic());
        assert_eq!(actual.a().budget.emitted, 0.);
        assert_eq!(p.report.as_ref().unwrap().film.reflectance, base);
        assert_eq!(p.weights, weights);
        assert_eq!(p.fluorescence.evidence().2, [3, 0]);
        // Real parent source edit expires the current passive mixture.
        let at = p.solo_rect.unwrap();
        assert_eq!(click(&ctx, &mut p, true, at).0, None);
        assert!(p.report.is_none() && p.fluorescence.evidence().0.is_none());
        let at = p.calculate_rect.unwrap();
        assert_eq!(click(&ctx, &mut p, true, at).0, None);
        let new_base = p.report.as_ref().unwrap().film.reflectance;
        let expected =
            fluor::compare(&new_base, &light, Settings { yield_fraction: 0., ..Settings::default() }).unwrap();
        assert_eq!(p.fluorescence.evidence().0, Some(&Ok(expected)));
        let at = p.fluorescence.button_rect(6).unwrap();
        assert_eq!(click(&ctx, &mut p, true, at).0, None);
        let expected = fluor::compare(&[0.25; mix::N], &light, Settings::default()).unwrap();
        assert_eq!(p.fluorescence.evidence().0, Some(&Ok(expected)));
        assert_eq!(p.report.as_ref().unwrap().film.reflectance, new_base);
        let at = p.fluorescence.button_rect(0).unwrap();
        assert_eq!(click(&ctx, &mut p, true, at).0, None);
        assert!(p.fluorescence.evidence().0.is_none());
        assert!(p.prepared_palette().is_none());
    }

    #[test]
    #[ignore = "needs original local CIE D65 and 1931 2° files via PROCRAFT_PIGMENT_D65_CSV and PROCRAFT_PIGMENT_CMF_CSV"]
    fn native_visible_fluorescence_exact_cie_direct_power_and_clear() {
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut p = PigmentPanel::default();
        let light = std::env::var_os("PROCRAFT_PIGMENT_D65_CSV").unwrap();
        let observer = std::env::var_os("PROCRAFT_PIGMENT_CMF_CSV").unwrap();
        p.import_light("CIE D65 original", &read_file(std::path::Path::new(&light)).unwrap()).unwrap();
        p.import_observer("CIE 1931 original", &read_file(std::path::Path::new(&observer)).unwrap()).unwrap();
        for _ in 0..3 {
            assert_eq!(frame(&ctx, &mut p, true, vec![]).0, None);
        }
        let at = p.fluorescence.button_rect(0).unwrap();
        assert_eq!(click(&ctx, &mut p, true, at).0, None);
        assert!(p.fluorescence.evidence().1.is_none());
        let at = p.fluorescence.button_rect(4).unwrap();
        assert_eq!(click(&ctx, &mut p, true, at).0, None);
        let d = p.fluorescence.evidence().1.unwrap().unwrap();
        assert_eq!((d.elastic_a.rgb, d.total_a.rgb, d.total_b.rgb), (0x898989, 0xcfd07a, 0x878d00));
        assert!(!d.total_b.in_gamut);
        assert_eq!(p.fluorescence.evidence().2, [2, 1]);
        assert!(p.import_light("Misleading D65", &fake_light()).is_err());
        assert_eq!(frame(&ctx, &mut p, true, vec![]).0, None);
        assert_eq!(p.fluorescence.evidence().1, Some(Ok(d)));
        assert_eq!(p.fluorescence.evidence().2, [2, 1]);
        let at = p.clear_cie_rect.unwrap();
        assert_eq!(click(&ctx, &mut p, true, at).0, None);
        assert!(p.fluorescence.evidence().0.is_none() && p.fluorescence.evidence().1.is_none());
        let at = p.fluorescence.button_rect(3).unwrap();
        assert_eq!(click(&ctx, &mut p, true, at).0, None);
        assert!(p.fluorescence.evidence().0.unwrap().is_ok());
        assert!(p.fluorescence.evidence().1.is_none());
        assert_eq!(p.fluorescence.evidence().2, [3, 1]);
        assert!(p.prepared_palette().is_none());
    }

    /// External original public CIE tables are not bundled or fabricated by
    /// this test. The existing Munsell parser verifies their exact SHA256.
    #[test]
    #[ignore = "needs original local CIE D65 and 1931 2° files via PROCRAFT_PIGMENT_D65_CSV and PROCRAFT_PIGMENT_CMF_CSV"]
    fn native_spectral_pigment_actual_official_table_gates_real_color_use() {
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut p = PigmentPanel { weights: [0., 0., 1., 0.], ..PigmentPanel::default() }; // broad scatter original virtual endpoint
        let light = std::env::var_os("PROCRAFT_PIGMENT_D65_CSV").unwrap();
        let observer = std::env::var_os("PROCRAFT_PIGMENT_CMF_CSV").unwrap();
        p.import_light("CIE D65 original", &read_file(std::path::Path::new(&light)).unwrap()).unwrap();
        p.import_observer("CIE 1931 original", &read_file(std::path::Path::new(&observer)).unwrap()).unwrap();
        for _ in 0..3 {
            assert_eq!(frame(&ctx, &mut p, false, vec![]).0, None);
        }
        let r = p.calculate_rect.unwrap();
        assert_eq!(click(&ctx, &mut p, false, r).0, None);
        let d = p.report.as_ref().unwrap().display.unwrap();
        assert!(d.in_gamut);
        assert!(d.sampled.object.iter().all(|v| v.is_finite()));
        let r = p.apply_rect.unwrap();
        assert_eq!(click(&ctx, &mut p, false, r).0, None, "wrong canvas gate cannot apply actual color");
        // Exact source remains admitted after a failed replacement.
        assert!(p.import_light("CIE D65 misleading label", &fake_light()).is_err());
        assert_eq!(p.report.as_ref().unwrap().display, Some(d));
        assert_eq!(p.light.as_ref().unwrap().receipt().official(), Some(Official::D65));
        assert_eq!(frame(&ctx, &mut p, true, vec![]).0, None, "not automatic");
        let r = p.apply_rect.unwrap();
        assert_eq!(click(&ctx, &mut p, true, r).0, Some(d.rgb));
    }
}
