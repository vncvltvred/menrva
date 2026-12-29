//! One bounded, pixel-sized material stroke, against a captured native owner.
//! The caller supplies settled, real native dabs and an explicitly funded load.
//! A stroke is an all-or-nothing edit: no material source is inferred from RGB.
use crate::{
    oil_render::{self, Renderer},
    oil_transport::{self as t, BrushLoad, Cell, Film, Rates, Report},
    oil_transport_planes::{self as planes, Dab, Extent, Rect, Region, Tip},
};

pub(crate) mod cohort_path;
#[cfg(test)]
mod no_contact_tests;
pub(crate) mod paper;
mod relief;
#[cfg(test)]
mod relief_tests;
#[cfg(test)]
mod scratch_tests;
#[cfg(test)]
mod shared_flow_tests;
#[cfg(test)]
mod squeeze_tests;

const MAX_DABS: usize = 512;
const MAX_CONTACT_CELLS: usize = 1_048_576;
#[derive(Clone, Copy)]
pub(crate) struct ContactDab<'a> {
    pub dab: Dab,
    pub tip: Tip<'a>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Bounds {
    pub changed: Rect,
    pub captured: Rect,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Error {
    Bounds,
    Budget,
    Transport,
    Projection(oil_render::Error),
    Custody,
    Capture,
}

