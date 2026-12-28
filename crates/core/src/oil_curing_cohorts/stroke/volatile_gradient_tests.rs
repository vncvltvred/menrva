//! Exact volatile-gradient face transport from real canonical age cohorts.
//! These are virtual inventories, not measured solvent composition or time.
use super::*;
use crate::oil_curing::Medium;

fn new_book(w: u32) -> Layer {
    Layer::empty(Owner::new(982, 0, Extent::new(w, 1).unwrap(), planes::PALETTE_LAYOUT).unwrap()).unwrap()
}
fn add(l: &mut Layer, cell: u32, pigment: usize, amount: u32) -> CohortId {
    let mut channels = [0; CHANNELS];
    channels[pigment] = amount / 2;
    channels[BINDER] = amount - amount / 2;
    let stock = Stock::new(channels).unwrap();
    let formulation = Formulation { medium: Medium::VolatileBearing, ..Formulation::default() };
    let mut source = l.fresh_supply(stock, formulation, 0.5, 0., 0.5).unwrap();
    l.deposit(l.owner(), &mut source, cell, true, amount).unwrap().cohort
}
fn evaporate(l: &mut Layer) {
    let env = Environment::new_independent(20., 0.5, 0., 0., 1., 0.).unwrap();
    l.advance(l.owner(), env, 72).unwrap();
}
fn pulse<'a>(l: &Layer, allowed: &'a [bool], touch: &'a [u16]) -> FlowPulse<'a> {
    FlowPulse {
        contact: Pulse {
            rect: Rect::new(l.owner().extent(), 0, 0, l.owner().extent().size().0, 1).unwrap(),
            writable: allowed,
            touch,
        },
        motion: Motion::default(),
    }
}
fn surface(l: &Layer, cell: u32) -> Option<u16> {
    // Independent exact reduction of the actual original cohort profiles.
    let mut n = 0u128;
    let mut d = 0u128;
    for f in l.cell_fragments(cell).unwrap() {
        let b = u128::from(f.mobile()[BINDER]);
        let v = l.cohort(f.cohort()).unwrap().chemistry().cells()[0].volatile;
        n += b * (v * 65535.).floor() as u128;
        d += b;
    }
    if d == 0 { None } else { Some((n / d) as u16) }
}
fn eligibility(l: &Layer, cell: u32) -> u32 {
    l.cell_fragments(cell)
        .unwrap()
        .iter()
        .map(|f| {
            (u64::from(volume(f.mobile())) * u64::from(l.cohort(f.cohort()).unwrap().workability_q16()) / 65535) as u32
        })
        .sum()
}
fn expected(l: &Layer, src: u32, dst: u32, strength: u16, touch: u16) -> u64 {
    let delta = u64::from(surface(l, src).unwrap().abs_diff(surface(l, dst).unwrap()));
    let g = delta * 1024 / 65535;
    let drive = (u64::from(strength) * g / 1024) * u64::from(touch) / 1024;
    (u64::from(eligibility(l, src)) * drive / 1024) / 4
}
fn gradient(sign: i16) -> Rates {
    Rates { volatile_gradient_drag: sign, ..Rates::default() }
}

