//! Independent closed-face pressure witness through both actual raster and
//! native material owners. The small analytic fixture isolates pressure from
//! geometry; the separate CanvasSession fixture uses real continuous tufts.
use super::*;
use crate::oil_curing::{Environment, Formulation};
use crate::oil_curing_cohorts::{Layer, stroke as age_stroke};
use crate::oil_transport::{CELL_CAP, Motion, ONE, Stock};
use crate::oil_transport_planes::Owner;

struct FixedShape {
    load: Option<f64>,
    uniform: bool,
}
impl planes::AnalyticContact for FixedShape {
    fn raster(&self, _center: [f64; 2], _radius: f64, r: Rect) -> Result<Vec<f32>, planes::Error> {
        let (x, y, w, _) = r.xywh();
        Ok((0..r.pixels())
            .map(|i| if self.uniform || (x + i as u32 % w, y + i as u32 / w) == (4, 4) { 1.0 } else { 0.0 })
            .collect())
    }
    fn normal_load(&self) -> Option<f64> {
        self.load
    }
}
fn dab<'a>(tip: Tip<'a>, opacity: f32) -> ContactDab<'a> {
    ContactDab {
        dab: Dab { center: [4.5, 4.5], radius: 0.5, roundness: 1., angle: 0., alpha: 0.5, opacity, flip: [false; 2] },
        tip,
    }
}
fn stock(n: u32) -> Stock {
    Stock::new([n / 2, 0, 0, 0, n - n / 2]).unwrap()
}
fn setup() -> (Extent, Layer) {
    let extent = Extent::new(9, 9).unwrap();
    let mut book = Layer::empty(Owner::new(812, 0, extent, planes::PALETTE_LAYOUT).unwrap()).unwrap();
    let mut source = book.fresh_supply(stock(9000), Formulation::default(), 0.5, 1., 0.5).unwrap();
    for y in 3..=5 {
        for x in 3..=5 {
            book.deposit(book.owner(), &mut source, book.index(x, y).unwrap(), true, 1000).unwrap();
        }
    }
    assert_eq!(book.cohorts().len(), 1);
    assert_eq!(book.cohorts()[0].workability_q16(), u16::MAX);
    (extent, book)
}
fn cell_at(r: &Region, x: u32, y: u32) -> Cell {
    let (a, b, _, _) = r.rect().xywh();
    r.film().unwrap().cell((x - a) as usize, (y - b) as usize).unwrap()
}
fn rates() -> Rates {
    Rates { pressure_squeeze: ONE / 2, ..Rates::default() }
}

#[test]
fn native_pressure_squeeze_equal_height_stationary_both_kernels_exact_face_receipts() {
    let (extent, book) = setup();
    let original = book.encode();
    let brush = BrushLoad::empty(CELL_CAP).unwrap();
    let low = FixedShape { load: Some(0.2), uniform: false };
    let high = FixedShape { load: Some(0.9), uniform: false };
    let full = FixedShape { load: Some(1.0), uniform: false };
    let zero = FixedShape { load: Some(0.0), uniform: false };
    let flat = FixedShape { load: Some(1.0), uniform: true };
    for (f, rate, expected) in [
        (&low, rates(), 25),
        (&high, rates(), 112),
        (&full, rates(), 125),
        (&full, Rates { yield_threshold: ONE / 4, ..rates() }, 62),
        (&low, Rates { yield_threshold: ONE / 4, ..rates() }, 0),
        (&full, Rates { viscosity: ONE, ..rates() }, 0),
        (&full, Rates { mobility: 0, ..rates() }, 0),
        (&full, Rates { pressure_squeeze: 0, ..rates() }, 0),
        (&zero, rates(), 0),
        (&flat, rates(), 0),
    ] {
        let dabs = [dab(Tip::continuous(f), 0.8)];
        let b = bounds(extent, &dabs).unwrap().unwrap();
        let raw = book.projection(b.captured).unwrap();
        let plain = stroke(extent, b, raw.clone(), &dabs, brush, rate, &mut Renderer::default()).unwrap();
        let aged = cohort_path::cohort_stroke(
            extent,
            b,
            &raw,
            &book,
            book.owner(),
            None,
            CELL_CAP,
            &dabs,
            rate,
            &mut Renderer::default(),
        )
        .unwrap();
        if expected == 0 {
            assert!(plain.is_none() && aged.is_none());
        } else {
            let plain = plain.unwrap();
            let aged = aged.unwrap();
            let f = aged.flow.as_ref().unwrap();
            assert_eq!(plain.report.moved, u64::from(expected * 4), "one stationary outward pulse");
            assert_eq!(f.moved, plain.report.moved);
            assert_eq!(f.edges, 4);
            assert_eq!(f.signed, [0, 0]);
            assert_eq!(f.directions.map(|q| q.into_iter().sum::<u64>()), [u64::from(expected); 4]);
            assert_eq!(plain.raw, aged.raw);
            assert_eq!(plain.visible, aged.visible);
            assert_eq!(plain.load_after, brush);
            assert_eq!((plain.report.picked, plain.report.deposited, plain.report.fixed), (0, 0, 0));
            assert_eq!(
                plain.raw.custody().with_brush(brush),
                book.projection(plain.raw.rect()).unwrap().custody().with_brush(brush)
            );
            for (x, y) in [(4, 3), (5, 4), (4, 5), (3, 4)] {
                assert_eq!(cell_at(&plain.raw, x, y).mobile().volume(), 1000 + expected);
            }
            assert_eq!(cell_at(&plain.raw, 4, 4).mobile().volume(), 1000 - 4 * expected);
            assert_eq!(cell_at(&plain.raw, 3, 3).mobile().volume(), 1000, "no diagonal or same-dab forwarding");
            assert_eq!(aged.prepared.after().cohorts(), book.cohorts());
            assert_eq!(aged.prepared.after().custody(), book.custody());
            assert_eq!(aged.prepared.after().clock(), book.clock());
            assert_eq!(aged.prepared.after().owner().revision(), book.owner().revision() + 1);
            assert_eq!(Layer::decode(&aged.prepared.after().encode()).unwrap(), *aged.prepared.after());
        }
        assert_eq!(book.encode(), original);
    }
}

