//! The undo history as an artwork keeps it, a piece at a time. A piece is a step (its pixels and what
//! else it puts back) or a layer only the history holds (deleted or merged away, a plane of a store
//! that was dried), each known by a key that is new whenever what it holds changes and never used
//! again: a save asks which pieces there are ([`Canvas::history_now`]), and reads only those it
//! hasn't written before ([`Canvas::start_piece`]).

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};

use menrva_engine::canvas_history as file;
use menrva_engine::document::{Document, LayerId};
use menrva_engine::geom::IRect;

use crate::{Gpu, GpuError};

use super::{
    Canvas, Held, LayerStore, MAX_UNDO, MAX_UNDO_BYTES, Readback, ReadyToPark, Snapshot, Step, pack_region, padded_row,
    start_reading_part,
};

/// A key no piece has had while the app runs.
pub fn fresh_history_key() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// The keys of a canvas's pieces as they are now: each step's, by its number, and each layer's, with
/// the version of its pixels it is for.
#[derive(Default)]
pub(super) struct Keys {
    steps: HashMap<u64, u64>,
    layers: HashMap<LayerId, (u64, u64)>,
}

impl Keys {
    /// What step `made` holds is new, or changed.
    pub(super) fn step_changed(&mut self, made: u64) {
        self.steps.insert(made, fresh_history_key());
    }

    fn step(&mut self, made: u64) -> u64 {
        *self.steps.entry(made).or_insert_with(fresh_history_key)
    }

    fn layer(&mut self, id: LayerId, version: u64) -> u64 {
        let kept = self.layers.entry(id).or_insert_with(|| (version, fresh_history_key()));
        if kept.0 != version {
            *kept = (version, fresh_history_key());
        }
        kept.1
    }
}

/// A step of the history, as [`Canvas::history_now`] tells it.
#[derive(Clone, Debug)]
pub struct StepNow {
    pub key: u64,
    /// What its pixels take as they are, bytes.
    pub raw: u64,
    /// The layers whose pixels applying it changes.
    pub changes: Vec<LayerId>,
    /// The layers it can't be applied without that only the history holds, with their keys.
    pub needs: Vec<(LayerId, u64)>,
    /// Arc-backed binding refs in this exact step's store snapshots.
    /// The durable index writes each chosen unique body once.
    pub material_bindings: Vec<menrva_engine::material_binding::MaterialBinding>,
}

/// A canvas's history as it is now, its pixels left out (see the module). In each stack the last
/// step is the next applied.
#[derive(Clone, Debug)]
pub struct HistoryNow {
    /// Exact raw material planes in any current or reachable store. These
    /// must never be compressed against a different historical field.
    pub material_planes: Vec<LayerId>,
    pub steps_made: u64,
    pub next_plane: u64,
    pub undo: Vec<StepNow>,
    pub redo: Vec<StepNow>,
    /// The document's own layers with their keys, where they are asked for: no other file has them.
    pub layers: Vec<(LayerId, u64)>,
    pub stores: Vec<(LayerId, file::Store)>,
}

/// What decides which layers a step needs: the canvas's, or an opened artwork's history.
struct Around<'a> {
    /// The layers the artwork's own files have: the document's and the planes of their stores.
    shown: HashSet<LayerId>,
    stores: HashMap<LayerId, &'a [LayerId]>,
}

impl<'a> Around<'a> {
    fn new(doc: &Document, stores: HashMap<LayerId, &'a [LayerId]>) -> Around<'a> {
        let mut shown: HashSet<LayerId> = doc.pixel_layer_ids().collect();
        let planes: Vec<LayerId> =
            shown.iter().filter_map(|id| stores.get(id)).flat_map(|planes| planes.iter().copied()).collect();
        shown.extend(planes);
        Around { shown, stores }
    }

    /// The layers a step can't be applied without that only the history holds: those of the document
    /// it puts back, those it changes, the planes of the stores it puts back, and of theirs.
    fn needs(
        &self,
        doc: Option<&Document>,
        changes: &[LayerId],
        stores: impl Iterator<Item = LayerId>,
    ) -> Vec<LayerId> {
        let mut wanted: Vec<LayerId> = doc.into_iter().flat_map(|d| d.pixel_layer_ids()).collect();
        wanted.extend(changes.iter().copied());
        let planes: Vec<LayerId> =
            wanted.iter().filter_map(|id| self.stores.get(id)).flat_map(|planes| planes.iter().copied()).collect();
        wanted.extend(planes);
        wanted.extend(stores);
        wanted.retain(|id| !self.shown.contains(id));
        wanted.sort_unstable();
        wanted.dedup();
        wanted
    }
}

/// A region's or a layer's pixels: as they are (premultiplied RGBA8, rows without padding), or
/// packed already.
pub enum PiecePixels {
    Raw(Vec<u8>),
    Packed(file::Pixels),
}

impl PiecePixels {
    /// As they are, `len` bytes; none if what is packed is damaged, or leans on what comes after it.
    pub fn raw(self, len: usize) -> Option<Vec<u8>> {
        match self {
            PiecePixels::Raw(bytes) => Some(bytes).filter(|b| b.len() == len),
            PiecePixels::Packed(pixels) => pixels.unpack(len),
        }
    }

