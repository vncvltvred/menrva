//! Exact real carrier-only native material, including a geometrically
//! nonempty but optically transparent retained bound owner.
use super::*;
use crate::{
    history_size_tests::{folder, gpu, new_canvas, opened, text},
    oil_curing::Environment,
    oil_curing_cohorts::Layer as Book,
    spectral_palette::Palette,
};
use menrva_engine::document::Document;
use menrva_gpu::LayerStore;
use std::sync::Arc;

const SIZE: u32 = 64;
const SETTING: u16 = 32768;
const TICKS: u32 = 8 * 72;

#[derive(Debug, PartialEq)]
struct Actual {
    doc: Document,
    owner: LayerId,
    canvas: u64,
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
        doc: st.doc.clone(),
        owner,
        canvas: c.id(),
        version: c.layer_version(owner),
        revision: st.revision,
        history: c.history_at(),
        visible: c.read_layer(g, owner).unwrap(),
        raw: store.as_ref().map(|b| b.planes.iter().map(|id| c.read_layer(g, *id).unwrap()).collect()),
        store,
    }
}

fn same_material(a: &Actual, b: &Actual) {
    // A reopened canvas has a new live allocation identity; the actual
    // persistent row, private planes, material binding and bytes do not.
    assert_eq!(a.owner, b.owner);
    assert!(a.store == b.store && a.visible == b.visible && a.raw == b.raw);
}

#[derive(Debug, PartialEq)]
struct Carrier {
    cells: Vec<[u32; 2]>,
    mobile: u64,
    fixed: u64,
}
impl Carrier {
    fn total(&self) -> u64 {
        self.mobile + self.fixed
    }
    fn blank() -> Self {
        Self { cells: vec![[0; 2]; (SIZE * SIZE) as usize], mobile: 0, fixed: 0 }
    }
}

// Independent material wire read: seven RGB data triplets carry the
// interleaved little-endian mobile/fixed channels, 16 pigment bytes,
// four carrier bytes, one reserved zero, all opaque alpha bytes.
fn carrier(actual: &Actual) -> Carrier {
    let raw = actual.raw.as_ref().unwrap();
    assert_eq!(raw.len(), 7);
    assert!(raw.iter().all(|p| p.len() == SIZE as usize * SIZE as usize * 4));
    let mut out = Carrier::blank();
    for (i, c) in out.cells.iter_mut().enumerate() {
        let mut bytes = [0u8; 21];
        for (j, plane) in raw.iter().enumerate() {
            let p = &plane[i * 4..i * 4 + 4];
            assert_eq!(p[3], 255);
            bytes[3 * j..3 * j + 3].copy_from_slice(&p[..3]);
        }
        assert!(bytes[..16].iter().all(|&q| q == 0));
        assert_eq!(bytes[20], 0);
        *c = [
            u32::from(u16::from_le_bytes([bytes[16], bytes[17]])),
            u32::from(u16::from_le_bytes([bytes[18], bytes[19]])),
        ];
        assert!(c[0] + c[1] <= 65535);
        out.mobile += u64::from(c[0]);
        out.fixed += u64::from(c[1]);
    }
    let checked = planes::validate_full(planes::Extent::new(SIZE, SIZE).unwrap(), raw).unwrap();
    assert_eq!(checked.mobile, [0, 0, 0, 0, out.mobile]);
    assert_eq!(checked.fixed, [0, 0, 0, 0, out.fixed]);
    out
}

// Binder K and S are both exactly zero. The older 3-band display
// independently adds an artistic neutral relief sheen. Derive its
// scalar forward expression directly from the actual carrier heights,
// not from the native renderer or any pigment/RGB input.
fn legacy_sheen(c: &Carrier, x: usize, y: usize) -> u8 {
    let w = SIZE as usize;
    let at = |x: usize, y: usize| c.cells[y * w + x].iter().sum::<u32>();
    let h = at(x, y);
    if h == 0 {
        return 0;
    }
    let nx = (f64::from(at(x.saturating_sub(1), y)) - f64::from(at((x + 1).min(w - 1), y))) / 4096.;
    let ny = (f64::from(at(x, y.saturating_sub(1))) - f64::from(at(x, (y + 1).min(w - 1)))) / 4096.;
    let l = (1f64 + 0.45f64.powi(2) + 0.35f64.powi(2)).sqrt();
    let hx = -0.45 / l;
    let hy = -0.35 / l;
    let hz = 1. + 1. / l;
    let cosine =
        ((nx * hx + ny * hy + hz) / ((nx * nx + ny * ny + 1.).sqrt() * (hx * hx + hy * hy + hz * hz).sqrt())).max(0.);
    let mobile = f64::from(c.cells[y * w + x][0]) / f64::from(h);
    let cover = (f64::from(h) / 1024.).min(1.);
    let sheen = cover * ((1. - mobile) * 0.018 * cosine.powi(40) + mobile * 0.14 * cosine.powi(10));
    (sheen * 255.).round() as u8
}

