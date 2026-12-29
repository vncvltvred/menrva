//! Native path adapter for the exact persistent age-aware cohort book.
//! Uses the same actual ContactDab + raster_contact as ordinary Wet Material;
//! no synthetic dabs, extra pressure or substitute tip. Existing directional
//! advection uses each actual settled signed tangent and a synchronous
//! age-preserving cardinal-face pulse. The original contact-only route
//! remains exact when both rates are zero. Caller owns the actual GPU layer,
//! palette identity, history,
//! and original canonical metadata admission.
use super::{Bounds, ContactDab, Error as PathError, bounds};
use crate::oil_curing_cohorts::{self as age, FreshSupply, Layer, stroke};
use crate::oil_render::{self, Renderer};
#[cfg(test)]
use crate::oil_transport::ONE;
use crate::oil_transport::{Motion, Rates};
use crate::oil_transport_planes::{self as planes, Extent, Owner, Rect, Region};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Error {
    Path(PathError),
    Book(age::Error),
    Plane(planes::Error),
    Capture,
    Projection(oil_render::Error),
}
impl From<PathError> for Error {
    fn from(e: PathError) -> Self {
        Self::Path(e)
    }
}
impl From<age::Error> for Error {
    fn from(e: age::Error) -> Self {
        Self::Book(e)
    }
}
impl From<planes::Error> for Error {
    fn from(e: planes::Error) -> Self {
        Self::Plane(e)
    }
}

pub(crate) struct CohortMaterialEdit {
    pub prepared: stroke::Prepared,
    pub flow: Option<stroke::FlowReceipt>,
    pub raw: Region,
    pub visible: Vec<u8>,
    pub work: oil_render::Work,
}

