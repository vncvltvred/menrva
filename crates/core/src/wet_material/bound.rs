//! Actual bound-material session owner. Existing kind3 never acquires an
//! inferred palette or age. A kind4 palette is immutable, and an optional
//! curing book is revision-bound to exact raw planes and real history.
use super::*;
use crate::oil_curing::{self as chemistry, Environment, Formulation};
use crate::oil_curing_cohorts::{self as age, Layer as Book};
use crate::oil_render::{self, Renderer};
use crate::spectral_palette::{self as spectral, Palette};
use menrva_engine::{
    document::Document,
    material_binding::{BlobKind, BlobRef, MaterialBinding},
};
use menrva_gpu::{Canvas, Gpu, STORE_OIL_BOUND};
use std::{collections::HashSet, sync::Arc};

#[cfg(test)]
mod climate_ownership_tests;
mod optical_study;
#[cfg(test)]
mod refill_tests;
#[cfg(test)]
mod volatile_gradient_tests;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CureSettings {
    pub formulation: Formulation,
    pub depth: f64,
    pub initial_oxygen: f64,
    pub conditioning: f64,
}
impl Default for CureSettings {
    fn default() -> Self {
        Self { formulation: Formulation::default(), depth: 1.0, initial_oxygen: 0.5, conditioning: 0.5 }
    }
}
impl CureSettings {
    fn valid(self) -> bool {
        chemistry::Film::new(self.formulation, self.depth, self.initial_oxygen, self.conditioning).is_ok()
    }
}

