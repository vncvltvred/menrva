//! Pre-scratch allocation reference, copied from the exact kernel preimage.
//! Independently corrected face apportionment is shared, as for deposit and
//! pickup: this comparator isolates scratch storage, not the old bias.
//! Test-only: no alternate native mode.
use super::*;

impl Film {
    pub(crate) fn step_fresh_reference(
        &mut self,
        brush: &mut BrushLoad,
        contact: Contact<'_>,
        rates: Rates,
    ) -> Result<Report, Error> {
        let n = self.cells.len();
        if contact.writable.len() != n || contact.touch.len() != n {
            return Err(Error::Length);
        }
        if !rates.valid() || contact.touch.iter().any(|&v| v > ONE) {
            return Err(Error::Rate);
        }
        if !contact.motion.valid() {
            return Err(Error::Motion);
        }
        let mut report = Report::default();
        self.advect_fresh_reference(contact, rates, &mut report);
        self.exchange_fresh_reference(brush, contact, rates, &mut report);
        if rates.setting > 0 {
            for (cell, &allowed) in self.cells.iter_mut().zip(contact.writable) {
                if !allowed {
                    continue;
                }
                let v = cell.mobile.volume();
                // Round up a nonzero setting dose so a final tiny remainder
                // can finish. This is a quantized virtual phase transition,
                // NOT evaporation, oxidation or a real drying clock.
                let q = (u64::from(v) * u64::from(rates.setting)).div_ceil(u64::from(ONE)) as u32;
                cell.fixed.add(cell.mobile.take(q));
                report.fixed += u64::from(q);
            }
        }
        Ok(report)
    }
    fn advect_fresh_reference(&mut self, c: Contact<'_>, r: Rates, report: &mut Report) {
        if r.mobility == 0 || r.viscosity == ONE || (r.drag == 0 && r.leveling == 0) {
            return;
        }
        let n = self.cells.len();
        let mut flux = vec![[0u32; 4]; n];
        // Donor and destination amounts are all ORIGINAL for this phase.
        // Movement-directed drag and downhill leveling are separate offers.
        for (i, request) in flux.iter_mut().enumerate() {
            if !c.writable[i] {
                continue;
            }
            let source = self.cells[i];
            let wet = source.mobile.volume();
            let cap = r.wet_response(wet);
            if cap == 0 {
                continue;
            }
            let drag = scaled(scaled(cap, r.drag), c.touch[i]);
            let mut wanted = [0u32; 4];
            for (d, w) in wanted.iter_mut().enumerate() {
                let Some(j) = self.neighbor(i, d) else { continue };
                if !c.writable[j] {
                    continue;
                }
                let dest = self.cells[j];
                let slope = source.height().saturating_sub(dest.height());
                // Bounded local leveling: at most a quarter of the chosen
                // height difference per face, and never move fixed film.
                let level = scaled(r.wet_response(slope), r.leveling) / 4;
                let direction = c.motion.in_direction(d);
                let directed = scaled(drag, direction);
                *w = r.flow_offer(directed + level, slope, c.touch[i], direction).min(dest.space());
            }
            // Directional drag and height-driven leveling both spend
            // the same responsive mobile-stock budget. Changing two
            // controls cannot bypass mobility or viscosity.
            *request = allocate_faces(wanted, cap);
        }
        // Several sources may converge. Each recipient's ORIGINAL free space
        // is apportioned across its incoming face offers. This cannot borrow
        // room from another outgoing edge in the same phase.
        for i in 0..n {
            if !c.writable[i] {
                continue;
            }
            let mut incoming = [0u32; 4];
            for (d, q) in incoming.iter_mut().enumerate() {
                if let Some(j) = self.neighbor(i, d) {
                    *q = flux[j][(d + 2) % 4];
                }
            }
            let accepted = allocate_faces(incoming, self.cells[i].space());
            for (d, &q) in accepted.iter().enumerate() {
                if let Some(j) = self.neighbor(i, d) {
                    flux[j][(d + 2) % 4] = q;
                }
            }
        }
        // Keep the original donor composition separate from incoming amounts.
        // A receiver never sends the just-arrived material farther this pulse.
        let old: Vec<Stock> = self.cells.iter().map(|cell| cell.mobile).collect();
        for (i, donor) in old.into_iter().enumerate() {
            if flux[i] == [0; 4] {
                continue;
            }
            let (_, portions) = split_face_stock(donor, flux[i]).unwrap();
            for (d, &q) in flux[i].iter().enumerate() {
                if q == 0 {
                    continue;
                }
                let j = self.neighbor(i, d).expect("accepted cardinal edge");
                let portion = portions[d];
                self.cells[i].mobile.subtract(portion);
                self.cells[j].mobile.add(portion);
                report.moved += u64::from(q);
                report.flux_edges += 1;
            }
        }
    }
    fn exchange_fresh_reference(&mut self, brush: &mut BrushLoad, c: Contact<'_>, r: Rates, report: &mut Report) {
        if r.pickup == 0 && r.deposit == 0 {
            return;
        }
        let n = self.cells.len();
        let mut wants = vec![0u32; n];
        let mut weights = vec![0u32; n];
        let mut max_touch = 0u16;
        for (i, cell) in self.cells.iter().enumerate() {
            if !c.writable[i] || c.touch[i] == 0 {
                continue;
            }
            let touch = c.touch[i];
            wants[i] = scaled(scaled(r.wet_response(cell.mobile.volume()), r.pickup), touch);
            if cell.space() > 0 {
                weights[i] = u32::from(touch);
                max_touch = max_touch.max(touch);
            }
        }
        let mut pickups = vec![0u32; n];
        let total: u64 = wants.iter().map(|&q| u64::from(q)).sum();
        allocate(&wants, total.min(u64::from(brush.space())), &mut pickups);
        let mut deposits = vec![0u32; n];
        // Original brush paint only; pickup and deposit cannot increase one
        // another's budget within one exchange. Deposition is driven by the
        // explicitly supplied brush load, not synthesized from target opacity.
        let volume = scaled(scaled(brush.stock.volume(), r.deposit), max_touch);
        // Deposit weights are not capacity offers; distribute volume by
        // normalized footprint weight, then use ORIGINAL cell headroom.
        distribute(&weights, u64::from(volume), &mut deposits);
        // Capacity clipping is still local (unused offers stay on the
        // brush). Determine the EXACT accepted total before any pickup,
        // sample composition once, then share that sample cumulatively.
        // Repeated take(1) on a shrinking 50/50 stock otherwise drains
        // binder first and leaves a falsely pigment-rich returned brush.
        for (d, cell) in deposits.iter_mut().zip(&self.cells) {
            *d = (*d).min(cell.space());
        }
        let accepted = deposits.iter().copied().sum::<u32>();
        let mut old_brush = brush.stock;
        let mut sample = StockPortions::new(old_brush.take(accepted));
        let mut got = Stock::EMPTY;
        let mut pickup_periods = std::collections::HashMap::new();
        for i in 0..n {
            let q = pickups[i];
            let d = deposits[i];
            // Eligibility and room were measured after flux, before this
            // cell's pickup; no new room is borrowed from that pickup.
            let source = self.cells[i].mobile.units();
            let carried =
                Stock(pickup_partition(&mut pickup_periods, source, source, q).expect("accepted local pickup volume"));
            self.cells[i].mobile.subtract(carried);
            got.add(carried);
            let placed = sample.take(d).expect("accepted recipient volume");
            self.cells[i].mobile.add(placed);
            report.picked += u64::from(q);
            report.deposited += u64::from(d);
        }
        debug_assert_eq!(sample.remaining(), 0);
        old_brush.add(got);
        brush.stock = old_brush;
        debug_assert!(brush.stock.volume() <= brush.capacity);
    }
}

