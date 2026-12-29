//! Bounded explicit material-region transaction, separate from the legacy
//! smudge relief store. Raw data is opaque RGBA8, never blended/sampled.
//! Mathematical pigment admission and display synthesis belong to the
//! caller; this owner validates quantities and commits their exact bytes.
use super::store::PLANE_IDS;
use super::{Canvas, LAYER_FORMAT, LayerGpu, LayerStore, Snapshot, Step, copy_at, extent, texture_descriptor};
use crate::{Gpu, GpuError};
use menrva_engine::{
    document::{Document, LayerId, LayerKind},
    geom::IRect,
};

pub const STORE_OIL_MATERIAL: u32 = 3;
pub const STORE_OIL_BOUND: u32 = 4;
pub fn is_material_kind(kind: u32) -> bool {
    matches!(kind, STORE_OIL_MATERIAL | STORE_OIL_BOUND)
}
use menrva_engine::material_binding::{BlobTable, MaterialBinding};
pub const OIL_MATERIAL_PLANES: usize = 7;
pub const OIL_MATERIAL_MAX_PIXELS: usize = 1024 * 1024;
pub fn is_oil_kind(kind: u32) -> bool {
    matches!(kind, super::STORE_OIL_RELIEF | STORE_OIL_MATERIAL | STORE_OIL_BOUND)
}
fn fail(why: &str) -> GpuError {
    GpuError::Failed(why.to_owned())
}
fn invalid_material_owner() -> GpuError {
    fail("Invalid, stale or busy oil material region owner")
}

/// Actual semantic cause, supplied by the core owner rather than inferred
/// from equal raw bytes. A net same-tick material exchange may be metadata-only.
#[derive(Clone, Copy)]
enum OilMaterialEvent {
    Edit,
    Time,
}
impl OilMaterialEvent {
    fn name(self) -> &'static str {
        match self {
            Self::Edit => "Oil material edit",
            Self::Time => "Oil material time",
        }
    }
}

/// The seven plane RGB triples concatenate to 21 bytes per cell:
/// [mobile0 LE16,fixed0 LE16,...,mobile4 LE16,fixed4 LE16,reserved0].
/// Every alpha is 255, including empty cells. No inference from display RGB.
pub fn valid_oil_material_planes(planes: &[Vec<u8>], pixels: usize) -> bool {
    if pixels == 0 || pixels > OIL_MATERIAL_MAX_PIXELS || planes.len() != OIL_MATERIAL_PLANES {
        return false;
    }
    let Some(bytes) = pixels.checked_mul(4) else { return false };
    if planes.iter().any(|p| p.len() != bytes) {
        return false;
    }
    for i in 0..pixels {
        let mut raw = [0u8; 21];
        for (p, rgb) in planes.iter().zip(raw.as_chunks_mut::<3>().0) {
            let Some(&[r, g, b, 255]) = p.get(4 * i..4 * i + 4) else { return false };
            *rgb = [r, g, b];
        }
        let [data @ .., reserved] = raw;
        let sum = data.as_chunks::<2>().0.iter().map(|p| u32::from(u16::from_le_bytes(*p))).sum::<u32>();
        if reserved != 0 || sum > 65535 {
            return false;
        }
    }
    true
}
fn valid_visible(visible: &[u8], pixels: usize) -> bool {
    pixels.checked_mul(4) == Some(visible.len())
        && visible.as_chunks::<4>().0.iter().all(|&[r, g, b, a]| r <= a && g <= a && b <= a)
}
fn visible_matches_empty(visible: &[u8], planes: &[Vec<u8>]) -> bool {
    visible.as_chunks::<4>().0.iter().enumerate().all(|(i, &[_, _, _, a])| {
        a == 0 || planes.iter().any(|p| p.get(4 * i..4 * i + 3).is_some_and(|rgb| rgb.iter().any(|&v| v != 0)))
    })
}
fn gpu_layer(gpu: &Gpu, w: u32, h: u32, material: bool) -> LayerGpu {
    // The visible layer retains all ordinary layer texture usage flags so
    // future normal editing after explicit flatten is still legal.
    // Data textures can later enter the generic spare pool. Retain the actual
    // layer usage flags, notably storage-binding on capable wet GPU paths.
    let mut desc = texture_descriptor(gpu, "layer", w, h, LAYER_FORMAT);
    if material {
        desc.label = Some("oil material stage");
        #[cfg(test)]
        if super::tests::fails("oil material stage") {
            desc.size.width = gpu.device.limits().max_texture_dimension_2d + 1;
        }
    }
    let t = gpu.texture(&desc);
    let view = t.create_view(&wgpu::TextureViewDescriptor::default());
    LayerGpu { texture: t, view }
}
#[cfg(test)]
thread_local! {
    // Actual bytes handed to the private material upload owner by this thread.
    static MATERIAL_UPLOAD_BYTES:std::cell::Cell<u64>=const{std::cell::Cell::new(0)};
}
fn write(gpu: &Gpu, t: &wgpu::Texture, r: IRect, b: &[u8]) {
    #[cfg(test)]
    MATERIAL_UPLOAD_BYTES.with(|n| n.set(n.get() + b.len() as u64));
    gpu.queue.write_texture(
        copy_at(t, r.x0, r.y0),
        b,
        wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(r.width() * 4), rows_per_image: Some(r.height()) },
        extent(r.width(), r.height()),
    );
}
struct Staged {
    id: LayerId,
    new: LayerGpu,
    old: Option<wgpu::Texture>,
}

/// Exact raw bytes captured from one actual material layer, bound to all of
/// its layer/plane versions and a checked rectangle. Only Canvas constructs
/// this witness. It is not a mutable buffer or authorization to change material.
pub struct OilMaterialRead {
    canvas: u64,
    owner: LayerId,
    version: u64,
    rect: IRect,
    kind: u32,
    binding: Option<MaterialBinding>,
    ids: Vec<LayerId>,
    versions: Vec<u64>,
    raw: Vec<Vec<u8>>,
}

impl OilMaterialRead {
    /// The actual raw material region in canonical plane order, read-only.
    pub fn planes(&self) -> &[Vec<u8>] {
        &self.raw
    }

    fn current(&self, c: &Canvas, owner: LayerId, rect: IRect) -> bool {
        self.canvas == c.id()
            && self.owner == owner
            && self.version == c.layer_version(owner)
            && self.rect.intersect(rect) == rect
            && !rect.is_empty()
            && c.store(owner).is_some_and(|s| s.kind == self.kind && s.planes == self.ids && s.material == self.binding)
            && self.ids.iter().map(|&id| c.layer_version(id)).eq(self.versions.iter().copied())
    }

    /// Compare every raw byte in the strictly contained destination rectangle,
    /// without allocating a second cropped image. Caller checks current first.
    fn same(&self, rect: IRect, planes: &[Vec<u8>]) -> bool {
        if planes.len() != self.raw.len() {
            return false;
        }
        let x = (rect.x0 - self.rect.x0) as usize;
        let y = (rect.y0 - self.rect.y0) as usize;
        let stride = self.rect.width() as usize * 4;
        let row = rect.width() as usize * 4;
        self.raw.iter().zip(planes).all(|(old, new)| {
            new.chunks_exact(row).enumerate().all(|(i, n)| {
                let start = (y + i) * stride + x * 4;
                old.get(start..start + row) == Some(n)
            })
        })
    }
}

#[cfg(test)]
thread_local! {
    // Only the duplicate commit-side comparison reads, not original capture.
    static COMPARE_READS:std::cell::Cell<usize>=const{std::cell::Cell::new(0)};
}
fn compare_read() {
    #[cfg(test)]
    COMPARE_READS.with(|n| n.set(n.get() + 1));
}

