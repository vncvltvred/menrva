//! The test-only pre-scratch kernel drives the same native capture,
//! original dabs, fixed paper/contact, renderer and seven-plane publication.
use super::*;
use crate::oil_curing::{Environment, Formulation, Medium};
use crate::oil_transport::{CHANNELS, Stock};
use crate::oil_transport_planes::{Dab, Tip};

fn add(book: &mut Layer, xy: [u32; 2], units: [u32; CHANNELS], medium: Medium, depth: f64) -> age::CohortId {
    let stock = Stock::new(units).unwrap();
    let cell = book.index(xy[0], xy[1]).unwrap();
    let mut supply =
        book.fresh_supply(stock, Formulation { medium, ..Formulation::default() }, depth, 1., 0.5).unwrap();
    book.deposit(book.owner(), &mut supply, cell, true, stock.volume()).unwrap().cohort
}
fn dab<'a>(x: f32, y: f32, r: f32, alpha: f32, roundness: f32, angle: f32, tip: Tip<'a>) -> ContactDab<'a> {
    ContactDab { dab: Dab { center: [x, y], radius: r, roundness, angle, alpha, opacity: 0.85, flip: [false; 2] }, tip }
}
fn at<'a>(x: f32, tip: Tip<'a>) -> ContactDab<'a> {
    ContactDab {
        dab: Dab { center: [x, 1.5], radius: 0.5, roundness: 1., angle: 0., alpha: 1., opacity: 1., flip: [false; 2] },
        tip,
    }
}
fn equal_edit(a: CohortMaterialEdit, b: CohortMaterialEdit) {
    assert_eq!(a.raw, b.raw);
    assert_eq!(a.visible, b.visible);
    assert_eq!(a.flow, b.flow);
    assert_eq!(a.prepared.before_owner(), b.prepared.before_owner());
    assert_eq!(a.prepared.after().encode(), b.prepared.after().encode());
    assert_eq!(a.prepared.receipt(), b.prepared.receipt());
    assert_eq!(a.prepared.returned(), b.prepared.returned());
    let work = |w: oil_render::Work| {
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
    };
    assert_eq!(work(a.work), work(b.work));
}
#[test]
fn native_cohort_flow_scratch_same_artifact_for_real_multiage_paper_and_exchange() {
    let extent = Extent::new(32, 32).unwrap();
    let mut book = Layer::empty(Owner::new(91, 0, extent, planes::PALETTE_LAYOUT).unwrap()).unwrap();
    let older = add(&mut book, [15, 15], [9000, 0, 700, 0, 10000], Medium::Neat, 0.5);
    add(&mut book, [16, 15], [3400, 0, 1000, 0, 6000], Medium::Neat, 0.5);
    book.advance(book.owner(), Environment::default(), 8 * 24).unwrap();
    let younger = add(&mut book, [15, 15], [0, 8000, 0, 1100, 9000], Medium::Bodied, 2.);
    add(&mut book, [14, 16], [0, 400, 0, 100, 800], Medium::Bodied, 2.);
    assert_ne!(older, younger);
    assert!(book.cell(book.index(15, 15).unwrap()).unwrap().fixed().volume() > 0);
    let saved = book.encode();
    let source = book
        .fresh_supply(Stock::new([2400, 600, 2100, 0, 5500]).unwrap(), Formulation::default(), 3., 1., 0.5)
        .unwrap();
    let unchanged_supply = source.stock();
    let pixels = [255u8; 64];
    let tip = Tip::new(8, &pixels).unwrap();
    let zero = [0u8; 64];
    let inhibited = Tip::new(8, &zero).unwrap();
    let dabs = [
        dab(14.5, 15.5, 3., 0.9, 1., 0., tip),
        dab(15.5, 15.5, 5., 0.8, 0.7, 0.25, tip),
        dab(18.5, 15.5, 2., 1., 1., 0., inhibited), // suppressed pulse, retained tangent
        dab(16.5, 15.5, 8., 0.6, 0.5, -0.4, tip),
        dab(15.5, 16.5, 1., 0.7, 1., 0., tip),
        dab(14.5, 15.5, 5., 0.9, 0.75, 0.5, tip),
        dab(15.5, 15.5, 3., 1., 1., 0., tip),
    ];
    let b = bounds(extent, &dabs).unwrap().unwrap();
    let raw = book.projection(b.captured).unwrap();
    let original_raw = raw.clone();
    let paper = super::super::paper::PaperContact::new(&menrva_gpu::CanvasPaper {
        tile: (0..256 * 256).map(|i| 80 + ((i * 37 + i / 256 * 19) % 150) as u8).collect(),
        scale: 0.75,
        strength: 0.33,
        tooth: 0.65,
        depth: 0.,
        colour: None,
    })
    .unwrap();
    let flow = Rates { drag: ONE / 2, leveling: ONE / 3, yield_threshold: 0, ..Rates::default() };
    let exchange = Rates { pickup: ONE / 3, deposit: ONE / 4, ..flow };
    for (rates, p, supply) in [
        (flow, None, None),
        (exchange, None, Some(&source)),
        (exchange, Some(&paper), Some(&source)),
        (Rates { yield_threshold: ONE / 16, ..exchange }, Some(&paper), Some(&source)),
    ] {
        let mut renderer = Renderer::default();
        let mut prior = Renderer::default();
        let a = cohort_stroke_with_paper(
            extent,
            b,
            &raw,
            &book,
            book.owner(),
            supply,
            65535,
            &dabs,
            rates,
            &mut renderer,
            p,
        )
        .unwrap()
        .unwrap();
        let b = cohort_stroke_with_paper_using(
            extent,
            b,
            &raw,
            &book,
            book.owner(),
            supply,
            65535,
            &dabs,
            rates,
            &mut prior,
            p,
            |layer, owner, source, capacity, pulses, pressures, rates| {
                assert!(pressures.is_none());
                stroke::stage_with_flow_fresh_reference(layer, owner, source, capacity, pulses, rates)
            },
        )
        .unwrap()
        .unwrap();
        assert!(a.flow.as_ref().unwrap().moved > 0);
        assert!(a.flow.as_ref().unwrap().edges > 0);
        if supply.is_some() {
            assert!(a.prepared.receipt().picked > 0 && a.prepared.receipt().deposited > 0);
            assert!(a.prepared.after().cohorts().len() >= 3);
        } else {
            assert_eq!(a.prepared.after().cohorts(), book.cohorts());
            for id in [older, younger] {
                assert_eq!(a.prepared.after().cohort_custody(id), book.cohort_custody(id));
            }
        }
        assert_eq!(a.prepared.after().custody().fixed, book.custody().fixed);
        assert_eq!(a.prepared.after().clock(), book.clock());
        assert_eq!(a.prepared.after().owner().revision(), book.owner().revision() + 1);
        assert_eq!(a.raw, a.prepared.after().projection(a.raw.rect()).unwrap());
        assert_eq!(Layer::decode(&a.prepared.after().encode()).unwrap(), *a.prepared.after());
        equal_edit(a, b);
        assert_eq!(book.encode(), saved);
        assert_eq!(source.stock(), unchanged_supply);
        assert_eq!(raw, original_raw);
    }
}

