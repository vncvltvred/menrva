//! Native settled-dab parity: chronology may restrict genuinely workable
//! stock, but must not independently change the same fresh Neat response.
use super::*;
use crate::oil_curing::{Environment, Formulation, Medium};
use crate::oil_curing_cohorts::{CohortId, Layer};
use crate::oil_transport::{CELL_CAP, CHANNELS, Motion, ONE, Stock};
use crate::oil_transport_planes::{Owner, PALETTE_LAYOUT};

fn initial(extent: Extent, units: [u32; CHANNELS], formulation: Formulation) -> (Layer, CohortId) {
    let mut book = Layer::empty(Owner::new(83, 0, extent, PALETTE_LAYOUT).unwrap()).unwrap();
    let index = book.index(4, 1).unwrap();
    let stock = Stock::new(units).unwrap();
    let mut lot = book.fresh_supply(stock, formulation, 0.5, 1., 0.5).unwrap();
    let id = book.deposit(book.owner(), &mut lot, index, true, stock.volume()).unwrap().cohort;
    (book, id)
}
fn dabs<'a>(tip: Tip<'a>, reverse: bool) -> [ContactDab<'a>; 2] {
    let at = |x: f32| ContactDab {
        dab: Dab { center: [x, 1.5], radius: 0.5, roundness: 1., angle: 0., alpha: 1., opacity: 1., flip: [false; 2] },
        tip,
    };
    // The first actual dab has no donor in its admitted one-cell halo.
    // The second touches the donor exactly, with all four writable faces.
    [at(if reverse { 6.5 } else { 0.5 }), at(4.5)]
}
fn at(region: &Region, x: u32, y: u32) -> Cell {
    let (ox, oy, w, h) = region.rect().xywh();
    assert!(x >= ox && x < ox + w && y >= oy && y < oy + h);
    region.film().unwrap().cell((x - ox) as usize, (y - oy) as usize).unwrap()
}
fn rates(mobility: u16, viscosity: u16, drag: u16, leveling: u16) -> Rates {
    Rates { mobility, viscosity, drag, leveling, pickup: 0, deposit: 0, setting: 0, ..Rates::default() }
}

