//! Brush controls for the serialized CanvasSession owner. Read on open or invalidation,
//! never from the GPUI paint pass. Deliver changes after the input queue and its
//! returned actions drain. The core's quiescence check cannot observe the host queue.
//! Retain the returned panel through a Studio transaction. Do not hand off the
//! session, switch Studio owners or drop the editor until Keep or Cancel completes.

use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Weak};

pub use menrva_core::live_oil::OilReliefPreset;
use menrva_core::material_status::MaterialOwnerKind;
pub use menrva_core::wet_material::{WetBristle, WetPigment, WetReceipt, WetSettings};
use menrva_core::{BrushInfo, BrushSetInfo, CanvasSession, SourceKind, ToolKind, studio_source_library};

pub const OILS: [OilReliefPreset; 6] = [
    OilReliefPreset::Low,
    OilReliefPreset::Body,
    OilReliefPreset::Ridge,
    OilReliefPreset::BristleRound,
    OilReliefPreset::BristleFlat,
    OilReliefPreset::BristleFan,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TextureRole {
    Shape,
    Grain,
}

impl TextureRole {
    pub fn label(self) -> &'static str {
        match self {
            Self::Shape => "Shape",
            Self::Grain => "Grain",
        }
    }

    fn kind(self) -> SourceKind {
        match self {
            Self::Shape => SourceKind::Shape,
            Self::Grain => SourceKind::Grain,
        }
    }

    /// Request when opening the picker. Keep the original index when filtering.
    /// The shipped-image list uses a different order and a separate blank entry.
    pub fn choices(self) -> Vec<String> {
        studio_source_library(self == Self::Grain)
    }
}

/// The exact working mask from the Studio. No generated tip, inferred source
/// name, full-size file load or conversion of a grain into a tip.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextureView {
    pub side: Option<usize>,
    role: TextureRole,
    pixels: Arc<[u8]>,
}

