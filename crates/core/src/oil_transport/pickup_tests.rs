//! Sparse pickup must not repeatedly round one-unit takes toward the last
//! eligible cohort or the binder channel. Fixtures exercise real local
//! stock/capacity, not probability-only mass conservation.
use super::*;
use crate::{
    oil_curing::{Environment, Formulation, OilFamily},
    oil_curing_cohorts::{
        Layer,
        stroke::{Pulse, stage},
    },
    oil_transport_planes::{self as planes, Extent, Owner, Rect},
};

fn stock(units: [u32; CHANNELS]) -> Stock {
    Stock::new(units).unwrap()
}
const A: [u32; CHANNELS] = [2, 0, 0, 0, 2];
const B: [u32; CHANNELS] = [0, 2, 0, 0, 2];
fn rates(pickup: u16, deposit: u16) -> Rates {
    Rates { pickup, deposit, ..Rates::default() }
}

#[test]
fn cyclic_pickup_preserves_first_sample_and_every_local_wrapping_capacity() {
    for weights in [[4, 4, 0, 0, 0], [1, 3, 2, 5, 1], [0, 3, 0, 7, 9], [2, 0, 0, 0, 2], [0, 0, 0, 0, 5]] {
        let original = stock(weights);
        for first in 1..=original.volume() {
            let mut quota = CyclicQuota::new(weights, first).unwrap();
            let mut before = original;
            assert_eq!(quota.take(first).unwrap(), before.take(first).units());
            // Advance every possible phase, then sample every admissible
            // local volume. Even a wrap cannot spend a donor twice.
            for phase in 0..original.volume() {
                let mut probe = CyclicQuota::new(weights, first).unwrap();
                probe.take(phase).unwrap();
                let mut got = [0u32; CHANNELS];
                for _ in 0..original.volume() {
                    let one = probe.take(1).unwrap();
                    assert_eq!(one.iter().sum::<u32>(), 1);
                    for (a, b) in got.iter_mut().zip(one) {
                        *a += b;
                    }
                }
                assert_eq!(got, weights);
                for q in 0..=original.volume() {
                    let mut probe = CyclicQuota::new(weights, first).unwrap();
                    probe.take(phase).unwrap();
                    let got = probe.take(q).unwrap();
                    assert_eq!(got.iter().sum::<u32>(), q);
                    assert!(got.iter().zip(weights).all(|(&a, b)| a <= b));
                }
            }
        }
    }
    let mut q = CyclicQuota::new([4, 4], 1).unwrap();
    assert_eq!(q.take(1), Some([0, 1])); // canonical first one-shot
    assert_eq!(q.take(1), Some([1, 0]));
    assert!(q.take(9).is_none());
}

#[test]
fn ordinary_sparse_pickup_keeps_channel_mix_and_original_fixed_room() {
    let fixed = stock([0, 0, 0, 0, 1]);
    let cell = Cell::new(stock(A), fixed).unwrap();
    let mut f = Film::from_cells(32, 1, vec![cell; 32]).unwrap();
    let mut brush = BrushLoad::empty(256).unwrap();
    let r = f
        .step(
            &mut brush,
            Contact { writable: &[true; 32], touch: &[ONE; 32], motion: Motion::default() },
            rates(ONE / 4, 0),
        )
        .unwrap();
    assert_eq!((r.picked, r.deposited), (32, 0));
    assert_eq!(brush.stock().units(), [16, 0, 0, 0, 16]);
    assert!(f.cells().iter().all(|c| c.fixed() == fixed && c.mobile().volume() == 3));

    // Both cells start with just one original unit of room. Picking up one
    // here cannot increase this dab's accepted deposit. Different supplied
    // pigment makes new and already-carried stock distinguishable.
    let fixed = stock([0, 0, 0, 0, CELL_CAP - 5]);
    let cell = Cell::new(stock(A), fixed).unwrap();
    let mut f = Film::from_cells(2, 1, vec![cell; 2]).unwrap();
    let mut brush = BrushLoad::new(20, stock(B)).unwrap();
    let r = f
        .step(
            &mut brush,
            Contact { writable: &[true; 2], touch: &[ONE; 2], motion: Motion::default() },
            rates(ONE / 4, ONE),
        )
        .unwrap();
    assert_eq!((r.picked, r.deposited), (2, 2));
    assert_eq!(brush.stock().units(), [1, 1, 0, 0, 2]);
    assert!(f.cells().iter().all(|c| c.fixed() == fixed && c.height() == CELL_CAP - 1));
}

