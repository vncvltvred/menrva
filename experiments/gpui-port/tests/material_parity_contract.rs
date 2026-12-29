//! Actual shared core virtual material contracts for the GPUI port.
//! The dimensionless stock/optical/time quantities are not calibrated
//! pigment chemistry, real mass, bristle physics, sensor force, or native GPU.
#![cfg(feature = "core-adapter")]

mod numerical {
    use menrva_core::{
        munsell::spectral::Official,
        oil_curing::{self as curing, Environment, Formulation, Medium, OilFamily},
        oil_curing_cohorts::{self as age, stroke},
        oil_render::{self as render, Renderer},
        oil_transport::{self as transport, BrushLoad, Cell, Contact, Film, Motion, ONE, Rates, Stock},
        oil_transport_planes::{self as planes, Dab, Extent, Owner, Rect, Region, Tip},
        pigment_mixture::{Origin, Protocol, Units},
        spectral_palette::{self as spectral, Palette, Projector, Slot},
    };
    use menrva_gpui_experiment::parity_fixtures::sha256;
    use std::sync::Arc;

    #[track_caller]
    #[allow(clippy::unwrap_used)]
    fn stock(units: [u32; 5]) -> Stock {
        Stock::new(units).unwrap()
    }
    #[track_caller]
    #[allow(clippy::unwrap_used)]
    fn cell(mobile: [u32; 5], fixed: [u32; 5]) -> Cell {
        Cell::new(stock(mobile), stock(fixed)).unwrap()
    }
    #[track_caller]
    #[allow(clippy::unwrap_used)]
    fn owner(w: u32, h: u32) -> Owner {
        Owner::new(19, 7, Extent::new(w, h).unwrap(), planes::PALETTE_LAYOUT).unwrap()
    }
    #[track_caller]
    #[allow(clippy::unwrap_used)]
    fn full(layer: &age::Layer) -> planes::RawPlanes {
        let e = layer.owner().extent();
        let (w, h) = e.size();
        layer.projection(Rect::new(e, 0, 0, w, h).unwrap()).unwrap().into_planes()
    }

    #[test]
    fn canonical_seven_opaque_planes_store_all_ten_u16_amounts_and_refuse_corruption() {
        let e = Extent::new(2, 2).unwrap();
        let r = Rect::new(e, 0, 0, 2, 2).unwrap();
        let m = [255, 256, 511, 1024, 12345];
        let f = [0, 17, 300, 2000, 81];
        let c = cell(m, f);
        let film = Film::from_cells(2, 2, vec![Cell::default(), Cell::default(), Cell::default(), c]).unwrap();
        let region = Region::of_film(r, &film).unwrap();
        assert_eq!((planes::PLANES, planes::CELL_DATA_BYTES, planes::PALETTE_LAYOUT), (7, 20, 1));
        // Existing shipping raw-wire witness: interleaved little-endian
        // mobile/fixed amounts in RGB triplets, reserved zero and opaque alpha.
        let pixel = [
            [255, 0, 0, 255],
            [0, 0, 1, 255],
            [17, 0, 255, 255],
            [1, 44, 1, 255],
            [0, 4, 208, 255],
            [7, 57, 48, 255],
            [81, 0, 0, 255],
        ];
        for (p, last) in region.planes().iter().zip(pixel) {
            assert_eq!(&p[..12], &[0, 0, 0, 255].repeat(3));
            assert_eq!(&p[12..], &last);
        }
        let raw = region.planes().clone();
        assert_eq!(Region::new(r, raw.clone()).unwrap(), region);
        assert_eq!(region.film().unwrap(), film);
        let custody = planes::validate_full(e, &raw).unwrap();
        assert_eq!((custody.mobile, custody.fixed), (m.map(u64::from), f.map(u64::from)));
        assert_eq!(planes::raw_bounds(e, &raw[0]).unwrap(), Some(planes::DataBounds { x0: 1, y0: 1, x1: 2, y1: 2 }));
        let small = planes::extract(e, Rect::new(e, 1, 1, 1, 1).unwrap(), &raw).unwrap();
        assert_eq!(small.film().unwrap().cells(), &[c]);
        for (plane, offset, byte) in [(0, 15, 254), (6, 14, 1)] {
            let mut bad = raw.clone();
            bad[plane][offset] = byte;
            assert_eq!(planes::validate_full(e, &bad), Err(planes::Error::Cell));
        }
        // Two individually representable u16 amounts whose combined cell
        // occupancy exceeds the real limit must not pass canonical decoding.
        let mut over = planes::empty_full(e);
        over[0][0] = 255;
        over[0][1] = 255;
        over[0][2] = 1;
        assert_eq!(planes::validate_full(e, &over), Err(planes::Error::Cell));
        assert_eq!(planes::validate_full(e, &raw[..6]), Err(planes::Error::Length));
        let mut short = raw.clone();
        short[0].pop();
        assert_eq!(planes::validate_full(e, &short), Err(planes::Error::Length));
        assert_eq!(Extent::new(0, 1), Err(planes::Error::Extent));
        assert_eq!(Extent::new(1025, 1025), Err(planes::Error::Extent));
        assert_eq!(Rect::new(e, 1, 1, 2, 1), Err(planes::Error::Rect));
        assert_eq!(Rect::new(Extent::new(512, 512).unwrap(), 0, 0, 257, 1), Err(planes::Error::Rect));
        assert_eq!(Cell::new(stock([65535, 0, 0, 0, 0]), stock([1, 0, 0, 0, 0])), Err(transport::Error::Amount));
        assert_eq!(region.planes(), &raw);
    }

