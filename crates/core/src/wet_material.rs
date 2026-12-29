//! Native, bounded Wet Material paint owner. Uses exact virtual pigment slots,
//! never derives an identity from the selected RGB brush. The whole stroke is
//! staged against the actual GPU owner and becomes one undoable edit at lift.
use crate::{
    CanvasSession, PenSample, PointerKind, State, ToolKind,
    live_oil::{self, OilReliefPreset},
    oil_native_path as path,
    oil_render::Renderer,
    oil_transport::{self as t, BrushLoad, Film, Rates, Stock},
    oil_transport_planes as planes,
};
use menrva_engine::material_binding::MaterialBinding;
use menrva_engine::{
    document::LayerId,
    geom::{IRect, Vec2},
    input::{Pointer, Sample},
    stroke::{InputSettings, Stamp, StrokeBuilder},
};
use menrva_gpu::{STORE_OIL_MATERIAL, is_oil_kind};
#[cfg(test)]
mod activation_tests;
#[cfg(test)]
mod alpha_lock_noop_tests;
mod bound;
#[cfg(test)]
mod carrier_only_tests;
#[cfg(test)]
mod crowding_tests;
#[cfg(test)]
mod edge_footprint_tests;
#[cfg(test)]
mod plugin_wait_tests;
#[cfg(test)]
mod preset_capture_tests;
#[cfg(test)]
mod pressure_squeeze_tests;
#[cfg(test)]
mod relief_contact_tests;
#[cfg(test)]
mod settled_stamp_tests;
#[cfg(test)]
mod tool_choice_tests;
pub use bound::{BoundWetInfo, CureSettings, WetCohortReceipt};
pub(crate) use bound::{InfoCache, Preparation};
use menrva_engine::oil_bristle_continuous::{self as continuous, Footprint};
impl planes::AnalyticContact for Footprint {
    fn raster(&self, center: [f64; 2], radius: f64, rect: planes::Rect) -> Result<Vec<f32>, planes::Error> {
        let (x, y, w, h) = rect.xywh();
        Footprint::raster(
            self,
            center,
            radius / menrva_engine::oil_bristle::MASK_RADIUS_SCALE,
            continuous::Rect { origin: [x as i32, y as i32], size: [w as usize, h as usize] },
        )
        .map(|r| r.coverage)
        .map_err(|_| planes::Error::Contact)
    }
    fn normal_load(&self) -> Option<f64> {
        Some(self.pressure())
    }
    fn drag_anisotropy(&self) -> Option<[f64; 2]> {
        Some(Footprint::drag_anisotropy(self))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WetPigment {
    WarmEarth,
    DeepBlue,
    LakeRed,
    PaleLight,
}
impl WetPigment {
    pub const ALL: [Self; 4] = [Self::WarmEarth, Self::DeepBlue, Self::LakeRed, Self::PaleLight];
    pub fn label(self) -> &'static str {
        match self {
            Self::WarmEarth => "Virtual warm earth",
            Self::DeepBlue => "Virtual deep blue",
            Self::LakeRed => "Virtual lake red",
            Self::PaleLight => "Virtual pale light",
        }
    }
    fn slot(self) -> usize {
        match self {
            Self::WarmEarth => 0,
            Self::DeepBlue => 1,
            Self::LakeRed => 2,
            Self::PaleLight => 3,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WetBristle {
    Round,
    Flat,
    Fan,
}
impl WetBristle {
    pub const ALL: [Self; 3] = [Self::Round, Self::Flat, Self::Fan];
    pub fn label(self) -> &'static str {
        match self {
            Self::Round => "Round",
            Self::Flat => "Flat",
            Self::Fan => "Fan",
        }
    }
    fn preset(self) -> OilReliefPreset {
        match self {
            Self::Round => OilReliefPreset::BristleRound,
            Self::Flat => OilReliefPreset::BristleFlat,
            Self::Fan => OilReliefPreset::BristleFan,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WetSettings {
    pub material: WetPigment,
    pub bristle: WetBristle,
    pub continuous_contact: bool,
    /// Optional compliant directional shape strain on continuous native lobes.
    /// Session draft, not an extra pressure, pigment, age or opacity multiplier.
    pub ribbon_strain: u16,
    /// Optional paired continuous contact center cohesion before the actual envelope.
    /// No fluid volume, capillary bridge, age or opacity is inferred.
    pub bundle_cohesion: u16,
    /// Optional final continuous-lobe guidance of the existing signed drag budget.
    /// It does not create motion, extra stock, or a measured permeability.
    pub bristle_drag_guidance: u16,
    /// Explicit actual native paper height contact, not absorption.
    pub native_paper_contact: bool,
    /// Optional normalized load-dependent contact with the original native paper.
    /// Requires the actual continuous bristle footprint; not the stroke opacity.
    pub pressure_paper_reach: bool,
    /// Opt-in virtual skimming of exact pre-stroke material relief.
    /// Requires continuous contact; not an extra paint stock or opacity.
    pub relief_contact: u16,
    /// Finite amount introduced when one stroke begins; zero picks/smears only.
    /// Returned paint leaves the brush on lift, not a persistent hidden supply.
    pub stroke_load: u32,
    pub binder_share: u16,
    pub mobility: u16,
    pub viscosity: u16,
    /// Optional local virtual concentration-dependent mobility of stored mobile paint.
    /// Does not change brush charge, binder share, optical identity or cure.
    pub pigment_crowding: u16,
    /// Optional mobile-film depth response for leveling and pressure squeeze.
    /// An artistic session setting, not a measured film thickness.
    pub film_depth_flow: u16,
    /// Chronological-only signed response to actual retained surface tracer.
    /// No new chemistry, real solvent formula, or automatic clock.
    pub volatile_gradient_drag: i16,
    pub drag: u16,
    pub leveling: u16,
    /// Opt-in outward face flow from actual settled continuous load.
    /// Zero keeps prior wet material behavior. This is not physical pressure.
    pub pressure_squeeze: u16,
    /// Explicit virtual face-flow resistance; zero retains the original transport.
    /// Not a calibrated yield stress, nor an additional contact/opacity gate.
    pub yield_threshold: u16,
    pub pickup: u16,
    pub deposit: u16,
}
impl Default for WetSettings {
    fn default() -> Self {
        Self {
            material: WetPigment::WarmEarth,
            bristle: WetBristle::Flat,
            continuous_contact: false,
            ribbon_strain: 0,
            bundle_cohesion: 0,
            bristle_drag_guidance: 0,
            native_paper_contact: false,
            pressure_paper_reach: false,
            relief_contact: 0,
            stroke_load: 350_000,
            binder_share: 360,
            mobility: t::ONE,
            viscosity: 150,
            pigment_crowding: 0,
            film_depth_flow: 0,
            volatile_gradient_drag: 0,
            drag: 350,
            leveling: 120,
            pressure_squeeze: 0,
            yield_threshold: 0,
            pickup: 200,
            deposit: 300,
        }
    }
}
impl WetSettings {
    /// Explicitly map an original Oil Studio material-study catalogue ID to
    /// editable virtual wet transport starting values. The installed RGB
    /// brush copy, current actual material slot, binder, bristle, palette
    /// and curing formulation are independent and never inferred.
    /// Only five supported authored hints map; chronological first native
    /// mode omits leveling and disables untracked directional drag.
    pub fn with_oil_study(self, id: u16, chronological: bool) -> Option<Self> {
        if !self.valid() {
            return None;
        }
        let h = crate::oil_studio::preset(id)?.future;
        if h.values().into_iter().any(|n| n > 100) {
            return None;
        }
        let rate = |value: u8| ((u32::from(value) * u32::from(t::ONE) + 50) / 100) as u16;
        let mapped = Self {
            stroke_load: u32::from(h.load_capacity) * 8500,
            deposit: rate(h.deposit_amount),
            pickup: rate(h.pickup_fraction),
            viscosity: rate(h.flow_resistance),
            leveling: if chronological { 0 } else { rate(h.leveling) },
            drag: if chronological { 0 } else { self.drag },
            pressure_squeeze: if chronological { 0 } else { self.pressure_squeeze },
            volatile_gradient_drag: if chronological { 0 } else { self.volatile_gradient_drag },
            ..self
        };
        mapped.valid().then_some(mapped)
    }
    /// Only for the later, qualified native age-preserving flow route.
    /// Catalog leveling is now consumed; the artist's existing drag is
    /// retained independently. No catalogue hint owns a cure parameter.
    pub fn with_oil_study_aged_flow(self, id: u16) -> Option<Self> {
        self.with_oil_study(id, false)
    }
    fn valid(self) -> bool {
        (self.ribbon_strain == 0 || self.continuous_contact)
            && (self.bundle_cohesion == 0 || self.continuous_contact)
            && self.bundle_cohesion <= continuous::MAX_BUNDLE_COHESION
            && (self.bristle_drag_guidance == 0 || self.continuous_contact)
            && self.bristle_drag_guidance <= t::ONE
            && (self.pressure_squeeze == 0 || self.continuous_contact)
            && (self.relief_contact == 0 || self.continuous_contact)
            && self.ribbon_strain <= continuous::MAX_RIBBON_STRAIN
            && (!self.pressure_paper_reach || (self.native_paper_contact && self.continuous_contact))
            && self.stroke_load <= t::BRUSH_CAP / 2
            && self.volatile_gradient_drag.unsigned_abs() <= t::ONE
            && [
                self.binder_share,
                self.mobility,
                self.viscosity,
                self.pigment_crowding,
                self.film_depth_flow,
                self.drag,
                self.leveling,
                self.pressure_squeeze,
                self.relief_contact,
                self.yield_threshold,
                self.pickup,
                self.deposit,
            ]
            .iter()
            .all(|&n| n <= t::ONE)
    }
    fn rates(self) -> Rates {
        Rates {
            mobility: self.mobility,
            viscosity: self.viscosity,
            pigment_crowding: self.pigment_crowding,
            film_depth_flow: self.film_depth_flow,
            volatile_gradient_drag: self.volatile_gradient_drag,
            drag: self.drag,
            leveling: self.leveling,
            pressure_squeeze: self.pressure_squeeze,
            yield_threshold: self.yield_threshold,
            pickup: self.pickup,
            deposit: self.deposit,
            setting: 0,
        }
    }
    fn brush(self) -> Result<BrushLoad, t::Error> {
        let binder = (u64::from(self.stroke_load) * u64::from(self.binder_share) / u64::from(t::ONE)) as u32;
        let mut stock = [0; t::CHANNELS];
        *stock.get_mut(self.material.slot()).ok_or(t::Error::Amount)? = self.stroke_load - binder;
        stock[t::BINDER] = binder;
        BrushLoad::new((self.stroke_load * 2).max(t::CELL_CAP), Stock::new(stock)?)
    }
}
#[cfg(test)]
mod catalogue_material_tests {
    use super::*;
    #[test]
    fn oil_catalogue_age_flow_variant_exactly_preserves_independent_drag_and_curative_identity() {
        let base = WetSettings {
            material: WetPigment::DeepBlue,
            bristle: WetBristle::Fan,
            continuous_contact: true,
            native_paper_contact: true,
            pressure_paper_reach: true,
            binder_share: 333,
            mobility: 711,
            drag: 299,
            ..WetSettings::default()
        };
        for id in 1..=100 {
            let safe = base.with_oil_study(id, true).unwrap();
            let live = base.with_oil_study_aged_flow(id).unwrap();
            let stock = base.with_oil_study(id, false).unwrap();
            assert_eq!(live, stock);
            assert!(live.native_paper_contact && safe.native_paper_contact);
            assert!(live.pressure_paper_reach && safe.pressure_paper_reach);
            assert_eq!(live.drag, base.drag);
            assert_eq!((safe.drag, safe.leveling), (0, 0));
            assert_eq!(
                (live.material, live.bristle, live.continuous_contact, live.binder_share, live.mobility),
                (base.material, base.bristle, base.continuous_contact, base.binder_share, base.mobility)
            );
        }
        assert_eq!(base.with_oil_study_aged_flow(11).unwrap().leveling, 983);
        assert_eq!(base.with_oil_study_aged_flow(71).unwrap().leveling, 82);
        assert!(base.with_oil_study_aged_flow(0).is_none());
    }
    #[test]
    fn virtual_yield_is_independent_of_oil_studies_and_default_is_exactly_disabled() {
        let default = WetSettings::default();
        assert_eq!(default.yield_threshold, 0);
        assert_eq!(default.rates().yield_threshold, 0);
        let selected = WetSettings { yield_threshold: 384, ..default };
        for id in 1..=100 {
            assert_eq!(selected.with_oil_study(id, false).unwrap().rates().yield_threshold, 384);
            assert_eq!(selected.with_oil_study_aged_flow(id).unwrap().yield_threshold, 384);
        }
        assert!(!WetSettings { yield_threshold: t::ONE + 1, ..default }.valid());
    }

    #[test]
    fn oil_ribbon_strength_is_explicit_and_independent_of_catalogue_transport() {
        let default = WetSettings::default();
        assert_eq!(default.ribbon_strain, 0);
        assert!(!WetSettings { ribbon_strain: 1, ..default }.valid());
        let selected = WetSettings { continuous_contact: true, ribbon_strain: 736, ..default };
        assert!(selected.valid());
        assert!(!WetSettings { ribbon_strain: continuous::MAX_RIBBON_STRAIN + 1, ..selected }.valid());
        for id in 1..=100 {
            assert_eq!(selected.with_oil_study(id, false).unwrap().ribbon_strain, 736);
            assert_eq!(selected.with_oil_study_aged_flow(id).unwrap().ribbon_strain, 736);
        }
    }
    #[test]
    fn oil_bundle_cohesion_is_explicit_and_catalogue_does_not_infer_it() {
        let default = WetSettings::default();
        assert_eq!(default.bundle_cohesion, 0);
        assert!(!WetSettings { bundle_cohesion: 1, ..default }.valid());
        let selected = WetSettings { continuous_contact: true, bundle_cohesion: 736, ..default };
        assert!(selected.valid());
        assert!(!WetSettings { bundle_cohesion: continuous::MAX_BUNDLE_COHESION + 1, ..selected }.valid());
        for id in 1..=100 {
            assert_eq!(selected.with_oil_study(id, false).unwrap().bundle_cohesion, 736);
            assert_eq!(selected.with_oil_study_aged_flow(id).unwrap().bundle_cohesion, 736);
            assert_eq!(default.with_oil_study(id, false).unwrap().bundle_cohesion, 0);
        }
    }
    #[test]
    fn oil_bristle_drag_guidance_is_explicit_independent_of_catalogue_and_stock() {
        let old = WetSettings::default();
        assert_eq!(old.bristle_drag_guidance, 0);
        assert!(!WetSettings { bristle_drag_guidance: 1, ..old }.valid());
        let selected = WetSettings { continuous_contact: true, bristle_drag_guidance: 831, ..old };
        assert!(selected.valid());
        assert!(!WetSettings { bristle_drag_guidance: t::ONE + 1, ..selected }.valid());
        assert!(WetSettings { drag: 0, ..selected }.valid());
        assert_eq!(selected.rates(), old.rates());
        assert_eq!(selected.brush().unwrap(), old.brush().unwrap());
        for id in 1..=100 {
            assert_eq!(selected.with_oil_study(id, false).unwrap().bristle_drag_guidance, 831);
            assert_eq!(selected.with_oil_study_aged_flow(id).unwrap().bristle_drag_guidance, 831);
            assert_eq!(old.with_oil_study(id, false).unwrap().bristle_drag_guidance, 0);
        }
    }
    #[test]
    fn oil_catalogue_all_100_unique_explicit_wet_drafts_and_age_subset() {
        let base = WetSettings {
            material: WetPigment::DeepBlue,
            bristle: WetBristle::Fan,
            continuous_contact: true,
            binder_share: 333,
            mobility: 711,
            drag: 299,
            ..WetSettings::default()
        };
        let (mut general, mut age) = (std::collections::HashSet::new(), std::collections::HashSet::new());
        for id in 1..=100 {
            let p = base.with_oil_study(id, false).unwrap();
            let a = base.with_oil_study(id, true).unwrap();
            assert_eq!(
                (p.material, p.bristle, p.continuous_contact, p.binder_share, p.mobility, p.drag),
                (base.material, base.bristle, base.continuous_contact, base.binder_share, base.mobility, base.drag)
            );
            assert_eq!((a.drag, a.leveling), (0, 0));
            assert_eq!(
                (a.material, a.bristle, a.continuous_contact, a.binder_share, a.mobility),
                (base.material, base.bristle, base.continuous_contact, base.binder_share, base.mobility)
            );
            assert!(p.valid() && a.valid());
            general.insert((p.stroke_load, p.deposit, p.pickup, p.viscosity, p.leveling));
            age.insert((a.stroke_load, a.deposit, a.pickup, a.viscosity));
        }
        assert_eq!((general.len(), age.len()), (100, 100));
        let a = base.with_oil_study(1, false).unwrap();
        let b = base.with_oil_study(11, false).unwrap();
        let c = base.with_oil_study(71, false).unwrap();
        assert_eq!((a.stroke_load, a.deposit, a.pickup, a.viscosity, a.leveling), (637500, 369, 82, 492, 737));
        assert_eq!((b.stroke_load, b.deposit, b.pickup, b.viscosity, b.leveling), (238000, 41, 61, 184, 983));
        assert_eq!((c.stroke_load, c.deposit, c.pickup, c.viscosity, c.leveling), (833000, 1024, 72, 922, 82));
        assert!(base.with_oil_study(0, false).is_none() && base.with_oil_study(101, false).is_none());
        assert!(WetSettings { binder_share: 1025, ..base }.with_oil_study(1, false).is_none());
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct WetReceipt {
    pub introduced: u32,
    pub returned: u32,
    pub moved: u64,
    pub picked: u64,
    pub deposited: u64,
    pub fixed: u64,
    pub pixels: u32,
    pub source: [u32; t::CHANNELS],
    pub returned_stock: [u32; t::CHANNELS],
    pub continuous_dabs: u32,
    pub full_spectral: bool,
    pub palette: Option<crate::spectral_palette::PaletteId>,
}
pub(crate) struct Pending {
    settings: WetSettings,
    layer: LayerId,
    canvas: u64,
    version: u64,
    preparation: Option<Preparation>,
    binding: Option<MaterialBinding>,
    paper: Option<path::paper::PaperContact>,
    /// The tool actually admitted at pen down; the next selected or
    /// temporarily borrowed tool does not reclassify this settled stroke.
    tool: ToolKind,
    pointer: Pointer,
    diameter: f32,
    opacity: f32,
    scale: f32,
    rotation: f32,
    turns: u8,
    input: InputSettings,
    pressing: crate::pressure::Pressing,
    canvas_per_point: f32,
    samples: Vec<Sample>,
    refused: bool,
    view: Option<menrva_engine::view::View>,
    travel: f32,
}
impl Pending {
    // The ordinary input owner already pressed every real sample before
    // admission. Preserve how that pressure and its tapers were supplied at
    // pen down; the settled builder is created only at lift.
    fn pressed(&self, builder: StrokeBuilder) -> StrokeBuilder {
        self.pressing.applied(builder, self.canvas_per_point)
    }
}
/// This owner only publishes final settled stamps. Do not construct the
/// native engine's provisional Stamp output and provisional screen bounds
/// if nobody reads them. Keep the exact one-sample calls and check the dab
/// cap at every original admission point, including final settling. The
/// separate exact cumulative raster ROI budget still runs on final dabs.
fn settled_material_stamps<F>(
    builder: &mut StrokeBuilder,
    samples: &[Sample],
    mut append: F,
) -> Result<Vec<Stamp>, &'static str>
where
    F: FnMut(&mut StrokeBuilder, &[Sample]),
{
    const BUDGET_ERROR: &str = "Material stroke exceeds settled dab budget.";
    for sample in samples {
        append(builder, std::slice::from_ref(sample));
        if builder.stamp_count() > 512 {
            return Err(BUDGET_ERROR);
        }
    }
    let stamps = builder.finish();
    if stamps.len() > 512 {
        return Err(BUDGET_ERROR);
    }
    Ok(stamps)
}

/// Actual store kind, rather than a UI mode, chooses the renderer. A fresh
/// layer still requires the independent native blank/authority checks, and
/// the caller must verify the pen-down identity and current binding before
/// staging or publishing. This helper cannot create or replace that owner.
pub(crate) fn select_native_renderer<'a>(
    cache: &'a mut Option<Renderer>,
    canvas: &menrva_gpu::Canvas,
    layer: LayerId,
    requested: Option<std::sync::Arc<crate::spectral_palette::Palette>>,
) -> Result<&'a mut Renderer, String> {
    use crate::oil_render::Owner;
    let source = match canvas.store(layer) {
        None => Owner::Fresh,
        Some(s) if s.kind == STORE_OIL_MATERIAL && s.material.is_none() => Owner::Legacy,
        Some(s) if s.kind == menrva_gpu::STORE_OIL_BOUND => {
            let binding =
                s.material.as_ref().ok_or_else(|| "A bound material layer has no palette receipt.".to_owned())?;
            binding.validate().map_err(|e| e.to_string())?;
            let wire =
                binding.palette().bytes().ok_or_else(|| "The current material palette is unresolved.".to_owned())?;
            Owner::Bound(wire)
        }
        Some(_) => return Err("The current layer is not an admitted oil material owner.".into()),
    };
    Renderer::select_owner(cache, source, requested).map_err(|e| format!("Material optical source refused: {e:?}"))
}

fn optical_path_notice(label: &str, err: path::Error) -> String {
    if matches!(
        err,
        path::Error::Projection(crate::oil_render::Error::Spectral(crate::spectral_palette::Error::WorkBudget))
    ) {
        return format!(
            "{label}: more than 8192 distinct exact spectra in one material projection; shorten the stroke or reduce the changed region. No material or history was committed."
        );
    }
    format!("{label}: {err:?}")
}

fn native_rect(r: planes::Rect) -> IRect {
    let (x, y, w, h) = r.xywh();
    IRect::new(x as i32, y as i32, (x + w) as i32, (y + h) as i32)
}
fn capture(
    canvas: &menrva_gpu::Canvas,
    gpu: &menrva_gpu::Gpu,
    layer: LayerId,
    r: planes::Rect,
) -> Result<(planes::Region, Option<menrva_gpu::OilMaterialRead>), String> {
    if let Some(s) = canvas.store(layer) {
        if s.planes.len() != planes::PLANES {
            return Err("Incompatible material store.".into());
        }
        let receipt = if s.kind == menrva_gpu::STORE_OIL_BOUND {
            let b = s.material.as_ref().ok_or_else(|| "Missing actual bound material receipt.".to_owned())?;
            b.validate().map_err(|e| e.to_string())?;
            canvas.read_bound_oil_material_region(gpu, layer, native_rect(r), b)
        } else {
            if s.kind != STORE_OIL_MATERIAL || s.material.is_some() {
                return Err("Incompatible material store.".into());
            }
            canvas.read_oil_material_region(gpu, layer, native_rect(r))
        }
        .map_err(|e| e.to_string())?;
        // Keep one bounded CPU copy of the actual capture for independent
        // exact commit witness; transport receives its own raw staging bytes.
        let data: planes::RawPlanes =
            receipt.planes().to_vec().try_into().map_err(|_| "Incomplete material capture.".to_owned())?;
        let raw = planes::Region::new(r, data).map_err(|e| format!("Material source refused: {e:?}"))?;
        Ok((raw, Some(receipt)))
    } else {
        let (_, _, w, h) = r.xywh();
        let blank = Film::empty(w as usize, h as usize).map_err(|e| format!("Blank field: {e:?}"))?;
        let raw = planes::Region::of_film(r, &blank).map_err(|e| format!("Blank region: {e:?}"))?;
        Ok((raw, None))
    }
}

impl State {
    /// The active mode's real target (bound preparations are exact; a
    /// legacy/relief mode with an existing actual store follows that owner,
    /// not whichever unrelated row was selected most recently).
    pub(crate) fn oil_mode_owner(&self, prior_current: LayerId) -> Option<LayerId> {
        let kind = if self.wet_settings.is_some() {
            if let Some(p) = &self.wet_preparation {
                return Some(p.layer);
            }
            STORE_OIL_MATERIAL
        } else if self.live_oil.is_some() {
            menrva_gpu::STORE_OIL_RELIEF
        } else {
            return None;
        };
        Some(
            self.canvas
                .as_ref()
                .and_then(|c| c.stores().into_iter().find_map(|(id, s)| (s.kind == kind).then_some(id)))
                .unwrap_or(prior_current),
        )
    }
    /// End an opt-in material mode explicitly after its target was
    /// rasterized/removed. Restoring a store by Undo does not re-enable it.
    pub(crate) fn close_oil_mode_for_structure(&mut self) {
        let notice = "Material mode ended: the explicit layer edit removed or rasterized its owner. Exact retained material can return through undo; choose a material mode again.";
        if self.wet_settings.is_some() {
            self.wet_cancel_pending();
            self.wet_settings = None;
            self.wet_preparation = None;
            self.wet_notice = Some((notice.into(), false));
        }
        if self.live_oil.take().is_some() {
            self.live_oil_notice = Some((notice.into(), false));
        }
    }
    /// Call only after the explicit structural document change succeeded
    /// and its matching native operation was queued. Ordinary grouping,
    /// selection and metadata changes pass no retired owner. Settle the
    /// exact bounded oil transition now, so a subsequent activation cannot
    /// see a ghost active store while the queued inverse is still pending.
    pub(crate) fn finish_oil_layer_structure(&mut self, affected: &[LayerId], prior_current: LayerId) {
        if affected.is_empty() {
            return;
        }
        let real = self
            .canvas
            .as_ref()
            .is_some_and(|c| affected.iter().any(|id| c.store(*id).is_some_and(|s| is_oil_kind(s.kind))));
        if self.oil_mode_owner(prior_current).is_some_and(|id| affected.contains(&id)) {
            self.close_oil_mode_for_structure();
        }
        if real {
            self.flush();
        }
    }
    fn wet_common_reason(&self) -> Option<&'static str> {
        self.wet_common_reason_for_tool(self.tool)
    }

    fn wet_common_reason_for_tool(&self, tool: ToolKind) -> Option<&'static str> {
        if tool != ToolKind::Paint {
            return Some("Choose Paint for Wet Material.");
        }
        if !crate::layer_store::oil_encoding(&self.doc) {
            return Some("Wet Material requires built-in sRGB.");
        }
        if self.doc.width() > 1024 || self.doc.height() > 1024 {
            return Some("Wet Material is currently bounded to 1024 pixels on either axis.");
        }
        if self.scene.is_some() {
            return Some("Oil material stores are not yet supported on model texture sets.");
        }
        if self.pad_strokes.is_some()
            || self.plugin_artwork.is_some()
            || self.adjusting
            || self.pencil
            || self.transform.is_some()
            || self.shape.is_some()
            || self.filling.is_some()
        {
            return Some("Close the editor, transform, selection or adjustment.");
        }
        if !self.doc.stroke_guide().copies(Vec2::ZERO).is_empty() {
            return Some("Wet Material does not yet admit symmetry.");
        }
        let layer = self.doc.current();
        if self.doc.is_assisted(layer) || self.force_assist {
            return Some("Wet Material does not yet admit drawing assist.");
        }
        if self.doc.is_locked(layer)
            || self.doc.unseen(layer).is_some()
            || self.doc.layer(layer).is_none_or(|l| {
                l.kind != menrva_engine::document::LayerKind::Paint || l.drawn_from_data() || l.alpha_lock
            })
        {
            return Some("Choose an unlocked visible ordinary paint layer without alpha lock.");
        }
        let Some(canvas) = self.canvas.as_ref().filter(|_| self.gpu.is_some()) else {
            return Some("Wait until your canvas is ready.");
        };
        if canvas.has_selection() {
            return Some("Clear the selection; partial material authority is not yet admitted.");
        }
        if canvas.stores().iter().any(|(id, s)| *id != layer && is_oil_kind(s.kind)) {
            return Some(
                "Another oil store is present. Continue its material layer or explicitly flatten before choosing Wet Material.",
            );
        }
        None
    }
    fn wet_reason_for(&self, prepared: Option<&Preparation>) -> Option<&'static str> {
        self.wet_reason_for_tool(prepared, self.tool)
    }

    fn wet_reason_for_tool(&self, prepared: Option<&Preparation>, tool: ToolKind) -> Option<&'static str> {
        if let Some(why) = self.wet_common_reason_for_tool(tool) {
            return Some(why);
        }
        let canvas = self.canvas.as_ref()?;
        let layer = self.doc.current();
        if let Some(p) = prepared {
            if p.layer != layer {
                return Some("Select the prepared material layer again, or explicitly choose a new bound mode.");
            }
            if let Some(s) = canvas.store(layer) {
                if s.kind != menrva_gpu::STORE_OIL_BOUND || s.planes.len() != planes::PLANES {
                    return Some("A bound palette or age cannot be inferred from an existing different material.");
                }
                let Some(b) = s.material.as_ref() else {
                    return Some("Missing bound material receipt.");
                };
                if b.palette().bytes() != Some(p.palette.wire()) || b.cohorts().is_some() != p.curing.is_some() {
                    return Some(
                        "Continue the exact current palette and age owner; the prepared choice does not match.",
                    );
                }
            }
        } else if canvas.store(layer).is_some_and(|s| s.kind != STORE_OIL_MATERIAL || s.material.is_some()) {
            return Some("This material needs its actual bound mode, not the legacy virtual palette.");
        }
        None
    }
    pub(crate) fn wet_reason(&self) -> Option<&'static str> {
        self.wet_reason_for(self.wet_preparation.as_ref())
    }

    // Do not finish another tool's pen/metadata edit merely to refuse an
    // activation. The shared lock orders completed input; lay only that
    // already-ended work before checking the actual selected owner.
    fn wet_prepare_activation(&mut self, shared: &crate::Shared) -> Result<(), String> {
        if self.wet_pending.is_some()
            || self.stroke.is_some()
            || self.stroke_waits()
            || self.held_pen_passes()
            || shared.stroke_open.load(std::sync::atomic::Ordering::Acquire)
        {
            return Err("Lift the pen before changing material settings.".into());
        }
        // A lifted held pen is not an already committed stroke. Also
        // refuse entering a wet mode during the queue's between-step
        // release, so a waiting ordinary Begin cannot become wet.
        if !self.held_pen.is_empty() || self.held_wet_material_input() {
            return Err(crate::tr("Wait for the plugin-held pen input to finish before changing Wet Material.").into());
        }
        if self.pending_doc.is_some() || self.plugin_stepping != 0 {
            return Err("Finish the current layer settings or plugin edit before activating Wet Material.".into());
        }
        if let Some(why) = self.wet_common_reason() {
            return Err(why.into());
        }
        self.flush();
        if let Some(why) = self.wet_common_reason() {
            return Err(why.into());
        }
        Ok(())
    }

    // A new owner can be admitted only where there are no actual ordinary
    // pixels, even under zero layer opacity, and no retained off-canvas
    // ordinary paint. This is an exact bounded read, never inferred from
    // the composite, a thumbnail, an alpha bound, or a draft palette.
    // A compatible retained material passes without re-reading its pixels.
    fn wet_require_actual_blank(&self) -> Result<(), String> {
        let canvas = self.canvas.as_ref().ok_or_else(|| "No canvas.".to_owned())?;
        let gpu = self.gpu.as_ref().ok_or_else(|| "No GPU.".to_owned())?;
        if gpu.is_lost() || canvas.lays_over_frames() {
            return Err("Wait until the actual paint layer is ready.".into());
        }
        let layer = self.doc.current();
        if canvas.store(layer).is_some() {
            return Ok(());
        }
        if self.doc.layer(layer).is_some_and(|l| l.outside.is_some()) {
            return Err("Choose a new blank ordinary paint layer; this layer retains off-canvas paint.".into());
        }
        let pixels = canvas
            .read_layer(gpu, layer)
            .map_err(|e| format!("Cannot verify that the new Wet Material layer is blank: {e}"))?;
        let expected = self.doc.width() as usize * self.doc.height() as usize * 4;
        if pixels.len() != expected {
            return Err("Cannot verify that the new Wet Material layer is blank.".into());
        }
        if pixels.iter().any(|&v| v != 0) {
            return Err("Choose a genuinely blank ordinary layer for new Wet Material.".into());
        }
        Ok(())
    }
    /// Explicit setting/time changes belong after all actual pen input,
    /// including an already lifted plugin-held stroke, and cannot join a
    /// plugin's open edit. The session lock has already ordered a real
    /// frame-queued lift; don't refuse completed input still rendering.
    fn wet_explicit_edit_input_reason(&self, shared: &crate::Shared) -> Option<&'static str> {
        if self.wet_pending.is_some()
            || self.stroke.is_some()
            || self.stroke_waits()
            || shared.stroke_open.load(std::sync::atomic::Ordering::Acquire)
        {
            Some(crate::tr("Lift the pen before changing retained material."))
        } else if self.plugin_stepping != 0
            || self.held_pen_passes()
            || !self.held_pen.is_empty()
            || self.held_wet_material_input()
        {
            Some(crate::tr(
                "Wait for the plugin edit and queued pen input to finish before changing retained material.",
            ))
        } else {
            None
        }
    }
    fn wet_error(&mut self, s: impl Into<String>) {
        self.wet_notice = Some((s.into(), true));
    }
    pub(crate) fn wet_cancel_pending(&mut self) {
        if self.wet_pending.take().is_some() {
            self.wet_error("Uncommitted Wet Material stroke cancelled; no material was changed.");
        }
    }
    pub(crate) fn wet_begin(&mut self, pointer: PointerKind, samples: &[PenSample]) {
        self.wet_cancel_pending();
        let Some(settings) = self.wet_settings else { return };
        if pointer == PointerKind::StylusEraser {
            self.wet_error("Exit Wet Material before erasing or flattening.");
            return;
        }
        if let Some(why) = self.wet_reason() {
            self.wet_error(why);
            return;
        }
        self.flush();
        if let Some(why) = self.wet_reason() {
            self.wet_error(why);
            return;
        }
        let paper = if settings.native_paper_contact {
            let Some(p) = self.plugin_paper.as_ref().and_then(path::paper::PaperContact::new) else {
                self.wet_error("Select an actual valid native paper before using its material contact.");
                return;
            };
            Some(p.with_pressure_reach(settings.pressure_paper_reach))
        } else {
            None
        };
        let Some(canvas) = self.canvas.as_ref() else { return };
        let layer = self.doc.current();
        let preparation = self.wet_preparation.clone();
        let binding = if preparation.is_some() {
            match bound::owner_binding(canvas, layer) {
                Ok(b) => b,
                Err(e) => {
                    self.wet_error(e);
                    return;
                }
            }
        } else {
            None
        };
        if let Err(why) = self.wet_require_actual_blank() {
            self.wet_error(why);
            return;
        }
        let sliders = self.sliders(ToolKind::Paint);
        let scale = self.brush_scale();
        // The projected bristle bank expands nominal radius 2.5x. A 48 px
        // nominal tip is therefore the largest admitted 120 px ROI footprint.
        let diameter = live_oil::diameter(sliders.size, scale).clamp(2., 48.);
        self.wet_pending = Some(Pending {
            settings,
            layer,
            canvas: canvas.id(),
            version: canvas.layer_version(layer),
            preparation,
            binding,
            paper,
            tool: self.tool,
            pointer: pointer.into(),
            diameter,
            opacity: sliders.opacity.clamp(0., 1.),
            scale,
            rotation: self.view.map_or(0., |v| v.rotation()),
            turns: self.doc.made_turns,
            input: self.input.clone(),
            pressing: self.pressing,
            canvas_per_point: self.canvas_per_point(),
            samples: Vec::new(),
            refused: false,
            view: self.view,
            travel: 0.,
        });
        self.wet_add(samples);
    }
    pub(crate) fn wet_add(&mut self, samples: &[PenSample]) {
        let Some(pending) = &mut self.wet_pending else { return };
        if pending.refused {
            return;
        }
        if pending.view != self.view || pending.samples.len().saturating_add(samples.len()) > 2048 {
            pending.refused = true;
            return;
        }
        let clean: Vec<_> = samples.iter().copied().map(PenSample::sane).collect();
        let points = self.to_canvas(&clean);
        let Some(pending) = &mut self.wet_pending else { return };
        if points.len() != samples.len() || points.iter().any(|p| !p.is_finite()) {
            pending.refused = true;
            return;
        }
        let (w, h) = (self.doc.width() as f32, self.doc.height() as f32);
        let mut last = pending.samples.last().map(|p| p.pos);
        for point in &points {
            let pos = point.pos;
            if pos.x < -256. || pos.y < -256. || pos.x > w + 256. || pos.y > h + 256. {
                pending.refused = true;
                return;
            }
            if let Some(old) = last {
                pending.travel += old.distance(pos);
            }
            if !pending.travel.is_finite() || pending.travel > 4096. {
                pending.refused = true;
                return;
            }
            last = Some(pos);
        }
        pending.samples.extend(points);
    }
    /// Whether this exact lift committed a changed material owner.
    /// A previous receipt is not evidence of a new kept stroke.
    pub(crate) fn wet_end(&mut self, samples: &[PenSample]) -> bool {
        self.wet_end_using(samples, StrokeBuilder::add_quietly)
    }
    // A private, monomorphized sample sink. The earlier provisional-output
    // behavior can drive the very same commit owner in regression tests.
    fn wet_end_using<F>(&mut self, samples: &[PenSample], append: F) -> bool
    where
        F: FnMut(&mut StrokeBuilder, &[Sample]),
    {
        self.wet_add(samples);
        let Some(pending) = self.wet_pending.take() else { return false };
        match self.wet_commit(pending, append) {
            Ok(Some(receipt)) => {
                self.wet_receipt = Some(receipt);
                self.wet_notice = Some((
                    format!(
                        "Wet Material: {} deposited, {} moved, {} picked up; {} brush units returned.",
                        receipt.deposited, receipt.moved, receipt.picked, receipt.returned
                    ),
                    false,
                ));
                true
            }
            Ok(None) => false,
            Err(why) => {
                self.wet_error(why);
                false
            }
        }
    }
    fn wet_commit<F>(&mut self, p: Pending, append: F) -> Result<Option<WetReceipt>, String>
    where
        F: FnMut(&mut StrokeBuilder, &[Sample]),
    {
        if p.refused {
            return Err("The bounded Wet Material stroke was refused; no partial material was committed.".into());
        }
        if p.samples.is_empty() {
            return Ok(None);
        }
        if self.wet_settings != Some(p.settings)
            || self.doc.current() != p.layer
            || self.wet_preparation != p.preparation
        {
            return Err("Wet Material stroke target or explicit recipe changed.".into());
        }
        // A valid Pending already began with the Paint tool. A directly
        // chosen next tool or the pen button's temporary borrow may have
        // changed the live selector meanwhile, just as with a dry builder.
        // Recheck every current document/owner constraint, but use the
        // actual admitted stroke's tool rather than the next stroke's.
        if let Some(why) = self.wet_reason_for_tool(self.wet_preparation.as_ref(), p.tool) {
            return Err(why.into());
        }
        self.flush();
        if p.paper.as_ref().is_some_and(|paper| !paper.matches(self.plugin_paper.as_ref())) {
            return Err("Native paper changed since pen down; nothing committed.".into());
        }
        let extent = planes::Extent::new(self.doc.width(), self.doc.height()).map_err(|e| format!("{e:?}"))?;
        let preset = p.settings.bristle.preset();
        let bank = if p.settings.continuous_contact {
            None
        } else {
            Some(preset.contact_bank().ok_or_else(|| "No admitted bristle bank.".to_owned())?.1)
        };
        let parameters = preset.bristle_parameters().ok_or_else(|| "No admitted bristle parameters.".to_owned())?;
        let model = menrva_engine::oil_bristle::BrushContact::new(parameters).map_err(|e| format!("{e:?}"))?;
        let mut brush = live_oil::brush(preset);
        // Path-follow retroactively turns early Placed stamps. Continuous geometry
        // already has canvas axes; use fixed ferrule orientation with real drag.
        if p.settings.continuous_contact {
            brush.shape.follow = 0.;
        }
        let builder = StrokeBuilder::with_seed(brush, p.diameter, p.pointer, 17)
            .scaled(p.scale)
            .with_input(p.input.clone())
            .on_view_turned(p.rotation)
            .on_canvas_made_turned(p.turns);
        let builder = p.pressed(builder);
        let mut builder = if p.settings.continuous_contact {
            builder
                .with_continuous_oil_contact_controls(model, p.settings.ribbon_strain, p.settings.bundle_cohesion)
                .map_err(|e| format!("Virtual bristle shape refused: {e:?}"))?
        } else {
            builder.with_oil_bristle(model)
        };
        let stamps = settled_material_stamps(&mut builder, &p.samples, append)?;
        let footprints = if p.settings.continuous_contact {
            Some(builder.settled_oil_footprints().map_err(|e| format!("Settled continuous contact refused: {e:?}"))?)
        } else {
            None
        };
        let mut dabs = Vec::with_capacity(stamps.len());
        for s in &stamps {
            if s.alpha <= 0.0 {
                continue;
            }
            let tip = if let Some(f) = &footprints {
                planes::Tip::continuous_with_drag_guidance(
                    f.get(s.tip as usize).ok_or_else(|| "Invalid settled continuous bristle index.".to_owned())?,
                    if p.settings.drag == 0 { 0 } else { p.settings.bristle_drag_guidance },
                )
                .map_err(|e| format!("{e:?}"))?
            } else {
                let bytes = bank
                    .as_ref()
                    .and_then(|b| b.images.get(s.tip as usize))
                    .ok_or_else(|| "Invalid admitted bristle mask index.".to_owned())?;
                planes::Tip::new(64, bytes).map_err(|e| format!("{e:?}"))?
            };
            dabs.push(path::ContactDab {
                dab: planes::Dab {
                    center: [s.center.x, s.center.y],
                    radius: s.radius,
                    roundness: s.roundness,
                    angle: s.angle,
                    alpha: s.alpha,
                    opacity: p.opacity,
                    flip: s.flip,
                },
                tip,
            });
        }
        let Some(bounds)=path::bounds(extent,&dabs).map_err(|_|"Stroke exceeds the bounded material footprint or work budget; shorten the stroke or reduce the brush size.".to_owned())?else{return Ok(None)};
        let canvas = self.canvas.as_mut().ok_or_else(|| "Canvas no longer exists.".to_owned())?;
        let gpu = self.gpu.as_ref().ok_or_else(|| "GPU no longer exists.".to_owned())?;
        if canvas.id() != p.canvas || canvas.layer_version(p.layer) != p.version {
            return Err("Material owner changed since pen down; nothing committed.".into());
        }
        let continuous_dabs = if footprints.is_some() { dabs.len() as u32 } else { 0 };
        if p.preparation.is_some() {
            let Some((receipt, age)) = bound::commit_stroke(
                canvas,
                gpu,
                &self.doc,
                &mut self.wet_renderer,
                &p,
                extent,
                bounds,
                &dabs,
                continuous_dabs,
            )?
            else {
                return Ok(None);
            };
            self.revision += 1;
            self.info.strokes = self.info.strokes.saturating_add(1);
            self.wet_cohort_receipt = age;
            return Ok(Some(receipt));
        }
        if p.binding.is_some() {
            return Err("The legacy route cannot discard a bound material identity.".into());
        }
        let (captured, source) = capture(canvas, gpu, p.layer, bounds.captured)?;
        let brush = p.settings.brush().map_err(|e| format!("{e:?}"))?;
        let renderer = select_native_renderer(&mut self.wet_renderer, canvas, p.layer, None)?;
        let staged = if p.settings.relief_contact != 0 {
            path::stroke_with_relief(
                extent,
                bounds,
                captured,
                &dabs,
                brush,
                p.settings.rates(),
                renderer,
                p.paper.as_ref(),
                p.settings.relief_contact,
            )
        } else if p.paper.is_some() {
            path::stroke_with_paper(
                extent,
                bounds,
                captured,
                &dabs,
                brush,
                p.settings.rates(),
                renderer,
                p.paper.as_ref(),
            )
        } else {
            path::stroke(extent, bounds, captured, &dabs, brush, p.settings.rates(), renderer)
        };
        let Some(edit) = staged.map_err(|e| optical_path_notice("Wet Material transaction refused", e))? else {
            return Ok(None);
        };
        let changed = if let Some(source) = &source {
            canvas.commit_oil_material_region_from_read(
                gpu,
                &self.doc,
                p.layer,
                p.canvas,
                p.version,
                native_rect(edit.raw.rect()),
                &edit.visible,
                edit.raw.planes(),
                source,
            )
        } else {
            canvas.commit_oil_material_region(
                gpu,
                &self.doc,
                p.layer,
                p.canvas,
                p.version,
                native_rect(edit.raw.rect()),
                &edit.visible,
                edit.raw.planes(),
            )
        }
        .map_err(|e| e.to_string())?;
        if !changed {
            return Ok(None);
        }
        self.revision += 1;
        self.info.strokes = self.info.strokes.saturating_add(1);
        self.wet_cohort_receipt = None;
        Ok(Some(WetReceipt {
            introduced: brush.stock().volume(),
            returned: edit.load_after.stock().volume(),
            moved: edit.report.moved,
            picked: edit.report.picked,
            deposited: edit.report.deposited,
            fixed: edit.report.fixed,
            pixels: edit.work.output_pixels,
            source: brush.stock().units(),
            returned_stock: edit.load_after.stock().units(),
            continuous_dabs,
            full_spectral: edit.work.full_spectral,
            palette: renderer.palette_id(),
        }))
    }
}