impl Canvas {
    /// Internal raw planes are not general drawable/image layer IDs. A
    /// historical-only owner still owns its data until the history expires.
    pub(super) fn oil_material_reserved_plane(&self, id: LayerId) -> bool {
        let holds = |s: &LayerStore| is_material_kind(s.kind) && s.planes.contains(&id);
        self.stores.values().any(holds)
            || self
                .undo
                .iter()
                .chain(&self.redo)
                .any(|step| step.stores.iter().any(|(_, s)| s.as_ref().is_some_and(holds)))
    }
    fn check_material_metadata_budget(&self, next: &MaterialBinding) -> Result<(), GpuError> {
        // Conservative over all current+undo+redo snapshots; a repeated
        // palette Arc counts once, independent cohort states each count.
        // Core additionally accounts other-side crop metadata before save.
        let mut table = BlobTable::default();
        let stores = self.stores.values().chain(
            self.undo.iter().chain(&self.redo).flat_map(|step| step.stores.iter().filter_map(|(_, s)| s.as_ref())),
        );
        for s in stores {
            if let Some(b) = &s.material {
                table.add_binding(b).map_err(|e| GpuError::Failed(e.to_string()))?;
            }
        }
        table.add_binding(next).map_err(|e| GpuError::Failed(e.to_string()))
    }
    fn oil_material_plane_ids(&self) -> Result<Vec<LayerId>, GpuError> {
        let end = self
            .next_plane
            .checked_add(OIL_MATERIAL_PLANES as u64)
            .filter(|&v| v < PLANE_IDS)
            .ok_or_else(|| fail("Material plane IDs exhausted"))?;
        let ids: Vec<LayerId> = (self.next_plane + 1..=end).map(|v| LayerId(PLANE_IDS + v)).collect();
        // Do not allow malformed prior history to reuse an actual plane ID.
        if ids.iter().any(|id| {
            self.layers.contains_key(id)
                || self.parked.contains_key(id)
                || self.stores.values().any(|s| s.planes.contains(id))
                || self.undo.iter().chain(&self.redo).any(|step| {
                    step.pixels.iter().any(|p| p.layer == *id)
                        || step.stores.iter().any(|(_, s)| s.as_ref().is_some_and(|s| s.planes.contains(id)))
                })
        }) {
            return Err(fail("Material plane ID already owned"));
        }
        Ok(ids)
    }
    /// Opening a saved kind3 store, not an undo step. Exact raw payload
    /// validated before any live ownership changes. All textures allocated
    /// and uploaded privately first; failure leaves previous store intact.
    pub(super) fn put_oil_material_store(&mut self, gpu: &Gpu, layer: LayerId, planes: &[Vec<u8>]) -> bool {
        self.put_material_store(gpu, layer, planes, None)
    }
    /// Core has already decoded the actual typed canonical palette and, if
    /// enabled, exact cohort owner. GPU additionally checks opaque metadata
    /// binding and atomically stages raw planes.
    pub fn put_bound_oil_material_store(
        &mut self,
        gpu: &Gpu,
        layer: LayerId,
        planes: &[Vec<u8>],
        binding: MaterialBinding,
    ) -> bool {
        self.put_material_store(gpu, layer, planes, Some(binding))
    }
    fn put_material_store(
        &mut self,
        gpu: &Gpu,
        layer: LayerId,
        planes: &[Vec<u8>],
        material: Option<MaterialBinding>,
    ) -> bool {
        if material.as_ref().is_some_and(|b| b.validate().is_err()) {
            return false;
        }
        let kind = if material.is_some() { STORE_OIL_BOUND } else { STORE_OIL_MATERIAL };
        let n = self.full().area() as usize;
        if !(self.layers.contains_key(&layer) || self.parked.contains_key(&layer))
            || self.full().width() > 1024
            || self.full().height() > 1024
            || !valid_oil_material_planes(planes, n)
            || self
                .read_layer(gpu, layer)
                .ok()
                .is_none_or(|v| !valid_visible(&v, n) || !visible_matches_empty(&v, planes))
            || self.stores.contains_key(&layer)
            || self.stores.iter().any(|(id, s)| *id != layer && is_oil_kind(s.kind))
        {
            return false;
        }
        let Ok(ids) = self.oil_material_plane_ids() else { return false };
        let (w, h) = self.size();
        let full = self.full();
        let Ok(made) = gpu.checked(|| {
            let mut made = Vec::with_capacity(OIL_MATERIAL_PLANES);
            for bytes in planes {
                let g = gpu_layer(gpu, w, h, true);
                write(gpu, &g.texture, full, bytes);
                made.push(g);
            }
            made
        }) else {
            return false;
        };
        self.next_plane += OIL_MATERIAL_PLANES as u64;
        for (&id, g) in ids.iter().zip(made) {
            self.layers.insert(id, g);
            self.touched(id);
        }
        self.stores.insert(layer, LayerStore { kind, planes: ids, material });
        self.touched(layer);
        self.invalidate();
        true
    }

    /// Capture exact raw material bytes and immutable source identity once.
    /// A later witnessed commit may skip reading the same bytes again; if
    /// any owner, plane version or rectangle changed, that commit refuses.
    pub fn read_oil_material_region(
        &self,
        gpu: &Gpu,
        owner: LayerId,
        rect: IRect,
    ) -> Result<OilMaterialRead, GpuError> {
        self.read_material_region(gpu, owner, rect, STORE_OIL_MATERIAL, None)
    }

    /// Same exact witness for a retained kind4 owner. The expected binding
    /// must equal the actual complete live descriptor (including age body).
    /// The saved owner already validates/hydrates that descriptor at admission;
    /// this method never accepts an unresolved substitute or rebinding.
    pub fn read_bound_oil_material_region(
        &self,
        gpu: &Gpu,
        owner: LayerId,
        rect: IRect,
        expected: &MaterialBinding,
    ) -> Result<OilMaterialRead, GpuError> {
        self.read_material_region(gpu, owner, rect, STORE_OIL_BOUND, Some(expected))
    }
    fn read_material_region(
        &self,
        gpu: &Gpu,
        owner: LayerId,
        rect: IRect,
        kind: u32,
        expected: Option<&MaterialBinding>,
    ) -> Result<OilMaterialRead, GpuError> {
        if gpu.is_lost()
            || rect.is_empty()
            || rect.intersect(self.full()) != rect
            || self.full().width() > 1024
            || self.full().height() > 1024
            || self.full().area() > OIL_MATERIAL_MAX_PIXELS as u64
            || !self.ops.is_empty()
            || self.active.is_some()
            || self.smudge.is_some()
            || self.held.is_some()
        {
            return Err(fail("Invalid or busy oil material source"));
        }
        let s = self
            .store(owner)
            .filter(|s| s.kind == kind && s.planes.len() == OIL_MATERIAL_PLANES && s.material.as_ref() == expected)
            .ok_or_else(|| fail("No current oil material source or bound descriptor mismatch"))?;
        let ids = s.planes.clone();
        let versions = ids.iter().map(|&id| self.layer_version(id)).collect();
        let reads =
            ids.iter().map(|&id| self.start_reading_layer_part(gpu, id, rect)).collect::<Result<Vec<_>, _>>()?;
        let raw = reads.into_iter().map(|r| r.pixels()).collect::<Result<Vec<_>, _>>()?;
        let bytes = rect.area() as usize * 4;
        if raw.len() != OIL_MATERIAL_PLANES || raw.iter().any(|p| p.len() != bytes) {
            return Err(fail("Invalid captured oil material plane lengths"));
        }
        // Kind3 retains its prior complete raw validation here. For kind4
        // this receipt proves exact byte identity only: core still validates
        // every ROI (Region::new), or every full cell against the age book,
        // or the full setting owner, before constructing any successor.
        // Avoid a redundant whole-image decode ahead of that streaming check.
        if kind == STORE_OIL_MATERIAL && !valid_oil_material_planes(&raw, rect.area() as usize) {
            return Err(fail("Invalid captured oil material planes"));
        }
        Ok(OilMaterialRead {
            canvas: self.id(),
            owner,
            version: self.layer_version(owner),
            rect,
            kind,
            binding: s.material.clone(),
            ids,
            versions,
            raw,
        })
    }

    /// Actual explicit material transaction. Caller supplies the exact
    /// source canvas/layer revision from which its region was calculated.
    /// Ok(false) means the bytes were already identical, no new step.
    /// Any invalid/stale input is Err before a live write. GPU work is
    /// performed against private replacement textures under checked(), then
    /// installed together. This whole-texture pilot prioritizes rollback;
    /// history budgets count the old full textures, size is firmly bounded.
    /// First admission uses a truly empty ordinary paint layer, not a
    /// reconstructed approximation of previously painted RGB.
    #[allow(clippy::too_many_arguments)]
    pub fn commit_oil_material_region(
        &mut self,
        gpu: &Gpu,
        doc: &Document,
        layer: LayerId,
        expected_canvas: u64,
        expected_version: u64,
        rect: IRect,
        visible: &[u8],
        planes: &[Vec<u8>],
    ) -> Result<bool, GpuError> {
        self.commit_oil_material_region_inner(
            gpu,
            doc,
            layer,
            expected_canvas,
            expected_version,
            rect,
            visible,
            planes,
            None,
            None,
            OilMaterialEvent::Edit,
        )
    }
    /// Explicit kind4 transaction; typed source owners belong to core.
    #[allow(clippy::too_many_arguments)]
    pub fn commit_bound_oil_material_region(
        &mut self,
        gpu: &Gpu,
        doc: &Document,
        layer: LayerId,
        expected_canvas: u64,
        expected_version: u64,
        rect: IRect,
        visible: &[u8],
        planes: &[Vec<u8>],
        material: MaterialBinding,
    ) -> Result<bool, GpuError> {
        self.commit_oil_material_region_inner(
            gpu,
            doc,
            layer,
            expected_canvas,
            expected_version,
            rect,
            visible,
            planes,
            None,
            Some(material),
            OilMaterialEvent::Edit,
        )
    }