    #[test]
    fn staged_roi_cpu_commit_conserves_brush_and_planes_and_rejects_stale_owner_or_pixels() {
        let mut own = owner(4, 3);
        let e = own.extent();
        let rect = Rect::new(e, 1, 1, 2, 2).unwrap();
        let original = planes::empty_full(e);
        let mut raw = original.clone();
        let brush = BrushLoad::new(4096, stock([1024, 0, 0, 0, 1024])).unwrap();
        let before = planes::extract(e, rect, &raw).unwrap();
        let contact = Contact { writable: &[true; 4], touch: &[ONE; 4], motion: Motion::default() };
        let rates = Rates { deposit: ONE / 2, ..Default::default() };
        let prepared = planes::stage(own, before.clone(), brush, contact, rates).unwrap();
        assert_eq!((prepared.report().deposited, prepared.report().moved, prepared.report().picked), (1024, 0, 0));
        assert_eq!(prepared.brush_before(), brush);
        assert_eq!(prepared.brush_after().stock().units(), [512, 0, 0, 0, 512]);
        assert_eq!(prepared.after().custody().mobile, [512, 0, 0, 0, 512]);
        assert_eq!(prepared.after().custody().with_brush(prepared.brush_after()), [1024, 0, 0, 0, 1024]);
        assert!(
            prepared.after().film().unwrap().cells().iter().all(|c| c.height() == 256 && c.fixed() == Stock::EMPTY)
        );
        assert_eq!(prepared.before(), &before);
        assert_eq!(raw, original); // stage never publishes native data
        assert_eq!(prepared.revalidate(own.advanced().unwrap(), &before, brush), Err(planes::Error::Stale));
        let mut stale_owner = own.advanced().unwrap();
        let mut stale_brush = brush;
        assert_eq!(
            prepared.clone().commit_cpu(&mut stale_owner, &mut raw, &mut stale_brush),
            Err(planes::Error::Stale)
        );
        assert_eq!(raw, original);
        let mut changed = raw.clone();
        changed[0][(4 + 1) * 4] = 1; // valid changed mobile stock inside reviewed ROI.
        let saved = changed.clone();
        let mut unchanged_owner = own;
        assert_eq!(
            prepared.clone().commit_cpu(&mut unchanged_owner, &mut changed, &mut stale_brush),
            Err(planes::Error::Stale)
        );
        assert_eq!((changed, unchanged_owner, stale_brush), (saved, own, brush));
        let mut different = BrushLoad::new(4096, stock([1023, 0, 0, 0, 1024])).unwrap();
        assert_eq!(
            prepared.clone().commit_cpu(&mut unchanged_owner, &mut raw, &mut different),
            Err(planes::Error::Stale)
        );
        assert_eq!(raw, original);
        let expected_next = prepared.next_owner();
        let after = prepared.after().clone();
        let mut live = brush;
        let report = prepared.commit_cpu(&mut own, &mut raw, &mut live).unwrap();
        assert_eq!(report.deposited, 1024);
        assert_eq!(own, expected_next);
        assert_eq!(planes::extract(e, rect, &raw).unwrap(), after);
        assert_eq!(planes::validate_full(e, &raw).unwrap().with_brush(live), [1024, 0, 0, 0, 1024]);
        for y in 0..3 {
            for x in 0..4 {
                if !(1..3).contains(&x) || !(1..3).contains(&y) {
                    let at = (y * 4 + x) * 4;
                    assert!(raw.iter().all(|p| p[at..at + 4] == [0, 0, 0, 255]));
                }
            }
        }
        let receipt = planes::encode_brush(own, live);
        assert_eq!(receipt.len(), planes::BRUSH_WIRE_SIZE);
        assert_eq!(&receipt[..8], b"PCWETB1\0");
        assert_eq!(planes::decode_brush(own, &receipt), Ok(live));
        assert_eq!(planes::decode_brush(own.advanced().unwrap(), &receipt), Err(planes::Error::Stale));
        assert_eq!(planes::decode_brush(own, &receipt[..59]), Err(planes::Error::Wire));
        let mut invalid = receipt;
        invalid[36..40].copy_from_slice(&0u32.to_le_bytes());
        assert!(planes::decode_brush(own, &invalid).is_err());
    }