#[test]
fn actual_age_surface_gradient_sign_and_mixed_binder_weight_are_independent_of_workability() {
    let mut l = new_book(2);
    let old = add(&mut l, 0, 0, 8192);
    assert_eq!(add(&mut l, 1, 0, 8192), old);
    evaporate(&mut l);
    let young = add(&mut l, 0, 1, 4096);
    assert_ne!(old, young);
    assert_eq!(l.cohort(old).unwrap().chemistry().summary().average_network, 0.);
    assert_eq!((surface(&l, 0), surface(&l, 1)), (Some(9367), Some(4221)));
    let before = l.encode();
    let brush = Brush::start(&l, None, 65535, true).unwrap();
    assert_eq!(brush.mobile_surface_tracer(l.cell_fragments(0).unwrap()).unwrap(), surface(&l, 0));
    assert_eq!(brush.mobile_surface_tracer(l.cell_fragments(1).unwrap()).unwrap(), surface(&l, 1));
    assert_eq!(brush.mobile_surface_tracer(&[]).unwrap(), None);
    assert!(Brush::start(&l, None, 65535, false).unwrap().surface_tracer.is_none());

    let p = pulse(&l, &[true; 2], &[ONE; 2]);
    for (sign, src, dst, east) in [(-1024, 0, 1, true), (1024, 1, 0, false)] {
        let wanted = expected(&l, src, dst, 1024, ONE);
        // Independent rational closed-oxygen depth-profile oracle.
        assert_eq!(wanted, if east { 217 } else { 137 });
        let out = stage_with_flow(&l, l.owner(), None, 65535, &[p], gradient(sign)).unwrap().unwrap();
        assert_eq!(out.flow().moved, wanted);
        assert_eq!(out.flow().edges, 1);
        assert_eq!(out.flow().signed, [if east { wanted as i64 } else { -(wanted as i64) }, 0]);
        assert_eq!(out.after().clock(), l.clock());
        assert_eq!(out.after().cohorts(), l.cohorts());
        assert_eq!(out.after().custody(), l.custody());
        for id in [old, young] {
            assert_eq!(out.after().cohort_custody(id), l.cohort_custody(id));
        }
        for i in 0..2 {
            assert_eq!(out.after().cell(i).unwrap().fixed(), l.cell(i).unwrap().fixed());
        }
        assert_eq!(out.receipt().picked, 0);
        assert_eq!(out.receipt().deposited, 0);
        let raw = out.after().projection(p.contact.rect).unwrap().into_planes();
        assert_eq!(
            Layer::decode_checked(out.after().owner(), &out.after().encode(), &raw).unwrap().encode(),
            out.after().encode()
        );
        // Independent reduced touch and threshold. All other face drives
        // are zero, so the existing yield gate sees the gradient's own drive.
        let half = pulse(&l, &[true; 2], &[ONE / 2; 2]);
        let half_out = stage_with_flow(&l, l.owner(), None, 65535, &[half], gradient(sign)).unwrap().unwrap();
        assert_eq!(half_out.flow().moved, expected(&l, src, dst, 1024, ONE / 2));
        assert!(half_out.flow().moved < wanted);
        for rates in [
            gradient(0),
            Rates { yield_threshold: ONE, ..gradient(sign) },
            Rates { mobility: 0, ..gradient(sign) },
            Rates { viscosity: ONE, ..gradient(sign) },
        ] {
            assert!(stage_with_flow(&l, l.owner(), None, 65535, &[p], rates).unwrap().is_none());
        }
        let blocked = pulse(&l, &[true, false], &[ONE; 2]);
        assert!(stage_with_flow(&l, l.owner(), None, 65535, &[blocked], gradient(sign)).unwrap().is_none());
        assert_eq!(l.encode(), before);
    }
    assert!(matches!(stage_with_flow(&l, l.owner(), None, 65535, &[p], gradient(1025)), Err(Error::Amount)));
    assert!(matches!(stage(&l, l.owner(), None, 65535, &[p.contact], gradient(-1024)), Err(Error::Unsupported)));

    let mut plain = transport::Film::empty(2, 1).unwrap();
    let mut b = transport::BrushLoad::new(65535, Stock::EMPTY).unwrap();
    let snapshot = plain.clone();
    let contact = transport::Contact { writable: &[true; 2], touch: &[ONE; 2], motion: Motion::default() };
    assert_eq!(plain.step(&mut b, contact, gradient(-1024)), Err(transport::Error::Rate));
    assert_eq!(plain, snapshot);
    assert_eq!(b.stock(), Stock::EMPTY);
}

