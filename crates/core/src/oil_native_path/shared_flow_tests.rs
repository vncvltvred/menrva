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
fn actual_final_bristles_guide_one_shared_native_face_budget_without_blocked_credit() {
    use menrva_engine::oil_bristle::{BrushContact, Layout, MASK_RADIUS_SCALE, Parameters, Pose};
    use menrva_engine::oil_bristle_continuous::ContinuousBrush;
    // Genuine admitted, causally deformed canvas-space footprint. The two
    // native material kernels receive the same actual final analytic lobes.
    let mut coarse = BrushContact::new(Parameters { layout: Layout::Flat, ..Parameters::default() }).unwrap();
    let mut continuous = ContinuousBrush::with_contact_controls(512, 700).unwrap();
    let pose = Pose {
        position: [5.5, 6.5],
        radius_px: 6.,
        pressure: 0.9,
        tilt: 0.,
        azimuth: 0.,
        ferrule_angle: -std::f64::consts::FRAC_PI_4,
        time_ms: 0.,
        break_before: false,
    };
    let first = continuous.advance(coarse.advance(pose).unwrap()).unwrap();
    let second =
        continuous.advance(coarse.advance(Pose { position: [6.5, 6.5], time_ms: 20., ..pose }).unwrap()).unwrap();
    let tip = Tip::continuous_with_drag_guidance(&second, ONE).unwrap();
    let motion = tip.drag_motion([1., 0.]).unwrap();
    assert!(motion.x > 0 && motion.y != 0);
    assert_eq!(motion.x.unsigned_abs() + motion.y.unsigned_abs(), ONE);
    let extent = Extent::new(13, 13).unwrap();
    let dab = |x: f32, y: f32| Dab {
        center: [x, y],
        radius: (pose.radius_px * MASK_RADIUS_SCALE) as f32,
        roundness: 1.,
        angle: 0.,
        alpha: 1.,
        opacity: 1.,
        flip: [false; 2],
    };
    let ordinary = dab(6.5, 6.5);
    let roi = planes::dab_roi(extent, ordinary).unwrap().unwrap();
    let raster = planes::raster_contact(extent, roi, ordinary, tip, &vec![true; roi.pixels()], motion).unwrap();
    let (ox, oy, w, h) = roi.xywh();
    assert_eq!((ox, oy, w, h), (0, 0, 13, 13));
    // Locate a true fully interior engaged donor from the final raster,
    // rather than assuming that an ellipse covers the brush centroid.
    let mut donor = (0u32, 0u32, 0u16);
    for y in 2..11 {
        for x in 2..11 {
            let touch = raster.touch()[(y * 13 + x) as usize];
            if touch > donor.2 {
                donor = (x, y, touch);
            }
        }
    }
    assert!(donor.2 > 0);
    let cap = u32::from(donor.2) * 4; // fresh Neat donor 4096, full drag
    let east = cap * u32::from(motion.x.unsigned_abs()) / u32::from(ONE);
    let vertical = cap * u32::from(motion.y.unsigned_abs()) / u32::from(ONE);
    assert!(east > 0 && vertical > 0 && east + vertical <= cap);
    let r = rates(ONE, 0, ONE, 0);
    let brush = BrushLoad::empty(65535).unwrap();

    let run = |blocked: bool, strength: u16, legacy: bool| {
        let y = if blocked { if motion.y > 0 { 12 } else { 0 } } else { donor.1 };
        let shift = y as f32 - donor.1 as f32;
        let mut book = Layer::empty(Owner::new(83, 0, extent, PALETTE_LAYOUT).unwrap()).unwrap();
        let index = book.index(donor.0, y).unwrap();
        let stock = Stock::new([2048, 0, 0, 0, 2048]).unwrap();
        let mut supply = book.fresh_supply(stock, Formulation::default(), 0.5, 1., 0.5).unwrap();
        let id = book.deposit(book.owner(), &mut supply, index, true, stock.volume()).unwrap().cohort;
        assert_eq!(book.cohort(id).unwrap().workability_q16(), u16::MAX);
        let original = book.encode();
        let first_tip = if legacy {
            Tip::continuous(&first)
        } else {
            Tip::continuous_with_drag_guidance(&first, strength).unwrap()
        };
        let second_tip = if legacy {
            Tip::continuous(&second)
        } else {
            Tip::continuous_with_drag_guidance(&second, strength).unwrap()
        };
        let d = [
            ContactDab { dab: dab(5.5, 6.5 + shift), tip: first_tip },
            ContactDab { dab: dab(6.5, 6.5 + shift), tip: second_tip },
        ];
        assert_eq!(d[0].tip.drag_motion([0., 0.]).unwrap(), Motion::default());
        let signed = d[1].tip.drag_motion([1., 0.]).unwrap();
        // Same relative pixel to the actual ellipse after translating a
        // whole number of cells. The blocked face is a physical canvas
        // boundary; no hidden renormalization of its directional credit.
        let rr = planes::dab_roi(extent, d[1].dab).unwrap().unwrap();
        let projected =
            planes::raster_contact(extent, rr, d[1].dab, d[1].tip, &vec![true; rr.pixels()], signed).unwrap();
        let (x0, y0, ww, _) = rr.xywh();
        assert_eq!(projected.touch()[((y - y0) * ww + donor.0 - x0) as usize], donor.2);
        let bounds = bounds(extent, &d).unwrap().unwrap();
        let raw = book.projection(bounds.captured).unwrap();
        let actual = stroke(extent, bounds, raw.clone(), &d, brush, r, &mut Renderer::default()).unwrap().unwrap();
        let chronological = cohort_path::cohort_stroke(
            extent,
            bounds,
            &raw,
            &book,
            book.owner(),
            None,
            65535,
            &d,
            r,
            &mut Renderer::default(),
        )
        .unwrap()
        .unwrap();
        let expected_e = cap * u32::from(signed.x.unsigned_abs()) / u32::from(ONE);
        let expected_y = if blocked { 0 } else { cap * u32::from(signed.y.unsigned_abs()) / u32::from(ONE) };
        let moved = expected_e + expected_y;
        assert_eq!(actual.raw, chronological.raw);
        assert_eq!(actual.report.moved, u64::from(moved));
        assert_eq!(actual.load_after, brush);
        assert_eq!((actual.report.picked, actual.report.deposited, actual.report.fixed), (0, 0, 0));
        assert_eq!(at(&actual.raw, donor.0, y).mobile().volume(), 4096 - moved);
        assert_eq!(at(&actual.raw, donor.0 + 1, y).mobile().volume(), expected_e);
        if !blocked && signed.y != 0 {
            let destination = (y as i32 + i32::from(signed.y.signum())) as u32;
            assert_eq!(at(&actual.raw, donor.0, destination).mobile().volume(), expected_y);
        }
        let flow = chronological.flow.as_ref().unwrap();
        assert_eq!(flow.moved, u64::from(moved));
        assert_eq!(flow.signed, [i64::from(expected_e), i64::from(expected_y) * i64::from(signed.y.signum())]);
        assert_eq!(chronological.prepared.after().cohort(id), book.cohort(id));
        assert_eq!(chronological.prepared.after().cohort_custody(id), book.cohort_custody(id));
        assert_eq!(chronological.prepared.after().custody(), book.custody());
        assert_eq!(chronological.prepared.after().clock(), 0);
        assert_eq!(book.encode(), original);
        assert_eq!(actual.raw.film().unwrap().totals(&brush), raw.film().unwrap().totals(&brush));
        (actual.raw, actual.visible, actual.report)
    };
    let neutral = run(false, 0, false);
    assert_eq!(neutral, run(false, 0, true));
    let guided = run(false, ONE, false);
    assert_ne!(guided.0, neutral.0);
    assert_eq!(guided.2.moved, u64::from(east + vertical));
    let blocked = run(true, ONE, false);
    assert_eq!(blocked.2.moved, u64::from(east));
    assert_eq!(guided.2.moved - blocked.2.moved, u64::from(vertical));
}