#[test]
fn native_cohort_flow_scratch_noop_and_refusal_are_exact() {
    let extent = Extent::new(7, 3).unwrap();
    let mut book = Layer::empty(Owner::new(90, 0, extent, planes::PALETTE_LAYOUT).unwrap()).unwrap();
    add(&mut book, [4, 1], [100, 0, 0, 0, 100], Medium::Neat, 0.5);
    for depth in [1., 2., 3., 4.] {
        add(&mut book, [5, 1], [0, 100, 0, 0, 100], Medium::Neat, depth);
    }
    let saved = book.encode();
    let opaque = [255u8; 64];
    let opaque = Tip::new(8, &opaque).unwrap();
    let empty = [0u8; 64];
    let empty = Tip::new(8, &empty).unwrap();
    let actual = [at(0.5, opaque), at(4.5, opaque)];
    let rates = Rates { mobility: ONE / 2, drag: ONE, ..Rates::default() };
    let b = bounds(extent, &actual).unwrap().unwrap();
    let raw = book.projection(b.captured).unwrap();
    // The fifth age cannot be silently merged/dropped to admit positive
    // native eastward flow into an already four-cohort receiver.
    let run = |dabs: &[ContactDab<'_>], r: Rates| {
        let bounds = bounds(extent, dabs).unwrap().unwrap();
        let raw = book.projection(bounds.captured).unwrap();
        let a = cohort_stroke_with_paper(
            extent,
            bounds,
            &raw,
            &book,
            book.owner(),
            None,
            65535,
            dabs,
            r,
            &mut Renderer::default(),
            None,
        );
        let b = cohort_stroke_with_paper_using(
            extent,
            bounds,
            &raw,
            &book,
            book.owner(),
            None,
            65535,
            dabs,
            r,
            &mut Renderer::default(),
            None,
            |layer, owner, source, capacity, pulses, pressures, rates| {
                assert!(pressures.is_none());
                stroke::stage_with_flow_fresh_reference(layer, owner, source, capacity, pulses, rates)
            },
        );
        (a, b)
    };
    let (a, b) = run(&actual, rates);
    assert!(matches!(a, Err(Error::Book(age::Error::Limit))));
    assert!(matches!(b, Err(Error::Book(age::Error::Limit))));
    let inhibited = [at(0.5, empty), at(4.5, empty)];
    let (a, b) = run(&inhibited, Rates { leveling: ONE, ..rates });
    assert!(a.unwrap().is_none() && b.unwrap().is_none());
    let (a, b) = run(&actual, Rates { viscosity: ONE, ..rates });
    assert!(a.unwrap().is_none() && b.unwrap().is_none());
    assert_eq!(book.encode(), saved);
    assert_eq!(raw, book.projection(raw.rect()).unwrap());
}