impl TextureView {
    fn read(session: &CanvasSession, role: TextureRole) -> Self {
        Self::from_pixels(role, session.studio_source(role.kind()))
    }
    fn from_pixels(role: TextureRole, pixels: Vec<u8>) -> Self {
        let side = pixels.len().isqrt();
        Self { side: (side > 0 && side * side == pixels.len()).then_some(side), role, pixels: pixels.into() }
    }

    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }

    pub fn label(&self) -> String {
        match self.side {
            Some(n) => format!("{n} × {n} working mask"),
            None if !self.pixels.is_empty() => "Unavailable mask".into(),
            None => match self.role {
                TextureRole::Shape => "Round tip".into(),
                TextureRole::Grain => "No grain".into(),
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StudioView {
    pub brush_id: u64,
    pub second: bool,
    pub editable: bool,
    pub shape: TextureView,
    pub grain: TextureView,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BrushIntent {
    Select(u64),
    Size(f32),
    Opacity(f32),
    /// The core's optional finger-pressure setting. Never synthesize pen events.
    FingerPressure(f32),
    LiveOil(Option<OilReliefPreset>),
    /// Ordinary finite virtual stock. Spectral preparation and aging have
    /// independent source owners and cannot be reconstructed from a brush.
    Wet(Option<WetSettings>),
    BeginStudio,
    Source(TextureRole, u32),
    KeepStudio,
    CancelStudio,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BrushError {
    WrongSession,
    Busy,
    Stale,
    MissingBrush,
    InvalidSlider,
    StudioBusy,
    StudioNotOwned,
    SourceRefused,
    SpectralOwner,
    OilRefused,
    WetRefused,
}

impl fmt::Display for BrushError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::WrongSession => "This brush panel belongs to another canvas.",
            Self::Busy => "Wait for input to finish before changing brushes.",
            Self::Stale => "Brush or material changed. Refresh the controls.",
            Self::MissingBrush => "The selected brush is unavailable.",
            Self::InvalidSlider => "Enter a finite value between 0 and 1.",
            Self::StudioBusy => "Finish the open Brush Studio first.",
            Self::StudioNotOwned => "This panel does not own the active Brush Studio.",
            Self::SourceRefused => "The texture is unavailable or already selected.",
            Self::SpectralOwner => "Basic wet and Live Oil controls cannot replace this material.",
            Self::OilRefused => "Live Oil declined the change. Check the canvas notice.",
            Self::WetRefused => "Wet Material declined the change. Check the canvas notice.",
        })
    }
}

impl std::error::Error for BrushError {}

/// A view may be cloned for display. Only a successful explicit BeginStudio
/// issues editing authority. Closing the Studio invalidates every old copy.
#[derive(Clone, Debug)]
pub struct BrushPanel {
    owner: Weak<CanvasSession>,
    revision: u64,
    studio_open: Option<Arc<AtomicBool>>,
    pub current: BrushInfo,
    pub tool: ToolKind,
    pub size: f32,
    pub opacity: f32,
    /// Canvas pixels, as calculated by the current core brush or material.
    pub diameter: f32,
    pub pressure: f32,
    pub oil: Option<OilReliefPreset>,
    pub wet: Option<WetSettings>,
    pub wet_label: Option<String>,
    /// Last core stroke receipt, never a balance inferred from displayed RGB.
    pub receipt: Option<WetReceipt>,
    pub native_paper: bool,
    /// An attached canvas is necessary for material activation. Only the
    /// actual core setter can admit an individual layer, profile and tool.
    pub canvas_ready: bool,
    pub spectral: bool,
    pub studio: Option<StudioView>,
}

// A failed spectral readback is not permission to replace a layer's material.
fn protected_material(kind: MaterialOwnerKind) -> bool {
    matches!(kind, MaterialOwnerKind::BoundSpectral | MaterialOwnerKind::BoundAged | MaterialOwnerKind::InvalidBinding)
}

impl BrushPanel {
    fn material_locked(&self, session: &CanvasSession) -> bool {
        self.spectral
            || session.wet_prepared_palette().is_some()
            || protected_material(session.material_custody_status().kind)
    }

    /// Resolve separately when the library opens or changes, never per slider tick.
    pub fn library(session: &CanvasSession) -> Vec<BrushSetInfo> {
        session.brush_library()
    }

    pub fn read(session: &Arc<CanvasSession>) -> Self {
        let info = session.info();
        let wet = session.wet_material_settings();
        let prepared = session.wet_prepared_palette();
        let kind = session.material_custody_status().kind;
        let spectral = prepared.is_some() || protected_material(kind);
        let wet_label = wet.and_then(|settings| {
            if kind == MaterialOwnerKind::InvalidBinding {
                return None;
            }
            if let Some(palette) = prepared.as_ref() {
                let index = WetPigment::ALL.iter().position(|&p| p == settings.material)?;
                let slot = palette.slots().get(index)?;
                Some(format!("{} · {}", index + 1, slot.name()))
            } else {
                (!spectral).then(|| settings.material.label().to_owned())
            }
        });
        let studio = session.studio_brush_id().map(|brush_id| StudioView {
            brush_id,
            second: session.studio_shows_second(),
            editable: false,
            shape: TextureView::read(session, TextureRole::Shape),
            grain: TextureView::read(session, TextureRole::Grain),
        });
        Self {
            owner: Arc::downgrade(session),
            revision: info.revision,
            studio_open: None,
            current: session.current_brush(),
            tool: info.tool,
            size: info.size,
            opacity: info.opacity,
            diameter: info.brush_diameter,
            pressure: session.brush_pressure(),
            oil: session.live_oil_preset(),
            wet,
            wet_label,
            receipt: session.wet_material_receipt(),
            native_paper: session.wet_native_paper_available(),
            canvas_ready: session.canvas_made(),
            spectral,
            studio,
        }
    }

    fn belongs_to(&self, session: &Arc<CanvasSession>) -> bool {
        self.owner.ptr_eq(&Arc::downgrade(session))
    }

    /// Only the same session, Studio brush, active part and working masks can inherit editing authority.
    pub fn refresh(&self, session: &Arc<CanvasSession>) -> Self {
        let mut fresh = Self::read(session);
        if self.belongs_to(session)
            && let (Some(open), Some(prior)) = (&self.studio_open, &self.studio)
            && open.load(Ordering::Acquire)
        {
            let Some(now) = fresh.studio.as_mut().filter(|s| {
                s.brush_id == prior.brush_id
                    && s.second == prior.second
                    && s.shape == prior.shape
                    && s.grain == prior.grain
            }) else {
                open.store(false, Ordering::Release);
                return fresh;
            };
            fresh.studio_open = Some(open.clone());
            now.editable = true;
        }
        fresh
    }

    /// Submit synchronously on the host's exclusive session owner. Do not call
    /// from a native pen callback or race with other Studio writers. Core refusal
    /// notices remain available to the application's one notification consumer.
    pub fn apply(&self, session: &Arc<CanvasSession>, intent: BrushIntent) -> Result<Self, BrushError> {
        if !self.belongs_to(session) {
            return Err(BrushError::WrongSession);
        }
        if !session.touch_input_quiescent() {
            return Err(BrushError::Busy);
        }
        let current = session.info();
        let brush = session.current_brush();
        if current.tool != self.tool
            || brush.id != self.current.id
            || (matches!(intent, BrushIntent::LiveOil(_) | BrushIntent::Wet(_)) && current.revision != self.revision)
            || current.size != self.size
            || current.opacity != self.opacity
            || session.brush_pressure() != self.pressure
            || session.live_oil_preset() != self.oil
            || session.wet_material_settings() != self.wet
        {
            return Err(BrushError::Stale);
        }

        match intent {
            BrushIntent::Source(..) | BrushIntent::KeepStudio | BrushIntent::CancelStudio => {
                return self.edit_studio(session, intent);
            }
            _ if session.studio_brush_id().is_some() || self.studio.is_some() => return Err(BrushError::StudioBusy),
            BrushIntent::BeginStudio => {
                if brush.id == 0 {
                    return Err(BrushError::MissingBrush);
                }
                let _ = session.studio_begin();
                let mut next = Self::read(session);
                let studio = next
                    .studio
                    .as_mut()
                    .filter(|s| s.brush_id == brush.id && !s.second)
                    .ok_or(BrushError::StudioNotOwned)?;
                studio.editable = true;
                next.studio_open = Some(Arc::new(AtomicBool::new(true)));
                return Ok(next);
            }
            BrushIntent::Select(id) => {
                if id == 0 || !session.select_brush_by_id(id) {
                    return Err(BrushError::MissingBrush);
                }
            }
            BrushIntent::Size(v) => session.set_brush_size(slider(v)?),
            BrushIntent::Opacity(v) => session.set_brush_opacity(slider(v)?),
            BrushIntent::FingerPressure(v) => session.set_brush_pressure(slider(v)?),
            BrushIntent::LiveOil(preset) => {
                if preset.is_some() && self.material_locked(session) {
                    return Err(BrushError::SpectralOwner);
                }
                if !session.set_live_oil_preset(preset) {
                    return Err(BrushError::OilRefused);
                }
            }
            BrushIntent::Wet(settings) => {
                if settings.is_some() && self.material_locked(session) {
                    return Err(BrushError::SpectralOwner);
                }
                if settings.is_none() && self.wet.is_none() {
                    return Ok(Self::read(session));
                }
                if !session.set_wet_material_settings(settings) {
                    return Err(BrushError::WetRefused);
                }
            }
        }
        Ok(Self::read(session))
    }

    fn edit_studio(&self, session: &Arc<CanvasSession>, intent: BrushIntent) -> Result<Self, BrushError> {
        let (Some(studio), Some(open)) = (&self.studio, &self.studio_open) else {
            return Err(BrushError::StudioNotOwned);
        };
        if !open.load(Ordering::Acquire)
            || session.studio_brush_id() != Some(studio.brush_id)
            || session.studio_shows_second() != studio.second
        {
            open.store(false, Ordering::Release);
            return Err(BrushError::StudioNotOwned);
        }
        if session.studio_source(SourceKind::Shape).as_slice() != studio.shape.pixels()
            || session.studio_source(SourceKind::Grain).as_slice() != studio.grain.pixels()
        {
            open.store(false, Ordering::Release);
            return Err(BrushError::Stale);
        }
        match intent {
            BrushIntent::Source(role, index) => {
                if !session.set_studio_library_source(role.kind(), index) {
                    return Err(BrushError::SourceRefused);
                }
            }
            BrushIntent::KeepStudio | BrushIntent::CancelStudio => {
                session.studio_end(intent == BrushIntent::KeepStudio);
            }
            _ => return Err(BrushError::StudioNotOwned),
        }
        // Invalidate queued actions referring to the prior Studio snapshot.
        open.store(false, Ordering::Release);
        let mut fresh = Self::read(session);
        if matches!(intent, BrushIntent::Source(..)) {
            let now = fresh
                .studio
                .as_mut()
                .filter(|s| s.brush_id == studio.brush_id && s.second == studio.second)
                .ok_or(BrushError::StudioNotOwned)?;
            now.editable = true;
            fresh.studio_open = Some(Arc::new(AtomicBool::new(true)));
        }
        Ok(fresh)
    }
}

fn slider(value: f32) -> Result<f32, BrushError> {
    (0.0..=1.0).contains(&value).then_some(value).ok_or(BrushError::InvalidSlider)
}
#[cfg(test)]
mod tests {
    use super::*;
    use BrushIntent::*;

    fn alternate(session: &CanvasSession, initial: u64) -> Result<u64, BrushError> {
        BrushPanel::library(session)
            .into_iter()
            .flat_map(|set| set.brushes)
            .find(|item| item.id != 0 && item.id != initial)
            .map(|item| item.id)
            .ok_or(BrushError::MissingBrush)
    }

    #[test]
    fn viewing_and_filtering_do_not_select_open_an_editor_or_recolor() -> Result<(), BrushError> {
        let session = CanvasSession::new(64, 64);
        let before = session.current_brush();
        let rgb = session.color();
        let info = session.info();
        let panel = BrushPanel::read(&session);
        let choice = alternate(&session, before.id)?;
        assert_eq!(panel.current, before);
        assert_eq!(session.current_brush(), before);
        assert_eq!(session.studio_brush_id(), None);
        assert_eq!(panel.size, info.size);
        assert_eq!(panel.opacity, info.opacity);
        assert_eq!(panel.diameter, info.brush_diameter);
        assert_eq!(panel.apply(&session, Select(0)).err(), Some(BrushError::MissingBrush));
        assert_eq!(panel.apply(&session, Select(u64::MAX)).err(), Some(BrushError::MissingBrush));
        assert_eq!(session.current_brush(), before);
        let selected = panel.apply(&session, Select(choice))?;
        assert_eq!(Some(selected.current.clone()), session.brush_by_id(choice));
        assert_eq!(selected.current.id, choice);
        assert_eq!(panel.apply(&session, Size(0.125)).err(), Some(BrushError::Stale));
        assert_eq!(selected.apply(&session, Select(before.id))?.current, before);
        assert_eq!(session.color(), rgb);
        assert_eq!(session.info().revision, info.revision);
        Ok(())
    }

    #[test]
    fn sliders_round_trip_and_reject_invalid_or_foreign_input() -> Result<(), BrushError> {
        let session = CanvasSession::new(64, 64);
        let other = CanvasSession::new(64, 64);
        let original = BrushPanel::read(&session);
        let other_size = other.info().size;
        assert_eq!(original.apply(&other, Size(0.25)).err(), Some(BrushError::WrongSession));
        assert_eq!(other.info().size, other_size);
        for value in [-0.01, 1.01, f32::NAN, f32::INFINITY, f32::NEG_INFINITY] {
            for intent in [Size(value), Opacity(value), FingerPressure(value)] {
                assert_eq!(original.apply(&session, intent).err(), Some(BrushError::InvalidSlider));
            }
        }
        assert_eq!(session.info().size, original.size);
        assert_eq!(session.info().opacity, original.opacity);
        assert_eq!(session.brush_pressure(), original.pressure);
        let mut panel = original.clone();
        for value in [0.0, 0.375, 1.0] {
            panel = panel
                .apply(&session, Size(value))?
                .apply(&session, Opacity(value))?
                .apply(&session, FingerPressure(value))?;
            assert_eq!((panel.size, panel.opacity, panel.pressure), (value, value, value));
            assert_eq!(panel.diameter, session.info().brush_diameter);
        }
        assert_eq!(panel.current, original.current);
        session.set_tool(ToolKind::Erase);
        let untouched = session.info().opacity;
        assert_eq!(panel.apply(&session, Opacity(0.25)).err(), Some(BrushError::Stale));
        assert_eq!(session.info().opacity, untouched);
        Ok(())
    }

    #[test]
    fn a_studio_observer_cannot_edit_or_close_another_transaction() -> Result<(), BrushError> {
        let session = CanvasSession::new(64, 64);
        let other = CanvasSession::new(64, 64);
        let open = BrushPanel::read(&session).apply(&session, BeginStudio)?;
        let observer = BrushPanel::read(&session);
        assert!(observer.studio.as_ref().is_some_and(|s| !s.editable));
        assert_eq!(observer.apply(&session, BeginStudio).err(), Some(BrushError::StudioBusy));
        for intent in [Source(TextureRole::Shape, 0), KeepStudio, CancelStudio] {
            assert_eq!(observer.apply(&session, intent).err(), Some(BrushError::StudioNotOwned));
            assert_eq!(open.apply(&other, intent).err(), Some(BrushError::WrongSession));
        }
        assert_eq!(session.studio_brush_id(), Some(open.current.id));
        assert_eq!(other.studio_brush_id(), None);
        let reopened = open.refresh(&session).apply(&session, CancelStudio)?.apply(&session, BeginStudio)?;
        assert_eq!(open.apply(&session, KeepStudio).err(), Some(BrushError::StudioNotOwned));
        assert!(reopened.apply(&session, CancelStudio)?.studio.is_none());
        Ok(())
    }

    fn changed_source(
        panel: &BrushPanel,
        session: &Arc<CanvasSession>,
        role: TextureRole,
    ) -> Result<BrushPanel, BrushError> {
        let before = session.studio_source(role.kind());
        let mut current = panel.clone();
        for (index, _) in role.choices().into_iter().enumerate() {
            let index = u32::try_from(index).map_err(|_| BrushError::SourceRefused)?;
            match current.apply(session, Source(role, index)) {
                Ok(next) => {
                    current = next;
                    if session.studio_source(role.kind()) != before {
                        return Ok(current);
                    }
                }
                Err(BrushError::SourceRefused) => continue,
                Err(error) => return Err(error),
            }
        }
        Err(BrushError::SourceRefused)
    }

    #[test]
    fn exact_shape_and_grain_masks_follow_their_own_catalogues_and_studio_decisions() -> Result<(), BrushError> {
        let session = CanvasSession::new(64, 64);
        let shape = TextureRole::Shape;
        let grain = TextureRole::Grain;
        assert_eq!(shape.choices(), studio_source_library(false));
        assert_eq!(grain.choices(), studio_source_library(true));
        assert_ne!(shape.choices(), grain.choices());
        let panel = BrushPanel::read(&session).apply(&session, BeginStudio)?;
        let initial = panel.studio.as_ref().ok_or(BrushError::StudioNotOwned)?;
        assert!(initial.editable);
        for role in [shape, grain] {
            assert_eq!(panel.apply(&session, Source(role, u32::MAX)).err(), Some(BrushError::SourceRefused));
        }
        assert_eq!(panel.refresh(&session).studio, panel.studio);
        let first = changed_source(&panel, &session, shape)?;
        assert_eq!(panel.apply(&session, KeepStudio).err(), Some(BrushError::StudioNotOwned));
        let with_shape = first.studio.as_ref().ok_or(BrushError::StudioNotOwned)?;
        assert_ne!(with_shape.shape, initial.shape);
        assert_eq!(with_shape.grain, initial.grain);
        assert_eq!(with_shape.shape.pixels(), session.studio_source(SourceKind::Shape).as_slice());
        let second = changed_source(&first, &session, grain)?;
        let with_both = second.studio.as_ref().ok_or(BrushError::StudioNotOwned)?;
        assert_eq!(with_both.shape, with_shape.shape);
        assert_ne!(with_both.grain, initial.grain);
        assert_eq!(with_both.grain.pixels(), session.studio_source(SourceKind::Grain).as_slice());
        let rolled_back = second.apply(&session, CancelStudio)?.apply(&session, BeginStudio)?;
        assert_eq!(rolled_back.studio, panel.studio);
        let edited = changed_source(&rolled_back, &session, grain)?;
        let kept = edited.apply(&session, KeepStudio)?.apply(&session, BeginStudio)?;
        assert_eq!(kept.studio, edited.studio);
        assert_eq!(kept.apply(&session, CancelStudio)?.current.id, panel.current.id);
        Ok(())
    }

    #[test]
    fn refresh_cannot_adopt_an_externally_changed_mask() -> Result<(), BrushError> {
        let session = CanvasSession::new(64, 64);
        let open = BrushPanel::read(&session).apply(&session, BeginStudio)?;
        let original = session.studio_source(SourceKind::Grain);
        for (i, _) in TextureRole::Grain.choices().iter().enumerate() {
            let index = u32::try_from(i).map_err(|_| BrushError::SourceRefused)?;
            if session.set_studio_library_source(SourceKind::Grain, index)
                && session.studio_source(SourceKind::Grain) != original
            {
                let updated = open.refresh(&session);
                assert!(updated.studio.is_some_and(|s| !s.editable));
                assert_eq!(open.apply(&session, CancelStudio).err(), Some(BrushError::StudioNotOwned));
                assert_eq!(session.studio_brush_id(), Some(open.current.id));
                session.studio_end(false);
                return Ok(());
            }
        }
        Err(BrushError::SourceRefused)
    }

    #[test]
    fn material_refusals_preserve_the_library_and_consumer_notices() {
        let session = CanvasSession::new(64, 64);
        let panel = BrushPanel::read(&session);
        let rgb = session.color();
        let settings = WetSettings { binder_share: menrva_core::oil_transport::ONE + 1, ..WetSettings::default() };
        assert_eq!(panel.apply(&session, Wet(Some(settings))).err(), Some(BrushError::WetRefused));
        // This session has no attached drawing canvas. A mode must not be
        // reported as enabled just because the user chose a valid preset.
        assert_eq!(panel.apply(&session, LiveOil(Some(OilReliefPreset::Body))).err(), Some(BrushError::OilRefused));
        let actual = panel.refresh(&session);
        assert_eq!(actual.current, panel.current);
        assert_eq!(session.color(), rgb);
        assert!(!actual.canvas_ready);
        assert!(actual.oil.is_none() && actual.wet.is_none() && actual.receipt.is_none());
        assert!(session.take_wet_material_notice().is_some_and(|(_, error)| error));
        assert!(session.take_live_oil_notice().is_some_and(|(_, error)| error));
    }

    /// Run only in the serial native qualification job with a real adapter.
    #[test]
    #[ignore = "requires an actual offscreen GPU canvas"]
    fn real_canvas_switches_virtual_modes_without_replacing_the_library_brush() -> Result<(), BrushError> {
        let session = CanvasSession::new(64, 64);
        assert!(session.prepare_offscreen(), "a working GPU is required");
        let before = BrushPanel::read(&session);
        let rgb = session.color();
        let preset = OilReliefPreset::Body;
        let oil = before.apply(&session, LiveOil(Some(preset)))?;
        assert_eq!(oil.oil, Some(preset));
        assert!(oil.wet.is_none());
        let settings =
            WetSettings { bristle: WetBristle::Fan, material: WetPigment::DeepBlue, ..WetSettings::default() };
        let wet = oil.apply(&session, Wet(Some(settings)))?;
        assert!(wet.oil.is_none());
        assert_eq!(wet.wet, Some(settings));
        assert_eq!(wet.wet_label.as_deref(), Some(settings.material.label()));
        let off = wet.apply(&session, Wet(None))?;
        assert!(off.oil.is_none() && off.wet.is_none());
        assert_eq!(off.current, before.current);
        assert_eq!(session.color(), rgb);
        Ok(())
    }
}

#[cfg(test)]
mod portable_tests {
    use super::*;

    #[test]
    fn unresolved_material_never_enables_basic_modes() {
        use MaterialOwnerKind::*;
        for kind in [BoundSpectral, BoundAged, InvalidBinding] {
            assert!(protected_material(kind));
        }
        for kind in [Waiting, Ordinary, Relief, VirtualWet] {
            assert!(!protected_material(kind));
        }
    }

    #[test]
    fn shape_and_grain_preserve_distinct_source_semantics() {
        let shape = TextureRole::Shape;
        let grain = TextureRole::Grain;
        assert_eq!(shape.kind(), SourceKind::Shape);
        assert_eq!(grain.kind(), SourceKind::Grain);
        assert_eq!(TextureView::from_pixels(shape, vec![]).label(), "Round tip");
        assert_eq!(TextureView::from_pixels(grain, vec![]).label(), "No grain");
        let pixels = vec![0, 52, 193, 255];
        let tip = TextureView::from_pixels(shape, pixels.clone());
        let paper = TextureView::from_pixels(grain, pixels.clone());
        assert_ne!(tip, paper);
        assert_eq!(tip.side, Some(2));
        assert_eq!(tip.pixels(), pixels.as_slice());
        let broken = TextureView::from_pixels(grain, vec![0, 1, 2]);
        assert_eq!(broken.side, None);
        assert_eq!(broken.label(), "Unavailable mask");
    }

    #[test]
    fn no_nonfinite_or_out_of_range_slider_becomes_a_valid_setting() {
        for v in [f32::MIN, -f32::EPSILON, 1. + f32::EPSILON, f32::MAX, f32::NEG_INFINITY, f32::INFINITY, f32::NAN] {
            assert_eq!(slider(v), Err(BrushError::InvalidSlider));
        }
        for v in [0., f32::MIN_POSITIVE, 0.84375, 1.] {
            assert_eq!(slider(v), Ok(v));
        }
    }
}
