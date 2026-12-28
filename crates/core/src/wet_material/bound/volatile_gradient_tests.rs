//! The explicit native option reads actual existing chronological profiles.
//! Controlled typed material seed, then real pressure/brush input on the GPU.
//! No hardware pressure or physical solvent calibration is asserted.
use super::*;
use crate::history_size_tests::{gpu, new_canvas};

fn seed_band(book: &mut Book, x: u32, pigment: usize, formulation: Formulation) {
    let rect = planes::Rect::new(book.owner().extent(), x, 24, 8, 16).unwrap();
    let n = rect.pixels() as u32;
    let mut channels = [0; t::CHANNELS];
    channels[pigment] = 4096 * n;
    channels[t::BINDER] = 4096 * n;
    let stock = t::Stock::new(channels).unwrap();
    let mut supply = book.fresh_supply(stock, formulation, 0.5, 0., 0.5).unwrap();
    let allowed = vec![true; rect.pixels()];
    let touch = vec![t::ONE; rect.pixels()];
    let pulse = age::stroke::Pulse { rect, writable: &allowed, touch: &touch };
    let staged = age::stroke::stage(
        book,
        book.owner(),
        Some(&supply),
        stock.volume(),
        &[pulse],
        Rates { deposit: t::ONE, ..Rates::default() },
    )
    .unwrap()
    .unwrap();
    let receipt = staged.commit_state(book, Some(&mut supply)).unwrap();
    assert_eq!(receipt.deposited, u64::from(stock.volume()));
    assert_eq!(receipt.returned_fresh, [0; t::CHANNELS]);
}

fn publish(s: &CanvasSession, palette: &Arc<Palette>, book: &Book) {
    let extent = book.owner().extent();
    let (w, h) = extent.size();
    let rect = planes::Rect::new(extent, 0, 0, w, h).unwrap();
    let raw = book.projection(rect).unwrap();
    let projected = Renderer::for_palette(palette.clone())
        .region([w as usize, h as usize], oil_render::Rect { x: 0, y: 0, w: w as usize, h: h as usize }, |x, y| {
            book.cell((y * w as usize + x) as u32).ok()
        })
        .unwrap();
    assert_eq!(
        (projected.rect.x, projected.rect.y, projected.rect.w, projected.rect.h),
        (0, 0, w as usize, h as usize)
    );
    assert!(projected.work.full_spectral);
    let mut st = s.shared.lock();
    let st = &mut *st;
    st.flush();
    let id = st.doc.current();
    let (c, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
    let prior = owner_binding(c, id).unwrap();
    let binding = make_binding(id, palette, prior.as_ref(), Some(book)).unwrap();
    assert!(
        c.commit_bound_oil_material_region(
            g,
            &st.doc,
            id,
            c.id(),
            c.layer_version(id),
            IRect::from_size(w, h),
            &projected.rgba,
            raw.planes(),
            binding
        )
        .unwrap()
    );
}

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
    let (c, g) = (st.canvas.as_ref().unwrap(), st.gpu.as_ref().unwrap());
    let binding = owner_binding(c, id).unwrap().unwrap();
    let raw = read_full(c, g, id, &binding).unwrap().planes().to_vec();
    let book = read_book(id, planes::Extent::new(st.doc.width(), st.doc.height()).unwrap(), &binding, &raw).unwrap();
    (Actual { visible: c.read_layer(g, id).unwrap(), raw, binding }, book)
}