#[cfg(test)]
impl CanvasSession {
    /// Observe the current actual pending pen's settled contact without
    /// committing it. Use the production seed, model, tip, input and raster.
    /// Motion does not influence raster touch; test isolates contact only.
    pub(crate) fn wet_pending_paper_contact_support(&self) -> Option<(usize, u16, u16)> {
        let mut st = self.shared.lock();
        self.shared.take_queued_input(&mut st);
        let p = st.wet_pending.as_ref()?;
        if p.refused || !p.settings.continuous_contact {
            return None;
        }
        // The native route captured this exact paper on pen down. The existing
        // disabled-paper diagnostic may still explicitly inspect the current static paper.
        let fallback =
            if p.paper.is_none() { Some(path::paper::PaperContact::new(st.plugin_paper.as_ref()?)?) } else { None };
        let paper = p.paper.as_ref().or(fallback.as_ref())?;
        let extent = planes::Extent::new(st.doc.width(), st.doc.height()).ok()?;
        let preset = p.settings.bristle.preset();
        let parameters = preset.bristle_parameters()?;
        let model = menrva_engine::oil_bristle::BrushContact::new(parameters).ok()?;
        let mut brush = live_oil::brush(preset);
        brush.shape.follow = 0.;
        let builder = StrokeBuilder::with_seed(brush, p.diameter, p.pointer, 17)
            .scaled(p.scale)
            .with_input(p.input.clone())
            .on_view_turned(p.rotation)
            .on_canvas_made_turned(p.turns)
            .with_continuous_oil_contact_controls(model, p.settings.ribbon_strain, p.settings.bundle_cohesion)
            .ok()?;
        let mut builder = p.pressed(builder);
        let stamps = settled_material_stamps(&mut builder, &p.samples, StrokeBuilder::add_quietly).ok()?;
        let footprints = builder.settled_oil_footprints().ok()?;
        let (mut count, mut min, mut max) = (0usize, t::ONE, 0u16);
        for s in stamps {
            if s.alpha <= 0.0 {
                continue;
            }
            let tip = planes::Tip::continuous(footprints.get(s.tip as usize)?);
            let dab = planes::Dab {
                center: [s.center.x, s.center.y],
                radius: s.radius,
                roundness: s.roundness,
                angle: s.angle,
                alpha: s.alpha,
                opacity: p.opacity,
                flip: s.flip,
            };
            let Some(r) = planes::dab_roi(extent, dab).ok()? else {
                continue;
            };
            let allowed = vec![true; r.pixels()];
            let contact = planes::raster_contact(extent, r, dab, tip, &allowed, t::Motion::default()).ok()?;
            let (x, y, w, _) = r.xywh();
            for (i, &before) in contact.touch().iter().enumerate() {
                if before == 0 {
                    continue;
                }
                let q = paper.gate_for_tip(x + i as u32 % w, y + i as u32 / w, tip).ok()?;
                count += 1;
                min = min.min(q);
                max = max.max(q);
            }
        }
        Some((count, min, max))
    }
}
impl CanvasSession {
    /// Lightweight current owner availability; does not copy or reinterpret paper.
    pub fn wet_native_paper_available(&self) -> bool {
        self.shared.lock().plugin_paper.as_ref().is_some_and(path::paper::PaperContact::valid)
    }
    pub fn wet_material_settings(&self) -> Option<WetSettings> {
        self.shared.lock().wet_settings
    }
    pub fn wet_material_receipt(&self) -> Option<WetReceipt> {
        self.shared.lock().wet_receipt
    }
    pub fn take_wet_material_notice(&self) -> Option<(String, bool)> {
        self.shared.lock().wet_notice.take()
    }
    pub fn set_wet_material_settings(&self, settings: Option<WetSettings>) -> bool {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        if let Some(s) = settings {
            if st.wet_pending.is_some() {
                st.wet_error("Lift the pen before changing material settings.");
                self.shared.frame(st);
                return false;
            }
            if !s.valid() {
                st.wet_error("Invalid wet material settings.");
                self.shared.frame(st);
                return false;
            }
            if s.volatile_gradient_drag != 0 {
                st.wet_error(crate::tr("Volatile-gradient flow requires a chronological material owner."));
                self.shared.frame(st);
                return false;
            }
            if s.native_paper_contact && !st.plugin_paper.as_ref().is_some_and(path::paper::PaperContact::valid) {
                st.wet_error("Select an actual valid native paper before using its material contact.");
                self.shared.frame(st);
                return false;
            }
            if let Err(why) = st.wet_prepare_activation(&self.shared) {
                st.wet_error(why);
                self.shared.frame(st);
                return false;
            }
            if let Some(why) = st.wet_reason_for(None) {
                st.wet_error(why);
                self.shared.frame(st);
                return false;
            }
            if let Err(why) = st.wet_require_actual_blank() {
                st.wet_error(why);
                self.shared.frame(st);
                return false;
            }
            // Only explicit, successfully admitted activation switches mode. Material on a document
            // remains even after the session mode exits.
            st.live_oil = None;
            st.wet_settings = Some(s);
            st.wet_epoch = std::sync::Arc::new(());
            st.wet_preparation = None;
            st.wet_notice=Some(("Wet Material enabled: actual finite virtual stock and deformable tip. Bounded strokes commit on pen lift.".into(),false));
        } else {
            // Exiting a material mode cannot convert a waiting physical
            // stroke into ordinary RGB painting. Preserve completed queued
            // input; an open held stroke may be explicitly cancelled first.
            if st.wet_settings.is_some() && st.held_wet_material_input() {
                st.wet_error(crate::tr(
                    "Wait for the plugin-held Wet Material input to finish before exiting. Cancel the open stroke if you want to discard it.",
                ));
                self.shared.frame(st);
                return false;
            }
            st.wet_cancel_pending();
            st.wet_settings = None;
            st.wet_preparation = None;
            st.wet_notice = Some((
                "Wet Material disabled. Existing material stays until an ordinary edit flattens it.".into(),
                false,
            ));
        }
        self.shared.frame(st);
        true
    }
}

