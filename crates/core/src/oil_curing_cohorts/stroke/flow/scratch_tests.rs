//! Exact old/new kernel tests and active-prefix ownership guards.
use super::*;
use crate::oil_curing::Medium;

fn add(layer: &mut Layer, cell: u32, stock: Stock, medium: Medium, depth: f64) -> CohortId {
    let mut lot = layer.fresh_supply(stock, Formulation { medium, ..Formulation::default() }, depth, 1., 0.5).unwrap();
    layer.deposit(layer.owner(), &mut lot, cell, true, stock.volume()).unwrap().cohort
}
fn new_layer(w: u32, h: u32) -> Layer {
    Layer::empty(Owner::new(79, 0, Extent::new(w, h).unwrap(), planes::PALETTE_LAYOUT).unwrap()).unwrap()
}
#[test]
fn cohort_flow_scratch_equal_mass_different_age_and_forbidden_rows_rebuild_offer() {
    let mut book = new_layer(4, 2);
    let stock = Stock::new([1300, 0, 0, 0, 1300]).unwrap();
    let first = add(&mut book, 0, stock, Medium::Neat, 0.5);
    let second = add(&mut book, 2, stock, Medium::Bodied, 0.5);
    assert_ne!(first, second);
    assert_ne!(book.cohort(first).unwrap().workability_q16(), book.cohort(second).unwrap().workability_q16());
    let mut stage = Stage::start(&book);
    let brush = Brush::start(&book, None, 65535, false).unwrap();
    let mut row = CellBefore::default();
    row.capture(&mut stage, &brush, 0, true).unwrap();
    assert_eq!(row.parts[0].cohort, first);
    assert_eq!(row.height, stock.volume());
    let a = row.eligible;
    assert_eq!(
        u64::from(a),
        u64::from(stock.volume()) * u64::from(book.cohort(first).unwrap().workability_q16()) / 65535
    );
    // Force the exact same cell, same count, and same stock quantities to
    // hold a different admitted cohort. This test swaps two intact original
    // rows to preserve global identity custody; it is not a new paint action.
    let mut one = stage.load(0).unwrap().clone();
    let mut two = stage.load(2).unwrap().clone();
    one[0].cell = 2;
    two[0].cell = 0;
    stage.changed.insert(0, two);
    stage.changed.insert(2, one);
    row.capture(&mut stage, &brush, 0, true).unwrap();
    assert_eq!(row.parts[0].cohort, second);
    assert_eq!(row.height, stock.volume());
    let b = row.eligible;
    assert_eq!(
        u64::from(b),
        u64::from(stock.volume()) * u64::from(book.cohort(second).unwrap().workability_q16()) / 65535
    );
    assert_ne!(a, b);
    // Poison inactive capacity. No retained offer or row can become a donor
    // after exclusion, same coordinate reuse, or a newly empty cell.
    row.offers.fill(u32::MAX);
    row.capture(&mut stage, &brush, 0, false).unwrap();
    assert!(!row.writable && row.parts.is_empty());
    assert_eq!(row.height, 0);
    assert_eq!(row.eligible, 0);
    assert_eq!(row.offers, [0; MAX_COHORTS_PER_CELL]);
    row.capture(&mut stage, &brush, 1, true).unwrap();
    assert!(row.writable && row.parts.is_empty());
    assert_eq!(row.eligible, 0);
    assert_eq!(row.offers, [0; MAX_COHORTS_PER_CELL]);
    row.capture(&mut stage, &brush, 2, true).unwrap();
    assert_eq!(row.parts[0].cohort, first);
    assert_eq!(row.eligible, a);
    assert_eq!(row.offers, [a, 0, 0, 0]);
    let swapped = stage.finish().unwrap();
    assert_eq!(swapped.custody(), book.custody());
    assert_eq!(swapped.cohorts(), book.cohorts());
    for id in [first, second] {
        assert_eq!(swapped.cohort_custody(id), book.cohort_custody(id));
    }
}