    /// What they take in memory.
    fn bytes(&self) -> usize {
        match self {
            PiecePixels::Raw(bytes) => bytes.len(),
            PiecePixels::Packed(pixels) => pixels.0.len(),
        }
    }

    /// Packed, quickly (see [`file::Pixels::pack`]): less to hold until they are written.
    fn pack(&mut self) {
        if let PiecePixels::Raw(bytes) = self {
            *self = PiecePixels::Packed(file::Pixels::pack(bytes));
        }
    }
}

/// A piece of the history, read.
pub enum HistoryPiece {
    Step(Box<file::Step<PiecePixels>>),
    Layer(PiecePixels),
}

impl HistoryPiece {
    fn pixels(&mut self) -> Box<dyn Iterator<Item = &mut PiecePixels> + '_> {
        match self {
            HistoryPiece::Step(step) => Box::new(step.pixels.iter_mut().map(|r| &mut r.pixels)),
            HistoryPiece::Layer(pixels) => Box::new(std::iter::once(pixels)),
        }
    }

    /// What its pixels take in memory.
    pub fn bytes(&mut self) -> usize {
        self.pixels().map(|p| p.bytes()).sum()
    }

    /// Its pixels packed, quickly, until they are written.
    pub fn pack(&mut self) {
        self.pixels().for_each(PiecePixels::pack);
    }
}

enum Pending {
    Packed(file::Pixels),
    Reading(Readback),
}

impl Pending {
    fn finish(self) -> Result<PiecePixels, GpuError> {
        Ok(match self {
            Pending::Packed(pixels) => PiecePixels::Packed(pixels),
            Pending::Reading(read) => PiecePixels::Raw(read.pixels()?),
        })
    }
}

enum PendingKind {
    Step(Box<file::Step<Pending>>),
    Layer(Pending),
}

/// A piece on its way back from the GPU: its copies are queued, and waited for once whatever guards
/// the canvas is let go ([`PendingPiece::finish`]).
pub struct PendingPiece(PendingKind);

impl PendingPiece {
    pub fn finish(self) -> Result<HistoryPiece, GpuError> {
        Ok(match self.0 {
            PendingKind::Layer(pixels) => HistoryPiece::Layer(pixels.finish()?),
            PendingKind::Step(step) => {
                let file::Step { made, name, doc, pixels, selection, flip, stores } = *step;
                let selection = match selection {
                    Some(file::Selection::Mask(mask)) => Some(file::Selection::Mask(mask.finish()?)),
                    Some(file::Selection::Clear) => Some(file::Selection::Clear),
                    None => None,
                };
                let pixels = pixels
                    .into_iter()
                    .map(|p| Ok(file::Region { layer: p.layer, rect: p.rect, pixels: p.pixels.finish()? }))
                    .collect::<Result<_, GpuError>>()?;
                HistoryPiece::Step(Box::new(file::Step { made, name, doc, pixels, selection, flip, stores }))
            }
        })
    }
}

/// Reads of pieces started together: how much of them is on its way back, and what those past
/// [`READS_AT_ONCE`] are read through, a band at a time, at once.
#[derive(Default)]
pub struct PieceReads {
    started: u64,
    band: Option<wgpu::Buffer>,
}

/// How much of the pieces may be on its way back from the GPU at once.
const READS_AT_ONCE: u64 = 96 << 20;