    #[test]
    fn finite_deposit_partition_motion_fixed_amounts_and_refused_pressure_are_conservative() {
        let mass = stock([1024, 0, 0, 0, 1024]);
        let expected = [512, 0, 0, 0, 512];
        for side in [1usize, 2, 4] {
            let n = side * side;
            let mut brush = BrushLoad::new(4096, mass).unwrap();
            let mut f = Film::empty(side, side).unwrap();
            let touch = vec![ONE; n];
            let writable = vec![true; n];
            let r = f
                .step(
                    &mut brush,
                    Contact { writable: &writable, touch: &touch, motion: Motion::default() },
                    Rates { deposit: ONE / 2, ..Default::default() },
                )
                .unwrap();
            assert_eq!((r.deposited, r.picked, r.fixed, r.moved), (1024, 0, 0, 0));
            assert_eq!(f.totals(&brush), mass.units().map(u64::from));
            assert_eq!(brush.stock().units(), expected);
            assert_eq!(f.totals(&BrushLoad::empty(1).unwrap()), expected.map(u64::from));
            assert!(f.cells().iter().all(|c| c.height() == (1024 / n) as u32 && c.fixed() == Stock::EMPTY));
        }
        let paint = stock([65, 0, 0, 0, 35]);
        let fixed = stock([7, 0, 0, 0, 3]);
        let mut f =
            Film::from_cells(3, 1, vec![Cell::new(paint, fixed).unwrap(), Cell::default(), Cell::default()]).unwrap();
        let mut b = BrushLoad::empty(100).unwrap();
        let initial = f.totals(&b);
        let rates = Rates { drag: ONE, ..Default::default() };
        let motion = Motion { x: ONE as i16, y: 0 };
        let c = Contact { writable: &[true; 3], touch: &[ONE; 3], motion };
        assert_eq!(f.step(&mut b, c, rates).unwrap().moved, 100);
        assert_eq!(
            f.cells(),
            &[Cell::new(Stock::EMPTY, fixed).unwrap(), Cell::new(paint, Stock::EMPTY).unwrap(), Cell::default()]
        );
        let c2 = Contact { writable: &[true, true, false], ..c };
        let prior = f.clone();
        assert_eq!(f.step(&mut b, c2, rates).unwrap().moved, 0);
        assert_eq!(f, prior);
        assert_eq!(f.step(&mut b, c, rates).unwrap().moved, 100);
        assert_eq!(f.step(&mut b, c, rates).unwrap().moved, 0);
        let reverse = Contact { motion: Motion { x: -(ONE as i16), y: 0 }, ..c };
        assert_eq!(f.step(&mut b, reverse, rates).unwrap().moved, 100);
        assert_eq!(f.totals(&b), initial);
        assert_eq!(f.cells()[0].fixed(), fixed);
        let old = (f.clone(), b);
        // Plain public pulse has no admitted continuous pressure/tracer plane.
        // A nonzero pressure-squeeze setting may not guess pen pressure.
        for invalid in [
            Rates { pressure_squeeze: ONE, ..Default::default() },
            Rates { volatile_gradient_drag: 1, ..Default::default() },
            Rates { deposit: ONE + 1, ..Default::default() },
        ] {
            assert_eq!(f.step(&mut b, c, invalid), Err(transport::Error::Rate));
            assert_eq!((&f, b), (&old.0, old.1));
        }
        assert_eq!(
            f.step(&mut b, Contact { motion: Motion { x: ONE as i16, y: 1 }, ..c }, rates),
            Err(transport::Error::Motion)
        );
        assert_eq!((&f, b), (&old.0, old.1));
    }