#[test]
fn cohort_flow_scratch_exact_staged_rows_receipts_and_highwater_across_masks() {
    let mut book = new_layer(9, 4);
    let a = add(&mut book, 10, Stock::new([8000, 0, 0, 0, 6000]).unwrap(), Medium::Neat, 0.5);
    book.advance(book.owner(), Environment::default(), 8 * 24).unwrap();
    let b = add(&mut book, 10, Stock::new([0, 1100, 222, 0, 1600]).unwrap(), Medium::Bodied, 1.0);
    let c = add(&mut book, 11, Stock::new([33, 77, 0, 121, 333]).unwrap(), Medium::Neat, 2.0);
    assert_ne!(a, b);
    assert_ne!(b, c);
    assert!(book.cell(10).unwrap().fixed().volume() > 0);
    let saved = book.encode();
    let brush = Brush::start(&book, None, 65535, false).unwrap();
    let mut actual = Stage::start(&book);
    let mut prior = Stage::start(&book);
    let mut scratch = FlowScratch::default();
    let mut unused = FlowScratch::default();
    let mut r = FlowReceipt::default();
    let mut old = FlowReceipt::default();
    let base = Rates { drag: ONE / 2, leveling: ONE / 3, ..Rates::default() };
    let mut highwater = None;
    let steps = [
        (0, 0, 9, 4, Motion { x: ONE as i16, y: 0 }, base, 0u8),
        (1, 0, 2, 2, Motion { x: 0, y: -(ONE as i16) }, base, 1),
        (2, 0, 5, 3, Motion { x: -512, y: 512 }, Rates { yield_threshold: ONE / 8, ..base }, 2),
        (0, 0, 9, 4, Motion::default(), Rates { viscosity: ONE, ..base }, 3),
        (0, 0, 9, 4, Motion { x: 0, y: ONE as i16 }, base, 4),
        (0, 0, 1, 1, Motion::default(), base, 5),
        (0, 0, 9, 4, Motion { x: -(ONE as i16), y: 0 }, base, 6),
    ];
    for (x, y, w, h, m, rates, case) in steps {
        let rect = Rect::new(book.owner().extent(), x, y, w, h).unwrap();
        let n = rect.pixels();
        let allowed: Vec<bool> = (0..n).map(|i| case == 0 || (i + case as usize) % 5 != 2).collect();
        let touch: Vec<u16> = (0..n)
            .map(|i| if case == 0 { ONE } else { ((i * 191 + case as usize * 337) % (usize::from(ONE) + 1)) as u16 })
            .collect();
        let p = Pulse { rect, writable: &allowed, touch: &touch };
        advect(&mut actual, &brush, p, m, rates, &mut r, &mut scratch).unwrap();
        fresh_reference::advect_fresh_reference(&mut prior, &brush, p, m, rates, &mut old, &mut unused).unwrap();
        assert_eq!(actual.changed, prior.changed, "exact ordered staged rows at case {case}");
        assert_eq!(actual.rows, prior.rows);
        assert_eq!(actual.dirty, prior.dirty);
        assert_eq!(r, old);
        if case == 0 {
            assert!(r.moved > 0 && r.edges > 0);
            assert_eq!(scratch.field.len(), n);
            assert_eq!(scratch.flux.len(), n);
            assert_eq!(scratch.arrivals.len(), n);
            highwater = Some((
                scratch.field.as_ptr(),
                scratch.field.capacity(),
                scratch.flux.as_ptr(),
                scratch.flux.capacity(),
                scratch.arrivals.as_ptr(),
                scratch.arrivals.capacity(),
            ));
        }
        // No request can grow the first high-water outer arrays in this
        // fixture. Arrival row allocations are retained if used.
        assert_eq!(
            highwater,
            Some((
                scratch.field.as_ptr(),
                scratch.field.capacity(),
                scratch.flux.as_ptr(),
                scratch.flux.capacity(),
                scratch.arrivals.as_ptr(),
                scratch.arrivals.capacity()
            ))
        );
        // Poison retained arithmetic and arrival data, including inactive
        // high-water indices, to catch any later prefix-size leakage.
        for row in &mut scratch.field {
            row.offers.fill(u32::MAX);
            row.eligible = u32::MAX;
            row.height = u32::MAX;
        }
        scratch.flux.fill([u32::MAX; 4]);
        for row in &mut scratch.arrivals {
            row.clear();
            row.push(Fragment { cell: 0, cohort: a, mobile: [0, 0, 0, 0, 1], fixed: [0; CHANNELS] });
        }
    }
    r.finalize().unwrap();
    old.finalize().unwrap();
    assert_eq!(r, old);
    let actual = actual.finish().unwrap();
    let prior = prior.finish().unwrap();
    assert_eq!(actual.encode(), prior.encode());
    assert_eq!(actual.custody(), book.custody());
    assert_eq!(actual.cohorts(), book.cohorts());
    assert_eq!(actual.clock(), book.clock());
    for id in [a, b, c] {
        assert_eq!(actual.cohort_custody(id), book.cohort_custody(id));
    }
    assert_eq!(book.encode(), saved);
}