impl PieceReads {
    fn read(&mut self, gpu: &Gpu, texture: &wgpu::Texture, size: IRect) -> Result<Pending, GpuError> {
        let needed = padded_row(size.width()) * u64::from(size.height());
        if self.started + needed <= READS_AT_ONCE {
            self.started += needed;
            return Ok(Pending::Reading(start_reading_part(gpu, texture, size)));
        }
        let packed = pack_region(gpu, &mut self.band, texture, size)
            .ok_or_else(|| GpuError::Readback("reading undo pixels".into()))?;
        Ok(Pending::Packed(file::Pixels(std::sync::Arc::new(packed))))
    }
}

/// An opened artwork's history, for its canvas ([`Canvas::restore_history`]): what
/// [`Canvas::history_now`] told when it was saved, with the pieces.
#[derive(Clone, Default)]
pub struct HistoryKept {
    pub steps_made: u64,
    pub next_plane: u64,
    /// Each with its key.
    pub undo: Vec<(u64, file::Step)>,
    pub redo: Vec<(u64, file::Step)>,
    pub selection: Option<file::Pixels>,
    pub layers: Vec<(LayerId, u64, file::Pixels)>,
    pub stores: Vec<(LayerId, file::Store)>,
}

/// The layers a kept step changes.
fn changes_of(step: &file::Step) -> Vec<LayerId> {
    let flipped = step.flip.iter().flat_map(|(ids, _)| ids.iter().copied());
    step.pixels.iter().map(|r| r.layer).chain(flipped).collect()
}

/// The planes of the stores a step puts back.
fn planes_of(stores: &[(LayerId, Option<file::Store>)]) -> impl Iterator<Item = LayerId> + '_ {
    stores.iter().filter_map(|(_, s)| s.as_ref()).flat_map(|s| s.planes.iter().copied())
}

impl HistoryKept {
    /// What [`Canvas::history_now`] tells of it once `doc`'s canvas has it.
    pub fn now(&self, doc: &Document) -> HistoryNow {
        let around = Around::new(doc, self.stores.iter().map(|(id, s)| (*id, s.planes.as_slice())).collect());
        let keys: HashMap<LayerId, u64> = self.layers.iter().map(|(id, key, _)| (*id, *key)).collect();
        let tell = |steps: &[(u64, file::Step)]| {
            let tell = |(key, step): &(u64, file::Step)| {
                let changes = changes_of(step);
                let needs = around.needs(step.doc.as_deref(), &changes, planes_of(&step.stores));
                StepNow {
                    key: *key,
                    raw: step.pixels.iter().map(|r| region_bytes(r.rect)).sum(),
                    changes,
                    needs: needs.into_iter().filter_map(|id| Some((id, *keys.get(&id)?))).collect(),
                    material_bindings: step.stores.iter().filter_map(|(_, s)| s.as_ref()?.material.clone()).collect(),
                }
            };
            steps.iter().map(tell).collect()
        };
        let mut material_planes: Vec<LayerId> = self
            .stores
            .iter()
            .map(|(_, s)| s)
            .chain(
                self.undo
                    .iter()
                    .chain(&self.redo)
                    .flat_map(|(_, step)| step.stores.iter().filter_map(|(_, s)| s.as_ref())),
            )
            .filter(|s| super::is_material_kind(s.kind))
            .flat_map(|s| s.planes.iter().copied())
            .collect();
        material_planes.sort_unstable();
        material_planes.dedup();
        HistoryNow {
            material_planes,
            steps_made: self.steps_made,
            next_plane: self.next_plane,
            undo: tell(&self.undo),
            redo: tell(&self.redo),
            layers: self
                .layers
                .iter()
                .filter(|(id, ..)| around.shown.contains(id))
                .map(|(id, key, _)| (*id, *key))
                .collect(),
            stores: self.stores.clone(),
        }
    }

    /// The document each of its steps puts back, as [`Canvas::step_documents`] tells a canvas's.
    pub fn step_documents(&self) -> [Vec<Option<&Document>>; 2] {
        [&self.undo, &self.redo].map(|stack| stack.iter().map(|(_, s)| s.doc.as_deref()).collect())
    }

    /// The number of each of its steps, as [`Canvas::step_numbers`] tells a canvas's.
    pub fn step_numbers(&self) -> [Vec<u64>; 2] {
        [&self.undo, &self.redo].map(|stack| stack.iter().map(|(_, s)| s.made).collect())
    }

    /// Only the `undo` and `redo` steps nearest to now, where there are more.
    pub fn keep_nearest(&mut self, undo: usize, redo: usize) {
        let over = |len: usize, kept: usize| ..len.saturating_sub(kept);
        self.undo.drain(over(self.undo.len(), undo));
        self.redo.drain(over(self.redo.len(), redo));
    }