    #[test]
    fn actual_tip_alpha_opacity_and_selection_contact_are_applied_once_not_physical_force() {
        let extent = Extent::new(8, 8).unwrap();
        let d =
            Dab { center: [2., 2.], radius: 1., roundness: 1., angle: 0., alpha: 1., opacity: 1., flip: [false; 2] };
        let r = planes::dab_roi(extent, d).unwrap().unwrap();
        assert_eq!(r.xywh(), (0, 0, 4, 4));
        let pixels = [255, 0, 255, 0];
        let tip = Tip::new(2, &pixels).unwrap();
        let base = planes::raster_contact(extent, r, d, tip, &[true; 16], Motion::default()).unwrap();
        assert_eq!(base.touch()[5], ONE);
        assert_eq!(base.touch()[6], 0);
        assert_eq!(base.touch()[4], 0);
        let flipped =
            planes::raster_contact(extent, r, Dab { flip: [true, false], ..d }, tip, &[true; 16], Motion::default())
                .unwrap();
        assert_eq!((flipped.touch()[5], flipped.touch()[6]), (0, ONE));
        let mut allow = [true; 16];
        allow[5] = false;
        let clipped =
            planes::raster_contact(extent, r, Dab { alpha: 0.5, opacity: 0.5, ..d }, tip, &allow, Motion::default())
                .unwrap();
        assert_eq!((clipped.touch()[5], clipped.touch()[9]), (0, 256));
        let low = planes::raster_contact(
            extent,
            r,
            Dab { alpha: 0.25, opacity: 1., ..d },
            tip,
            &[true; 16],
            Motion::default(),
        )
        .unwrap();
        assert_eq!(low.touch()[5], 256);
        assert_eq!(pixels, [255, 0, 255, 0]);
        assert!(planes::dab_roi(extent, Dab { alpha: 0., ..d }).unwrap().is_none());
        assert!(planes::dab_roi(extent, Dab { opacity: 0., ..d }).unwrap().is_none());
        assert_eq!(planes::dab_roi(extent, Dab { radius: f32::NAN, ..d }), Err(planes::Error::Contact));
        assert_eq!(planes::dab_roi(extent, Dab { radius: 61., ..d }), Err(planes::Error::Contact));
        assert_eq!(
            planes::raster_contact(
                extent,
                Rect::new(extent, 1, 1, 2, 2).unwrap(),
                d,
                tip,
                &[true; 4],
                Motion::default()
            ),
            Err(planes::Error::Contact)
        );
        assert!(Tip::new(2, &[0; 3]).is_err());
    }

