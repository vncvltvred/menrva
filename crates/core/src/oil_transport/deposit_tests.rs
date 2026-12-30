//! Native deposit composition uses one accepted pre-dab sample even when
//! actual bristle contact distributes it over thousands of tiny cells.
use super::*;
use crate::{
    oil_curing::{Environment, Formulation},
    oil_curing_cohorts::{
        Layer,
        stroke::{Pulse, stage},
    },
    oil_transport_planes::{self as planes, Extent, Owner, Rect},
};
use std::sync::Arc;

fn stock(a: [u32; CHANNELS]) -> Stock {
    Stock::new(a).unwrap()
}
const HALF: [u32; CHANNELS] = [1024, 0, 0, 0, 1024];
const PLACED: [u32; CHANNELS] = [512, 0, 0, 0, 512];
const DAB: Rates = Rates {
    mobility: ONE,
    viscosity: 0,
    pigment_crowding: 0,
    film_depth_flow: 0,
    volatile_gradient_drag: 0,
    drag: 0,
    leveling: 0,
    yield_threshold: 0,
    pressure_squeeze: 0,
    pickup: 0,
    deposit: ONE / 2,
    setting: 0,
};
fn aged(w: u32, h: u32) -> Layer {
    Layer::empty(Owner::new(87, 1, Extent::new(w, h).unwrap(), planes::PALETTE_LAYOUT).unwrap()).unwrap()
}

#[test]
fn cumulative_sample_is_monotonic_exact_for_every_quantum_and_partition() {
    // Flat prefix-difference samples at successive cumulative quantities
    // are not guaranteed monotonic componentwise; a balanced split is.
    let amounts = stock([37, 13, 97, 1, 42]);
    let mut unit = StockPortions::new(amounts);
    let mut got = Stock::EMPTY;
    for n in 1..=amounts.volume() {
        let part = unit.take(1).unwrap();
        assert_eq!(part.volume(), 1);
        got.add(part);
        let mut split = StockPortions::new(amounts);
        assert_eq!(split.take(n).unwrap(), got, "same cumulative endpoint regardless of recipient grouping");
        assert_eq!(split.remaining(), amounts.volume() - n);
    }
    assert_eq!(got, amounts);
    assert_eq!(unit.remaining(), 0);
    assert!(unit.take(1).is_none());
    assert_eq!(unit.take(0), Some(Stock::EMPTY));
    // Many unequal age-lot slots, including zeros and the reserved slot.
    let weights: Vec<u32> = (0..66).map(|i| i % 7).collect();
    let mut prefix = vec![0];
    for &n in &weights {
        prefix.push(prefix.last().copied().unwrap() + n);
    }
    let total = *prefix.last().unwrap();
    let mut got = vec![0; weights.len()];
    let mut next = vec![0; weights.len()];
    for i in 0..total {
        cumulative_quota_delta(&prefix, i, i + 1, &mut next).unwrap();
        assert_eq!(next.iter().sum::<u32>(), 1);
        for (a, &b) in got.iter_mut().zip(&next) {
            *a += b;
        }
        cumulative_quota_delta(&prefix, 0, i + 1, &mut next).unwrap();
        assert_eq!(got, next);
    }
    assert_eq!(got, weights);
}

