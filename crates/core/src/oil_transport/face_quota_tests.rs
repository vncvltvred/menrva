//! Independent source-quota checks for accepted cardinal face allocation.
use super::*;

fn legacy_shrinking(mut stock: Stock, faces: [u32; 4]) -> (Stock, [Stock; 4]) {
    let got = faces.map(|q| stock.take(q));
    (stock, got)
}
fn total(parts: [Stock; 4]) -> [u32; CHANNELS] {
    let mut result = [0; CHANNELS];
    for part in parts {
        for (a, q) in result.iter_mut().zip(part.units()) {
            *a += q;
        }
    }
    result
}
#[test]
fn ordinary_cardinal_flow_samples_original_mixture_once() {
    let source = Stock::new([8, 0, 0, 0, 8]).unwrap();
    let (old, biased) = legacy_shrinking(source, [1; 4]);
    assert_eq!(total(biased), [0, 0, 0, 0, 4]);
    assert_eq!(old.units(), [8, 0, 0, 0, 4]);
    let (remain, got) = split_face_stock(source, [1; 4]).unwrap();
    assert_eq!(got.map(Stock::units), [[0, 0, 0, 0, 1], [1, 0, 0, 0, 0], [0, 0, 0, 0, 1], [1, 0, 0, 0, 0]]);
    assert_eq!(remain.units(), [6, 0, 0, 0, 6]);
    assert_eq!(total(got), [2, 0, 0, 0, 2]);

    let mut field = Film::empty(3, 3).unwrap();
    field.cells[4] = Cell::new(source, Stock::EMPTY).unwrap();
    let mut brush = BrushLoad::empty(32).unwrap();
    let before = field.totals(&brush);
    // 16 stock * 256/1024 / 4 -> exactly one accepted unit per face.
    let pulse = Contact { writable: &[true; 9], touch: &[0, 0, 0, 0, ONE, 0, 0, 0, 0], motion: Motion::default() };
    let r = Rates { leveling: 256, ..Rates::default() };
    let report = field.step(&mut brush, pulse, r).unwrap();
    assert_eq!((report.moved, report.flux_edges), (4, 4));
    assert_eq!(field.cell(1, 1).unwrap().mobile(), remain);
    for (d, i) in [1, 5, 7, 3].into_iter().enumerate() {
        assert_eq!(field.cells[i].mobile(), got[d]);
    }
    assert_eq!(field.totals(&brush), before);
    assert_eq!(brush.stock(), Stock::EMPTY);
}

#[test]
fn cardinal_face_stock_quotas_exact_one_face_clipped_and_fixed_source_conservation() {
    let mut seed = 0x4598_u64;
    let mut next = |n: u32| {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
        ((seed >> 32) as u32) % (n + 1)
    };
    for i in 0..8192 {
        let mut q = [0; CHANNELS];
        let mut capacity = CELL_CAP;
        for n in &mut q {
            *n = next(capacity);
            capacity -= *n;
        }
        q.rotate_left(i % CHANNELS);
        let source = Stock::new(q).unwrap();
        let mut offers = [0; 4];
        let mut left = source.volume();
        for n in &mut offers {
            *n = next(left);
            left -= *n;
        }
        offers.rotate_left(i % 4);
        let accepted = offers.into_iter().sum::<u32>();
        let mut expected = source;
        let sample = expected.take(accepted);
        let (remain, parts) = split_face_stock(source, offers).unwrap();
        assert_eq!(remain, expected);
        assert_eq!(total(parts), sample.units());
        assert_eq!(parts.map(Stock::volume), offers);
        for d in 0..4 {
            let mut one = [0; 4];
            one[d] = accepted;
            assert_eq!(split_face_stock(source, one).unwrap(), legacy_shrinking(source, one));
        }
    }
    // Partially saturated receiver admits only its ORIGINAL free volume.
    // Every accepted face still owns exactly its amount and no fixed
    // network or non-admitted donor is moved.
    let mut field = Film::empty(3, 3).unwrap();
    let donor_fixed = Stock::new([0, 0, 0, 0, 8180]).unwrap();
    let source = Stock::new([5000, 0, 0, 0, 5000]).unwrap();
    let north_fixed = Stock::new([0, 0, 0, 0, CELL_CAP - 1]).unwrap();
    let blocked = Cell::new(Stock::new([0, 123, 0, 0, 321]).unwrap(), Stock::EMPTY).unwrap();
    field.cells[4] = Cell::new(source, donor_fixed).unwrap();
    field.cells[1] = Cell::new(Stock::EMPTY, north_fixed).unwrap();
    field.cells[3] = blocked;
    let mut brush = BrushLoad::empty(32).unwrap();
    let before = field.totals(&brush);
    let contact = Contact {
        writable: &[false, true, false, false, true, true, false, true, false],
        touch: &[0, 0, 0, 0, ONE, 0, 0, 0, 0],
        motion: Motion { x: 0, y: -(ONE as i16) },
    };
    let report = field.step(&mut brush, contact, Rates { drag: ONE, leveling: ONE, ..Rates::default() }).unwrap();
    assert!(report.moved > 1);
    assert_eq!(field.cells[1].height(), CELL_CAP);
    let mut expected = source;
    let accepted = expected.take(report.moved as u32);
    assert_eq!(field.cells[4].mobile(), expected);
    let mut got = [0; CHANNELS];
    for i in [1, 5, 7] {
        for (v, n) in got.iter_mut().zip(field.cells[i].mobile().units()) {
            *v += n;
        }
    }
    assert_eq!(got, accepted.units());
    assert_eq!(field.cells[4].fixed(), donor_fixed);
    assert_eq!(field.cells[1].fixed(), north_fixed);
    assert_eq!(field.cells[3], blocked);
    assert_eq!(field.totals(&brush), before);
}