    #[test]
    fn chronological_book_exact_debit_adjacent_transfer_age_and_checked_projection() {
        let mut l = age::Layer::empty(owner(3, 2)).unwrap();
        let s = stock([400, 300, 200, 100, 1000]);
        let mut fresh = l.fresh_supply(s, Formulation::default(), 0.5, 0.5, 0.5).unwrap();
        let mut stale = l.fresh_supply(s, Formulation::default(), 0.5, 0.5, 0.5).unwrap();
        let prior_owner = l.owner();
        let first = l.deposit(prior_owner, &mut fresh, 0, true, 800).unwrap();
        assert_eq!(first.amount, [160, 120, 80, 40, 400]);
        assert_eq!(fresh.stock().units(), [240, 180, 120, 60, 600]);
        let unchanged = l.encode();
        assert_eq!(l.deposit(l.owner(), &mut stale, 1, true, 800), Err(age::Error::Stale));
        assert_eq!(stale.stock(), s);
        assert_eq!(l.encode(), unchanged);
        let second = l.deposit(l.owner(), &mut fresh, 1, true, 1200).unwrap();
        assert_eq!(second.cohort, first.cohort);
        assert_eq!(fresh.stock(), Stock::EMPTY);
        assert_eq!(l.custody().total(), s.units().map(u64::from));
        assert_eq!(l.custody().fixed, [0; 5]);
        let unchanged = l.encode();
        assert_eq!(l.transfer(l.owner(), 0, 2, [true, true], 400), Err(age::Error::Cell));
        assert_eq!(l.transfer(l.owner(), 0, 1, [true, false], 400), Err(age::Error::Cell));
        assert_eq!(l.encode(), unchanged);
        let moved = l.transfer(l.owner(), 0, 1, [true, true], 400).unwrap();
        assert_eq!(moved.amount, [80, 60, 40, 20, 200]);
        assert_eq!(l.cell(0).unwrap().mobile().units(), [80, 60, 40, 20, 200]);
        assert_eq!(l.custody().total(), s.units().map(u64::from));
        assert_eq!(l.clock(), 0);
        let old = l.custody();
        let n = l.advance(l.owner(), Environment::default(), 72 * 8).unwrap();
        assert_eq!((n.ticks, n.clock), (576, 576));
        assert!(n.fixed_gain[transport::BINDER] > 0);
        assert_eq!(l.custody().total(), old.total());
        for i in 0..5 {
            assert_eq!(l.custody().fixed[i], old.fixed[i] + n.fixed_gain[i]);
        }
        let phase = *l.cohort(first.cohort).unwrap();
        let total_old = l.cohort_custody(first.cohort).unwrap();
        let stock2 = stock([0, 200, 0, 0, 300]);
        let mut supply = l.fresh_supply(stock2, Formulation::default(), 2., 0., 0.5).unwrap();
        let fresh = l.deposit(l.owner(), &mut supply, 1, true, 500).unwrap();
        assert_ne!(fresh.cohort, first.cohort);
        assert_eq!(l.cohort(fresh.cohort).unwrap().born(), 576);
        assert_eq!(l.cohort(fresh.cohort).unwrap().chemistry().ticks(), 0);
        assert_eq!(*l.cohort(first.cohort).unwrap(), phase);
        assert_eq!(l.cohort_custody(first.cohort).unwrap(), total_old);
        let raw = full(&l);
        let wire = l.encode();
        let validated = planes::validate_full(l.owner().extent(), &raw).unwrap();
        assert_eq!((validated.mobile, validated.fixed), (l.custody().mobile, l.custody().fixed));
        assert_eq!(age::Layer::decode_checked(l.owner(), &wire, &raw).unwrap(), l);
        assert!(age::Layer::decode_checked(prior_owner, &wire, &raw).is_err());
        let mut corrupt = wire.clone();
        corrupt[0] ^= 1;
        assert!(age::Layer::decode_checked(l.owner(), &corrupt, &raw).is_err());
        let mut corrupt = raw.clone();
        corrupt[6][2] = 1;
        assert!(age::Layer::decode_checked(l.owner(), &wire, &corrupt).is_err());
        assert!(age::Layer::admit_empty(l.owner(), &raw).is_err()); // unknown pre-existing age is not fresh
        assert_eq!(l.encode(), wire);
        assert_eq!(full(&l), raw);
    }

    #[test]
    fn chronological_staged_dab_has_exact_fresh_supply_debit_and_never_mints_age() {
        let mut l = age::Layer::empty(owner(2, 2)).unwrap();
        let stock = stock([1024, 0, 0, 0, 1024]);
        let mut supply = l.fresh_supply(stock, Formulation::default(), 1., 1., 0.5).unwrap();
        let rect = Rect::new(l.owner().extent(), 0, 0, 2, 2).unwrap();
        let pulse = stroke::Pulse { rect, writable: &[true; 4], touch: &[ONE; 4] };
        let rates = Rates { deposit: ONE / 2, ..Default::default() };
        let prior = l.encode();
        let prep = stroke::stage(&l, l.owner(), Some(&supply), 4096, &[pulse], rates).unwrap().unwrap();
        let r = prep.receipt();
        assert_eq!((r.deposited, r.picked), (1024, 0));
        assert_eq!(r.introduced, [1024, 0, 0, 0, 1024]);
        assert_eq!(r.deposited_fresh, [512, 0, 0, 0, 512]);
        assert_eq!(r.returned_fresh, [512, 0, 0, 0, 512]);
        assert_eq!(r.returned_existing, [0; 5]);
        assert_eq!(l.encode(), prior);
        assert_eq!(supply.stock(), stock);
        assert!(prep.revalidate(&l, None).is_err());
        assert_eq!(prep.commit_state(&mut l, Some(&mut supply)).unwrap(), r);
        assert_eq!(supply.stock().units(), r.returned_fresh);
        assert_eq!(l.custody().mobile, r.deposited_fresh);
        assert_eq!(l.custody().fixed, [0; 5]);
        assert_eq!(l.clock(), 0);
        assert_eq!(l.cohorts().len(), 1);
        assert_eq!(l.cohorts()[0].born(), 0);
        assert_eq!(l.cohorts()[0].chemistry().ticks(), 0);
        assert_eq!(l.fragments().len(), 4);
    }

