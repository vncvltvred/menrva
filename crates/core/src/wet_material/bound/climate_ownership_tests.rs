//! Exact actual aged native ownership across a partial older-lot
//! pickup, a new fresh formulation, and two explicit climate choices.
use super::*;
use crate::{
    history_size_tests::{gpu, new_canvas},
    oil_curing::{Medium, OilFamily},
};

const SIZE: u32 = 64;

#[derive(Debug, PartialEq)]
struct Actual {
    doc: Document,
    canvas: u64,
    owner: LayerId,
    version: u64,
    revision: u64,
    history: (usize, usize, u64),
    visible: Vec<u8>,
    raw: Vec<Vec<u8>>,
    binding: MaterialBinding,
    book: Book,
}

fn actual(s: &CanvasSession) -> Actual {
    let mut st = s.shared.lock();
    st.flush();
    let owner = st.doc.current();
    let (c, g) = (st.canvas.as_ref().unwrap(), st.gpu.as_ref().unwrap());
    let binding = owner_binding(c, owner).unwrap().unwrap();
    let raw = read_full(c, g, owner, &binding).unwrap().planes().to_vec();
    let book = read_book(owner, planes::Extent::new(SIZE, SIZE).unwrap(), &binding, &raw).unwrap();
    Actual {
        doc: st.doc.clone(),
        canvas: c.id(),
        owner,
        version: c.layer_version(owner),
        revision: st.revision,
        history: c.history_at(),
        visible: c.read_layer(g, owner).unwrap(),
        raw,
        binding,
        book,
    }
}

fn same_material(a: &Actual, b: &Actual) {
    assert_eq!((a.canvas, a.owner), (b.canvas, b.owner));
    assert!(a.doc == b.doc && a.visible == b.visible && a.raw == b.raw && a.binding == b.binding && a.book == b.book);
}
fn full(book: &Book) -> planes::RawPlanes {
    let extent = book.owner().extent();
    let (w, h) = extent.size();
    book.projection(planes::Rect::new(extent, 0, 0, w, h).unwrap()).unwrap().into_planes()
}
fn stroke([x0, y0]: [f32; 2], [x1, y1]: [f32; 2], n: u32, time: f64) -> Vec<PenSample> {
    (0..n)
        .map(|i| {
            let f = i as f32 / (n - 1) as f32;
            PenSample {
                x: x0 + (x1 - x0) * f,
                y: y0 + (y1 - y0) * f,
                pressure: 0.74 + 0.07 * i.rem_euclid(3) as f32,
                tilt: 0.3,
                orientation: 0.6,
                roll: 0.,
                time_ms: time + f64::from(i) * 9.,
            }
        })
        .collect()
}
fn paint(s: &CanvasSession, a: &[PenSample]) {
    s.stroke_begin(PointerKind::Stylus, vec![a[0]]);
    s.stroke_add(a[1..a.len() - 1].to_vec());
    s.stroke_end(vec![*a.last().unwrap()]);
}
fn stock(before: &Book, after: &Book, r: WetReceipt) {
    let (a, b) = (before.custody(), after.custody());
    for i in 0..t::CHANNELS {
        assert_eq!(
            a.mobile[i] + a.fixed[i] + u64::from(r.source[i]),
            b.mobile[i] + b.fixed[i] + u64::from(r.returned_stock[i])
        );
    }
    assert_eq!(a.fixed, b.fixed);
    assert_eq!(r.fixed, 0);
    assert_eq!(u64::from(r.introduced) + r.picked, u64::from(r.returned) + r.deposited);
}
fn exact_time(s: &CanvasSession, before: &Actual, climate: Environment, ticks: u32) -> Actual {
    // Detached copy of the actual loaded typed book is the reference
    // model. No stale palette/draft/formulation/visible RGB is its input.
    let mut expected = before.book.clone();
    let advance = expected.advance(expected.owner(), climate, ticks).unwrap();
    assert!(s.advance_bound_wet_material(climate, ticks));
    let after = actual(s);
    assert!(after.book == expected);
    assert_eq!(after.raw, full(&expected).to_vec());
    assert_eq!(after.book.clock(), before.book.clock() + u64::from(ticks));
    assert_eq!(after.binding.palette(), before.binding.palette());
    assert_eq!(after.binding.revision(), before.binding.revision() + 1);
    assert_eq!(after.book.custody().total(), before.book.custody().total());
    assert_eq!(after.history.0, before.history.0 + 1);
    assert_eq!(s.wet_cohort_receipt().unwrap().advance, Some(advance));
    assert_eq!(s.wet_material_receipt().unwrap().fixed, advance.fixed_gain.iter().sum::<u64>());
    after
}

