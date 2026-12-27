//! A layer's store (what a brush keeps with a layer between strokes, see the canvas's
//! `LayerStore`) as an artwork keeps it: `layers/<id>.store`, beside the layer's pixels.
//!
//! The file, little-endian: `PCSTORE\0`, its version (u32, [`VERSION`]), the store's kind (u32), the
//! canvas's width and height (u32 each), the hash of the layer's pixels it was saved with (u64, see
//! `project::pixels_hash`), how many planes (u32), then each plane: its length (u32) and a PNG of
//! its premultiplied RGBA8 pixels. Written whole beside its name and put in place with the rest of
//! a save. Read leniently: a file that doesn't hold up (cut short, of a later version, another size
//! or kind, a plane that can't be read) or that was saved with other pixels than the layer has now
//! (a save cut short between the two) is no store, and the layer's paint has dried as it shows.

use menrva_engine::document::LayerId;
use menrva_engine::material_binding::{BlobKind, BlobRef, MaterialBinding};
use sha2::{Digest, Sha256};
use std::sync::Arc;

use crate::MobileError;

const MAGIC: &[u8; 8] = b"PCSTORE\0";
pub(crate) const VERSION: u32 = 1;
const MATERIAL_VERSION: u32 = 2;
const BOUND_VERSION: u32 = 3;
const MATERIAL_MAX_FILE: usize = 64 * 1024 * 1024;

/// A store read from its file: its kind, the hash of the layer's pixels it goes with, and its
/// planes' pixels.
#[derive(Debug, PartialEq)]
pub(crate) struct OpenedStore {
    pub kind: u32,
    pub layer_hash: u64,
    pub planes: Vec<Vec<u8>>,
    pub bound_owner: Option<LayerId>,
    pub material: Option<MaterialBinding>,
}

/// The file of a store of `kind` on a canvas `width` × `height` whose layer's pixels hash to
/// `layer_hash`, its planes' pixels `planes` (premultiplied RGBA8, the canvas's size each).
pub(crate) fn encode(kind: u32, size: (u32, u32), layer_hash: u64, planes: &[Vec<u8>]) -> Result<Vec<u8>, MobileError> {
    encode_inner(kind, size, layer_hash, planes, None)
}
pub(crate) fn encode_bound(
    owner: LayerId,
    size: (u32, u32),
    layer_hash: u64,
    planes: &[Vec<u8>],
    binding: &MaterialBinding,
) -> Result<Vec<u8>, MobileError> {
    encode_inner(menrva_gpu::STORE_OIL_BOUND, size, layer_hash, planes, Some((owner, binding)))
}
fn bound_error() -> MobileError {
    crate::project::file_error(
        crate::message!("saving a layer's store"),
        "invalid or unsupported bound material receipt",
    )
}
fn typed_palette(binding: &MaterialBinding) -> bool {
    binding.validate().is_ok()
        && binding.palette().bytes().is_some_and(|b| crate::spectral_palette::Palette::decode(b).is_ok())
}
/// Exact current raw/owner/revision equality, not just a valid standalone age book.
pub(crate) fn typed_cohort(owner: LayerId, size: (u32, u32), binding: &MaterialBinding, planes: &[Vec<u8>]) -> bool {
    let Some(c) = binding.cohorts() else { return true };
    let Ok(extent) = crate::oil_transport_planes::Extent::new(size.0, size.1) else { return false };
    let Ok(expected) = crate::oil_transport_planes::Owner::new(owner.0, binding.revision(), extent, 1) else {
        return false;
    };
    c.bytes().is_some_and(|body| crate::oil_curing_cohorts::Layer::decode_checked(expected, body, planes).is_ok())
}
fn typed_binding(owner: LayerId, size: (u32, u32), binding: &MaterialBinding, planes: &[Vec<u8>]) -> bool {
    typed_palette(binding) && typed_cohort(owner, size, binding, planes)
}
fn encode_inner(
    kind: u32,
    (width, height): (u32, u32),
    layer_hash: u64,
    planes: &[Vec<u8>],
    bound: Option<(LayerId, &MaterialBinding)>,
) -> Result<Vec<u8>, MobileError> {
    let material = menrva_gpu::is_material_kind(kind);
    let is_bound = kind == menrva_gpu::STORE_OIL_BOUND;
    if is_bound != bound.is_some() || bound.is_some_and(|(owner, b)| !typed_binding(owner, (width, height), b, planes))
    {
        return Err(bound_error());
    }
    if material
        && material_extent(width, height).is_none_or(|pixels| !menrva_gpu::valid_oil_material_planes(planes, pixels))
    {
        return Err(crate::project::file_error(
            crate::message!("saving a layer's store"),
            "invalid material plane payload",
        ));
    }
    let mut out = Vec::new();
    out.extend_from_slice(MAGIC);
    for v in [
        if is_bound {
            BOUND_VERSION
        } else if material {
            MATERIAL_VERSION
        } else {
            VERSION
        },
        kind,
        width,
        height,
    ] {
        out.extend_from_slice(&v.to_le_bytes());
    }
    out.extend_from_slice(&layer_hash.to_le_bytes());
    out.extend_from_slice(&u32::try_from(planes.len()).unwrap_or(u32::MAX).to_le_bytes());
    if let Some((owner, b)) = bound {
        out.extend_from_slice(&owner.0.to_le_bytes());
        out.extend_from_slice(&b.revision().to_le_bytes());
        let palette = b.palette().bytes().ok_or_else(bound_error)?;
        out.extend_from_slice(&(palette.len() as u32).to_le_bytes());
        out.extend_from_slice(&b.palette().id());
        out.extend_from_slice(palette);
        if let Some(c) = b.cohorts() {
            let bytes = c.bytes().ok_or_else(bound_error)?;
            out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            out.extend_from_slice(&c.id());
            out.extend_from_slice(bytes);
        } else {
            out.extend_from_slice(&0u32.to_le_bytes());
        }
        out.extend_from_slice(&b.receipt_id());
    }
    for plane in planes {
        if material {
            out.extend_from_slice(&Sha256::digest(plane));
        }
        let png = crate::project::png_of(width, height, plane)?;
        let len = u32::try_from(png.len())
            .map_err(|e| crate::project::file_error(crate::message!("saving a layer's store"), e))?;
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&png);
    }
    if material && out.len() > MATERIAL_MAX_FILE {
        return Err(crate::project::file_error(
            crate::message!("saving a layer's store"),
            "material store exceeds file bound",
        ));
    }
    Ok(out)
}