    #[test]
    fn virtual_depth_column_inventory_partition_roundtrip_and_no_hidden_clock() {
        let formulation = Formulation { oil: OilFamily::WalnutLike, medium: Medium::VolatileBearing };
        let mut whole = curing::Film::new(formulation, 2., 0.12, 0.5).unwrap();
        let mut split = whole;
        let climate = Environment::new(31., 0.4, 0.7, 0.65).unwrap();
        assert_eq!(whole.ticks(), 0);
        assert_eq!(whole.advance(climate, 0).unwrap().ticks, 0);
        assert_eq!(whole, split);
        whole.advance(climate, 503).unwrap();
        split.advance(climate, 127).unwrap();
        split = curing::Film::decode(&split.encode()).unwrap();
        split.advance(climate, 376).unwrap();
        assert_eq!(whole.encode(), split.encode());
        assert_eq!(whole.ticks(), 503);
        assert_eq!(whole.model_hours(), 503. / 8.);
        let inv = whole.inventory();
        assert!((inv.binder_sites - whole.depth()).abs() < 1e-9);
        assert!(inv.oxygen_balance_error().abs() < 1e-9);
        assert!(inv.volatile_balance_error().abs() < 1e-9);
        assert!(inv.oxygen_consumed >= 0. && inv.volatile_emitted >= 0.);
        let wire = whole.encode();
        assert_eq!(wire.len(), curing::WIRE_LEN);
        assert_eq!(whole.advance(climate, curing::MAX_ADVANCE_TICKS + 1), Err(curing::Error::StepLimit));
        assert_eq!(whole.encode(), wire);
        for size in [0, 8, wire.len() - 1] {
            assert_eq!(curing::Film::decode(&wire[..size]), Err(curing::Error::Wire));
        }
        let mut bad = wire.clone();
        bad[24..32].copy_from_slice(&f64::NAN.to_le_bytes());
        assert_eq!(curing::Film::decode(&bad), Err(curing::Error::Wire));
        assert!(Environment::new(f64::NAN, 0.5, 1., 1.).is_err());
        assert!(Environment::new(20., 1.01, 1., 1.).is_err());
        assert!(curing::Film::new(formulation, 0., 0., 0.5).is_err());
        // Closed-boundary zero initial oxygen model cannot fabricate network.
        let mut closed = curing::Film::new(Formulation::default(), 0.5, 0., 0.5).unwrap();
        closed.advance(Environment::new(20., 0.5, 0., 0.).unwrap(), 72 * 8).unwrap();
        assert_eq!(
            (closed.summary().average_network, closed.inventory().oxygen_in, closed.inventory().oxygen_consumed),
            (0., 0., 0.)
        );
    }

    #[test]
    fn real_legacy_cpu_projection_matches_scalar_synthetic_pixel_witness_and_read_only_roi() {
        let cases = [
            (Cell::default(), [0, 0, 0, 0]),
            (cell([8192, 0, 0, 0, 0], [0; 5]), [175, 149, 119, 227]),
            (cell([0, 8192, 0, 0, 0], [0; 5]), [112, 130, 171, 226]),
            (cell([0, 0, 8192, 0, 0], [0; 5]), [120, 107, 119, 232]),
            (cell([0, 0, 0, 8192, 0], [0; 5]), [219, 219, 217, 223]),
            (cell([0, 0, 0, 0, 8192], [0; 5]), [25, 25, 25, 25]),
            (cell([0; 5], [8192, 0, 0, 0, 0]), [165, 133, 93, 224]),
            (cell([4096, 4096, 0, 0, 0], [0; 5]), [138, 144, 138, 240]),
            (cell([512, 0, 0, 0, 0], [0; 5]), [42, 41, 38, 53]),
        ];
        let mut renderer = Renderer::default();
        let input = cases;
        for (c, expected) in cases {
            let r = renderer.region([5, 5], render::Rect { x: 2, y: 2, w: 1, h: 1 }, |_, _| Some(c)).unwrap();
            assert_eq!(r.rect, render::Rect { x: 1, y: 1, w: 3, h: 3 });
            let pixel = &r.rgba[16..20];
            assert!(pixel[..3].iter().all(|v| *v <= pixel[3]));
            // Shipping independent scalar two-flux three-band oracle: <=1
            // encoded premultiplied byte at this exact central sample only.
            assert!(pixel.iter().zip(expected).all(|(v, w)| v.abs_diff(w) <= 1), "{pixel:?} vs {expected:?}");
        }
        assert_eq!(input, cases);
        let source = |x: usize, y: usize| Some(cases[(x + y * 5) % cases.len()].0);
        let full = renderer.region([5, 5], render::Rect { x: 0, y: 0, w: 5, h: 5 }, source).unwrap();
        let part = renderer.region([5, 5], render::Rect { x: 2, y: 2, w: 1, h: 1 }, source).unwrap();
        for y in 1..4 {
            for x in 1..4 {
                let i = (y * 5 + x) * 4;
                let j = ((y - 1) * 3 + x - 1) * 4;
                assert_eq!(&full.rgba[i..i + 4], &part.rgba[j..j + 4]);
            }
        }
        let cold = Renderer::default().region([5, 5], render::Rect { x: 2, y: 2, w: 1, h: 1 }, source).unwrap();
        assert_eq!(cold.rgba, part.rgba);
        assert_eq!(
            renderer
                .region([5, 5], render::Rect { x: 2, y: 2, w: 1, h: 1 }, |x, y| if (x, y) == (0, 0) {
                    None
                } else {
                    source(x, y)
                })
                .unwrap_err(),
            render::Error::MissingCell
        );
    }