/// Read-only metadata status, not a live GPU validation. The actual commit
/// later checks complete age/raw ownership again. Cached by exact binding
/// descriptor so repeated UI frames do not parse CIE files or read device.
#[derive(Clone, Debug)]
pub struct BoundWetInfo {
    pub palette: Arc<Palette>,
    pub revision: u64,
    pub aged: bool,
    pub clock: u64,
    pub cohorts: usize,
    pub fragments: usize,
    pub max_advance_ticks: u32,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WetCohortReceipt {
    pub revision: u64,
    pub clock: u64,
    pub stroke: Option<age::stroke::Receipt>,
    /// Actual signed and per-cohort face transport for a committed flow
    /// stroke. None for old contact-only strokes and explicit curing time.
    pub flow: Option<age::stroke::FlowReceipt>,
    pub returned_lots: Vec<age::stroke::ReturnedLot>,
    pub advance: Option<age::Advance>,
}

#[derive(Clone)]
pub(crate) struct Preparation {
    pub(super) layer: LayerId,
    pub(super) palette: Arc<Palette>,
    pub(super) curing: Option<CureSettings>,
}
impl PartialEq for Preparation {
    fn eq(&self, b: &Self) -> bool {
        self.layer == b.layer
            && self.curing == b.curing
            && self.palette.id() == b.palette.id()
            && self.palette.wire() == b.palette.wire()
    }
}
pub(crate) struct InfoCache {
    layer: LayerId,
    receipt: [u8; 32],
    info: BoundWetInfo,
}
fn admitted_palette(
    st: &State,
    prior: &MaterialBinding,
    requested: Option<Arc<Palette>>,
) -> Result<Arc<Palette>, String> {
    prior.validate().map_err(|e| e.to_string())?;
    let wire = prior.palette().bytes().ok_or_else(|| "Bound palette is unresolved.".to_owned())?;
    if let Some(p) = requested {
        if p.wire() != wire {
            return Err("The actual bound palette cannot be replaced.".into());
        }
        return Ok(p);
    }
    if let Some(p) = st.wet_preparation.as_ref().map(|p| &p.palette).filter(|p| p.wire() == wire) {
        return Ok(p.clone());
    }
    if let Some(c) = st.wet_info_cache.as_ref().filter(|c| c.info.palette.wire() == wire) {
        return Ok(c.info.palette.clone());
    }
    Ok(Arc::new(Palette::decode(wire).map_err(|e| format!("Bound palette refused: {e:?}"))?))
}
pub(super) fn owner_binding(canvas: &Canvas, layer: LayerId) -> Result<Option<MaterialBinding>, String> {
    match canvas.store(layer) {
        None => Ok(None),
        Some(s) if s.kind == STORE_OIL_BOUND && s.planes.len() == planes::PLANES => {
            let b = s.material.as_ref().ok_or_else(|| "Bound material receipt is missing.".to_owned())?;
            b.validate().map_err(|e| e.to_string())?;
            Ok(Some(b.clone()))
        }
        Some(_) => Err("A bound mode cannot replace an existing unbound or incompatible material store.".into()),
    }
}
fn make_binding(
    layer: LayerId,
    palette: &Palette,
    prior: Option<&MaterialBinding>,
    book: Option<&Book>,
) -> Result<MaterialBinding, String> {
    let revision = if let Some(b) = prior {
        b.revision().checked_add(1).ok_or_else(|| "Material revision exhausted.".to_owned())?
    } else {
        1
    };
    let palette = if let Some(b) = prior {
        if b.palette().bytes() != Some(palette.wire()) {
            return Err("Bound palette changed.".into());
        }
        if b.cohorts().is_some() != book.is_some() {
            return Err("Changing a retained age owner is not admitted.".into());
        }
        b.palette().clone()
    } else {
        BlobRef::from_body(BlobKind::Palette, palette.wire_arc()).map_err(|e| e.to_string())?
    };
    let cohorts = if let Some(b) = book {
        if b.owner().layer() != layer.0 || b.owner().revision() != revision {
            return Err("Curing book successor does not match the actual material owner.".into());
        }
        Some(BlobRef::from_body(BlobKind::Cohorts, Arc::from(b.encode())).map_err(|e| e.to_string())?)
    } else {
        None
    };
    let next = MaterialBinding::new(revision, palette, cohorts).map_err(|e| e.to_string())?;
    if let Some(prior) = prior {
        next.successor_of(prior).map_err(|e| e.to_string())?;
    }
    Ok(next)
}
fn read_full(
    canvas: &Canvas,
    gpu: &Gpu,
    layer: LayerId,
    expected: &MaterialBinding,
) -> Result<menrva_gpu::OilMaterialRead, String> {
    let (w, h) = canvas.size();
    // Borrow the seven actual full planes from this exact single capture for
    // book validation and ROI extraction. No second full CPU copy and no new
    // duplicate GPU comparison at commit.
    canvas.read_bound_oil_material_region(gpu, layer, IRect::from_size(w, h), expected).map_err(|e| e.to_string())
}
fn read_book(
    layer: LayerId,
    extent: planes::Extent,
    binding: &MaterialBinding,
    raw: &[Vec<u8>],
) -> Result<Book, String> {
    let owner = planes::Owner::new(layer.0, binding.revision(), extent, planes::PALETTE_LAYOUT)
        .map_err(|e| format!("Curing owner refused: {e:?}"))?;
    let bytes = binding
        .cohorts()
        .and_then(BlobRef::bytes)
        .ok_or_else(|| "This material has no recorded chemistry; its age is unknown.".to_owned())?;
    Book::decode_checked(owner, bytes, raw).map_err(|e| format!("Exact curing book/raw admission refused: {e:?}"))
}
fn validate_aged_settings(settings: WetSettings, cure: Option<CureSettings>) -> Result<(), String> {
    if settings.volatile_gradient_drag != 0 && cure.is_none() {
        return Err(crate::tr("Volatile-gradient flow requires a chronological material owner.").into());
    }
    if let Some(c) = cure {
        if !c.valid() {
            return Err("Invalid virtual curing formulation, depth or starting conditions.".into());
        }
        if settings.stroke_load > 0 && settings.brush().map_err(|e| format!("{e:?}"))?.stock().binder() == 0 {
            return Err("Fresh age-tracked paint needs a nonzero actual binder share.".into());
        }
    }
    Ok(())
}

impl CanvasSession {
    pub fn set_bound_wet_material_settings(
        &self,
        settings: WetSettings,
        palette: Option<Arc<Palette>>,
        curing: Option<CureSettings>,
    ) -> bool {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let result = (|| -> Result<Preparation, String> {
            if st.wet_pending.is_some() {
                return Err("Lift the pen before changing bound material settings.".into());
            }
            if !settings.valid() {
                return Err("Invalid wet material settings.".into());
            }
            if settings.native_paper_contact && !st.plugin_paper.as_ref().is_some_and(path::paper::PaperContact::valid)
            {
                return Err("Select an actual valid native paper before using its material contact.".into());
            }
            validate_aged_settings(settings, curing)?;
            st.wet_prepare_activation(&self.shared)?;
            let layer = st.doc.current();
            let canvas = st.canvas.as_ref().ok_or_else(|| "No canvas.".to_owned())?;
            let prior = owner_binding(canvas, layer)?;
            let resolved = if let Some(b) = &prior {
                if b.cohorts().is_some() != curing.is_some() {
                    return Err("Continue this exact palette-only or age-tracked layer. An existing unknown age cannot be inferred.".into());
                }
                admitted_palette(st, b, palette)?
            } else {
                palette
                    .ok_or_else(|| "Choose a prepared full spectral palette on a genuinely blank layer.".to_owned())?
            };
            let p = Preparation { layer, palette: resolved, curing };
            if let Some(why) = st.wet_reason_for(Some(&p)) {
                return Err(why.into());
            }
            st.wet_require_actual_blank()?;
            Ok(p)
        })();
        let ok = match result {
            Ok(p) => {
                st.live_oil = None;
                st.wet_settings = Some(settings);
                st.wet_epoch = std::sync::Arc::new(());
                let age = p.curing.is_some();
                st.wet_preparation = Some(p);
                st.wet_notice=Some((if age{
                    "Age-tracked spectral Wet Material: exact finite brush lots and age-preserving motion; explicit model time, no age inference."
                }else{"Bound spectral Wet Material: exact immutable palette, finite paint, no chemical age history."}.into(),false));
                true
            }
            Err(e) => {
                st.wet_error(e);
                false
            }
        };
        self.shared.frame(st);
        ok
    }

    pub fn wet_prepared_palette(&self) -> Option<Arc<Palette>> {
        self.shared.lock().wet_preparation.as_ref().map(|p| p.palette.clone())
    }
    pub fn wet_cure_settings(&self) -> Option<CureSettings> {
        self.shared.lock().wet_preparation.as_ref().and_then(|p| p.curing)
    }
    pub fn wet_cohort_receipt(&self) -> Option<WetCohortReceipt> {
        self.shared.lock().wet_cohort_receipt.clone()
    }