fn rect(extent: Extent, x0: u32, y0: u32, x1: u32, y1: u32) -> Result<Rect, Error> {
    let w = x1.checked_sub(x0).ok_or(Error::Bounds)?;
    let h = y1.checked_sub(y0).ok_or(Error::Bounds)?;
    Rect::new(extent, x0, y0, w, h).map_err(|_| Error::Bounds)
}
fn edges(r: Rect) -> [u32; 4] {
    let (x, y, w, h) = r.xywh();
    [x, y, x + w, y + h]
}
fn grow(extent: Extent, r: Rect, n: u32) -> Result<Rect, Error> {
    let (w, h) = extent.size();
    let [x, y, x1, y1] = edges(r);
    rect(extent, x.saturating_sub(n), y.saturating_sub(n), x1.saturating_add(n).min(w), y1.saturating_add(n).min(h))
}
/// Preview and commit both use this exact native pixel footprint. Refuse an
/// oversized stroke atomically; never rescale or crop the material at a guessed
/// internal ROI boundary. Two cells of halo cover render normal evaluation.
pub(crate) fn bounds(extent: Extent, dabs: &[ContactDab<'_>]) -> Result<Option<Bounds>, Error> {
    if dabs.len() > MAX_DABS {
        return Err(Error::Budget);
    }
    let mut area = 0usize;
    let mut union: Option<[u32; 4]> = None;
    for d in dabs {
        let Some(roi) = planes::dab_roi(extent, d.dab).map_err(|_| Error::Bounds)? else { continue };
        area = area.checked_add(roi.pixels()).ok_or(Error::Budget)?;
        if area > MAX_CONTACT_CELLS {
            return Err(Error::Budget);
        }
        let [x, y, x1, y1] = edges(roi);
        union = Some(match union {
            None => [x, y, x1, y1],
            Some([a, b, c, e]) => [a.min(x), b.min(y), c.max(x1), e.max(y1)],
        });
    }
    let Some([x, y, x1, y1]) = union else { return Ok(None) };
    let changed = rect(extent, x, y, x1, y1)?;
    Ok(Some(Bounds { changed, captured: grow(extent, changed, 2)? }))
}

pub(crate) struct MaterialEdit {
    pub raw: Region,
    pub visible: Vec<u8>,
    pub load_after: BrushLoad,
    pub report: Report,
    pub work: oil_render::Work,
}
/// Reconstruct ONLY the captured exact raw planes. Each accepted dab has a
/// compact synchronous transport pulse with explicitly bounded mobility,
/// finite brush stock, and actual shape/opacity. Output includes its unchanged
/// adjacent data cells and refreshed relief halo to commit as one native step.
pub(crate) fn stroke(
    extent: Extent,
    expected: Bounds,
    capture: Region,
    dabs: &[ContactDab<'_>],
    brush: BrushLoad,
    rates: Rates,
    renderer: &mut Renderer,
) -> Result<Option<MaterialEdit>, Error> {
    stroke_with_paper(extent, expected, capture, dabs, brush, rates, renderer, None)
}
pub(crate) fn stroke_with_paper(
    extent: Extent,
    expected: Bounds,
    capture: Region,
    dabs: &[ContactDab<'_>],
    brush: BrushLoad,
    rates: Rates,
    renderer: &mut Renderer,
    paper: Option<&paper::PaperContact>,
) -> Result<Option<MaterialEdit>, Error> {
    let mut scratch = t::PulseScratch::default();
    stroke_with_paper_using(
        extent,
        expected,
        capture,
        dabs,
        brush,
        rates,
        renderer,
        paper,
        |field, brush, contact, pressure, rates| {
            field.step_with_pressure(brush, contact, pressure, rates, &mut scratch)
        },
    )
}
/// Opt-in frozen native relief contact, independent of the static paper gate.
/// Existing public(crate) path wrappers retain their original neutral setting.
pub(crate) fn stroke_with_relief(
    extent: Extent,
    expected: Bounds,
    capture: Region,
    dabs: &[ContactDab<'_>],
    brush: BrushLoad,
    rates: Rates,
    renderer: &mut Renderer,
    paper: Option<&paper::PaperContact>,
    relief_strength: u16,
) -> Result<Option<MaterialEdit>, Error> {
    let mut scratch = t::PulseScratch::default();
    stroke_with_support_using(
        extent,
        expected,
        capture,
        dabs,
        brush,
        rates,
        renderer,
        paper,
        relief_strength,
        |field, brush, contact, pressure, rates| {
            field.step_with_pressure(brush, contact, pressure, rates, &mut scratch)
        },
    )
}
// One native capture/contact/projection path. The immutable fresh-allocation
// kernel can drive this exact path in tests; production uses stroke-local
// scratch only. Neither strategy can change admitted dabs or the halo.
fn stroke_with_paper_using<F>(
    extent: Extent,
    expected: Bounds,
    capture: Region,
    dabs: &[ContactDab<'_>],
    brush: BrushLoad,
    rates: Rates,
    renderer: &mut Renderer,
    paper: Option<&paper::PaperContact>,
    pulse: F,
) -> Result<Option<MaterialEdit>, Error>
where
    F: for<'a> FnMut(&mut Film, &mut BrushLoad, t::Contact<'a>, Option<&'a [u16]>, Rates) -> Result<Report, t::Error>,
{
    stroke_with_support_using(extent, expected, capture, dabs, brush, rates, renderer, paper, 0, pulse)
}
fn stroke_with_support_using<F>(
    extent: Extent,
    expected: Bounds,
    capture: Region,
    dabs: &[ContactDab<'_>],
    mut brush: BrushLoad,
    rates: Rates,
    renderer: &mut Renderer,
    paper: Option<&paper::PaperContact>,
    relief_strength: u16,
    mut pulse: F,
) -> Result<Option<MaterialEdit>, Error>
where
    F: for<'a> FnMut(&mut Film, &mut BrushLoad, t::Contact<'a>, Option<&'a [u16]>, Rates) -> Result<Report, t::Error>,
{
    if bounds(extent, dabs)? != Some(expected) || capture.rect() != expected.captured {
        return Err(Error::Capture);
    }
    if !rates.valid() {
        return Err(Error::Transport);
    }
    let (bx, by, bw, bh) = capture.rect().xywh();
    let source = capture.film().map_err(|_| Error::Capture)?;
    let relief = relief::Surface::from_film(capture.rect(), &source, relief_strength).map_err(|_| Error::Transport)?;
    let conserved = source.totals(&brush);
    let mut cells = source.cells().to_vec();
    let mut previous: Option<[f32; 2]> = None;
    let mut aggregate = Report::default();
    for item in dabs {
        let Some(roi) = planes::dab_roi(extent, item.dab).map_err(|_| Error::Bounds)? else { continue };
        let (x, y, w, h) = roi.xywh();
        let tangent = previous.map_or([0., 0.], |p| [item.dab.center[0] - p[0], item.dab.center[1] - p[1]]);
        previous = Some(item.dab.center);
        let motion = item.tip.drag_motion(tangent).map_err(|_| Error::Transport)?;
        let allowed = vec![true; roi.pixels()]; // native owner explicitly refuses even partial selections
        let mut contact = planes::raster_contact_with_pressure(
            extent,
            roi,
            item.dab,
            item.tip,
            &allowed,
            motion,
            rates.pressure_squeeze != 0,
        )
        .map_err(|_| Error::Transport)?;
        if let Some(p) = paper {
            p.apply_for_tip(roi, &mut contact, item.tip).map_err(|_| Error::Transport)?;
        }
        if let Some(surface) = &relief {
            surface.apply(roi, &mut contact, item.tip).map_err(|_| Error::Transport)?;
        }
        // No actual brush contact: do not turn a wholly inhibited dab into
        // an unsolicited passive leveling event. The original trajectory
        // still supplies tangent for subsequent dabs. Partially touched
        // ROIs retain their exact existing local transport and halo.
        if !contact.has_effective_touch() {
            continue;
        }
        let offset = |cx: u32, cy: u32| ((cy - by) * bw + (cx - bx)) as usize;
        let mut patch = Vec::with_capacity(roi.pixels());
        for cy in y..y + h {
            for cx in x..x + w {
                patch.push(*cells.get(offset(cx, cy)).ok_or(Error::Capture)?);
            }
        }
        let mut field = Film::from_cells(w as usize, h as usize, patch).map_err(|_| Error::Transport)?;
        let report = pulse(&mut field, &mut brush, contact.contact(), contact.pressure(), rates)
            .map_err(|_| Error::Transport)?;
        aggregate.moved += report.moved;
        aggregate.flux_edges += report.flux_edges;
        aggregate.picked += report.picked;
        aggregate.deposited += report.deposited;
        aggregate.fixed += report.fixed;
        for cy in y..y + h {
            for cx in x..x + w {
                let src = ((cy - y) * w + (cx - x)) as usize;
                *cells.get_mut(offset(cx, cy)).ok_or(Error::Capture)? =
                    *field.cells().get(src).ok_or(Error::Transport)?;
            }
        }
    }
    let updated = Film::from_cells(bw as usize, bh as usize, cells).map_err(|_| Error::Transport)?;
    if updated.totals(&brush) != conserved {
        return Err(Error::Custody);
    }
    if updated == source {
        return Ok(None);
    }
    let (cx, cy, cw, ch) = expected.changed.xywh();
    let (w, h) = extent.size();
    let at = |x: usize, y: usize| -> Option<Cell> {
        let (x, y) = (x as u32, y as u32);
        if x < bx || y < by || x >= bx + bw || y >= by + bh {
            return None;
        }
        updated.cell((x - bx) as usize, (y - by) as usize)
    };
    let rendered = renderer
        .region(
            [w as usize, h as usize],
            oil_render::Rect { x: cx as usize, y: cy as usize, w: cw as usize, h: ch as usize },
            at,
        )
        .map_err(Error::Projection)?;
    let r = rendered.rect;
    let region_rect = Rect::new(extent, r.x as u32, r.y as u32, r.w as u32, r.h as u32).map_err(|_| Error::Bounds)?;
    let mut data = Vec::with_capacity(region_rect.pixels());
    for y in r.y..r.y + r.h {
        for x in r.x..r.x + r.w {
            data.push(at(x, y).ok_or(Error::Capture)?);
        }
    }
    let field = Film::from_cells(r.w, r.h, data).map_err(|_| Error::Transport)?;
    let raw = Region::of_film(region_rect, &field).map_err(|_| Error::Transport)?;
    Ok(Some(MaterialEdit { raw, visible: rendered.rgba, load_after: brush, report: aggregate, work: rendered.work }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oil_transport::Stock;
    #[test]
    fn actual_path_custody_and_bounded_halo() {
        let extent = Extent::new(64, 64).unwrap();
        let mask = [255; 64 * 64];
        let tip = Tip::new(64, &mask).unwrap();
        let dabs: Vec<_> = (0..10)
            .map(|n| ContactDab {
                dab: Dab {
                    center: [22. + n as f32, 28.],
                    radius: 6.,
                    roundness: 1.,
                    angle: 0.,
                    alpha: 0.8,
                    opacity: 1.,
                    flip: [false; 2],
                },
                tip,
            })
            .collect();
        let b = bounds(extent, &dabs).unwrap().unwrap();
        let (x, y, w, h) = b.captured.xywh();
        assert!(x < 22 && y < 28);
        let empty = Region::of_film(b.captured, &Film::empty(w as usize, h as usize).unwrap()).unwrap();
        let brush = BrushLoad::new(100_000, Stock::new([50_000, 0, 0, 0, 50_000]).unwrap()).unwrap();
        let rates = Rates {
            deposit: t::ONE / 2,
            drag: t::ONE / 4,
            pickup: t::ONE / 8,
            leveling: t::ONE / 6,
            ..Rates::default()
        };
        let edit = stroke(extent, b, empty.clone(), &dabs, brush, rates, &mut Renderer::default()).unwrap().unwrap();
        assert_eq!(edit.raw.custody().with_brush(edit.load_after), empty.custody().with_brush(brush));
        assert!(edit.report.deposited > 0 && edit.report.picked > 0 && edit.report.moved > 0);
        assert!(edit.visible.as_chunks::<4>().0.iter().any(|&[_, _, _, a]| a > 0));
        assert_eq!(edit.visible.len(), edit.raw.rect().plane_bytes());
        assert!(edit.work.output_pixels > 0);
    }
    #[test]
    #[ignore = "needs original local CIE D65 and CIE1931 2 degree files via PROCRAFT_PIGMENT_D65_CSV and PROCRAFT_PIGMENT_CMF_CSV"]
    fn actual_wet_spectral_path_same_real_stock_and_receipt_different_full_band_pixels() {
        let [a, b] = oil_render::spectral_fixture_pair();
        let extent = Extent::new(64, 64).unwrap();
        let mask = [255; 64 * 64];
        let tip = Tip::new(64, &mask).unwrap();
        let dabs: Vec<_> = (0..8)
            .map(|n| ContactDab {
                dab: Dab {
                    center: [26. + n as f32, 29.],
                    radius: 6.,
                    roundness: 1.,
                    angle: 0.,
                    alpha: 1.,
                    opacity: 1.,
                    flip: [false; 2],
                },
                tip,
            })
            .collect();
        let bounds = bounds(extent, &dabs).unwrap().unwrap();
        let (_, _, w, h) = bounds.captured.xywh();
        let initial = Region::of_film(bounds.captured, &Film::empty(w as usize, h as usize).unwrap()).unwrap();
        let brush = BrushLoad::new(5_000_000, Stock::new([2_000_000, 0, 0, 0, 500_000]).unwrap()).unwrap();
        let rates = Rates { deposit: t::ONE, ..Rates::default() };
        let mut first = Renderer::for_palette(a.clone());
        let one = stroke(extent, bounds, initial.clone(), &dabs, brush, rates, &mut first).unwrap().unwrap();
        let mut second = Renderer::for_palette(b.clone());
        let two = stroke(extent, bounds, initial.clone(), &dabs, brush, rates, &mut second).unwrap().unwrap();
        assert!(one.report.deposited > 0);
        assert_eq!(one.raw, two.raw);
        assert_eq!(one.load_after, two.load_after);
        assert_eq!(one.report, two.report);
        assert_eq!(one.raw.custody().with_brush(one.load_after), initial.custody().with_brush(brush));
        assert_eq!(two.raw.custody().with_brush(two.load_after), initial.custody().with_brush(brush));
        assert!(one.work.full_spectral && two.work.full_spectral);
        assert!(one.work.evaluations > 0 && two.work.evaluations > 0);
        assert_ne!(
            one.visible, two.visible,
            "actual post-contact native render must distinguish the two exact spectra"
        );
        let old = stroke(extent, bounds, initial, &dabs, brush, rates, &mut Renderer::default()).unwrap().unwrap();
        assert_eq!(old.raw, one.raw);
        assert!(!old.work.full_spectral);
        assert_ne!(old.visible, one.visible);
    }

    #[test]
    fn oversized_path_refuses_no_partial_deposit() {
        let extent = Extent::new(1024, 1024).unwrap();
        let mask = [255; 4];
        let tip = Tip::new(2, &mask).unwrap();
        let dabs = [
            ContactDab {
                dab: Dab {
                    center: [10., 20.],
                    radius: 6.,
                    roundness: 1.,
                    angle: 0.,
                    alpha: 1.,
                    opacity: 1.,
                    flip: [false; 2],
                },
                tip,
            },
            ContactDab {
                dab: Dab {
                    center: [900., 20.],
                    radius: 6.,
                    roundness: 1.,
                    angle: 0.,
                    alpha: 1.,
                    opacity: 1.,
                    flip: [false; 2],
                },
                tip,
            },
        ];
        assert_eq!(bounds(extent, &dabs), Err(Error::Bounds));
    }
}

pub(crate) struct FullSetting {
    pub planes: planes::RawPlanes,
    pub visible: Vec<u8>,
    pub fixed: u64,
    #[cfg(test)]
    pub spectral_work: Option<crate::spectral_palette::OperationWork>,
}
fn tiles(extent: Extent) -> impl Iterator<Item = Result<Rect, Error>> {
    let (w, h) = extent.size();
    (0..h).step_by(256).flat_map(move |y| {
        (0..w)
            .step_by(256)
            .map(move |x| Rect::new(extent, x, y, (w - x).min(256), (h - y).min(256)).map_err(|_| Error::Bounds))
    })
}
fn render_rect(r: Rect) -> oil_render::Rect {
    let (x, y, w, h) = r.xywh();
    oil_render::Rect { x: x as usize, y: y as usize, w: w as usize, h: h as usize }
}
/// Check the whole patch before writing any row. A projected tile's halo
/// may exceed the 256-pixel limit on transport rectangles.
fn copy_rows<T: Copy>(width: usize, dst: &mut [T], r: oil_render::Rect, src: &[T]) -> Result<(), Error> {
    if width == 0
        || !dst.len().is_multiple_of(width)
        || r.w == 0
        || r.h == 0
        || r.x.checked_add(r.w).is_none_or(|right| right > width)
        || r.y.checked_add(r.h).is_none_or(|bottom| bottom > dst.len() / width)
        || r.w.checked_mul(r.h) != Some(src.len())
    {
        return Err(Error::Bounds);
    }
    for (i, row) in src.chunks_exact(r.w).enumerate() {
        let start = (r.y + i) * width + r.x;
        dst.get_mut(start..start + r.w).ok_or(Error::Bounds)?.copy_from_slice(row);
    }
    Ok(())
}
fn patch_rows(full_width: u32, dst: &mut [u8], r: oil_render::Rect, bytes: &[u8]) -> Result<(), Error> {
    let (dst, dst_tail) = dst.as_chunks_mut::<4>();
    let (src, src_tail) = bytes.as_chunks::<4>();
    if !dst_tail.is_empty() || !src_tail.is_empty() {
        return Err(Error::Bounds);
    }
    copy_rows(full_width as usize, dst, r, src)
}
/// The exact separately selected sample target's integer gain for one
/// admitted stock channel. Used by both preflight and actual publication;
/// no rounded UI fraction or optical approximation can decide a no-op.
pub(crate) fn setting_gain(mobile: u32, fixed: u32, target_q16: u16) -> u32 {
    let goal = (u64::from(mobile) + u64::from(fixed)) * u64::from(target_q16) / 65535;
    goal.saturating_sub(u64::from(fixed)).min(u64::from(mobile)) as u32
}

/// Apply an explicit model-derived absolute network target to the actual
/// mobile/fixed carrier, never interpret a display color as material. Setting
/// is monotone, idempotent at the same target and conserves every channel.
/// This is a proposed setting event, not a stored chemical time history.
pub(crate) fn setting(
    extent: Extent,
    raw: &[Vec<u8>],
    target_q16: u16,
    renderer: &mut Renderer,
) -> Result<Option<FullSetting>, Error> {
    let before = planes::validate_full(extent, raw).map_err(|_| Error::Capture)?;
    let (w, h) = extent.size();
    let mut new = planes::empty_full(extent);
    let mut cells = vec![Cell::default(); extent.pixels()];
    let mut fixed = 0u64;
    for tile in tiles(extent) {
        let r = tile?;
        let (_, _, rw, rh) = r.xywh();
        let region = planes::extract(extent, r, raw).map_err(|_| Error::Capture)?;
        let f = region.film().map_err(|_| Error::Capture)?;
        let mut out = Vec::with_capacity(r.pixels());
        for c in f.cells() {
            let mut mobile = c.mobile().units();
            let mut old_fixed = c.fixed().units();
            for (m, f) in mobile.iter_mut().zip(&mut old_fixed) {
                let add = setting_gain(*m, *f, target_q16);
                *m -= add;
                *f += add;
                fixed += u64::from(add);
            }
            out.push(
                Cell::new(
                    t::Stock::new(mobile).map_err(|_| Error::Transport)?,
                    t::Stock::new(old_fixed).map_err(|_| Error::Transport)?,
                )
                .map_err(|_| Error::Transport)?,
            );
        }
        copy_rows(w as usize, &mut cells, render_rect(r), &out)?;
        let f = Film::from_cells(rw as usize, rh as usize, out).map_err(|_| Error::Transport)?;
        let region = Region::of_film(r, &f).map_err(|_| Error::Transport)?;
        for (dst, src) in new.iter_mut().zip(region.planes()) {
            patch_rows(w, dst, render_rect(r), src)?;
        }
    }
    if fixed == 0 {
        return Ok(None);
    }
    let after = planes::validate_full(extent, &new).map_err(|_| Error::Custody)?;
    for ((m0, f0), (m1, f1)) in
        before.mobile.into_iter().zip(before.fixed).zip(after.mobile.into_iter().zip(after.fixed))
    {
        if m0 + f0 != m1 + f1 || f1 < f0 {
            return Err(Error::Custody);
        }
    }
    let mut visible = vec![0; extent.plane_bytes()];
    let mut memo = renderer.projection_operation();
    for tile in tiles(extent) {
        let r = tile?;
        let rendered = renderer
            .region_in_operation(
                [w as usize, h as usize],
                render_rect(r),
                |x, y| cells.get(y * w as usize + x).copied(),
                &mut memo,
            )
            .map_err(Error::Projection)?;
        patch_rows(w, &mut visible, rendered.rect, &rendered.rgba)?;
    }
    Ok(Some(FullSetting {
        planes: new,
        visible,
        fixed,
        #[cfg(test)]
        spectral_work: memo.as_ref().map(crate::spectral_palette::ProjectionOperation::work),
    }))
}

#[cfg(test)]
mod setting_tests {
    use super::*;
    #[test]
    #[ignore = "needs original local CIE D65 and CIE1931 2 degree files via PROCRAFT_PIGMENT_D65_CSV and PROCRAFT_PIGMENT_CMF_CSV"]
    fn actual_native_setting_spectral_budget_refuses_before_raw_or_visible_publication() {
        let [palette, _] = oil_render::spectral_fixture_pair();
        let extent = Extent::new(100, 100).unwrap();
        let r = Rect::new(extent, 0, 0, 100, 100).unwrap();
        let cells = (0..10000)
            .map(|n| Cell::new(t::Stock::new([n + 2, 0, 0, 0, 0]).unwrap(), t::Stock::EMPTY).unwrap())
            .collect();
        let source = Region::of_film(r, &Film::from_cells(100, 100, cells).unwrap()).unwrap();
        let snapshot = source.planes().clone();
        let mut renderer = Renderer::for_palette(palette);
        let rejected = setting(extent, &snapshot, 32768, &mut renderer);
        assert!(matches!(
            rejected,
            Err(Error::Projection(oil_render::Error::Spectral(crate::spectral_palette::Error::WorkBudget)))
        ));
        assert_eq!(source.planes(), &snapshot);
        let extent = Extent::new(1, 1).unwrap();
        let r = Rect::new(extent, 0, 0, 1, 1).unwrap();
        let c = Cell::new(t::Stock::new([8192, 0, 0, 0, 0]).unwrap(), t::Stock::EMPTY).unwrap();
        let source = Region::of_film(r, &Film::from_cells(1, 1, vec![c]).unwrap()).unwrap();
        let edit = setting(extent, source.planes(), 32768, &mut renderer).unwrap().unwrap();
        assert_eq!(edit.fixed, 4096);
        let after = planes::validate_full(extent, &edit.planes).unwrap();
        assert_eq!(after.fixed[0] + after.mobile[0], 8192);
        assert!(edit.visible[3] > 0);
    }

    #[test]
    #[ignore = "needs original local CIE D65 and CIE1931 files"]
    fn actual_full_setting_reuses_exact_colliding_spectra_across_tiles() -> Result<(), Error> {
        let [palette, _] = oil_render::spectral_fixture_pair();
        let extent = Extent::new(512, 4).unwrap();
        let mut raw = planes::empty_full(extent);
        let input = |x: usize| if x.is_multiple_of(2) { [1000, 0, 0, 0, 500] } else { [9192, 0, 0, 0, 500] };
        for tile in tiles(extent) {
            let r = tile?;
            let (x, _, w, h) = r.xywh();
            let cells = (0..w as usize * h as usize)
                .map(|i| {
                    Cell::new(t::Stock::new(input(x as usize + i % w as usize)).unwrap(), t::Stock::EMPTY).unwrap()
                })
                .collect();
            let part = Region::of_film(r, &Film::from_cells(w as usize, h as usize, cells).unwrap()).unwrap();
            for (dst, src) in raw.iter_mut().zip(part.planes()) {
                patch_rows(512, dst, render_rect(r), src)?;
            }
        }
        let source = planes::validate_full(extent, &raw).unwrap();
        let mut optimized = Renderer::for_palette(palette.clone());
        let edit = setting(extent, &raw, 32768, &mut optimized).unwrap().unwrap();
        let actual = edit.spectral_work.unwrap();
        assert_eq!((actual.unique_spectra, actual.evaluations, actual.operation_hits), (2, 2, 2));
        let after = planes::validate_full(extent, &edit.planes).unwrap();
        for i in 0..t::CHANNELS {
            assert_eq!(source.mobile[i] + source.fixed[i], after.mobile[i] + after.fixed[i]);
        }
        // Independently use the exact untouched normal per-region entry on
        // both tiles, including true halo samples. Same geometry/stock,
        // original direct-map reuse causes one extra collision evaluation.
        let cell = |x: usize, _| {
            let total = input(x);
            let fixed = total.map(|q| (u64::from(q) * 32768 / 65535) as u32);
            let mobile = std::array::from_fn(|i| total[i] - fixed[i]);
            Some(Cell::new(t::Stock::new(mobile).unwrap(), t::Stock::new(fixed).unwrap()).unwrap())
        };
        let mut old = Renderer::for_palette(palette);
        let mut old_solves = 0;
        for x in [0, 256] {
            let r = old.region([512, 4], oil_render::Rect { x, y: 0, w: 256, h: 4 }, cell).unwrap();
            old_solves += r.work.evaluations;
            for y in r.rect.y..r.rect.y + r.rect.h {
                let start = (y * 512 + r.rect.x) * 4;
                let source = (y - r.rect.y) * r.rect.w * 4;
                assert_eq!(&edit.visible[start..start + r.rect.w * 4], &r.rgba[source..source + r.rect.w * 4]);
            }
        }
        assert_eq!(old_solves, 3);
        Ok(())
    }

    #[test]
    fn setting_rejects_partial_rows_before_writing_and_accepts_a_full_halo() {
        let r = oil_render::Rect { x: 1, y: 1, w: 258, h: 2 };
        let mut dst = vec![7; 260 * 3 * 4];
        let original = dst.clone();
        let data = vec![19; 258 * 2 * 4];
        for bad in [oil_render::Rect { x: 3, ..r }, oil_render::Rect { y: usize::MAX, ..r }] {
            assert_eq!(patch_rows(260, &mut dst, bad, &data), Err(Error::Bounds));
        }
        for n in [data.len() - 1, data.len() - 4] {
            assert_eq!(patch_rows(260, &mut dst, r, &data[..n]), Err(Error::Bounds));
        }
        assert_eq!(dst, original);
        assert_eq!(patch_rows(260, &mut dst, r, &data), Ok(()));
        for (i, pixel) in dst.as_chunks::<4>().0.iter().enumerate() {
            let inside = i >= 260 && (1..259).contains(&(i % 260));
            assert_eq!(*pixel, [if inside { 19 } else { 7 }; 4]);
        }
    }

    #[test]
    fn actual_absolute_setting_is_conserved_idempotent_and_changes_render() {
        let extent = Extent::new(20, 20).unwrap();
        let r = Rect::new(extent, 0, 0, 20, 20).unwrap();
        let c = Cell::new(t::Stock::new([1000, 0, 33, 0, 700]).unwrap(), t::Stock::EMPTY).unwrap();
        let field = Film::from_cells(20, 20, vec![c; 400]).unwrap();
        let source = Region::of_film(r, &field).unwrap();
        let mut renderer = Renderer::default();
        let edit = setting(extent, source.planes(), 32768, &mut renderer).unwrap().unwrap();
        assert_eq!(edit.fixed, 866u64 * 400);
        assert_eq!(edit.visible.len(), extent.plane_bytes());
        let stock = planes::validate_full(extent, &edit.planes).unwrap();
        for i in 0..t::CHANNELS {
            assert_eq!(stock.fixed[i] + stock.mobile[i], source.custody().mobile[i]);
        }
        assert!(setting(extent, &edit.planes, 32768, &mut renderer).unwrap().is_none());
        assert!(setting(extent, &edit.planes, 100, &mut renderer).unwrap().is_none());
        let fully = setting(extent, &edit.planes, 65535, &mut renderer).unwrap().unwrap();
        assert!(planes::validate_full(extent, &fully.planes).unwrap().mobile.iter().all(|&n| n == 0));
        assert_ne!(fully.visible, edit.visible);
    }
}