/// Capture must be from the actual before layer's requested raw region;
/// current book is already admitted against complete raw/metadata at the
/// owner boundary. This check binds the exact live affected ROI again. The
/// caller must validate actual Canvas ID/version and immutable palette before
/// stage and again before treating any output as admitted. No opacity double
/// charge: RasterContact.touch is authoritative, all age modifiers affect
/// only offered mobile paint and never create contact capacity.
pub(crate) fn cohort_stroke(
    extent: Extent,
    expected: Bounds,
    capture: &Region,
    layer: &Layer,
    owner: Owner,
    source: Option<&FreshSupply>,
    capacity: u32,
    dabs: &[ContactDab<'_>],
    rates: Rates,
    renderer: &mut Renderer,
) -> Result<Option<CohortMaterialEdit>, Error> {
    cohort_stroke_with_paper(extent, expected, capture, layer, owner, source, capacity, dabs, rates, renderer, None)
}
pub(crate) fn cohort_stroke_with_paper(
    extent: Extent,
    expected: Bounds,
    capture: &Region,
    layer: &Layer,
    owner: Owner,
    source: Option<&FreshSupply>,
    capacity: u32,
    dabs: &[ContactDab<'_>],
    rates: Rates,
    renderer: &mut Renderer,
    paper: Option<&super::paper::PaperContact>,
) -> Result<Option<CohortMaterialEdit>, Error> {
    cohort_stroke_with_paper_using(
        extent,
        expected,
        capture,
        layer,
        owner,
        source,
        capacity,
        dabs,
        rates,
        renderer,
        paper,
        stroke::stage_with_flow_pressures,
    )
}
pub(crate) fn cohort_stroke_with_relief(
    extent: Extent,
    expected: Bounds,
    capture: &Region,
    layer: &Layer,
    owner: Owner,
    source: Option<&FreshSupply>,
    capacity: u32,
    dabs: &[ContactDab<'_>],
    rates: Rates,
    renderer: &mut Renderer,
    paper: Option<&super::paper::PaperContact>,
    relief_strength: u16,
) -> Result<Option<CohortMaterialEdit>, Error> {
    cohort_stroke_with_support_using(
        extent,
        expected,
        capture,
        layer,
        owner,
        source,
        capacity,
        dabs,
        rates,
        renderer,
        paper,
        relief_strength,
        stroke::stage_with_flow_pressures,
    )
}
// One exact native capture/contact/projection route. The alternate flow
// stage exists only in tests and runs the immutable earlier kernel.
fn cohort_stroke_with_paper_using<F>(
    extent: Extent,
    expected: Bounds,
    capture: &Region,
    layer: &Layer,
    owner: Owner,
    source: Option<&FreshSupply>,
    capacity: u32,
    dabs: &[ContactDab<'_>],
    rates: Rates,
    renderer: &mut Renderer,
    paper: Option<&super::paper::PaperContact>,
    stage_flow: F,
) -> Result<Option<CohortMaterialEdit>, Error>
where
    F: for<'a> FnOnce(
        &Layer,
        Owner,
        Option<&FreshSupply>,
        u32,
        &[stroke::FlowPulse<'a>],
        Option<&[&'a [u16]]>,
        Rates,
    ) -> Result<Option<stroke::FlowPrepared>, age::Error>,
{
    cohort_stroke_with_support_using(
        extent, expected, capture, layer, owner, source, capacity, dabs, rates, renderer, paper, 0, stage_flow,
    )
}
fn cohort_stroke_with_support_using<F>(
    extent: Extent,
    expected: Bounds,
    capture: &Region,
    layer: &Layer,
    owner: Owner,
    source: Option<&FreshSupply>,
    capacity: u32,
    dabs: &[ContactDab<'_>],
    rates: Rates,
    renderer: &mut Renderer,
    paper: Option<&super::paper::PaperContact>,
    relief_strength: u16,
    stage_flow: F,
) -> Result<Option<CohortMaterialEdit>, Error>
where
    F: for<'a> FnOnce(
        &Layer,
        Owner,
        Option<&FreshSupply>,
        u32,
        &[stroke::FlowPulse<'a>],
        Option<&[&'a [u16]]>,
        Rates,
    ) -> Result<Option<stroke::FlowPrepared>, age::Error>,
{
    if layer.owner() != owner
        || owner.extent() != extent
        || bounds(extent, dabs)? != Some(expected)
        || capture.rect() != expected.captured
        || layer.projection(expected.captured)? != *capture
    {
        return Err(Error::Capture);
    }
    // Reuse actual settled dab alpha and projected tip. Native caller already
    // refuses partial user selections in Wet Material. Independent new modes
    // may supply an admitted mask; never substitute this all-true assumption
    // when a native selection, alpha lock, or other restriction exists.
    let flow_enabled = rates.flow_enabled();
    // The age path pre-rasterizes all settled contacts before staging stock.
    // Use the identical PRE-STROKE raw relief as ordinary material rather than
    // pretending that subsequent dabs have a newly solved topographic surface.
    let relief = super::relief::Surface::from_region(capture, relief_strength)?;
    let mut contact = Vec::with_capacity(dabs.len());
    let mut previous: Option<[f32; 2]> = None;
    for d in dabs {
        let Some(r) = planes::dab_roi(extent, d.dab)? else { continue };
        // Same accepted-settled center orientation as the existing native
        // unbound stroke; one normalized cardinal-face budget per dab, not
        // a velocity or displacement per sample. The first pulse has no
        // directional tangent. Predicted/raw pen positions never enter here.
        let motion = if flow_enabled {
            let delta = previous.map_or([0., 0.], |p| [d.dab.center[0] - p[0], d.dab.center[1] - p[1]]);
            previous = Some(d.dab.center);
            d.tip.drag_motion(delta)?
        } else {
            Motion::default()
        };
        let allowed = vec![true; r.pixels()];
        let mut raster = planes::raster_contact_with_pressure(
            extent,
            r,
            d.dab,
            d.tip,
            &allowed,
            motion,
            rates.pressure_squeeze != 0,
        )?;
        if let Some(p) = paper {
            p.apply_for_tip(r, &mut raster, d.tip)?;
        }
        if let Some(surface) = &relief {
            surface.apply(r, &mut raster, d.tip)?;
        }
        // A completely inhibited actual dab is not a time/leveling pulse.
        // Preserve the original tangent and bounding/work validation.
        if !raster.has_effective_touch() {
            continue;
        }
        contact.push((r, raster, motion));
    }
    let staged = if flow_enabled {
        let pulses = contact
            .iter()
            .map(|(r, c, m)| stroke::FlowPulse {
                contact: stroke::Pulse { rect: *r, writable: c.writable(), touch: c.touch() },
                motion: *m,
            })
            .collect::<Vec<_>>();
        // The bounded optional pressure planes belong to these exact
        // admitted contacts, never to raw/predicted samples or another dab.
        let pressures = if rates.pressure_squeeze != 0 {
            Some(contact.iter().map(|(_, c, _)| c.pressure().ok_or(Error::Capture)).collect::<Result<Vec<_>, _>>()?)
        } else {
            None
        };
        stage_flow(layer, owner, source, capacity, &pulses, pressures.as_deref(), rates)?.map(|p| {
            let (prepared, flow) = p.into_parts();
            (prepared, Some(flow))
        })
    } else {
        let pulses = contact
            .iter()
            .map(|(r, c, _)| stroke::Pulse { rect: *r, writable: c.writable(), touch: c.touch() })
            .collect::<Vec<_>>();
        stroke::stage(layer, owner, source, capacity, &pulses, rates)?.map(|p| (p, None))
    };
    let Some((prepared, flow)) = staged else { return Ok(None) };
    let after = prepared.after().projection(expected.captured)?;
    let field = after.film()?;
    let (bx, by, bw, bh) = expected.captured.xywh();
    let at = |x: usize, y: usize| {
        let (x, y) = (x as u32, y as u32);
        if x < bx || y < by || x >= bx + bw || y >= by + bh {
            return None;
        }
        field.cell((x - bx) as usize, (y - by) as usize)
    };
    let (cx, cy, cw, ch) = expected.changed.xywh();
    let (w, h) = extent.size();
    let rendered = renderer
        .region(
            [w as usize, h as usize],
            oil_render::Rect { x: cx as usize, y: cy as usize, w: cw as usize, h: ch as usize },
            at,
        )
        .map_err(Error::Projection)?;
    let r = rendered.rect;
    let roi = Rect::new(extent, r.x as u32, r.y as u32, r.w as u32, r.h as u32)?;
    let raw = prepared.after().projection(roi)?;
    if rendered.rgba.len() != raw.rect().plane_bytes() {
        return Err(Error::Capture);
    }
    Ok(Some(CohortMaterialEdit { prepared, flow, raw, visible: rendered.rgba, work: rendered.work }))
}

#[cfg(test)]
mod scratch_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oil_curing::{Environment, Formulation};
    use crate::oil_transport::{ONE, Stock};
    use crate::oil_transport_planes::{Dab, Tip};
    #[test]
    fn actual_age_path_settled_signed_tangent_and_closed_footprint() {
        let extent = Extent::new(32, 32).unwrap();
        let owner = Owner::new(83, 0, extent, planes::PALETTE_LAYOUT).unwrap();
        let mut book = Layer::empty(owner).unwrap();
        let central = book.index(15, 15).unwrap();
        let mut old = book
            .fresh_supply(Stock::new([4000, 0, 0, 0, 4000]).unwrap(), Formulation::default(), 0.5, 1., 0.5)
            .unwrap();
        let a = book.deposit(book.owner(), &mut old, central, true, 8000).unwrap().cohort;
        book.advance(book.owner(), Environment::default(), 8 * 24).unwrap();
        let mut new =
            book.fresh_supply(Stock::new([0, 4000, 0, 0, 4000]).unwrap(), Formulation::default(), 2., 1., 0.5).unwrap();
        let y = book.deposit(book.owner(), &mut new, central, true, 8000).unwrap().cohort;
        assert_ne!(a, y);
        assert!(book.cell(central).unwrap().fixed().volume() > 0);
        let mask = [255u8; 64];
        let tip = Tip::new(8, &mask).unwrap();
        let dab = |x: f32| ContactDab {
            dab: Dab {
                center: [x, 15.5],
                radius: 3.,
                roundness: 1.,
                angle: 0.,
                alpha: 1.,
                opacity: 1.,
                flip: [false; 2],
            },
            tip,
        };
        let mut renderer = Renderer::default();
        let rates = Rates { drag: ONE / 2, leveling: 0, pickup: 0, deposit: 0, setting: 0, ..Rates::default() };
        let one = [dab(15.5)];
        let b = bounds(extent, &one).unwrap().unwrap();
        let raw = book.projection(b.captured).unwrap();
        assert!(
            cohort_stroke(extent, b, &raw, &book, book.owner(), None, 65535, &one, rates, &mut renderer)
                .unwrap()
                .is_none(),
            "first actual settled pulse has no drag tangent"
        );
        for (dabs, signed) in [([dab(14.5), dab(15.5)], 1i64), ([dab(16.5), dab(15.5)], -1)] {
            let b = bounds(extent, &dabs).unwrap().unwrap();
            let raw = book.projection(b.captured).unwrap();
            let edit = cohort_stroke(extent, b, &raw, &book, book.owner(), None, 65535, &dabs, rates, &mut renderer)
                .unwrap()
                .unwrap();
            let f = edit.flow.as_ref().unwrap();
            assert!(f.moved > 0 && f.edges == 1);
            assert!(f.signed[0] * signed > 0);
            assert_eq!(f.signed[1], 0);
            for id in [a, y] {
                assert_eq!(edit.prepared.after().cohort(id), book.cohort(id));
                assert_eq!(edit.prepared.after().cohort_custody(id), book.cohort_custody(id));
                assert!(f.cohorts.iter().any(|r| r.cohort == id));
            }
            assert_eq!(edit.prepared.after().cell(central).unwrap().fixed(), book.cell(central).unwrap().fixed());
            assert_eq!(edit.prepared.after().custody(), book.custody());
            assert_eq!(edit.raw, edit.prepared.after().projection(edit.raw.rect()).unwrap());
            let recipient = book.index((15i64 + signed) as u32, 15).unwrap();
            assert_eq!(edit.prepared.after().cell_fragments(recipient).unwrap().len(), 2);
            assert!(matches!(
                cohort_stroke(
                    extent,
                    b,
                    &edit.prepared.after().projection(b.captured).unwrap(),
                    &book,
                    book.owner(),
                    None,
                    65535,
                    &dabs,
                    rates,
                    &mut renderer
                ),
                Err(Error::Capture)
            ));
        }
        let level = Rates { drag: 0, leveling: ONE, ..rates };
        let b = bounds(extent, &one).unwrap().unwrap();
        let raw = book.projection(b.captured).unwrap();
        let edit = cohort_stroke(extent, b, &raw, &book, book.owner(), None, 65535, &one, level, &mut renderer)
            .unwrap()
            .unwrap();
        let f = edit.flow.unwrap();
        assert!(f.moved > 0 && f.edges >= 2, "stationary contact enables height leveling, not signed drag");
        assert_eq!(edit.prepared.after().cohorts(), book.cohorts());
        assert_eq!(edit.prepared.after().custody(), book.custody());
    }

    #[test]
    fn native_capture_actual_age_stroke_reuses_renderer_and_refuses_unowned_planes() {
        let extent = Extent::new(32, 32).unwrap();
        let owner = Owner::new(81, 3, extent, planes::PALETTE_LAYOUT).unwrap();
        let mut layer = Layer::empty(owner).unwrap();
        let source = layer
            .fresh_supply(Stock::new([15000, 0, 0, 0, 15000]).unwrap(), Formulation::default(), 0.5, 1.0, 0.5)
            .unwrap();
        let mask = [255u8; 64];
        let tip = Tip::new(8, &mask).unwrap();
        let dabs = (0..6)
            .map(|n| ContactDab {
                dab: Dab {
                    center: [10. + n as f32, 14.],
                    radius: 3.,
                    roundness: 0.5,
                    angle: 0.35,
                    alpha: 0.8,
                    opacity: 0.75,
                    flip: [false; 2],
                },
                tip,
            })
            .collect::<Vec<_>>();
        let b = bounds(extent, &dabs).unwrap().unwrap();
        let before = layer.projection(b.captured).unwrap();
        let mut renderer = Renderer::default();
        let rates = Rates { pickup: 0, deposit: ONE / 2, drag: 0, leveling: 0, setting: 0, ..Rates::default() };
        let edit =
            cohort_stroke(extent, b, &before, &layer, layer.owner(), Some(&source), 60000, &dabs, rates, &mut renderer)
                .unwrap()
                .unwrap();
        assert_eq!(edit.visible.len(), edit.raw.rect().plane_bytes());
        assert!(edit.visible.as_chunks::<4>().0.iter().any(|&[_, _, _, a]| a > 0));
        assert!(edit.work.output_pixels > 0);
        assert!(edit.flow.is_none(), "contact-only Stage3 route has no flow receipt");
        assert_eq!(edit.raw, edit.prepared.after().projection(edit.raw.rect()).unwrap());
        assert_eq!(edit.prepared.after().owner().revision(), owner.revision() + 1);
        assert!(layer.fragments().is_empty());
        assert!(matches!(
            cohort_stroke(
                extent,
                b,
                &edit.prepared.after().projection(b.captured).unwrap(),
                &layer,
                owner,
                Some(&source),
                60000,
                &dabs,
                rates,
                &mut renderer
            ),
            Err(Error::Capture)
        ));
        let mut source = source;
        edit.prepared.commit_state(&mut layer, Some(&mut source)).unwrap();
        layer.advance(layer.owner(), Environment::default(), 8 * 48).unwrap();
        let new = layer
            .fresh_supply(Stock::new([0, 15000, 0, 0, 15000]).unwrap(), Formulation::default(), 2.0, 1.0, 0.5)
            .unwrap();
        let b2 = layer.projection(b.captured).unwrap();
        let rates2 = Rates { pickup: ONE / 3, deposit: ONE / 2, drag: 0, leveling: 0, setting: 0, ..Rates::default() };
        let edit2 =
            cohort_stroke(extent, b, &b2, &layer, layer.owner(), Some(&new), 60000, &dabs, rates2, &mut renderer)
                .unwrap()
                .unwrap();
        assert_eq!(edit2.prepared.after().cohorts().len(), 2);
        assert_eq!(edit2.prepared.after().custody().fixed, layer.custody().fixed);
        assert!(edit2.prepared.receipt().picked > 0);
        assert!(edit2.prepared.receipt().deposited > 0);
        assert!(
            edit2
                .prepared
                .after()
                .fragments()
                .windows(2)
                .any(|f| f[0].cell() == f[1].cell() && f[0].cohort() != f[1].cohort())
        );
        assert_ne!(edit2.visible, edit.visible);
    }
}