    #[test]
    fn bound_palette_missing_fake_sources_wrong_protocol_and_overflow_fail_closed() {
        let p =
            Protocol::new(Units::VirtualInverseLength, Origin::Model, "virtual source", "explicit protocol").unwrap();
        assert!(Slot::csv("RGB is not a spectral source", p.clone(), b"r,g,b\n1,2,3\n").is_err());
        assert!(Slot::virtual_snapshot(4, p.clone()).is_err());
        assert_eq!(Palette::authored_four(&[], &[]).unwrap_err(), spectral::Error::Standard);

        let mut fake_light = String::from("wavelength_nm,relative_spd\n");
        let mut fake_observer = String::from("wavelength_nm,x_bar,y_bar,z_bar\n");
        for nm in menrva_core::pigment_mixture::wavelengths() {
            fake_light.push_str(&format!("{nm},1\n"));
            fake_observer.push_str(&format!("{nm},1,1,1\n"));
        }
        assert_eq!(
            Palette::authored_four(fake_light.as_bytes(), fake_observer.as_bytes()).unwrap_err(),
            spectral::Error::Standard
        );
        let foreign =
            Protocol::new(Units::VirtualInverseLength, Origin::Model, "foreign medium", "explicit protocol").unwrap();
        let [a, b, c] = [0, 1, 2].map(|n| Slot::virtual_snapshot(n, p.clone()).unwrap());
        let d = Slot::virtual_snapshot(3, foreign).unwrap();
        assert_eq!(Palette::new([a, b, c, d], 1., &[], &[]).unwrap_err(), spectral::Error::Protocol);

        let [a, b, c, d] = [0, 1, 2, 3].map(|n| Slot::virtual_snapshot(n, p.clone()).unwrap());
        assert_eq!(Palette::new([a, b, c, d], f64::NAN, &[], &[]).unwrap_err(), spectral::Error::Scale);
        assert!(Palette::decode(b"PCSTORE2").is_err());
        assert_eq!(spectral::combined_stock([u32::MAX, 0, 0, 0, 0], [1, 0, 0, 0, 0]), Err(spectral::Error::Stock));
        let mut cache = None;
        assert!(Renderer::select_owner(&mut cache, render::Owner::Legacy, None).unwrap().palette_id().is_none());
        assert!(Renderer::select_owner(&mut cache, render::Owner::Bound(b"unverified RGB"), None).is_err());
        assert!(cache.as_ref().unwrap().palette_id().is_none());
    }