#[test]
fn native_load_plane_separate_from_opacity_and_one_paper_gate_no_contact_refusal() {
    let (extent, book) = setup();
    let full = FixedShape { load: Some(0.9), uniform: false };
    let d = dab(Tip::continuous(&full), 0.8);
    let r = planes::dab_roi(extent, d.dab).unwrap().unwrap();
    assert_eq!(r.xywh(), (3, 3, 3, 3));
    let allowed = [true; 9];
    let old = planes::raster_contact(extent, r, d.dab, d.tip, &allowed, Motion::default()).unwrap();
    let now = planes::raster_contact_with_pressure(extent, r, d.dab, d.tip, &allowed, Motion::default(), true).unwrap();
    assert!(old.pressure().is_none());
    assert_eq!(old.touch(), now.touch());
    assert_eq!(now.pressure().unwrap()[4], 922);
    assert_eq!(now.touch()[4], 410);
    let lower = dab(d.tip, 0.3);
    let small =
        planes::raster_contact_with_pressure(extent, r, lower.dab, lower.tip, &allowed, Motion::default(), true)
            .unwrap();
    assert_ne!(small.touch(), now.touch());
    assert_eq!(small.pressure(), now.pressure());
    let mut masked = allowed;
    masked[4] = false;
    let none = planes::raster_contact_with_pressure(extent, r, d.dab, d.tip, &masked, Motion::default(), true).unwrap();
    assert!(!none.has_effective_touch());
    assert_eq!(none.pressure().unwrap(), &[0; 9]);
    let soft = paper::PaperContact::new(&menrva_gpu::CanvasPaper {
        tile: vec![128; 256 * 256],
        scale: 1.,
        strength: 1.,
        tooth: 0.,
        depth: 0.,
        colour: None,
    })
    .unwrap();
    let gate = soft.gate(4, 4);
    assert!(gate > 0 && gate < ONE);
    let q = |v: u16| ((u32::from(v) * u32::from(gate) + u32::from(ONE) / 2) / u32::from(ONE)) as u16;
    let mut gated = now.clone();
    soft.apply_for_tip(r, &mut gated, d.tip).unwrap();
    assert_eq!(gated.touch()[4], q(410));
    assert_eq!(gated.pressure().unwrap()[4], q(922));
    assert_eq!(gated.writable(), now.writable());
    let blocked = paper::PaperContact::new(&menrva_gpu::CanvasPaper {
        tile: vec![0; 256 * 256],
        scale: 1.,
        strength: 1.,
        tooth: 1.,
        depth: 0.,
        colour: None,
    })
    .unwrap();
    let dabs = [d];
    let b = bounds(extent, &dabs).unwrap().unwrap();
    let raw = book.projection(b.captured).unwrap();
    let brush = BrushLoad::empty(CELL_CAP).unwrap();
    assert!(
        stroke_with_paper(extent, b, raw.clone(), &dabs, brush, rates(), &mut Renderer::default(), Some(&blocked))
            .unwrap()
            .is_none()
    );
    assert!(
        cohort_path::cohort_stroke_with_paper(
            extent,
            b,
            &raw,
            &book,
            book.owner(),
            None,
            CELL_CAP,
            &dabs,
            rates(),
            &mut Renderer::default(),
            Some(&blocked)
        )
        .unwrap()
        .is_none()
    );

    let tiny = [dab(d.tip, 0.0001)]; // positive opacity, quantizes to zero contact
    assert_eq!(bounds(extent, &tiny).unwrap().unwrap(), b);
    assert!(stroke(extent, b, raw.clone(), &tiny, brush, rates(), &mut Renderer::default()).unwrap().is_none());
    assert!(
        cohort_path::cohort_stroke(
            extent,
            b,
            &raw,
            &book,
            book.owner(),
            None,
            CELL_CAP,
            &tiny,
            rates(),
            &mut Renderer::default()
        )
        .unwrap()
        .is_none()
    );
    let cached = [255; 64];
    let missing = FixedShape { load: None, uniform: false };
    let bad = FixedShape { load: Some(f64::NAN), uniform: false };
    for tip in [Tip::new(8, &cached).unwrap(), Tip::continuous(&missing), Tip::continuous(&bad)] {
        let dabs = [dab(tip, 0.8)];
        assert!(matches!(
            stroke(extent, b, raw.clone(), &dabs, brush, rates(), &mut Renderer::default()),
            Err(Error::Transport)
        ));
        assert!(matches!(
            cohort_path::cohort_stroke(
                extent,
                b,
                &raw,
                &book,
                book.owner(),
                None,
                CELL_CAP,
                &dabs,
                rates(),
                &mut Renderer::default()
            ),
            Err(cohort_path::Error::Plane(planes::Error::Contact))
        ));
    }
}

