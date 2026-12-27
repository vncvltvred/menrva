//! Spatial curing quantization is independent of chemistry: exact global
//! network targets, no previously fixed quantum moved, deterministic
//! midpoint deadlines and save/reopen invariant partitioned advancement.
use super::*;
use crate::oil_transport::{ONE, Rates};

fn compare_small_oracle(totals: &[u16], fixed: &[u16], need: u64) {
    assert_eq!(totals.len(), fixed.len());
    let width = totals.len() as u32;
    let mut fragments = totals
        .iter()
        .zip(fixed)
        .enumerate()
        .map(|(i, (&n, &f))| {
            assert!(n >= f);
            let mut mobile = [0; CHANNELS];
            let mut old = [0; CHANNELS];
            mobile[BINDER] = n - f;
            old[BINDER] = f;
            Fragment { cell: i as u32, cohort: CohortId(1), mobile, fixed: old }
        })
        .collect::<Vec<_>>();
    let ids = (0..fragments.len()).collect::<Vec<_>>();
    // Independent small enumerated rational oracle. Production never
    // enumerates paint quanta; near-capacity cases below have few due units.
    let mut available = Vec::new();
    for (i, (&n, &f)) in totals.iter().zip(fixed).enumerate() {
        for k in u32::from(f) + 1..=u32::from(n) {
            available.push((2 * u64::from(k) - 1, u64::from(n), i));
        }
    }
    available.sort_by(|&(a, b, i), &(c, d, j)| (a * d).cmp(&(c * b)).then_with(|| i.cmp(&j)));
    let mut expect = vec![0u16; fixed.len()];
    for &(_, _, i) in available.iter().take(need as usize) {
        expect[i] += 1;
    }
    let mut dirty = None;
    apportion_fixed(&mut fragments, &ids, BINDER, need, available.len() as u64, width, &mut dirty).unwrap();
    let got = fragments.iter().zip(fixed).map(|(p, &f)| p.fixed[BINDER] - f).collect::<Vec<_>>();
    assert_eq!(got, expect);
    assert_eq!(got.iter().map(|&n| u64::from(n)).sum::<u64>(), need);
    for ((p, &n), &prior) in fragments.iter().zip(totals).zip(fixed) {
        assert_eq!(u32::from(p.mobile[BINDER]) + u32::from(p.fixed[BINDER]), u32::from(n));
        assert!(p.fixed[BINDER] >= prior);
    }
    assert_eq!(dirty.is_some(), need != 0);
}

#[test]
fn midpoint_deadlines_match_exact_rational_oracle_and_respect_prior_fixed_capacity() {
    // All three-cell totals 0..4 and every valid existing fixed lower
    // bound, including already exhausted cells and unequal distributions.
    for a in 0u16..=4 {
        for b in 0u16..=4 {
            for c in 0u16..=4 {
                for x in 0..=a {
                    for y in 0..=b {
                        for z in 0..=c {
                            let room = u64::from(a - x + b - y + c - z);
                            for need in 0..=room {
                                compare_small_oracle(&[a, b, c], &[x, y, z], need);
                            }
                        }
                    }
                }
            }
        }
    }
    // Large, almost-equal rational denominators approach the minimum
    // separation of deadline keys; no float tie or over-capacity gain.
    for need in 0..=12 {
        compare_small_oracle(&[65535, 65534, 65533], &[65531, 65530, 65529], need);
    }
    // A previously overrepresented fully fixed cell must stay untouched.
    for need in 0..=7 {
        compare_small_oracle(&[8, 3, 4], &[8, 0, 0], need);
    }
}

