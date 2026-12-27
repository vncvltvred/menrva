//! Independent real GIMP-produced archive through the public native exchange
//! owner. Also provides a small executable native qualification target.
#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]
use menrva_core::openraster;
use menrva_engine::zip::{ZipReader, ZipWriter, crc32};
use std::path::Path;

const GOOD: &[u8] = include_bytes!("fixtures/openraster/gimp-3.0.4-full-canvas.ora");
const BAD: &[u8] = include_bytes!("fixtures/openraster/gimp-3.0.4-offset-inconsistent.ora");
fn png(z: &ZipReader<'_>, n: &str) -> image::RgbaImage {
    image::load_from_memory(&z.read(n).unwrap()).unwrap().into_rgba8()
}
fn replace_chunk(p: &[u8], k: &[u8; 4], data: &[u8]) -> Vec<u8> {
    let mut i = 8;
    loop {
        let n = u32::from_be_bytes(p[i..i + 4].try_into().unwrap()) as usize;
        if &p[i + 4..i + 8] == k {
            let mut chunk = Vec::new();
            chunk.extend_from_slice(&(data.len() as u32).to_be_bytes());
            chunk.extend_from_slice(k);
            chunk.extend_from_slice(data);
            let crc = crc32(&chunk[4..]);
            chunk.extend_from_slice(&crc.to_be_bytes());
            let mut out = p[..i].to_vec();
            out.extend_from_slice(&chunk);
            out.extend_from_slice(&p[i + 12 + n..]);
            return out;
        }
        i += 12 + n;
    }
}
fn altered(path: &Path, name: &str, data: &[u8]) {
    let input = ZipReader::new(GOOD).unwrap();
    let mut z = ZipWriter::new();
    z.add_aligned("mimetype", b"image/openraster", 1);
    for n in input.names().filter(|n| *n != "mimetype") {
        if n == name {
            z.add(n, data);
        } else {
            z.add(n, &input.read(n).unwrap());
        }
    }
    std::fs::write(path, z.finish()).unwrap();
}
#[test]
fn actual_gimp_public_native_exchange_and_negative_metadata() {
    let dir = std::env::temp_dir().join(format!("procraft-gimp-exchange-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    let good = dir.join("real.ora");
    let bad = dir.join("inconsistent.ora");
    std::fs::write(&good, GOOD).unwrap();
    std::fs::write(&bad, BAD).unwrap();
    let session = openraster::open(&good, "GIMP").unwrap();
    assert!(session.prepare_offscreen(), "actual native GPU required");
    let output = dir.join("export.ora");
    session.export_openraster(output.to_string_lossy().into_owned()).unwrap();
    let z = ZipReader::open(&output).unwrap();
    let xml = z.read("stack.xml").unwrap();
    let x = roxmltree::Document::parse(std::str::from_utf8(&xml).unwrap()).unwrap();
    let names: Vec<_> = x.descendants().filter(|n| n.has_tag_name("layer")).collect();
    assert_eq!(names.len(), 2);
    let get = |name| {
        let layer = names.iter().find(|n| n.attribute("name") == Some(name)).unwrap();
        png(&z, layer.attribute("src").unwrap())
    };
    let red = get("Rouge – étude");
    let blue = get("Blue test");
    let merged = png(&z, "mergedimage.png");
    assert_eq!(red.dimensions(), (16, 12));
    assert_eq!(blue.dimensions(), (16, 12));
    assert_eq!(merged.dimensions(), (16, 12));
    for y in 0..12 {
        for x in 0..16 {
            let r = if (1..7).contains(&x) && (1..7).contains(&y) { [255, 0, 0, 255] } else { [0; 4] };
            let b = if (8..12).contains(&x) && (2..6).contains(&y) { [0, 0, 255, 255] } else { [0; 4] };
            assert_eq!(red.get_pixel(x, y).0, r);
            assert_eq!(blue.get_pixel(x, y).0, b);
            assert_eq!(merged.get_pixel(x, y).0, if b[3] > 0 { b } else { r });
        }
    }
    drop(z);
    drop(session);
    assert!(openraster::open(&bad, "inconsistent").is_err());
    let source = ZipReader::new(GOOD).unwrap();
    let layer = source.read("data/000.png").unwrap();
    let changed = dir.join("changed.ora");
    altered(&changed, "data/000.png", &replace_chunk(&layer, b"bKGD", &[0, 42, 0, 3, 0, 19]));
    let alternative = openraster::open(&changed, "suggested ground").unwrap();
    assert!(alternative.prepare_offscreen());
    let check = dir.join("changed-export.ora");
    alternative.export_openraster(check.to_string_lossy().into_owned()).unwrap();
    drop(alternative);
    assert_eq!(png(&ZipReader::open(&check).unwrap(), "mergedimage.png"), merged);
    for (k, data) in [
        (b"bKGD", &[1, 0, 0, 0, 0, 0][..]),
        (b"bKGD", &[0, 0][..]),
        (b"eXIf", &b"II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0"[..]),
        (b"gAMA", &[0, 0, 0, 1][..]),
    ] {
        altered(&changed, "data/000.png", &replace_chunk(&layer, k, data));
        assert!(openraster::open(&changed, "unsupported").is_err());
    }
    let xml = String::from_utf8(source.read("stack.xml").unwrap()).unwrap();
    let grouped = xml
        .replacen("<stack>", "<stack><stack name=\"Ambiguous legacy group\" composite-op=\"svg:src-over\">", 1)
        .replacen("</stack>", "</stack></stack>", 1);
    altered(&changed, "stack.xml", grouped.as_bytes());
    assert!(openraster::open(&changed, "ambiguous legacy group").is_err());
    let versioned = grouped.replacen("<image ", "<image version=\"0.0.6\" ", 1).replacen(
        "name=\"Ambiguous legacy group\"",
        "name=\"Versioned isolated group\" isolation=\"isolate\"",
        1,
    );
    altered(&changed, "stack.xml", versioned.as_bytes());
    assert!(openraster::open(&changed, "versioned isolated").is_ok());
    let nonzero = xml.replacen("x=\"0\"", "x=\"1\"", 1);
    altered(&changed, "stack.xml", nonzero.as_bytes());
    assert!(openraster::open(&changed, "legacy nonzero offset").is_err());
    let small = ZipReader::new(BAD).unwrap().read("data/000.png").unwrap();
    altered(&changed, "data/000.png", &small);
    assert!(openraster::open(&changed, "legacy small layer").is_err());
    let xml = xml.replace("<image ", "<image version=\"9\" ");
    altered(&changed, "stack.xml", xml.as_bytes());
    assert!(openraster::open(&changed, "unknown version").is_err());
    assert_eq!(std::fs::read(&good).unwrap(), GOOD);
    assert_eq!(std::fs::read(&bad).unwrap(), BAD);
    std::fs::remove_dir_all(dir).unwrap();
    eprintln!(
        "GIMP PUBLIC NATIVE EXCHANGE EXECUTED: every exported layer/composite pixel, unchanged source, background metadata and explicit refusals"
    );
}
