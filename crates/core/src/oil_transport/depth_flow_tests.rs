//! Actual finite field responses on same-height donors with distinct
//! mobile depth, and identical original pressure/tangent controls.
use super::*;
fn stock(n: u32) -> Stock {
    Stock::new([n / 2, 0, 0, 0, n - n / 2]).unwrap()
}
fn cell(mobile: u32, fixed: u32) -> Cell {
    Cell::new(stock(mobile), stock(fixed)).unwrap()
}
fn contact(motion: Motion) -> Contact<'static> {
    Contact { writable: &[true, true], touch: &[ONE, 0], motion }
}
#[test]
fn depth_flow_gate_reference_endpoints_and_monotonic_response() {
    let r = Rates { film_depth_flow: ONE, leveling: ONE, ..Rates::default() };
    for (h, gate) in [(0, 0), (1, 0), (1024, 64), (2048, 256), (4096, ONE), (CELL_CAP, ONE)] {
        assert_eq!(r.film_depth_gate(h), gate);
    }
    assert_eq!(Rates { film_depth_flow: ONE / 2, ..r }.film_depth_gate(1024), 544);
    assert_eq!(Rates { film_depth_flow: 0, ..r }.film_depth_gate(1), ONE);
    assert_eq!(Rates { leveling: 0, drag: ONE, ..r }.film_depth_gate(1), ONE);
    let mut previous = 0;
    for h in 0..=CELL_CAP {
        let g = r.film_depth_gate(h);
        assert!(g >= previous && g <= ONE);
        previous = g;
    }
    for h in [0, 1, 1024, 2048, 4095, 4096, CELL_CAP] {
        let mut previous = ONE;
        for strength in 0..=ONE {
            let g = Rates { film_depth_flow: strength, ..r }.film_depth_gate(h);
            assert!(g <= previous);
            previous = g;
        }
    }
}

