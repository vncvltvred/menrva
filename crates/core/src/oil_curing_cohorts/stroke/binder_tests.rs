//! Exact native settled contact and custody regressions for a sparse
//! pickup which would otherwise take the final binder of a live cohort.
use super::*;
use crate::{
    oil_curing::{Environment, Formulation, Medium, OilFamily},
    oil_native_path::{self as native, ContactDab},
    oil_render::Renderer,
    oil_transport_planes::{Dab, Tip},
};

fn book() -> Layer {
    Layer::empty(Owner::new(97, 0, Extent::new(8, 8).unwrap(), planes::PALETTE_LAYOUT).unwrap()).unwrap()
}
fn put(l: &mut Layer, x: u32, y: u32, units: LotAmounts, formulation: Formulation) -> CohortId {
    let stock = Stock::new(units).unwrap();
    let mut supply = l.fresh_supply(stock, formulation, 0.5, 1.0, 0.5).unwrap();
    let at = l.index(x, y).unwrap();
    l.deposit(l.owner(), &mut supply, at, true, stock.volume()).unwrap().cohort
}
fn at<'a>(tip: Tip<'a>, x: u32, y: u32) -> ContactDab<'a> {
    ContactDab {
        dab: Dab {
            center: [x as f32 + 0.5, y as f32 + 0.5],
            radius: 0.5,
            roundness: 1.,
            angle: 0.,
            alpha: 1.,
            opacity: 1.,
            flip: [false; 2],
        },
        tip,
    }
}
fn rates(pickup: u16, deposit: u16) -> Rates {
    Rates { pickup, deposit, drag: 0, leveling: 0, setting: 0, ..Rates::default() }
}

#[test]
fn actual_native_aged_sparse_final_binder_pickup_uses_local_pigment_with_fresh_deposition() {
    let mut l = book();
    let old = put(&mut l, 3, 3, [127, 0, 0, 0, 1], Formulation::default());
    // Closed 20 C column, same original virtual model properties.
    l.advance(l.owner(), Environment::new(20., 0.5, 1., 0.).unwrap(), 130).unwrap();
    let idx = l.index(3, 3).unwrap();
    let before = l.cell(idx).unwrap();
    let older = *l.cohort(old).unwrap();
    assert_eq!(older.network_q16(), 8280);
    assert_eq!(older.workability_q16(), 52128);
    assert_eq!(before.fixed().units(), [16, 0, 0, 0, 0]);
    assert_eq!(before.mobile().units(), [111, 0, 0, 0, 1]);
    let original = l.encode();

    // Workability yields floor(112*52128/65535)=89 eligible, and
    // floor(89*16/1024)=one quantum. The exact original one-shot
    // prefix selects the sole binder; removing it would strand pigment.
    assert_eq!((112u64 * 52128 / 65535) * 16 / 1024, 1);
    assert_eq!(proportional([111, 0, 0, 0, 1], 1).unwrap().0, [0, 0, 0, 0, 1]);
    let original_fresh = Stock::new([0, 64, 0, 0, 64]).unwrap();
    let fresh = l
        .fresh_supply(original_fresh, Formulation { medium: Medium::Neat, oil: OilFamily::WalnutLike }, 2., 1., 0.5)
        .unwrap();
    let pixels = [255; 64];
    let tip = Tip::new(8, &pixels).unwrap();
    let d = [at(tip, 3, 3)];
    let extent = l.owner().extent();
    let bounds = native::bounds(extent, &d).unwrap().unwrap();
    let raw = l.projection(bounds.captured).unwrap();
    let edit = native::cohort_path::cohort_stroke(
        extent,
        bounds,
        &raw,
        &l,
        l.owner(),
        Some(&fresh),
        1000,
        &d,
        rates(16, ONE / 2),
        &mut Renderer::default(),
    )
    .unwrap()
    .expect("actual local pigment swap must enable honest pickup");
    let receipt = edit.prepared.receipt();
    assert_eq!(receipt.picked, 1);
    assert_eq!(receipt.deposited, 64);
    assert_eq!(receipt.returned_existing, [1, 0, 0, 0, 0]);
    assert_eq!(receipt.returned_fresh, [0, 32, 0, 0, 32]);
    assert_eq!(receipt.deposited_fresh, [0, 32, 0, 0, 32]);
    assert_eq!(
        edit.prepared.returned(),
        [
            ReturnedLot { cohort: None, stock: Stock::new([0, 32, 0, 0, 32]).unwrap() },
            ReturnedLot { cohort: Some(old), stock: Stock::new([1, 0, 0, 0, 0]).unwrap() },
        ]
    );
    let after = edit.prepared.after();
    assert_eq!(after.clock(), 130);
    let old_after = after.cohort(old).unwrap();
    assert_eq!(old_after.born(), older.born());
    assert_eq!(old_after.chemistry(), older.chemistry());
    assert_eq!(old_after.anchor_q16(), older.network_q16());
    assert_eq!(old_after.exported(), [1, 0, 0, 0, 0]);
    assert!(old_after.retired_at().is_none());
    let remain = after.cell_fragments(idx).unwrap().iter().find(|f| f.cohort() == old).unwrap();
    assert_eq!(remain.mobile(), [110, 0, 0, 0, 1]);
    assert_eq!(remain.fixed(), [16, 0, 0, 0, 0]);
    assert_eq!(old_after.anchor_fixed(), [16, 0, 0, 0, 0]);
    let new = after.cell_fragments(idx).unwrap().iter().find(|f| f.cohort() != old).unwrap();
    assert_eq!(new.mobile(), [0, 32, 0, 0, 32]);
    assert_eq!(new.fixed(), [0; 5]);
    assert_eq!(after.cohort(new.cohort()).unwrap().born(), 130);
    assert_eq!(after.cohort(new.cohort()).unwrap().chemistry().formulation().oil, OilFamily::WalnutLike);
    assert_eq!(edit.raw, after.projection(edit.raw.rect()).unwrap());
    let full = after.projection(Rect::new(extent, 0, 0, 8, 8).unwrap()).unwrap();
    assert_eq!(Layer::decode_checked(after.owner(), &after.encode(), full.planes()).unwrap(), *after);
    assert_eq!(l.encode(), original);
    assert_eq!(fresh.stock(), original_fresh);
}