#[test]
fn ordinary_and_chronological_fresh_actual_dab_flow_share_one_response_budget() {
    let extent = Extent::new(7, 3).unwrap();
    let (book, id) = initial(extent, [2048, 0, 0, 0, 2048], Formulation::default());
    assert_eq!(book.cohort(id).unwrap().workability_q16(), u16::MAX);
    assert_eq!(book.clock(), 0);
    let saved = book.encode();
    let tip_pixels = [255; 64];
    let tip = Tip::new(8, &tip_pixels).unwrap();
    let brush = BrushLoad::empty(65535).unwrap();
    // Independent integer witness: 4096 × 256/1024 × 512/1024=512.
    // Each level face requests 128. Full signed drag adds 512 to
    // east (or west); combined [128,640,128,128] owes cap 512
    // once, hence [64,320,64,64], not the prior ordinary 1024 total.
    for (r, reverse, wanted) in [
        (rates(256, 512, ONE, ONE), false, [64, 320, 64, 64]),
        (rates(256, 512, ONE, ONE), true, [64, 64, 64, 320]),
        (rates(256, 512, ONE, 0), false, [0, 512, 0, 0]),
        (rates(256, 512, 0, ONE), false, [128; 4]),
        (rates(ONE, 512, ONE, ONE), false, [256, 1280, 256, 256]),
        (rates(ONE, 0, ONE, ONE), false, [512, 2560, 512, 512]),
        (rates(0, 0, ONE, ONE), false, [0; 4]),
        (rates(ONE, ONE, ONE, ONE), false, [0; 4]),
        (rates(256, 512, 0, 0), false, [0; 4]),
    ] {
        let d = dabs(tip, reverse);
        let b = bounds(extent, &d).unwrap().unwrap();
        let raw = book.projection(b.captured).unwrap();
        let actual = stroke(extent, b, raw.clone(), &d, brush, r, &mut Renderer::default()).unwrap();
        let chronological = cohort_path::cohort_stroke(
            extent,
            b,
            &raw,
            &book,
            book.owner(),
            None,
            65535,
            &d,
            r,
            &mut Renderer::default(),
        )
        .unwrap();
        let moved = wanted.iter().sum::<u32>();
        if moved == 0 {
            assert!(actual.is_none() && chronological.is_none());
            assert_eq!(book.encode(), saved);
            continue;
        }
        let actual = actual.unwrap();
        let chronological = chronological.unwrap();
        assert_eq!(actual.raw, chronological.raw, "identical native encoded raw stock");
        assert_eq!(actual.report.moved, u64::from(moved));
        assert_eq!(actual.load_after, brush);
        assert_eq!(actual.report.picked, 0);
        assert_eq!(actual.report.deposited, 0);
        let flow = chronological.flow.as_ref().unwrap();
        assert_eq!(flow.moved, u64::from(moved));
        assert_eq!(
            flow.signed,
            [i64::from(wanted[1]) - i64::from(wanted[3]), i64::from(wanted[2]) - i64::from(wanted[0])]
        );
        assert_eq!(flow.edges, wanted.iter().filter(|&&v| v > 0).count() as u32);
        assert_eq!(actual.report.flux_edges, flow.edges);
        let expected = |x, y| match (x, y) {
            (4, 0) => wanted[0],
            (5, 1) => wanted[1],
            (4, 2) => wanted[2],
            (3, 1) => wanted[3],
            (4, 1) => 4096 - moved,
            _ => 0,
        };
        let (x0, y0, w, h) = actual.raw.rect().xywh();
        for y in y0..y0 + h {
            for x in x0..x0 + w {
                let n = expected(x, y);
                let cell = at(&actual.raw, x, y);
                assert_eq!(cell.mobile().units(), [n / 2, 0, 0, 0, n / 2], "{x},{y}");
                assert_eq!(cell.fixed(), Stock::EMPTY);
            }
        }
        for (d, n) in wanted.into_iter().enumerate() {
            let a = [u64::from(n / 2), 0, 0, 0, u64::from(n / 2)];
            assert_eq!(flow.directions[d], a);
            assert_eq!(flow.cohorts[0].directions[d], a);
        }
        assert_eq!(chronological.prepared.after().cohort(id), book.cohort(id));
        assert_eq!(chronological.prepared.after().cohort_custody(id), book.cohort_custody(id));
        assert_eq!(chronological.prepared.after().custody(), book.custody());
        assert_eq!(chronological.prepared.after().clock(), 0);
        assert_eq!(book.encode(), saved);
    }
}

#[test]
fn shared_response_cap_leaves_fixed_height_and_headroom_custody() {
    let mut field = Film::empty(3, 3).unwrap();
    let mobile = Stock::new([400, 0, 0, 0, 400]).unwrap();
    let fixed = Stock::new([8192, 0, 0, 0, 8192]).unwrap();
    // A tall fixed film can drive a slope but cannot create mobile amount
    // or bypass the reduction in its tiny remaining responsive stock.
    let mut cells = field.cells().to_vec();
    cells[4] = Cell::new(mobile, fixed).unwrap();
    field = Film::from_cells(3, 3, cells).unwrap();
    let initial = field.clone();
    let mut brush = BrushLoad::empty(1000).unwrap();
    let before = field.totals(&brush);
    let rate = rates(512, 512, ONE, ONE);
    let contact = t::Contact { writable: &[true; 9], touch: &[ONE; 9], motion: Motion { x: ONE as i16, y: 0 } };
    let report = field.step(&mut brush, contact, rate).unwrap();
    assert_eq!(report.moved, 200);
    assert_eq!(field.cell(1, 1).unwrap().mobile().volume(), 600);
    assert_eq!(field.cell(1, 1).unwrap().fixed(), fixed);
    assert_eq!(field.totals(&brush), before);
    assert_eq!(brush.stock(), Stock::EMPTY);
    for (i, cell) in field.cells().iter().enumerate() {
        if i != 4 {
            assert_eq!(cell.fixed(), Stock::EMPTY);
        }
    }
    let mut stalled = initial.clone();
    let mut empty = BrushLoad::empty(1000).unwrap();
    assert_eq!(stalled.step(&mut empty, contact, rates(0, 0, ONE, ONE)).unwrap().moved, 0);
    assert_eq!(stalled, initial);
    // Competing accepted faces still cannot spend receiver outflow or
    // exceed the exact outgoing/incoming offers.
    for budget in [0, 1, 17, CELL_CAP] {
        let offers = [5, 65535, 40, 2];
        let accepted = t::allocate_faces(offers, budget);
        assert_eq!(accepted.iter().sum::<u32>(), budget.min(offers.iter().sum()));
        assert!(accepted.iter().zip(offers).all(|(a, b)| *a <= b));
    }
}

