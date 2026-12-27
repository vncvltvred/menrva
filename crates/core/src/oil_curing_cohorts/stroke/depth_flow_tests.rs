//! Actual chronological material transport: mobile film thickness and
//! chemical eligibility are separate inputs. No age/fixed stock movement.
use super::*;
fn book(mobile: u32) -> Layer {
    let mut l = Layer::empty(Owner::new(972, 0, Extent::new(2, 1).unwrap(), planes::PALETTE_LAYOUT).unwrap()).unwrap();
    let stock = Stock::new([mobile / 2, 0, 0, 0, mobile - mobile / 2]).unwrap();
    let mut supply = l.fresh_supply(stock, Formulation::default(), 0.5, 1., 0.5).unwrap();
    l.deposit(l.owner(), &mut supply, 0, true, mobile).unwrap();
    l
}
fn pulse(l: &Layer) -> FlowPulse<'static> {
    FlowPulse {
        contact: Pulse {
            rect: Rect::new(l.owner().extent(), 0, 0, 2, 1).unwrap(),
            writable: &[true; 2],
            touch: &[ONE, 0],
        },
        motion: Motion::default(),
    }
}
#[test]
fn actual_age_fresh_depth_scaling_level_and_pressure_squeeze_use_original_mobile_stock() {
    for (depth, wanted) in [(1024, 16), (4096, 1024)] {
        let l = book(depth);
        let before = l.encode();
        let p = pulse(&l);
        for (rates, pressure) in [
            (Rates { leveling: ONE, film_depth_flow: ONE, ..Rates::default() }, None),
            (Rates { pressure_squeeze: ONE, film_depth_flow: ONE, ..Rates::default() }, Some(&[&[ONE, 0][..]][..])),
        ] {
            let m = stage_with_flow_pressures(&l, l.owner(), None, 16384, &[p], pressure, rates).unwrap().unwrap();
            assert_eq!(m.flow().moved, u64::from(wanted));
            assert_eq!(m.after().cell(1).unwrap().mobile().volume(), wanted);
            assert_eq!(m.after().clock(), l.clock());
            assert_eq!(m.after().cohorts(), l.cohorts());
            assert_eq!(m.after().custody(), l.custody());
            let neutral = stage_with_flow_pressures(
                &l,
                l.owner(),
                None,
                16384,
                &[p],
                pressure,
                Rates { film_depth_flow: 0, ..rates },
            )
            .unwrap()
            .unwrap();
            assert_eq!(neutral.flow().moved, u64::from(depth / 4));
            if depth >= 4096 {
                assert_eq!(neutral.after().encode(), m.after().encode());
                assert_eq!(neutral.flow(), m.flow());
            } else {
                assert_ne!(neutral.after().encode(), m.after().encode());
            }
            assert_eq!(l.encode(), before);
        }
    }
}
#[test]
fn actual_aged_mixed_mobile_depth_and_existing_workability_remain_independently_bounded() {
    let mut l = book(2048);
    let id = l.fragments()[0].cohort();
    l.advance(l.owner(), Environment::default(), 8 * 24).unwrap();
    let more = Stock::new([0, 512, 0, 0, 512]).unwrap();
    let mut fresh = l.fresh_supply(more, Formulation::default(), 1., 1., 0.5).unwrap();
    let new = l.deposit(l.owner(), &mut fresh, 0, true, 1024).unwrap().cohort;
    assert_ne!(id, new);
    let old = l.cell(0).unwrap();
    assert!(old.fixed().volume() > 0);
    let mobile = old.mobile().volume();
    let eligible: u32 = l
        .cell_fragments(0)
        .unwrap()
        .iter()
        .map(|f| {
            (u64::from(volume(f.mobile())) * u64::from(l.cohort(f.cohort()).unwrap().workability_q16()) / 65535) as u32
        })
        .sum();
    assert!(eligible > 0 && eligible < mobile && mobile < 4096);
    // Independent arithmetic for the virtual gate, not the actual
    // implementation helper. The eligible cap still controls stock.
    let q = (1024u64 * u64::from(mobile).pow(2) / 4096u64.pow(2)) as u32;
    let wanted = (eligible * q / 1024) / 4;
    assert!(wanted > 0 && wanted < eligible / 4);
    let before = l.encode();
    let p = pulse(&l);
    let pressure = &[&[ONE, 0][..]][..];
    let r = Rates { pressure_squeeze: ONE, film_depth_flow: ONE, ..Rates::default() };
    let m = stage_with_flow_pressures(&l, l.owner(), None, 16384, &[p], Some(pressure), r).unwrap().unwrap();
    let neutral =
        stage_with_flow_pressures(&l, l.owner(), None, 16384, &[p], Some(pressure), Rates { film_depth_flow: 0, ..r })
            .unwrap()
            .unwrap();
    assert_eq!(m.flow().moved, u64::from(wanted));
    assert_eq!(neutral.flow().moved, u64::from(eligible / 4));
    let binder = u64::from(old.mobile().binder());
    let v = u64::from(mobile);
    let crowd = (1024 * binder * binder / (v * v)) as u32;
    let combined_wanted = ((eligible * crowd / 1024) * q / 1024) / 4;
    let combined = stage_with_flow_pressures(
        &l,
        l.owner(),
        None,
        16384,
        &[p],
        Some(pressure),
        Rates { pigment_crowding: ONE, ..r },
    )
    .unwrap()
    .unwrap();
    assert_eq!(combined.flow().moved, u64::from(combined_wanted));
    assert!(combined_wanted > 0 && combined_wanted <= wanted);
    assert_eq!(combined.after().custody(), l.custody());
    assert_eq!(m.after().cell(0).unwrap().fixed(), old.fixed());
    assert_eq!(m.after().cell(1).unwrap().fixed(), Stock::EMPTY);
    assert_eq!(m.after().clock(), l.clock());
    for id in [id, new] {
        assert_eq!(m.after().cohort(id), l.cohort(id));
        assert_eq!(m.after().cohort_custody(id), l.cohort_custody(id));
    }
    let raw = m.after().projection(p.contact.rect).unwrap().into_planes();
    assert_eq!(
        Layer::decode_checked(m.after().owner(), &m.after().encode(), &raw).unwrap().encode(),
        m.after().encode()
    );
    assert_eq!(l.encode(), before);
}