#[test]
fn actual_native_last_binder_at_separate_donor_refuses_entire_stroke_even_after_fresh_deposit() {
    let mut l = book();
    let mut source =
        l.fresh_supply(Stock::new([127, 0, 0, 0, 1]).unwrap(), Formulation::default(), 0.5, 1., 0.5).unwrap();
    let b = l.index(1, 1).unwrap();
    let other = l.index(6, 1).unwrap();
    let old = l.deposit(l.owner(), &mut source, b, true, 1).unwrap().cohort;
    assert_eq!(l.deposit(l.owner(), &mut source, other, true, 127).unwrap().cohort, old);
    // One donor has only binder, the other legitimate fragment has all
    // pigment. Local extraction cannot relocate component from the latter.
    assert_eq!(l.cell(b).unwrap().mobile().units(), [0, 0, 0, 0, 1]);
    assert_eq!(l.cell(other).unwrap().mobile().units(), [127, 0, 0, 0, 0]);
    let original = l.encode();
    let pixels = [255; 64];
    let tip = Tip::new(8, &pixels).unwrap();
    let extent = l.owner().extent();
    let single = [at(tip, 1, 1)];
    let bounds = native::bounds(extent, &single).unwrap().unwrap();
    let raw = l.projection(bounds.captured).unwrap();
    assert!(matches!(
        native::cohort_path::cohort_stroke(
            extent,
            bounds,
            &raw,
            &l,
            l.owner(),
            None,
            1000,
            &single,
            rates(ONE, 0),
            &mut Renderer::default()
        ),
        Err(native::cohort_path::Error::Book(Error::BinderCustody))
    ));

    // A prior actual fresh deposition and later accepted different-cohort
    // deposit cannot cure that old donor's lack of a legal local exchange.
    let fresh_stock = Stock::new([0, 32, 0, 0, 32]).unwrap();
    let fresh = l
        .fresh_supply(fresh_stock, Formulation { medium: Medium::Neat, oil: OilFamily::WalnutLike }, 2., 1., 0.5)
        .unwrap();
    let first = [at(tip, 3, 5)];
    let first_bounds = native::bounds(extent, &first).unwrap().unwrap();
    let first_raw = l.projection(first_bounds.captured).unwrap();
    let succeeds = native::cohort_path::cohort_stroke(
        extent,
        first_bounds,
        &first_raw,
        &l,
        l.owner(),
        Some(&fresh),
        1000,
        &first,
        rates(ONE, ONE / 2),
        &mut Renderer::default(),
    )
    .unwrap()
    .unwrap();
    assert!(succeeds.prepared.receipt().deposited > 0, "earlier native deposition was genuinely possible");
    let d = [at(tip, 3, 5), at(tip, 1, 1)];
    let bounds = native::bounds(extent, &d).unwrap().unwrap();
    let raw = l.projection(bounds.captured).unwrap();
    assert!(matches!(
        native::cohort_path::cohort_stroke(
            extent,
            bounds,
            &raw,
            &l,
            l.owner(),
            Some(&fresh),
            1000,
            &d,
            rates(ONE, ONE / 2),
            &mut Renderer::default()
        ),
        Err(native::cohort_path::Error::Book(Error::BinderCustody))
    ));
    assert_eq!(l.encode(), original);
    assert_eq!(l.projection(bounds.captured).unwrap(), raw);
    assert_eq!(fresh.stock(), fresh_stock);
}