fn optical(actual: &Actual, c: &Carrier, bound: bool) {
    assert_eq!(actual.visible.len(), (SIZE * SIZE * 4) as usize);
    if bound {
        // Unlike the historical 3-band artistic sheen, the admitted
        // full-band ideal binder has no intrinsic optical pigment return.
        // Its transparent RGBA bytes do not mean the material is absent.
        assert!(actual.visible.iter().all(|&v| v == 0));
    } else {
        for (i, p) in actual.visible.as_chunks::<4>().0.iter().enumerate() {
            let q = legacy_sheen(c, i % SIZE as usize, i / SIZE as usize);
            assert_eq!(*p, [q; 4]);
        }
    }
}

fn age_book(a: &Actual) -> Book {
    let binding = a.store.as_ref().unwrap().material.as_ref().unwrap();
    let extent = planes::Extent::new(SIZE, SIZE).unwrap();
    let owner = planes::Owner::new(a.owner.0, binding.revision(), extent, planes::PALETTE_LAYOUT).unwrap();
    let book =
        Book::decode_checked(owner, binding.cohorts().unwrap().bytes().unwrap(), a.raw.as_ref().unwrap()).unwrap();
    let c = carrier(a);
    let check = book.custody();
    assert_eq!(check.mobile, [0, 0, 0, 0, c.mobile]);
    assert_eq!(check.fixed, [0, 0, 0, 0, c.fixed]);
    book
}

fn receipt(before: &Carrier, after: &Carrier, r: WetReceipt, charge: u32) {
    assert_eq!(r.introduced, charge);
    assert_eq!(r.source, [0, 0, 0, 0, charge]);
    assert_eq!(r.returned_stock, [0, 0, 0, 0, r.returned]);
    assert_eq!(r.fixed, 0);
    assert_eq!(u64::from(charge) + r.picked, r.deposited + u64::from(r.returned));
    assert_eq!(before.total() + u64::from(charge), after.total() + u64::from(r.returned));
    assert_eq!(before.fixed, after.fixed);
    assert!(before.cells.iter().zip(&after.cells).all(|(a, b)| a[1] == b[1]));
}