    /// Bound transaction using the exact prior source read. Receipt binds both
    /// raw plane versions and the prior palette/cohort descriptor. The successor,
    /// metadata budget, byte validation, history and checked private staging
    /// remain exactly the same as for the unwitnessed entry.
    #[allow(clippy::too_many_arguments)]
    pub fn commit_bound_oil_material_region_from_read(
        &mut self,
        gpu: &Gpu,
        doc: &Document,
        layer: LayerId,
        expected_canvas: u64,
        expected_version: u64,
        rect: IRect,
        visible: &[u8],
        planes: &[Vec<u8>],
        material: MaterialBinding,
        source: &OilMaterialRead,
    ) -> Result<bool, GpuError> {
        self.commit_oil_material_region_inner(
            gpu,
            doc,
            layer,
            expected_canvas,
            expected_version,
            rect,
            visible,
            planes,
            Some(source),
            Some(material),
            OilMaterialEvent::Edit,
        )
    }

    /// Explicit witnessed model-time successor. Only the chronological core
    /// owner computes elapsed model time. Equal pixel bytes alone never
    /// identify a time advance; unchanged-stock paint turnover is an edit.
    #[allow(clippy::too_many_arguments)]
    pub fn commit_bound_oil_material_time_region_from_read(
        &mut self,
        gpu: &Gpu,
        doc: &Document,
        layer: LayerId,
        expected_canvas: u64,
        expected_version: u64,
        rect: IRect,
        visible: &[u8],
        planes: &[Vec<u8>],
        material: MaterialBinding,
        source: &OilMaterialRead,
    ) -> Result<bool, GpuError> {
        if material.cohorts().is_none() || source.binding.as_ref().is_none_or(|b| b.cohorts().is_none()) {
            return Err(invalid_material_owner());
        }
        self.commit_oil_material_region_inner(
            gpu,
            doc,
            layer,
            expected_canvas,
            expected_version,
            rect,
            visible,
            planes,
            Some(source),
            Some(material),
            OilMaterialEvent::Time,
        )
    }