#[test]
fn actual_native_cohort_wide_binder_and_only_previously_carried_deposit_are_admitted() {
    let mut l = book();
    let mut source =
        l.fresh_supply(Stock::new([127, 0, 0, 0, 2]).unwrap(), Formulation::default(), 0.5, 1., 0.5).unwrap();
    let a = l.index(1, 1).unwrap();
    let b = l.index(4, 1).unwrap();
    let other = l.index(6, 1).unwrap();
    let id = l.deposit(l.owner(), &mut source, a, true, 1).unwrap().cohort;
    assert_eq!(l.deposit(l.owner(), &mut source, b, true, 1).unwrap().cohort, id);
    assert_eq!(l.deposit(l.owner(), &mut source, other, true, 127).unwrap().cohort, id);
    let original = l.encode();
    let pixels = [255; 64];
    let tip = Tip::new(8, &pixels).unwrap();
    let d = [at(tip, 1, 1), at(tip, 4, 1)];
    let extent = l.owner().extent();
    let bounds = native::bounds(extent, &d).unwrap().unwrap();
    let raw = l.projection(bounds.captured).unwrap();
    let edit = native::cohort_path::cohort_stroke(
        extent,
        bounds,
        &raw,
        &l,
        l.owner(),
        None,
        1000,
        &d,
        rates(ONE, ONE),
        &mut Renderer::default(),
    )
    .unwrap()
    .unwrap();
    let r = edit.prepared.receipt();
    // First pickup is legal because the cohort owns another binder.
    // Second pickup is also legal because its replacement is an actual
    // pre-funded binder from the preceding dab, not a same-dab pickup.
    assert_eq!((r.picked, r.deposited), (2, 1));
    assert_eq!(r.returned_existing, [0, 0, 0, 0, 1]);
    assert_eq!(r.returned_fresh, [0; 5]);
    let after = edit.prepared.after();
    assert_eq!(after.cell(a).unwrap().height(), 0);
    assert_eq!(after.cell(b).unwrap().mobile().units(), [0, 0, 0, 0, 1]);
    assert_eq!(after.cell(other).unwrap().mobile().units(), [127, 0, 0, 0, 0]);
    assert_eq!(after.cohort(id).unwrap().exported(), [0, 0, 0, 0, 1]);
    assert!(after.cohort(id).unwrap().retired_at().is_none());
    assert_eq!(after.clock(), 0);
    assert_eq!(l.encode(), original);

    // Removing the ENTIRE remaining cohort needs no retained binder:
    // exact age lot exits to brush, rather than inventing a ghost fragment.
    let mut complete = book();
    let id = put(&mut complete, 3, 3, [1, 0, 0, 0, 1], Formulation::default());
    let d = [at(tip, 3, 3)];
    let bounds = native::bounds(extent, &d).unwrap().unwrap();
    let raw = complete.projection(bounds.captured).unwrap();
    let edit = native::cohort_path::cohort_stroke(
        extent,
        bounds,
        &raw,
        &complete,
        complete.owner(),
        None,
        1000,
        &d,
        rates(ONE, 0),
        &mut Renderer::default(),
    )
    .unwrap()
    .unwrap();
    assert_eq!(edit.prepared.receipt().returned_existing, [1, 0, 0, 0, 1]);
    assert!(edit.prepared.after().fragments().is_empty());
    assert_eq!(edit.prepared.after().cohort(id).unwrap().retired_at(), Some(0));
}

