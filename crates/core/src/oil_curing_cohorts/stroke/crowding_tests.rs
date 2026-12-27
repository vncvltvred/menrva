//! Actual chronological transport stages with independently admitted age
//! and composition. The stored book and raw projections remain exact.
use super::*;

fn make(w: u32, h: u32) -> Layer {
    Layer::empty(Owner::new(947, 0, Extent::new(w, h).unwrap(), planes::PALETTE_LAYOUT).unwrap()).unwrap()
}
fn add(l: &mut Layer, cell: u32, p: u32, b: u32, depth: f64) -> CohortId {
    let s = Stock::new([p, 0, 0, 0, b]).unwrap();
    let mut fresh = l.fresh_supply(s, Formulation::default(), depth, 1., 0.5).unwrap();
    l.deposit(l.owner(), &mut fresh, cell, true, s.volume()).unwrap().cohort
}
fn total_with_returned(p: &Prepared) -> Totals {
    let mut total = p.after().custody().total();
    for r in p.returned() {
        for (a, b) in total.iter_mut().zip(r.stock.units()) {
            *a += u64::from(b);
        }
    }
    total
}

#[test]
fn fresh_age_owner_crowding_exact_flow_pickup_and_fresh_deposit() {
    let mut l = make(5, 1);
    let a = add(&mut l, 0, 3072, 1024, 0.5);
    let b = add(&mut l, 3, 1024, 3072, 1.);
    assert_ne!(a, b);
    let before = l.encode();
    assert_eq!(l.cohort(a).unwrap().workability_q16(), 65535);
    assert_eq!(l.cohort(b).unwrap().workability_q16(), 65535);
    let rect = Rect::new(l.owner().extent(), 0, 0, 5, 1).unwrap();
    let bare = Pulse { rect, writable: &[true, true, false, true, true], touch: &[ONE, 0, 0, ONE, 0] };
    let east = Motion { x: ONE as i16, y: 0 };
    let move_pulse = FlowPulse { contact: bare, motion: east };
    let r = Rates { pigment_crowding: ONE, ..Rates::default() };
    for (strength, expected) in [(0, [4096, 4096]), (ONE, [256, 2304])] {
        let run = Rates { pigment_crowding: strength, ..r };
        let flow =
            stage_with_flow(&l, l.owner(), None, 8192, &[move_pulse], Rates { drag: ONE, ..run }).unwrap().unwrap();
        assert_eq!(flow.flow().moved, u64::from(expected[0] + expected[1]));
        assert_eq!(flow.flow().edges, 2);
        assert_eq!(flow.flow().cohorts[0].cohort, a);
        assert_eq!(flow.flow().cohorts[1].cohort, b);
        assert_eq!(flow.after().cell(1).unwrap().mobile().volume(), expected[0]);
        assert_eq!(flow.after().cell(4).unwrap().mobile().volume(), expected[1]);
        assert_eq!(flow.after().custody(), l.custody());
        assert_eq!(flow.after().cohorts(), l.cohorts());
        assert_eq!(flow.after().cell(2).unwrap().height(), 0);
        assert_eq!(flow.after().clock(), l.clock());
        let pick = stage(&l, l.owner(), None, 8192, &[bare], Rates { pickup: ONE, ..run }).unwrap().unwrap();
        assert_eq!(pick.receipt().picked, u64::from(expected[0] + expected[1]));
        assert_eq!(pick.receipt().deposited, 0);
        assert_eq!(pick.after().cell(0).unwrap().mobile().volume(), 4096 - expected[0]);
        assert_eq!(pick.after().cell(3).unwrap().mobile().volume(), 4096 - expected[1]);
        assert_eq!(total_with_returned(&pick), l.custody().total());
        assert_eq!(pick.returned()[0].cohort, Some(a));
        assert_eq!(pick.returned()[1].cohort, Some(b));
        let src = Stock::new([0, 1024, 0, 0, 1024]).unwrap();
        let supply = l.fresh_supply(src, Formulation::default(), 0.5, 1., 0.5).unwrap();
        let dep = stage(&l, l.owner(), Some(&supply), 8192, &[bare], Rates { deposit: ONE, ..run }).unwrap().unwrap();
        let old = stage(&l, l.owner(), Some(&supply), 8192, &[bare], Rates { deposit: ONE, ..Rates::default() })
            .unwrap()
            .unwrap();
        assert_eq!(dep.receipt(), old.receipt());
        assert_eq!(dep.after().encode(), old.after().encode());
        assert_eq!(dep.receipt().deposited, 2048);
        assert_eq!(l.encode(), before);
    }
}

#[test]
fn mixed_old_and_fresh_age_crowding_preserves_exact_fixed_and_age_cap() {
    let mut l = make(2, 1);
    let old = add(&mut l, 0, 6144, 2048, 0.5);
    l.advance(l.owner(), Environment::default(), 8 * 24).unwrap();
    let new = add(&mut l, 0, 1024, 3072, 0.5);
    let c = l.cell(0).unwrap();
    assert!(c.fixed().volume() > 0);
    let parts = l.cell_fragments(0).unwrap();
    assert_eq!(parts.len(), 2);
    let eligible: u32 = parts
        .iter()
        .map(|f| {
            (u64::from(volume(f.mobile)) * u64::from(l.cohort(f.cohort).unwrap().workability_q16()) / 65535) as u32
        })
        .sum();
    let mobile = u64::from(c.mobile().volume());
    let binder = u64::from(c.mobile().binder());
    let q = ((1024 * binder * binder) / (mobile * mobile)) as u32;
    let expected = eligible * q / 1024;
    assert!(expected > 0 && expected < eligible);
    let rect = Rect::new(l.owner().extent(), 0, 0, 2, 1).unwrap();
    let p = Pulse { rect, writable: &[true; 2], touch: &[ONE, 0] };
    let rates = Rates { pigment_crowding: ONE, ..Rates::default() };
    let mv = FlowPulse { contact: p, motion: Motion { x: ONE as i16, y: 0 } };
    let before = l.encode();
    let flow = stage_with_flow(&l, l.owner(), None, 32768, &[mv], Rates { drag: ONE, ..rates }).unwrap().unwrap();
    assert_eq!(flow.flow().moved, u64::from(expected));
    assert_eq!(flow.after().cell(1).unwrap().mobile().volume(), expected);
    assert_eq!(flow.after().cell(0).unwrap().fixed(), c.fixed());
    assert_eq!(flow.after().cell(1).unwrap().fixed(), Stock::EMPTY);
    for id in [old, new] {
        assert_eq!(flow.after().cohort_custody(id), l.cohort_custody(id));
        assert_eq!(flow.after().cohort(id), l.cohort(id));
    }
    let projected = flow.after().projection(rect).unwrap().into_planes();
    assert_eq!(
        Layer::decode_checked(flow.after().owner(), &flow.after().encode(), &projected).unwrap().encode(),
        flow.after().encode()
    );
    let pick = stage(&l, l.owner(), None, 32768, &[p], Rates { pickup: ONE, ..rates }).unwrap().unwrap();
    assert_eq!(pick.receipt().picked, u64::from(expected));
    assert_eq!(pick.after().cell(0).unwrap().fixed(), c.fixed());
    assert_eq!(total_with_returned(&pick), l.custody().total());
    assert_eq!(pick.after().clock(), l.clock());
    assert_eq!(l.encode(), before);
}
