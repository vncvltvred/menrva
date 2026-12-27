//! A native contactless dab is not an explicit time event. The freely
//! selected passive-leveling kernel remains available to non-pen callers.
//! These fixtures demonstrate the distinction using the actual raster and
//! native pen path, not a disconnected pressure boolean or synthetic move.
use super::*;
use crate::oil_native_path::cohort_path::{cohort_stroke, cohort_stroke_with_paper};
use crate::oil_native_path::paper::PaperContact;
use crate::{
    oil_curing::{Environment, Formulation},
    oil_curing_cohorts::Layer,
    oil_transport::{Motion, ONE, Stock},
    oil_transport_planes::Owner,
};
use menrva_gpu::CanvasPaper;

#[test]
fn native_adapters_skip_fully_inhibited_contact_but_keep_partial_footprint_leveling() {
    let extent = Extent::new(32, 32).unwrap();
    let mut book = Layer::empty(Owner::new(71, 0, extent, planes::PALETTE_LAYOUT).unwrap()).unwrap();
    let central = book.index(17, 15).unwrap();
    let mut old =
        book.fresh_supply(Stock::new([4000, 0, 0, 0, 4000]).unwrap(), Formulation::default(), 0.5, 1., 0.5).unwrap();
    book.deposit(book.owner(), &mut old, central, true, 8000).unwrap();
    book.advance(book.owner(), Environment::default(), 8 * 24).unwrap();
    let mut new =
        book.fresh_supply(Stock::new([0, 4000, 0, 0, 4000]).unwrap(), Formulation::default(), 2., 1., 0.5).unwrap();
    book.deposit(book.owner(), &mut new, central, true, 8000).unwrap();
    assert!(book.cell(central).unwrap().mobile().volume() > 0);
    assert!(book.cell(central).unwrap().fixed().volume() > 0);
    let full = [255u8; 64];
    let empty = [0u8; 64];
    let half: [u8; 64] = std::array::from_fn(|i| if i % 8 < 4 { 255u8 } else { 0 });
    let make = |tip, opacity| ContactDab {
        dab: Dab { center: [15.5, 15.5], radius: 3., roundness: 1., angle: 0., alpha: 1., opacity, flip: [false; 2] },
        tip,
    };
    let positive = make(Tip::new(8, &full).unwrap(), 1.);
    let tiny = make(Tip::new(8, &full).unwrap(), 0.0001);
    let transparent = make(Tip::new(8, &empty).unwrap(), 1.);
    let partial = make(Tip::new(8, &half).unwrap(), 1.);
    let paper = PaperContact::new(&CanvasPaper {
        tile: vec![0; 256 * 256],
        scale: 1.,
        strength: 1.,
        tooth: 1.,
        depth: 0.,
        colour: None,
    })
    .unwrap();
    let b = bounds(extent, &[positive]).unwrap().unwrap();
    let raw = book.projection(b.captured).unwrap();
    let before = book.encode();
    let brush = BrushLoad::empty(65535).unwrap();
    let rates = Rates { leveling: ONE, ..Rates::default() };
    let mut renderer = Renderer::default();
    assert!(bounds(extent, &[make(Tip::new(8, &full).unwrap(), 0.)]).unwrap().is_none());
    for (d, gate) in [(tiny, None), (transparent, None), (positive, Some(&paper))] {
        let r = planes::dab_roi(extent, d.dab).unwrap().unwrap();
        assert_eq!(bounds(extent, &[d]).unwrap(), Some(b), "bounded ROI is still charged");
        let mut actual =
            planes::raster_contact(extent, r, d.dab, d.tip, &vec![true; r.pixels()], Motion::default()).unwrap();
        if let Some(g) = gate {
            g.apply_for_tip(r, &mut actual, d.tip).unwrap();
        }
        assert!(!actual.has_effective_touch());
        assert!(actual.writable().iter().all(|&v| v));
        // A free-standing passive leveling model genuinely would move old
        // material even without brush touch. Do not remove that feature.
        let mut field = book.projection(r).unwrap().film().unwrap();
        let mut load = brush;
        let passive = field.step(&mut load, actual.contact(), rates).unwrap();
        assert!(passive.moved > 0, "counterfactual unsolicited native pulse");
        assert!(stroke_with_paper(extent, b, raw.clone(), &[d], brush, rates, &mut renderer, gate).unwrap().is_none());
        assert!(
            cohort_stroke_with_paper(
                extent,
                b,
                &raw,
                &book,
                book.owner(),
                None,
                65535,
                &[d],
                rates,
                &mut renderer,
                gate
            )
            .unwrap()
            .is_none()
        );
        assert_eq!(book.encode(), before);
    }
    assert!(
        matches!(
            stroke(extent, b, raw.clone(), &[tiny], brush, Rates { leveling: ONE + 1, ..rates }, &mut renderer),
            Err(Error::Transport)
        ),
        "an inhibited actual ROI does not launder invalid rates"
    );

    // Partial footprint remains a real local event, even with a zero-touch
    // mobile donor inside the original one-cell writable face boundary.
    let r = planes::dab_roi(extent, partial.dab).unwrap().unwrap();
    let actual =
        planes::raster_contact(extent, r, partial.dab, partial.tip, &vec![true; r.pixels()], Motion::default())
            .unwrap();
    let (x, y, w, _) = r.xywh();
    assert!(actual.has_effective_touch());
    assert_eq!(actual.touch()[((15 - y) * w + 17 - x) as usize], 0);
    let a = stroke(extent, b, raw.clone(), &[partial], brush, rates, &mut renderer).unwrap().unwrap();
    let skipped =
        stroke(extent, b, raw.clone(), &[tiny, partial, transparent], brush, rates, &mut renderer).unwrap().unwrap();
    assert!(a.report.moved > 0);
    assert_eq!(a.report, skipped.report);
    assert_eq!(a.raw, skipped.raw);
    assert_eq!(a.visible, skipped.visible);
    assert_eq!(a.load_after, brush);
    assert_eq!(
        a.raw.custody().with_brush(a.load_after),
        book.projection(a.raw.rect()).unwrap().custody().with_brush(brush)
    );
    let a = cohort_stroke(extent, b, &raw, &book, book.owner(), None, 65535, &[partial], rates, &mut renderer)
        .unwrap()
        .unwrap();
    let skipped = cohort_stroke(
        extent,
        b,
        &raw,
        &book,
        book.owner(),
        None,
        65535,
        &[tiny, partial, transparent],
        rates,
        &mut renderer,
    )
    .unwrap()
    .unwrap();
    assert!(a.flow.as_ref().unwrap().moved > 0);
    assert_eq!(a.flow, skipped.flow);
    assert_eq!(a.raw, skipped.raw);
    assert_eq!(a.visible, skipped.visible);
    assert_eq!(a.prepared.receipt(), skipped.prepared.receipt());
    assert_eq!(a.prepared.receipt().pulses, 1);
    assert_eq!(a.prepared.after().encode(), skipped.prepared.after().encode());
    assert_eq!(a.prepared.after().custody(), book.custody());
    assert_eq!(a.prepared.after().cohorts(), book.cohorts());
    assert_eq!(a.prepared.after().cell(central).unwrap().fixed(), book.cell(central).unwrap().fixed());
    assert!(
        a.prepared.after().cell(central).unwrap().mobile().volume() < book.cell(central).unwrap().mobile().volume()
    );
    assert_eq!(book.encode(), before);
}