fn seed_film(w: usize, h: usize, mut seed: u64) -> Film {
    let cells = (0..w * h)
        .map(|i| {
            let mut n = || {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                ((seed >> 32) as u32) % 701
            };
            if i % 19 == 0 {
                Cell::new(Stock::new([0, 0, 0, 0, 3]).unwrap(), Stock::new([0, 0, 0, 0, CELL_CAP - 3]).unwrap())
                    .unwrap()
            } else {
                let mobile = Stock::new([n(), n(), n(), n(), n()]).unwrap();
                let fixed = Stock::new([n(), n(), n(), n(), n()]).unwrap();
                Cell::new(mobile, fixed).unwrap()
            }
        })
        .collect();
    Film::from_cells(w, h, cells).unwrap()
}
fn load() -> BrushLoad {
    BrushLoad::new(25_000, Stock::new([2001, 4003, 6005, 17, 9000]).unwrap()).unwrap()
}
fn compare(
    f: &mut Film,
    brush: &mut BrushLoad,
    contact: Contact<'_>,
    rates: Rates,
    scratch: &mut PulseScratch,
) -> Report {
    let conserved = f.totals(brush);
    let prior = f.clone();
    let mut reference = prior.clone();
    let mut old_load = *brush;
    let expected = reference.step_fresh_reference(&mut old_load, contact, rates).unwrap();
    let got = f.step_with_scratch(brush, contact, rates, scratch).unwrap();
    assert_eq!(got, expected);
    assert_eq!(&*f, &reference);
    assert_eq!(*brush, old_load);
    assert_eq!(f.totals(brush), conserved);
    for ((a, b), &w) in f.cells.iter().zip(&prior.cells).zip(contact.writable) {
        if !w {
            assert_eq!(a, b);
        }
        assert!(a.height() <= CELL_CAP);
        for (x, y) in a.fixed.units().into_iter().zip(b.fixed.units()) {
            assert!(x >= y);
        }
    }
    assert!(scratch.pickup_periods.is_empty(), "capacity can survive, numerical phases cannot");
    got
}