#[test]
fn maximal_roi_combined_stock_above_u32_preserves_exact_pickup_and_deposit_custody() {
    // All of these are the actual admitted kernel limits. A single
    // pigment channel spans the overflow boundary when the film and
    // nearly full brush are counted together, not just across channels.
    assert_eq!((MAX_SIDE, MAX_CELLS, CELL_CAP, BRUSH_CAP), (256, 65_536, 65_535, 16_777_216));
    let full = Cell::new(stock([CELL_CAP, 0, 0, 0, 0]), Stock::EMPTY).unwrap();
    let hole = Cell::new(stock([CELL_CAP - 1, 0, 0, 0, 0]), Stock::EMPTY).unwrap();
    let start = Film::from_cells(MAX_SIDE, MAX_SIDE, vec![full; MAX_CELLS]).unwrap();
    let initial_brush = BrushLoad::new(BRUSH_CAP, stock([BRUSH_CAP - 1, 0, 0, 0, 0])).unwrap();
    let initial_film = [4_294_901_760u64, 0, 0, 0, 0];
    let combined = [4_311_678_975u64, 0, 0, 0, 0];
    assert_eq!(start.totals(&BrushLoad::empty(1).unwrap()), initial_film);
    assert_eq!(start.totals(&initial_brush), combined);
    assert_eq!(combined[0] - u64::from(u32::MAX), 16_711_680);

    let writable = vec![true; MAX_CELLS];
    let touch = vec![ONE; MAX_CELLS];
    let contact = Contact { writable: &writable, touch: &touch, motion: Motion::default() };
    let exchange = rates(ONE, ONE);
    let first_receipt = Report { picked: 1, ..Report::default() };

    let mut film = start.clone();
    let mut brush = initial_brush;
    let mut scratch = PulseScratch::default();
    // The actual native stroke path reuses this owner; the public
    // pulse convenience route creates fresh scratch. Both are real.
    assert_eq!(film.step_with_scratch(&mut brush, contact, exchange, &mut scratch).unwrap(), first_receipt);
    assert_eq!(brush.stock().units(), [BRUSH_CAP, 0, 0, 0, 0]);
    assert_eq!(brush.space(), 0);
    assert_eq!(film.totals(&brush), combined);
    // Canonical row-major prefix share floor(k / 65536) selects
    // ONLY the last source cell for the single available brush unit.
    // Full original destinations cannot accept pre-exchange brush paint.
    assert!(film.cells()[..MAX_CELLS - 1].iter().all(|&c| c == full));
    assert_eq!(film.cell(MAX_SIDE - 1, MAX_SIDE - 1), Some(hole));

    {
        let mut fresh = start.clone();
        let mut same = initial_brush;
        assert_eq!(fresh.step(&mut same, contact, exchange).unwrap(), first_receipt);
        assert!(fresh == film);
        assert_eq!(same, brush);
    }

    // A second pickup-ONLY pulse is exactly idle: no capacity remains
    // on the brush. The now-existing one-unit hole does not get filled.
    {
        let mut no_pickup_room = film.clone();
        let mut full_brush = brush;
        assert_eq!(
            no_pickup_room.step_with_scratch(&mut full_brush, contact, rates(ONE, 0), &mut scratch).unwrap(),
            Report::default()
        );
        assert!(no_pickup_room == film);
        assert_eq!(full_brush, brush);
        assert_eq!(no_pickup_room.totals(&full_brush), combined);
    }
    // With BOTH rates still enabled, the hole is now ORIGINAL room
    // for the new pulse. One deposit is legitimate. It cannot create
    // pickup room in the original full brush until the next pulse.
    assert_eq!(
        film.step_with_scratch(&mut brush, contact, exchange, &mut scratch).unwrap(),
        Report { deposited: 1, ..Report::default() }
    );
    assert!(film == start);
    assert_eq!(brush, initial_brush);
    assert_eq!(film.totals(&brush), combined);
    assert_eq!(film.step_with_scratch(&mut brush, contact, exchange, &mut scratch).unwrap(), first_receipt);
    assert!(film.cells()[..MAX_CELLS - 1].iter().all(|&c| c == full));
    assert_eq!(film.cell(MAX_SIDE - 1, MAX_SIDE - 1), Some(hole));
    assert_eq!(brush.stock().units(), [BRUSH_CAP, 0, 0, 0, 0]);
    assert_eq!(film.totals(&brush), combined);

    // Complementary wide-allocation control: an initially empty full
    // capacity brush takes exactly 256 from EVERY identical donor.
    // The last prefix product is 72,056,494,526,300,160.
    let mut wide = start;
    let mut empty_brush = BrushLoad::empty(BRUSH_CAP).unwrap();
    assert_eq!(
        wide.step_with_scratch(&mut empty_brush, contact, exchange, &mut scratch).unwrap(),
        Report { picked: u64::from(BRUSH_CAP), ..Report::default() }
    );
    assert_eq!(empty_brush.stock().units(), [BRUSH_CAP, 0, 0, 0, 0]);
    assert_eq!(wide.totals(&empty_brush), initial_film);
    let donor = Cell::new(stock([CELL_CAP - 256, 0, 0, 0, 0]), Stock::EMPTY).unwrap();
    assert!(wide.cells().iter().all(|&c| c == donor));
}

