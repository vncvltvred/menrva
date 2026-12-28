//! Controlled full native raster and real bound GPU commit/history custody.
//! The square tip and alpha are a deliberate admitted test fixture, not
//! a claim that a public brush or calibrated pen gives a full physical dose.
use super::*;
use crate::history_size_tests::{folder, gpu, new_canvas, opened, text};

#[derive(Debug, PartialEq, Eq)]
struct Actual {
    visible: Vec<u8>,
    raw: Vec<Vec<u8>>,
    binding: MaterialBinding,
}
fn actual(s: &CanvasSession) -> (Actual, Book) {
    let mut st = s.shared.lock();
    st.flush();
    let id = st.doc.current();
    let extent = planes::Extent::new(st.doc.width(), st.doc.height()).unwrap();
    let (c, g) = (st.canvas.as_ref().unwrap(), st.gpu.as_ref().unwrap());
    let binding = owner_binding(c, id).unwrap().unwrap();
    let raw = read_full(c, g, id, &binding).unwrap().planes().to_vec();
    let book = read_book(id, extent, &binding, &raw).unwrap();
    (Actual { visible: c.read_layer(g, id).unwrap(), raw, binding }, book)
}

/// The same bound commit owner as actual settled Wet Material. Use a
/// real activated session and captured owner revision, then directly admit
/// one exact native raster dab to exercise full-turnover and empty-custody
/// boundaries. The public stylus builder's authored flow is intentionally
/// not substituted or described as a measured full-dose pen event.
fn controlled_commit(
    s: &CanvasSession,
    requested: Option<Arc<Palette>>,
    cure: CureSettings,
    settings: WetSettings,
) -> (WetReceipt, WetCohortReceipt) {
    assert!(s.set_bound_wet_material_settings(settings, requested, Some(cure)));
    let mut guard = s.shared.lock();
    let st = &mut *guard;
    st.wet_begin(PointerKind::Stylus, &[]);
    let p = st.wet_pending.take().unwrap();
    assert_eq!(p.settings, settings);
    assert!(!p.refused && !p.settings.continuous_contact);
    let extent = planes::Extent::new(st.doc.width(), st.doc.height()).unwrap();
    let tip = planes::Tip::new(8, &[255; 64]).unwrap();
    let d = path::ContactDab {
        dab: planes::Dab {
            center: [4.5, 4.5],
            radius: 0.5,
            roundness: 1.,
            angle: 0.,
            alpha: 1.,
            opacity: 1.,
            flip: [false; 2],
        },
        tip,
    };
    let rect = planes::dab_roi(extent, d.dab).unwrap().unwrap();
    let raster =
        planes::raster_contact(extent, rect, d.dab, d.tip, &vec![true; rect.pixels()], t::Motion::default()).unwrap();
    assert_eq!(raster.touch().iter().filter(|&&v| v > 0).count(), 1);
    assert_eq!(raster.touch().iter().copied().max(), Some(t::ONE));
    let dabs = [d];
    let bounds = path::bounds(extent, &dabs).unwrap().unwrap();
    let (c, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
    let (receipt, age) =
        commit_stroke(c, g, &st.doc, &mut st.wet_renderer, &p, extent, bounds, &dabs, 0).unwrap().unwrap();
    // This fixture verifies the actual returned native receipt rather than
    // publishing a reconstructed public pen receipt.
    (receipt, age.unwrap())
}

#[test]
#[ignore = "requires actual native GPU and spectral fixture"] // i18n: literal
fn actual_chronological_empty_refill_retains_retirement_and_correct_history_cause() {
    let gpu = gpu().expect("native chronological empty owner requires GPU"); // i18n: literal
    let [palette, foreign] = oil_render::spectral_fixture_pair();
    let dir = folder("bound-age-empty-refill");
    let s = new_canvas(&gpu, 16, 16);
    let extent = planes::Extent::new(16, 16).unwrap();
    let cure = CureSettings { depth: 0.5, initial_oxygen: 1., ..CureSettings::default() };
    let base = WetSettings {
        continuous_contact: false,
        stroke_load: 8000,
        binder_share: 512,
        viscosity: 0,
        mobility: t::ONE,
        drag: 0,
        leveling: 0,
        pickup: 0,
        deposit: t::ONE,
        ..WetSettings::default()
    };
    let units = [4000, 0, 0, 0, 4000];
    let (deposit, deposit_age) = controlled_commit(&s, Some(palette.clone()), cure, base);
    assert_eq!(deposit.source, units);
    assert_eq!((deposit.deposited, deposit.picked, deposit.returned), (8000, 0, 0));
    assert_eq!(deposit_age.clock, 0);
    let (seed, original) = actual(&s);
    assert_eq!(original.cohorts().len(), 1);
    let old = original.fragments()[0].cohort();
    assert_eq!(original.cohort(old).unwrap().workability_q16(), u16::MAX);
    assert_eq!(original.custody().total(), units.map(u64::from));

    // Same-tick genuine net export plus exactly the same fresh stock: all
    // read-back pixel bytes remain identical but the book is a true successor.
    let (r, a) = controlled_commit(&s, None, cure, WetSettings { pickup: t::ONE, ..base });
    let (same, same_book) = actual(&s);
    assert_eq!((r.picked, r.deposited, r.introduced, r.returned), (8000, 8000, 8000, 8000));
    assert_eq!(a.clock, 0);
    assert_eq!(
        a.returned_lots.as_slice(),
        &[age::stroke::ReturnedLot { cohort: Some(old), stock: Stock::new(units).unwrap() }]
    );
    assert_eq!(same.raw, seed.raw);
    assert_eq!(same.visible, seed.visible);
    assert_ne!(same.binding, seed.binding);
    assert_eq!(same_book.owner().revision(), original.owner().revision() + 1);
    assert_eq!(same_book.fragments(), original.fragments());
    assert_eq!(same_book.cohorts().len(), 1);
    assert_eq!(same_book.cohort(old).unwrap().retired_at(), None);
    assert_eq!(same_book.cohort(old).unwrap().exported(), units.map(u64::from));
    assert_eq!(same_book.cohort(old).unwrap().chemistry(), original.cohort(old).unwrap().chemistry());
    assert_eq!(s.undo().as_deref(), Some("Oil material edit"));
    assert_eq!(actual(&s).0, seed);
    assert_eq!(s.redo().as_deref(), Some("Oil material edit"));
    assert_eq!(actual(&s).0, same);
    assert_eq!(s.undo().as_deref(), Some("Oil material edit"));
    assert_eq!(actual(&s).0, seed);

    // Intentionally separate lift: actual globally empty raw/visible still
    // has the bound owner and retired export ledger. Reopening is important:
    // no fresh blank admission may replace this typed empty material.
    let (r, a) = controlled_commit(&s, None, cure, WetSettings { stroke_load: 0, deposit: 0, pickup: t::ONE, ..base });
    assert_eq!((r.introduced, r.deposited, r.picked, r.returned), (0, 0, 8000, 8000));
    assert_eq!(
        a.returned_lots.as_slice(),
        &[age::stroke::ReturnedLot { cohort: Some(old), stock: Stock::new(units).unwrap() }]
    );
    let (empty, empty_book) = actual(&s);
    assert!(empty.visible.iter().all(|&v| v == 0));
    assert_eq!(empty.raw, planes::empty_full(extent).to_vec());
    assert!(empty_book.fragments().is_empty());
    assert_eq!(empty_book.cohort(old).unwrap().retired_at(), Some(0));
    assert_eq!(empty_book.cohort(old).unwrap().exported(), units.map(u64::from));
    let retired = *empty_book.cohort(old).unwrap();
    assert_eq!(s.undo().as_deref(), Some("Oil material edit"));
    assert_eq!(actual(&s).0, seed);
    assert_eq!(s.redo().as_deref(), Some("Oil material edit"));
    assert_eq!(actual(&s).0, empty);
    let info = s.bound_wet_material_info().unwrap();
    assert!(info.aged);
    assert_eq!((info.clock, info.cohorts, info.fragments), (0, 1, 0));
    assert!(!s.set_wet_material_settings(Some(base)));
    assert!(!s.set_bound_wet_material_settings(base, Some(foreign), Some(cure)));
    assert!(!s.set_bound_wet_material_settings(base, None, None));
    assert_eq!(actual(&s).0, empty);
    assert!(s.save_if_idle(text(&dir)).unwrap());
    drop(s);
    let s = opened(&dir, &gpu);
    assert_eq!(actual(&s).0, empty);

    // Genuine explicit positive model time can be metadata-only even with
    // no surviving paint. It must be named as time, unlike the exchange.
    assert!(s.advance_bound_wet_material(Environment::default(), 1));
    let (time, timed_book) = actual(&s);
    assert_eq!(time.raw, empty.raw);
    assert_eq!(time.visible, empty.visible);
    assert_eq!(timed_book.clock(), 1);
    assert_eq!(timed_book.cohort(old), Some(&retired));
    assert_eq!(s.undo().as_deref(), Some("Oil material time"));
    assert_eq!(actual(&s).0, empty);
    assert_eq!(s.redo().as_deref(), Some("Oil material time"));
    assert_eq!(actual(&s).0, time);
    assert_eq!(s.undo().as_deref(), Some("Oil material time"));
    assert_eq!(actual(&s).0, empty);

    // Same model tick and exact chemistry after an earlier actual complete
    // withdrawal is a NEW ID, despite identical display/raw bytes.
    let (r, a) = controlled_commit(&s, None, cure, base);
    assert_eq!((r.picked, r.deposited, r.returned), (0, 8000, 0));
    assert_eq!(a.clock, 0);
    let (refilled, new_book) = actual(&s);
    assert_eq!(refilled.raw, seed.raw);
    assert_eq!(refilled.visible, seed.visible);
    assert_eq!(new_book.cohorts().len(), 2);
    let fresh = new_book.fragments()[0].cohort();
    assert_ne!(fresh, old);
    assert_eq!(new_book.cohort(old), Some(&retired));
    assert_eq!(new_book.cohort(fresh).unwrap().born(), 0);
    assert_eq!(new_book.cohort(fresh).unwrap().chemistry(), original.cohort(old).unwrap().chemistry());
    assert_eq!(new_book.cohort(fresh).unwrap().exported(), [0; t::CHANNELS]);
    assert_eq!(new_book.custody(), same_book.custody());
    assert_eq!(s.undo().as_deref(), Some("Oil material edit"));
    assert_eq!(actual(&s).0, empty);
    assert_eq!(s.redo().as_deref(), Some("Oil material edit"));
    assert_eq!(actual(&s).0, refilled);

    // With real retained material, the explicit time action changes raw
    // fixed quantities and still has its own semantic name.
    assert!(s.advance_bound_wet_material(Environment::default(), 8 * 72));
    let (cured, cured_book) = actual(&s);
    assert_ne!(cured.raw, refilled.raw);
    assert_eq!(cured_book.clock(), 8 * 72);
    assert_eq!(cured_book.cohort(old), Some(&retired));
    assert_eq!(cured_book.cohort(fresh).unwrap().chemistry().ticks(), 8 * 72);
    assert_eq!(cured_book.custody().total(), new_book.custody().total());
    assert_eq!(s.undo().as_deref(), Some("Oil material time"));
    assert_eq!(actual(&s).0, refilled);
    assert_eq!(s.redo().as_deref(), Some("Oil material time"));
    assert_eq!(actual(&s).0, cured);
    assert!(s.save_if_idle(text(&dir)).unwrap());
    drop(s);
    let s = opened(&dir, &gpu);
    assert_eq!(actual(&s).0, cured);
    assert_eq!(s.undo().as_deref(), Some("Oil material time"));
    assert_eq!(actual(&s).0, refilled);
    assert_eq!(s.redo().as_deref(), Some("Oil material time"));
    assert_eq!(actual(&s).0, cured);
    drop(s);
    assert_eq!(gpu.errors(), 0);
    std::fs::remove_dir_all(&dir).unwrap();
}