    pub fn bound_wet_material_info(&self) -> Option<BoundWetInfo> {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let layer = st.doc.current();
        let canvas = st.canvas.as_ref()?;
        let stored = canvas.store(layer).filter(|s| s.kind == STORE_OIL_BOUND)?;
        let binding = stored.material.as_ref()?.clone();
        let receipt = binding.receipt_id();
        if let Some(c) = st.wet_info_cache.as_ref().filter(|c| c.layer == layer && c.receipt == receipt) {
            return Some(c.info.clone());
        }
        let palette = admitted_palette(st, &binding, None).ok()?;
        let aged = binding.cohorts().is_some();
        let (clock, cohorts, fragments, max_advance_ticks) = if aged {
            let b = Book::decode(binding.cohorts()?.bytes()?).ok()?;
            let extent = planes::Extent::new(st.doc.width(), st.doc.height()).ok()?;
            let expected = planes::Owner::new(layer.0, binding.revision(), extent, planes::PALETTE_LAYOUT).ok()?;
            if b.owner() != expected {
                return None;
            }
            (b.clock(), b.cohorts().len(), b.fragments().len(), b.max_advance_ticks())
        } else {
            (0, 0, 0, 0)
        };
        let info =
            BoundWetInfo { palette, revision: binding.revision(), aged, clock, cohorts, fragments, max_advance_ticks };
        st.wet_info_cache = Some(InfoCache { layer, receipt, info: info.clone() });
        Some(info)
    }
}

fn cohort_path_notice(e: path::cohort_path::Error) -> String {
    if matches!(e, path::cohort_path::Error::Book(age::Error::BinderCustody)) {
        return "This stroke cannot keep a surviving paint cohort binder-bearing using its actual local and pre-funded brush stock. No material, age or history changed.".into();
    }
    if matches!(e, path::cohort_path::Error::Projection(oil_render::Error::Spectral(spectral::Error::WorkBudget))) {
        return "More than 8192 exact spectra in the actual stroke projection. No material, age or history changed."
            .into();
    }
    format!("Age-tracked stroke refused: {e:?}")
}

/// Return material/age receipts only AFTER one exact GPU+history transaction.
/// The actual kind3 witnessed route remains independent. Bound kind4 uses
/// actual read/checked typed source and the existing bound owner transaction.
pub(super) fn commit_stroke(
    canvas: &mut Canvas,
    gpu: &Gpu,
    doc: &Document,
    cache: &mut Option<Renderer>,
    p: &Pending,
    extent: planes::Extent,
    bounds: path::Bounds,
    dabs: &[path::ContactDab<'_>],
    continuous_dabs: u32,
) -> Result<Option<(WetReceipt, Option<WetCohortReceipt>)>, String> {
    let prep = p.preparation.as_ref().ok_or_else(|| "Missing prepared bound mode.".to_owned())?;
    let actual = owner_binding(canvas, p.layer)?;
    if actual != p.binding {
        return Err("Exact bound material changed since pen down.".into());
    }
    let prior = actual.as_ref();
    let brush = p.settings.brush().map_err(|e| format!("{e:?}"))?;
    let renderer = select_native_renderer(cache, canvas, p.layer, Some(prep.palette.clone()))?;
    if let Some(cure) = prep.curing {
        validate_aged_settings(p.settings, Some(cure))?;
        let (book, capture, source) = if let Some(b) = prior {
            let full = read_full(canvas, gpu, p.layer, b)?;
            let book = read_book(p.layer, extent, b, full.planes())?;
            let raw = planes::extract(extent, bounds.captured, full.planes()).map_err(|e| format!("{e:?}"))?;
            (book, raw, Some(full))
        } else {
            let owner =
                planes::Owner::new(p.layer.0, 0, extent, planes::PALETTE_LAYOUT).map_err(|e| format!("{e:?}"))?;
            let book = Book::empty(owner).map_err(|e| format!("{e:?}"))?;
            let raw = book.projection(bounds.captured).map_err(|e| format!("{e:?}"))?;
            (book, raw, None)
        };
        let fresh = if brush.stock().volume() == 0 {
            None
        } else {
            Some(
                book.fresh_supply(brush.stock(), cure.formulation, cure.depth, cure.initial_oxygen, cure.conditioning)
                    .map_err(|e| format!("Fresh material refused: {e:?}"))?,
            )
        };
        let staged = if p.settings.relief_contact != 0 {
            path::cohort_path::cohort_stroke_with_relief(
                extent,
                bounds,
                &capture,
                &book,
                book.owner(),
                fresh.as_ref(),
                brush.capacity(),
                dabs,
                p.settings.rates(),
                renderer,
                p.paper.as_ref(),
                p.settings.relief_contact,
            )
        } else if p.paper.is_some() {
            path::cohort_path::cohort_stroke_with_paper(
                extent,
                bounds,
                &capture,
                &book,
                book.owner(),
                fresh.as_ref(),
                brush.capacity(),
                dabs,
                p.settings.rates(),
                renderer,
                p.paper.as_ref(),
            )
        } else {
            path::cohort_path::cohort_stroke(
                extent,
                bounds,
                &capture,
                &book,
                book.owner(),
                fresh.as_ref(),
                brush.capacity(),
                dabs,
                p.settings.rates(),
                renderer,
            )
        };
        let Some(edit) = staged.map_err(cohort_path_notice)? else { return Ok(None) };
        edit.prepared.revalidate(&book, fresh.as_ref()).map_err(|e| format!("{e:?}"))?;
        let after = edit.prepared.after();
        let next = make_binding(p.layer, &prep.palette, prior, Some(after))?;
        let rr = edit.prepared.receipt();
        let mut returned = [0u32; t::CHANNELS];
        for ((out, f), old) in returned.iter_mut().zip(rr.returned_fresh).zip(rr.returned_existing) {
            *out = f
                .checked_add(u32::try_from(old).map_err(|_| "Returned age stock over capacity.")?)
                .ok_or_else(|| "Returned age stock over capacity.".to_owned())?;
        }
        let moved = edit.flow.as_ref().map_or(0, |f| f.moved);
        let age_receipt = WetCohortReceipt {
            revision: next.revision(),
            clock: after.clock(),
            stroke: Some(rr),
            flow: edit.flow,
            returned_lots: edit.prepared.returned().to_vec(),
            advance: None,
        };
        let receipt = WetReceipt {
            introduced: brush.stock().volume(),
            returned: returned.iter().sum(),
            moved,
            picked: rr.picked,
            deposited: rr.deposited,
            fixed: 0,
            pixels: edit.work.output_pixels,
            source: rr.introduced,
            returned_stock: returned,
            continuous_dabs,
            full_spectral: edit.work.full_spectral,
            palette: renderer.palette_id(),
        };
        if !receipt.full_spectral || receipt.palette != Some(prep.palette.id()) {
            return Err("Bound age stroke lacks exact full spectral projection.".into());
        }
        let changed = if let Some(source) = &source {
            canvas.commit_bound_oil_material_region_from_read(
                gpu,
                doc,
                p.layer,
                p.canvas,
                p.version,
                native_rect(edit.raw.rect()),
                &edit.visible,
                edit.raw.planes(),
                next,
                source,
            )
        } else {
            canvas.commit_bound_oil_material_region(
                gpu,
                doc,
                p.layer,
                p.canvas,
                p.version,
                native_rect(edit.raw.rect()),
                &edit.visible,
                edit.raw.planes(),
                next,
            )
        }
        .map_err(|e| e.to_string())?;
        if !changed {
            return Ok(None);
        }
        Ok(Some((receipt, Some(age_receipt))))
    } else {
        if prior.is_some_and(|b| b.cohorts().is_some()) {
            return Err("Age history requires age-tracked stroke owner.".into());
        }
        let (raw, source) = capture(canvas, gpu, p.layer, bounds.captured)?;
        let staged = if p.settings.relief_contact != 0 {
            path::stroke_with_relief(
                extent,
                bounds,
                raw,
                dabs,
                brush,
                p.settings.rates(),
                renderer,
                p.paper.as_ref(),
                p.settings.relief_contact,
            )
        } else if p.paper.is_some() {
            path::stroke_with_paper(extent, bounds, raw, dabs, brush, p.settings.rates(), renderer, p.paper.as_ref())
        } else {
            path::stroke(extent, bounds, raw, dabs, brush, p.settings.rates(), renderer)
        };
        let Some(edit) = staged.map_err(|e| optical_path_notice("Bound spectral stroke refused", e))? else {
            return Ok(None);
        };
        let next = make_binding(p.layer, &prep.palette, prior, None)?;
        let receipt = WetReceipt {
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
        };
        if !receipt.full_spectral || receipt.palette != Some(prep.palette.id()) {
            return Err("Bound stroke lacks exact full spectral projection.".into());
        }
        let changed = if let Some(source) = &source {
            canvas.commit_bound_oil_material_region_from_read(
                gpu,
                doc,
                p.layer,
                p.canvas,
                p.version,
                native_rect(edit.raw.rect()),
                &edit.visible,
                edit.raw.planes(),
                next,
                source,
            )
        } else {
            canvas.commit_bound_oil_material_region(
                gpu,
                doc,
                p.layer,
                p.canvas,
                p.version,
                native_rect(edit.raw.rect()),
                &edit.visible,
                edit.raw.planes(),
                next,
            )
        }
        .map_err(|e| e.to_string())?;
        if !changed {
            return Ok(None);
        }
        Ok(Some((receipt, None)))
    }
}

/// Validate the COMPLETE actual owner and preflight the exact requested
/// sample target. Combined optical stock is unchanged by setting. Retain at
/// most the original global cap of distinct keys and remember an overflow
/// without aborting the validation/gain scan. A later cell might require
/// conversion (or be invalid), even when all previously seen cells were
/// already fixed. An exact no-op has no optical projection at all.
fn sample_setting_preflight(extent: planes::Extent, raw: &[Vec<u8>], target: u16) -> Result<u64, String> {
    let mut unique = HashSet::new();
    let mut too_many = false;
    let mut gain = 0u64;
    let cells = planes::full_cells(extent, raw).map_err(|e| format!("Bound setting material source refused: {e:?}"))?;
    for cell in cells {
        let c = cell.map_err(|e| format!("Bound setting material source refused: {e:?}"))?;
        let mobile = c.mobile().units();
        let fixed = c.fixed().units();
        let key = spectral::combined_stock(mobile, fixed).map_err(|e| format!("{e:?}"))?;
        if !too_many && !unique.contains(&key) {
            if unique.len() == spectral::MAX_UNIQUE_SPECTRA {
                too_many = true;
            } else {
                unique.insert(key);
            }
        }
        for (m, f) in mobile.into_iter().zip(fixed) {
            gain = gain
                .checked_add(u64::from(path::setting_gain(m, f, target)))
                .ok_or_else(|| "Bound setting material quantity overflow.".to_owned())?;
        }
    }
    if gain != 0 && too_many {
        return Err("More than 8192 exact spectra in the entire bound setting projection.".into());
    }
    Ok(gain)
}

#[cfg(test)]
mod sample_setting_tests;

/// The explicit old sample-derived setting is allowed on an actual
/// palette-only bound owner, never on an age-tracked book.
pub(super) fn commit_sample_setting(
    canvas: &mut Canvas,
    gpu: &Gpu,
    doc: &Document,
    layer: LayerId,
    renderer: &mut Renderer,
    prior: &MaterialBinding,
    extent: planes::Extent,
    target: u16,
) -> Result<Option<WetReceipt>, String> {
    if prior.cohorts().is_some() {
        return Err("Use explicit age-book time, not a sample setting, on age-tracked material.".into());
    }
    prior.validate().map_err(|e| e.to_string())?;
    let raw = read_full(canvas, gpu, layer, prior)?;
    // Binding and actual palette admission cannot be skipped for no-ops.
    let palette = Palette::decode(prior.palette().bytes().ok_or_else(|| "Missing palette.".to_owned())?)
        .map_err(|e| format!("{e:?}"))?;
    if renderer.palette_id() != Some(palette.id()) {
        return Err("Bound palette renderer mismatch.".into());
    }
    let gain = sample_setting_preflight(extent, raw.planes(), target)?;
    if gain == 0 {
        return Ok(None);
    }
    // A genuinely changed owner still requires the original full-output
    // optical budget, renderer, and exact native witnessed commit.
    let edit = path::setting(extent, raw.planes(), target, renderer)
        .map_err(|e| optical_path_notice("Material setting refused", e))?
        .ok_or_else(|| "Bound setting preflight and actual material gain disagree.".to_owned())?;
    if edit.fixed != gain {
        return Err("Bound setting preflight and actual material gain disagree.".into());
    }
    let (w, h) = extent.size();
    let next = make_binding(layer, &palette, Some(prior), None)?;
    let (cv, version) = (canvas.id(), canvas.layer_version(layer));
    if !canvas
        .commit_bound_oil_material_region_from_read(
            gpu,
            doc,
            layer,
            cv,
            version,
            IRect::from_size(w, h),
            &edit.visible,
            &edit.planes,
            next,
            &raw,
        )
        .map_err(|e| e.to_string())?
    {
        return Ok(None);
    }
    Ok(Some(WetReceipt {
        fixed: edit.fixed,
        pixels: w * h,
        full_spectral: true,
        palette: Some(palette.id()),
        ..WetReceipt::default()
    }))
}

struct Projection {
    rect: IRect,
    raw: planes::RawPlanes,
    visible: Vec<u8>,
    rendered: bool,
    #[cfg(test)]
    spectral_work: Option<spectral::OperationWork>,
}
fn patch(dst: &mut [u8], out: age::Dirty, x: u32, y: u32, w: u32, h: u32, src: &[u8]) -> Result<(), String> {
    if x < out.x0 || y < out.y0 || x + w > out.x1 || y + h > out.y1 || src.len() != w as usize * h as usize * 4 {
        return Err("Invalid curing projection tile.".into());
    }
    let pitch = (out.x1 - out.x0) as usize * 4;
    let row = w as usize * 4;
    for (i, bytes) in src.chunks_exact(row).enumerate() {
        let at = ((y - out.y0) as usize + i) * pitch + (x - out.x0) as usize * 4;
        dst.get_mut(at..at + row)
            .ok_or_else(|| "Curing projection outside actual owner.".to_owned())?
            .copy_from_slice(bytes);
    }
    Ok(())
}
/// Exact whole-output stock admission for an explicit curing action. One
/// global cap still includes every occupied spectrum and the empty spectrum
/// if at least one real empty output cell exists. Only the canonical sparse
/// age book can certify those gaps; the actual optical render and history
/// transaction are unchanged. The second result counts real stock samples
/// submitted to this preflight, not rendered pixels or elapsed time.
fn time_projection_spectra(book: &Book, out: age::Dirty) -> Result<(HashSet<[u32; t::CHANNELS]>, usize), String> {
    let extent = book.owner().extent();
    let (w, h) = extent.size();
    if out.x0 >= out.x1 || out.y0 >= out.y1 || out.x1 > w || out.y1 > h {
        return Err("Invalid curing projection bounds.".into());
    }
    let pixels = (out.x1 - out.x0) as usize * (out.y1 - out.y0) as usize;
    let mut unique = HashSet::new();
    let mut occupied = 0usize;
    for y in (out.y0..out.y1).step_by(256) {
        for x in (out.x0..out.x1).step_by(256) {
            let (tw, th) = ((out.x1 - x).min(256), (out.y1 - y).min(256));
            let r = planes::Rect::new(extent, x, y, tw, th).map_err(|e| format!("{e:?}"))?;
            let cells = book.occupied_projection(r).map_err(|e| format!("{e:?}"))?;
            for entry in cells {
                let (_, c) = entry.map_err(|e| format!("{e:?}"))?;
                let key =
                    spectral::combined_stock(c.mobile().units(), c.fixed().units()).map_err(|e| format!("{e:?}"))?;
                unique.insert(key);
                occupied += 1;
                if unique.len() > spectral::MAX_UNIQUE_SPECTRA {
                    return Err("More than 8192 distinct exact spectra in the entire curing projection. No time or material changed.".into());
                }
            }
        }
    }
    if occupied > pixels {
        return Err("Invalid occupied curing projection.".into());
    }
    let empty = occupied < pixels;
    if empty {
        unique.insert(spectral::combined_stock([0; t::CHANNELS], [0; t::CHANNELS]).map_err(|e| format!("{e:?}"))?);
        if unique.len() > spectral::MAX_UNIQUE_SPECTRA {
            return Err(
                "More than 8192 distinct exact spectra in the entire curing projection. No time or material changed."
                    .into(),
            );
        }
    }
    Ok((unique, occupied + usize::from(empty)))
}
fn time_projection(book: &Book, dirty: age::Dirty, renderer: &mut Renderer) -> Result<Projection, String> {
    let extent = book.owner().extent();
    let (w, h) = extent.size();
    let out = age::Dirty {
        x0: dirty.x0.saturating_sub(1),
        y0: dirty.y0.saturating_sub(1),
        x1: (dirty.x1 + 1).min(w),
        y1: (dirty.y1 + 1).min(h),
    };
    let at = |x: usize, y: usize| book.index(x as u32, y as u32).ok().and_then(|i| book.cell(i).ok());
    // One exact global budget before any raw allocation/rendered tile.
    // Omitted canonical empty cells contribute exactly one empty key;
    // the actual lighting rectangle, halo and renderer are unchanged.
    drop(time_projection_spectra(book, out)?);
    let pixels = (out.x1 - out.x0) as usize * (out.y1 - out.y0) as usize;
    let mut raw: planes::RawPlanes = std::array::from_fn(|_| [0u8, 0, 0, 255].repeat(pixels));
    let mut visible = vec![0; pixels * 4];
    for y in (out.y0..out.y1).step_by(256) {
        for x in (out.x0..out.x1).step_by(256) {
            let (tw, th) = ((out.x1 - x).min(256), (out.y1 - y).min(256));
            let r = planes::Rect::new(extent, x, y, tw, th).map_err(|e| format!("{e:?}"))?;
            let p = book.projection(r).map_err(|e| format!("{e:?}"))?;
            for (dst, src) in raw.iter_mut().zip(p.planes()) {
                patch(dst, out, x, y, tw, th, src)?;
            }
        }
    }
    let mut memo = renderer.projection_operation();
    for y in (dirty.y0..dirty.y1).step_by(256) {
        for x in (dirty.x0..dirty.x1).step_by(256) {
            let (tw, th) = ((dirty.x1 - x).min(256), (dirty.y1 - y).min(256));
            let r = renderer
                .region_in_operation(
                    [w as usize, h as usize],
                    oil_render::Rect { x: x as usize, y: y as usize, w: tw as usize, h: th as usize },
                    at,
                    &mut memo,
                )
                .map_err(|e| format!("Curing projection refused: {e:?}"))?;
            if !r.work.full_spectral {
                return Err("Missing full spectral curing projection.".into());
            }
            patch(&mut visible, out, r.rect.x as u32, r.rect.y as u32, r.rect.w as u32, r.rect.h as u32, &r.rgba)?;
        }
    }
    Ok(Projection {
        rect: IRect::new(out.x0 as i32, out.y0 as i32, out.x1 as i32, out.y1 as i32),
        raw,
        visible,
        rendered: true,
        #[cfg(test)]
        spectral_work: memo.as_ref().map(spectral::ProjectionOperation::work),
    })
}
#[cfg(test)]
mod projection_operation_tests {
    use super::*;
    fn deposit_at(book: &mut Book, x: u32, y: u32, units: [u32; t::CHANNELS]) {
        let stock = Stock::new(units).unwrap();
        let n = stock.volume();
        let id = book.index(x, y).unwrap();
        let mut source = book.fresh_supply(stock, Formulation::default(), 0.5, 1., 0.5).unwrap();
        book.deposit(book.owner(), &mut source, id, true, n).unwrap();
        assert_eq!(source.stock(), Stock::EMPTY);
    }
    fn dense_spectra(book: &Book, out: age::Dirty) -> HashSet<[u32; t::CHANNELS]> {
        let mut result = HashSet::new();
        for y in out.y0..out.y1 {
            for x in out.x0..out.x1 {
                let c = book.cell(book.index(x, y).unwrap()).unwrap();
                result.insert(spectral::combined_stock(c.mobile().units(), c.fixed().units()).unwrap());
            }
        }
        result
    }
    #[test]
    fn chronological_sparse_preflight_exact_union_and_work() {
        let extent = planes::Extent::new(513, 259).unwrap();
        let owner = planes::Owner::new(86, 0, extent, planes::PALETTE_LAYOUT).unwrap();
        let mut book = Book::empty(owner).unwrap();
        for (x, y, n) in [(0, 0, 2000), (255, 255, 2100), (256, 255, 2000), (512, 258, 3000)] {
            deposit_at(&mut book, x, y, [n, 37, 11, 0, 1000]);
        }
        book.advance(book.owner(), Environment::default(), 8 * 48).unwrap();
        assert!(book.custody().fixed[t::BINDER] > 0);
        let before = book.encode();
        let out = age::Dirty { x0: 0, y0: 0, x1: 513, y1: 259 };
        let (actual, samples) = time_projection_spectra(&book, out).unwrap();
        assert_eq!(actual, dense_spectra(&book, out));
        assert_eq!((actual.len(), samples), (4, 5));
        let subset = age::Dirty { x0: 255, y0: 255, x1: 257, y1: 256 };
        let (actual, samples) = time_projection_spectra(&book, subset).unwrap();
        assert_eq!(actual, dense_spectra(&book, subset));
        assert_eq!((actual.len(), samples), (2, 2));
        assert!(!actual.contains(&[0; t::CHANNELS]));
        let empty = age::Dirty { x0: 1, y0: 1, x1: 255, y1: 255 };
        let (actual, samples) = time_projection_spectra(&book, empty).unwrap();
        assert_eq!(actual, HashSet::from([[0; t::CHANNELS]]));
        assert_eq!(samples, 1);
        assert!(time_projection_spectra(&book, age::Dirty { x0: 2, y0: 1, x1: 1, y1: 2 }).is_err());
        assert_eq!(book.encode(), before);
        println!("SPARSE_CURING_PREFLIGHT old_samples={} new_samples=5 distinct=4", 513 * 259);
    }
    #[test]
    fn chronological_sparse_preflight_single_global_cap_includes_real_empty() {
        // 8192 actual distinct occupied stocks distributed across two 256
        // tiles. The extra row is genuinely empty; it may not be omitted
        // from the global optical budget or admitted on a per-tile basis.
        let extent = planes::Extent::new(512, 17).unwrap();
        let owner = planes::Owner::new(87, 0, extent, planes::PALETTE_LAYOUT).unwrap();
        let mut book = Book::empty(owner).unwrap();
        let full = age::Dirty { x0: 0, y0: 0, x1: 512, y1: 17 };
        let dense = age::Dirty { x0: 0, y0: 0, x1: 512, y1: 16 };
        let n = spectral::MAX_UNIQUE_SPECTRA as u32;
        assert_eq!(n, 8192);
        for i in 0..n - 1 {
            deposit_at(&mut book, i % 512, i / 512, [i + 1, 0, 0, 0, 1]);
        }
        let (keys, samples) = time_projection_spectra(&book, full).unwrap();
        assert_eq!((keys.len(), samples), (n as usize, n as usize));
        assert_eq!(keys, dense_spectra(&book, full));
        deposit_at(&mut book, (n - 1) % 512, (n - 1) / 512, [n, 0, 0, 0, 1]);
        let before = book.encode();
        let (keys, samples) = time_projection_spectra(&book, dense).unwrap();
        assert_eq!((keys.len(), samples), (n as usize, n as usize));
        assert_eq!(keys, dense_spectra(&book, dense));
        assert!(!keys.contains(&[0; t::CHANNELS]));
        let refused =
            "More than 8192 distinct exact spectra in the entire curing projection. No time or material changed.";
        assert_eq!(time_projection_spectra(&book, full).unwrap_err(), refused);
        // The actual whole-output route refuses before raw allocation or
        // touching the optical renderer. No CIE file or GPU is needed to
        // prove this admission failure, and no source age is published.
        let mut never_used = Renderer::default();
        assert!(matches!(time_projection(&book,dense,&mut never_used),Err(e) if e==refused));
        assert_eq!(book.encode(), before);
    }

    #[test]
    #[ignore = "needs original local CIE D65 and CIE1931 files"]
    fn actual_chronological_projection_reuses_exact_colliding_spectra_across_tiles() {
        let [palette, _] = oil_render::spectral_fixture_pair();
        let extent = planes::Extent::new(512, 4).unwrap();
        let owner = planes::Owner::new(81, 0, extent, planes::PALETTE_LAYOUT).unwrap();
        let mut book = Book::empty(owner).unwrap();
        for (x, stock) in [
            (2, [1000, 0, 0, 0, 500]),
            (7, [9192, 0, 0, 0, 500]),
            (300, [1000, 0, 0, 0, 500]),
            (306, [9192, 0, 0, 0, 500]),
        ] {
            let mut supply =
                book.fresh_supply(Stock::new(stock).unwrap(), Formulation::default(), 0.5, 1., 0.5).unwrap();
            book.deposit(book.owner(), &mut supply, book.index(x, 1).unwrap(), true, stock.iter().sum()).unwrap();
        }
        let elapsed = book.advance(book.owner(), Environment::default(), 8 * 48).unwrap();
        let dirty = elapsed.dirty.expect("actual positive mobility-to-fixed conversion");
        assert!(dirty.x1 - dirty.x0 > 256);
        let before = book.encode();
        let mut renderer = Renderer::for_palette(palette.clone());
        let projected = time_projection(&book, dirty, &mut renderer).unwrap();
        assert_eq!(book.encode(), before, "projection must never age or mutate the book");
        let stats = projected.spectral_work.unwrap();
        assert_eq!((stats.unique_spectra, stats.evaluations, stats.operation_hits), (3, 3, 3));
        let (w, h) = extent.size();
        let at = |x: usize, y: usize| book.cell(book.index(x as u32, y as u32).ok()?).ok();
        let mut old = Renderer::for_palette(palette);
        let mut evaluations = 0;
        for x in (dirty.x0..dirty.x1).step_by(256) {
            let tw = (dirty.x1 - x).min(256);
            let r = old
                .region(
                    [w as usize, h as usize],
                    oil_render::Rect {
                        x: x as usize,
                        y: dirty.y0 as usize,
                        w: tw as usize,
                        h: (dirty.y1 - dirty.y0) as usize,
                    },
                    at,
                )
                .unwrap();
            evaluations += r.work.evaluations;
            for y in r.rect.y..r.rect.y + r.rect.h {
                let dst = ((y - projected.rect.y0 as usize) * projected.rect.width() as usize + r.rect.x
                    - projected.rect.x0 as usize)
                    * 4;
                let src = (y - r.rect.y) * r.rect.w * 4;
                assert_eq!(&projected.visible[dst..dst + r.rect.w * 4], &r.rgba[src..src + r.rect.w * 4]);
            }
        }
        assert_eq!(evaluations, 4);
        // Raw actual post-time cell ownership remains exact independent of
        // optical memo (same 7 opaque byte planes and parent book).
        let out = projected.rect;
        let ow = out.width() as usize;
        for x in (out.x0 as u32..out.x1 as u32).step_by(256) {
            let r = planes::Rect::new(extent, x, out.y0 as u32, (out.x1 as u32 - x).min(256), out.height()).unwrap();
            let part = book.reference_projection(r).unwrap();
            let (_, _, pw, ph) = r.xywh();
            for (dst, src) in projected.raw.iter().zip(part.planes()) {
                for row in 0..ph as usize {
                    let i = (row * ow + (x - out.x0 as u32) as usize) * 4;
                    assert_eq!(&dst[i..i + pw as usize * 4], &src[row * pw as usize * 4..(row + 1) * pw as usize * 4]);
                }
            }
        }
    }
}

fn time_edit(
    canvas: &mut Canvas,
    gpu: &Gpu,
    doc: &Document,
    cache: &mut Option<Renderer>,
    layer: LayerId,
    prior: &MaterialBinding,
    palette: Arc<Palette>,
    climate: Environment,
    ticks: u32,
) -> Result<Option<(WetReceipt, WetCohortReceipt)>, String> {
    let extent = planes::Extent::new(doc.width(), doc.height()).map_err(|e| format!("{e:?}"))?;
    let full = read_full(canvas, gpu, layer, prior)?;
    let mut book = read_book(layer, extent, prior, full.planes())?;
    let before = book.owner();
    let (cv, version) = (canvas.id(), canvas.layer_version(layer));
    let elapsed = book.advance(before, climate, ticks).map_err(|e| format!("Curing time refused: {e:?}"))?;
    if ticks == 0 {
        return Ok(None);
    }
    let next = make_binding(layer, &palette, Some(prior), Some(&book))?;
    let projection = if let Some(dirty) = elapsed.dirty {
        let renderer = select_native_renderer(cache, canvas, layer, Some(palette.clone()))?;
        time_projection(&book, dirty, renderer)?
    } else {
        // Real chemistry changed but the quantized raw/visible has not. Use
        // one actual current pixel and exact full-source raw witness. The GPU
        // bound owner has a metadata-only inverse store snapshot; no fake
        // paint pixel, rerender or automatic elapsed wall time is needed.
        let r = planes::Rect::new(extent, 0, 0, 1, 1).map_err(|e| format!("{e:?}"))?;
        let raw = planes::extract(extent, r, full.planes()).map_err(|e| format!("{e:?}"))?.into_planes();
        let rect = native_rect(r);
        let visible = canvas.read_layer_part(gpu, layer, rect).map_err(|e| e.to_string())?;
        Projection {
            rect,
            raw,
            visible,
            rendered: false,
            #[cfg(test)]
            spectral_work: None,
        }
    };
    let age = WetCohortReceipt {
        revision: next.revision(),
        clock: book.clock(),
        stroke: None,
        flow: None,
        returned_lots: Vec::new(),
        advance: Some(elapsed),
    };
    let receipt = WetReceipt {
        fixed: elapsed.fixed_gain.iter().sum(),
        pixels: if projection.rendered { projection.rect.area() as u32 } else { 0 },
        full_spectral: projection.rendered,
        palette: Some(palette.id()),
        ..WetReceipt::default()
    };
    if !canvas
        .commit_bound_oil_material_time_region_from_read(
            gpu,
            doc,
            layer,
            cv,
            version,
            projection.rect,
            &projection.visible,
            &projection.raw,
            next,
            &full,
        )
        .map_err(|e| e.to_string())?
    {
        return Err("A real curing metadata successor was not committed.".into());
    }
    Ok(Some((receipt, age)))
}
impl CanvasSession {
    pub fn advance_bound_wet_material(&self, climate: Environment, ticks: u32) -> bool {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let result = (|| -> Result<Option<(WetReceipt, WetCohortReceipt)>, String> {
            if st.wet_pending.is_some() || st.stroke.is_some() {
                return Err("Lift the pen before advancing material model time.".into());
            }
            if let Some(why) = st.wet_common_reason() {
                return Err(why.into());
            }
            st.settle_but_beside();
            st.flush();
            if let Some(why) = st.wet_common_reason() {
                return Err(why.into());
            }
            let layer = st.doc.current();
            let actual = owner_binding(st.canvas.as_ref().ok_or_else(|| "No canvas.".to_owned())?, layer)?
                .ok_or_else(|| "Select an actual age-tracked material layer.".to_owned())?;
            if actual.cohorts().is_none() {
                return Err("This layer has no admitted age history.".into());
            }
            let palette = admitted_palette(st, &actual, None)?;
            let (canvas, gpu) = (
                st.canvas.as_mut().ok_or_else(|| "No canvas.".to_owned())?,
                st.gpu.as_ref().ok_or_else(|| "No GPU.".to_owned())?,
            );
            time_edit(canvas, gpu, &st.doc, &mut st.wet_renderer, layer, &actual, palette, climate, ticks)
        })();
        let ok = match result {
            Ok(Some((receipt, age))) => {
                st.revision += 1;
                st.wet_notice = Some((
                    format!("Model time {} ticks; {} exact material units newly fixed.", age.clock, receipt.fixed),
                    false,
                ));
                st.wet_receipt = Some(receipt);
                st.wet_cohort_receipt = Some(age);
                true
            }
            Ok(None) => true,
            Err(e) => {
                st.wet_error(e);
                false
            }
        };
        self.shared.frame(st);
        ok
    }
}