    #[test]
    #[ignore = "requires original CIE files through PROCRAFT_PIGMENT_D65_CSV and PROCRAFT_PIGMENT_CMF_CSV; explicit run, never silent skip"]
    fn official_original_cie_positive_projection_receipt_and_mutated_source_refusal() {
        let light = std::fs::read(std::env::var_os("PROCRAFT_PIGMENT_D65_CSV").unwrap()).unwrap();
        let observer = std::fs::read(std::env::var_os("PROCRAFT_PIGMENT_CMF_CSV").unwrap()).unwrap();
        assert_eq!(sha256(&light).as_deref(), Some(Official::D65.sha256()));
        assert_eq!(sha256(&observer).as_deref(), Some(Official::Cie1931.sha256()));
        let p = Arc::new(Palette::authored_four(&light, &observer).unwrap());
        assert_eq!(p.original_d65(), light);
        assert_eq!(p.original_1931(), observer);
        assert_eq!(p.light().receipt().official(), Some(Official::D65));
        assert_eq!(p.observer().verified_cie(), Some(Official::Cie1931));
        let decoded = Palette::decode(p.wire()).unwrap();
        assert_eq!(decoded.id(), p.id());
        assert_eq!(decoded.wire(), p.wire());
        let mut altered = observer.clone();
        altered[0] ^= 1;
        assert_eq!(Palette::authored_four(&light, &altered).unwrap_err(), spectral::Error::Standard);
        let mut bad = p.wire().to_vec();
        bad[21] ^= 1;
        assert_eq!(Palette::decode(&bad).unwrap_err(), spectral::Error::Integrity);
        let mut projector = Projector::new(Arc::clone(&p));
        assert_eq!(projector.project([0; 5]).unwrap().rgba, [0; 4]);
        let binder = projector.project([0, 0, 0, 0, 8192]).unwrap();
        assert_eq!((binder.rgba, binder.thickness), ([0; 4], 1.));
        let pigment = projector.project([4096, 0, 0, 0, 0]).unwrap();
        let with_binder = projector.project([4096, 0, 0, 0, 4096]).unwrap();
        assert_eq!(pigment.rgba, with_binder.rgba);
        assert_ne!(pigment.rgba, [0; 4]);
        assert!(pigment.rgba[..3].iter().all(|v| *v <= pigment.rgba[3]));
        for (a, b) in pigment.reflected.sampled.object.into_iter().zip(with_binder.reflected.sampled.object) {
            assert!((a - b).abs() <= 2e-12);
        }
        let mut cache = None;
        assert_eq!(
            Renderer::select_owner(&mut cache, render::Owner::Bound(p.wire()), None).unwrap().palette_id(),
            Some(p.id())
        );
        assert!(Renderer::select_owner(&mut cache, render::Owner::Legacy, Some(Arc::clone(&p))).is_err());
        assert_eq!(cache.as_ref().unwrap().palette_id(), Some(p.id()));
        assert_eq!(projector.project([65535, 1, 0, 0, 0]), Err(spectral::Error::Stock));
        assert_eq!(p.original_d65(), light);
        assert_eq!(p.original_1931(), observer);
    }
}

// Actual core session admission only. Never run against the numerical
// source-subset or a metadata projection; no pressure/stroke/GPU claims.
mod full_core_session {
    use menrva_core::oil_transport::ONE;
    use menrva_core::{CanvasSession, live_oil::OilReliefPreset, wet_material::WetSettings};

    #[test]
    fn unshown_session_and_invalid_wet_settings_never_activate_or_change_brush() {
        let _: fn(&CanvasSession, Option<OilReliefPreset>) -> bool = CanvasSession::set_live_oil_preset;
        let _: fn(&CanvasSession, Option<WetSettings>) -> bool = CanvasSession::set_wet_material_settings;
        let s = CanvasSession::new(8, 8);
        s.set_color(0.25, 0.5, 0.75);
        s.set_brush_size(0.2);
        s.set_brush_opacity(0.7);
        let snapshot = || {
            let b = s.current_brush();
            let i = s.info();
            (
                (b.id, b.set, b.index, b.name),
                s.color(),
                s.profile(),
                i.size,
                i.opacity,
                s.edits(),
                i.can_undo,
                i.can_redo,
                s.live_oil_preset(),
                s.wet_material_settings(),
            )
        };
        let before = snapshot();
        assert!(
            s.live_oil_preset().is_none() && s.wet_material_settings().is_none() && s.wet_material_receipt().is_none()
        );
        for preset in [
            OilReliefPreset::Low,
            OilReliefPreset::Body,
            OilReliefPreset::Ridge,
            OilReliefPreset::BristleRound,
            OilReliefPreset::BristleFlat,
            OilReliefPreset::BristleFan,
        ] {
            assert!(!preset.label().is_empty() && !preset.short().is_empty());
            assert!(!s.set_live_oil_preset(Some(preset)));
            assert!(s.take_live_oil_notice().is_some_and(|(_, warning)| warning));
            assert_eq!(snapshot(), before);
        }
        assert!(!s.set_wet_material_settings(Some(WetSettings { deposit: ONE + 1, ..Default::default() })));
        assert!(s.take_wet_material_notice().is_some_and(|(_, warning)| warning));
        assert!(s.wet_material_receipt().is_none());
        assert_eq!(snapshot(), before);
        assert!(s.set_live_oil_preset(None));
        assert!(s.set_wet_material_settings(None));
        assert_eq!(snapshot(), before);
    }
}