    /// The piece `key`, if it has it.
    pub fn piece(&self, key: u64) -> Option<HistoryPiece> {
        if let Some((_, step)) = self.undo.iter().chain(&self.redo).find(|(k, _)| *k == key) {
            return Some(HistoryPiece::Step(Box::new(packed_step(step))));
        }
        let (_, _, pixels) = self.layers.iter().find(|(_, k, _)| *k == key)?;
        Some(HistoryPiece::Layer(PiecePixels::Packed(pixels.clone())))
    }

    /// `lost` couldn't be read: the steps that need any of them go, and those beyond each (a step is
    /// undone once those after it are). How many went.
    pub fn without(&mut self, lost: &[LayerId]) -> usize {
        let around = Around {
            shown: HashSet::new(),
            stores: self.stores.iter().map(|(id, s)| (*id, s.planes.as_slice())).collect(),
        };
        let short = |steps: &[(u64, file::Step)]| {
            let whole = |(_, step): &&(u64, file::Step)| {
                let needs = around.needs(step.doc.as_deref(), &changes_of(step), planes_of(&step.stores));
                !needs.iter().any(|id| lost.contains(id))
            };
            steps.len() - steps.iter().rev().take_while(whole).count()
        };
        let (undo, redo) = (short(&self.undo), short(&self.redo));
        self.undo.drain(..undo);
        self.redo.drain(..redo);
        undo + redo
    }
}

fn region_bytes([x0, y0, x1, y1]: [i32; 4]) -> u64 {
    let side = |from: i32, to: i32| u64::try_from(i64::from(to) - i64::from(from)).unwrap_or(0);
    side(x0, x1).saturating_mul(side(y0, y1)).saturating_mul(4)
}

fn packed_step(step: &file::Step) -> file::Step<PiecePixels> {
    file::Step {
        made: step.made,
        name: step.name.clone(),
        doc: step.doc.clone(),
        pixels: step
            .pixels
            .iter()
            .map(|r| file::Region { layer: r.layer, rect: r.rect, pixels: PiecePixels::Packed(r.pixels.clone()) })
            .collect(),
        selection: step.selection.as_ref().map(|s| match s {
            file::Selection::Mask(mask) => file::Selection::Mask(PiecePixels::Packed(mask.clone())),
            file::Selection::Clear => file::Selection::Clear,
        }),
        flip: step.flip.clone(),
        stores: step.stores.clone(),
    }
}

impl Canvas {
    /// The history as it is now, its pixels left out: what there is, the key of each piece and what
    /// each step needs. With `whole`, the document's own layers and the planes of their stores too
    /// (a canvas on the other side of a crop, whose layers no other file has).
    pub fn history_now(&mut self, doc: &Document, whole: bool) -> HistoryNow {
        let mut material_planes: Vec<LayerId> = self
            .stores
            .values()
            .chain(
                self.undo.iter().chain(&self.redo).flat_map(|step| step.stores.iter().filter_map(|(_, s)| s.as_ref())),
            )
            .filter(|s| super::is_material_kind(s.kind))
            .flat_map(|s| s.planes.iter().copied())
            .collect();
        material_planes.sort_unstable();
        material_planes.dedup();
        let Canvas { undo, redo, keys, versions, layers, parked, stores, .. } = self;
        let here = |id: &LayerId| layers.contains_key(id) || parked.contains_key(id);
        let around = Around::new(doc, stores.iter().map(|(id, s)| (*id, s.planes.as_slice())).collect());
        let made: HashSet<u64> = undo.iter().chain(redo.iter()).map(|s| s.made).collect();
        keys.steps.retain(|m, _| made.contains(m));
        keys.layers.retain(|id, _| here(id));
        let mut held: HashSet<LayerId> = HashSet::new();
        let version = |id: LayerId| versions.get(&id).copied().unwrap_or(0);
        let mut tell = |steps: &[Step]| -> Vec<StepNow> {
            let mut out = Vec::with_capacity(steps.len());
            for step in steps {
                let flipped = step.flip.iter().flat_map(|(ids, _)| ids.iter().copied());
                let changes: Vec<LayerId> = step.pixels.iter().map(|s| s.layer).chain(flipped).collect();
                let planes = step.stores.iter().filter_map(|(_, s)| s.as_ref()).flat_map(|s| s.planes.iter().copied());
                let needs: Vec<LayerId> =
                    around.needs(step.doc.as_deref(), &changes, planes).into_iter().filter(|id| here(id)).collect();
                held.extend(needs.iter().copied());
                out.push(StepNow {
                    key: keys.step(step.made),
                    raw: step
                        .pixels
                        .iter()
                        .map(|s| u64::from(s.rect.width()) * u64::from(s.rect.height()) * 4)
                        .sum::<u64>(),
                    changes,
                    needs: needs.into_iter().map(|id| (id, keys.layer(id, version(id)))).collect(),
                    material_bindings: step.stores.iter().filter_map(|(_, s)| s.as_ref()?.material.clone()).collect(),
                });
            }
            out
        };
        let undo = tell(undo);
        let redo = tell(redo);
        let mut own: Vec<LayerId> = around.shown.iter().copied().filter(|id| whole && here(id)).collect();
        own.sort_unstable();
        let mut kept: Vec<(LayerId, file::Store)> = stores
            .iter()
            .filter(|(id, _)| around.shown.contains(id) || held.contains(id))
            .map(|(id, store)| (*id, keep_store(store)))
            .collect();
        kept.sort_by_key(|(id, _)| *id);
        HistoryNow {
            material_planes,
            steps_made: self.steps_made,
            next_plane: self.next_plane,
            undo,
            redo,
            layers: own.into_iter().map(|id| (id, keys.layer(id, version(id)))).collect(),
            stores: kept,
        }
    }