fn activate(
    s: &CanvasSession,
    palette: &Option<Arc<Palette>>,
    cure: Option<CureSettings>,
    recipe: WetSettings,
) -> bool {
    if palette.is_some() {
        s.set_bound_wet_material_settings(recipe, palette.clone(), cure)
    } else {
        s.set_wet_material_settings(Some(recipe))
    }
}
fn input(s: &CanvasSession) {
    s.set_brush_size(0.23);
    s.set_brush_opacity(0.9);
    s.set_input_settings(0., 0., 0., 0., true, vec![]);
    s.set_pen_pressure_scale(1.);
    s.set_pen_tilt_known(true);
}
fn paint(s: &CanvasSession, y: f32, time: f64) {
    let sample = |i: u32| PenSample {
        x: 18. + 28. * i as f32 / 20.,
        y,
        pressure: 0.86,
        tilt: 0.31,
        orientation: 0.6,
        roll: 0.,
        time_ms: time + f64::from(i) * 8.,
    };
    s.stroke_begin(PointerKind::Stylus, vec![sample(0)]);
    s.stroke_add((1..20).map(sample).collect());
    s.stroke_end(vec![sample(20)]);
}
fn fixture(palette: Option<Arc<Palette>>, alternate: Option<Arc<Palette>>, cure: Option<CureSettings>) {
    let gpu = gpu().expect("native carrier-only fixture requires GPU"); // i18n: literal
    let bound = palette.is_some();
    let aged = cure.is_some();
    let dir = folder(if aged {
        "carrier-only-age"
    } else if bound {
        "carrier-only-spectral"
    } else {
        "carrier-only-legacy"
    });
    let s = new_canvas(&gpu, SIZE, SIZE);
    input(&s);
    s.set_color(0.91, 0.17, 0.32);
    let base = WetSettings {
        material: WetPigment::LakeRed,
        bristle: WetBristle::Round,
        continuous_contact: true,
        stroke_load: 120_000,
        binder_share: t::ONE,
        deposit: t::ONE,
        mobility: 0,
        drag: 0,
        leveling: 0,
        viscosity: 0,
        pickup: 0,
        ..WetSettings::default()
    };
    assert!(base.valid());
    assert_eq!(base.brush().unwrap().stock().units(), [0, 0, 0, 0, 120_000]);
    let blank = actual(&s);
    assert!(blank.store.is_none() && blank.visible.iter().all(|&v| v == 0));
    assert!(activate(&s, &palette, cure, base));
    paint(&s, 30., 100.);
    let initial = actual(&s);
    assert_eq!(initial.owner, blank.owner);
    assert_eq!(initial.history.0, blank.history.0 + 1);
    let material = initial.store.as_ref().unwrap();
    assert_eq!(material.kind, if bound { menrva_gpu::STORE_OIL_BOUND } else { menrva_gpu::STORE_OIL_MATERIAL });
    let young = carrier(&initial);
    assert!(young.mobile > 0);
    assert_eq!(young.fixed, 0);
    let first = s.wet_material_receipt().unwrap();
    assert!(first.deposited > 0 && first.picked == 0);
    receipt(&Carrier::blank(), &young, first, 120_000);
    assert_eq!(first.full_spectral, bound);
    assert_eq!(first.palette, palette.as_ref().map(|p| p.id()));
    optical(&initial, &young, bound);
    if !bound {
        assert!(initial.visible.iter().any(|&v| v > 0));
    }
    if aged {
        let b = age_book(&initial);
        assert_eq!(b.clock(), 0);
        assert_eq!(b.cohorts().len(), 1);
        assert_eq!(b.cohorts()[0].born(), 0);
    }

    // Independently obtain a real fixed fraction. Old absolute setting
    // uses exact per-cell integer gain. An aged book owns its own explicit
    // time step instead; absolute setting cannot relabel it.
    if aged {
        assert!(s.bound_wet_material_info().unwrap().max_advance_ticks >= TICKS);
        assert!(s.advance_bound_wet_material(Environment::default(), TICKS));
    } else {
        assert!(s.apply_wet_setting_target(SETTING));
    }
    let settled = actual(&s);
    let older = carrier(&settled);
    assert!(older.fixed > 0 && older.mobile > 0);
    assert_eq!(older.total(), young.total());
    assert_eq!(settled.history.0, initial.history.0 + 1);
    let gain = s.wet_material_receipt().unwrap().fixed;
    assert_eq!(gain, older.fixed);
    assert_eq!(older.mobile + gain, young.mobile);
    for (a, b) in young.cells.iter().zip(&older.cells) {
        assert_eq!(a[0] + a[1], b[0] + b[1]);
        if !aged {
            assert_eq!(b[1], ((u64::from(a[0] + a[1]) * u64::from(SETTING)) / 65535) as u32);
        }
    }
    optical(&settled, &older, bound);
    if aged {
        let b = age_book(&settled);
        assert_eq!(b.clock(), u64::from(TICKS));
        let r = s.wet_cohort_receipt().unwrap().advance.unwrap();
        assert_eq!(r.fixed_gain, [0, 0, 0, 0, gain]);
        assert_eq!(r.ticks, TICKS);
        assert!(!s.apply_wet_setting_target(SETTING));
        assert!(s.take_wet_material_notice().is_some_and(|(m, e)| e && m.contains("explicit model time")));
    } else {
        assert!(s.apply_wet_setting_target(SETTING));
    }
    assert!(actual(&s) == settled);

    // Save the real invisible spectral carrier rather than an ordinary
    // blank raster. Reopening must retain the exact store and usable
    // stock, and must not mistake its transparent texture for a blank row.
    assert!(s.save_if_idle(text(&dir)).unwrap());
    drop(s);
    let s = opened(&dir, &gpu);
    let reloaded = actual(&s);
    same_material(&reloaded, &settled);
    assert_eq!(carrier(&reloaded), older);
    assert_eq!(reloaded.history, settled.history);
    assert!(s.wet_material_settings().is_none());
    optical(&reloaded, &older, bound);
    if aged {
        assert!(age_book(&reloaded) == age_book(&settled));
    }
    if bound {
        assert!(!s.set_wet_material_settings(Some(base)));
        assert!(actual(&s) == reloaded);
        assert!(s.take_wet_material_notice().is_some_and(|(_, e)| e));
        assert!(!s.set_bound_wet_material_settings(base, alternate, cure));
        assert!(actual(&s) == reloaded);
        assert!(s.take_wet_material_notice().is_some_and(|(_, e)| e));
        assert_eq!(s.bound_wet_material_info().unwrap().palette.id(), palette.as_ref().unwrap().id());
    }

    input(&s);
    s.set_color(0.12, 0.21, 0.92);
    let pickup = WetSettings {
        material: WetPigment::DeepBlue,
        stroke_load: 0,
        deposit: 0,
        pickup: t::ONE,
        mobility: t::ONE,
        ..base
    };
    assert!(activate(&s, &palette, cure, pickup));
    paint(&s, 30., 2000.);
    let picked = actual(&s);
    let less = carrier(&picked);
    let r = s.wet_material_receipt().unwrap();
    assert!(r.picked > 0 && r.deposited == 0 && r.moved == 0);
    assert_eq!(r.picked, u64::from(r.returned));
    receipt(&older, &less, r, 0);
    assert!(less.mobile < older.mobile);
    assert_eq!(picked.history.0, reloaded.history.0 + 1);
    optical(&picked, &less, bound);
    if aged {
        let book = age_book(&picked);
        assert_eq!(book.clock(), u64::from(TICKS));
        let a = s.wet_cohort_receipt().unwrap();
        let q = a.stroke.unwrap();
        assert_eq!(q.introduced, [0; 5]);
        assert_eq!(q.returned_fresh, [0; 5]);
        assert_eq!(q.returned_existing, [0, 0, 0, 0, u64::from(r.returned)]);
        assert!(a.returned_lots.iter().all(|l| l.cohort.is_some() && l.stock.units()[..4] == [0; 4]));
        assert_eq!(a.returned_lots.iter().map(|l| u64::from(l.stock.binder())).sum::<u64>(), u64::from(r.returned));
    }

    // New real binder-only paint with a different selected pigment slot
    // and different active RGB still cannot introduce one pigment unit.
    let next = WetSettings { material: WetPigment::PaleLight, stroke_load: 75_000, deposit: 425, ..base };
    assert!(activate(&s, &palette, cure, next));
    paint(&s, 34., 3000.);
    let topped = actual(&s);
    let final_carrier = carrier(&topped);
    let r = s.wet_material_receipt().unwrap();
    assert!(r.deposited > 0 && r.picked == 0);
    receipt(&less, &final_carrier, r, 75_000);
    assert!(final_carrier.mobile > less.mobile);
    assert_eq!(topped.history.0, picked.history.0 + 1);
    optical(&topped, &final_carrier, bound);
    if aged {
        let b = age_book(&topped);
        assert_eq!(b.clock(), u64::from(TICKS));
        assert_eq!(b.cohorts().iter().map(|c| c.born()).collect::<Vec<_>>(), [0, u64::from(TICKS)]);
    }
    assert!(s.undo().is_some());
    same_material(&actual(&s), &picked);
    assert!(s.undo().is_some());
    same_material(&actual(&s), &reloaded);
    assert!(s.redo().is_some());
    same_material(&actual(&s), &picked);
    assert!(s.redo().is_some());
    same_material(&actual(&s), &topped);
    assert_eq!(gpu.errors(), 0);
    drop(s);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn actual_legacy_wet_carrier_without_pigment_keeps_exact_finite_stock_and_neutral_sheen() {
    fixture(None, None, None);
}

#[test]
#[ignore = "requires actual native GPU and original local CIE D65/1931 files"] // i18n: literal
fn actual_bound_wet_invisible_carrier_reopens_and_transfers_without_ghost_pigment() {
    let [palette, alternate] = crate::oil_render::spectral_fixture_pair();
    fixture(Some(palette.clone()), Some(alternate.clone()), None);
    fixture(Some(palette), Some(alternate), Some(CureSettings { depth: 0.5, ..CureSettings::default() }));
}
