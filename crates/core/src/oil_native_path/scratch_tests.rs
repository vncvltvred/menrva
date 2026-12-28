//! Identical native settled-dab capture, original tip/paper, ROI and
//! renderer, comparing the preimage fresh-allocation kernel and the
//! production stroke-owned scratch. No reconstructed pixels or tolerance.
use super::*;
use crate::oil_native_path::paper::PaperContact;
use crate::{
    oil_transport::{CELL_CAP, ONE, Stock},
    oil_transport_planes::Owner,
};
use menrva_gpu::CanvasPaper;

fn work(w: oil_render::Work) -> (u32, u32, u32, u32, bool, u32, u32, u32, u32) {
    (
        w.output_pixels,
        w.nonempty_pixels,
        w.cache_hits,
        w.evaluations,
        w.full_spectral,
        w.unique_spectra,
        w.repeated_pixels,
        w.clipped_pixels,
        w.operation_hits,
    )
}
fn same_artifact(a: &MaterialEdit, b: &MaterialEdit) {
    assert_eq!(a.raw, b.raw, "all seven raw planes and the exact output rectangle");
    assert_eq!(a.visible, b.visible, "actual native material projection bytes");
    assert_eq!(a.load_after, b.load_after);
    assert_eq!(a.report, b.report);
    assert_eq!(work(a.work), work(b.work));
}
fn seeded_region(r: Rect) -> Region {
    let (x, y, w, h) = r.xywh();
    let cells = (0..h)
        .flat_map(|dy| {
            (0..w).map(move |dx| {
                let a = x + dx;
                let b = y + dy;
                let n = a * 19 + b * 37;
                if n % 17 == 0 {
                    Cell::new(Stock::new([0, 0, 0, 0, 3]).unwrap(), Stock::new([0, 0, 0, 0, CELL_CAP - 3]).unwrap())
                        .unwrap()
                } else {
                    let mobile =
                        Stock::new([n % 171, (n * 3) % 161, (n * 5) % 151, (n * 7) % 181, (n * 11) % 313]).unwrap();
                    let fixed = Stock::new([n % 113, 0, (n * 3) % 79, 0, n % 331]).unwrap();
                    Cell::new(mobile, fixed).unwrap()
                }
            })
        })
        .collect::<Vec<_>>();
    Region::of_film(r, &Film::from_cells(w as usize, h as usize, cells).unwrap()).unwrap()
}
fn crop_from(capture: &Region, r: Rect) -> Region {
    let (bx, by, _, _) = capture.rect().xywh();
    let (x, y, w, h) = r.xywh();
    let field = capture.film().unwrap();
    let mut cells = Vec::with_capacity(r.pixels());
    for cy in y..y + h {
        for cx in x..x + w {
            cells.push(field.cell((cx - bx) as usize, (cy - by) as usize).unwrap());
        }
    }
    Region::of_film(r, &Film::from_cells(w as usize, h as usize, cells).unwrap()).unwrap()
}

#[test]
fn transport_scratch_native_exact_artifact_for_varied_dabs_paper_and_partial_headroom() {
    let extent = Extent::new(64, 64).unwrap();
    let full = [255u8; 64];
    let patterned: [u8; 64] = std::array::from_fn(|i| if i % 5 == 0 { 0 } else { (80 + (i * 17) % 176) as u8 });
    let full = Tip::new(8, &full).unwrap();
    let pattern = Tip::new(8, &patterned).unwrap();
    let make = |center, radius, roundness, angle, opacity, flip, tip| ContactDab {
        dab: Dab { center, radius, roundness, angle, alpha: 0.87, opacity, flip },
        tip,
    };
    let dabs = [
        make([21.5, 21.5], 3., 1., 0., 0.8, [false; 2], full),
        make([23.5, 22.5], 7., 0.7, 0.43, 0.63, [true, false], pattern),
        make([22.5, 23.5], 2., 1., 0., 0.0001, [false; 2], full), // wholly inhibited, still trajectory
        make([20.5, 25.5], 5., 0.8, -0.2, 0.9, [false, true], pattern),
        make([22.5, 24.5], 2., 1., 0.1, 0.7, [false; 2], full),
        make([24.5, 23.5], 6., 0.75, 0.5, 0.8, [false; 2], pattern),
        make([23.5, 22.5], 3., 1., 0., 0.93, [false; 2], full),
    ];
    let b = bounds(extent, &dabs).unwrap().unwrap();
    let raw = seeded_region(b.captured);
    let brush = BrushLoad::new(20_000, Stock::new([1001, 2003, 3005, 7, 8000]).unwrap()).unwrap();
    let rates = Rates {
        mobility: ONE,
        viscosity: ONE / 8,
        pigment_crowding: 0,
        film_depth_flow: 0,
        volatile_gradient_drag: 0,
        drag: ONE / 2,
        leveling: ONE / 3,
        pickup: ONE / 5,
        deposit: ONE / 3,
        setting: ONE / 50,
        yield_threshold: 0,
        pressure_squeeze: 0,
    };
    let tooth = PaperContact::new(&CanvasPaper {
        tile: (0..256 * 256).map(|i| (20 + i * 29 % 237) as u8).collect(),
        scale: 1.,
        strength: 0.45,
        tooth: 0.3,
        depth: 0.,
        colour: None,
    })
    .unwrap();
    for gate in [None, Some(&tooth)] {
        let a = stroke_with_paper(extent, b, raw.clone(), &dabs, brush, rates, &mut Renderer::default(), gate)
            .unwrap()
            .unwrap();
        let original = stroke_with_paper_using(
            extent,
            b,
            raw.clone(),
            &dabs,
            brush,
            rates,
            &mut Renderer::default(),
            gate,
            |field, brush, contact, pressure, rates| {
                assert!(pressure.is_none());
                field.step_fresh_reference(brush, contact, rates)
            },
        )
        .unwrap()
        .unwrap();
        same_artifact(&a, &original);
        assert!(a.report.moved > 0 && a.report.picked > 0 && a.report.deposited > 0 && a.report.fixed > 0);
        assert!(a.work.output_pixels > 0 && a.work.nonempty_pixels > 0);
        assert_eq!(a.raw.custody().with_brush(a.load_after), crop_from(&raw, a.raw.rect()).custody().with_brush(brush));
    }
}