fn native_fixture(
    palette: Option<std::sync::Arc<crate::spectral_palette::Palette>>,
    cure: Option<crate::wet_material::CureSettings>,
) {
    use crate::{
        CanvasSession, PenSample, PointerKind,
        history_size_tests::{gpu, new_canvas},
        wet_material::WetSettings,
    };
    let g = gpu().expect("actual native zero-contact gate requires GPU");
    let s = new_canvas(&g, 96, 96);
    s.set_brush_size(0.19);
    s.set_brush_opacity(0.8);
    let base = WetSettings {
        continuous_contact: true,
        drag: 0,
        leveling: 0,
        pickup: 0,
        deposit: ONE,
        viscosity: 0,
        ..WetSettings::default()
    };
    let activate = |settings| {
        if let Some(p) = &palette {
            s.set_bound_wet_material_settings(settings, Some(p.clone()), cure)
        } else {
            s.set_wet_material_settings(Some(settings))
        }
    };
    let pen = |time: f64| {
        let sample = |i: u32| PenSample {
            x: 25. + 34. * i as f32 / 12.,
            y: 40.,
            pressure: 0.85,
            tilt: 0.4,
            orientation: 0.6,
            roll: 0.,
            time_ms: time + 4. * f64::from(i),
        };
        s.stroke_begin(PointerKind::Stylus, vec![sample(0)]);
        s.stroke_add((1..12).map(sample).collect());
        s.stroke_end(vec![sample(12)]);
    };
    let actual = |s: &CanvasSession| {
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        st.flush();
        let id = st.doc.current();
        let c = st.canvas.as_ref().unwrap();
        let g = st.gpu.as_ref().unwrap();
        let store = c.store(id).unwrap().clone();
        let visible = c.read_layer(g, id).unwrap();
        let raw = store.planes.iter().map(|p| c.read_layer(g, *p).unwrap()).collect::<Vec<_>>();
        (visible, raw, store, st.doc.clone(), c.history_at(), st.revision, c.layer_version(id))
    };
    assert!(activate(base));
    pen(100.);
    assert!(s.wet_material_receipt().unwrap().deposited > 0);
    let before = actual(&s);
    let receipt = s.wet_material_receipt();
    let age_receipt = s.wet_cohort_receipt();
    let extent = Extent::new(96, 96).unwrap();
    let stock = planes::validate_full(extent, &before.1).unwrap();
    assert!(stock.mobile.iter().sum::<u64>() > 0);
    assert!(activate(WetSettings { stroke_load: 0, deposit: 0, pickup: 0, leveling: ONE, ..base }));
    for (at, opacity) in [(200., 0.), (300., 0.0001)] {
        s.set_brush_opacity(opacity);
        pen(at);
        assert_eq!(actual(&s), before, "no actual contact, no native undo or carrier change");
        assert_eq!(s.wet_material_receipt(), receipt);
        assert_eq!(s.wet_cohort_receipt(), age_receipt);
    }
    // Same real pen and pre-existing film, but positive opacity. This is
    // the decisive control: the old material could really have redistributed.
    s.set_brush_opacity(0.8);
    pen(400.);
    let after = actual(&s);
    let r = s.wet_material_receipt().unwrap();
    assert!(r.moved > 0);
    assert_ne!(after.1, before.1);
    assert_eq!((r.introduced, r.returned, r.picked, r.deposited, r.fixed), (0, 0, 0, 0, 0));
    assert_eq!(planes::validate_full(extent, &after.1).unwrap(), stock);
    assert_eq!(after.4.0, before.4.0 + 1);
    if cure.is_some() {
        let decode = |store: &menrva_gpu::LayerStore| {
            Layer::decode(store.material.as_ref().unwrap().cohorts().unwrap().bytes().unwrap()).unwrap()
        };
        let old = decode(&before.2);
        let new = decode(&after.2);
        assert_eq!(old.clock(), new.clock());
        assert_eq!(old.cohorts(), new.cohorts());
        assert_eq!(old.custody(), new.custody());
        assert_eq!(new.owner().revision(), old.owner().revision() + 1);
    }
    // Versions monotonically change with history; compare all actual carrier
    // bytes and descriptors, not a false requirement to rewind GPU counters.
    assert!(s.undo().is_some());
    let undone = actual(&s);
    assert_eq!((&undone.0, &undone.1, &undone.2), (&before.0, &before.1, &before.2));
    assert!(s.redo().is_some());
    let redone = actual(&s);
    assert_eq!((&redone.0, &redone.1, &redone.2), (&after.0, &after.1, &after.2));
    assert_eq!(g.errors(), 0);
}
#[test]
fn actual_legacy_wet_subquantum_opacity_cannot_level_existing_material() {
    native_fixture(None, None);
}
#[test]
#[ignore = "requires native GPU and original CIE fixture"]
fn actual_spectral_and_aged_wet_subquantum_opacity_cannot_level_existing_material() {
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    native_fixture(Some(palette.clone()), None);
    native_fixture(Some(palette), Some(crate::wet_material::CureSettings::default()));
}
