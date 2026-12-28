//! Native finite-material corner clipping, with an independent rotated
//! support envelope. No new transport or rendering behavior.
use super::*;
use crate::{
    history_size_tests::{gpu, new_canvas},
    oil_curing::Environment,
    oil_curing_cohorts::Layer as Book,
    spectral_palette::Palette,
};
use menrva_engine::document::Document;
use menrva_gpu::LayerStore;
use std::sync::Arc;

const SIZE: [u32; 2] = [96, 80];

#[derive(Debug, PartialEq)]
struct Actual {
    document: Document,
    canvas: u64,
    owner: LayerId,
    version: u64,
    revision: u64,
    history: (usize, usize, u64),
    visible: Vec<u8>,
    store: Option<LayerStore>,
    raw: Option<Vec<Vec<u8>>>,
}

fn actual(s: &CanvasSession) -> Actual {
    let mut st = s.shared.lock();
    st.flush();
    let owner = st.doc.current();
    let (c, g) = (st.canvas.as_ref().unwrap(), st.gpu.as_ref().unwrap());
    let store = c.store(owner).cloned();
    Actual {
        document: st.doc.clone(),
        canvas: c.id(),
        owner,
        version: c.layer_version(owner),
        revision: st.revision,
        history: c.history_at(),
        visible: c.read_layer(g, owner).unwrap(),
        raw: store.as_ref().map(|r| r.planes.iter().map(|id| c.read_layer(g, *id).unwrap()).collect()),
        store,
    }
}

fn same_picture(a: &Actual, b: &Actual) {
    assert_eq!((a.canvas, a.owner), (b.canvas, b.owner));
    assert!(a.document == b.document && a.visible == b.visible && a.raw == b.raw && a.store == b.store);
}

fn stroke_samples(from: [f32; 2], to: [f32; 2], n: u32, time: f64) -> Vec<PenSample> {
    (0..n)
        .map(|i| {
            let f = i as f32 / (n - 1) as f32;
            PenSample {
                x: from[0] + f * (to[0] - from[0]),
                y: from[1] + f * (to[1] - from[1]),
                pressure: 0.78 + i.rem_euclid(3) as f32 * 0.05,
                tilt: 0.31,
                orientation: 0.63,
                roll: 0.09,
                time_ms: time + f64::from(i) * 10.,
            }
        })
        .collect()
}

fn begin(s: &CanvasSession, a: &[PenSample]) {
    s.stroke_begin(PointerKind::Stylus, vec![a[0]]);
    s.stroke_add(a[1..].to_vec());
}

fn paint(s: &CanvasSession, a: &[PenSample]) {
    begin(s, a);
    s.stroke_end(Vec::new());
}

fn edges(r: planes::Rect) -> [u32; 4] {
    let (x, y, w, h) = r.xywh();
    [x, y, x + w, y + h]
}

fn rect(extent: planes::Extent, [x0, y0, x1, y1]: [u32; 4]) -> planes::Rect {
    planes::Rect::new(extent, x0, y0, x1 - x0, y1 - y0).unwrap()
}

// Unlike dab_roi's absolute-axis formula, rotate all four independent
// support corners. Bounds have a one-cell face halo before clipping.
// Evaluate in double precision, preserving the actual f32 input values.
fn envelope(extent: planes::Extent, d: planes::Dab) -> Option<planes::Rect> {
    if d.alpha == 0. || d.opacity == 0. {
        return None;
    }
    let [x, y] = d.center.map(f64::from);
    let r = f64::from(d.radius);
    let transverse = r * f64::from(d.roundness);
    let (sin, cos) = f64::from(d.angle).sin_cos();
    let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for u in [-r, r] {
        for v in [-transverse, transverse] {
            let corner = [x + (cos * u - sin * v), y + (sin * u + cos * v)];
            for k in 0..2 {
                lo[k] = lo[k].min(corner[k]);
                hi[k] = hi[k].max(corner[k]);
            }
        }
    }
    let (w, h) = extent.size();
    let clip = |a: f64, b: u32| a.clamp(0., f64::from(b)) as u32;
    let x0 = clip((lo[0] - 1.).floor(), w);
    let y0 = clip((lo[1] - 1.).floor(), h);
    let x1 = clip((hi[0] + 1.).ceil(), w);
    let y1 = clip((hi[1] + 1.).ceil(), h);
    (x1 > x0 && y1 > y0).then(|| rect(extent, [x0, y0, x1, y1]))
}