#[test]
fn transport_scratch_native_inhibited_and_capture_refusal_never_call_pulse() {
    let extent = Extent::new(32, 32).unwrap();
    let mask = [255u8; 64];
    let tip = Tip::new(8, &mask).unwrap();
    let d = ContactDab {
        dab: Dab {
            center: [15.5, 15.5],
            radius: 4.,
            roundness: 1.,
            angle: 0.,
            alpha: 1.,
            opacity: 0.0001,
            flip: [false; 2],
        },
        tip,
    };
    let dabs = [d];
    let b = bounds(extent, &dabs).unwrap().unwrap();
    let raw = seeded_region(b.captured);
    let brush = BrushLoad::empty(1024).unwrap();
    let r = Rates { leveling: ONE, ..Rates::default() };
    let mut renderer = Renderer::default();
    assert!(stroke_with_paper(extent, b, raw.clone(), &dabs, brush, r, &mut renderer, None).unwrap().is_none());
    let mut calls = 0;
    let mut invoke =
        |field: &mut Film, brush: &mut BrushLoad, c: t::Contact<'_>, pressure: Option<&[u16]>, r: Rates| {
            assert!(pressure.is_none());
            calls += 1;
            field.step_fresh_reference(brush, c, r)
        };
    assert!(
        stroke_with_paper_using(extent, b, raw.clone(), &dabs, brush, r, &mut renderer, None, &mut invoke)
            .unwrap()
            .is_none()
    );
    assert!(matches!(
        stroke_with_paper_using(
            extent,
            b,
            raw.clone(),
            &dabs,
            brush,
            Rates { leveling: ONE + 1, ..r },
            &mut renderer,
            None,
            &mut invoke
        ),
        Err(Error::Transport)
    ));
    let wrong = Bounds { changed: b.changed, captured: b.changed };
    assert!(matches!(
        stroke_with_paper_using(extent, wrong, raw.clone(), &dabs, brush, r, &mut renderer, None, &mut invoke),
        Err(Error::Capture)
    ));
    assert_eq!(calls, 0);
    assert_eq!(brush.stock(), Stock::EMPTY);
}

#[test]
fn transport_scratch_native_fresh_cohort_has_same_raw_display_and_exact_age_custody() {
    use crate::{oil_curing::Formulation, oil_curing_cohorts::Layer};
    let extent = Extent::new(7, 3).unwrap();
    let owner = Owner::new(201, 0, extent, planes::PALETTE_LAYOUT).unwrap();
    let mut book = Layer::empty(owner).unwrap();
    let idx = book.index(4, 1).unwrap();
    let stock = Stock::new([2048, 0, 0, 0, 2048]).unwrap();
    let mut fresh = book.fresh_supply(stock, Formulation::default(), 0.5, 1., 0.5).unwrap();
    let id = book.deposit(book.owner(), &mut fresh, idx, true, stock.volume()).unwrap().cohort;
    let bytes = book.encode();
    let mask = [255u8; 64];
    let tip = Tip::new(8, &mask).unwrap();
    let dabs = [0.5, 4.5].map(|x| ContactDab {
        dab: Dab { center: [x, 1.5], radius: 0.5, roundness: 1., angle: 0., alpha: 1., opacity: 1., flip: [false; 2] },
        tip,
    });
    let b = bounds(extent, &dabs).unwrap().unwrap();
    let raw = book.projection(b.captured).unwrap();
    let brush = BrushLoad::empty(65535).unwrap();
    let r = Rates { mobility: 256, viscosity: 512, drag: ONE, leveling: ONE, ..Rates::default() };
    let a = stroke(extent, b, raw.clone(), &dabs, brush, r, &mut Renderer::default()).unwrap().unwrap();
    let old = stroke_with_paper_using(
        extent,
        b,
        raw.clone(),
        &dabs,
        brush,
        r,
        &mut Renderer::default(),
        None,
        |field, brush, contact, pressure, rates| {
            assert!(pressure.is_none());
            field.step_fresh_reference(brush, contact, rates)
        },
    )
    .unwrap()
    .unwrap();
    same_artifact(&a, &old);
    let aged = cohort_path::cohort_stroke(
        extent,
        b,
        &raw,
        &book,
        book.owner(),
        None,
        65535,
        &dabs,
        r,
        &mut Renderer::default(),
    )
    .unwrap()
    .unwrap();
    assert_eq!(a.raw, aged.raw);
    assert_eq!(a.visible, aged.visible);
    assert_eq!(a.report.moved, 512);
    assert_eq!(aged.flow.as_ref().unwrap().moved, 512);
    assert_eq!(aged.prepared.after().cohort(id), book.cohort(id));
    assert_eq!(aged.prepared.after().cohort_custody(id), book.cohort_custody(id));
    assert_eq!(aged.prepared.after().custody(), book.custody());
    assert_eq!(aged.prepared.after().clock(), book.clock());
    assert_eq!(book.encode(), bytes);
}