#[test]
fn legacy_and_age_tracked_accepted_deposit_composition_is_footprint_partition_independent() {
    // Identical 1024-quantum accepted deposit in 1, 16, or 1024 equal
    // receivers, with the real conservative kernels. Previously the
    // 1024 one-quantum receivers exhausted only binder.
    for side in [1usize, 4, 32] {
        let count = side * side;
        let writable = vec![true; count];
        let touch = vec![ONE; count];
        let mut film = Film::empty(side, side).unwrap();
        let mut brush = BrushLoad::new(4096, stock(HALF)).unwrap();
        let r = film
            .step(&mut brush, Contact { writable: &writable, touch: &touch, motion: Motion::default() }, DAB)
            .unwrap();
        assert_eq!((r.deposited, r.picked, r.moved, r.fixed), (1024, 0, 0, 0));
        assert_eq!(brush.stock().units(), PLACED);
        assert_eq!(film.totals(&BrushLoad::empty(1).unwrap()), PLACED.map(u64::from));
        assert!(film.cells().iter().all(|c| c.height() == (1024 / count) as u32));
        assert!(film.cells().iter().all(|c| c.fixed() == Stock::EMPTY));

        let book = aged(side as u32, side as u32);
        let supply = book.fresh_supply(stock(HALF), Formulation::default(), 1., 1., 0.5).unwrap();
        let rect = Rect::new(book.owner().extent(), 0, 0, side as u32, side as u32).unwrap();
        let p = Pulse { rect, writable: &writable, touch: &touch };
        let prior = book.encode();
        let prep = stage(&book, book.owner(), Some(&supply), 4096, &[p], DAB).unwrap().unwrap();
        let r = prep.receipt();
        assert_eq!((r.deposited, r.picked), (1024, 0));
        assert_eq!(r.deposited_fresh, PLACED.map(u64::from));
        assert_eq!(r.returned_fresh, PLACED);
        assert_eq!(prep.after().custody().mobile, PLACED.map(u64::from));
        assert_eq!(prep.after().custody().fixed, [0; CHANNELS]);
        assert_eq!(prep.returned().len(), 1);
        assert!(prep.returned().iter().all(|lot| lot.cohort.is_none() && lot.stock.units() == PLACED));
        assert_eq!(prep.after().cohorts().len(), 1);
        for i in 0..count {
            let c = prep.after().cell(i as u32).unwrap();
            assert_eq!(c, film.cells()[i], "same unaged workability and relative geometry, exact same stock");
        }
        assert_eq!(book.encode(), prior);
        assert_eq!(supply.stock().units(), HALF);
    }
}

#[test]
fn deposit_headroom_clips_before_stock_sample_and_preserves_original_fixed_film() {
    let fixed = stock([0, 0, 0, 0, CELL_CAP - 1]);
    let mut film = Film::from_cells(2, 1, vec![Cell::new(Stock::EMPTY, fixed).unwrap(), Cell::default()]).unwrap();
    let mut brush = BrushLoad::new(4096, stock(HALF)).unwrap();
    let r = film
        .step(&mut brush, Contact { writable: &[true; 2], touch: &[ONE; 2], motion: Motion::default() }, DAB)
        .unwrap();
    assert_eq!(r.deposited, 513, "do not redistribute the 511 clipped units to the other cell");
    assert_eq!(film.cells()[0].height(), CELL_CAP);
    assert_eq!(film.cells()[1].height(), 512);
    assert_eq!(film.cells()[0].fixed(), fixed);
    assert_eq!(brush.stock().units(), [768, 0, 0, 0, 767]);

    let mut book = aged(2, 1);
    let mut supply = book.fresh_supply(fixed, Formulation::default(), 0.5, 1., 0.5).unwrap();
    book.deposit(book.owner(), &mut supply, 0, true, CELL_CAP - 1).unwrap();
    book.advance(book.owner(), Environment::default(), 8 * 24).unwrap();
    let old = book.cell(0).unwrap();
    assert!(old.fixed().volume() > 0);
    let supply = book.fresh_supply(stock(HALF), Formulation::default(), 2., 1., 0.5).unwrap();
    let p =
        Pulse { rect: Rect::new(book.owner().extent(), 0, 0, 2, 1).unwrap(), writable: &[true; 2], touch: &[ONE; 2] };
    let prep = stage(&book, book.owner(), Some(&supply), 4096, &[p], DAB).unwrap().unwrap();
    assert_eq!(prep.receipt().deposited, 513);
    assert_eq!(prep.receipt().deposited_fresh, [256, 0, 0, 0, 257]);
    assert_eq!(prep.receipt().returned_fresh, [768, 0, 0, 0, 767]);
    assert_eq!(prep.after().cell(0).unwrap().height(), CELL_CAP);
    assert_eq!(prep.after().cell(0).unwrap().fixed(), old.fixed());
    assert_eq!(prep.after().cell(1).unwrap().height(), 512);
    assert_eq!(prep.after().custody().fixed, book.custody().fixed);
}