#[test]
#[ignore = "requires actual native GPU and spectral fixture"] // i18n: literal
fn actual_native_chronological_surface_gradient_moves_only_admitted_old_mobile_lots() {
    let g = gpu().expect("actual native volatile gradient requires GPU"); // i18n: literal
    let s = new_canvas(&g, 64, 64);
    let [palette, _] = oil_render::spectral_fixture_pair();
    let cure = CureSettings {
        formulation: Formulation { medium: chemistry::Medium::VolatileBearing, ..Formulation::default() },
        depth: 0.5,
        initial_oxygen: 0.,
        conditioning: 0.5,
    };
    let base = WetSettings {
        continuous_contact: true,
        stroke_load: 0,
        mobility: t::ONE,
        viscosity: 0,
        drag: 0,
        leveling: 0,
        pickup: 0,
        deposit: 0,
        ..WetSettings::default()
    };
    let selected = WetSettings { volatile_gradient_drag: -1024, ..base };
    assert!(!s.set_wet_material_settings(Some(selected)));
    assert!(!s.set_bound_wet_material_settings(selected, Some(palette.clone()), None));
    assert!(s.wet_material_settings().is_none());
    assert!(!s.set_bound_wet_material_settings(
        WetSettings { volatile_gradient_drag: -1025, ..base },
        Some(palette.clone()),
        Some(cure)
    ));
    assert!(s.set_bound_wet_material_settings(base, Some(palette.clone()), Some(cure)));
    let id = s.shared.lock().doc.current();
    let extent = planes::Extent::new(64, 64).unwrap();
    let mut book = Book::empty(planes::Owner::new(id.0, 0, extent, planes::PALETTE_LAYOUT).unwrap()).unwrap();
    // Two exact uniform neighboring bands, each native material
    // transaction owns a real successor; no fake raw/age mismatch.
    seed_band(&mut book, 24, 0, cure.formulation);
    publish(&s, &palette, &book);
    let env = Environment::new_independent(20., 0.5, 0., 0., 1., 0.).unwrap();
    assert!(s.advance_bound_wet_material(env, 72));
    let (_, mut book) = actual(&s);
    seed_band(&mut book, 32, 1, cure.formulation);
    publish(&s, &palette, &book);
    let (before, original) = actual(&s);
    assert_eq!(original.cohorts().len(), 2);
    assert!(
        original.cohorts()[0].chemistry().cells()[0].volatile < original.cohorts()[1].chemistry().cells()[0].volatile
    );
    assert_eq!(original.cohorts()[0].chemistry().summary().average_network, 0.);
    let stock = original.custody();
    let original_bytes = original.encode();
    s.set_brush_size(0.35);
    s.set_brush_opacity(0.9);
    let tap = |time_ms| {
        let pen = PenSample { x: 32., y: 32., pressure: 1., tilt: 0., orientation: 0., roll: 0., time_ms };
        s.stroke_begin(PointerKind::Stylus, vec![pen]);
        s.stroke_predict(vec![PenSample { x: 63., y: 63., time_ms: time_ms + 5., ..pen }]);
        s.stroke_end(Vec::new());
    };
    let history = s.shared.lock().canvas.as_ref().unwrap().history_at();
    tap(100.);
    assert_eq!(actual(&s).0, before);
    assert_eq!(s.shared.lock().canvas.as_ref().unwrap().history_at(), history);
    for (sign, time_ms) in [(-1024, 200.), (1024, 300.)] {
        assert!(s.set_bound_wet_material_settings(
            WetSettings { volatile_gradient_drag: sign, ..base },
            None,
            Some(cure)
        ));
        tap(time_ms);
        let (after, read) = actual(&s);
        let wet = s.wet_material_receipt().unwrap();
        let age = s.wet_cohort_receipt().unwrap();
        let flow = age.flow.unwrap();
        assert!(wet.moved > 0 && wet.moved == flow.moved);
        assert_eq!((wet.introduced, wet.picked, wet.deposited, wet.returned, wet.fixed), (0, 0, 0, 0, 0));
        assert_eq!(flow.signed[1], 0);
        assert_eq!(flow.signed[0].signum(), i64::from(sign.signum()));
        assert_eq!(read.clock(), original.clock());
        assert_eq!(read.cohorts(), original.cohorts());
        assert_eq!(read.custody(), stock);
        assert_ne!(after.raw, before.raw);
        assert_ne!(after.visible, before.visible);
        assert_eq!(read.owner().revision(), original.owner().revision() + 1);
        assert!(s.undo().is_some());
        let (undone, old) = actual(&s);
        assert_eq!(undone, before);
        assert_eq!(old.encode(), original_bytes);
        assert!(s.redo().is_some());
        assert_eq!(actual(&s).0, after);
        assert!(s.undo().is_some());
        assert_eq!(actual(&s).0, before);
    }
    assert_eq!(g.errors(), 0);
}