#[test]
fn transport_scratch_reuses_disjoint_quad_storage_donor_snapshot_and_restarts_local_phase() {
    let mut scratch = PulseScratch::default();
    assert_eq!((scratch.words.capacity(), scratch.donors.capacity(), scratch.pickup_periods.capacity()), (0, 0, 0));
    let w = 32;
    let h = 16;
    let n = w * h;
    let all = vec![true; n];
    let touch = vec![ONE; n];
    let contact = Contact { writable: &all, touch: &touch, motion: Motion { x: 512, y: -512 } };
    let r = Rates {
        mobility: ONE,
        viscosity: 128,
        drag: ONE / 2,
        leveling: ONE / 4,
        pickup: ONE / 8,
        deposit: ONE / 3,
        setting: 7,
        ..Rates::default()
    };
    let f0 = seed_film(w, h, 7);
    let mut f = f0.clone();
    let mut b = load();
    let got = compare(&mut f, &mut b, contact, r, &mut scratch);
    assert!(got.moved > 0 && got.picked > 0 && got.deposited > 0 && got.fixed > 0);
    assert_eq!(scratch.words.len(), n);
    assert_eq!(scratch.donors.len(), n);
    let words_ptr = scratch.words.as_ptr();
    let donors_ptr = scratch.donors.as_ptr();
    let caps = (scratch.words.capacity(), scratch.donors.capacity(), scratch.pickup_periods.capacity());
    assert!(caps.0 >= n && caps.1 >= n && caps.2 > 0);
    // Repeating the identical real workload cannot grow any of these
    // capacities. The map has the same maximum number of distinct keys.
    for _ in 0..4 {
        let mut f = f0.clone();
        let mut b = load();
        // Force stale-buffer detection independent of the first outcome.
        scratch.words.fill([u32::MAX; 4]);
        scratch.donors.fill(Stock::new([12, 34, 56, 78, 90]).unwrap());
        compare(&mut f, &mut b, contact, r, &mut scratch);
        assert_eq!((scratch.words.as_ptr(), scratch.donors.as_ptr()), (words_ptr, donors_ptr));
        assert_eq!((scratch.words.capacity(), scratch.donors.capacity(), scratch.pickup_periods.capacity()), caps);
    }
    // Smaller footprint. The exchange view's four contiguous regions
    // are re-sliced at the current n, not the retained high-water size.
    let mut f = seed_film(5, 3, 9);
    let mut b = load();
    let allowed = [true, false, true, true, true, true, true, true, true, false, true, true, true, true, true];
    let touch = [ONE, 0, 500, ONE, 0, 200, ONE, ONE, ONE, 0, ONE, 0, ONE, 500, ONE];
    let c = Contact { writable: &allowed, touch: &touch, motion: Motion { x: -(ONE as i16), y: 0 } };
    compare(&mut f, &mut b, c, r, &mut scratch);
    assert_eq!(scratch.words.len(), 15);
    assert_eq!(scratch.donors.len(), 15);
    assert_eq!((scratch.words.as_ptr(), scratch.donors.as_ptr()), (words_ptr, donors_ptr));
    // A one-cell identical donor's canonical first unit is binder.
    // Reusing its previous cyclic phase would incorrectly pick pigment
    // from the second independent cell/actual dab.
    let original =
        Film::from_cells(1, 1, vec![Cell::new(Stock::new([1, 0, 0, 0, 1]).unwrap(), Stock::EMPTY).unwrap()]).unwrap();
    for _ in 0..3 {
        let mut f = original.clone();
        let mut b = BrushLoad::empty(8).unwrap();
        compare(
            &mut f,
            &mut b,
            Contact { writable: &[true], touch: &[ONE], motion: Motion::default() },
            Rates { pickup: ONE / 2, ..Rates::default() },
            &mut scratch,
        );
        assert_eq!(b.stock().units(), [0, 0, 0, 0, 1]);
        assert_eq!(f.cells()[0].mobile().units(), [1, 0, 0, 0, 0]);
        assert_eq!(scratch.words.as_ptr(), words_ptr);
        assert_eq!(scratch.donors.as_ptr(), donors_ptr);
    }
}

