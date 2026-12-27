//! Actual finite film pulses. Controlled local inventories make the
//! concentration response independently distinguishable from height,
//! global viscosity, pressure, deposit, and the fixed network.
use super::*;

fn stock(p: u32, b: u32) -> Stock {
    Stock::new([p, 0, 0, 0, b]).unwrap()
}
fn donor(p: u32, b: u32) -> Cell {
    Cell::new(stock(p, b), stock(37, 91)).unwrap()
}
fn contact(touch: &'static [u16], motion: Motion) -> Contact<'static> {
    Contact { writable: &[true, true], touch, motion }
}

#[test]
fn crowding_exact_ratios_and_monotone_bounded_response() {
    let r = Rates { pigment_crowding: ONE, ..Rates::default() };
    assert_eq!(r.crowding_gate(0, 0), ONE);
    assert_eq!(r.crowding_gate(4096, 0), 0);
    assert_eq!(r.crowding_gate(4096, 1024), 64);
    assert_eq!(r.crowding_gate(4096, 2048), 256);
    assert_eq!(r.crowding_gate(4096, 3072), 576);
    assert_eq!(r.crowding_gate(4096, 4096), ONE);
    assert_eq!(Rates { pigment_crowding: 512, ..r }.crowding_gate(4096, 1024), 544);
    assert_eq!(Rates::default().crowding_gate(CELL_CAP, 1), ONE);
    for n in [1, 17, 4096, CELL_CAP] {
        let mut previous = 0;
        for b in 0..=n {
            let q = r.crowding_gate(n, b);
            assert!(q >= previous && q <= ONE);
            previous = q;
        }
        let mut previous = ONE;
        for s in 0..=ONE {
            let q = Rates { pigment_crowding: s, ..r }.crowding_gate(n, n / 3);
            assert!(q <= previous);
            previous = q;
        }
    }
}

#[test]
fn crowding_local_ratio_changes_actual_drag_level_squeeze_and_pickup_exactly_once() {
    let r = Rates { pigment_crowding: ONE, ..Rates::default() };
    for (paint, cap) in [(donor(3072, 1024), 256), (donor(1024, 3072), 2304)] {
        let initial = Film::from_cells(2, 1, vec![paint, Cell::default()]).unwrap();
        let east = Motion { x: ONE as i16, y: 0 };
        for (rates, motion, touch, pressure, moved, picked) in [
            (Rates { drag: ONE, ..r }, east, &[ONE, 0], None, cap, 0),
            (Rates { leveling: ONE, ..r }, Motion::default(), &[ONE, 0], None, (4224 * cap / 4096) / 4, 0),
            (Rates { pressure_squeeze: ONE, ..r }, Motion::default(), &[ONE, 0], Some(&[ONE, 0][..]), cap / 4, 0),
            (Rates { pickup: ONE, ..r }, Motion::default(), &[ONE, 0], None, 0, cap),
        ] {
            let mut film = initial.clone();
            let mut brush = BrushLoad::empty(8192).unwrap();
            let before = film.totals(&brush);
            let c = contact(touch, motion);
            let report = film.step_with_pressure(&mut brush, c, pressure, rates, &mut PulseScratch::default()).unwrap();
            assert_eq!(report.moved, u64::from(moved));
            assert_eq!(report.picked, u64::from(picked));
            assert_eq!(film.cell(1, 0).unwrap().mobile().volume(), moved);
            assert_eq!(film.cell(0, 0).unwrap().mobile().volume(), 4096 - moved - picked);
            assert_eq!(film.cell(0, 0).unwrap().fixed(), paint.fixed());
            assert_eq!(film.totals(&brush), before);
            assert_eq!(brush.stock().volume(), picked);
            let mut neutral = initial.clone();
            let mut empty = BrushLoad::empty(8192).unwrap();
            let report0 = neutral
                .step_with_pressure(
                    &mut empty,
                    c,
                    pressure,
                    Rates { pigment_crowding: 0, ..rates },
                    &mut PulseScratch::default(),
                )
                .unwrap();
            assert!(report0.moved > report.moved || report0.picked > report.picked);
            assert_eq!(neutral.totals(&empty), before);

            // Composition does not change the original explicit global
            // zero-mobility or fully resistant viscosity endpoints.
            for blocked in [Rates { mobility: 0, ..rates }, Rates { viscosity: ONE, ..rates }] {
                let mut stopped = initial.clone();
                let mut brush = BrushLoad::empty(8192).unwrap();
                let result =
                    stopped.step_with_pressure(&mut brush, c, pressure, blocked, &mut PulseScratch::default()).unwrap();
                assert_eq!(result, Report::default());
                assert_eq!(stopped, initial);
            }
        }
    }
}

#[test]
fn crowding_neither_relay_nor_new_source_or_destination_gate() {
    let rich = donor(3072, 1024);
    let initial = Film::from_cells(3, 1, vec![rich, Cell::default(), Cell::default()]).unwrap();
    let mut output = initial.clone();
    let mut brush = BrushLoad::empty(8192).unwrap();
    let rates = Rates { drag: ONE, pigment_crowding: ONE, ..Rates::default() };
    let motion = Motion { x: ONE as i16, y: 0 };
    let c = Contact { writable: &[true; 3], touch: &[ONE; 3], motion };
    let before = output.totals(&brush);
    let first = output.step(&mut brush, c, rates).unwrap();
    assert_eq!(first.moved, 256);
    assert_eq!(output.cell(2, 0).unwrap().height(), 0);
    assert_eq!(output.cell(1, 0).unwrap().mobile().units(), stock(192, 64).units());
    output.step(&mut brush, c, rates).unwrap();
    assert_eq!(output.cell(2, 0).unwrap().mobile().volume(), 16);
    assert_eq!(output.totals(&brush), before);

    let mut stopped = initial.clone();
    let barred = Contact { writable: &[true, false, true], ..c };
    assert_eq!(stopped.step(&mut brush, barred, rates).unwrap(), Report::default());
    assert_eq!(stopped, initial);
    let invalid = Rates { pigment_crowding: ONE + 1, ..rates };
    assert_eq!(stopped.step(&mut brush, c, invalid), Err(Error::Rate));
    assert_eq!(stopped, initial);

    // A newly introduced brush load is still deposited by the independent
    // original footprint/space rule, not the destination's composition.
    let mut a = Film::from_cells(2, 1, vec![rich, donor(1024, 3072)]).unwrap();
    let mut b = a.clone();
    let mut x = BrushLoad::new(8192, stock(1536, 512)).unwrap();
    let mut y = x;
    let dep = Rates { deposit: ONE, ..Rates::default() };
    let c = contact(&[ONE; 2], Motion::default());
    let receipt = a.step(&mut x, c, dep).unwrap();
    assert_eq!(receipt.deposited, 2048);
    assert_eq!(b.step(&mut y, c, Rates { pigment_crowding: ONE, ..dep }).unwrap(), receipt);
    assert_eq!(a, b);
    assert_eq!(x, y);

    let mut bare = Film::from_cells(2, 1, vec![donor(4096, 0), Cell::default()]).unwrap();
    let original = bare.clone();
    assert_eq!(bare.step(&mut brush, contact(&[ONE, 0], motion), rates).unwrap(), Report::default());
    assert_eq!(bare, original);
    let mut binder = Film::from_cells(2, 1, vec![donor(0, 4096), Cell::default()]).unwrap();
    let mut legacy = binder.clone();
    let c = contact(&[ONE, 0], motion);
    assert_eq!(binder.step(&mut brush, c, rates).unwrap().moved, 4096);
    assert_eq!(legacy.step(&mut brush, c, Rates { pigment_crowding: 0, ..rates }).unwrap().moved, 4096);
    assert_eq!(binder, legacy);
}