/// The store `bytes` hold for a canvas `width` × `height`: none if they don't hold up (see the
/// module) or keep a kind of store there isn't.
pub(crate) fn decode(bytes: &[u8], (width, height): (u32, u32)) -> Option<OpenedStore> {
    let mut at = bytes.strip_prefix(MAGIC.as_slice())?;
    let mut word = || -> Option<u32> {
        let (w, rest) = at.split_first_chunk::<4>()?;
        at = rest;
        Some(u32::from_le_bytes(*w))
    };
    let (version, kind, w, h) = (word()?, word()?, word()?, word()?);
    let material = menrva_gpu::is_material_kind(kind);
    let is_bound = kind == menrva_gpu::STORE_OIL_BOUND;
    if version
        != (if is_bound {
            BOUND_VERSION
        } else if material {
            MATERIAL_VERSION
        } else {
            VERSION
        })
        || (w, h) != (width, height)
    {
        return None;
    }
    if material && (material_extent(w, h).is_none() || bytes.len() > MATERIAL_MAX_FILE) {
        return None;
    }
    let count = menrva_gpu::LayerStore::planes_of(kind);
    let (hash, rest) = at.split_first_chunk::<8>()?;
    at = rest;
    let layer_hash = u64::from_le_bytes(*hash);
    let mut word = || -> Option<u32> {
        let (w, rest) = at.split_first_chunk::<4>()?;
        at = rest;
        Some(u32::from_le_bytes(*w))
    };
    if count == 0 || word()? as usize != count {
        return None;
    }
    let (bound_owner, binding) = if is_bound {
        let (owner, rest) = at.split_first_chunk::<8>()?;
        let (revision, rest) = rest.split_first_chunk::<8>()?;
        let (len, rest) = rest.split_first_chunk::<4>()?;
        let len = u32::from_le_bytes(*len) as usize;
        if len > 544 * 1024 {
            return None;
        }
        let (digest, rest) = rest.split_first_chunk::<32>()?;
        let palette = rest.get(..len)?;
        let rest = rest.get(len..)?;
        let (cohort_len, rest) = rest.split_first_chunk::<4>()?;
        let n = u32::from_le_bytes(*cohort_len) as usize;
        if n > menrva_engine::material_binding::COHORTS_MAX {
            return None;
        }
        let (cohorts, rest) = if n == 0 {
            (None, rest)
        } else {
            let (digest, rest) = rest.split_first_chunk::<32>()?;
            let raw = rest.get(..n)?;
            let rest = rest.get(n..)?;
            let c = BlobRef::from_body(BlobKind::Cohorts, Arc::from(raw)).ok()?;
            if &c.id() != digest {
                return None;
            }
            (Some(c), rest)
        };
        let (receipt, rest) = rest.split_first_chunk::<32>()?;
        at = rest;
        let p = BlobRef::from_body(BlobKind::Palette, Arc::from(palette)).ok()?;
        if &p.id() != digest {
            return None;
        }
        let b = MaterialBinding::new(u64::from_le_bytes(*revision), p, cohorts).ok()?;
        if &b.receipt_id() != receipt || !typed_palette(&b) {
            return None;
        }
        (Some(LayerId(u64::from_le_bytes(*owner))), Some(b))
    } else {
        (None, None)
    };
    let mut planes = Vec::with_capacity(count);
    for _ in 0..count {
        let digest = if material {
            let (digest, rest) = at.split_first_chunk::<32>()?;
            at = rest;
            Some(digest)
        } else {
            None
        };
        let (len, rest) = at.split_first_chunk::<4>()?;
        let len = u32::from_le_bytes(*len) as usize;
        let png = rest.get(..len)?;
        at = rest.get(len..)?;
        let pixels = if let Some(digest) = digest {
            let pixels = material_png(png, width, height)?;
            let actual: [u8; 32] = Sha256::digest(&pixels).into();
            if &actual != digest {
                return None;
            }
            pixels
        } else {
            crate::project::png_pixels(png, width, height).ok()?
        };
        planes.push(pixels);
    }
    if material && (!at.is_empty() || !menrva_gpu::valid_oil_material_planes(&planes, material_extent(w, h)?)) {
        return None;
    }
    if kind == menrva_gpu::STORE_OIL_RELIEF {
        if !at.is_empty()
            || u64::from(width) * u64::from(height) > 2048 * 2048
            || planes.get(1).is_none_or(|p| {
                p.chunks_exact(4).any(|q| {
                    let [r, g, b, a] = q else {
                        return true;
                    };
                    r != a || g != a || b != a
                })
            })
        {
            return None;
        }
    }
    if let Some((owner, b)) = bound_owner.zip(binding.as_ref()) {
        if !typed_cohort(owner, (width, height), b, &planes) {
            return None;
        }
    }
    Some(OpenedStore { kind, layer_hash, planes, bound_owner, material: binding })
}