    /// Same material transaction, with an exact earlier read of this current
    /// owner. Source proof can only remove a redundant byte comparison; all
    /// ordinary validation, private GPU staging and history rules still run.
    #[allow(clippy::too_many_arguments)]
    pub fn commit_oil_material_region_from_read(
        &mut self,
        gpu: &Gpu,
        doc: &Document,
        layer: LayerId,
        expected_canvas: u64,
        expected_version: u64,
        rect: IRect,
        visible: &[u8],
        planes: &[Vec<u8>],
        source: &OilMaterialRead,
    ) -> Result<bool, GpuError> {
        self.commit_oil_material_region_inner(
            gpu,
            doc,
            layer,
            expected_canvas,
            expected_version,
            rect,
            visible,
            planes,
            Some(source),
            None,
            OilMaterialEvent::Edit,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn commit_oil_material_region_inner(
        &mut self,
        gpu: &Gpu,
        doc: &Document,
        layer: LayerId,
        expected_canvas: u64,
        expected_version: u64,
        rect: IRect,
        visible: &[u8],
        planes: &[Vec<u8>],
        source: Option<&OilMaterialRead>,
        material: Option<MaterialBinding>,
        event: OilMaterialEvent,
    ) -> Result<bool, GpuError> {
        let kind = if material.is_some() { STORE_OIL_BOUND } else { STORE_OIL_MATERIAL };
        let full = self.full();
        let n = rect.area() as usize;
        if expected_canvas != self.id()
            || expected_version != self.layer_version(layer)
            || (doc.width(), doc.height()) != self.size()
            || doc.current() != layer
            || !super::store::oil_document(doc)
            || full.width() > 1024
            || full.height() > 1024
            || full.area() > OIL_MATERIAL_MAX_PIXELS as u64
            || rect.is_empty()
            || rect.intersect(full) != rect
            || !valid_visible(visible, n)
            || !valid_oil_material_planes(planes, n)
            || !visible_matches_empty(visible, planes)
            || doc.is_locked(layer)
            || doc.unseen(layer).is_some()
            || doc.layer(layer).is_none_or(|l| l.kind != LayerKind::Paint || l.drawn_from_data() || l.alpha_lock)
            || !self.ops.is_empty()
            || self.active.is_some()
            || self.smudge.is_some()
            || self.held.is_some()
            || self.transforming.is_some()
            || !self.transform_more.is_empty()
            || self.pencil.is_some()
            || self.liquify.is_some()
            || self.fill_preview.is_some()
            || self.has_selection()
            || self.mark.is_some()
            || self.relaying
            || self.catching_up
            || self.stores.iter().any(|(id, s)| *id != layer && is_oil_kind(s.kind))
        {
            return Err(invalid_material_owner());
        }
        let existing = self.stores.get(&layer).cloned();
        let fresh = existing.is_none();
        if source.is_some_and(|s| fresh || s.kind != kind || !s.current(self, layer, rect)) {
            return Err(fail("Stale or mismatched oil material source receipt"));
        }
        if existing.as_ref().is_some_and(|s| s.kind != kind || s.planes.len() != OIL_MATERIAL_PLANES) {
            return Err(fail("Selected paint layer carries another store"));
        }
        if let Some(next) = &material {
            next.validate().map_err(|e| GpuError::Failed(e.to_string()))?;
            if let Some(old) = &existing {
                let prior = old.material.as_ref().ok_or_else(|| fail("Material carrier has no binding"))?;
                next.successor_of(prior).map_err(|e| GpuError::Failed(e.to_string()))?;
                // An aged book may not be invented on already deposited
                // palette-only material. A first complete cohort owner must
                // be attached at genuine blank admission or on an empty field.
                if prior.cohorts().is_none() && next.cohorts().is_some() {
                    for &id in &old.planes {
                        let raw = self.read_layer(gpu, id)?;
                        let (pixels, remainder) = raw.as_chunks::<4>();
                        if !remainder.is_empty() || pixels.iter().any(|&[r, g, b, _]| [r, g, b] != [0; 3]) {
                            return Err(fail("Cannot infer age for previously deposited material"));
                        }
                    }
                }
            } else if next.revision() != 1 {
                return Err(fail("Fresh bound material must begin at revision one"));
            }
            self.check_material_metadata_budget(next)?;
        }
        if fresh {
            if doc.layer(layer).is_some_and(|l| l.outside.is_some()) {
                return Err(fail("Oil material requires a blank layer without retained off-canvas paint"));
            }
            if self.read_layer(gpu, layer)?.iter().any(|&v| v != 0) {
                return Err(fail("Oil material requires an actually blank layer"));
            }
        }
        let ids = if let Some(s) = &existing { s.planes.clone() } else { self.oil_material_plane_ids()? };
        let all: Vec<_> = std::iter::once(layer).chain(ids.iter().copied()).collect();
        let mut unique = std::collections::HashSet::with_capacity(all.len());
        if all.iter().any(|id| !unique.insert(*id)) {
            return Err(fail("Aliased material plane"));
        }
        let same = if fresh {
            // A blank click is not a store or a history entry.
            if visible.iter().all(|&v| v == 0)
                && planes.iter().all(|p| {
                    let (pixels, remainder) = p.as_chunks::<4>();
                    remainder.is_empty() && pixels.iter().all(|&[r, g, b, _]| [r, g, b] == [0; 3])
                })
            {
                return Ok(false);
            }
            false
        } else if let Some(source) = source {
            // Raw inequality proves a material change even when visible
            // colour has not changed. The exact source witness removes the
            // redundant seven raw readbacks and, in this case, the visible read.
            if source.same(rect, planes) {
                compare_read();
                self.read_layer_part(gpu, layer, rect)?.as_slice() == visible
            } else {
                false
            }
        } else {
            // Unwitnessed callers retain the exact old byte comparison;
            // enqueue every actual read before waiting on its result.
            let incoming = std::iter::once(visible).chain(planes.iter().map(Vec::as_slice));
            let reads = all
                .iter()
                .map(|&id| {
                    compare_read();
                    self.start_reading_layer_part(gpu, id, rect)
                })
                .collect::<Result<Vec<_>, _>>()?;
            let mut same = true;
            for (read, want) in reads.into_iter().zip(incoming) {
                if read.pixels()?.as_slice() != want {
                    same = false;
                }
            }
            same
        };
        if same {
            let changed_metadata = existing
                .as_ref()
                .and_then(|s| s.material.as_ref())
                .zip(material.as_ref())
                .is_some_and(|(old, next)| old.cohorts() != next.cohorts());
            if !changed_metadata {
                return Ok(false);
            }
            let old = existing.ok_or_else(|| fail("No actual material owner"))?;
            // Exact metadata-only event still admitted for witnessed bound
            // owners. Equal raw and visible bytes do not erase actual age
            // or typed net export. Neither determines the semantic cause.
            self.push_step(Step {
                made: 0,
                name: Some(event.name().into()),
                doc: None,
                pixels: Vec::new(),
                selection: None,
                flip: None,
                stores: vec![(layer, Some(old))],
            });
            self.stores.insert(layer, LayerStore { kind, planes: ids, material });
            self.touched(layer);
            self.collect_layers(doc);
            self.invalidate();
            return Ok(true);
        }
        let (w, h) = self.size();
        let staged = gpu.checked(|| -> Result<Vec<Staged>, GpuError> {
            let mut out = Vec::with_capacity(all.len());
            let mut encoder = gpu
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("oil material private stage") });
            for (i, &id) in all.iter().enumerate() {
                let new = gpu_layer(gpu, w, h, i != 0);
                let old = if fresh && i != 0 {
                    // The new raw plane is private RGBA8Unorm: transparent
                    // zero would be invalid material. An explicit full render
                    // attachment clear to opaque black writes every texel
                    // exactly [0,0,0,255] without allocating/uploading a CPU
                    // canvas-sized zero image for each of seven planes.
                    // The existing checked encoder is submitted BEFORE the
                    // actual changed rectangle is uploaded below.
                    drop(super::render_pass(
                        &mut encoder,
                        "empty opaque material plane",
                        &new.view,
                        wgpu::LoadOp::Clear(wgpu::Color { r: 0.0, g: 0.0, b: 0.0, a: 1.0 }),
                    ));
                    None
                } else {
                    // Parked planes after reopen can be staged without
                    // mutating the actual owner or needing resident space.
                    let old = if let Some(g) = self.layers.get(&id) {
                        g.texture.clone()
                    } else {
                        let pixels = self.read_layer(gpu, id)?;
                        let g = gpu_layer(gpu, w, h, i != 0);
                        write(gpu, &g.texture, full, &pixels);
                        g.texture
                    };
                    gpu.copy_texture_to_texture(
                        &mut encoder,
                        copy_at(&old, 0, 0),
                        copy_at(&new.texture, 0, 0),
                        extent(w, h),
                    );
                    Some(old)
                };
                out.push(Staged { id, new, old });
            }
            // Full old copies ordered before the explicit rectangle writes.
            gpu.queue.submit([encoder.finish()]);
            for (stage, bytes) in out.iter().zip(std::iter::once(visible).chain(planes.iter().map(Vec::as_slice))) {
                write(gpu, &stage.new.texture, rect, bytes);
            }
            Ok(out)
        })??;
        let mut snapshots = Vec::with_capacity(staged.len());
        for stage in staged {
            if let Some(old) = stage.old {
                snapshots.push(Snapshot::on_gpu(stage.id, full, old));
            }
            self.layers.insert(stage.id, stage.new);
            self.parked.remove(&stage.id);
            self.pictures.remove(&stage.id);
            self.touched(stage.id);
            self.needed_at.insert(stage.id, self.renders);
        }
        // Existing store and its complete raw planes appear together in this
        // step, so dry_changed leaves it. First admission pushes before
        // installing the new store: undo removes it, redo retains its real
        // plane IDs through the inverse store step. No raw plane can be
        // mistaken for the visible layer.
        let stores = if fresh {
            vec![(layer, None)]
        } else if kind == STORE_OIL_BOUND {
            vec![(layer, existing)]
        } else {
            Vec::new()
        };
        self.push_step(Step {
            made: 0,
            name: Some(event.name().into()),
            doc: None,
            pixels: snapshots,
            selection: None,
            flip: None,
            stores,
        });
        if fresh {
            self.next_plane += OIL_MATERIAL_PLANES as u64;
        }
        if fresh || kind == STORE_OIL_BOUND {
            self.stores.insert(layer, LayerStore { kind, planes: ids, material });
        }
        self.layers_most = self.layers_most.max(self.layers.len());
        self.collect_layers(doc);
        self.invalidate();
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn planes(n: usize, amount: u16) -> Vec<Vec<u8>> {
        let mut p = vec![vec![0; n * 4]; 7];
        for v in &mut p {
            for [_, _, _, a] in v.as_chunks_mut::<4>().0 {
                *a = 255;
            }
        }
        for [lo, hi, _, _] in p[0].as_chunks_mut::<4>().0 {
            let [l, h] = amount.to_le_bytes();
            *lo = l;
            *hi = h;
        }
        p
    }
    #[test]
    fn oil_material_codec_checks_every_channel_and_pixel() {
        for channel in 0..10 {
            let mut p = planes(2, 0);
            let offset = channel * 2;
            p[offset / 3][4 + offset % 3] = 255;
            p[(offset + 1) / 3][4 + (offset + 1) % 3] = 255;
            assert!(valid_oil_material_planes(&p, 2));
            assert!(visible_matches_empty(&[0, 0, 0, 0, 1, 0, 0, 1], &p));
            assert!(!visible_matches_empty(&[1, 0, 0, 1, 0, 0, 0, 0], &p));
        }
        let p = planes(2, 0);
        assert!(!valid_oil_material_planes(&p, 1));
        assert!(!valid_oil_material_planes(&p[..6], 2));
        assert!(valid_visible(&[1, 2, 3, 3, 0, 0, 0, 0], 2));
        assert!(!valid_visible(&[1, 2, 4, 3, 0, 0, 0, 0], 2));
        assert!(!valid_visible(&[1, 2, 3], 1));
    }
    fn snapshot(c: &Canvas, g: &Gpu, id: LayerId) -> (Vec<u8>, Option<Vec<Vec<u8>>>) {
        (
            c.read_layer(g, id).unwrap(),
            c.store(id).map(|s| s.planes.iter().map(|p| c.read_layer(g, *p).unwrap()).collect()),
        )
    }
    #[test]
    fn oil_material_gpu_transaction_actual_first_second_undo_redo_blank_stale_and_noop() {
        let gpu = Gpu::headless().expect("actual material GPU required");
        let mut doc = Document::new(8, 6);
        let id = doc.add_layer();
        let mut c = Canvas::new(&gpu, &doc).unwrap();
        c.render(&gpu, &mut doc, None);
        let rect = IRect::new(2, 1, 5, 3);
        let n = rect.area() as usize;
        let vis = vec![20, 15, 10, 40].repeat(n);
        let p = planes(n, 300);
        let blank = snapshot(&c, &gpu, id);
        let steps = c.steps_made();
        let cv = c.id();
        let rev = c.layer_version(id);
        let mut invalid = p.clone();
        invalid[6][2] = 1;
        assert!(c.commit_oil_material_region(&gpu, &doc, id, cv, rev, rect, &vis, &invalid).is_err());
        assert!(c.commit_oil_material_region(&gpu, &doc, id, cv.wrapping_add(1), rev, rect, &vis, &p).is_err());
        assert_eq!(snapshot(&c, &gpu, id), blank);
        assert_eq!(c.steps_made(), steps);
        assert!(c.commit_oil_material_region(&gpu, &doc, id, cv, rev, rect, &vis, &p).unwrap());
        let first = snapshot(&c, &gpu, id);
        assert_eq!(c.steps_made(), steps + 1);
        let data = first.1.as_ref().unwrap();
        assert!(valid_oil_material_planes(data, 48));
        assert_eq!(&data[0][0..4], &[0, 0, 0, 255]);
        assert_eq!(&data[0][(8 + 2) * 4..(8 + 2) * 4 + 4], &[44, 1, 0, 255]);
        assert!(c.commit_oil_material_region(&gpu, &doc, id, cv, rev, rect, &vis, &p).is_err());
        let rev = c.layer_version(id);
        assert!(!c.commit_oil_material_region(&gpu, &doc, id, cv, rev, rect, &vis, &p).unwrap());
        assert_eq!(c.steps_made(), steps + 1);
        let p2 = planes(n, 600);
        assert!(c.commit_oil_material_region(&gpu, &doc, id, cv, rev, rect, &vis, &p2).unwrap());
        let second = snapshot(&c, &gpu, id);
        assert_eq!(second.0, first.0);
        assert_ne!(second.1, first.1);
        assert!(c.changed().contains(&id), "material only marks actual parent for save");
        c.undo();
        c.render(&gpu, &mut doc, None);
        assert_eq!(snapshot(&c, &gpu, id), first);
        c.undo();
        c.render(&gpu, &mut doc, None);
        assert_eq!(snapshot(&c, &gpu, id), blank);
        c.redo();
        c.render(&gpu, &mut doc, None);
        assert_eq!(snapshot(&c, &gpu, id), first);
        c.redo();
        c.render(&gpu, &mut doc, None);
        assert_eq!(snapshot(&c, &gpu, id), second);
        // Ordinary paid pixel edit dries/flat-flattens material; inverse
        // history reattaches exactly the same physical carrier.
        c.clear_layer(id);
        c.render(&gpu, &mut doc, None);
        assert!(c.store(id).is_none());
        c.undo();
        c.render(&gpu, &mut doc, None);
        assert_eq!(snapshot(&c, &gpu, id), second);
        assert_eq!(gpu.errors(), 0);
    }
    #[test]
    fn oil_material_gpu_fresh_opaque_clear_uploads_only_actual_rectangle_both_paths() {
        for old in [false, true] {
            let opened = if old { Gpu::headless_old() } else { Gpu::headless() };
            let Ok(gpu) = opened else {
                if old {
                    eprintln!("skipped old fragment backend for material clear");
                    continue;
                }
                panic!("actual material GPU required");
            };
            // Exercise the genuine cleared-when-new path as well as ordinary
            // native backend support; the explicit raw clear is opaque, not
            // the device's default transparent initialization.
            gpu.emulate_stale_textures(crate::StaleTextures::Cleared);
            let mut doc = Document::new(96, 80);
            let id = doc.add_layer();
            let mut c = Canvas::new(&gpu, &doc).unwrap();
            c.render(&gpu, &mut doc, None);
            let full = c.full();
            let rect = IRect::new(17, 11, 30, 28);
            let n = rect.area() as usize;
            let mut data = planes(n, 280);
            // Nonempty exact quantities in several raw roles; even the
            // reserved byte in the last plane must stay canonical.
            for [r, _, _, _] in data[2].as_chunks_mut::<4>().0 {
                *r = 5;
            }
            for [r, _, _, _] in data[6].as_chunks_mut::<4>().0 {
                *r = 7;
            }
            assert!(valid_oil_material_planes(&data, n));
            let vis = [24, 15, 10, 40].repeat(n);
            let before = snapshot(&c, &gpu, id);
            let steps = c.steps_made();
            let cv = c.id();
            let rev = c.layer_version(id);
            super::super::tests::material_failure(Some("oil material stage"));
            let failed = c.commit_oil_material_region(&gpu, &doc, id, cv, rev, rect, &vis, &data);
            super::super::tests::material_failure(None);
            assert!(failed.is_err());
            assert_eq!(snapshot(&c, &gpu, id), before);
            assert_eq!(c.steps_made(), steps);
            assert_eq!(c.layer_version(id), rev);
            let reset = || MATERIAL_UPLOAD_BYTES.with(|n| n.replace(0));
            reset();
            assert!(c.commit_oil_material_region(&gpu, &doc, id, cv, rev, rect, &vis, &data).unwrap());
            let sent = reset();
            let prior = (OIL_MATERIAL_PLANES as u64) * full.area() * 4 + 8 * rect.area() * 4;
            assert_eq!(sent, 8 * rect.area() * 4, "only actual visible+7 raw patches sent");
            assert!(sent < prior);
            let after = snapshot(&c, &gpu, id);
            assert!(valid_oil_material_planes(after.1.as_ref().unwrap(), full.area() as usize));
            let mut expected = vec![[0u8, 0, 0, 255].repeat(full.area() as usize); 7];
            let mut visible = vec![0; full.area() as usize * 4];
            for y in 0..rect.height() as usize {
                let dest = ((rect.y0 as usize + y) * full.width() as usize + rect.x0 as usize) * 4;
                let from = y * rect.width() as usize * 4;
                let q = rect.width() as usize * 4;
                visible[dest..dest + q].copy_from_slice(&vis[from..from + q]);
                for (j, plane) in expected.iter_mut().enumerate() {
                    plane[dest..dest + q].copy_from_slice(&data[j][from..from + q]);
                }
            }
            assert_eq!(after, (visible, Some(expected)), "all untouched raw texels exact opaque zero");
            c.undo();
            c.render(&gpu, &mut doc, None);
            assert_eq!(snapshot(&c, &gpu, id), before);
            c.redo();
            c.render(&gpu, &mut doc, None);
            assert_eq!(snapshot(&c, &gpu, id), after);
            assert_eq!(gpu.errors(), 0);
            eprintln!("actual material clear fragment={old}: upload {sent} bytes, prior exact source {prior} bytes");
            gpu.emulate_stale_textures(crate::StaleTextures::Fresh);
        }
    }
    #[test]
    fn oil_material_gpu_strict_planes_and_nonblank_admission() {
        let n = 2;
        let mut p = planes(n, 65535);
        assert!(valid_oil_material_planes(&p, n));
        p[0][2] = 1;
        assert!(!valid_oil_material_planes(&p, n)); // fixed0 increment exceeds cap
        p[0][2] = 0;
        p[6][2] = 1;
        assert!(!valid_oil_material_planes(&p, n));
        p[6][2] = 0;
        p[4][3] = 254;
        assert!(!valid_oil_material_planes(&p, n));
        let gpu = Gpu::headless().expect("actual material GPU required");
        let mut doc = Document::new(4, 4);
        let id = doc.add_layer();
        let mut c = Canvas::new(&gpu, &doc).unwrap();
        c.fill_layer(id, [20, 30, 40]);
        c.render(&gpu, &mut doc, None);
        let before = snapshot(&c, &gpu, id);
        let cv = c.id();
        let r = c.layer_version(id);
        let rect = IRect::new(0, 0, 2, 1);
        assert!(c.commit_oil_material_region(&gpu, &doc, id, cv, r, rect, &[255; 8], &planes(n, 100)).is_err());
        assert_eq!(snapshot(&c, &gpu, id), before);
    }

    #[test]
    fn oil_material_gpu_history_exact_roles_full_bytes_refuses_corruption() {
        use super::super::history_file::HistoryKept;
        use menrva_engine::canvas_history::{Pixels, Store};
        let gpu = Gpu::headless().expect("actual material history GPU required");
        let mut doc = Document::new(4, 3);
        let id = doc.add_layer();
        let mut c = Canvas::new(&gpu, &doc).unwrap();
        let ids = (1..=7).map(|n| LayerId(PLANE_IDS + n)).collect::<Vec<_>>();
        let data = planes(12, 1000);
        let mut h = HistoryKept::default();
        h.next_plane = 7;
        h.stores.push((id, Store { kind: STORE_OIL_MATERIAL, planes: ids.clone(), material: None }));
        h.layers.extend(ids.iter().zip(&data).enumerate().map(|(i, (id, p))| (*id, i as u64 + 1, Pixels::pack(p))));
        let mut bad = h.clone();
        bad.stores[0].1.planes[1] = ids[0];
        assert!(c.restore_history(&gpu, bad).is_err());
        assert!(c.store(id).is_none());
        let mut bad = h.clone();
        let mut raw = data[6].clone();
        raw[2] = 1;
        bad.layers[6].2 = Pixels::pack(&raw);
        assert!(c.restore_history(&gpu, bad).is_err());
        assert!(c.store(id).is_none());
        let mut bad = h.clone();
        bad.layers.pop();
        assert!(c.restore_history(&gpu, bad).is_err());
        assert!(c.store(id).is_none());
        c.restore_history(&gpu, h).unwrap();
        assert_eq!(snapshot(&c, &gpu, id).1, Some(data));
    }
    #[test]
    fn oil_bound_material_gpu_metadata_only_time_commit_and_exact_arc_undo() {
        use menrva_engine::material_binding::{BlobKind, BlobRef, MaterialBinding};
        use std::sync::Arc;
        let gpu = Gpu::headless().expect("actual bound material GPU required");
        let mut doc = Document::new(4, 4);
        let id = doc.add_layer();
        let mut c = Canvas::new(&gpu, &doc).unwrap();
        c.render(&gpu, &mut doc, None);
        // Opaque carrier-only fixtures; actual core palette/cohort tests
        // provide canonical typed bodies before game/editor admission.
        let palette = BlobRef::from_body(BlobKind::Palette, Arc::from(&b"PCSPAL1\0p"[..])).unwrap();
        let cohort = |v: u8| {
            let mut b = b"PCOILCH1".to_vec();
            b.push(v);
            BlobRef::from_body(BlobKind::Cohorts, b.into()).unwrap()
        };
        let a = MaterialBinding::new(1, palette.clone(), Some(cohort(1))).unwrap();
        let b = MaterialBinding::new(2, palette.clone(), Some(cohort(2))).unwrap();
        let rect = IRect::new(0, 0, 2, 2);
        let vis = [24, 15, 10, 40].repeat(4);
        let p = planes(4, 12);
        let cv = c.id();
        let rev = c.layer_version(id);
        assert!(c.commit_bound_oil_material_region(&gpu, &doc, id, cv, rev, rect, &vis, &p, a.clone()).unwrap());
        let raw_at = c.store(id).unwrap().planes[0];
        let exact = snapshot(&c, &gpu, id);
        let steps0 = c.steps_made();
        let mut fresh = Canvas::new(&gpu, &doc).unwrap();
        fresh.render(&gpu, &mut doc, None);
        assert!(!fresh.put_store(&gpu, id, STORE_OIL_BOUND, &planes(16, 12)));
        assert!(fresh.store(id).is_none());
        assert!(c.park_pixels(id, &[0; 64]).is_err());
        c.park_ready(raw_at, crate::ReadyToPark::of(&[0; 64], 4, 4));
        c.park_ready(id, crate::ReadyToPark::of(&[0; 64], 4, 4));
        assert!(!c.copy_layer_from(&gpu, &fresh, id, (0, 0)));
        assert!(!c.resample_layer_from(&gpu, &fresh, id, [1., 0., 0., 1., 0., 0.]));
        assert!(!fresh.copy_layer_from(&gpu, &c, raw_at, (0, 0)));
        assert!(!fresh.resample_layer_from(&gpu, &c, raw_at, [1., 0., 0., 1., 0., 0.]));
        // Real crop remains legal: read visible parent into a fresh canvas.
        assert!(fresh.copy_layer_from(&gpu, &c, id, (0, 0)));
        assert_eq!(fresh.read_layer(&gpu, id).unwrap(), exact.0);
        assert!(fresh.store(id).is_none());
        c.put_layer_region(id, 0, 0, 1, 1, vec![0; 4]);
        c.wipe_layer(id);
        c.duplicate_layers(vec![(id, raw_at)], doc.clone());
        c.merge_down(id, raw_at, doc.clone(), None);
        c.merge_layers(vec![id], raw_at, doc.clone(), None);
        c.apply_mask(id, raw_at, doc.clone());
        c.flatten_group(id, raw_at, doc.clone());
        c.render(&gpu, &mut doc, None);
        assert_eq!(snapshot(&c, &gpu, id), exact);
        assert_eq!(c.steps_made(), steps0);
        assert_eq!(c.store(id).unwrap().material.as_ref(), Some(&a));
        c.hold_layer(id);
        c.put_layer_region(id, 0, 0, 1, 1, vec![0; 4]);
        c.render(&gpu, &mut doc, None);
        assert_ne!(snapshot(&c, &gpu, id).0, exact.0);
        assert_eq!(c.store(id).unwrap().material.as_ref(), Some(&a));
        c.release_layer(false, None);
        c.render(&gpu, &mut doc, None);
        assert_eq!(snapshot(&c, &gpu, id), exact);
        assert_eq!(c.steps_made(), steps0);
        assert_eq!(c.store(id).unwrap().material.as_ref(), Some(&a));
        // A committed ordinary held edit must flatten with genuine inverse.
        c.hold_layer(id);
        c.put_layer_region(id, 0, 0, 1, 1, vec![0; 4]);
        c.release_layer(true, None);
        c.render(&gpu, &mut doc, None);
        assert!(c.store(id).is_none());
        c.undo();
        c.render(&gpu, &mut doc, None);
        assert_eq!(snapshot(&c, &gpu, id), exact);
        assert_eq!(c.store(id).unwrap().material.as_ref(), Some(&a));
        let raw = snapshot(&c, &gpu, id);
        let rev = c.layer_version(id);
        let steps = c.steps_made();
        c.take_changed();
        assert!(c.commit_bound_oil_material_region(&gpu, &doc, id, cv, rev, rect, &vis, &p, b.clone()).unwrap());
        assert_eq!(snapshot(&c, &gpu, id), raw);
        assert_eq!(c.steps_made(), steps + 1);
        assert!(c.changed().contains(&id));
        assert_ne!(c.layer_version(id), rev);
        assert_eq!(c.store(id).unwrap().material.as_ref(), Some(&b));
        let rev = c.layer_version(id);
        c.take_changed();
        c.undo();
        c.render(&gpu, &mut doc, None);
        assert_eq!(snapshot(&c, &gpu, id), raw);
        assert_eq!(c.store(id).unwrap().material.as_ref(), Some(&a));
        assert!(c.changed().contains(&id));
        assert_ne!(c.layer_version(id), rev);
        let stored = c.store(id).unwrap().material.as_ref().unwrap();
        assert!(Arc::ptr_eq(&stored.palette().body().unwrap(), &palette.body().unwrap()));
        c.redo();
        c.render(&gpu, &mut doc, None);
        assert_eq!(c.store(id).unwrap().material.as_ref(), Some(&b));
        assert_eq!(snapshot(&c, &gpu, id), raw);
        let rev = c.layer_version(id);
        let no_change = MaterialBinding::new(3, palette.clone(), Some(cohort(2))).unwrap();
        assert!(!c.commit_bound_oil_material_region(&gpu, &doc, id, cv, rev, rect, &vis, &p, no_change).unwrap());
        let wrong = BlobRef::from_body(BlobKind::Palette, Arc::from(&b"PCSPAL1\0q"[..])).unwrap();
        let wrong = MaterialBinding::new(3, wrong, Some(cohort(3))).unwrap();
        assert!(c.commit_bound_oil_material_region(&gpu, &doc, id, cv, rev, rect, &vis, &p, wrong).is_err());
        assert!(c.commit_oil_material_region(&gpu, &doc, id, cv, rev, rect, &vis, &p).is_err());
        assert_eq!(c.store(id).unwrap().material.as_ref(), Some(&b));
        assert_eq!(gpu.errors(), 0);
    }
    #[test]
    fn oil_bound_material_gpu_exact_metadata_budget_includes_redo_only_owners() {
        use menrva_engine::material_binding::{BlobKind, BlobRef, COHORTS_MAX, HISTORY_METADATA_MAX};
        use std::sync::Arc;
        let gpu = Gpu::headless().expect("actual metadata custody requires GPU");
        let mut doc = Document::new(4, 4);
        let id = doc.add_layer();
        let mut c = Canvas::new(&gpu, &doc).unwrap();
        c.render(&gpu, &mut doc, None);
        c.keep_steps(16);
        let palette = BlobRef::from_body(BlobKind::Palette, Arc::from(&b"PCSPAL1\0p"[..])).unwrap();
        let palette_len = palette.bytes().unwrap().len();
        // Opaque carrier fixture only, not a claim these padded bytes are
        // canonical typed cohort books (the core separately validates those).
        let cohort = |i: u8, len: usize| {
            let mut bytes = vec![i; len];
            bytes[..8].copy_from_slice(b"PCOILCH1");
            BlobRef::from_body(BlobKind::Cohorts, bytes.into()).unwrap()
        };
        assert_eq!(HISTORY_METADATA_MAX, 8 * COHORTS_MAX);
        let bindings: Vec<_> = (1..=8u8)
            .map(|i| {
                let len = if i == 8 { COHORTS_MAX - palette_len } else { COHORTS_MAX };
                MaterialBinding::new(u64::from(i), palette.clone(), Some(cohort(i, len))).unwrap()
            })
            .collect();
        let exact_cap =
            bindings.iter().map(|b| b.cohorts().unwrap().bytes().unwrap().len()).sum::<usize>() + palette_len;
        assert_eq!(exact_cap, HISTORY_METADATA_MAX);
        let rect = IRect::new(0, 0, 2, 2);
        let vis = [24, 15, 10, 40].repeat(4);
        let p = planes(4, 12);
        let cv = c.id();
        let blank = snapshot(&c, &gpu, id);
        for binding in &bindings {
            let rev = c.layer_version(id);
            assert!(
                c.commit_bound_oil_material_region(&gpu, &doc, id, cv, rev, rect, &vis, &p, binding.clone()).unwrap()
            );
        }
        let painted = snapshot(&c, &gpu, id);
        for _ in &bindings {
            c.undo();
            c.render(&gpu, &mut doc, None);
        }
        assert_eq!(snapshot(&c, &gpu, id), blank);
        assert!(c.store(id).is_none() && c.undo.is_empty());
        assert_eq!(c.redo.len(), bindings.len());
        let mut table = BlobTable::default();
        for step in &c.redo {
            for (_, store) in &step.stores {
                if let Some(binding) = store.as_ref().and_then(|s| s.material.as_ref()) {
                    table.add_binding(binding).unwrap();
                }
            }
        }
        assert_eq!((table.bytes(), table.len()), (HISTORY_METADATA_MAX, 9));
        // The only charged metadata is in real redo. Its exact duplicate
        // remains admitted; any additional distinct body is over the cap.
        assert!(c.check_material_metadata_budget(&bindings[0]).is_ok());
        let novel = MaterialBinding::new(1, palette.clone(), Some(cohort(9, 9))).unwrap();
        let history = c.history_at();
        let rev = c.layer_version(id);
        let next_plane = c.next_plane;
        let refusal = c.commit_bound_oil_material_region(&gpu, &doc, id, cv, rev, rect, &vis, &p, novel);
        assert!(matches!(refusal, Err(GpuError::Failed(why)) if why.contains("Capacity")));
        assert_eq!(snapshot(&c, &gpu, id), blank);
        assert_eq!((c.history_at(), c.layer_version(id), c.next_plane), (history, rev, next_plane));
        assert!(c.store(id).is_none());
        for binding in &bindings {
            c.redo();
            c.render(&gpu, &mut doc, None);
            assert_eq!(c.store(id).unwrap().material.as_ref(), Some(binding));
            assert_eq!(snapshot(&c, &gpu, id), painted);
        }
        assert!(!c.can_redo());

        // A real branch using a body already retained at the exact boundary
        // can commit and clears redo in the usual way only after admission.
        for _ in &bindings {
            c.undo();
            c.render(&gpu, &mut doc, None);
        }
        let rev = c.layer_version(id);
        assert!(
            c.commit_bound_oil_material_region(&gpu, &doc, id, cv, rev, rect, &vis, &p, bindings[0].clone()).unwrap()
        );
        assert_eq!(snapshot(&c, &gpu, id), painted);
        assert_eq!(c.store(id).unwrap().material.as_ref(), Some(&bindings[0]));
        assert_eq!(c.steps_ahead(), (1, 0));
        assert_eq!(gpu.errors(), 0);
    }

    #[test]
    fn oil_material_gpu_raw_private_planes_reject_ordinary_writes_including_redo() {
        let gpu = Gpu::headless().expect("actual material GPU required");
        let mut doc = Document::new(4, 4);
        let id = doc.add_layer();
        let mut c = Canvas::new(&gpu, &doc).unwrap();
        c.render(&gpu, &mut doc, None);
        let cv = c.id();
        let rev = c.layer_version(id);
        let rect = IRect::new(0, 0, 2, 2);
        let vis = [24, 15, 10, 40].repeat(4);
        assert!(c.commit_oil_material_region(&gpu, &doc, id, cv, rev, rect, &vis, &planes(4, 12)).unwrap());
        let data = snapshot(&c, &gpu, id);
        let raw = c.store(id).unwrap().planes[0];
        let steps = c.steps_made();
        c.write_layer(raw, vec![0; 64]);
        c.put_layer(raw, vec![0; 64]);
        c.clear_layer(raw);
        c.write_layers(vec![(id, vec![0; 64]), (raw, vec![0; 64])]); // whole request refuses
        assert!(c.upload_layer(&gpu, raw, &[0; 64]).is_err());
        c.render(&gpu, &mut doc, None);
        assert_eq!(snapshot(&c, &gpu, id), data);
        assert_eq!(c.steps_made(), steps);
        c.undo();
        c.render(&gpu, &mut doc, None);
        assert!(c.store(id).is_none());
        c.put_layer(raw, vec![0; 64]);
        c.clear_layer(raw);
        assert!(c.upload_layer(&gpu, raw, &[0; 64]).is_err());
        c.redo();
        c.render(&gpu, &mut doc, None);
        assert_eq!(snapshot(&c, &gpu, id), data);
    }
    #[test]
    fn oil_material_gpu_read_receipt_exact_subrectangle_skips_only_duplicate_reads() {
        let gpu = Gpu::headless().expect("actual material GPU required");
        let mut doc = Document::new(64, 48);
        let id = doc.add_layer();
        let mut c = Canvas::new(&gpu, &doc).unwrap();
        c.render(&gpu, &mut doc, None);
        let r = IRect::new(11, 10, 29, 22);
        let cap = IRect::new(8, 7, 32, 25);
        let n = r.area() as usize;
        let a = planes(n, 300);
        let b = planes(n, 600);
        let vis = [30, 25, 20, 100].repeat(n);
        let cv = c.id();
        let rev = c.layer_version(id);
        assert!(c.commit_oil_material_region(&gpu, &doc, id, cv, rev, r, &vis, &a).unwrap());
        let before = snapshot(&c, &gpu, id);
        let old = c.read_oil_material_region(&gpu, id, cap).unwrap();
        let rev = c.layer_version(id);
        let steps = c.steps_made();
        let reset = || COMPARE_READS.with(|n| n.replace(0));
        reset();
        assert!(!c.commit_oil_material_region_from_read(&gpu, &doc, id, cv, rev, r, &vis, &a, &old).unwrap());
        assert_eq!(reset(), 1, "equal raw must still compare actual visible bytes");
        assert!(c.commit_oil_material_region_from_read(&gpu, &doc, id, cv, rev, r, &vis, &b, &old).unwrap());
        assert_eq!(reset(), 0, "actual raw difference needs no repeated read");
        let changed = snapshot(&c, &gpu, id);
        assert_eq!(changed.0, before.0);
        assert_ne!(changed.1, before.1);
        assert_eq!(c.steps_made(), steps + 1);
        // Stale receipt refuses even with new valid caller revision.
        let rev = c.layer_version(id);
        assert!(c.commit_oil_material_region_from_read(&gpu, &doc, id, cv, rev, r, &vis, &a, &old).is_err());
        assert_eq!(reset(), 0);
        assert_eq!(snapshot(&c, &gpu, id), changed);
        let current = c.read_oil_material_region(&gpu, id, cap).unwrap();
        // The same document/layer and raw bytes in another actual Canvas
        // cannot make a receipt authoritative for its owner.
        let mut foreign = Canvas::new(&gpu, &doc).unwrap();
        foreign.render(&gpu, &mut doc, None);
        let fcv = foreign.id();
        let frev = foreign.layer_version(id);
        assert_ne!(fcv, cv);
        assert!(foreign.commit_oil_material_region(&gpu, &doc, id, fcv, frev, r, &vis, &b).unwrap());
        let foreign_before = snapshot(&foreign, &gpu, id);
        let fsteps = foreign.steps_made();
        assert!(
            foreign
                .commit_oil_material_region_from_read(
                    &gpu,
                    &doc,
                    id,
                    fcv,
                    foreign.layer_version(id),
                    r,
                    &vis,
                    &a,
                    &current
                )
                .is_err()
        );
        assert_eq!(snapshot(&foreign, &gpu, id), foreign_before);
        assert_eq!(foreign.steps_made(), fsteps);
        assert_eq!(reset(), 0);
        let outside = IRect::new(0, 0, 18, 12);
        assert!(c.commit_oil_material_region_from_read(&gpu, &doc, id, cv, rev, outside, &vis, &a, &current).is_err());
        assert_eq!(reset(), 0);
        // Actual witnessed GPU private-stage allocation failure still
        // preserves every raw/visible byte, version and history step.
        let fault_steps = c.steps_made();
        super::super::tests::material_failure(Some("oil material stage"));
        let failed = c.commit_oil_material_region_from_read(&gpu, &doc, id, cv, rev, r, &vis, &a, &current);
        super::super::tests::material_failure(None);
        assert!(failed.is_err());
        assert_eq!(snapshot(&c, &gpu, id), changed);
        assert_eq!(c.steps_made(), fault_steps);
        assert_eq!(c.layer_version(id), rev);
        assert_eq!(reset(), 0);
        // Visible-only changed, same raw: exactly one read and actual commit.
        let vis2 = [50, 30, 20, 100].repeat(n);
        assert!(c.commit_oil_material_region_from_read(&gpu, &doc, id, cv, rev, r, &vis2, &b, &current).unwrap());
        assert_eq!(reset(), 1);
        let visible_only = snapshot(&c, &gpu, id);
        assert_eq!(visible_only.1, changed.1);
        assert_ne!(visible_only.0, changed.0);
        let rev = c.layer_version(id);
        assert!(!c.commit_oil_material_region(&gpu, &doc, id, cv, rev, r, &vis2, &b).unwrap());
        assert_eq!(reset(), 8, "unwitnessed legacy compares all actual planes");
        // Ordinary native undo retains all exact source bytes.
        c.undo();
        c.render(&gpu, &mut doc, None);
        assert_eq!(snapshot(&c, &gpu, id), changed);
        c.undo();
        c.render(&gpu, &mut doc, None);
        assert_eq!(snapshot(&c, &gpu, id), before);
        c.redo();
        c.render(&gpu, &mut doc, None);
        assert_eq!(snapshot(&c, &gpu, id), changed);
        assert_eq!(gpu.errors(), 0);
    }
    #[test]
    fn oil_bound_material_gpu_exact_source_witness_reads_metadata_stale_and_undo() {
        use menrva_engine::material_binding::{BlobKind, BlobRef, MaterialBinding};
        use std::sync::Arc;
        let gpu = Gpu::headless().expect("actual bound material GPU required");
        let mut doc = Document::new(64, 48);
        let id = doc.add_layer();
        let mut c = Canvas::new(&gpu, &doc).unwrap();
        c.render(&gpu, &mut doc, None);
        // These exact opaque metadata bodies exercise the GPU authority
        // boundary only; existing core native age/spectral tests own chemistry.
        let palette = BlobRef::from_body(BlobKind::Palette, Arc::from(&b"PCSPAL1\0bound-witness"[..])).unwrap();
        let binding = |rev: u64, age: u8| {
            let mut body = b"PCOILCH1".to_vec();
            body.push(age);
            MaterialBinding::new(
                rev,
                palette.clone(),
                Some(BlobRef::from_body(BlobKind::Cohorts, Arc::from(body)).unwrap()),
            )
            .unwrap()
        };
        let r = IRect::new(11, 10, 24, 19);
        let cap = IRect::new(8, 7, 27, 22);
        let n = r.area() as usize;
        let a = planes(n, 300);
        let b = planes(n, 600);
        let vis = [20, 15, 10, 40].repeat(n);
        let cv = c.id();
        let rev = c.layer_version(id);
        let one = binding(1, 1);
        assert!(c.commit_bound_oil_material_region(&gpu, &doc, id, cv, rev, r, &vis, &a, one.clone()).unwrap());
        let old = snapshot(&c, &gpu, id);
        let steps = c.steps_made();
        assert!(c.read_oil_material_region(&gpu, id, cap).is_err(), "kind3 admission remains exact");
        assert!(c.read_bound_oil_material_region(&gpu, id, cap, &binding(1, 2)).is_err());
        let witness = c.read_bound_oil_material_region(&gpu, id, cap, &one).unwrap();
        let reset = || COMPARE_READS.with(|n| n.replace(0));
        reset();
        assert!(
            !c.commit_bound_oil_material_region_from_read(
                &gpu,
                &doc,
                id,
                cv,
                c.layer_version(id),
                r,
                &vis,
                &a,
                binding(2, 1),
                &witness
            )
            .unwrap()
        );
        assert_eq!(reset(), 1, "raw equality still verifies actual visible");
        let two = binding(2, 2);
        assert!(
            c.commit_bound_oil_material_region_from_read(
                &gpu,
                &doc,
                id,
                cv,
                c.layer_version(id),
                r,
                &vis,
                &b,
                two.clone(),
                &witness
            )
            .unwrap()
        );
        assert_eq!(reset(), 0, "known raw difference needs no duplicate device comparison");
        let changed = snapshot(&c, &gpu, id);
        assert_eq!(old.0, changed.0);
        assert_ne!(old.1, changed.1);
        assert_eq!(c.steps_made(), steps + 1);
        let rev = c.layer_version(id);
        assert!(
            c.commit_bound_oil_material_region_from_read(&gpu, &doc, id, cv, rev, r, &vis, &a, binding(3, 3), &witness)
                .is_err(),
            "stale owner even with current caller version"
        );
        assert!(c.read_bound_oil_material_region(&gpu, id, cap, &one).is_err());
        let now = c.read_bound_oil_material_region(&gpu, id, cap, &two).unwrap();
        let outside = IRect::new(0, 0, r.width() as i32, r.height() as i32);
        assert!(
            c.commit_bound_oil_material_region_from_read(
                &gpu,
                &doc,
                id,
                cv,
                rev,
                outside,
                &vis,
                &b,
                binding(3, 3),
                &now
            )
            .is_err(),
            "outside captured rectangle"
        );
        // Equal data from a different canvas cannot authenticate this owner.
        let mut foreign = Canvas::new(&gpu, &doc).unwrap();
        foreign.render(&gpu, &mut doc, None);
        let v = foreign.id();
        let f = foreign.layer_version(id);
        assert!(foreign.commit_bound_oil_material_region(&gpu, &doc, id, v, f, r, &vis, &b, binding(1, 1)).unwrap());
        let f = foreign.layer_version(id);
        let prior = snapshot(&foreign, &gpu, id);
        assert!(
            foreign
                .commit_bound_oil_material_region_from_read(&gpu, &doc, id, v, f, r, &vis, &a, binding(2, 2), &now)
                .is_err()
        );
        assert_eq!(snapshot(&foreign, &gpu, id), prior);
        assert_eq!(reset(), 0);
        super::super::tests::material_failure(Some("oil material stage"));
        let failed =
            c.commit_bound_oil_material_region_from_read(&gpu, &doc, id, cv, rev, r, &vis, &a, binding(3, 3), &now);
        super::super::tests::material_failure(None);
        assert!(failed.is_err());
        assert_eq!(reset(), 0);
        assert_eq!(c.layer_version(id), rev);
        assert_eq!(snapshot(&c, &gpu, id), changed);
        assert_eq!(c.steps_made(), steps + 1);
        let three = binding(3, 3);
        assert!(
            c.commit_bound_oil_material_region_from_read(&gpu, &doc, id, cv, rev, r, &vis, &b, three.clone(), &now)
                .unwrap()
        );
        assert_eq!(reset(), 1, "metadata only still verifies visible");
        assert_eq!(snapshot(&c, &gpu, id), changed);
        assert!(c.undo.last().unwrap().pixels.is_empty(), "true metadata-only step owns no new textures");
        assert_eq!(c.store(id).unwrap().material.as_ref(), Some(&three));
        c.undo();
        c.render(&gpu, &mut doc, None);
        assert_eq!(snapshot(&c, &gpu, id), changed);
        assert_eq!(c.store(id).unwrap().material.as_ref(), Some(&two));
        c.undo();
        c.render(&gpu, &mut doc, None);
        assert_eq!(snapshot(&c, &gpu, id), old);
        assert_eq!(c.store(id).unwrap().material.as_ref(), Some(&one));
        c.redo();
        c.render(&gpu, &mut doc, None);
        assert_eq!(snapshot(&c, &gpu, id), changed);
        c.redo();
        c.render(&gpu, &mut doc, None);
        assert_eq!(snapshot(&c, &gpu, id), changed);
        assert_eq!(c.store(id).unwrap().material.as_ref(), Some(&three));
        let current = c.read_bound_oil_material_region(&gpu, id, cap, &three).unwrap();
        let rev = c.layer_version(id);
        assert!(!c.commit_bound_oil_material_region(&gpu, &doc, id, cv, rev, r, &vis, &b, binding(4, 3)).unwrap());
        assert_eq!(reset(), 8, "unwitnessed comparator remains unchanged");
        let vis2 = [10, 20, 30, 40].repeat(n);
        assert!(
            c.commit_bound_oil_material_region_from_read(
                &gpu,
                &doc,
                id,
                cv,
                rev,
                r,
                &vis2,
                &b,
                binding(4, 3),
                &current
            )
            .unwrap()
        );
        assert_eq!(reset(), 1, "visible-only needs the one actual visible comparison");
        assert_eq!(snapshot(&c, &gpu, id).1, changed.1);
        assert_eq!(gpu.errors(), 0);
    }
    #[test]
    fn oil_material_gpu_real_private_stage_fault_keeps_previous_owner() {
        let gpu = Gpu::headless().expect("actual material GPU required");
        let mut doc = Document::new(4, 4);
        let id = doc.add_layer();
        let mut c = Canvas::new(&gpu, &doc).unwrap();
        c.render(&gpu, &mut doc, None);
        let rect = IRect::new(0, 0, 2, 2);
        let vis = [24, 15, 10, 40].repeat(4);
        let cv = c.id();
        let rev = c.layer_version(id);
        assert!(c.commit_oil_material_region(&gpu, &doc, id, cv, rev, rect, &vis, &planes(4, 12)).unwrap());
        let old = snapshot(&c, &gpu, id);
        let steps = c.steps_made();
        let rev = c.layer_version(id);
        super::super::tests::material_failure(Some("oil material stage"));
        let result = c.commit_oil_material_region(&gpu, &doc, id, cv, rev, rect, &vis, &planes(4, 99));
        super::super::tests::material_failure(None);
        assert!(result.is_err(), "actual private GPU texture allocation must fail");
        assert_eq!(snapshot(&c, &gpu, id), old);
        assert_eq!(c.steps_made(), steps);
        assert_eq!(c.layer_version(id), rev);
        assert!(c.commit_oil_material_region(&gpu, &doc, id, cv, rev, rect, &vis, &planes(4, 99)).unwrap());
    }
}