#[test]
fn actual_age_gradient_has_no_empty_surface_or_same_pulse_age_relay() {
    let mut l = new_book(4);
    let oldest = add(&mut l, 2, 0, 8192);
    evaporate(&mut l);
    let middle = add(&mut l, 1, 1, 8192);
    evaporate(&mut l);
    let fresh = add(&mut l, 0, 2, 8192);
    assert!(surface(&l, 0).unwrap() > surface(&l, 1).unwrap());
    assert!(surface(&l, 1).unwrap() > surface(&l, 2).unwrap());
    assert_eq!(surface(&l, 3), None);
    let p = pulse(&l, &[true; 4], &[ONE; 4]);
    let wanted = expected(&l, 0, 1, 1024, ONE) + expected(&l, 1, 2, 1024, ONE);
    assert_eq!(wanted, 519); // independent rational depth-profile witness
    let a = stage_with_flow(&l, l.owner(), None, 65535, &[p], gradient(-1024)).unwrap().unwrap();
    let b = stage_with_flow(&l, l.owner(), None, 65535, &[p], gradient(-1024)).unwrap().unwrap();
    assert_eq!(a.flow().moved, wanted);
    assert_eq!(a.flow().edges, 2);
    assert_eq!(a.flow(), b.flow());
    assert_eq!(a.after().encode(), b.after().encode());
    assert!(a.after().cell_fragments(1).unwrap().iter().any(|f| f.cohort() == fresh));
    assert!(a.after().cell_fragments(2).unwrap().iter().any(|f| f.cohort() == middle));
    assert!(a.after().cell_fragments(2).unwrap().iter().any(|f| f.cohort() == oldest));
    assert!(!a.after().cell_fragments(2).unwrap().iter().any(|f| f.cohort() == fresh));
    assert!(a.after().cell_fragments(3).unwrap().is_empty());
    for id in [oldest, middle, fresh] {
        assert_eq!(a.after().cohort_custody(id), l.cohort_custody(id));
    }
    assert_eq!(a.after().cohorts(), l.cohorts());
    assert_eq!(a.after().custody(), l.custody());
    assert_eq!(a.after().clock(), l.clock());
    let blocked_touch = pulse(&l, &[true; 4], &[0, 0, ONE, ONE]);
    assert!(stage_with_flow(&l, l.owner(), None, 65535, &[blocked_touch], gradient(-1024)).unwrap().is_none());

    let mut uniform = new_book(2);
    add(&mut uniform, 0, 0, 8192);
    add(&mut uniform, 1, 0, 8192);
    let p = pulse(&uniform, &[true; 2], &[ONE; 2]);
    assert!(stage_with_flow(&uniform, uniform.owner(), None, 65535, &[p], gradient(-1024)).unwrap().is_none());
    assert!(stage_with_flow(&uniform, uniform.owner(), None, 65535, &[p], gradient(1024)).unwrap().is_none());
}

#[test]
fn actual_age_gradient_shares_original_donor_and_receiver_limits_with_other_flow() {
    let mut l = new_book(3);
    let old = add(&mut l, 0, 0, 8192);
    assert_eq!(add(&mut l, 2, 0, 8192), old);
    evaporate(&mut l);
    let fresh = add(&mut l, 1, 1, 8192);
    let p = FlowPulse { motion: Motion { x: ONE as i16, y: 0 }, ..pulse(&l, &[true; 3], &[0, ONE, 0]) };
    let directed = Rates { drag: ONE, ..Rates::default() };
    let neutral = stage_with_flow(&l, l.owner(), None, 65535, &[p], directed).unwrap().unwrap();
    let mixed = stage_with_flow(&l, l.owner(), None, 65535, &[p], Rates { volatile_gradient_drag: -1024, ..directed })
        .unwrap()
        .unwrap();
    let volume = u64::from(eligibility(&l, 1));
    assert_eq!(neutral.flow().moved, volume);
    assert_eq!(mixed.flow().moved, volume, "the gradient cannot spend a second donor cap");
    assert_eq!(mixed.flow().cohorts.len(), 1);
    assert_eq!(mixed.flow().cohorts[0].cohort, fresh);
    assert!(mixed.flow().directions[3].iter().sum::<u64>() > 0);
    assert_eq!(mixed.after().custody(), l.custody());
    assert_eq!(mixed.after().cohorts(), l.cohorts());

    let mut convergent = new_book(3);
    let old = add(&mut convergent, 1, 0, CELL_CAP - 1);
    evaporate(&mut convergent);
    let fresh = add(&mut convergent, 0, 1, 8192);
    assert_eq!(add(&mut convergent, 2, 1, 8192), fresh);
    assert_eq!(convergent.cell(1).unwrap().space(), 1);
    let p = pulse(&convergent, &[true; 3], &[ONE, 0, ONE]);
    let out = stage_with_flow(&convergent, convergent.owner(), None, 65535, &[p], gradient(-1024)).unwrap().unwrap();
    assert_eq!(out.flow().moved, 1, "two gradient offers share prior receiver room");
    assert_eq!(out.after().cell(1).unwrap().space(), 0);
    assert_eq!(out.after().cohort_custody(old), convergent.cohort_custody(old));
    assert_eq!(out.after().cohort_custody(fresh), convergent.cohort_custody(fresh));
    assert_eq!(out.after().custody(), convergent.custody());
    assert_eq!(out.after().cohorts(), convergent.cohorts());
}