impl CanvasSession {
    /// Native UI input admission hint for explicit setting/time actions.
    /// The action rechecks this under its actual command owner; this is
    /// not a guarantee that the target, climate or material is eligible.
    pub fn wet_material_edit_input_refusal(&self) -> Option<&'static str> {
        self.shared.lock().wet_explicit_edit_input_reason(&self.shared)
    }

    /// Apply a separately selected model-sample absolute fixed fraction to the
    /// actual material layer. No clock, previous curing history or physical
    /// conversion is implied. One committed history step; no paint is minted.
    pub fn apply_wet_setting_target(&self, target: u16) -> bool {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        if let Some(why) = st.wet_explicit_edit_input_reason(&self.shared) {
            st.wet_error(why);
            self.shared.frame(st);
            return false;
        }
        if let Some(why) = st.wet_common_reason() {
            st.wet_error(why);
            self.shared.frame(st);
            return false;
        }
        st.finish_stroke();
        st.settle_but_beside();
        st.flush();
        if let Some(why) = st.wet_common_reason() {
            st.wet_error(why);
            self.shared.frame(st);
            return false;
        }
        let result = (|| -> Result<Option<WetReceipt>, String> {
            let extent = planes::Extent::new(st.doc.width(), st.doc.height()).map_err(|e| format!("{e:?}"))?;
            let layer = st.doc.current();
            let canvas = st.canvas.as_mut().ok_or_else(|| "No canvas.".to_owned())?;
            let gpu = st.gpu.as_ref().ok_or_else(|| "No GPU.".to_owned())?;
            if canvas.store(layer).is_some_and(|s| s.kind == menrva_gpu::STORE_OIL_BOUND) {
                let prior = bound::owner_binding(canvas, layer)?.ok_or_else(|| "Missing bound material.".to_owned())?;
                if prior.cohorts().is_some() {
                    return Err("Use explicit model time on age-tracked material; this sample target cannot replace its history.".into());
                }
                let renderer = select_native_renderer(&mut st.wet_renderer, canvas, layer, None)?;
                let result =
                    bound::commit_sample_setting(canvas, gpu, &st.doc, layer, renderer, &prior, extent, target)?;
                if result.is_some() {
                    st.revision += 1;
                }
                return Ok(result);
            }
            let ids = canvas
                .store(layer)
                .filter(|s| s.kind == STORE_OIL_MATERIAL && s.material.is_none())
                .map(|s| s.planes.clone())
                .ok_or_else(|| "Select an actual Wet Material layer first.".to_owned())?;
            let owner = canvas.id();
            let version = canvas.layer_version(layer);
            let reads = ids
                .iter()
                .map(|id| canvas.start_reading_layer(gpu, *id))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            let raw = reads
                .into_iter()
                .map(|read| read.pixels())
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            let renderer = select_native_renderer(&mut st.wet_renderer, canvas, layer, None)?;
            let Some(edit) = path::setting(extent, &raw, target, renderer)
                .map_err(|e| optical_path_notice("Material setting refused", e))?
            else {
                return Ok(None);
            };
            let (w, h) = extent.size();
            if !canvas
                .commit_oil_material_region(
                    gpu,
                    &st.doc,
                    layer,
                    owner,
                    version,
                    IRect::from_size(w, h),
                    &edit.visible,
                    &edit.planes,
                )
                .map_err(|e| e.to_string())?
            {
                return Ok(None);
            }
            st.revision += 1;
            Ok(Some(WetReceipt { fixed: edit.fixed, pixels: w * h, ..WetReceipt::default() }))
        })();
        let changed = match result {
            Ok(Some(receipt)) => {
                st.wet_notice = Some((
                    format!("Set {} existing mobile material units to fixed. Exact stock conserved.", receipt.fixed),
                    false,
                ));
                st.wet_receipt = Some(receipt);
                st.wet_cohort_receipt = None;
                true
            }
            Ok(None) => {
                st.wet_notice =
                    Some(("Material already meets this absolute setting target; no new undo step.".into(), false));
                true
            }
            Err(why) => {
                st.wet_error(why);
                false
            }
        };
        self.shared.frame(st);
        changed
    }
}