fn material_extent(w: u32, h: u32) -> Option<usize> {
    (w > 0 && h > 0 && w <= 1024 && h <= 1024).then(|| w as usize * h as usize)
}

/// Fully decode exact opaque data. Unlike a damaged ordinary illustration,
/// material cannot fill unknown rows with zero: that would discard pigment.
fn material_png(bytes: &[u8], w: u32, h: u32) -> Option<Vec<u8>> {
    let size = material_extent(w, h)?.checked_mul(4)?;
    if !bytes.ends_with(&[0, 0, 0, 0, b'I', b'E', b'N', b'D', 0xae, 0x42, 0x60, 0x82]) {
        return None;
    }
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info().ok()?;
    let info = reader.info();
    if (info.width, info.height) != (w, h)
        || info.interlaced
        || info.animation_control.is_some()
        || reader.output_color_type() != (png::ColorType::Rgba, png::BitDepth::Eight)
        || reader.output_buffer_size() != Some(size)
    {
        return None;
    }
    let mut pixels = vec![0; size];
    let frame = reader.next_frame(&mut pixels).ok()?;
    if frame.buffer_size() != size {
        return None;
    }
    reader.finish().ok()?;
    Some(pixels)
}

pub(crate) fn oil_encoding(doc: &menrva_engine::document::Document) -> bool {
    doc.profile == menrva_engine::profile::Profile::Srgb && doc.icc.is_none()
}
pub(crate) fn is_material_header(bytes: &[u8]) -> bool {
    bytes
        .strip_prefix(MAGIC.as_slice())
        .and_then(|p| p.get(4..8))
        .and_then(|p| <[u8; 4]>::try_from(p).ok())
        .map(u32::from_le_bytes)
        .is_some_and(menrva_gpu::is_material_kind)
}
/// Cheap conservative header check before a pending store is decoded.
pub(crate) fn is_oil_header(bytes: &[u8]) -> bool {
    bytes
        .strip_prefix(MAGIC.as_slice())
        .and_then(|p| p.get(4..8))
        .and_then(|p| <[u8; 4]>::try_from(p).ok())
        .map(u32::from_le_bytes)
        .is_some_and(menrva_gpu::is_oil_kind)
}
impl crate::State {
    /// Oil's encoding requirement belongs to every durable carrier, including material
    /// reachable only through redo, a crop, or an asynchronously opening project.
    pub(crate) fn retains_oil_material(&self) -> bool {
        self.canvas.as_ref().is_some_and(|c| c.has_oil_state())
            || self.pending_stores.iter().any(|(_, bytes)| is_oil_header(bytes))
            || self.crop_undo.as_ref().is_some_and(|(c, _)| c.has_oil_state())
            || self.crop_redo.as_ref().is_some_and(|(c, _, _)| c.has_oil_state())
            || self.opened_crop.as_ref().is_some_and(|c| c.contains_oil())
            || self.opened_history().is_some_and(|h| h.contains_oil())
    }
}