fn uniform(owner: Owner, rect: Rect) -> Layer {
    let book = Layer::empty(owner).unwrap();
    let n = rect.pixels() as u32;
    let supply =
        book.fresh_supply(Stock::new([8 * n, 0, 0, 0, 8 * n]).unwrap(), Formulation::default(), 1., 1., 0.5).unwrap();
    let allowed = vec![true; rect.pixels()];
    let touch = vec![ONE; rect.pixels()];
    let p = stroke::Pulse { rect, writable: &allowed, touch: &touch };
    let prepared = stroke::stage(
        &book,
        book.owner(),
        Some(&supply),
        supply.stock().volume(),
        &[p],
        Rates { deposit: ONE, ..Rates::default() },
    )
    .unwrap()
    .unwrap();
    prepared.after().clone()
}
fn assert_uniform_prefix(book: &Layer, rect: Rect, k: u16) {
    let (x, y, w, h) = rect.xywh();
    assert_eq!(w * h, 8);
    let width = book.owner().extent().size().0;
    for i in 0..8u32 {
        let c = book.cell((y + i / w) * width + x + i % w).unwrap();
        let fixed = if i < u32::from(k) { 1 } else { 0 };
        assert_eq!(c.fixed().units(), [fixed, 0, 0, 0, fixed], "cell {i} after {k} fixed quanta");
        assert_eq!(c.height(), 16);
    }
}

#[test]
fn uniform_eight_cell_curing_first_eight_model_events_spread_without_reset_or_reopen_bias() {
    let extent = Extent::new(8, 1).unwrap();
    let rect = Rect::new(extent, 0, 0, 8, 1).unwrap();
    let original = uniform(Owner::new(77, 0, extent, planes::PALETTE_LAYOUT).unwrap(), rect);
    let climate = Environment::new(20., 0.5, 0., 0.).unwrap();
    let mut whole = original.clone();
    let gain = whole.advance(whole.owner(), climate, 130).unwrap();
    assert_eq!(gain.fixed_gain, [8, 0, 0, 0, 8]);
    assert_uniform_prefix(&whole, rect, 8);
    // Independently evaluated identical isolated chemistry crosses the
    // first eight integer thresholds at these actual model ticks.
    let ends = [41u32, 59, 73, 86, 98, 109, 120, 130];
    let mut partitioned = original.clone();
    let mut previous = 0u32;
    for (i, end) in ends.into_iter().enumerate() {
        let no_gain = partitioned.advance(partitioned.owner(), climate, end - previous - 1).unwrap();
        assert_eq!(no_gain.fixed_gain, [0; CHANNELS]);
        assert!(no_gain.dirty.is_none());
        assert_uniform_prefix(&partitioned, rect, i as u16);
        let gain = partitioned.advance(partitioned.owner(), climate, 1).unwrap();
        assert_eq!(gain.fixed_gain, [1, 0, 0, 0, 1]);
        assert_eq!(gain.dirty, Some(Dirty { x0: i as u32, y0: 0, x1: i as u32 + 1, y1: 1 }));
        assert_uniform_prefix(&partitioned, rect, i as u16 + 1);
        let raw = partitioned.projection(rect).unwrap().into_planes();
        partitioned = Layer::decode_checked(partitioned.owner(), &partitioned.encode(), &raw).unwrap();
        previous = end;
    }
    assert_eq!(whole.cohorts(), partitioned.cohorts());
    assert_eq!(whole.fragments(), partitioned.fragments());
    assert_eq!(whole.custody().total(), original.custody().total());
    assert_eq!(whole.projection(rect).unwrap(), partitioned.projection(rect).unwrap());
    assert_ne!(whole.owner().revision(), partitioned.owner().revision());
}

