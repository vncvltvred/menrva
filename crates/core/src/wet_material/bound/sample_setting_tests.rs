//! Exact global bound-setting work cap is for a genuinely changed owner,
//! never a reason to reject a fully validated no-op. The final cell follows
//! the 8193rd distinct spectrum to catch premature cap/no-op decisions.
use super::*;
use crate::history_size_tests::{gpu, new_canvas};
use crate::oil_transport::Cell;

const CAP_MESSAGE: &str = "More than 8192 exact spectra in the entire bound setting projection.";
fn fixture(unique: usize, late_change: bool) -> (planes::Extent, Vec<Cell>, planes::Region) {
    assert!(unique == 8192 || unique == 8193);
    let extent = planes::Extent::new(96, 96).unwrap();
    let rect = planes::Rect::new(extent, 0, 0, 96, 96).unwrap();
    let cells = (0..extent.pixels())
        .map(|i| {
            // First 'unique' cells cover every distinct value. Make the final
            // cell 1024 in both cases: already represented earlier, so changing
            // its phase neither adds nor removes a combined optical key.
            let n = if i + 1 == extent.pixels() { 1024 } else { 2 + (i % unique) as u32 };
            let stock = Stock::new([n, 0, 0, 0, 0]).unwrap();
            if late_change && i + 1 == extent.pixels() {
                Cell::new(stock, Stock::EMPTY).unwrap()
            } else {
                Cell::new(Stock::EMPTY, stock).unwrap()
            }
        })
        .collect::<Vec<_>>();
    let keys = cells
        .iter()
        .map(|c| spectral::combined_stock(c.mobile().units(), c.fixed().units()).unwrap())
        .collect::<HashSet<_>>();
    assert_eq!(keys.len(), unique);
    let raw = planes::Region::of_film(rect, &Film::from_cells(96, 96, cells.clone()).unwrap()).unwrap();
    (extent, cells, raw)
}

#[test]
fn bound_setting_8192_8193_noop_gain_and_late_raw_validation_preflight() {
    for unique in [8192, 8193] {
        let (e, c, raw) = fixture(unique, false);
        let before = raw.planes().clone();
        assert_eq!(sample_setting_preflight(e, raw.planes(), 32768).unwrap(), 0);
        assert_eq!(sample_setting_preflight(e, raw.planes(), u16::MAX).unwrap(), 0);
        let stream = planes::full_cells(e, raw.planes()).unwrap().collect::<Result<Vec<_>, _>>().unwrap();
        assert_eq!(stream, c, "same complete actual raw-cell decoder, no tile substitution");
        assert_eq!(raw.planes(), &before);
        let (e, _, changed) = fixture(unique, true);
        assert_eq!(
            sample_setting_preflight(e, changed.planes(), 0).unwrap(),
            0,
            "mobile stock may already meet a zero target"
        );
        if unique == 8192 {
            assert_eq!(sample_setting_preflight(e, changed.planes(), 32768).unwrap(), 512);
        } else {
            assert_eq!(sample_setting_preflight(e, changed.planes(), 32768).unwrap_err(), CAP_MESSAGE);
        }
        // Invalid opaque alpha or reserved final cell after overflow must
        // never be hidden by the no-op nor disguised as a projection limit.
        for malformed in [2usize, 3] {
            for raw in [raw.planes(), changed.planes()] {
                let mut bad = (*raw).clone();
                let at = (e.pixels() - 1) * 4 + malformed;
                bad[planes::PLANES - 1][at] = if malformed == 2 { 1 } else { 0 };
                let reason = sample_setting_preflight(e, &bad, 32768).unwrap_err();
                assert!(reason.contains("material source refused"), "{reason}");
            }
        }
        let mut short = before.clone();
        short[planes::PLANES - 1].pop();
        assert!(sample_setting_preflight(e, &short, 0).unwrap_err().contains("material source refused"));
    }
}