fn grow(extent: planes::Extent, r: planes::Rect, n: u32) -> planes::Rect {
    let [x0, y0, x1, y1] = edges(r);
    let (w, h) = extent.size();
    rect(extent, [x0.saturating_sub(n), y0.saturating_sub(n), (x1 + n).min(w), (y1 + n).min(h)])
}

fn within(r: planes::Rect, x: u32, y: u32) -> bool {
    let [x0, y0, x1, y1] = edges(r);
    x >= x0 && x < x1 && y >= y0 && y < y1
}

struct Witness {
    bounds: Option<path::Bounds>,
    dabs: usize,
    outside: usize,
    partial: usize,
    edge_touch: usize,
    negative_center_touch: usize,
    raster_area: usize,
}

fn witness(s: &CanvasSession, extent: planes::Extent, points: &[PenSample]) -> Witness {
    let mut st = s.shared.lock();
    s.shared.take_queued_input(&mut st);
    let p = st.wet_pending.as_ref().expect("actual native corner pen"); // i18n: literal
    assert!(!p.refused && p.samples.len() == points.len());
    for (sample, pen) in p.samples.iter().zip(points) {
        assert!((sample.pos.x - pen.x).abs() < 1e-3 && (sample.pos.y - pen.y).abs() < 1e-3);
    }
    // Independent settled output from this precise real admitted pen,
    // including captured pressure/view/settings. Use the former ordinary
    // provisional add() path, not a synthetic contact mask or replay.
    let preset = p.settings.bristle.preset();
    let bank = (!p.settings.continuous_contact).then(|| preset.contact_bank().unwrap().1);
    let contact = menrva_engine::oil_bristle::BrushContact::new(preset.bristle_parameters().unwrap()).unwrap();
    let mut brush = live_oil::brush(preset);
    if p.settings.continuous_contact {
        brush.shape.follow = 0.;
    }
    let b = p.pressed(
        StrokeBuilder::with_seed(brush, p.diameter, p.pointer, 17)
            .scaled(p.scale)
            .with_input(p.input.clone())
            .on_view_turned(p.rotation)
            .on_canvas_made_turned(p.turns),
    );
    let mut b = if p.settings.continuous_contact {
        b.with_continuous_oil_contact_controls(contact, p.settings.ribbon_strain, p.settings.bundle_cohesion).unwrap()
    } else {
        b.with_oil_bristle(contact)
    };
    let stamps = settled_material_stamps(&mut b, &p.samples, |b, x| {
        let _ = b.add(x);
    })
    .unwrap();
    let footprints = p.settings.continuous_contact.then(|| b.settled_oil_footprints().unwrap());

    let mut dabs = Vec::new();
    let (mut outside, mut partial, mut edge_touch, mut negative_center_touch, mut raster_area) = (0, 0, 0, 0, 0usize);
    let mut union: Option<[u32; 4]> = None;
    for stamp in stamps.iter().filter(|s| s.alpha > 0.) {
        let tip = if let Some(f) = &footprints {
            planes::Tip::continuous_with_drag_guidance(
                &f[stamp.tip as usize],
                if p.settings.drag == 0 { 0 } else { p.settings.bristle_drag_guidance },
            )
            .unwrap()
        } else {
            planes::Tip::new(64, &bank.as_ref().unwrap().images[stamp.tip as usize]).unwrap()
        };
        let dab = planes::Dab {
            center: [stamp.center.x, stamp.center.y],
            radius: stamp.radius,
            roundness: stamp.roundness,
            angle: stamp.angle,
            alpha: stamp.alpha,
            opacity: p.opacity,
            flip: stamp.flip,
        };
        dabs.push(path::ContactDab { dab, tip });
        let expected = envelope(extent, dab);
        assert_eq!(planes::dab_roi(extent, dab).unwrap(), expected);
        let Some(r) = expected else {
            outside += 1;
            continue;
        };
        let e = edges(r);
        raster_area += r.pixels();
        union = Some(match union {
            None => e,
            Some(a) => [a[0].min(e[0]), a[1].min(e[1]), a[2].max(e[2]), a[3].max(e[3])],
        });
        let raster =
            planes::raster_contact(extent, r, dab, tip, &vec![true; r.pixels()], t::Motion::default()).unwrap();
        let (x, y, w, _) = r.xywh();
        if x == 0 || y == 0 {
            partial += 1;
        }
        if raster.has_effective_touch() && (dab.center[0] < 0. || dab.center[1] < 0.) {
            negative_center_touch += 1;
        }
        edge_touch += raster
            .touch()
            .iter()
            .enumerate()
            .filter(|&(i, q)| *q != 0 && (x + i as u32 % w == 0 || y + i as u32 / w == 0))
            .count();
    }
    let expected = union.map(|e| {
        let changed = rect(extent, e);
        path::Bounds { changed, captured: grow(extent, changed, 2) }
    });
    assert_eq!(path::bounds(extent, &dabs).unwrap(), expected);
    assert!(dabs.len() <= 512 && raster_area <= 1_048_576);
    Witness { bounds: expected, dabs: dabs.len(), outside, partial, edge_touch, negative_center_touch, raster_area }
}