fn seed(owner: Owner, rect: Rect) -> (Layer, Layer, Layer) {
    let mut book = Layer::empty(owner).unwrap();
    let n = rect.pixels() as u32;
    let allowed = vec![true; rect.pixels()];
    let touches = vec![ONE; rect.pixels()];
    let p = Pulse { rect, writable: &allowed, touch: &touches };
    let first = book.fresh_supply(stock(A.map(|x| x * n)), Formulation::default(), 1., 0., 0.5).unwrap();
    let old = stage(&book, book.owner(), Some(&first), first.stock().volume(), &[p], rates(0, ONE))
        .unwrap()
        .unwrap()
        .after()
        .clone();
    book = old.clone();
    book.advance(book.owner(), Environment::new(20., 0.5, 0., 0.).unwrap(), 1).unwrap();
    let older = book.clone();
    assert_eq!(older.cohorts()[0].network_q16(), 0);
    let fresh = book
        .fresh_supply(
            stock(B.map(|x| x * n)),
            Formulation { oil: OilFamily::WalnutLike, ..Formulation::default() },
            1.,
            0.,
            0.5,
        )
        .unwrap();
    let both = stage(&book, book.owner(), Some(&fresh), fresh.stock().volume(), &[p], rates(0, ONE))
        .unwrap()
        .unwrap()
        .after()
        .clone();
    assert_eq!(both.cohorts().len(), 2);
    let (x, y, w, h) = rect.xywh();
    let width = owner.extent().size().0;
    for cy in y..y + h {
        for cx in x..x + w {
            let parts = both.cell_fragments(cy * width + cx).unwrap();
            assert_eq!(parts.len(), 2);
            assert_eq!(parts[0].mobile(), A.map(|x| x as u16));
            assert_eq!(parts[1].mobile(), B.map(|x| x as u16));
        }
    }
    (old, older, both)
}