#[test]
fn transport_scratch_varying_masks_dimensions_phases_and_readonly_refusal_match_preimage() {
    let mut scratch = PulseScratch::default();
    let mut seed = 0x197015u64;
    let mut next = |n: u32| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        ((seed >> 32) as u32) % (n + 1)
    };
    let mut totals = [0u64; 4];
    for (w, h) in [(16, 16), (1, 1), (31, 3), (32, 32), (8, 7), (1, 24), (32, 32)] {
        let n = w * h;
        let mut f = seed_film(w, h, 31);
        let mut b = load();
        for i in 0..48 {
            let touch = (0..n).map(|_| next(u32::from(ONE)) as u16).collect::<Vec<_>>();
            let allowed = (0..n).map(|_| next(5) != 0).collect::<Vec<_>>();
            let x = next(2 * u32::from(ONE)) as i16 - ONE as i16;
            let rem = ONE - x.unsigned_abs();
            let y = next(2 * u32::from(rem)) as i16 - rem as i16;
            let mut rate = || next(u32::from(ONE)) as u16;
            let mut r = Rates {
                mobility: rate(),
                viscosity: rate(),
                pigment_crowding: 0,
                film_depth_flow: 0,
                volatile_gradient_drag: 0,
                drag: rate(),
                leveling: rate(),
                yield_threshold: rate() / 2,
                pressure_squeeze: 0,
                pickup: rate(),
                deposit: rate(),
                setting: rate() / 24,
            };
            match i % 5 {
                0 => {
                    r.pickup = 0;
                    r.deposit = 0;
                } // transport only
                1 => {
                    r.drag = 0;
                    r.leveling = 0;
                } // exchange only
                2 => {
                    r.drag = 0;
                    r.leveling = 0;
                    r.pickup = 0;
                    r.deposit = 0;
                } // setting only
                3 => r = Rates { mobility: 0, ..Rates::default() },
                _ => {}
            }
            let report = compare(
                &mut f,
                &mut b,
                Contact { writable: &allowed, touch: &touch, motion: Motion { x, y } },
                r,
                &mut scratch,
            );
            for (a, v) in totals.iter_mut().zip([report.moved, report.picked, report.deposited, report.fixed]) {
                *a += v;
            }
        }
    }
    assert!(totals.into_iter().all(|v| v > 0));
    // Old contents remain byte-identical on validation refusal, including
    // a formerly allocated work/donor high-water. The caller sees no
    // material or brush mutation and can safely reuse storage afterwards.
    let work = scratch.words.clone();
    let donors = scratch.donors.clone();
    let caps = (scratch.words.capacity(), scratch.donors.capacity(), scratch.pickup_periods.capacity());
    let mut f = seed_film(1, 1, 77);
    let before = f.clone();
    let mut b = load();
    let old = b;
    for (c, r, e) in [
        (Contact { writable: &[], touch: &[ONE], motion: Motion::default() }, Rates::default(), Error::Length),
        (Contact { writable: &[true], touch: &[ONE + 1], motion: Motion::default() }, Rates::default(), Error::Rate),
        (
            Contact { writable: &[true], touch: &[ONE], motion: Motion { x: i16::MIN, y: 0 } },
            Rates::default(),
            Error::Motion,
        ),
        (
            Contact { writable: &[true], touch: &[ONE], motion: Motion::default() },
            Rates { viscosity: ONE + 1, ..Rates::default() },
            Error::Rate,
        ),
    ] {
        assert_eq!(f.step_with_scratch(&mut b, c, r, &mut scratch), Err(e));
        assert_eq!(f, before);
        assert_eq!(b, old);
        assert_eq!(scratch.words, work);
        assert_eq!(scratch.donors, donors);
        assert_eq!((scratch.words.capacity(), scratch.donors.capacity(), scratch.pickup_periods.capacity()), caps);
        assert_eq!(f.step_fresh_reference(&mut b, c, r), Err(e));
        assert_eq!(f, before);
        assert_eq!(b, old);
    }
    compare(
        &mut f,
        &mut b,
        Contact { writable: &[true], touch: &[ONE], motion: Motion::default() },
        Rates { pickup: ONE / 4, deposit: ONE / 2, ..Rates::default() },
        &mut scratch,
    );
}