#[test]
fn aged_native_flow_retains_stricter_workability_and_original_fixed_cohort_stock() {
    let extent = Extent::new(7, 3).unwrap();
    let (mut book, older) = initial(extent, [4000, 0, 0, 0, 4000], Formulation::default());
    book.advance(book.owner(), Environment::default(), 8 * 24).unwrap();
    let donor = book.index(4, 1).unwrap();
    let stock = Stock::new([0, 4000, 0, 0, 4000]).unwrap();
    let mut fresh = book
        .fresh_supply(stock, Formulation { medium: Medium::Bodied, ..Formulation::default() }, 2., 1., 0.5)
        .unwrap();
    let younger = book.deposit(book.owner(), &mut fresh, donor, true, stock.volume()).unwrap().cohort;
    assert_ne!(older, younger);
    let old = book.cohort(older).unwrap();
    let young = book.cohort(younger).unwrap();
    assert!(old.born() < young.born() && young.born() == book.clock());
    assert!(old.workability_q16() < u16::MAX && young.workability_q16() < u16::MAX);
    let fixed = book.cell(donor).unwrap().fixed();
    assert!(fixed.volume() > 0);
    let original = book.encode();
    let raw_mobile = book.cell(donor).unwrap().mobile().volume();
    // Independent exact integer eligible sum by originally retained cohort,
    // not height (which also includes fixed film) or palette display RGB.
    let eligible = book
        .cell_fragments(donor)
        .unwrap()
        .iter()
        .map(|f| {
            let mobile = f.mobile().iter().map(|&n| u64::from(n)).sum::<u64>();
            (mobile * u64::from(book.cohort(f.cohort()).unwrap().workability_q16()) / 65535) as u32
        })
        .sum::<u32>();
    assert!(eligible < raw_mobile);
    let cap = (eligible / 2) / 2;
    assert!(cap > 0 && cap < raw_mobile / 4);
    let tip_pixels = [255; 64];
    let d = dabs(Tip::new(8, &tip_pixels).unwrap(), false);
    let b = bounds(extent, &d).unwrap().unwrap();
    let raw = book.projection(b.captured).unwrap();
    let result = cohort_path::cohort_stroke(
        extent,
        b,
        &raw,
        &book,
        book.owner(),
        None,
        65535,
        &d,
        rates(512, 512, ONE, ONE),
        &mut Renderer::default(),
    )
    .unwrap()
    .unwrap();
    assert_eq!(result.flow.as_ref().unwrap().moved, u64::from(cap));
    assert_eq!(result.prepared.after().cell(donor).unwrap().mobile().volume(), raw_mobile - cap);
    assert_eq!(result.prepared.after().cell(donor).unwrap().fixed(), fixed);
    assert_eq!(result.prepared.after().clock(), book.clock());
    assert_eq!(result.prepared.after().cohorts(), book.cohorts());
    assert_eq!(result.prepared.after().custody(), book.custody());
    for id in [older, younger] {
        assert_eq!(result.prepared.after().cohort_custody(id), book.cohort_custody(id));
        assert!(result.flow.as_ref().unwrap().cohorts.iter().any(|c| c.cohort == id));
    }
    assert_eq!(result.raw, result.prepared.after().projection(result.raw.rect()).unwrap());
    assert_eq!(Layer::decode(&result.prepared.after().encode()).unwrap(), *result.prepared.after());
    assert_eq!(book.encode(), original);
}