#[test]
fn aged_sparse_equal_workability_pickup_does_not_favor_newer_lot_or_binder() {
    let extent = Extent::new(8, 4).unwrap();
    let rect = Rect::new(extent, 0, 0, 8, 4).unwrap();
    let (_, _, book) = seed(Owner::new(91, 0, extent, planes::PALETTE_LAYOUT).unwrap(), rect);
    let p = Pulse { rect, writable: &[true; 32], touch: &[ONE; 32] };
    let before = book.encode();
    let prep = stage(&book, book.owner(), None, 256, &[p], rates(ONE / 8, 0)).unwrap().unwrap();
    assert_eq!((prep.receipt().picked, prep.receipt().deposited), (32, 0));
    let first = book.cell_fragments(0).unwrap()[0].cohort();
    let second = book.cell_fragments(0).unwrap()[1].cohort();
    assert_ne!(first, second);
    assert_eq!(prep.returned().len(), 2);
    for (id, expected) in [(first, [8, 0, 0, 0, 8]), (second, [0, 8, 0, 0, 8])] {
        let lot = prep.returned().iter().find(|r| r.cohort == Some(id)).unwrap();
        assert_eq!(lot.stock.units(), expected);
        assert_eq!(prep.after().cohort(id).unwrap().chemistry(), book.cohort(id).unwrap().chemistry());
        assert_eq!(prep.after().cohort(id).unwrap().born(), book.cohort(id).unwrap().born());
        assert_eq!(prep.after().cohort(id).unwrap().exported(), expected.map(u64::from));
    }
    assert_eq!(prep.receipt().returned_existing, [8, 8, 0, 0, 16]);
    assert_eq!(prep.after().custody().fixed, book.custody().fixed);
    for i in 0..32 {
        assert_eq!(prep.after().cell(i).unwrap().height(), 7);
    }
    let raw = prep.after().projection(rect).unwrap().into_planes();
    assert_eq!(Layer::decode_checked(prep.after().owner(), &prep.after().encode(), &raw).unwrap(), *prep.after());
    assert_eq!(book.encode(), before);
}