fn actual_seed(s: &CanvasSession, extent: planes::Extent, cells: &[Cell], palette: &Arc<Palette>, book: Option<&Book>) {
    let (w, h) = extent.size();
    let whole = planes::Rect::new(extent, 0, 0, w, h).unwrap();
    let raw =
        planes::Region::of_film(whole, &Film::from_cells(w as usize, h as usize, cells.to_vec()).unwrap()).unwrap();
    let mut renderer = Renderer::for_palette(palette.clone());
    let mut visible = vec![0u8; extent.plane_bytes()];
    // A legitimately complex native owner can accumulate >8192 distinct
    // spectra across separate admitted operations. Seed the fixture from
    // two real local exact spectral projections, each under the optically
    // unchanged cap. The requested full-layer setting is still ONE
    // operation and may not split its own budget this way.
    for y in (0..h).step_by(48) {
        let r = renderer
            .region(
                [w as usize, h as usize],
                oil_render::Rect { x: 0, y: y as usize, w: w as usize, h: (h - y).min(48) as usize },
                |x, y| cells.get(y * w as usize + x).copied(),
            )
            .unwrap();
        assert!(r.work.full_spectral && r.work.unique_spectra <= spectral::MAX_UNIQUE_SPECTRA as u32);
        for row in 0..r.rect.h {
            let at = ((r.rect.y + row) * w as usize + r.rect.x) * 4;
            visible[at..at + r.rect.w * 4].copy_from_slice(&r.rgba[row * r.rect.w * 4..(row + 1) * r.rect.w * 4]);
        }
    }
    let binding = MaterialBinding::new(
        1,
        BlobRef::from_body(BlobKind::Palette, palette.wire_arc()).unwrap(),
        book.map(|b| BlobRef::from_body(BlobKind::Cohorts, b.encode().into()).unwrap()),
    )
    .unwrap();
    let mut guard = s.shared.lock();
    let st = &mut *guard;
    st.flush();
    let id = st.doc.current();
    let (c, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
    assert!(
        c.commit_bound_oil_material_region(
            g,
            &st.doc,
            id,
            c.id(),
            c.layer_version(id),
            IRect::from_size(w, h),
            &visible,
            raw.planes(),
            binding
        )
        .unwrap()
    );
}
#[derive(Debug, PartialEq)]
struct Snapshot {
    rgba: Vec<u8>,
    raw: Vec<Vec<u8>>,
    binding: MaterialBinding,
    document: Document,
    version: u64,
    history: (usize, usize, u64),
    revision: u64,
}
fn actual(s: &CanvasSession) -> Snapshot {
    let mut guard = s.shared.lock();
    let st = &mut *guard;
    st.flush();
    let id = st.doc.current();
    let (c, g) = (st.canvas.as_ref().unwrap(), st.gpu.as_ref().unwrap());
    let store = c.store(id).unwrap();
    Snapshot {
        rgba: c.read_layer(g, id).unwrap(),
        raw: store.planes.iter().map(|p| c.read_layer(g, *p).unwrap()).collect(),
        binding: store.material.clone().unwrap(),
        document: st.doc.clone(),
        version: c.layer_version(id),
        history: c.history_at(),
        revision: st.revision,
    }
}

#[test]
#[ignore = "requires actual native GPU and original CIE fixture"]
fn actual_bound_setting_8192_8193_fixed_noop_and_late_gain_enforce_single_cap() {
    let g = gpu().expect("actual native bound setting no-op requires GPU");
    let [palette, foreign] = oil_render::spectral_fixture_pair();
    for unique in [8192, 8193] {
        for late in [false, true] {
            let s = new_canvas(&g, 96, 96);
            let (e, c, source) = fixture(unique, late);
            actual_seed(&s, e, &c, &palette, None);
            let before = actual(&s);
            assert_eq!(before.raw.as_slice(), source.planes().as_slice());
            assert!(s.wet_material_receipt().is_none());
            if unique == 8193 && !late {
                // A current exact descriptor is not interchangeable with a
                // different otherwise valid palette projector, even on a
                // would-be no-op. Direct native commit performs this check.
                let mut guard = s.shared.lock();
                let st = &mut *guard;
                let id = st.doc.current();
                let (c, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
                let mut mismatched = Renderer::for_palette(foreign.clone());
                let result = commit_sample_setting(c, g, &st.doc, id, &mut mismatched, &before.binding, e, 32768);
                assert!(matches!(result,Err(msg) if msg.contains("palette renderer mismatch")));
            }
            // Even a partly mobile owner over cap admits a genuinely no-op
            // target zero, without history, pixels, or a new material receipt.
            assert!(s.apply_wet_setting_target(0));
            assert_eq!(actual(&s), before);
            assert!(s.wet_material_receipt().is_none());
            let result = s.apply_wet_setting_target(32768);
            let (notice, error) = s.take_wet_material_notice().unwrap();
            if !late {
                assert!(result && !error);
                assert!(notice.contains("already meets"));
                assert_eq!(actual(&s), before);
                assert!(s.wet_material_receipt().is_none());
                assert!(s.apply_wet_setting_target(u16::MAX));
                assert_eq!(actual(&s), before);
            } else if unique == 8193 {
                assert!(!result && error);
                assert_eq!(notice, CAP_MESSAGE);
                assert_eq!(actual(&s), before);
                assert!(s.wet_material_receipt().is_none());
            } else {
                assert!(result && !error);
                let receipt = s.wet_material_receipt().unwrap();
                assert_eq!(receipt.fixed, 512);
                let after = actual(&s);
                let mut expected = c;
                *expected.last_mut().unwrap() =
                    Cell::new(Stock::new([512, 0, 0, 0, 0]).unwrap(), Stock::new([512, 0, 0, 0, 0]).unwrap()).unwrap();
                let r = planes::Rect::new(e, 0, 0, 96, 96).unwrap();
                let expected = planes::Region::of_film(r, &Film::from_cells(96, 96, expected).unwrap()).unwrap();
                assert_eq!(after.raw.as_slice(), expected.planes().as_slice());
                assert_eq!(after.binding.revision(), before.binding.revision() + 1);
                assert_eq!(after.history.0, before.history.0 + 1);
                assert_eq!(after.binding.palette(), before.binding.palette());
                assert!(after.binding.cohorts().is_none());
                assert!(s.undo().is_some());
                let undone = actual(&s);
                assert_eq!((&undone.rgba, &undone.raw, &undone.binding), (&before.rgba, &before.raw, &before.binding));
                assert!(s.redo().is_some());
                let redone = actual(&s);
                assert_eq!((&redone.rgba, &redone.raw, &redone.binding), (&after.rgba, &after.raw, &after.binding));
                // Repeated identical target idempotent; no new receipt/step.
                let previous = s.wet_material_receipt();
                assert!(s.apply_wet_setting_target(32768));
                assert_eq!(actual(&s), redone);
                assert_eq!(s.wet_material_receipt(), previous);
            }
            assert_eq!(g.errors(), 0);
        }
    }
}

#[test]
#[ignore = "requires actual native GPU and original CIE fixture"]
fn actual_age_book_refuses_sample_setting_even_when_gain_is_zero() {
    let g = gpu().expect("actual native age book no-op refusal requires GPU");
    let [palette, _] = oil_render::spectral_fixture_pair();
    let s = new_canvas(&g, 8, 8);
    let id = s.shared.lock().doc.current();
    let e = planes::Extent::new(8, 8).unwrap();
    let mut book = Book::empty(planes::Owner::new(id.0, 0, e, planes::PALETTE_LAYOUT).unwrap()).unwrap();
    let mut supply =
        book.fresh_supply(Stock::new([16, 0, 0, 0, 16]).unwrap(), Formulation::default(), 1., 1., 0.5).unwrap();
    book.deposit(book.owner(), &mut supply, 7, true, 32).unwrap();
    let cells = (0..64).map(|i| book.cell(i).unwrap()).collect::<Vec<_>>();
    actual_seed(&s, e, &cells, &palette, Some(&book));
    let before = actual(&s);
    assert!(!s.apply_wet_setting_target(0));
    let (msg, error) = s.take_wet_material_notice().unwrap();
    assert!(error && msg.contains("age-tracked material"), "{msg}");
    assert_eq!(actual(&s), before);
    assert_eq!(g.errors(), 0);
}
