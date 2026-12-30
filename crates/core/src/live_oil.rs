//! First-party, session-local live relief mode. Separate from ordinary Brush library settings.
//! All amounts are dimensionless artistic controls, not calibrated physics or pigment chemistry.
use crate::{CanvasSession, State, ToolKind};
use menrva_engine::{
    brush::{Brush, Taper},
    geom::Vec2,
    oil_bristle::{Layout, MaskBank, Parameters},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OilReliefPreset {
    Low,
    Body,
    Ridge,
    BristleRound,
    BristleFlat,
    BristleFan,
}

impl OilReliefPreset {
    pub fn short(self) -> &'static str {
        match self {
            Self::Low => "OIL L",
            Self::Body => "OIL B",
            Self::Ridge => "OIL R",
            Self::BristleRound => "BRISTLE R",
            Self::BristleFlat => "BRISTLE F",
            Self::BristleFan => "BRISTLE FAN",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Low => "Low",
            Self::Body => "Body",
            Self::Ridge => "Ridge",
            Self::BristleRound => "Round bristles",
            Self::BristleFlat => "Flat bristles",
            Self::BristleFan => "Fan bristles",
        }
    }
    /// Virtual amount per actual full-alpha dab and own paint share. No chemistry.
    pub(crate) fn amounts(self) -> (f32, f32) {
        match self {
            Self::Low => (0.22, 0.85),
            Self::Body => (0.55, 0.70),
            Self::Ridge => (0.92, 0.82),
            Self::BristleRound => (0.55, 0.70),
            Self::BristleFlat => (0.55, 0.70),
            Self::BristleFan => (0.55, 0.70),
        }
    }
    pub(crate) fn bristle_parameters(self) -> Option<Parameters> {
        let layout = match self {
            Self::BristleRound => Layout::Round,
            Self::BristleFlat => Layout::Flat,
            Self::BristleFan => Layout::Fan,
            _ => return None,
        };
        Some(Parameters { layout, ..Parameters::default() })
    }
    pub(crate) fn contact_bank(self) -> Option<(u64, &'static MaskBank)> {
        static BANKS: [std::sync::OnceLock<Option<MaskBank>>; 3] = [const { std::sync::OnceLock::new() }; 3];
        let p = self.bristle_parameters()?;
        let index = match p.layout {
            Layout::Round => 0,
            Layout::Flat => 1,
            Layout::Fan => 2,
        };
        let bank = BANKS.get(index)?.get_or_init(|| MaskBank::build(p).ok()).as_ref()?;
        Some((0x5043_4252_4953_4c00 + index as u64, bank))
    }
}

/// An independently authored brush envelope. Its visual tip is supplied to the actual
/// native Canvas explicitly. No library records, selected brush or brush settings are changed.
fn base_brush() -> &'static Brush {
    static BASE: std::sync::OnceLock<Brush> = std::sync::OnceLock::new();
    BASE.get_or_init(|| {
        let mut b = Brush::round_pen();
        b.name = "Live Oil Relief".to_owned();
        b.spacing = 0.20;
        b.streamline = 0.03;
        b.pressure_size = 0.40;
        // Relief uses the engine's post-easing pressure flow. Easing pressure
        // itself through the 2.5 opacity exponent would quantize a light dab to zero.
        b.pressure_opacity = 0.0;
        b.set_setting("pressure_flow", 1.0);
        b.flow = 0.80;
        b.min_size = 2.0;
        b.max_size = 120.0;
        b.pen_taper = Taper::NONE;
        b.touch_taper = Taper::NONE;
        b
    })
}
pub(crate) fn brush(preset: OilReliefPreset) -> Brush {
    let mut b = base_brush().clone();
    if preset.bristle_parameters().is_some() {
        // Contact geometry itself is pressure dependent. Do not also shrink
        // its nominal footprint with an unrelated pressure-size curve.
        b.pressure_size = 0.0;
        b.set_setting("input_style", 2.0);
        b.shape.follow = 1.0;
    }
    b
}

/// One original 64-pixel mask. Uneven soft bristle bands intersect an elliptical footprint.
/// This is an authored digital mark, not measured bristles or pigment simulation.
pub(crate) fn mask() -> &'static [u8] {
    static MASK: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    MASK.get_or_init(|| {
        let (w, h) = (64, 64);
        (0..h)
            .flat_map(|y| {
                (0..w).map(move |x| {
                    let u = (x as f32 + 0.5) / 32.0 - 1.0;
                    let v = (y as f32 + 0.5) / 32.0 - 1.0;
                    let r = (u * u + 1.24 * v * v).sqrt();
                    let edge = ((1.0 - r) * 7.0).clamp(0.0, 1.0);
                    let rib = 0.76 + 0.15 * (19.0 * v + 1.6 * u).sin() + 0.09 * (31.0 * v - 4.0 * u).sin();
                    (255.0 * edge * rib.clamp(0.48, 1.0)).round() as u8
                })
            })
            .collect()
    })
}
pub(crate) fn diameter(slider: f32, scale: f32) -> f32 {
    (base_brush().diameter(slider) * scale).clamp(2.0, 120.0)
}