#[test]
fn guided_half_tie_reaches_both_native_transport_owners_with_rotated_exact_stock() {
    // Exact synthetic contact authority isolates rounding from trig and
    // raster sampling. Production settled-dab ordinary and cohort paths
    // both consume this actual Tip and move the same encoded material.
    struct Shape(f64);
    impl planes::AnalyticContact for Shape {
        fn raster(&self, _: [f64; 2], _: f64, rect: Rect) -> Result<Vec<f32>, planes::Error> {
            Ok(vec![1.; rect.pixels()])
        }
        fn drag_anisotropy(&self) -> Option<[f64; 2]> {
            Some([self.0, 0.])
        }
    }
    let extent = Extent::new(7, 3).unwrap();
    let (book, id) = initial(extent, [2048, 0, 0, 0, 2048], Formulation::default());
    assert_eq!(book.cohort(id).unwrap().workability_q16(), u16::MAX);
    let saved = book.encode();
    let brush = BrushLoad::empty(65535).unwrap();
    let r = rates(ONE, 0, ONE, 0);
    for (q, start, motion, wanted) in [
        (1. / 512., [3.5, 0.5], Motion { x: 512, y: 512 }, [0, 2048, 2048, 0]),
        (-1. / 512., [5.5, 0.5], Motion { x: -512, y: 512 }, [0, 0, 2048, 2048]),
        (3. / 512., [3.5, 0.5], Motion { x: 514, y: 510 }, [0, 2056, 2040, 0]),
        (-3. / 512., [5.5, 0.5], Motion { x: -510, y: 514 }, [0, 0, 2056, 2040]),
    ] {
        // 4096 fully workable mobile units, 1024 full contact, and a
        // cardinal budget of 1024. Therefore each direction gets exactly
        // four times its signed magnitude. No external stock or time added.
        let shape = Shape(q);
        let tip = Tip::continuous_with_drag_guidance(&shape, ONE).unwrap();
        assert_eq!(tip.drag_motion([4.5 - start[0], 1.5 - start[1]]), Ok(motion));
        let d = [start, [4.5, 1.5]].map(|center| ContactDab {
            dab: Dab { center, radius: 0.5, roundness: 1., angle: 0., alpha: 1., opacity: 1., flip: [false; 2] },
            tip,
        });
        let extent_bounds = bounds(extent, &d).unwrap().unwrap();
        let raw = book.projection(extent_bounds.captured).unwrap();
        let actual =
            stroke(extent, extent_bounds, raw.clone(), &d, brush, r, &mut Renderer::default()).unwrap().unwrap();
        let chronological = cohort_path::cohort_stroke(
            extent,
            extent_bounds,
            &raw,
            &book,
            book.owner(),
            None,
            65535,
            &d,
            r,
            &mut Renderer::default(),
        )
        .unwrap()
        .unwrap();
        assert_eq!(actual.raw, chronological.raw);
        assert_eq!(actual.report.moved, 4096);
        assert_eq!(actual.report.flux_edges, 2);
        assert_eq!((actual.report.picked, actual.report.deposited, actual.report.fixed), (0, 0, 0));
        assert_eq!(actual.load_after, brush);
        let flow = chronological.flow.as_ref().unwrap();
        assert_eq!(flow.moved, 4096);
        assert_eq!(flow.edges, 2);
        assert_eq!(flow.signed, [4 * i64::from(motion.x), 4 * i64::from(motion.y)]);
        let (x0, y0, w, h) = actual.raw.rect().xywh();
        for y in y0..y0 + h {
            for x in x0..x0 + w {
                let n = match (x, y) {
                    (4, 0) => wanted[0],
                    (5, 1) => wanted[1],
                    (4, 2) => wanted[2],
                    (3, 1) => wanted[3],
                    _ => 0,
                };
                let cell = at(&actual.raw, x, y);
                assert_eq!(cell.mobile().units(), [n / 2, 0, 0, 0, n / 2]);
                assert_eq!(cell.fixed(), Stock::EMPTY);
            }
        }
        assert_eq!(actual.raw.film().unwrap().totals(&brush), raw.film().unwrap().totals(&brush));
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

// Actual admitted settled contact at either side of the arbitrary 256-cell
// tile boundary. Fresh one-cohort flow must remain bit-for-bit ordinary
// stock and relief; multi-cohort flow must apportion accepted age totals
// before the original face sequence, not spend the newer residual first.
#[test]
fn native_cardinal_face_quotas_exact_mixture_age_and_shifted_tile_halo() {
    let extent = Extent::new(513, 9).unwrap();
    let mask = [255; 64];
    let tip = Tip::new(8, &mask).unwrap();
    let brush = BrushLoad::empty(65535).unwrap();
    let r = Rates { leveling: 256, ..Rates::default() };
    let mut samples = None;
    for x in [255u32, 256] {
        let mut book = Layer::empty(Owner::new(96, 0, extent, PALETTE_LAYOUT).unwrap()).unwrap();
        let cell = book.index(x, 4).unwrap();
        let mut fresh =
            book.fresh_supply(Stock::new([8, 0, 0, 0, 8]).unwrap(), Formulation::default(), 0.5, 1., 0.5).unwrap();
        let id = book.deposit(book.owner(), &mut fresh, cell, true, 16).unwrap().cohort;
        assert_eq!(book.cohort(id).unwrap().workability_q16(), u16::MAX);
        let d = [ContactDab {
            dab: Dab {
                center: [x as f32 + 0.5, 4.5],
                radius: 0.5,
                roundness: 1.,
                angle: 0.,
                alpha: 1.,
                opacity: 1.,
                flip: [false; 2],
            },
            tip,
        }];
        let b = bounds(extent, &d).unwrap().unwrap();
        let capture = book.projection(b.captured).unwrap();
        let saved = book.encode();
        let ordinary = stroke(extent, b, capture.clone(), &d, brush, r, &mut Renderer::default()).unwrap().unwrap();
        let age = cohort_path::cohort_stroke(
            extent,
            b,
            &capture,
            &book,
            book.owner(),
            None,
            65535,
            &d,
            r,
            &mut Renderer::default(),
        )
        .unwrap()
        .unwrap();
        assert_eq!(ordinary.raw, age.raw);
        assert_eq!(ordinary.visible, age.visible);
        assert_eq!((ordinary.report.moved, ordinary.report.flux_edges), (4, 4));
        assert_eq!(ordinary.load_after, brush);
        assert_eq!(ordinary.raw.custody(), capture.custody());
        assert_eq!(at(&ordinary.raw, x, 4).mobile().units(), [6, 0, 0, 0, 6]);
        let faces = [(x, 3), (x + 1, 4), (x, 5), (x - 1, 4)];
        for (i, (xx, yy)) in faces.into_iter().enumerate() {
            let expected = if i % 2 == 0 { [0, 0, 0, 0, 1] } else { [1, 0, 0, 0, 0] };
            assert_eq!(at(&ordinary.raw, xx, yy).mobile().units(), expected);
            assert_eq!(age.flow.as_ref().unwrap().directions[i], expected.map(u64::from));
            assert_eq!(age.flow.as_ref().unwrap().cohorts[0].directions[i], expected.map(u64::from));
        }
        assert_eq!(age.prepared.after().cohort(id), book.cohort(id));
        assert_eq!(age.prepared.after().custody(), book.custody());
        assert_eq!(age.prepared.after().clock(), book.clock());
        assert_eq!(book.encode(), saved);
        if let Some((previous_raw, previous_rgba)) = &samples {
            assert_eq!(ordinary.raw.planes(), previous_raw);
            assert_eq!(&ordinary.visible, previous_rgba);
        } else {
            samples = Some((ordinary.raw.planes().clone(), ordinary.visible.clone()));
        }

        // Exact two fresh formulations with equal initial eligibility.
        // Four one-unit offers formerly debited all four from the second
        // cohort, despite equal original amount. The accepted age sample
        // now owes two units to each age and one pigment + one binder each.
        let mut book = Layer::empty(Owner::new(97, 0, extent, PALETTE_LAYOUT).unwrap()).unwrap();
        let target = book.index(x, 4).unwrap();
        let mut ids = Vec::new();
        for (units, depth) in [([4, 0, 0, 0, 4], 0.5), ([0, 4, 0, 0, 4], 1.)] {
            let mut supply =
                book.fresh_supply(Stock::new(units).unwrap(), Formulation::default(), depth, 1., 0.5).unwrap();
            ids.push(book.deposit(book.owner(), &mut supply, target, true, 8).unwrap().cohort);
        }
        assert_ne!(ids[0], ids[1]);
        assert!(ids.iter().all(|&id| book.cohort(id).unwrap().workability_q16() == u16::MAX));
        let capture = book.projection(b.captured).unwrap();
        let saved = book.encode();
        let result = cohort_path::cohort_stroke(
            extent,
            b,
            &capture,
            &book,
            book.owner(),
            None,
            65535,
            &d,
            r,
            &mut Renderer::default(),
        )
        .unwrap()
        .unwrap();
        let after = result.prepared.after();
        let flow = result.flow.as_ref().unwrap();
        assert_eq!(flow.moved, 4);
        assert_eq!(flow.edges, 4);
        assert_eq!(flow.signed, [0, 0]);
        for (i, &id) in ids.iter().enumerate() {
            let by_face = &flow.cohorts.iter().find(|c| c.cohort == id).unwrap().directions;
            let mut moved = [0u64; CHANNELS];
            for face in by_face {
                for (a, q) in moved.iter_mut().zip(face) {
                    *a += *q;
                }
            }
            let mut expected = [0u64; CHANNELS];
            expected[i] = 1;
            expected[4] = 1;
            assert_eq!(moved, expected);
            assert_eq!(after.cohort_custody(id), book.cohort_custody(id));
            assert_eq!(after.cohort(id), book.cohort(id));
        }
        assert_eq!(after.cell_fragments(target).unwrap()[0].mobile(), [3, 0, 0, 0, 3]);
        assert_eq!(after.cell_fragments(target).unwrap()[1].mobile(), [0, 3, 0, 0, 3]);
        assert_eq!(after.custody(), book.custody());
        assert_eq!(after.clock(), book.clock());
        assert_eq!(result.raw, after.projection(result.raw.rect()).unwrap());
        assert_eq!(Layer::decode(&after.encode()).unwrap(), *after);
        assert_eq!(book.encode(), saved);
    }
}

#[test]
fn native_full_setting_dry_mobile_relief_at_both_tile_seams_equals_independent_windows() -> Result<(), Error> {
    let extent = Extent::new(261, 261).unwrap();
    let (w, h) = extent.size();
    let cell = |x: usize, y: usize| -> Cell {
        if (x + 2 * y).is_multiple_of(11) {
            return Cell::default();
        }
        let k = ((x * 3 + y * 7) % 17) as u32;
        let m = Stock::new([1000 + 257 * k, 0, 53 + k, 0, 800]).unwrap();
        let f = Stock::new([0, 819 + 310 * k, 0, 0, 1000]).unwrap();
        Cell::new(m, f).unwrap()
    };
    let mut raw = planes::empty_full(extent);
    for tile in tiles(extent) {
        let r = tile?;
        let (x, y, rw, rh) = r.xywh();
        let data = (0..rh as usize)
            .flat_map(|j| (0..rw as usize).map(move |i| cell(x as usize + i, y as usize + j)))
            .collect();
        let film = Film::from_cells(rw as usize, rh as usize, data).unwrap();
        let region = Region::of_film(r, &film).unwrap();
        for (dst, src) in raw.iter_mut().zip(region.planes()) {
            patch_rows(w, dst, render_rect(r), src)?;
        }
    }
    let saved = raw.clone();
    let target = 50000u16;
    let result = setting(extent, &raw, target, &mut Renderer::default()).unwrap().unwrap();
    assert!(result.fixed > 0);
    assert_eq!(raw, saved);
    let before = planes::validate_full(extent, &raw).unwrap();
    let after = planes::validate_full(extent, &result.planes).unwrap();
    for i in 0..CHANNELS {
        assert_eq!(before.mobile[i] + before.fixed[i], after.mobile[i] + after.fixed[i]);
    }
    // Independent post-setting cell oracle: original exact fixed amount,
    // monotone quantized absolute target and original mobile headroom.
    let settled = |x: usize, y: usize| -> Option<Cell> {
        let prior = cell(x, y);
        let mut mobile = prior.mobile().units();
        let mut fixed = prior.fixed().units();
        for (m, f) in mobile.iter_mut().zip(&mut fixed) {
            let want = (u64::from(*m + *f) * u64::from(target) / 65535) as u32;
            let gain = want.saturating_sub(*f).min(*m);
            *m -= gain;
            *f += gain;
        }
        Some(Cell::new(Stock::new(mobile).unwrap(), Stock::new(fixed).unwrap()).unwrap())
    };
    // Different windows from setting's 256x256 partition, deliberately
    // straddling both tile axes and true far canvas edges.
    for roi in [
        oil_render::Rect { x: 249, y: 249, w: 10, h: 10 },
        oil_render::Rect { x: 251, y: 9, w: 9, h: 7 },
        oil_render::Rect { x: 9, y: 251, w: 7, h: 9 },
        oil_render::Rect { x: 257, y: 257, w: 4, h: 4 },
    ] {
        let region = Renderer::default().region([w as usize, h as usize], roi, settled).unwrap();
        for y in region.rect.y..region.rect.y + region.rect.h {
            let dst = (y * w as usize + region.rect.x) * 4;
            let src = (y - region.rect.y) * region.rect.w * 4;
            assert_eq!(&result.visible[dst..dst + region.rect.w * 4], &region.rgba[src..src + region.rect.w * 4]);
        }
        let r =
            Rect::new(extent, region.rect.x as u32, region.rect.y as u32, region.rect.w as u32, region.rect.h as u32)
                .unwrap();
        let decoded = planes::extract(extent, r, &result.planes).unwrap().film().unwrap();
        for (i, c) in decoded.cells().iter().enumerate() {
            assert_eq!(Some(*c), settled(region.rect.x + i % region.rect.w, region.rect.y + i / region.rect.w));
        }
    }
    Ok(())
}

// Real ordinary source read and witnessed GPU material transaction. Supply
// the exact admitted cells and computed relief, not an RGB-inferred film;
// use the same native contact adapter and verify inverse history bytes.
#[test]
fn native_cardinal_donor_quota_witnessed_gpu_region_and_inverse_history() {
    use crate::history_size_tests::{gpu, new_canvas};
    use menrva_engine::geom::IRect;
    let gpu = gpu().expect("native donor quota proof requires GPU");
    let s = new_canvas(&gpu, 513, 9);
    let extent = Extent::new(513, 9).unwrap();
    let seed = |x: usize, y: usize| -> Option<Cell> {
        if !(254..=256).contains(&x) || !(3..=5).contains(&y) {
            return Some(Cell::default());
        }
        let fixed = Stock::new([0, 8192, 0, 0, 8192]).unwrap();
        let mobile = if (x, y) == (255, 4) { Stock::new([8, 0, 0, 0, 8]).unwrap() } else { Stock::EMPTY };
        Some(Cell::new(mobile, fixed).unwrap())
    };
    let native = |r: Rect| {
        let (x, y, w, h) = r.xywh();
        IRect::new(x as i32, y as i32, (x + w) as i32, (y + h) as i32)
    };
    let initial = Renderer::default().region([513, 9], oil_render::Rect { x: 254, y: 3, w: 3, h: 3 }, seed).unwrap();
    let rr = initial.rect;
    let rect = Rect::new(extent, rr.x as u32, rr.y as u32, rr.w as u32, rr.h as u32).unwrap();
    let cells = (0..rr.h).flat_map(|j| (0..rr.w).map(move |i| seed(rr.x + i, rr.y + j).unwrap())).collect();
    let raw = Region::of_film(rect, &Film::from_cells(rr.w, rr.h, cells).unwrap()).unwrap();
    let layer = s.shared.lock().doc.current();
    let profile = s.shared.lock().doc.profile;
    {
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        st.flush();
        let (c, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        let id = c.id();
        let version = c.layer_version(layer);
        assert!(
            c.commit_oil_material_region(g, &st.doc, layer, id, version, native(rect), &initial.rgba, raw.planes())
                .unwrap()
        );
    }
    let actual = || {
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        st.flush();
        let (c, g) = (st.canvas.as_ref().unwrap(), st.gpu.as_ref().unwrap());
        let store = c.store(layer).unwrap();
        assert_eq!(store.kind, menrva_gpu::STORE_OIL_MATERIAL);
        assert!(store.material.is_none());
        (
            c.read_layer(g, layer).unwrap(),
            store.planes.iter().map(|&id| c.read_layer(g, id).unwrap()).collect::<Vec<_>>(),
        )
    };
    let before = actual();
    let mask = [255u8; 64];
    let tip = Tip::new(8, &mask).unwrap();
    let d = [ContactDab {
        dab: Dab {
            center: [255.5, 4.5],
            radius: 0.5,
            roundness: 1.,
            angle: 0.,
            alpha: 1.,
            opacity: 1.,
            flip: [false; 2],
        },
        tip,
    }];
    let b = bounds(extent, &d).unwrap().unwrap();
    let edit = {
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        st.flush();
        let (c, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        let id = c.id();
        let version = c.layer_version(layer);
        let receipt = c.read_oil_material_region(g, layer, native(b.captured)).unwrap();
        let capture = Region::new(b.captured, receipt.planes().to_vec().try_into().unwrap()).unwrap();
        let edit = stroke(
            extent,
            b,
            capture.clone(),
            &d,
            BrushLoad::empty(65535).unwrap(),
            Rates { leveling: 256, ..Rates::default() },
            &mut Renderer::default(),
        )
        .unwrap()
        .unwrap();
        assert_eq!((edit.report.moved, edit.report.flux_edges), (4, 4));
        assert_eq!(edit.raw.custody(), capture.custody());
        assert_eq!(at(&edit.raw, 255, 4).mobile().units(), [6, 0, 0, 0, 6]);
        assert_eq!(at(&edit.raw, 255, 4).fixed().units(), [0, 8192, 0, 0, 8192]);
        assert!(
            c.commit_oil_material_region_from_read(
                g,
                &st.doc,
                layer,
                id,
                version,
                native(edit.raw.rect()),
                &edit.visible,
                edit.raw.planes(),
                &receipt
            )
            .unwrap()
        );
        edit
    };
    let after = actual();
    assert_ne!(after.1, before.1);
    assert_eq!(planes::extract(extent, edit.raw.rect(), &after.1).unwrap(), edit.raw);
    let (x, y, w, h) = edit.raw.rect().xywh();
    for j in 0..h as usize {
        let source = ((y as usize + j) * 513 + x as usize) * 4;
        let dst = j * w as usize * 4;
        assert_eq!(&after.0[source..source + w as usize * 4], &edit.visible[dst..dst + w as usize * 4]);
    }
    assert!(s.undo().is_some());
    assert_eq!(actual(), before);
    assert!(s.redo().is_some());
    assert_eq!(actual(), after);
    assert_eq!(s.shared.lock().doc.profile, profile);
    assert_eq!(gpu.errors(), 0);
}