impl crate::CanvasSession {
    /// Read-only export disclosure. Compatible layered packages carry
    /// layer pixels and time-lapse, not native private paint stores or
    /// history. This intentionally also notices retained oil in history,
    /// a crop, or pending opening rather than waiting for a GPU repaint.
    pub fn has_private_oil_material_for_export(&self) -> bool {
        self.shared.lock().retains_oil_material()
    }
}

/// A cheap conservative notice for a closed Gallery artwork. Only the
/// existing 16-byte private store header is needed; never parse or open
/// the large palette, raw planes, or user's history to show a warning.
/// This is NOT a validation/admission of a material receipt.
pub fn saved_artwork_has_oil_store(dir: &str) -> bool {
    use std::io::Read;
    let Ok(entries) = std::fs::read_dir(std::path::Path::new(dir).join("layers")) else {
        return false;
    };
    entries.flatten().any(|entry| {
        if !entry.file_type().is_ok_and(|t| t.is_file()) || entry.path().extension().is_none_or(|x| x != "store") {
            return false;
        }
        let Ok(mut file) = std::fs::File::open(entry.path()) else {
            return false;
        };
        let mut header = [0; 16];
        file.read_exact(&mut header).is_ok() && is_oil_header(&header)
    })
}

/// Where layer `id`'s store is kept in the artwork's folder `dir`.
pub(crate) fn store_path(dir: &std::path::Path, id: LayerId) -> std::path::PathBuf {
    dir.join("layers").join(format!("{}.store", id.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CanvasSession;
    use menrva_engine::view::View;

    #[test]
    fn compatible_export_disclosure_only_reads_current_oil_store_headers() {
        let root = std::env::temp_dir().join(format!("procraft-oil-export-notice-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let layers = root.join("layers");
        std::fs::create_dir_all(&layers).unwrap();
        let path = root.to_string_lossy();
        let header = |kind: u32| {
            let mut b = MAGIC.to_vec();
            b.extend_from_slice(&VERSION.to_le_bytes());
            b.extend_from_slice(&kind.to_le_bytes());
            b
        };
        std::fs::write(layers.join("unrelated.store"), header(menrva_gpu::STORE_LIT)).unwrap();
        std::fs::write(layers.join("truncated.store"), MAGIC).unwrap();
        std::fs::write(layers.join("not-a-store.png"), header(menrva_gpu::STORE_OIL_MATERIAL)).unwrap();
        assert!(!saved_artwork_has_oil_store(&path));
        for kind in [menrva_gpu::STORE_OIL_RELIEF, menrva_gpu::STORE_OIL_MATERIAL, menrva_gpu::STORE_OIL_BOUND] {
            // Header-only fixture proves conservative warning eligibility;
            // it is deliberately NOT a valid restorable artistic store.
            let oil = layers.join("oil.store");
            std::fs::write(&oil, header(kind)).unwrap();
            assert!(saved_artwork_has_oil_store(&path));
            std::fs::remove_file(oil).unwrap();
            assert!(!saved_artwork_has_oil_store(&path));
        }
        assert!(!CanvasSession::new(16, 16).has_private_oil_material_for_export());
        std::fs::remove_dir_all(&root).unwrap();
    }

    /// A session `side` pixels a side shown on a GPU, as the app shows one.
    fn shown(s: &CanvasSession, gpu: &menrva_gpu::Gpu, side: u32) {
        let mut st = s.shared.lock();
        st.window_size = (side, side);
        st.view = Some(View::fit((side, side), (side, side)));
        st.gpu = Some(gpu.clone());
    }

    /// The store of layer `id` on the canvas of `s` once what is queued is done, with its planes'
    /// pixels.
    fn store_of(s: &CanvasSession, id: LayerId) -> Option<(u32, Vec<Vec<u8>>)> {
        let mut guard = s.shared.lock();
        let st = &mut *guard;
        let (canvas, gpu) = (st.canvas.as_mut()?, st.gpu.as_ref()?);
        canvas.render(gpu, &mut st.doc, None);
        let store = canvas.store(id)?.clone();
        Some((store.kind, store.planes.iter().map(|p| canvas.read_layer(gpu, *p).unwrap()).collect()))
    }

    #[test]
    fn a_layer_s_store_is_saved_with_it_and_opened_again_while_its_pixels_are_as_saved() {
        let Ok(gpu) = menrva_gpu::Gpu::headless() else { return };
        let side = 32;
        let s = CanvasSession::new(side, side);
        shown(&s, &gpu, side);
        s.shared.lock().ensure_canvas();
        let layer = s.shared.lock().doc.current();
        let size = (side * side * 4) as usize;
        let planes = vec![(0..size).map(|i| (i % 251) as u8).collect::<Vec<u8>>(), vec![90; size]];
        {
            let mut guard = s.shared.lock();
            let st = &mut *guard;
            let (canvas, gpu) = (st.canvas.as_mut().unwrap(), st.gpu.as_ref().unwrap());
            assert!(canvas.put_store(gpu, layer, menrva_gpu::STORE_LIT, &planes));
        }
        let dir = std::env::temp_dir().join(format!("procraft-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let folder = dir.to_string_lossy().into_owned();
        s.save(folder.clone()).unwrap();
        assert!(store_path(&dir, layer).exists());
        // opened, as the render thread makes the canvas and as the app's own thread does: as it was
        for threaded in [true, false] {
            let opened = CanvasSession::open(folder.clone()).unwrap();
            shown(&opened, &gpu, side);
            if threaded {
                opened.shared.make_canvas();
            } else {
                opened.shared.lock().ensure_canvas();
            }
            assert_eq!(store_of(&opened, layer), Some((menrva_gpu::STORE_LIT, planes.clone())), "{threaded}");
        }
        // saved again unchanged, its file stays as it is
        let before = std::fs::metadata(store_path(&dir, layer)).and_then(|m| m.modified()).unwrap();
        s.save(folder.clone()).unwrap();
        assert_eq!(std::fs::metadata(store_path(&dir, layer)).and_then(|m| m.modified()).unwrap(), before);
        // the layer's file changed since the store was saved with it: opened without
        let layer_file = dir.join("layers").join(format!("{}.png", layer.0));
        let other: Vec<u8> = vec![255; size];
        crate::project::write_png(&layer_file, side, side, &other, &[]).unwrap();
        let opened = CanvasSession::open(folder.clone()).unwrap();
        shown(&opened, &gpu, side);
        opened.shared.lock().ensure_canvas();
        assert_eq!(store_of(&opened, layer), None);
        // cleared, the paint dries: the next save leaves no store, and undone it comes back
        s.clear_layer();
        assert_eq!(store_of(&s, layer), None);
        s.save(folder.clone()).unwrap();
        assert!(!store_path(&dir, layer).exists());
        s.undo();
        assert_eq!(store_of(&s, layer).map(|(k, _)| k), Some(menrva_gpu::STORE_LIT));
        s.save(folder).unwrap();
        assert!(store_path(&dir, layer).exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_store_comes_back_as_it_was_kept_and_none_that_does_not_hold_up() {
        let (w, h) = (3, 2);
        let planes = vec![(0..24).collect::<Vec<u8>>(), vec![7; 24]];
        let bytes = encode(1, (w, h), 0xfeed, &planes).unwrap();
        let back = decode(&bytes, (w, h)).unwrap();
        assert_eq!(
            back,
            OpenedStore { kind: 1, layer_hash: 0xfeed, planes: planes.clone(), bound_owner: None, material: None }
        );
        // another size, a kind there isn't, a later version, cut short: none
        assert!(decode(&bytes, (2, 3)).is_none());
        assert!(decode(&encode(9, (w, h), 1, &planes).unwrap(), (w, h)).is_none());
        let mut later = bytes.clone();
        later[8] = 2;
        assert!(decode(&later, (w, h)).is_none());
        assert!(decode(&bytes[..bytes.len() - 5], (w, h)).is_none());
        assert!(decode(b"PNG", (w, h)).is_none());
        // a plane of another size than the canvas
        let mut small = encode(1, (1, 1), 1, &[vec![1; 4], vec![2; 4]]).unwrap();
        small[16..20].copy_from_slice(&w.to_le_bytes());
        small[20..24].copy_from_slice(&h.to_le_bytes());
        assert!(decode(&small, (w, h)).is_none());
    }
}