#[test]
fn pre_funded_binder_reservation_is_exact_with_lot_identity_no_other_age_or_channel_creation() {
    let a = CohortId(1);
    let b = CohortId(2);
    let mut projection = BinderProjection { totals: vec![[0; 5]; 3] };
    let mut samples = [[3, 0, 0, 0, 0], [0, 2, 0, 0, 0], [0, 0, 5, 0, 1]];
    let mut remaining = [[1, 0, 0, 0, 1], [0, 1, 0, 0, 0], [0, 0, 0, 0, 3]];
    let before: [[u32; 5]; 3] = std::array::from_fn(|i| std::array::from_fn(|j| samples[i][j] + remaining[i][j]));
    projection.plan(&[Some(a), Some(a), Some(b)], &mut samples, &mut remaining).unwrap();
    assert_eq!(samples, [[2, 0, 0, 0, 1], [0, 2, 0, 0, 0], [0, 0, 5, 0, 1]]);
    assert_eq!(remaining, [[2, 0, 0, 0, 0], [0, 1, 0, 0, 0], [0, 0, 0, 0, 3]]);
    assert_eq!(projection.totals[1], [2, 2, 0, 0, 1]);
    assert_eq!(projection.totals[2], [0, 0, 5, 0, 1]);
    for i in 0..3 {
        for j in 0..5 {
            assert_eq!(samples[i][j] + remaining[i][j], before[i][j]);
        }
    }
    assert!(projection.admitted());

    let mut projected = BinderProjection { totals: vec![[0; 5]; 3] };
    let mut s = [[1, 0, 0, 0, 0], [0, 0, 1, 0, 1]];
    let mut rest = [[0; 5], [0, 0, 0, 0, 2]];
    assert_eq!(projected.plan(&[Some(a), Some(b)], &mut s, &mut rest), Err(Error::BinderCustody));
}

#[test]
fn local_binder_guard_exhaustive_small_source_capacity_and_exact_unrelated_inventory() {
    let id = CohortId(1);
    for x in 0..=6u16 {
        for y in 0..=6u16 {
            for binder in 0..=3u16 {
                let donor = [x, y, 0, 0, binder];
                let volume = u32::from(x) + u32::from(y) + u32::from(binder);
                for remote_pigment in 0..=3u64 {
                    for remote_binder in 0..=3u64 {
                        let aggregate =
                            [u64::from(x) + remote_pigment, u64::from(y), 0, 0, u64::from(binder) + remote_binder];
                        if binderless(&aggregate) {
                            continue;
                        }
                        for wanted in 1..=volume {
                            let (canon, left) = proportional(donor, wanted).unwrap();
                            let proposed = std::array::from_fn::<u64, 5, _>(|i| aggregate[i] - u64::from(canon[i]));
                            let feasible = !binderless(&proposed) || left[..BINDER].iter().any(|&q| q > 0);
                            let mut projection = BinderProjection { totals: vec![[0; 5], aggregate, [0, 0, 0, 0, 1]] };
                            let result = projection.pick(id, donor, canon.map(u32::from));
                            match result {
                                Err(e) => {
                                    assert!(!feasible);
                                    assert_eq!(e, Error::BinderCustody);
                                    assert_eq!(projection.totals[1], aggregate);
                                }
                                Ok(taken) => {
                                    assert!(feasible);
                                    assert_eq!(taken.iter().map(|&q| u32::from(q)).sum::<u32>(), wanted);
                                    assert!(taken.iter().zip(donor).all(|(&q, n)| q <= n));
                                    assert!(projection.admitted());
                                    let expected =
                                        std::array::from_fn::<u64, 5, _>(|i| aggregate[i] - u64::from(taken[i]));
                                    assert_eq!(projection.totals[1], expected);
                                    if !binderless(&proposed) {
                                        assert_eq!(taken, canon);
                                    } else {
                                        assert_eq!(taken[BINDER] + 1, canon[BINDER]);
                                    }
                                }
                            }
                            assert_eq!(projection.totals[2], [0, 0, 0, 0, 1]);
                        }
                    }
                }
            }
        }
    }
}