fn custody(extent: planes::Extent, a: &Actual, r: planes::Rect) -> planes::Custody {
    planes::extract(extent, r, a.raw.as_ref().unwrap()).unwrap().custody()
}

fn conserve(before: planes::Custody, after: planes::Custody, receipt: WetReceipt) {
    for i in 0..t::CHANNELS {
        assert_eq!(
            before.mobile[i] + before.fixed[i] + u64::from(receipt.source[i]),
            after.mobile[i] + after.fixed[i] + u64::from(receipt.returned_stock[i])
        );
    }
    assert_eq!(before.fixed, after.fixed);
}

fn fixture(palette: Option<Arc<Palette>>, cure: Option<CureSettings>, continuous_contact: bool) {
    let gpu = gpu().expect("actual native corner material GPU"); // i18n: literal
    let extent = planes::Extent::new(SIZE[0], SIZE[1]).unwrap();
    let full = rect(extent, [0, 0, SIZE[0], SIZE[1]]);
    let far = rect(extent, [64, 50, SIZE[0], SIZE[1]]);
    let s = new_canvas(&gpu, SIZE[0], SIZE[1]);
    s.set_brush_size(0.27);
    s.set_brush_opacity(0.88);
    s.set_input_settings(0., 0., 0., 0., true, vec![]);
    s.set_pen_pressure_scale(1.);
    s.set_pen_tilt_known(true);
    s.set_speed_distance(1.);
    let base = WetSettings {
        bristle: WetBristle::Round,
        continuous_contact,
        stroke_load: 120_000,
        binder_share: 512,
        deposit: t::ONE,
        mobility: 0,
        drag: 0,
        leveling: 0,
        viscosity: 0,
        pickup: 0,
        ..WetSettings::default()
    };
    let activate = |recipe| {
        if palette.is_some() {
            s.set_bound_wet_material_settings(recipe, palette.clone(), cure)
        } else {
            s.set_wet_material_settings(Some(recipe))
        }
    };
    assert!(activate(base));
    // A physically finite fully off-canvas input is admitted to the
    // native Pending, but every actual settled support misses the page.
    let off = stroke_samples([-102.25, -105.75], [-74.75, -81.25], 19, 100.);
    let blank = actual(&s);
    assert!(blank.store.is_none() && blank.visible.iter().all(|&p| p == 0));
    begin(&s, &off);
    let empty = witness(&s, extent, &off);
    assert!(empty.bounds.is_none() && empty.dabs > 0 && empty.outside == empty.dabs && empty.raster_area == 0);
    s.stroke_end(Vec::new());
    assert!(actual(&s) == blank);
    assert!(s.wet_material_receipt().is_none() && s.wet_cohort_receipt().is_none());

    // Seed physically separate source deposits, including a visible
    // opposite-corner sentinel on this exact non-square native owner.
    assert!(activate(WetSettings { material: WetPigment::PaleLight, ..base }));
    paint(&s, &stroke_samples([76.4, 59.3], [84.1, 67.2], 12, 500.));
    assert!(s.wet_material_receipt().is_some_and(|r| r.deposited > 0));
    assert!(activate(WetSettings { material: WetPigment::WarmEarth, ..base }));
    paint(&s, &stroke_samples([0.25, 0.45], [16.15, 16.75], 25, 800.));
    assert!(s.wet_material_receipt().is_some_and(|r| r.deposited > 0));
    if cure.is_some() {
        assert!(s.advance_bound_wet_material(Environment::default(), 8 * 24));
    }
    let seeded = actual(&s);
    let seeded_stock = custody(extent, &seeded, full);
    let sentinel = custody(extent, &seeded, far);
    assert!(sentinel.mobile[WetPigment::PaleLight.slot()] + sentinel.fixed[WetPigment::PaleLight.slot()] > 0);
    assert!(seeded_stock.mobile[WetPigment::WarmEarth.slot()] > 0);
    let old_receipt = s.wet_material_receipt();
    let old_age = s.wet_cohort_receipt();
    // Off-page input cannot pick up the retained edge or opposite corner.
    let active = WetSettings {
        material: WetPigment::DeepBlue,
        stroke_load: 150_000,
        deposit: 280,
        pickup: 400,
        mobility: 768,
        drag: 800,
        ribbon_strain: if continuous_contact { 400 } else { 0 },
        ..base
    };
    assert!(activate(active));
    let no_change = actual(&s);
    same_picture(&no_change, &seeded);
    begin(&s, &off);
    let empty = witness(&s, extent, &off);
    assert!(empty.bounds.is_none() && empty.dabs > 0 && empty.outside == empty.dabs);
    s.stroke_end(Vec::new());
    assert!(actual(&s) == no_change);
    assert_eq!(s.wet_material_receipt(), old_receipt);
    assert_eq!(s.wet_cohort_receipt(), old_age);

    // Actual diagonal lift crosses the top-left edge and continues
    // outside. Quantized contact really survives clipping on the edge,
    // including negative-center footprints, rather than mere ROI overlap.
    let diagonal = stroke_samples([17.4, 17.8], [-61.2, -61.6], 49, 1400.);
    begin(&s, &diagonal);
    let seen = witness(&s, extent, &diagonal);
    let bounds = seen.bounds.unwrap();
    assert!(seen.outside > 0 && seen.partial > 0 && seen.edge_touch > 0 && seen.negative_center_touch > 0);
    let [x, y, x1, y1] = edges(bounds.changed);
    assert_eq!([x, y], [0, 0]);
    assert!(x1 > 16 && y1 > 16 && x1 + 2 < 64 && y1 + 2 < 50);
    let output = grow(extent, bounds.changed, 1);
    assert_eq!(bounds.captured, grow(extent, bounds.changed, 2));
    s.stroke_end(Vec::new());
    let after = actual(&s);
    let r = s.wet_material_receipt().unwrap();
    assert_eq!(r.introduced, active.stroke_load);
    assert_eq!(r.source, active.brush().unwrap().stock().units());
    assert!(r.deposited > 0 && r.picked > 0 && r.moved > 0);
    assert_eq!(r.fixed, 0);
    assert_eq!(u64::from(r.introduced) + r.picked, u64::from(r.returned) + r.deposited);
    assert_eq!(r.pixels, output.pixels() as u32);
    assert_eq!(r.continuous_dabs, if continuous_contact { seen.dabs as u32 } else { 0 });
    assert_eq!(r.full_spectral, palette.is_some());
    assert_eq!(r.palette, palette.as_ref().map(|p| p.id()));
    assert_eq!(after.history.0, seeded.history.0 + 1);
    assert_eq!(after.history.1, 0);
    assert_eq!(after.canvas, seeded.canvas);
    assert_eq!(after.owner, seeded.owner);
    conserve(seeded_stock, custody(extent, &after, full), r);
    conserve(custody(extent, &seeded, bounds.changed), custody(extent, &after, bounds.changed), r);
    assert_eq!(custody(extent, &after, far), sentinel);
    let (old_raw, new_raw) = (seeded.raw.as_ref().unwrap(), after.raw.as_ref().unwrap());
    let mut changed_boundary = 0usize;
    for y in 0..SIZE[1] {
        for x in 0..SIZE[0] {
            let i = ((y * SIZE[0] + x) * 4) as usize;
            let range = i..i + 4;
            let raw_changed = old_raw.iter().zip(new_raw).any(|(a, b)| a[range.clone()] != b[range.clone()]);
            if !within(bounds.changed, x, y) {
                assert!(!raw_changed);
            }
            if !within(output, x, y) {
                assert_eq!(seeded.visible[range.clone()], after.visible[range]);
            }
            if raw_changed && (x == 0 || y == 0) {
                changed_boundary += 1;
            }
        }
    }
    assert!(changed_boundary > 0 && after.raw != seeded.raw && after.visible != seeded.visible);

    // The age-owned route may move/pick up old mobile lots, but an
    // out-of-page path cannot drain fixed stock, alter clock or re-age
    // survivors. Both raw sets are checked against their actual books.
    if cure.is_some() {
        let read_book = |snap: &Actual| {
            let b = snap.store.as_ref().unwrap().material.as_ref().unwrap();
            let address = planes::Owner::new(snap.owner.0, b.revision(), extent, planes::PALETTE_LAYOUT).unwrap();
            Book::decode_checked(address, b.cohorts().unwrap().bytes().unwrap(), snap.raw.as_ref().unwrap()).unwrap()
        };
        let (a, b) = (read_book(&seeded), read_book(&after));
        assert_eq!(a.clock(), 8 * 24);
        assert_eq!(b.clock(), a.clock());
        assert_eq!(b.owner().revision(), a.owner().revision() + 1);
        assert!(b.cohorts().iter().all(|c| c.born() <= b.clock()));
        for i in 0..extent.pixels() as u32 {
            assert_eq!(a.cell(i).unwrap().fixed(), b.cell(i).unwrap().fixed());
        }
        let age = s.wet_cohort_receipt().unwrap();
        let flow = age.flow.unwrap();
        assert_eq!(flow.moved, r.moved);
        let [n, e, s, w] = flow.directions.map(|a| a.iter().sum::<u64>());
        assert_eq!(flow.moved, n + e + s + w);
        assert_eq!(flow.signed, [e as i64 - w as i64, s as i64 - n as i64]);
        assert_eq!(age.clock, a.clock());
    }

    assert!(s.undo().is_some());
    same_picture(&actual(&s), &seeded);
    assert!(s.redo().is_some());
    same_picture(&actual(&s), &after);
    assert_eq!(gpu.errors(), 0);
}

#[test]
fn actual_wet_diagonal_canvas_corner_cached_and_continuous_exact_stock_and_roi() {
    fixture(None, None, false);
    fixture(None, None, true);
}

#[test]
#[ignore = "requires actual native GPU and original local CIE D65/1931 files"] // i18n: literal
fn actual_bound_wet_diagonal_canvas_corner_exact_stock_roi_and_age() {
    let [palette, _] = crate::oil_render::spectral_fixture_pair();
    fixture(Some(palette.clone()), None, true);
    fixture(Some(palette), Some(CureSettings::default()), true);
}