#[test]
#[ignore = "requires native GPU and original CIE fixture"]
fn actual_aged_uniform_curing_spatial_deadlines_exact_native_history_and_partition_reopen() {
    use crate::{
        CanvasSession,
        history_size_tests::{folder, gpu, new_canvas, opened, text},
        oil_render,
    };
    use menrva_engine::{
        geom::IRect,
        material_binding::{BlobKind, BlobRef, MaterialBinding},
    };
    let g = gpu().expect("actual native chronological spatial GPU required");
    let [palette, _] = oil_render::spectral_fixture_pair();
    let s = new_canvas(&g, 16, 16);
    let id = s.shared.lock().doc.current();
    let extent = Extent::new(16, 16).unwrap();
    let all = Rect::new(extent, 0, 0, 16, 16).unwrap();
    let rect = Rect::new(extent, 3, 5, 8, 1).unwrap();
    let book = uniform(Owner::new(id.0, 0, extent, planes::PALETTE_LAYOUT).unwrap(), rect);
    assert_eq!(book.owner().revision(), 1);
    let raw = book.projection(all).unwrap().into_planes();
    let mut renderer = oil_render::Renderer::for_palette(palette.clone());
    let vis = renderer
        .region([16, 16], oil_render::Rect { x: 0, y: 0, w: 16, h: 16 }, |x, y| book.cell((y * 16 + x) as u32).ok())
        .unwrap()
        .rgba;
    let binding = MaterialBinding::new(
        1,
        BlobRef::from_body(BlobKind::Palette, palette.wire_arc()).unwrap(),
        Some(BlobRef::from_body(BlobKind::Cohorts, book.encode().into()).unwrap()),
    )
    .unwrap();
    // A true typed native carrier with the actual spectral projection.
    // Only precise fixture seeding is synthetic; public time owns each
    // subsequent native mutation, actual history and raw/visible projection.
    {
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        st.flush();
        let (c, g) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
        assert!(
            c.commit_bound_oil_material_region(
                g,
                &st.doc,
                id,
                c.id(),
                c.layer_version(id),
                IRect::from_size(16, 16),
                &vis,
                &raw,
                binding
            )
            .unwrap()
        );
    }
    let actual = |s: &CanvasSession| {
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        st.flush();
        let c = st.canvas.as_ref().unwrap();
        let g = st.gpu.as_ref().unwrap();
        let store = c.store(id).unwrap();
        let raw = store.planes.iter().map(|p| c.read_layer(g, *p).unwrap()).collect::<Vec<_>>();
        let b = store.material.clone().unwrap();
        let owner = Owner::new(id.0, b.revision(), extent, planes::PALETTE_LAYOUT).unwrap();
        let book = Layer::decode_checked(owner, b.cohorts().unwrap().bytes().unwrap(), &raw).unwrap();
        (c.read_layer(g, id).unwrap(), raw, b, book)
    };
    let initial = actual(&s);
    assert_uniform_prefix(&initial.3, rect, 0);
    let climate = Environment::new(20., 0.5, 0., 0.).unwrap();
    assert!(s.advance_bound_wet_material(climate, 130));
    let receipt = s.wet_cohort_receipt().unwrap().advance.unwrap();
    assert_eq!(receipt.fixed_gain, [8, 0, 0, 0, 8]);
    let whole = actual(&s);
    assert_uniform_prefix(&whole.3, rect, 8);
    assert_eq!(whole.3.custody().total(), initial.3.custody().total());
    assert!(s.undo().is_some());
    assert_eq!(actual(&s), initial);
    assert!(s.redo().is_some());
    assert_eq!(actual(&s), whole);
    assert!(s.undo().is_some());
    assert_eq!(actual(&s), initial);
    // Real separate actions with an intervening exact native save/reopen.
    assert!(s.advance_bound_wet_material(climate, 41));
    let first = actual(&s);
    assert_uniform_prefix(&first.3, rect, 1);
    let dir = folder("native-symmetric-spatial-drying");
    assert!(s.save_if_idle(text(&dir)).unwrap());
    drop(s);
    let o = opened(&dir, &g);
    assert_eq!(actual(&o), first);
    assert!(o.advance_bound_wet_material(climate, 89));
    let split = actual(&o);
    assert_uniform_prefix(&split.3, rect, 8);
    assert_eq!(split.0, whole.0);
    assert_eq!(split.1, whole.1);
    assert_eq!(split.3.cohorts(), whole.3.cohorts());
    assert_eq!(split.3.fragments(), whole.3.fragments());
    assert_eq!(split.3.clock(), whole.3.clock());
    assert_ne!(split.2.revision(), whole.2.revision());
    assert!(o.undo().is_some());
    assert_eq!(actual(&o), first);
    assert!(o.redo().is_some());
    assert_eq!(actual(&o), split);
    assert!(o.save_if_idle(text(&dir)).unwrap());
    drop(o);
    let reopened = opened(&dir, &g);
    assert_eq!(actual(&reopened), split);
    assert!(reopened.undo().is_some());
    assert_eq!(actual(&reopened), first);
    assert!(reopened.undo().is_some());
    assert_eq!(actual(&reopened), initial);
    assert!(reopened.redo().is_some());
    assert_eq!(actual(&reopened), first);
    assert!(reopened.redo().is_some());
    assert_eq!(actual(&reopened), split);
    assert_eq!(g.errors(), 0);
    drop(reopened);
    std::fs::remove_dir_all(dir).unwrap();
}