#[test]
fn multi_lot_pickup_and_later_deposit_preserve_exact_origin_across_tiny_recipients() {
    for side in [1u32, 4, 32] {
        let width = side.max(2);
        let mut book = aged(width, side + 1);
        let extent = book.owner().extent();
        let stock_a = stock(HALF);
        let stock_b = stock([0, 1024, 0, 0, 1024]);
        let mut a = book.fresh_supply(stock_a, Formulation::default(), 0.5, 1., 0.5).unwrap();
        let id_a = book.deposit(book.owner(), &mut a, width * side, true, 2048).unwrap().cohort;
        let mut b = book.fresh_supply(stock_b, Formulation::default(), 2., 1., 0.5).unwrap();
        let id_b = book.deposit(book.owner(), &mut b, width * side + 1, true, 2048).unwrap().cohort;
        assert_ne!(id_a, id_b);
        let first = Pulse { rect: Rect::new(extent, 0, side, 2, 1).unwrap(), writable: &[true; 2], touch: &[ONE; 2] };
        let allowed = vec![true; (side * side) as usize];
        let touch = vec![ONE; allowed.len()];
        let second = Pulse { rect: Rect::new(extent, 0, 0, side, side).unwrap(), writable: &allowed, touch: &touch };
        let rates = Rates { pickup: ONE, deposit: ONE / 4, ..DAB };
        let only = stage(&book, book.owner(), None, 8192, &[first], rates).unwrap().unwrap();
        assert_eq!((only.receipt().picked, only.receipt().deposited), (4096, 0));
        assert_eq!(only.returned().iter().map(|r| r.stock.volume()).sum::<u32>(), 4096);
        let prep = stage(&book, book.owner(), None, 8192, &[first, second], rates).unwrap().unwrap();
        assert_eq!((prep.receipt().picked, prep.receipt().deposited), (4096, 1024));
        assert_eq!(prep.receipt().returned_fresh, [0; CHANNELS]);
        assert_eq!(prep.receipt().returned_existing, [768, 768, 0, 0, 1536]);
        assert_eq!(prep.returned().len(), 2);
        for (id, expected, left) in
            [(id_a, [256, 0, 0, 0, 256], [768, 0, 0, 0, 768]), (id_b, [0, 256, 0, 0, 256], [0, 768, 0, 0, 768])]
        {
            assert_eq!(prep.after().cohort_custody(id).unwrap().mobile, expected);
            assert_eq!(prep.returned().iter().find(|r| r.cohort == Some(id)).unwrap().stock.units(), left);
        }
        assert_eq!(prep.after().custody().total(), [256, 256, 0, 0, 512]);
        assert_eq!(prep.after().custody().fixed, book.custody().fixed);
        assert_eq!(prep.after().cohorts().len(), 2);
        assert_eq!(prep.after().clock(), book.clock());
        for y in 0..side {
            for x in 0..side {
                assert_eq!(prep.after().cell(y * width + x).unwrap().height(), 1024 / (side * side));
            }
        }
        let (ww, hh) = extent.size();
        let rect = Rect::new(extent, 0, 0, ww, hh).unwrap();
        let raw = prep.after().projection(rect).unwrap().into_planes();
        assert_eq!(Layer::decode_checked(prep.after().owner(), &prep.after().encode(), &raw).unwrap(), *prep.after());
    }
}