    /// The document each step to undo puts back (none: it changes pixels only), and each to redo, in
    /// the order [`Canvas::history_now`] tells the steps in.
    pub fn step_documents(&self) -> [Vec<Option<&Document>>; 2] {
        [&self.undo, &self.redo].map(|stack| stack.iter().map(|s| s.doc.as_deref()).collect())
    }

    /// The number of each step to undo, and of each to redo (see [`Canvas::steps_made`]), in the
    /// order [`Canvas::history_now`] tells the steps in.
    pub fn step_numbers(&self) -> [Vec<u64>; 2] {
        [&self.undo, &self.redo].map(|stack| stack.iter().map(|s| s.made).collect())
    }

    /// Starts reading the piece `key` back, if the history (as [`Canvas::history_now`] told it) still
    /// has it as it was.
    pub fn start_piece(&self, gpu: &Gpu, key: u64, reads: &mut PieceReads) -> Result<Option<PendingPiece>, GpuError> {
        let mut steps = self.undo.iter().chain(&self.redo);
        if let Some(step) = steps.find(|s| self.keys.steps.get(&s.made) == Some(&key)) {
            let mut pixels = Vec::with_capacity(step.pixels.len());
            for s in &step.pixels {
                let size = IRect::from_size(s.rect.width(), s.rect.height());
                let read = match &s.pixels {
                    Held::Packed(bytes) => Pending::Packed(bytes.clone()),
                    Held::Texture(texture) => reads.read(gpu, texture, size)?,
                };
                let IRect { x0, y0, x1, y1 } = s.rect;
                pixels.push(file::Region { layer: s.layer, rect: [x0, y0, x1, y1], pixels: read });
            }
            let step = file::Step {
                made: step.made,
                name: step.name.clone(),
                doc: step.doc.clone(),
                pixels,
                selection: step.selection.as_ref().map(|mask| match mask {
                    Some(bytes) => file::Selection::Mask(Pending::Reading(Readback::Ready(bytes.clone()))),
                    None => file::Selection::Clear,
                }),
                flip: step.flip.clone(),
                stores: step.stores.iter().map(|(id, store)| (*id, store.as_ref().map(keep_store))).collect(),
            };
            return Ok(Some(PendingPiece(PendingKind::Step(Box::new(step)))));
        }
        let layer =
            self.keys.layers.iter().find(|(id, (version, k))| *k == key && self.layer_version(**id) == *version);
        let Some((&id, _)) = layer else { return Ok(None) };
        let read = match self.layers.get(&id) {
            Some(layer) => reads.read(gpu, &layer.texture, self.full())?,
            None if self.parked.contains_key(&id) => Pending::Reading(self.start_reading_layer(gpu, id)?),
            None => return Ok(None),
        };
        Ok(Some(PendingPiece(PendingKind::Layer(read))))
    }