#[test]
fn same_total_height_different_mobile_depth_changes_leveling_and_pressure_but_not_drag() {
    let east = Motion { x: ONE as i16, y: 0 };
    let r = Rates { film_depth_flow: ONE, ..Rates::default() };
    for (c, expected) in [(cell(1024, 7168), [128, 16, 512, 584]), (cell(4096, 4096), [2048, 1024, 2048, 3584])] {
        let before = Film::from_cells(2, 1, vec![c, Cell::default()]).unwrap();
        let cases = [
            (Rates { leveling: ONE, ..r }, Motion::default(), None, expected[0]),
            (Rates { pressure_squeeze: ONE, ..r }, Motion::default(), Some(&[ONE, 0][..]), expected[1]),
            (Rates { drag: ONE / 2, ..r }, east, None, expected[2]),
            (
                Rates { drag: ONE / 2, leveling: ONE / 2, pressure_squeeze: ONE / 2, ..r },
                east,
                Some(&[ONE, 0][..]),
                expected[3],
            ),
        ];
        for (rates, motion, pressure, wanted) in cases {
            let mut film = before.clone();
            let mut brush = BrushLoad::empty(16384).unwrap();
            let stock = film.totals(&brush);
            let c = contact(motion);
            let out = film.step_with_pressure(&mut brush, c, pressure, rates, &mut PulseScratch::default()).unwrap();
            assert_eq!(out.moved, u64::from(wanted));
            assert_eq!(out.flux_edges, 1);
            assert_eq!(film.cell(1, 0).unwrap().mobile().volume(), wanted);
            assert_eq!(film.cell(0, 0).unwrap().fixed(), before.cell(0, 0).unwrap().fixed());
            assert_eq!(film.totals(&brush), stock);
            let mut neutral = before.clone();
            let report = neutral
                .step_with_pressure(
                    &mut brush,
                    c,
                    pressure,
                    Rates { film_depth_flow: 0, ..rates },
                    &mut PulseScratch::default(),
                )
                .unwrap();
            if before.cell(0, 0).unwrap().mobile().volume() >= DEPTH_FLOW_REFERENCE || !rates.film_depth_enabled() {
                assert_eq!(report, out);
                assert_eq!(neutral, film);
            } else {
                assert!(report.moved > out.moved);
            }
            assert_eq!(neutral.totals(&brush), stock);
        }
    }
}
#[test]
fn depth_flow_preserves_fixed_exclusion_global_limits_masks_and_independent_exchange() {
    let r = Rates { pressure_squeeze: ONE, film_depth_flow: ONE, ..Rates::default() };
    let c = contact(Motion::default());
    // Same mobile thickness with any different immobile relief gives the
    // same pressure offer. No actual fixed material can support mobility.
    for fixed in [0, 2048, 7168, CELL_CAP - 1024] {
        let initial = Film::from_cells(2, 1, vec![cell(1024, fixed), Cell::default()]).unwrap();
        let mut a = initial.clone();
        let mut brush = BrushLoad::empty(8192).unwrap();
        let pressure = &[ONE, 0];
        assert_eq!(
            a.step_with_pressure(&mut brush, c, Some(pressure), r, &mut PulseScratch::default()).unwrap().moved,
            16
        );
        assert_eq!(a.cell(0, 0).unwrap().fixed(), stock(fixed));
        assert_eq!(a.totals(&brush), initial.totals(&brush));
        for rates in [Rates { mobility: 0, ..r }, Rates { viscosity: ONE, ..r }, Rates { yield_threshold: ONE, ..r }] {
            let mut stopped = initial.clone();
            assert_eq!(
                stopped.step_with_pressure(&mut brush, c, Some(pressure), rates, &mut PulseScratch::default()).unwrap(),
                Report::default()
            );
            assert_eq!(stopped, initial);
        }
        let mut stopped = initial.clone();
        let mask = Contact { writable: &[true, false], ..c };
        assert_eq!(
            stopped.step_with_pressure(&mut brush, mask, Some(pressure), r, &mut PulseScratch::default()).unwrap(),
            Report::default()
        );
        assert_eq!(stopped, initial);
        let invalid = Rates { film_depth_flow: ONE + 1, ..r };
        assert_eq!(
            stopped.step_with_pressure(&mut brush, c, Some(pressure), invalid, &mut PulseScratch::default()),
            Err(Error::Rate)
        );
        assert_eq!(stopped, initial);
    }
    // The existing synchronous face admission does not relay arrivals.
    let mut a = Film::from_cells(3, 1, vec![cell(1024, 0), Cell::default(), Cell::default()]).unwrap();
    let mut brush = BrushLoad::empty(8192).unwrap();
    let touch = Contact { writable: &[true; 3], touch: &[ONE; 3], motion: Motion::default() };
    let before = a.totals(&brush);
    assert_eq!(
        a.step_with_pressure(&mut brush, touch, Some(&[ONE, 0, 0]), r, &mut PulseScratch::default()).unwrap().moved,
        16
    );
    assert_eq!(a.cell(2, 0).unwrap().height(), 0);
    // A 16-quantum arrival has a zero rounded depth gate at maximum
    // strength; later pressure need not invent an extra fluidity quantum.
    assert_eq!(a.cell(1, 0).unwrap().mobile().volume(), 16);
    assert_eq!(
        a.step_with_pressure(&mut brush, touch, Some(&[0, ONE, 0]), r, &mut PulseScratch::default()).unwrap().moved,
        0
    );
    assert_eq!(a.totals(&brush), before);

    let initial = Film::from_cells(2, 1, vec![cell(1024, 3072), Cell::default()]).unwrap();
    let mut a = initial.clone();
    let mut b = initial;
    let mut x = BrushLoad::new(8192, stock(1000)).unwrap();
    let mut y = x;
    let r = Rates { pickup: ONE / 2, deposit: ONE / 2, setting: ONE / 4, ..Rates::default() };
    assert_eq!(a.step(&mut x, c, r).unwrap(), b.step(&mut y, c, Rates { film_depth_flow: ONE, ..r }).unwrap());
    assert_eq!(a, b);
    assert_eq!(x, y);
}

#[test]
fn composition_and_mobile_depth_attenuate_distinct_parts_of_one_actual_donor_budget() {
    let initial = Film::from_cells(2, 1, vec![cell(1024, 7168), Cell::default()]).unwrap();
    let mut field = initial.clone();
    let mut brush = BrushLoad::empty(8192).unwrap();
    let prior = field.totals(&brush);
    let r = Rates {
        pigment_crowding: ONE,
        film_depth_flow: ONE,
        drag: ONE / 2,
        leveling: ONE / 2,
        pressure_squeeze: ONE / 2,
        ..Rates::default()
    };
    // Original responsive cap = 256 from actual 50% mobile binder.
    // Directed = 128 (depth does not gate drag); leveling = 16 from
    // original 8192 slope; squeeze = 2 after cap depth gate 64/1024.
    let report = field
        .step_with_pressure(
            &mut brush,
            contact(Motion { x: ONE as i16, y: 0 }),
            Some(&[ONE, 0]),
            r,
            &mut PulseScratch::default(),
        )
        .unwrap();
    assert_eq!(report.moved, 146);
    assert_eq!(field.cell(1, 0).unwrap().mobile().volume(), 146);
    assert_eq!(field.cell(0, 0).unwrap().fixed(), initial.cell(0, 0).unwrap().fixed());
    assert_eq!(field.totals(&brush), prior);
}