fn actual_pen(palette: Option<Arc<crate::spectral_palette::Palette>>, cure: Option<crate::wet_material::CureSettings>) {
    use crate::{
        CanvasSession, PenSample, PointerKind,
        history_size_tests::{gpu, new_canvas},
        wet_material::WetSettings,
    };
    let g = gpu().expect("actual native deposit apportionment requires GPU");
    let s = new_canvas(&g, 96, 96);
    s.set_brush_size(1.);
    s.set_brush_opacity(0.8);
    let recipe = WetSettings {
        continuous_contact: true,
        stroke_load: 2048,
        binder_share: ONE / 2,
        mobility: ONE,
        viscosity: 0,
        drag: 0,
        leveling: 0,
        pickup: 0,
        deposit: ONE / 2,
        ..WetSettings::default()
    };
    if let Some(p) = palette {
        assert!(s.set_bound_wet_material_settings(recipe, Some(p), cure));
    } else {
        assert!(s.set_wet_material_settings(Some(recipe)));
    }
    let capture = |s: &CanvasSession| {
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        st.flush();
        let id = st.doc.current();
        let c = st.canvas.as_ref().unwrap();
        let g = st.gpu.as_ref().unwrap();
        let store = c.store(id).cloned();
        let visible = c.read_layer(g, id).unwrap();
        let raw =
            store.as_ref().map(|store| store.planes.iter().map(|p| c.read_layer(g, *p).unwrap()).collect::<Vec<_>>());
        (visible, raw, store, c.history_at())
    };
    let blank = capture(&s);
    assert!(blank.2.is_none() && blank.0.iter().all(|&v| v == 0));
    // The actual native brush engine's stationary tap settles one real dab.
    // Large nominal tip + finite 2048 charge places many tiny amounts.
    s.stroke_begin(
        PointerKind::Stylus,
        vec![PenSample { x: 48., y: 48., pressure: 1., tilt: 0.4, orientation: 0.7, roll: 0., time_ms: 100. }],
    );
    s.stroke_end(Vec::new());
    let receipt = s.wet_material_receipt().expect("native accepted tap");
    assert_eq!(receipt.continuous_dabs, 1);
    assert_eq!(receipt.source, HALF);
    let d = u32::try_from(receipt.deposited).unwrap();
    assert!((32..=1024).contains(&d), "finite actual tap budget {d}");
    let expected = [d / 2, 0, 0, 0, d - d / 2];
    let left = [1024 - expected[0], 0, 0, 0, 1024 - expected[4]];
    assert_eq!(receipt.returned_stock, left);
    assert_eq!((receipt.picked, receipt.moved, receipt.fixed), (0, 0, 0));
    let actual = capture(&s);
    let raw = actual.1.as_ref().unwrap();
    let extent = Extent::new(96, 96).unwrap();
    let custody = planes::validate_full(extent, raw).unwrap();
    assert_eq!(custody.mobile, expected.map(u64::from));
    assert_eq!(custody.fixed, [0; CHANNELS]);
    let cells = planes::extract(extent, Rect::new(extent, 0, 0, 96, 96).unwrap(), raw).unwrap().film().unwrap();
    assert!(
        cells.cells().iter().filter(|c| c.mobile().volume() == 1).count() > 0,
        "actual tiny recipient witness, not a single aggregate cell"
    );
    if cure.is_some() {
        let age = s.wet_cohort_receipt().unwrap();
        let r = age.stroke.unwrap();
        assert_eq!(r.deposited_fresh, expected.map(u64::from));
        assert_eq!(r.returned_fresh, left);
        assert_eq!(r.returned_existing, [0; CHANNELS]);
        assert_eq!(age.returned_lots.len(), 1);
        assert!(age.returned_lots[0].cohort.is_none());
        assert_eq!(age.returned_lots[0].stock.units(), left);
        let b = actual.2.as_ref().unwrap().material.as_ref().unwrap();
        let owner = Owner::new(s.shared.lock().doc.current().0, b.revision(), extent, planes::PALETTE_LAYOUT).unwrap();
        let book = Layer::decode_checked(owner, b.cohorts().unwrap().bytes().unwrap(), raw).unwrap();
        assert_eq!(book.custody().mobile, expected.map(u64::from));
    }
    assert_eq!(actual.3.0, blank.3.0 + 1);
    assert!(s.undo().is_some());
    let prior = capture(&s);
    assert_eq!((&prior.0, &prior.1, &prior.2), (&blank.0, &blank.1, &blank.2));
    assert!(s.redo().is_some());
    let restored = capture(&s);
    assert_eq!((&restored.0, &restored.1, &restored.2), (&actual.0, &actual.1, &actual.2));
    assert_eq!(g.errors(), 0);
}

#[test]
fn actual_legacy_single_dab_broad_tiny_recipients_keep_accepted_composition() {
    actual_pen(None, None);
}
#[test]
#[ignore = "requires native GPU and original CIE fixture"]
fn actual_palette_and_aged_single_dab_broad_tiny_recipients_keep_accepted_composition() {
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    actual_pen(Some(palette.clone()), None);
    actual_pen(Some(palette), Some(crate::wet_material::CureSettings::default()));
}
