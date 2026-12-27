//! Exact native contact/stock fixtures. The controlled raster isolates
//! load from geometry; a separate real continuous brush fixture verifies
//! the same adapter with articulated native lobes.
use super::*;
use crate::oil_curing::{Environment, Formulation};
use crate::oil_curing_cohorts::Layer;
use crate::oil_transport::{CELL_CAP, Motion, ONE, Stock};
use crate::oil_transport_planes::Owner;

struct Shape {
    load: Option<f64>,
    uniform: bool,
}
impl planes::AnalyticContact for Shape {
    fn raster(&self, _center: [f64; 2], _radius: f64, r: Rect) -> Result<Vec<f32>, planes::Error> {
        let (x, y, w, _) = r.xywh();
        Ok((0..r.pixels())
            .map(|i| if self.uniform || (x + i as u32 % w, y + i as u32 / w) == (4, 4) { 1. } else { 0. })
            .collect())
    }
    fn normal_load(&self) -> Option<f64> {
        self.load
    }
}
fn dab(tip: Tip<'_>) -> ContactDab<'_> {
    ContactDab {
        dab: Dab {
            center: [4.5, 4.5],
            radius: 0.5,
            roundness: 1.,
            angle: 0.,
            alpha: 1.,
            opacity: 1.,
            flip: [false; 2],
        },
        tip,
    }
}
fn stock(n: u32, blue: bool) -> Stock {
    Stock::new(if blue { [0, n / 2, 0, 0, n - n / 2] } else { [n / 2, 0, 0, 0, n - n / 2] }).unwrap()
}
fn cell_at(r: &Region, x: u32, y: u32) -> Cell {
    let (a, b, _, _) = r.rect().xywh();
    r.film().unwrap().cell((x - a) as usize, (y - b) as usize).unwrap()
}
fn book(extent: Extent, ridge: bool) -> Layer {
    let mut l = Layer::empty(Owner::new(912, 0, extent, planes::PALETTE_LAYOUT).unwrap()).unwrap();
    if ridge {
        let mut s = l.fresh_supply(stock(1024, false), Formulation::default(), 0.5, 1., 0.5).unwrap();
        l.deposit(l.owner(), &mut s, l.index(4, 4).unwrap(), true, 1024).unwrap();
        l.advance(l.owner(), Environment::default(), 8 * 24).unwrap();
        let c = l.cell(l.index(4, 4).unwrap()).unwrap();
        assert_eq!(c.height(), 1024);
        assert!(c.fixed().volume() > 0);
    }
    l
}
fn recipe() -> Rates {
    Rates { deposit: ONE, ..Rates::default() }
}

#[test]
fn native_relief_skims_old_mobile_and_fixed_ridge_in_both_live_paths() {
    let extent = Extent::new(9, 9).unwrap();
    let l = book(extent, true);
    let previous = l.encode();
    let s = l.fresh_supply(stock(900, true), Formulation::default(), 0.5, 1., 0.5).unwrap();
    let brush = BrushLoad::new(CELL_CAP, stock(900, true)).unwrap();
    let low = Shape { load: Some(0.2), uniform: true };
    let high = Shape { load: Some(0.9), uniform: true };
    let full = Shape { load: Some(1.), uniform: true };
    let dabs = [dab(Tip::continuous(&low))];
    let b = bounds(extent, &dabs).unwrap().unwrap();
    assert_eq!(planes::dab_roi(extent, dabs[0].dab).unwrap().unwrap().xywh(), (3, 3, 3, 3));
    let raw = l.projection(b.captured).unwrap();
    let old = cell_at(&raw, 4, 4);
    assert_eq!(old.height(), 1024);
    for (shape, strength, ridge_add, valley_add) in
        [(&low, 0, 100, 100), (&low, ONE, 900, 0), (&high, ONE, 100, 100), (&full, ONE, 100, 100)]
    {
        let dabs = [dab(Tip::continuous(shape))];
        let a = stroke_with_relief(
            extent,
            b,
            raw.clone(),
            &dabs,
            brush,
            recipe(),
            &mut Renderer::default(),
            None,
            strength,
        )
        .unwrap()
        .unwrap();
        let c = cohort_path::cohort_stroke_with_relief(
            extent,
            b,
            &raw,
            &l,
            l.owner(),
            Some(&s),
            CELL_CAP,
            &dabs,
            recipe(),
            &mut Renderer::default(),
            None,
            strength,
        )
        .unwrap()
        .unwrap();
        assert_eq!(a.report.deposited, 900);
        assert_eq!(c.prepared.receipt().deposited, 900);
        assert_eq!(c.prepared.receipt().introduced, stock(900, true).units());
        assert_eq!(c.prepared.receipt().returned_fresh, [0; 5]);
        assert_eq!(a.load_after.stock(), Stock::EMPTY);
        assert_eq!((a.report.moved, a.report.picked, a.report.fixed), (0, 0, 0));
        assert_eq!(c.prepared.after().clock(), l.clock());
        assert_eq!(c.prepared.after().cohort(l.fragments()[0].cohort()), l.cohort(l.fragments()[0].cohort()));
        assert_eq!(
            c.prepared.after().cohort_custody(l.fragments()[0].cohort()),
            l.cohort_custody(l.fragments()[0].cohort())
        );
        assert_eq!(c.prepared.after().custody().fixed, l.custody().fixed);
        assert_eq!(a.raw, c.raw);
        assert_eq!(a.visible, c.visible);
        assert_eq!(cell_at(&a.raw, 4, 4).height(), 1024 + ridge_add);
        assert_eq!(cell_at(&a.raw, 4, 4).fixed(), old.fixed());
        for (x, y) in [(3, 3), (4, 3), (5, 3), (3, 4), (5, 4), (3, 5), (4, 5), (5, 5)] {
            assert_eq!(cell_at(&a.raw, x, y).height(), valley_add);
        }
        assert_eq!(
            a.raw.custody().with_brush(a.load_after),
            l.projection(a.raw.rect()).unwrap().custody().with_brush(brush)
        );
        assert_eq!(c.raw, c.prepared.after().projection(c.raw.rect()).unwrap());
        assert_eq!(l.encode(), previous);
        let neutral =
            stroke(extent, b, raw.clone(), &dabs, brush, recipe(), &mut Renderer::default()).unwrap().unwrap();
        if valley_add > 0 {
            assert_eq!(a.raw, neutral.raw);
            assert_eq!(a.visible, neutral.visible);
        } else {
            assert_ne!(a.raw, neutral.raw);
            assert_ne!(a.visible, neutral.visible);
        }
    }
}

#[test]
fn relief_uses_actual_touch_owner_and_original_support_not_cached_contact() {
    let extent = Extent::new(9, 9).unwrap();
    let l = book(extent, true);
    let low = Shape { load: Some(0.2), uniform: true };
    let d = dab(Tip::continuous(&low));
    let r = planes::dab_roi(extent, d.dab).unwrap().unwrap();
    let b = bounds(extent, &[d]).unwrap().unwrap();
    let raw = l.projection(b.captured).unwrap();
    let surface = relief::Surface::from_region(&raw, ONE).unwrap().unwrap();
    let mut allowed = [true; 9];
    allowed[4] = false;
    let raster =
        planes::raster_contact_with_pressure(extent, r, d.dab, d.tip, &allowed, Motion::default(), true).unwrap();
    let mut masked = raster.clone();
    surface.apply(r, &mut masked, d.tip).unwrap();
    assert_eq!(masked, raster, "an unowned tall ridge cannot manufacture a support");
    let allowed = [true; 9];
    let mut gated =
        planes::raster_contact_with_pressure(extent, r, d.dab, d.tip, &allowed, Motion::default(), true).unwrap();
    let pristine = gated.clone();
    surface.apply(r, &mut gated, d.tip).unwrap();
    assert_eq!(gated.touch()[4], pristine.touch()[4]);
    assert_eq!(gated.pressure().unwrap()[4], pristine.pressure().unwrap()[4]);
    for i in 0..9 {
        if i != 4 {
            assert_eq!((gated.touch()[i], gated.pressure().unwrap()[i]), (0, 0));
        }
    }
    assert_eq!(gated.writable(), pristine.writable());
    let mut tile = vec![255u8; 256 * 256];
    tile[4 * 256 + 4] = 0;
    let paper = paper::PaperContact::new(&menrva_gpu::CanvasPaper {
        tile,
        scale: 1.,
        strength: 1.,
        tooth: 1.,
        depth: 0.,
        colour: None,
    })
    .unwrap();
    let mut paper_first = pristine.clone();
    paper.apply_for_tip(r, &mut paper_first, d.tip).unwrap();
    assert_eq!(paper_first.touch()[4], 0);
    assert!(paper_first.has_effective_touch());
    let original_paper = paper_first.clone();
    surface.apply(r, &mut paper_first, d.tip).unwrap();
    assert_eq!(paper_first, original_paper, "paper-inhibited ridge cannot support the brush");
    let cached = [255u8; 64];
    let cached_dabs = [dab(Tip::new(8, &cached).unwrap())];
    let brush = BrushLoad::new(CELL_CAP, stock(900, true)).unwrap();
    assert!(matches!(
        stroke_with_relief(extent, b, raw.clone(), &cached_dabs, brush, recipe(), &mut Renderer::default(), None, ONE),
        Err(Error::Transport)
    ));
    assert!(matches!(
        stroke_with_relief(extent, b, raw.clone(), &[d], brush, recipe(), &mut Renderer::default(), None, ONE + 1),
        Err(Error::Transport)
    ));
    let zero = Shape { load: Some(0.), uniform: true };
    assert!(matches!(
        stroke_with_relief(
            extent,
            b,
            raw.clone(),
            &[dab(Tip::continuous(&zero))],
            brush,
            recipe(),
            &mut Renderer::default(),
            None,
            ONE
        ),
        Err(Error::Transport)
    ));
    let missing = Shape { load: None, uniform: true };
    assert!(matches!(
        stroke_with_relief(
            extent,
            b,
            raw,
            &[dab(Tip::continuous(&missing))],
            brush,
            recipe(),
            &mut Renderer::default(),
            None,
            ONE
        ),
        Err(Error::Transport)
    ));
}

#[test]
fn native_relief_snapshot_does_not_reclassify_new_deposition_within_same_stroke() {
    let extent = Extent::new(9, 9).unwrap();
    let l = book(extent, false);
    let strong = Shape { load: Some(1.), uniform: false };
    let light = Shape { load: Some(0.2), uniform: true };
    let dabs = [dab(Tip::continuous(&strong)), dab(Tip::continuous(&light))];
    let b = bounds(extent, &dabs).unwrap().unwrap();
    let raw = l.projection(b.captured).unwrap();
    let brush = BrushLoad::new(CELL_CAP, stock(8192, true)).unwrap();
    let fresh = l.fresh_supply(brush.stock(), Formulation::default(), 0.5, 1., 0.5).unwrap();
    let r = Rates { deposit: ONE / 2, ..Rates::default() };
    let neutral = stroke(extent, b, raw.clone(), &dabs, brush, r, &mut Renderer::default()).unwrap().unwrap();
    let skim = stroke_with_relief(extent, b, raw.clone(), &dabs, brush, r, &mut Renderer::default(), None, ONE)
        .unwrap()
        .unwrap();
    let age = cohort_path::cohort_stroke_with_relief(
        extent,
        b,
        &raw,
        &l,
        l.owner(),
        Some(&fresh),
        CELL_CAP,
        &dabs,
        r,
        &mut Renderer::default(),
        None,
        ONE,
    )
    .unwrap()
    .unwrap();
    assert_eq!(neutral.raw, skim.raw);
    assert_eq!(neutral.visible, skim.visible);
    assert_eq!(neutral.raw, age.raw);
    assert_eq!(neutral.visible, age.visible);
    assert_eq!(skim.report.deposited, 6144);
    assert!(cell_at(&skim.raw, 4, 4).height() > 4096);
    assert!(cell_at(&skim.raw, 3, 3).height() > 0, "new ridge cannot inhibit later dab of same frozen stroke");
}

#[test]
fn real_continuous_footprints_and_old_material_ridge_contact_positive_control() {
    use menrva_engine::{
        oil_bristle::{BrushContact, Layout, Parameters, Pose},
        oil_bristle_continuous::{ContinuousBrush, Footprint},
    };
    fn foot(p: f64) -> Footprint {
        let mut model = BrushContact::new(Parameters { layout: Layout::Flat, ..Parameters::default() }).unwrap();
        let pose = Pose {
            position: [32., 32.],
            radius_px: 10.,
            pressure: p,
            tilt: 0.55,
            azimuth: 0.3,
            ferrule_angle: 0.18,
            time_ms: 0.,
            break_before: false,
        };
        ContinuousBrush::default().advance(model.advance(pose).unwrap()).unwrap()
    }
    let extent = Extent::new(64, 64).unwrap();
    let low = foot(0.2);
    let high = foot(0.9);
    let real = |tip| ContactDab {
        dab: Dab {
            center: [32., 32.],
            radius: 25.,
            roundness: 1.,
            angle: 0.,
            alpha: 0.8,
            opacity: 0.8,
            flip: [false; 2],
        },
        tip,
    };
    let d = real(Tip::continuous(&low));
    let r = planes::dab_roi(extent, d.dab).unwrap().unwrap();
    let b = bounds(extent, &[d]).unwrap().unwrap();
    let (x, y, w, _) = r.xywh();
    let (bx, by, bw, bh) = b.captured.xywh();
    let allowed = vec![true; r.pixels()];
    let touch = planes::raster_contact(extent, r, d.dab, d.tip, &allowed, Motion::default()).unwrap();
    let mut cells = vec![Cell::default(); b.captured.pixels()];
    let mut engaged = 0;
    for (i, q) in touch.touch().iter().enumerate() {
        if *q > 0 {
            if engaged % 2 == 0 {
                let j = ((y + i as u32 / w - by) * bw + x + i as u32 % w - bx) as usize;
                cells[j] = Cell::new(Stock::EMPTY, stock(1024, false)).unwrap();
            }
            engaged += 1;
        }
    }
    assert!(engaged > 8);
    let field = Film::from_cells(bw as usize, bh as usize, cells).unwrap();
    let raw = Region::of_film(b.captured, &field).unwrap();
    let brush = BrushLoad::new(100_000, stock(50_000, true)).unwrap();
    let run = |tip, strength| {
        stroke_with_relief(
            extent,
            b,
            raw.clone(),
            &[real(tip)],
            brush,
            recipe(),
            &mut Renderer::default(),
            None,
            strength,
        )
        .unwrap()
        .unwrap()
    };
    let a = run(d.tip, 0);
    let skim = run(d.tip, ONE);
    assert_ne!(a.raw, skim.raw);
    assert_ne!(a.visible, skim.visible);
    assert_eq!(a.raw.custody().fixed, skim.raw.custody().fixed);
    assert_eq!(a.raw.custody().with_brush(a.load_after), skim.raw.custody().with_brush(skim.load_after));
    assert!(skim.report.deposited > 0);
    let high = Tip::continuous(&high);
    let baseline = run(high, 0);
    let high = run(high, ONE);
    assert_eq!(baseline.raw, high.raw);
    assert_eq!(baseline.visible, high.visible);
}