#[test]
fn pressure_donor_headroom_mask_and_no_pressure_admission_are_closed() {
    let fixed = stock(1000);
    let mut cells = vec![Cell::new(stock(1000), fixed).unwrap(); 9];
    cells[1] = Cell::new(Stock::EMPTY, stock(CELL_CAP)).unwrap();
    cells[3] = Cell::new(Stock::EMPTY, fixed).unwrap();
    let initial = Film::from_cells(3, 3, cells).unwrap();
    let touch = [0, 0, 0, 0, ONE, 0, 0, 0, 0];
    let mut allowed = [true; 9];
    allowed[3] = false;
    let contact = t::Contact { writable: &allowed, touch: &touch, motion: Motion::default() };
    let brush = BrushLoad::empty(CELL_CAP).unwrap();
    let mut field = initial.clone();
    let mut b = brush;
    // Legacy API cannot invent pressure from the alpha or a missing plane.
    assert_eq!(field.step(&mut b, contact, rates()), Err(t::Error::Rate));
    assert_eq!(field, initial);
    let mut sidecar = [0; 9];
    sidecar[4] = ONE;
    let mut scratch = t::PulseScratch::default();
    for bad in [&sidecar[..8], &[ONE; 9][..], &[ONE + 1; 9][..]] {
        assert_eq!(field.step_with_pressure(&mut b, contact, Some(bad), rates(), &mut scratch), Err(t::Error::Rate));
        assert_eq!(field, initial);
        assert_eq!(b, brush);
    }
    let report = field.step_with_pressure(&mut b, contact, Some(&sidecar), rates(), &mut scratch).unwrap();
    assert_eq!((report.moved, report.flux_edges), (250, 2));
    assert_eq!(field.cell(1, 1).unwrap().mobile().volume(), 750);
    assert_eq!(field.cell(0, 1), initial.cell(0, 1));
    assert_eq!(field.cell(1, 0), initial.cell(1, 0));
    assert_eq!(field.cell(2, 1).unwrap().mobile().volume(), 1125);
    assert_eq!(field.cell(1, 2).unwrap().mobile().volume(), 1125);
    assert_eq!(field.totals(&b), initial.totals(&brush));
    assert_eq!(b, brush);
    for (a, b) in field.cells().iter().zip(initial.cells()) {
        assert_eq!(a.fixed(), b.fixed());
    }
    // Three drives share one cap. A centered pressure face must not let
    // signed drag spend the original donor a second time.
    let cells = vec![Cell::default(), Cell::new(stock(1000), fixed).unwrap(), Cell::default()];
    let mut f = Film::from_cells(3, 1, cells).unwrap();
    let mut b = brush;
    let contact = t::Contact { writable: &[true; 3], touch: &[0, ONE, 0], motion: Motion { x: ONE as i16, y: 0 } };
    let r = Rates { drag: ONE, leveling: ONE, pressure_squeeze: ONE, ..Rates::default() };
    let report = f.step_with_pressure(&mut b, contact, Some(&[0, ONE, 0]), r, &mut scratch).unwrap();
    assert_eq!(report.moved, 1000);
    assert_eq!(f.cell(1, 0).unwrap().mobile(), Stock::EMPTY);
    assert_eq!(f.cell(1, 0).unwrap().fixed(), fixed);
}