#[test]
#[ignore = "requires native GPU and original local CIE D65/1931 fixtures"] // i18n: literal
fn actual_partial_old_pickup_keeps_loaded_chemistry_until_explicit_climate_and_fresh_admission() {
    let g = gpu().expect("actual age climate ownership GPU"); // i18n: literal
    let s = new_canvas(&g, SIZE, SIZE);
    let [palette, _] = oil_render::spectral_fixture_pair();
    let a = CureSettings {
        formulation: Formulation { oil: OilFamily::LinseedLike, medium: Medium::VolatileBearing },
        depth: 0.5,
        initial_oxygen: 1.,
        conditioning: 0.4,
    };
    let b = CureSettings {
        formulation: Formulation { oil: OilFamily::WalnutLike, medium: Medium::Bodied },
        depth: 2.,
        initial_oxygen: 0.2,
        conditioning: 0.85,
    };
    let climate_a = Environment::new_independent(20., 0.25, 0.8, 1., 1., 0.75).unwrap();
    let climate_b = Environment::new_independent(31., 0.85, 0.1, 0.1, 0., 1.).unwrap();
    let base = WetSettings {
        material: WetPigment::WarmEarth,
        continuous_contact: true,
        bristle: WetBristle::Round,
        stroke_load: 180_000,
        binder_share: 512,
        deposit: 750,
        mobility: 0,
        drag: 0,
        leveling: 0,
        viscosity: 0,
        pickup: 0,
        ..WetSettings::default()
    };
    s.set_brush_size(0.26);
    s.set_brush_opacity(0.88);
    s.set_input_settings(0., 0., 0., 0., true, vec![]);
    s.set_pen_pressure_scale(1.);
    s.set_pen_tilt_known(true);
    assert!(s.set_bound_wet_material_settings(base, Some(palette.clone()), Some(a)));
    paint(&s, &stroke([13., 32.], [51., 32.], 35, 100.));
    assert!(s.wet_material_receipt().is_some_and(|r| r.deposited > 0));
    let seeded = actual(&s);
    assert_eq!(seeded.book.clock(), 0);
    assert_eq!(seeded.book.cohorts().len(), 1);
    let old_id = seeded.book.fragments()[0].cohort();
    let old_initial = chemistry::Film::new(a.formulation, a.depth, a.initial_oxygen, a.conditioning).unwrap();
    assert_eq!(seeded.book.cohort(old_id).unwrap().chemistry(), &old_initial);
    let aged = exact_time(&s, &seeded, climate_a, 8 * 72);
    assert!(aged.book.custody().mobile.iter().sum::<u64>() > 0 && aged.book.custody().fixed[4] > 0);
    let old_model = *aged.book.cohort(old_id).unwrap().chemistry();
    assert_ne!(old_model, old_initial);
    assert_eq!(s.wet_cure_settings(), Some(a));

    // Select a pickup-only recipe. The independently chosen future
    // climate and next fresh chemistry are not a property of a pen.
    // Actual new A-tagged input captures the admitted A preparation.
    let partial = WetSettings { stroke_load: 0, deposit: 0, pickup: 420, mobility: t::ONE, ..base };
    assert!(s.set_bound_wet_material_settings(partial, None, Some(a)));
    assert!(actual(&s) == aged);
    s.set_brush_size(0.19);
    let samples = stroke([27.5, 32.], [37.5, 32.25], 12, 2000.);
    s.stroke_begin(PointerKind::Stylus, vec![samples[0]]);
    s.stroke_add(samples[1..samples.len() - 1].to_vec());
    let frozen = {
        let st = s.shared.lock();
        let p = st.wet_pending.as_ref().unwrap();
        assert_eq!(p.settings, partial);
        assert_eq!(p.preparation.as_ref().unwrap().curing, Some(a));
        (p.layer, p.canvas, p.version, p.samples.clone(), p.preparation.clone(), p.binding.clone())
    };
    let prior_receipt = s.wet_material_receipt();
    let prior_age = s.wet_cohort_receipt();
    // The chosen future climate cannot be applied while this actual
    // partial brush is unresolved; refusal must not settle/cancel it.
    assert!(!s.advance_bound_wet_material(climate_b, 8));
    assert!(s.take_wet_material_notice().is_some_and(|(n, e)| e && n.contains("Lift the pen")));
    {
        let st = s.shared.lock();
        let p = st.wet_pending.as_ref().unwrap();
        assert!((p.layer, p.canvas, p.version, p.samples.clone(), p.preparation.clone(), p.binding.clone()) == frozen);
        assert_eq!(st.revision, aged.revision);
        assert_eq!(st.canvas.as_ref().unwrap().history_at(), aged.history);
    }
    assert_eq!(s.wet_material_receipt(), prior_receipt);
    assert_eq!(s.wet_cohort_receipt(), prior_age);
    s.stroke_end(vec![*samples.last().unwrap()]);
    let picked = actual(&s);
    let returned = s.wet_material_receipt().unwrap();
    assert_eq!((returned.introduced, returned.deposited, returned.moved), (0, 0, 0));
    assert!(returned.picked > 0 && returned.picked < aged.book.custody().mobile.iter().sum::<u64>());
    assert_eq!(returned.picked, u64::from(returned.returned));
    stock(&aged.book, &picked.book, returned);
    assert_eq!(picked.book.clock(), aged.book.clock());
    assert_eq!(picked.book.cohorts().len(), 1);
    let old = picked.book.cohort(old_id).unwrap();
    assert_eq!(old.chemistry(), &old_model);
    assert_eq!(old.exported(), returned.returned_stock.map(u64::from));
    let pickup_receipt = s.wet_cohort_receipt().unwrap();
    assert_eq!(pickup_receipt.clock, aged.book.clock());
    let rr = pickup_receipt.stroke.unwrap();
    assert_eq!(rr.returned_existing, returned.returned_stock.map(u64::from));
    assert_eq!(rr.returned_fresh, [0; t::CHANNELS]);
    assert!(pickup_receipt.returned_lots.iter().all(|r| r.cohort == Some(old_id)));
    assert_eq!(picked.history.0, aged.history.0 + 1);

    // Explicitly adopt B as the starting recipe for NEW stock, but not
    // as a replacement for the loaded A's chemistry or its future
    // climate. Selecting this new native supply alone is not a stroke.
    let fresh = WetSettings { material: WetPigment::DeepBlue, stroke_load: 95_000, deposit: 350, ..base };
    assert!(s.set_bound_wet_material_settings(fresh, None, Some(b)));
    assert_eq!(s.wet_cure_settings(), Some(b));
    assert!(actual(&s) == picked);
    let before_fresh = s.wet_material_receipt();
    let before_fresh_age = s.wet_cohort_receipt();
    assert_eq!(before_fresh, Some(returned));
    assert_eq!(before_fresh_age.as_ref().unwrap().clock, picked.book.clock());
    s.set_brush_size(0.23);
    paint(&s, &stroke([20., 35.], [44., 35.], 25, 3000.));
    let both = actual(&s);
    let new_r = s.wet_material_receipt().unwrap();
    assert_eq!(new_r.introduced, fresh.stroke_load);
    assert!(new_r.deposited > 0 && new_r.picked == 0);
    stock(&picked.book, &both.book, new_r);
    assert_eq!(both.history.0, picked.history.0 + 1);
    assert_eq!(both.book.clock(), picked.book.clock());
    assert_eq!(both.book.cohorts().iter().map(|c| c.born()).collect::<Vec<_>>(), [0, 8 * 72]);
    assert_eq!(both.book.cohort(old_id).unwrap(), picked.book.cohort(old_id).unwrap());
    let new_model = chemistry::Film::new(b.formulation, b.depth, b.initial_oxygen, b.conditioning).unwrap();
    assert_eq!(both.book.cohorts()[1].chemistry(), &new_model);
    assert_eq!(new_model.ticks(), 0);
    assert_ne!(new_model, old_model);

    // A real explicit advance now uses the chosen B climate for the
    // immutable two loaded formulations. An A-climate counterfactual
    // on the same exact starting book gives distinct chemistry, not an
    // alleged strength/physical calibration claim.
    let ticks = 8 * 18;
    let mut wrong = both.book.clone();
    wrong.advance(wrong.owner(), climate_a, ticks).unwrap();
    let timed = exact_time(&s, &both, climate_b, ticks);
    assert_ne!(timed.book.cohorts(), wrong.cohorts());
    assert_eq!(timed.book.cohorts()[0].chemistry().formulation(), a.formulation);
    assert_eq!(timed.book.cohorts()[1].chemistry().formulation(), b.formulation);
    assert_eq!(timed.book.cohorts()[0].chemistry().ticks(), 8 * 72 + u64::from(ticks));
    assert_eq!(timed.book.cohorts()[1].chemistry().ticks(), u64::from(ticks));
    assert_eq!(s.wet_cure_settings(), Some(b));
    assert!(s.undo().is_some());
    same_material(&actual(&s), &both);
    assert!(s.redo().is_some());
    same_material(&actual(&s), &timed);
    assert_eq!(g.errors(), 0);
}