impl State {
    /// Return the current actual eligibility, not capability inferred from selected brush.
    pub(crate) fn live_oil_why(&self) -> Option<&'static str> {
        if self.tool != ToolKind::Paint {
            return Some("Choose the Paint tool for Live Oil Relief.");
        }
        if !crate::layer_store::oil_encoding(&self.doc) {
            return Some("Live Oil Relief requires built-in sRGB, without a custom profile.");
        }
        if u64::from(self.doc.width()) * u64::from(self.doc.height()) > 2048 * 2048 {
            return Some("Live Oil Relief is limited to 4,194,304 canvas pixels (2048 × 2048 equivalent).");
        }
        if self.scene.is_some() {
            return Some("Oil material stores are not yet supported on model texture sets.");
        }
        if self.pad_strokes.is_some()
            || self.plugin_artwork.is_some()
            || self.adjusting
            || self.pencil
            || self.transform.is_some()
        {
            return Some("Close the editor, transform or adjustment before using Live Oil Relief.");
        }
        if !self.doc.stroke_guide().copies(Vec2::ZERO).is_empty() {
            return Some("Live Oil Relief does not yet support symmetry.");
        }
        let layer = self.doc.current();
        if self.doc.is_locked(layer)
            || self.doc.unseen(layer).is_some()
            || self.doc.layer(layer).is_none_or(|l| {
                l.kind != menrva_engine::document::LayerKind::Paint || l.drawn_from_data() || l.alpha_lock
            })
        {
            return Some("Choose an unlocked, visible ordinary paint layer without alpha lock.");
        }
        let Some(canvas) = self.canvas.as_ref().filter(|_| self.gpu.is_some()) else {
            return Some("Wait for the drawing canvas to be ready.");
        };
        if canvas.store(layer).is_some_and(|s| s.kind != menrva_gpu::STORE_OIL_RELIEF) {
            return Some("This layer has another material store. Choose a different ordinary layer.");
        }
        if canvas.stores().iter().any(|(id, s)| *id != layer && menrva_gpu::is_oil_kind(s.kind)) {
            return Some("Only one live relief layer is supported. Select that layer to continue.");
        }
        None
    }
    pub(crate) fn live_oil_refuse(&mut self, why: &str) {
        self.live_oil_notice = Some((why.to_owned(), true));
    }
}

impl CanvasSession {
    /// This is deliberately native desktop Rust, not an additional remote plugin API.
    pub fn live_oil_preset(&self) -> Option<OilReliefPreset> {
        self.shared.lock().live_oil
    }
    pub fn set_live_oil_preset(&self, preset: Option<OilReliefPreset>) -> bool {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        if let Some(preset) = preset {
            // The held completed lift is not committed yet, even when
            // stroke_open has already cleared. Do not substitute relief.
            if st.held_wet_material_input() {
                st.live_oil_refuse(crate::tr(
                    "Wait for the plugin-held Wet Material input to finish before enabling Live Oil Relief.",
                ));
                self.shared.frame(st);
                return false;
            }
            // Wet Material owns settled input until its actual lift or
            // explicit cancellation. finish_stroke() cancels that pending
            // owner, so activation must refuse BEFORE ordinary settlement,
            // including while a frame still holds its queued real samples.
            // Shared::lock has already ordered any queued completed lift.
            if st.wet_pending.is_some()
                || (st.wet_settings.is_some() && self.shared.stroke_open.load(std::sync::atomic::Ordering::Acquire))
            {
                st.live_oil_refuse(crate::tr(
                    "Lift the pen or cancel the active Wet Material stroke before enabling Live Oil Relief.",
                ));
                self.shared.frame(st);
                return false;
            }
            if let Some(why) = st.live_oil_why() {
                st.live_oil_refuse(why);
                self.shared.frame(st);
                return false;
            }
            // None at stroke start selects the fixed tip. Admit a bristle bank
            // before settling the current tool so a failed build cannot substitute it.
            if preset.bristle_parameters().is_some() && preset.contact_bank().is_none() {
                st.live_oil_refuse(crate::tr("Live Oil contact masks could not be admitted."));
                self.shared.frame(st);
                return false;
            }
            st.finish_stroke();
            st.settle_but_beside();
            st.wet_settings = None;
            st.wet_preparation = None;
            st.live_oil = Some(preset);
            let kind = if preset.bristle_parameters().is_some() {
                "Reduced-order deformable bristles, with pressure, lean, direction and elastic lag selecting a bounded contact mask."
            } else {
                "Independent pressure relief brush with the original fixed mask."
            };
            st.live_oil_notice = Some((
                format!(
                    "Live Oil / {}: {kind} Uses the size and opacity sliders. One sRGB layer; no calibrated pigment chemistry. Exit via Brushes +.",
                    preset.label()
                ),
                false,
            ));
        } else {
            if st.live_oil.is_none() {
                return true;
            }
            st.finish_stroke();
            st.settle_but_beside();
            st.live_oil = None;
            st.live_oil_notice = Some((
                "Live Oil off. Its material remains until an ordinary layer edit flattens it; undo restores it."
                    .to_owned(),
                false,
            ));
        }
        self.shared.frame(st);
        true
    }
    pub fn take_live_oil_notice(&self) -> Option<(String, bool)> {
        self.shared.lock().live_oil_notice.take()
    }
}