#[test]
fn chronological_squeeze_preserves_fixed_network_and_each_original_age() {
    let extent = Extent::new(9, 9).unwrap();
    let mut book = Layer::empty(Owner::new(813, 0, extent, planes::PALETTE_LAYOUT).unwrap()).unwrap();
    let i = book.index(4, 4).unwrap();
    let mut s = book.fresh_supply(stock(8000), Formulation::default(), 0.5, 1., 0.5).unwrap();
    let old = book.deposit(book.owner(), &mut s, i, true, 8000).unwrap().cohort;
    book.advance(book.owner(), Environment::default(), 8 * 24).unwrap();
    let mut s =
        book.fresh_supply(Stock::new([0, 4000, 0, 0, 4000]).unwrap(), Formulation::default(), 2., 1., 0.5).unwrap();
    let young = book.deposit(book.owner(), &mut s, i, true, 8000).unwrap().cohort;
    assert_ne!(old, young);
    assert!(book.cell(i).unwrap().fixed().volume() > 0);
    let original = book.encode();
    let f = FixedShape { load: Some(1.), uniform: false };
    let dabs = [dab(Tip::continuous(&f), 1.)];
    let b = bounds(extent, &dabs).unwrap().unwrap();
    let raw = book.projection(b.captured).unwrap();
    let edit = cohort_path::cohort_stroke(
        extent,
        b,
        &raw,
        &book,
        book.owner(),
        None,
        CELL_CAP,
        &dabs,
        rates(),
        &mut Renderer::default(),
    )
    .unwrap()
    .unwrap();
    assert!(edit.flow.as_ref().unwrap().moved > 0);
    for id in [old, young] {
        assert_eq!(edit.prepared.after().cohort(id), book.cohort(id));
        assert_eq!(edit.prepared.after().cohort_custody(id), book.cohort_custody(id));
        assert!(edit.flow.as_ref().unwrap().cohorts.iter().any(|p| p.cohort == id));
    }
    assert_eq!(edit.prepared.after().cell(i).unwrap().fixed(), book.cell(i).unwrap().fixed());
    assert_eq!(edit.prepared.after().custody(), book.custody());
    assert_eq!(book.encode(), original);
    // A missing/invalid second pressure plane refuses the ENTIRE staged
    // stroke. Old public age-flow callers can't fabricate the new signal.
    let pulse =
        age_stroke::Pulse { rect: Rect::new(extent, 3, 3, 3, 3).unwrap(), writable: &[true; 9], touch: &[ONE; 9] };
    let flow = age_stroke::FlowPulse { contact: pulse, motion: Motion::default() };
    assert!(matches!(
        age_stroke::stage_with_flow(&book, book.owner(), None, CELL_CAP, &[flow], rates()),
        Err(crate::oil_curing_cohorts::Error::Amount)
    ));
    let first = [0, 0, 0, 0, ONE, 0, 0, 0, 0];
    let bad = [ONE + 1; 9];
    let ps: [&[u16]; 2] = [&first, &bad];
    assert!(matches!(
        age_stroke::stage_with_flow_pressures(&book, book.owner(), None, CELL_CAP, &[flow, flow], Some(&ps), rates()),
        Err(crate::oil_curing_cohorts::Error::Amount)
    ));
    assert_eq!(book.encode(), original);
}