#[test]
#[ignore = "requires native GPU and original CIE fixture"]
fn actual_aged_pen_sparse_pickup_preserves_old_new_and_channel_origin_on_reopen() {
    use crate::{
        CanvasSession, PenSample, PointerKind,
        history_size_tests::{folder, gpu, new_canvas, opened, text},
        oil_render,
        wet_material::{CureSettings, WetSettings},
    };
    use menrva_engine::{
        geom::IRect,
        material_binding::{BlobKind, BlobRef, MaterialBinding},
    };
    let g = gpu().expect("actual aged pickup native GPU required");
    let [palette, _] = oil_render::spectral_fixture_pair();
    let s = new_canvas(&g, 64, 64);
    let id = s.shared.lock().doc.current();
    let extent = Extent::new(64, 64).unwrap();
    let all = Rect::new(extent, 0, 0, 64, 64).unwrap();
    let rect = Rect::new(extent, 16, 16, 32, 32).unwrap();
    let (old, advance, both) = seed(Owner::new(id.0, 0, extent, planes::PALETTE_LAYOUT).unwrap(), rect);
    // Install an independently seeded exact typed carrier and its real
    // spectral projection through native transactions, preserving actual
    // consecutive revisions. The subsequent pickup uses public pen input.
    let commit = |s: &CanvasSession, book: &Layer| {
        let raw = book.projection(all).unwrap().into_planes();
        let mut renderer = oil_render::Renderer::for_palette(palette.clone());
        let vis = renderer
            .region([64, 64], oil_render::Rect { x: 0, y: 0, w: 64, h: 64 }, |x, y| book.cell((y * 64 + x) as u32).ok())
            .unwrap()
            .rgba;
        let binding = MaterialBinding::new(
            book.owner().revision(),
            BlobRef::from_body(BlobKind::Palette, palette.wire_arc()).unwrap(),
            Some(BlobRef::from_body(BlobKind::Cohorts, book.encode().into()).unwrap()),
        )
        .unwrap();
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        st.flush();
        let (c, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        assert!(
            c.commit_bound_oil_material_region(
                g,
                &st.doc,
                id,
                c.id(),
                c.layer_version(id),
                IRect::from_size(64, 64),
                &vis,
                &raw,
                binding
            )
            .unwrap()
        );
    };
    for book in [&old, &advance, &both] {
        commit(&s, book);
    }
    let capture = |s: &CanvasSession| {
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        st.flush();
        let c = st.canvas.as_ref().unwrap();
        let g = st.gpu.as_ref().unwrap();
        let store = c.store(id).unwrap();
        let raw = store.planes.iter().map(|p| c.read_layer(g, *p).unwrap()).collect::<Vec<_>>();
        let b = store.material.clone().unwrap();
        let owner = Owner::new(id.0, b.revision(), extent, planes::PALETTE_LAYOUT).unwrap();
        let book = Layer::decode_checked(owner, b.cohorts().unwrap().bytes().unwrap(), &raw).unwrap();
        (c.read_layer(g, id).unwrap(), raw, b, book)
    };
    let before = capture(&s);
    assert_eq!(before.3, both);
    let flow = WetSettings {
        continuous_contact: true,
        stroke_load: 0,
        drag: 0,
        leveling: 0,
        pickup: ONE / 4,
        mobility: ONE,
        viscosity: 0,
        deposit: 0,
        ..WetSettings::default()
    };
    s.set_brush_size(1.);
    s.set_brush_opacity(0.99);
    assert!(s.set_bound_wet_material_settings(flow, None, Some(CureSettings::default())));
    s.stroke_begin(
        PointerKind::Stylus,
        vec![PenSample { x: 32., y: 32., pressure: 1., tilt: 0.4, orientation: 0.6, roll: 0., time_ms: 100. }],
    );
    s.stroke_end(Vec::new());
    let r = s.wet_material_receipt().unwrap();
    assert_eq!(r.continuous_dabs, 1);
    let picked = r.picked;
    assert!(picked >= 4 && picked <= 1024);
    assert_eq!((r.deposited, r.moved, r.fixed), (0, 0, 0));
    let after = capture(&s);
    let mut touched = 0u64;
    for i in 0..4096 {
        let old = before.3.cell(i).unwrap();
        let new = after.3.cell(i).unwrap();
        let diff = old.height() - new.height();
        assert!(diff <= 1);
        touched += u64::from(diff);
    }
    assert_eq!(picked, touched, "actual real one-quantum recipient source cells");
    let lots = s.wet_cohort_receipt().unwrap().returned_lots;
    assert_eq!(lots.len(), 2);
    let first = before.3.cell_fragments(16 * 64 + 16).unwrap()[0].cohort();
    let second = before.3.cell_fragments(16 * 64 + 16).unwrap()[1].cohort();
    for (id, n, channel) in [(first, picked / 2, 0usize), (second, picked - picked / 2, 1usize)] {
        let lot = lots.iter().find(|r| r.cohort == Some(id)).unwrap();
        let mut want = [0u32; CHANNELS];
        want[channel] = (n / 2) as u32;
        want[BINDER] = (n - n / 2) as u32;
        assert_eq!(lot.stock.units(), want);
        assert_eq!(after.3.cohort(id).unwrap().chemistry(), before.3.cohort(id).unwrap().chemistry());
        assert_eq!(after.3.cohort(id).unwrap().exported(), want.map(u64::from));
    }
    assert_eq!(after.3.custody().fixed, before.3.custody().fixed);
    assert!(s.undo().is_some());
    assert_eq!(capture(&s), before);
    assert!(s.redo().is_some());
    assert_eq!(capture(&s), after);
    let dir = folder("actual-aged-sparse-pickup");
    assert!(s.save_if_idle(text(&dir)).unwrap());
    drop(s);
    let reopened = opened(&dir, &g);
    assert_eq!(capture(&reopened), after);
    assert!(reopened.undo().is_some());
    assert_eq!(capture(&reopened), before);
    assert!(reopened.redo().is_some());
    assert_eq!(capture(&reopened), after);
    assert_eq!(g.errors(), 0);
    drop(reopened);
    std::fs::remove_dir_all(dir).unwrap();
}