    /// An opened artwork's history put on the canvas just made of it. The document's own layers are
    /// here already; the rest can stay parked until a step needs them, and the steps packed.
    pub fn restore_history(&mut self, gpu: &Gpu, history: HistoryKept) -> Result<(), GpuError> {
        let invalid = || GpuError::Readback("invalid artwork history".into());
        let full = self.full();
        let area = full.width() as usize * full.height() as usize;
        let steps = || history.undo.iter().chain(&history.redo).map(|(_, s)| s);
        let masks = steps().filter(|s| matches!(&s.selection, Some(file::Selection::Mask(_)))).count() as u64;
        let made: HashSet<u64> = steps().map(|s| s.made).collect();
        if history.undo.len().saturating_add(history.redo.len()) > MAX_UNDO {
            return Err(invalid());
        }
        // Kind3 raw material snapshots are whole-owner sets in this first
        // transaction API. Validate actual grouped data and roles before
        // creating any live textures or publishing the restored history.
        // Legacy kind1/2 use their existing validation below.
        let material_kind = super::is_material_kind;
        let stores_with_owner =
            || {
                history.stores.iter().map(|(id, s)| (*id, s)).chain(
                    steps().flat_map(|step| step.stores.iter().filter_map(|(id, s)| s.as_ref().map(|s| (*id, s)))),
                )
            };
        let mut groups: Vec<(LayerId, Vec<LayerId>)> = Vec::new();
        let mut roles: std::collections::HashMap<LayerId, (LayerId, usize)> = std::collections::HashMap::new();
        let mut binding_ids: HashMap<Vec<LayerId>, (u32, Option<menrva_engine::material_binding::BlobId>)> =
            HashMap::new();
        let mut binding_budget = menrva_engine::material_binding::BlobTable::default();
        for (owner, s) in stores_with_owner().filter(|(_, s)| material_kind(s.kind)) {
            let palette = if s.kind == super::STORE_OIL_BOUND {
                let b = s.material.as_ref().ok_or_else(invalid)?;
                binding_budget.add_binding(b).map_err(|_| invalid())?;
                Some(b.palette().id())
            } else {
                if s.material.is_some() {
                    return Err(invalid());
                }
                None
            };
            let identity = (s.kind, palette);
            if binding_ids.insert(s.planes.clone(), identity).is_some_and(|old| old != identity) {
                return Err(invalid());
            }
            if full.width() > 1024
                || full.height() > 1024
                || full.area() > super::OIL_MATERIAL_MAX_PIXELS as u64
                || s.planes.len() != super::OIL_MATERIAL_PLANES
                || s.planes.iter().any(|id| {
                    *id == owner
                        || id.0 <= super::store::PLANE_IDS
                        || id.0 - super::store::PLANE_IDS > history.next_plane
                })
                || s.planes.iter().enumerate().any(|(i, id)| s.planes.iter().take(i).any(|other| other == id))
            {
                return Err(invalid());
            }
            for (i, id) in s.planes.iter().enumerate() {
                if roles.insert(*id, (owner, i)).is_some_and(|old| old != (owner, i)) {
                    return Err(invalid());
                }
            }
            if !groups.iter().any(|(id, p)| *id == owner && p == &s.planes) {
                groups.push((owner, s.planes.clone()));
            }
        }
        if !groups.is_empty() {
            if groups
                .iter()
                .enumerate()
                .any(|(i, (_, ids))| groups.iter().take(i).any(|(_, old)| old.iter().any(|id| ids.contains(id))))
            {
                return Err(invalid());
            }
            if stores_with_owner().any(|(owner, s)| {
                s.planes.iter().enumerate().any(|(i, id)| {
                    roles.get(id).is_some_and(|&(actual, role)| !material_kind(s.kind) || actual != owner || role != i)
                })
            }) || history.stores.iter().filter(|(_, s)| super::is_oil_kind(s.kind)).count() > 1
                || stores_with_owner().any(|(owner, _)| roles.contains_key(&owner))
            {
                return Err(invalid());
            }
            let mut checked_bytes = 0_u64;
            let mut check_room = |bytes: u64| {
                checked_bytes = checked_bytes.saturating_add(bytes);
                checked_bytes <= MAX_UNDO_BYTES
            };
            for (owner, ids) in &groups {
                let mut full_planes = Vec::with_capacity(ids.len());
                for id in ids {
                    let mut matches = history.layers.iter().filter(|(p, _, _)| p == id);
                    let Some((_, _, packed)) = matches.next() else { return Err(invalid()) };
                    if matches.next().is_some() || !check_room(full.area() * 4) {
                        return Err(invalid());
                    }
                    full_planes.push(packed.unpack(area * 4).ok_or_else(invalid)?);
                }
                if !super::valid_oil_material_planes(&full_planes, area) {
                    return Err(invalid());
                }
                for step in steps() {
                    // No raw flips in this tranche; the ordinary visible
                    // flip operation instead retains its former store.
                    if step.flip.as_ref().is_some_and(|(flipped, _)| flipped.iter().any(|id| ids.contains(id))) {
                        return Err(invalid());
                    }
                    // Snapshot groups may be reverse order after applying a
                    // step, or repeated after a collapsed native history.
                    let mut copies: Vec<Vec<Vec<u8>>> = (0..ids.len()).map(|_| Vec::new()).collect();
                    for p in &step.pixels {
                        let Some(role) = ids.iter().position(|id| *id == p.layer) else { continue };
                        let [x0, y0, x1, y1] = p.rect;
                        let r = IRect::new(x0, y0, x1, y1);
                        if r != full || !check_room(full.area() * 4) {
                            return Err(invalid());
                        }
                        let pixels = p.pixels.region(r.width(), r.height()).ok_or_else(invalid)?;
                        if !pixels.as_it_is.is_empty() {
                            return Err(invalid());
                        }
                        copies.get_mut(role).ok_or_else(invalid)?.push(pixels.rows);
                    }
                    let count = copies.first().map_or(0, Vec::len);
                    if copies.iter().any(|v| v.len() != count) {
                        return Err(invalid());
                    }
                    if count > 0
                        && !step
                            .pixels
                            .iter()
                            .any(|p| p.layer == *owner && p.rect == [full.x0, full.y0, full.x1, full.y1])
                    {
                        return Err(invalid());
                    }
                    for n in 0..count {
                        let set: Vec<Vec<u8>> =
                            copies.iter().map(|v| v.get(n).cloned().ok_or_else(invalid)).collect::<Result<_, _>>()?;
                        if !super::valid_oil_material_planes(&set, area) {
                            return Err(invalid());
                        }
                    }
                }
            }
        }
        let oil_kind = super::STORE_OIL_RELIEF;
        let all_stores = || {
            history
                .stores
                .iter()
                .map(|(_, s)| s)
                .chain(steps().flat_map(|step| step.stores.iter().filter_map(|(_, s)| s.as_ref())))
        };
        let mut oil_amounts = HashSet::new();
        for s in all_stores().filter(|s| s.kind == oil_kind) {
            let [paint, amount] = s.planes.as_slice() else {
                return Err(invalid());
            };
            if paint == amount || full.area() > 2048 * 2048 {
                return Err(invalid());
            }
            oil_amounts.insert(*amount);
        }
        if !oil_amounts.is_empty() {
            // A given amount-plane ID must not also serve as any paint/legacy plane.
            if all_stores().any(|s| {
                s.planes.iter().enumerate().any(|(i, id)| oil_amounts.contains(id) && (s.kind != oil_kind || i != 1))
            }) || history.stores.iter().filter(|(_, s)| s.kind == oil_kind).count() > 1
            {
                return Err(invalid());
            }
            let scalar = |p: &[u8]| {
                let (pixels, _) = p.as_chunks::<4>();
                pixels.iter().all(|[r, g, b, a]| r == a && g == a && b == a)
            };
            let mut checked_bytes = 0_u64;
            let mut check_room = |pixels: u64| {
                checked_bytes = checked_bytes.saturating_add(pixels.saturating_mul(4));
                checked_bytes <= MAX_UNDO_BYTES
            };
            for (_, _, p) in history.layers.iter().filter(|(id, _, _)| oil_amounts.contains(id)) {
                if !check_room(full.area()) || p.unpack(area * 4).is_none_or(|bytes| !scalar(&bytes)) {
                    return Err(invalid());
                }
            }
            // Existing restore already checks region geometry; perform same bounds first
            // here to avoid unsafe decoding of oversized/corrupt optional amount regions.
            for p in steps().flat_map(|step| step.pixels.iter()).filter(|p| oil_amounts.contains(&p.layer)) {
                let [x0, y0, x1, y1] = p.rect;
                let r = IRect::new(x0, y0, x1, y1);
                if x0 < 0
                    || y0 < 0
                    || x1 > full.x1
                    || y1 > full.y1
                    || r.is_empty()
                    || !check_room(r.area())
                    || p.pixels.region(r.width(), r.height()).is_none_or(|v| !scalar(&v.rows))
                {
                    return Err(invalid());
                }
            }
        }
        if history.undo.len().saturating_add(history.redo.len()) > MAX_UNDO
            || made.len() != history.undo.len() + history.redo.len()
            || masks.saturating_mul(area as u64) > MAX_UNDO_BYTES
            || history.steps_made > i64::MAX as u64
            || history.next_plane >= 1 << 62
        {
            return Err(invalid());
        }
        let mut keys = Keys::default();
        let store = |s: file::Store| {
            let count = LayerStore::planes_of(s.kind);
            if count == 0 || count != s.planes.len() {
                return Err(invalid());
            }
            if s.kind == super::STORE_OIL_BOUND {
                if s.material.as_ref().is_none_or(|b| b.validate().is_err()) {
                    return Err(invalid());
                }
            } else if s.material.is_some() {
                return Err(invalid());
            }
            Ok(LayerStore { kind: s.kind, planes: s.planes, material: s.material })
        };
        let mut load_steps = |steps: Vec<(u64, file::Step)>| {
            steps
                .into_iter()
                .map(|(key, s)| {
                    if s.made == 0
                        || s.made > history.steps_made
                        || s.doc.as_ref().is_some_and(|doc| (doc.width(), doc.height()) != self.size())
                    {
                        return Err(invalid());
                    }
                    let selection = match s.selection {
                        Some(file::Selection::Mask(bytes)) => Some(Some(bytes.unpack(area).ok_or_else(invalid)?)),
                        Some(file::Selection::Clear) => Some(None),
                        None => None,
                    };
                    let pixels = s
                        .pixels
                        .into_iter()
                        .map(|p| {
                            let [x0, y0, x1, y1] = p.rect;
                            let rect = IRect { x0, y0, x1, y1 };
                            if x0 < 0
                                || y0 < 0
                                || x1 > full.x1
                                || y1 > full.y1
                                || rect.is_empty()
                                || !p.pixels.fits(rect.width(), rect.height())
                            {
                                return Err(invalid());
                            }
                            Ok(Snapshot { layer: p.layer, rect, pixels: Held::Packed(p.pixels) })
                        })
                        .collect::<Result<_, GpuError>>()?;
                    let stores = s
                        .stores
                        .into_iter()
                        .map(|(id, saved)| Ok((id, saved.map(store).transpose()?)))
                        .collect::<Result<_, GpuError>>()?;
                    keys.steps.insert(s.made, key);
                    Ok(Step {
                        made: s.made,
                        name: s.name,
                        doc: s.doc.map(|d| Box::new(d.repaired())),
                        pixels,
                        selection,
                        flip: s.flip,
                        stores,
                    })
                })
                .collect::<Result<Vec<_>, GpuError>>()
        };
        let undo = load_steps(history.undo)?;
        let redo = load_steps(history.redo)?;
        let selection = history.selection.map(|s| s.unpack(area).ok_or_else(invalid)).transpose()?;
        let stores = history.stores.into_iter().map(|(id, s)| Ok((id, store(s)?))).collect::<Result<_, GpuError>>()?;
        let layers = history
            .layers
            .into_iter()
            .map(|(id, key, p)| {
                let pixels = p.unpack(area * 4).ok_or_else(invalid)?;
                Ok((id, key, ReadyToPark::of(&pixels, self.width, self.height)))
            })
            .collect::<Result<Vec<_>, GpuError>>()?;

        for (id, key, pixels) in layers {
            self.park_ready_inner(id, pixels);
            keys.layers.insert(id, (self.layer_version(id), key));
        }
        self.undo = undo;
        self.redo = redo;
        self.keys = keys;
        self.steps_made = history.steps_made;
        // (the steps read were made before the layers found blank were: undone, they may bring paint back)
        self.blank.values_mut().for_each(|since| *since = history.steps_made);
        self.next_plane = history.next_plane;
        self.stores = stores;
        self.set_selection(gpu, selection.as_deref());
        Ok(())
    }
}

fn keep_store(store: &LayerStore) -> file::Store {
    file::Store { kind: store.kind, planes: store.planes.clone(), material: store.material.clone() }
}
