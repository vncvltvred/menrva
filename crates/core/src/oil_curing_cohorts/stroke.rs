//! One bounded, revision-once age-aware material stroke.
//! Real contact masks are supplied by the native raster owner. A transient
//! brush has distinct existing-cohort lots and one explicitly fresh lot.
//! No age reconstruction, direct RGB use, nonlocal flux, or automatic time.
//! Newly picked paint cannot be deposited until a later actual dab. Fixed
//! network is never picked up or moved; old mobile left on the brush at lift
//! is a typed export receipt, not automatically fresh paint for another stroke.
use super::*;
use crate::oil_transport::{BRUSH_CAP, Motion, ONE, Rates, StockPortions, cumulative_quota_delta, pickup_partition};
#[cfg(test)]
mod binder_tests;
#[cfg(test)]
mod crowding_tests;
#[cfg(test)]
mod depth_flow_tests;
mod flow;
#[cfg(test)]
mod volatile_gradient_tests;
pub use flow::{CohortFlow, FlowPrepared, FlowPulse, FlowReceipt};
use std::collections::BTreeMap;

pub const MAX_DABS: usize = 512;
pub const MAX_CONTACT_CELLS: usize = 1_048_576;
pub const MAX_STROKE_WORK: u64 = 64_000_000;

#[derive(Clone, Copy)]
pub struct Pulse<'a> {
    pub rect: Rect,
    pub writable: &'a [bool],
    pub touch: &'a [u16],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReturnedLot {
    /// None is unused fresh introduced supply (NOT aged returned paint).
    pub cohort: Option<CohortId>,
    pub stock: Stock,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub introduced: [u32; CHANNELS],
    pub returned_fresh: [u32; CHANNELS],
    pub returned_existing: Totals,
    pub deposited_fresh: Totals,
    pub picked: u64,
    pub deposited: u64,
    pub pulses: u16,
    pub contact_cells: u32,
    pub dirty: Option<Dirty>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct SupplyKey {
    layer: u64,
    extent: Extent,
    revision: u64,
    born: u64,
    chemistry: Chemistry,
    stock: Stock,
}
impl SupplyKey {
    fn of(s: &FreshSupply) -> Self {
        Self {
            layer: s.layer,
            extent: s.extent,
            revision: s.revision,
            born: s.born,
            chemistry: s.chemistry,
            stock: s.stock,
        }
    }
}

/// CPU stage, not canvas authority. Exact previous book bytes (one bounded
/// serialization) and finite fresh source remain available for stale checks.
/// Host additionally revalidates its canvas/layer generation, real raw ROI,
/// palette identity, and publishes visible/raw/book/history atomically.
pub struct Prepared {
    owner: Owner,
    before: Vec<u8>,
    source: Option<SupplyKey>,
    after: Layer,
    returned: Vec<ReturnedLot>,
    receipt: Receipt,
}
impl Prepared {
    pub fn before_owner(&self) -> Owner {
        self.owner
    }
    pub fn after(&self) -> &Layer {
        &self.after
    }
    pub fn receipt(&self) -> Receipt {
        self.receipt
    }
    pub fn returned(&self) -> &[ReturnedLot] {
        &self.returned
    }
    pub fn revalidate(&self, current: &Layer, source: Option<&FreshSupply>) -> Result<(), Error> {
        if self.owner != current.owner || self.before != current.encode() || self.source != source.map(SupplyKey::of) {
            return Err(Error::Stale);
        }
        Ok(())
    }
    /// Pure reference commit. The real native GPU/history owner must commit
    /// the paired metadata and planes instead, under its own lock/epoch.
    pub fn commit_state(self, current: &mut Layer, source: Option<&mut FreshSupply>) -> Result<Receipt, Error> {
        self.revalidate(current, source.as_deref())?;
        let new_supply = Stock::new(self.receipt.returned_fresh)?;
        if let Some(s) = source {
            s.stock = new_supply;
            s.revision = self.after.owner.revision();
        }
        *current = self.after;
        Ok(self.receipt)
    }
}

type LotAmounts = [u32; CHANNELS];

fn lot_volume(a: LotAmounts) -> u32 {
    a.into_iter().sum()
}
fn lot_sum(lots: &[LotAmounts]) -> u64 {
    lots.iter().map(|a| u64::from(lot_volume(*a))).sum()
}
fn scale(n: u32, r: u16) -> u32 {
    (u64::from(n) * u64::from(r) / u64::from(ONE)) as u32
}
fn add_lot(dst: &mut LotAmounts, delivered: Amounts) -> Result<(), Error> {
    for (d, a) in dst.iter_mut().zip(delivered) {
        *d = d.checked_add(u32::from(a)).ok_or(Error::Capacity)?;
    }
    Ok(())
}
/// Exact deterministic prefix apportionment from admitted positive weights.
/// When budget<=weight sum, no donor exceeds its own offer.
fn share(budget: u64, prefix: u64, total: u64) -> u64 {
    if total == 0 { 0 } else { (u128::from(budget) * u128::from(prefix) / u128::from(total)) as u64 }
}

struct Brush {
    // Slots 1.. match actual CohortId. Slot 0 is finite unused fresh supply.
    lots: Vec<LotAmounts>,
    workability: Vec<u16>,
    // Only the opt-in chronological gradient consumes a separate exact
    // relative surface tracer per known cohort; no per-pixel chemistry.
    surface_tracer: Option<Vec<u16>>,
    cap: u32,
}
impl Brush {
    fn start(layer: &Layer, source: Option<&FreshSupply>, cap: u32, gradient: bool) -> Result<Self, Error> {
        if cap == 0 || cap > BRUSH_CAP {
            return Err(Error::Amount);
        }
        let mut lots = vec![[0; CHANNELS]; layer.cohorts.len() + 2];
        let mut workability = Vec::with_capacity(lots.len());
        let fresh = source.map_or(Stock::EMPTY, |s| s.stock);
        if fresh.volume() > cap {
            return Err(Error::Amount);
        }
        if let Some(s) = source {
            if s.layer != layer.owner.layer()
                || s.extent != layer.owner.extent()
                || s.revision != layer.owner.revision()
                || s.born != layer.clock
            {
                return Err(Error::Stale);
            }
            if fresh.volume() > 0 && fresh.binder() == 0 {
                return Err(Error::Amount);
            }
        }
        *lots.first_mut().ok_or(Error::Custody)? = fresh.units();
        workability.push(source.map_or(0, |s| fraction(s.chemistry.summary().surface.workability) as u16));
        workability.extend(layer.cohorts.iter().map(Cohort::workability_q16));
        // Reserved possible fresh cohort ID after first actual deposition.
        workability.push(workability.first().copied().unwrap_or(0));
        let surface_tracer = gradient.then(|| {
            let q = |film: &Chemistry| fraction(film.cells()[0].volatile) as u16;
            let fresh = source.map_or(0, |s| q(&s.chemistry));
            let mut rows = Vec::with_capacity(lots.len());
            rows.push(fresh);
            rows.extend(layer.cohorts.iter().map(|c| q(c.chemistry())));
            // Same admitted reserved fresh cohort slot as workability.
            // A held brush charge itself is not yet a surface cell.
            rows.push(fresh);
            rows
        });
        Ok(Self { lots, workability, surface_tracer, cap })
    }
    // The actual exposed volatile proxy is averaged by original mobile
    // binder units. Empty/fixed-only/pigment-only material is not a liquid
    // surface assigned an invented concentration of zero.
    fn mobile_surface_tracer(&self, parts: &[Fragment]) -> Result<Option<u16>, Error> {
        let q = self.surface_tracer.as_ref().ok_or(Error::Custody)?;
        let (mut binder, mut weighted) = (0u64, 0u64);
        for f in parts {
            let b = u64::from(f.mobile[BINDER]);
            if b != 0 {
                let v = q.get(f.cohort.raw() as usize).copied().ok_or(Error::Custody)?;
                binder += b;
                weighted += b * u64::from(v);
            }
        }
        Ok(weighted.checked_div(binder).map(|q| q as u16))
    }
    fn offers(&self) -> Vec<u64> {
        self.lots.iter().zip(&self.workability).map(|(a, q)| target(u64::from(lot_volume(*a)), u64::from(*q))).collect()
    }
    fn cohort_offer(&self, f: &Fragment) -> Result<u64, Error> {
        let q = self.workability.get(f.cohort.raw() as usize).copied().ok_or(Error::Custody)?;
        Ok(target(u64::from(volume(f.mobile)), u64::from(q)))
    }
}

/// Use the actual local mobile mixture, not reformulated age-lot offers.
/// These at-most-four stored fragments share one response gate; their
/// original per-cohort chemical workability remains a separate cap.
fn mobile_mix(parts: &[Fragment]) -> (u32, u32) {
    let (mut mobile, mut binder) = (0, 0);
    for f in parts {
        mobile += volume(f.mobile);
        binder += u32::from(f.mobile[BINDER]);
    }
    (mobile, binder)
}
fn crowding_gate(rates: Rates, parts: &[Fragment]) -> u16 {
    if rates.pigment_crowding == 0 {
        return ONE;
    }
    let (mobile, binder) = mobile_mix(parts);
    rates.crowding_gate(mobile, binder)
}
/// One local scan if either optional flow response is active. Depth uses
/// original total mobile stock; chemistry still limits eligible volume.
fn flow_gates(rates: Rates, parts: &[Fragment]) -> (u16, u16) {
    if rates.pigment_crowding == 0 && !rates.film_depth_enabled() {
        return (ONE, ONE);
    }
    let (mobile, binder) = mobile_mix(parts);
    (rates.crowding_gate(mobile, binder), rates.film_depth_gate(mobile))
}

#[derive(Clone, Copy)]
struct CellOffer {
    cell: u32,
    pickup: u32,
    weight: u32,
    space: u32,
    deposit: u32,
}

/// Exact before-state admission and worst-case bounds precede cloning or
/// mutation. A pulse is already-rasterized actual contact (0..=1024); a
/// forbidden cell is never read as a donor nor used as a receiver.
fn preflight(layer: &Layer, pulses: &[Pulse<'_>], rates: Rates, flow: bool) -> Result<u32, Error> {
    if pulses.len() > MAX_DABS {
        return Err(Error::Limit);
    }
    if rates.setting != 0 || (!flow && rates.flow_enabled()) {
        return Err(Error::Unsupported);
    }
    if !rates.valid() {
        return Err(Error::Amount);
    }
    let mut cells = 0usize;
    let mut area: Option<Dirty> = None;
    let extent = layer.owner.extent();
    for p in pulses {
        let (x, y, w, h) = p.rect.xywh();
        if Rect::new(extent, x, y, w, h)? != p.rect
            || p.writable.len() != p.rect.pixels()
            || p.touch.len() != p.rect.pixels()
            || p.touch.iter().any(|&q| q > ONE)
        {
            return Err(Error::Cell);
        }
        cells = cells.checked_add(p.rect.pixels()).ok_or(Error::Limit)?;
        if cells > MAX_CONTACT_CELLS {
            return Err(Error::Limit);
        }
        mark(&mut area, x, y);
        mark(&mut area, x + w - 1, y + h - 1);
    }
    if let Some(a) = area {
        // Same bounded union as the actual native path, not many scattered
        // independent ROIs. Native renderer separately requires its halo.
        Rect::new(extent, a.x0, a.y0, a.x1 - a.x0, a.y1 - a.y0).map_err(|_| Error::Limit)?;
    }
    // Per cell: row grouping, <=4 constituent pickup, <=65 distinct lot
    // shares/channel samples in worst case, plus bounded book lookup. Skip
    // actual zero contacts in the pulse, but charge their whole raster ROI.
    // Four optional per-face threshold evaluations, conservatively charged
    // only when flow and the new gate are enabled (zero preserves the old budget).
    let yield_work = if flow && rates.yield_threshold != 0 { 32 } else { 0 };
    // Four pressure-face drops/offers plus linear sidecar admission. The
    // disabled path has identical work admission to the previous version.
    let pressure_work = if flow && rates.pressure_squeeze != 0 { 32 } else { 0 };
    // Aggregate binder admission is O(cohorts) per pulse (not per
    // fragment); a local pickup may check each of its four real donors.
    let binder_cell = if rates.pickup > 0 { 80 } else { 0 };
    // Each enabled phase scans at most four actual mobile fragments and
    // evaluates one bounded integer composition response per donor.
    let crowding_pickup = if rates.pigment_crowding > 0 && rates.pickup > 0 { 32 } else { 0 };
    let crowding_flow = if rates.pigment_crowding > 0 && flow { 32 } else { 0 };
    // Film depth shares the bounded original mobile scan with crowding;
    // one independent integer response and per-face attenuation remain.
    let depth_flow = if flow && rates.film_depth_enabled() { 32 } else { 0 };
    // At most four original fragments per cell and four signed face offers.
    // Charge only the opt-in chronological mechanism.
    let gradient_flow = if flow && rates.volatile_gradient_drag != 0 { 64 } else { 0 };
    let binder_pulse = if rates.pickup > 0 || rates.deposit > 0 {
        (pulses.len() as u64).saturating_mul((layer.cohorts.len() as u64 + 2) * 48)
    } else {
        0
    };
    let per_cell = 64
        + (layer.cohorts.len() as u64 + 2) * 12
        + binder_cell
        + crowding_pickup
        + if flow { 192 + yield_work + pressure_work + crowding_flow + depth_flow + gradient_flow } else { 0 };
    if (cells as u64).saturating_mul(per_cell).saturating_add(binder_pulse) > MAX_STROKE_WORK {
        return Err(Error::Limit);
    }
    Ok(cells as u32)
}

/// Staged sparse cell map, loaded at most once per touched cell. Avoid O(n)
/// shifting of the full canonical fragment Vec for each pixel of each dab.
struct Stage<'a> {
    original: &'a Layer,
    after: Layer,
    changed: BTreeMap<u32, Vec<Fragment>>,
    rows: usize,
    fresh: Option<CohortId>,
    fresh_placed: Totals,
    dirty: Option<Dirty>,
}
impl<'a> Stage<'a> {
    fn start(original: &'a Layer) -> Self {
        Self {
            original,
            after: original.clone(),
            changed: BTreeMap::new(),
            rows: original.fragments.len(),
            fresh: None,
            fresh_placed: [0; CHANNELS],
            dirty: None,
        }
    }
    fn load(&mut self, cell: u32) -> Result<&mut Vec<Fragment>, Error> {
        use std::collections::btree_map::Entry;
        match self.changed.entry(cell) {
            Entry::Occupied(e) => Ok(e.into_mut()),
            Entry::Vacant(e) => Ok(e.insert(self.original.cell_fragments(cell)?.to_vec())),
        }
    }
    /// Bind fresh source only upon actual nonzero deposit. Retired cohorts
    /// never re-open, even if the user introduces fresh paint at the same tick.
    fn fresh_id(&mut self, source: Option<&FreshSupply>) -> Result<CohortId, Error> {
        if let Some(id) = self.fresh {
            return Ok(id);
        }
        let s = source.ok_or(Error::Custody)?;
        let existing = self
            .after
            .cohorts
            .iter()
            .position(|c| c.phase.retired_at.is_none() && c.born == self.after.clock && c.chemistry == s.chemistry);
        let i = existing.unwrap_or(self.after.cohorts.len());
        if i >= MAX_COHORTS {
            return Err(Error::Limit);
        }
        if existing.is_none() {
            self.after.cohorts.push(Cohort {
                born: self.after.clock,
                chemistry: s.chemistry,
                phase: ExportPhase::default(),
            });
        }
        let id = CohortId((i + 1) as u16);
        self.fresh = Some(id);
        Ok(id)
    }
    fn finish(mut self) -> Result<Layer, Error> {
        // Linear merge of untouched sorted rows and the (sorted) cell map.
        // Reuse the owned staging Vec where possible; no clones per dab.
        let old = std::mem::take(&mut self.after.fragments);
        let mut old = old.into_iter().peekable();
        let mut result = Vec::with_capacity(self.rows);
        for (cell, parts) in self.changed {
            while old.peek().is_some_and(|f| f.cell < cell) {
                if let Some(f) = old.next() {
                    result.push(f);
                }
            }
            while old.peek().is_some_and(|f| f.cell == cell) {
                let _ = old.next();
            }
            result.extend(parts);
        }
        result.extend(old);
        if result.len() != self.rows || result.len() > MAX_FRAGMENTS {
            return Err(Error::Custody);
        }
        self.after.fragments = result;
        Ok(self.after)
    }
}

/// A surviving cohort needs at least one binder unit in its aggregate
/// film inventory. Individual fragments may legitimately be pigment-only.
/// This is a representation/custody invariant, not a calibrated minimum
/// binder concentration or an inferred chemical formulation.
fn binderless(total: &Totals) -> bool {
    total[BINDER] == 0 && total.iter().any(|&n| n != 0)
}
fn biggest_pigment(available: LotAmounts) -> Option<usize> {
    // Stable lower index on ties; affect only a genuinely positive pigment
    // already in this same donor or allocated sample.
    let mut best = None;
    let mut best_value = 0;
    for (i, &value) in available.iter().take(BINDER).enumerate() {
        if value > best_value {
            best = Some(i);
            best_value = value;
        }
    }
    best
}
fn debit_totals(mut total: Totals, sample: LotAmounts) -> Result<Totals, Error> {
    for (a, b) in total.iter_mut().zip(sample) {
        *a = a.checked_sub(u64::from(b)).ok_or(Error::Custody)?;
    }
    Ok(total)
}

/// Exact projected COHORT totals after all admitted pre-dab deposits and
/// the local pickups processed so far. Derive pre-dab inventory from the
/// once-counted original film, actual fresh placement and already carried
/// age-lots; cardinal flow conserves these totals. No full fragment scan
/// per dab, new saved metadata, unrelated relocation or extra stock.
struct BinderProjection {
    totals: Vec<Totals>,
}
impl BinderProjection {
    fn pre_dab(stage: &Stage<'_>, brush: &Brush, original: &[Custody]) -> Result<Self, Error> {
        let mut totals = vec![[0; CHANNELS]; brush.lots.len()];
        for (i, c) in original.iter().enumerate() {
            *totals.get_mut(i + 1).ok_or(Error::Custody)? = c.total();
        }
        if let Some(id) = stage.fresh {
            let total = totals.get_mut(id.raw() as usize).ok_or(Error::Custody)?;
            for (a, b) in total.iter_mut().zip(stage.fresh_placed) {
                *a = a.checked_add(b).ok_or(Error::Custody)?;
            }
        }
        // Slot zero is unused introduced supply, never an existing film lot.
        for (total, lot) in totals.iter_mut().zip(&brush.lots).skip(1) {
            *total = debit_totals(*total, *lot)?;
            if binderless(total) {
                return Err(Error::Custody);
            }
        }
        Ok(Self { totals })
    }

    /// Every sample was debited from its PRE-dab brush lot already; copy
    /// its exact volume into the projection, then (only if a new/surviving
    /// film would otherwise contain no binder) replace one sampled pigment
    /// with a binder from THE SAME lot's pre-dab unsent remainder.
    /// Do this before StockPortions splits the sample across destinations.
    fn plan(
        &mut self,
        targets: &[Option<CohortId>],
        samples: &mut [LotAmounts],
        remaining: &mut [LotAmounts],
    ) -> Result<(), Error> {
        if targets.len() != samples.len() || samples.len() != remaining.len() {
            return Err(Error::Custody);
        }
        let mut candidates = vec![None; self.totals.len()];
        for (i, (&id, sample)) in targets.iter().zip(samples.iter()).enumerate() {
            let Some(id) = id else {
                if *sample != [0; CHANNELS] {
                    return Err(Error::Custody);
                }
                continue;
            };
            let at = id.raw() as usize;
            let total = self.totals.get_mut(at).ok_or(Error::Custody)?;
            for (a, b) in total.iter_mut().zip(sample) {
                *a = a.checked_add(u64::from(*b)).ok_or(Error::Custody)?;
            }
            let candidate = candidates.get_mut(at).ok_or(Error::Custody)?;
            if remaining.get(i).ok_or(Error::Custody)?[BINDER] > 0
                && biggest_pigment(*sample).is_some()
                && candidate.is_none()
            {
                *candidate = Some(i);
            }
        }
        for (i, total) in self.totals.iter_mut().enumerate().skip(1) {
            if !binderless(total) {
                continue;
            }
            let slot = candidates.get(i).copied().flatten().ok_or(Error::BinderCustody)?;
            let sample = samples.get_mut(slot).ok_or(Error::Custody)?;
            let rest = remaining.get_mut(slot).ok_or(Error::Custody)?;
            let pigment = biggest_pigment(*sample).ok_or(Error::BinderCustody)?;
            let pigment_sample = sample.get_mut(pigment).ok_or(Error::Custody)?;
            *pigment_sample = pigment_sample.checked_sub(1).ok_or(Error::Custody)?;
            sample[BINDER] = sample[BINDER].checked_add(1).ok_or(Error::Capacity)?;
            let pigment_rest = rest.get_mut(pigment).ok_or(Error::Custody)?;
            *pigment_rest = pigment_rest.checked_add(1).ok_or(Error::Capacity)?;
            rest[BINDER] = rest[BINDER].checked_sub(1).ok_or(Error::Custody)?;
            let pigment_total = total.get_mut(pigment).ok_or(Error::Custody)?;
            *pigment_total = pigment_total.checked_sub(1).ok_or(Error::Custody)?;
            total[BINDER] = 1;
        }
        Ok(())
    }

    /// The cyclic quota's chosen local sample is exact unless it would
    /// take the final cohort binder while some film remains. Then swap
    /// ONE binder for one mobile pigment left in THIS donor. If impossible,
    /// the entire staged stroke refuses; fixed pigment or another cell
    /// cannot be used to make up the requested amount.
    fn pick(&mut self, id: CohortId, donor: Amounts, mut sample: LotAmounts) -> Result<Amounts, Error> {
        let mut left = [0u32; CHANNELS];
        for ((l, n), q) in left.iter_mut().zip(donor).zip(sample) {
            *l = u32::from(n).checked_sub(q).ok_or(Error::Custody)?;
        }
        let total = self.totals.get_mut(id.raw() as usize).ok_or(Error::Custody)?;
        let mut after = debit_totals(*total, sample)?;
        if binderless(&after) {
            if sample[BINDER] == 0 {
                return Err(Error::BinderCustody);
            }
            let pigment = biggest_pigment(left).ok_or(Error::BinderCustody)?;
            sample[BINDER] -= 1;
            let pigment_sample = sample.get_mut(pigment).ok_or(Error::Custody)?;
            *pigment_sample = pigment_sample.checked_add(1).ok_or(Error::Capacity)?;
            after = debit_totals(*total, sample)?;
            if binderless(&after) {
                return Err(Error::Custody);
            }
        }
        *total = after;
        let mut out = [0; CHANNELS];
        for (o, n) in out.iter_mut().zip(sample) {
            *o = u16::try_from(n).map_err(|_| Error::Custody)?;
        }
        Ok(out)
    }
    fn admitted(&self) -> bool {
        !self.totals.iter().skip(1).any(binderless)
    }
}

/// One real contact pulse against its complete admitted footprint. Pickup
/// wants and deposit headroom/weights come strictly from pre-dab cells;
/// pickup capacity and deposit offers from pre-dab brush. A newly emptied
/// cell does not lend extra deposit space; newly picked material stays in
/// 'got' until every cell of this dab is processed.
fn pulse(
    stage: &mut Stage<'_>,
    source: Option<&FreshSupply>,
    brush: &mut Brush,
    p: Pulse<'_>,
    rates: Rates,
    receipt: &mut Receipt,
    original: &[Custody],
) -> Result<(), Error> {
    let (x, y, w, _h) = p.rect.xywh();
    let canvas_w = stage.original.owner.extent().size().0;
    let mut contacts = Vec::with_capacity(p.rect.pixels());
    let mut total_pick = 0u64;
    let mut total_weight = 0u64;
    let mut max_touch = 0u16;
    for (i, (&allowed, &touch)) in p.writable.iter().zip(p.touch).enumerate() {
        if !allowed || touch == 0 {
            continue;
        }
        let cell = (y + (i as u32 / w)) * canvas_w + x + (i as u32 % w);
        let part = stage.load(cell)?;
        let mut offer = 0u64;
        let mut height = 0u32;
        for f in part.iter() {
            offer += brush.cohort_offer(f)?;
            height += f.height();
        }
        let space = CELL_CAP.checked_sub(height).ok_or(Error::Custody)?;
        let pickup = if rates.pickup == 0 {
            0
        } else {
            let crowd = crowding_gate(rates, part);
            scale(scale(rates.wet_response_with_crowding(offer as u32, crowd), rates.pickup), touch)
        };
        let weight = if space > 0 { u32::from(touch) } else { 0 };
        if weight > 0 {
            max_touch = max_touch.max(touch);
        }
        if pickup > 0 || weight > 0 {
            contacts.push(CellOffer { cell, pickup, weight, space, deposit: 0 });
            total_pick += u64::from(pickup);
            total_weight += u64::from(weight);
        }
    }
    let pre_brush = lot_sum(&brush.lots);
    let free = u64::from(brush.cap).checked_sub(pre_brush).ok_or(Error::Custody)?;
    let pick_budget = total_pick.min(free);
    let offers = brush.offers();
    let offered = offers.iter().sum::<u64>();
    let dep_budget = u64::from(scale(scale(offered as u32, rates.deposit), max_touch));
    // Choose the actually accepted total from the original footprint and
    // receiver headroom. Do not redistribute capacity-clipped shares or
    // obtain room from this dab's pickup.
    let (mut dep_prefix, mut dep_assigned, mut accepted) = (0u64, 0u64, 0u32);
    for c in &mut contacts {
        dep_prefix += u64::from(c.weight);
        let dn = share(dep_budget, dep_prefix, total_weight);
        c.deposit = ((dn - dep_assigned) as u32).min(c.space);
        dep_assigned = dn;
        accepted = accepted.checked_add(c.deposit).ok_or(Error::Custody)?;
    }
    if dep_assigned != dep_budget || u64::from(accepted) > offered {
        return Err(Error::Custody);
    }
    // Fix the age-lot quotas against their ORIGINAL workability offers,
    // then take one canonical proportional channel sample from each lot.
    // The sample is still pre-dab brush stock, not newly picked material.
    // No u16 cell cap applies to this cross-cell sample itself.
    let mut projection = BinderProjection::pre_dab(stage, brush, original)?;
    let mut lot_prefix = Vec::with_capacity(brush.lots.len() + 1);
    lot_prefix.push(0u32);
    let mut sampled = Vec::with_capacity(brush.lots.len());
    let mut targets = Vec::with_capacity(brush.lots.len());
    let (mut pref, mut prior) = (0u64, 0u64);
    for (i, (lot, offer)) in brush.lots.iter_mut().zip(offers).enumerate() {
        pref += offer;
        let upto = share(u64::from(accepted), pref, offered);
        let take = (upto - prior) as u32;
        if u64::from(take) > offer {
            return Err(Error::Custody);
        }
        let mut stock = Stock::new(*lot)?;
        if take > stock.volume() {
            return Err(Error::Custody);
        }
        sampled.push(stock.take(take).units());
        *lot = stock.units();
        // This is the accepted aggregate quota, not a speculative fresh
        // cohort. Its eventual recipient parcels sum exactly to take.
        let id = if take == 0 {
            None
        } else if i == 0 {
            Some(stage.fresh_id(source)?)
        } else {
            let id = CohortId(i as u16);
            if stage.after.cohort(id).is_none_or(|c| c.phase.retired_at.is_some()) {
                return Err(Error::Custody);
            }
            Some(id)
        };
        targets.push(id);
        lot_prefix.push(u32::try_from(upto).map_err(|_| Error::Custody)?);
        prior = upto;
    }
    if prior != u64::from(accepted) {
        return Err(Error::Custody);
    }
    projection.plan(&targets, &mut sampled, &mut brush.lots)?;
    let mut samples =
        sampled.into_iter().map(|a| Stock::new(a).map(StockPortions::new)).collect::<Result<Vec<_>, _>>()?;
    let mut shares = vec![0u32; samples.len()];
    let mut got = vec![[0; CHANNELS]; brush.lots.len()];
    // Same exact positive cohort eligibility shares a numerical period.
    // Channel periods are separately keyed by the actual lot and original
    // local mobile stock; neither changes donor capacity or cohort identity.
    let mut cohort_periods = std::collections::HashMap::new();
    let mut channel_periods = std::collections::HashMap::new();
    let (mut pick_prefix, mut pick_assigned) = (0u64, 0u64);
    let mut placed = 0u32;
    for c in contacts {
        pick_prefix += u64::from(c.pickup);
        let pn = share(pick_budget, pick_prefix, total_pick);
        let picked = (pn - pick_assigned) as u32;
        let deposit = c.deposit;
        pick_assigned = pn;
        if picked == 0 && deposit == 0 {
            continue;
        }

        // The max four rows of this cell are small and the local stage is
        // owned. Do not take a mutable map borrow across fresh-ID allocation.
        let mut parts = stage.changed.remove(&c.cell).ok_or(Error::Custody)?;
        let old = parts.clone();
        if picked > 0 {
            let mut weights = [0u32; MAX_COHORTS_PER_CELL];
            let mut key = [0u64; MAX_COHORTS_PER_CELL];
            let mut slots = [0usize; MAX_COHORTS_PER_CELL];
            let mut count = 0;
            for (i, part) in parts.iter().enumerate() {
                let w = u32::try_from(brush.cohort_offer(part)?).map_err(|_| Error::Custody)?;
                if w == 0 {
                    continue;
                }
                *weights.get_mut(count).ok_or(Error::Capacity)? = w;
                *key.get_mut(count).ok_or(Error::Capacity)? = (u64::from(part.cohort.raw()) << 32) | u64::from(w);
                *slots.get_mut(count).ok_or(Error::Capacity)? = i;
                count += 1;
            }
            let shares = pickup_partition(&mut cohort_periods, key, weights, picked).ok_or(Error::Custody)?;
            for i in 0..count {
                let take = *shares.get(i).ok_or(Error::Custody)?;
                if take == 0 {
                    continue;
                }
                if take > *weights.get(i).ok_or(Error::Custody)? {
                    return Err(Error::Custody);
                }
                let part = parts.get_mut(*slots.get(i).ok_or(Error::Custody)?).ok_or(Error::Custody)?;
                let source = part.mobile;
                let units =
                    pickup_partition(&mut channel_periods, (part.cohort.raw(), source), source.map(u32::from), take)
                        .ok_or(Error::Custody)?;
                if units.iter().any(|&n| n > CELL_CAP) {
                    return Err(Error::Custody);
                }
                let amount = projection.pick(part.cohort, source, units)?;
                for (old, q) in part.mobile.iter_mut().zip(amount) {
                    *old = old.checked_sub(q).ok_or(Error::Custody)?;
                }
                let lot = got.get_mut(part.cohort.raw() as usize).ok_or(Error::Custody)?;
                add_lot(lot, amount)?;
            }
            parts.retain(|f| !f.empty());
            receipt.picked += u64::from(picked);
        }

        if deposit > 0 {
            let end = placed.checked_add(deposit).filter(|&n| n <= accepted).ok_or(Error::Custody)?;
            cumulative_quota_delta(&lot_prefix, placed, end, &mut shares).ok_or(Error::Custody)?;
            placed = end;
            for (i, (sample, &take)) in samples.iter_mut().zip(&shares).enumerate() {
                if take == 0 {
                    continue;
                }
                let units = sample.take(take).ok_or(Error::Custody)?.units();
                // Every portion is below the unchanged recipient CELL_CAP.
                if units.iter().any(|&q| q > CELL_CAP) {
                    return Err(Error::Custody);
                }
                let amount = units.map(|q| q as u16);
                let id = targets.get(i).copied().flatten().ok_or(Error::Custody)?;
                if i == 0 {
                    for (v, q) in stage.fresh_placed.iter_mut().zip(amount) {
                        *v += u64::from(q);
                    }
                }
                match parts.binary_search_by_key(&id, |f| f.cohort) {
                    Ok(at) => combine(&mut parts.get_mut(at).ok_or(Error::Custody)?.mobile, amount)?,
                    Err(at) => {
                        if parts.len() >= MAX_COHORTS_PER_CELL {
                            return Err(Error::Limit);
                        }
                        parts.insert(at, Fragment { cell: c.cell, cohort: id, mobile: amount, fixed: [0; CHANNELS] });
                    }
                }
            }
            receipt.deposited += u64::from(deposit);
        }
        if parts.iter().map(|f| f.height()).sum::<u32>() > CELL_CAP {
            return Err(Error::Capacity);
        }
        stage.rows =
            stage.rows.checked_sub(old.len()).ok_or(Error::Custody)?.checked_add(parts.len()).ok_or(Error::Limit)?;
        if stage.rows > MAX_FRAGMENTS {
            return Err(Error::Limit);
        }
        if parts != old {
            mark(&mut stage.dirty, c.cell % canvas_w, c.cell / canvas_w);
        }
        stage.changed.insert(c.cell, parts);
    }
    if pick_assigned != pick_budget
        || placed != accepted
        || samples.iter().any(|s| s.remaining() != 0)
        || !projection.admitted()
    {
        return Err(Error::Custody);
    }
    for (lot, picked) in brush.lots.iter_mut().zip(got) {
        for (a, b) in lot.iter_mut().zip(picked) {
            *a = a.checked_add(b).ok_or(Error::Capacity)?;
        }
    }
    if lot_sum(&brush.lots) > u64::from(brush.cap) {
        return Err(Error::Custody);
    }
    Ok(())
}

fn cohort_sums(layer: &Layer) -> Result<Vec<Custody>, Error> {
    let mut sums = vec![Custody::default(); layer.cohorts.len()];
    for f in &layer.fragments {
        sums.get_mut(f.cohort.index().ok_or(Error::Custody)?).ok_or(Error::Custody)?.add(f);
    }
    Ok(sums)
}

/// Stage one whole native stroke. Input remains untouched if any pulse,
/// bounds/overlap/quota, stale owner, binder/phase, or exact receipt fails.
/// Only one full Layer clone, one sparse merge and one owner revision.
/// Source must be a real FreshSupply from this exact model tick/revision.
/// A None source is an empty finite brush for genuine age-aware wet mixing.
pub fn stage(
    layer: &Layer,
    expected: Owner,
    source: Option<&FreshSupply>,
    capacity: u32,
    pulses: &[Pulse<'_>],
    rates: Rates,
) -> Result<Option<Prepared>, Error> {
    stage_inner(layer, expected, source, capacity, pulses, None, None, rates, flow::advect_with_pressure)
        .map(|p| p.map(|(prepared, _)| prepared))
}

/// Distinct opt-in age-aware flow. The caller must supply the actual
/// normalized signed raster tangent for every settled contact, not a guessed
/// displacement; the old stage still refuses unsupported flow exactly.
pub fn stage_with_flow(
    layer: &Layer,
    expected: Owner,
    source: Option<&FreshSupply>,
    capacity: u32,
    pulses: &[FlowPulse<'_>],
    rates: Rates,
) -> Result<Option<FlowPrepared>, Error> {
    stage_with_flow_pressures(layer, expected, source, capacity, pulses, None, rates)
}
/// Native continuous pressure supplied as a separately admitted plane per
/// actual settled contact. Public legacy FlowPulse needs no new fields.
pub(crate) fn stage_with_flow_pressures(
    layer: &Layer,
    expected: Owner,
    source: Option<&FreshSupply>,
    capacity: u32,
    pulses: &[FlowPulse<'_>],
    pressures: Option<&[&[u16]]>,
    rates: Rates,
) -> Result<Option<FlowPrepared>, Error> {
    stage_with_flow_using(layer, expected, source, capacity, pulses, pressures, rates, flow::advect_with_pressure)
}
#[cfg(test)]
pub(crate) fn stage_with_flow_fresh_reference(
    layer: &Layer,
    expected: Owner,
    source: Option<&FreshSupply>,
    capacity: u32,
    pulses: &[FlowPulse<'_>],
    rates: Rates,
) -> Result<Option<FlowPrepared>, Error> {
    if rates.volatile_gradient_drag != 0 {
        return Err(Error::Unsupported);
    }
    stage_with_flow_using(
        layer,
        expected,
        source,
        capacity,
        pulses,
        None,
        rates,
        |stage, brush, pulse, motion, pressure, rates, receipt, scratch| {
            debug_assert!(pressure.is_none());
            flow::fresh_reference::advect_fresh_reference(stage, brush, pulse, motion, rates, receipt, scratch)
        },
    )
}
fn stage_with_flow_using<F>(
    layer: &Layer,
    expected: Owner,
    source: Option<&FreshSupply>,
    capacity: u32,
    pulses: &[FlowPulse<'_>],
    pressures: Option<&[&[u16]]>,
    rates: Rates,
    advect: F,
) -> Result<Option<FlowPrepared>, Error>
where
    F: for<'a, 'b> FnMut(
        &mut Stage<'a>,
        &Brush,
        Pulse<'b>,
        Motion,
        Option<&[u16]>,
        Rates,
        &mut FlowReceipt,
        &mut flow::FlowScratch,
    ) -> Result<(), Error>,
{
    if pulses.len() > MAX_DABS {
        return Err(Error::Limit);
    }
    if pulses.iter().any(|p| !flow::valid_motion(p.motion)) {
        return Err(Error::Amount);
    }
    let contacts = pulses.iter().map(|p| p.contact).collect::<Vec<_>>();
    let motions = pulses.iter().map(|p| p.motion).collect::<Vec<_>>();
    stage_inner(layer, expected, source, capacity, &contacts, Some(&motions), pressures, rates, advect)
        .map(|p| p.map(|(prepared, flow)| FlowPrepared { prepared, flow }))
}

fn stage_inner<F>(
    layer: &Layer,
    expected: Owner,
    source: Option<&FreshSupply>,
    capacity: u32,
    pulses: &[Pulse<'_>],
    motions: Option<&[Motion]>,
    pressures: Option<&[&[u16]]>,
    rates: Rates,
    mut advect: F,
) -> Result<Option<(Prepared, FlowReceipt)>, Error>
where
    F: for<'a, 'b> FnMut(
        &mut Stage<'a>,
        &Brush,
        Pulse<'b>,
        Motion,
        Option<&[u16]>,
        Rates,
        &mut FlowReceipt,
        &mut flow::FlowScratch,
    ) -> Result<(), Error>,
{
    layer.check(expected)?;
    if motions.is_some_and(|m| m.len() != pulses.len()) {
        return Err(Error::Custody);
    }
    let active_flow = motions.is_some() && rates.flow_enabled();
    let contact_cells = preflight(layer, pulses, rates, active_flow)?;
    // Validate the entire stroke before staging any stock, even if a later
    // contact is malformed. An empty admitted pressure list is valid only
    // for a genuinely empty opt-in stroke.
    if pressures.is_some() != (rates.pressure_squeeze != 0) || pressures.is_some_and(|a| a.len() != pulses.len()) {
        return Err(Error::Amount);
    }
    if let Some(pressures) = pressures {
        for (p, &pressure) in pulses.iter().zip(pressures) {
            let contact = transport::Contact { writable: p.writable, touch: p.touch, motion: Motion::default() };
            if !rates.valid_pressure(contact, Some(pressure)) {
                return Err(Error::Amount);
            }
        }
    }
    let mut brush = Brush::start(layer, source, capacity, active_flow && rates.volatile_gradient_drag != 0)?;
    let introduced = source.map_or(Stock::EMPTY, |s| s.stock).units();
    let mut receipt = Receipt {
        introduced,
        returned_fresh: [0; CHANNELS],
        returned_existing: [0; CHANNELS],
        deposited_fresh: [0; CHANNELS],
        picked: 0,
        deposited: 0,
        pulses: pulses.len() as u16,
        contact_cells,
        dirty: None,
    };
    if pulses.is_empty() || (rates.pickup == 0 && rates.deposit == 0 && !active_flow) {
        return Ok(None);
    }
    // The same exact once-per-stroke original inventory serves the
    // projected per-pulse guard and the independent final export checks.
    let prior = cohort_sums(layer)?;
    let mut work = Stage::start(layer);
    let mut flux = FlowReceipt::default();
    let mut flow_scratch = flow::FlowScratch::default();
    for (i, &p) in pulses.iter().enumerate() {
        if active_flow {
            let m = motions.and_then(|m| m.get(i)).copied().ok_or(Error::Custody)?;
            let pressure = pressures.map(|a| a.get(i).copied().ok_or(Error::Custody)).transpose()?;
            advect(&mut work, &brush, p, m, pressure, rates, &mut flux, &mut flow_scratch)?;
        }
        if rates.pickup > 0 || rates.deposit > 0 {
            pulse(&mut work, source, &mut brush, p, rates, &mut receipt, &prior)?;
        }
    }
    flux.finalize()?;
    receipt.deposited_fresh = work.fresh_placed;
    receipt.dirty = work.dirty;
    let fresh_id = work.fresh;
    let mut after = work.finish()?;
    let sums = cohort_sums(&after)?;
    let mut returned = Vec::new();
    receipt.returned_fresh = *brush.lots.first().ok_or(Error::Custody)?;
    if receipt.returned_fresh != [0; CHANNELS] {
        returned.push(ReturnedLot { cohort: None, stock: Stock::new(receipt.returned_fresh)? });
    }
    for ((input, left), placed) in introduced.into_iter().zip(receipt.returned_fresh).zip(receipt.deposited_fresh) {
        if u64::from(input) != u64::from(left) + placed {
            return Err(Error::Custody);
        }
    }

    for (i, (cohort, sum)) in after.cohorts.iter_mut().zip(sums).enumerate() {
        let id = CohortId((i + 1) as u16);
        let before = prior.get(i).copied().unwrap_or_default();
        let remaining = sum.total();
        let leaving = *brush.lots.get(i + 1).ok_or(Error::Custody)?;
        let introduced_here = if fresh_id == Some(id) { receipt.deposited_fresh } else { [0; CHANNELS] };
        if sum.fixed != before.fixed {
            return Err(Error::Custody);
        }
        for (((a, b), new), out) in before.total().into_iter().zip(remaining).zip(introduced_here).zip(leaving) {
            if a.checked_add(new) != b.checked_add(u64::from(out)) {
                return Err(Error::Custody);
            }
        }
        if leaving != [0; CHANNELS] {
            if cohort.phase.retired_at.is_some() {
                return Err(Error::Custody);
            }
            // A previously deposited lot really left at lift. Re-anchor
            // only then; moving/picking-and-redepositing without net export
            // does not change the ageing law.
            cohort.phase.q = cohort.network_q16();
            cohort.phase.fixed = sum.fixed;
            for ((old, out), overall) in
                cohort.phase.exported.iter_mut().zip(leaving).zip(&mut receipt.returned_existing)
            {
                *old = old.checked_add(u64::from(out)).ok_or(Error::Custody)?;
                *overall += u64::from(out);
            }
            if remaining == [0; CHANNELS] {
                cohort.phase.retired_at = Some(after.clock);
            }
            returned.push(ReturnedLot { cohort: Some(id), stock: Stock::new(leaving)? });
        }
    }
    for lot in brush.lots.iter().skip(after.cohorts.len() + 1) {
        if *lot != [0; CHANNELS] {
            return Err(Error::Custody);
        }
    }
    after.validate()?;
    for ((((old, new), fresh), unused), leaving) in layer
        .custody()
        .total()
        .into_iter()
        .zip(after.custody().total())
        .zip(introduced)
        .zip(receipt.returned_fresh)
        .zip(receipt.returned_existing)
    {
        if old + u64::from(fresh) != new + u64::from(unused) + leaving {
            return Err(Error::Custody);
        }
    }
    if after == *layer {
        return Ok(None);
    }
    after.owner = expected.advanced()?;
    Ok(Some((
        Prepared {
            owner: expected,
            before: layer.encode(),
            source: source.map(SupplyKey::of),
            after,
            returned,
            receipt,
        },
        flux,
    )))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oil_curing::{Medium, OilFamily};
    use crate::oil_transport::Motion;
    use crate::oil_transport_planes::{Dab, Tip};

    fn new_layer(w: u32, h: u32) -> Layer {
        Layer::empty(Owner::new(91, 5, Extent::new(w, h).unwrap(), planes::PALETTE_LAYOUT).unwrap()).unwrap()
    }
    fn stock(a: [u32; CHANNELS]) -> Stock {
        Stock::new(a).unwrap()
    }
    fn deposit(layer: &mut Layer, cell: u32, amount: [u32; CHANNELS], depth: f64) -> CohortId {
        let st = stock(amount);
        let mut fresh = layer.fresh_supply(st, Formulation::default(), depth, 1.0, 0.5).unwrap();
        layer.deposit(layer.owner(), &mut fresh, cell, true, st.volume()).unwrap().cohort
    }
    fn cell(layer: &Layer, x: u32, y: u32) -> Rect {
        Rect::new(layer.owner.extent(), x, y, 1, 1).unwrap()
    }
    fn point(rect: Rect) -> Pulse<'static> {
        Pulse { rect, writable: &[true], touch: &[ONE] }
    }
    fn rates(pickup: u16, deposit: u16) -> Rates {
        Rates { pickup, deposit, drag: 0, leveling: 0, setting: 0, ..Rates::default() }
    }
    fn raw(layer: &Layer) -> planes::RawPlanes {
        let (w, h) = layer.owner.extent().size();
        layer.projection(Rect::new(layer.owner.extent(), 0, 0, w, h).unwrap()).unwrap().into_planes()
    }
    fn sum3(a: Totals, b: [u32; CHANNELS], c: Totals) -> Totals {
        std::array::from_fn(|i| a[i] + u64::from(b[i]) + c[i])
    }

    #[test]
    fn actual_raster_finite_stroke_one_revision_and_exact_source_debit() {
        let mut l = new_layer(32, 32);
        let mut source =
            l.fresh_supply(stock([4000, 1000, 0, 0, 5000]), Formulation::default(), 1.0, 1.0, 0.5).unwrap();
        let mask = [255u8; 16];
        let tip = Tip::new(4, &mask).unwrap();
        let dabs = [
            Dab {
                center: [10.0, 12.0],
                radius: 3.,
                roundness: 0.6,
                angle: 0.2,
                alpha: 0.7,
                opacity: 0.8,
                flip: [false; 2],
            },
            Dab {
                center: [13.0, 12.0],
                radius: 3.,
                roundness: 0.8,
                angle: 0.3,
                alpha: 0.8,
                opacity: 0.8,
                flip: [false; 2],
            },
        ];
        let mut masks = Vec::new();
        for d in dabs {
            let r = planes::dab_roi(l.owner.extent(), d).unwrap().unwrap();
            let m = planes::raster_contact(l.owner.extent(), r, d, tip, &vec![true; r.pixels()], Motion::default())
                .unwrap();
            masks.push((r, m));
        }
        let pulses = masks
            .iter()
            .map(|(rect, m)| Pulse { rect: *rect, writable: m.writable(), touch: m.touch() })
            .collect::<Vec<_>>();
        let before = l.encode();
        let old = l.owner();
        let p = stage(&l, old, Some(&source), 20000, &pulses, rates(0, ONE / 2)).unwrap().unwrap();
        assert_eq!(l.encode(), before);
        assert_eq!(source.stock().volume(), 10000);
        assert_eq!(p.after().owner().revision(), old.revision() + 1);
        assert_eq!(p.after().clock(), 0);
        assert_eq!(p.after().cohorts().len(), 1);
        assert!(p.receipt().deposited > 0 && p.receipt().picked == 0);
        assert!(p.receipt().dirty.is_some());
        assert!(p.after().encode().starts_with(MAGIC));
        let r = p.receipt();
        let projected = raw(p.after());
        let placed: Totals = std::array::from_fn(|i| u64::from(r.introduced[i] - r.returned_fresh[i]));
        assert_eq!(p.after().custody().total(), placed);
        p.commit_state(&mut l, Some(&mut source)).unwrap();
        assert_eq!(source.stock().units(), r.returned_fresh);
        assert_eq!(raw(&l), projected);
        assert_eq!(Layer::decode_checked(l.owner(), &l.encode(), &projected).unwrap(), l);
    }

    #[test]
    fn empty_brush_cannot_redeposit_on_first_dab_but_later_dab_moves_actual_same_age() {
        let mut l = new_layer(3, 1);
        let id = deposit(&mut l, 0, [1000, 0, 0, 0, 1000], 0.5);
        let c0 = point(cell(&l, 0, 0));
        let c1 = point(cell(&l, 1, 0));
        let a = stage(&l, l.owner(), None, 5000, &[c0], rates(ONE, ONE)).unwrap().unwrap();
        assert_eq!(a.receipt().picked, 2000);
        assert_eq!(a.receipt().deposited, 0);
        assert_eq!(a.after().cell(0).unwrap().height(), 0);
        assert_eq!(a.after().cell(1).unwrap().height(), 0);
        assert_eq!(a.returned()[0].cohort, Some(id));
        assert_eq!(a.returned()[0].stock.volume(), 2000);
        // A later genuine dab, in the same staged stroke, carries the very
        // same cohort. It does not retire/re-anchor when all pickup returns.
        let b = stage(&l, l.owner(), None, 5000, &[c0, c1], rates(ONE, ONE)).unwrap().unwrap();
        assert_eq!(b.receipt().picked, 2000);
        assert_eq!(b.receipt().deposited, 2000);
        assert!(b.returned().is_empty());
        assert_eq!(b.after().cohorts().len(), 1);
        assert_eq!(b.after().cohort(id), l.cohort(id));
        assert_eq!(b.after().cell_fragments(1).unwrap()[0].cohort(), id);
        assert_eq!(b.after().custody(), l.custody());
        assert!(b.after().encode().starts_with(MAGIC));
    }

    #[test]
    fn aged_export_preserves_existing_network_and_future_conditioned_phase_after_reopen() {
        let mut l = new_layer(3, 1);
        let id = deposit(&mut l, 0, [4000, 1000, 1000, 0, 6000], 0.5);
        l.advance(l.owner(), Environment::default(), 8 * 48).unwrap();
        let q = l.cohort(id).unwrap().network_q16();
        let old = l.cohort_custody(id).unwrap();
        assert!(q > 0 && old.fixed[BINDER] > 0);
        let a = stage(&l, l.owner(), None, 6000, &[point(cell(&l, 0, 0))], rates(ONE, 0)).unwrap().unwrap();
        let current = a.after().cohort_custody(id).unwrap();
        assert_eq!(current.fixed, old.fixed);
        assert!(a.receipt().returned_existing[BINDER] > 0);
        assert!(current.fixed[BINDER] > target(current.total()[BINDER], u64::from(q)));
        let next = a.after().cohort(id).unwrap();
        assert_eq!(next.anchor_q16(), q);
        assert_eq!(next.anchor_fixed(), old.fixed);
        assert_eq!(next.exported(), a.receipt().returned_existing);
        assert!(a.after().encode().starts_with(EXPORT_MAGIC));
        assert_eq!(a.after().encode().len(), HEADER + COHORT_BYTES + EXPORT_BYTES + FRAGMENT_BYTES);
        let raw_before = raw(a.after());
        let mut b = Layer::decode_checked(a.after().owner(), &a.after().encode(), &raw_before).unwrap();
        a.commit_state(&mut l, None).unwrap();
        assert_eq!(l, b);
        let climate = Environment::new(26.0, 0.6, 0.85, 1.0).unwrap();
        l.advance(l.owner(), climate, 8 * 24).unwrap();
        b.advance(b.owner(), climate, 8 * 24).unwrap();
        assert_eq!(l.encode(), b.encode());
        let newer = l.cohort_custody(id).unwrap();
        let nq = l.cohort(id).unwrap().network_q16();
        assert!(nq > q);
        assert_eq!(newer.total(), current.total());
        for i in 0..CHANNELS {
            let expected = old.fixed[i] + (current.total()[i] - old.fixed[i]) * u64::from(nq - q) / (Q - u64::from(q));
            assert_eq!(newer.fixed[i], expected);
        }
        assert!(newer.fixed[BINDER] > old.fixed[BINDER]);

        // A second actual export re-anchors the future remaining material,
        // never deleting prior exported mass or existing network.
        let a = stage(&l, l.owner(), None, 1000, &[point(cell(&l, 0, 0))], rates(ONE, 0)).unwrap().unwrap();
        let c = a.after().cohort(id).unwrap();
        assert_eq!(c.anchor_fixed(), newer.fixed);
        assert_eq!(c.anchor_q16(), nq);
        assert_eq!(
            c.exported(),
            std::array::from_fn(|i| l.cohort(id).unwrap().exported()[i] + a.receipt().returned_existing[i])
        );
        a.after().validate().unwrap();
    }

    #[test]
    fn genuine_mixed_fresh_and_previous_cohort_brush_carries_both_without_reset() {
        let mut l = new_layer(4, 1);
        let old = deposit(&mut l, 0, [6000, 0, 0, 0, 6000], 0.5);
        l.advance(l.owner(), Environment::default(), 8 * 24).unwrap();
        let old_chem = *l.cohort(old).unwrap().chemistry();
        let old_fixed = l.cell(0).unwrap().fixed();
        let spec = Formulation { oil: OilFamily::WalnutLike, medium: Medium::Neat };
        let s = l.fresh_supply(stock([0, 3000, 0, 0, 3000]), spec, 3.0, 1.0, 0.5).unwrap();
        let before = l.custody().total();
        let a = stage(
            &l,
            l.owner(),
            Some(&s),
            20000,
            &[point(cell(&l, 0, 0)), point(cell(&l, 1, 0))],
            rates(ONE / 2, ONE / 2),
        )
        .unwrap()
        .unwrap();
        let next = a.after();
        assert_eq!(next.cohorts().len(), 2);
        assert_eq!(*next.cohort(old).unwrap().chemistry(), old_chem);
        assert_eq!(next.cell(0).unwrap().fixed(), old_fixed);
        let parts = next.cell_fragments(1).unwrap();
        assert_eq!(parts.len(), 2);
        assert!(parts.iter().any(|p| p.cohort() == old && p.mobile()[0] > 0));
        let fresh = parts.iter().find(|p| p.cohort() != old).unwrap().cohort();
        assert_eq!(next.cohort(fresh).unwrap().born(), l.clock());
        assert_eq!(next.cohort(fresh).unwrap().chemistry().ticks(), 0);
        assert_eq!(next.cohort(fresh).unwrap().chemistry().formulation(), spec);
        assert!(parts.iter().any(|p| p.cohort() == fresh && p.mobile()[1] > 0));
        let r = a.receipt();
        assert_eq!(
            sum3(before, r.introduced, [0; CHANNELS]),
            sum3(next.custody().total(), r.returned_fresh, r.returned_existing)
        );
        assert!(r.picked > 0 && r.deposited > 0);
        assert_eq!(next.owner().revision(), l.owner().revision() + 1);
    }

    #[test]
    fn actual_wholly_exported_cohort_retires_and_never_resurrects_age() {
        let mut l = new_layer(2, 1);
        let old = deposit(&mut l, 0, [100, 0, 0, 0, 100], 1.0);
        let a = stage(&l, l.owner(), None, 1000, &[point(cell(&l, 0, 0))], rates(ONE, 0)).unwrap().unwrap();
        assert_eq!(a.after().cohort(old).unwrap().retired_at(), Some(0));
        assert_eq!(a.after().cohort(old).unwrap().exported(), [100, 0, 0, 0, 100]);
        assert!(a.after().fragments().is_empty());
        a.commit_state(&mut l, None).unwrap();
        // Identical fresh formulation and same model tick are not a license
        // to reuse a retired age ID.
        let fresh = deposit(&mut l, 1, [100, 0, 0, 0, 100], 1.0);
        assert_ne!(old, fresh);
        l.advance(l.owner(), Environment::default(), 8 * 24).unwrap();
        assert_eq!(l.cohort(old).unwrap().chemistry().ticks(), 0);
        assert_eq!(l.cohort(fresh).unwrap().chemistry().ticks(), 8 * 24);
        assert_eq!(Layer::decode_checked(l.owner(), &l.encode(), &raw(&l)).unwrap(), l);
    }

    #[test]
    fn same_tick_replacement_and_committed_empty_refill_are_distinct_chronology() {
        let mut l = new_layer(3, 1);
        let units = [100, 0, 0, 0, 100];
        let total = 200;
        let id = deposit(&mut l, 0, units, 0.5);
        let initial = *l.cohort(id).unwrap();
        assert_eq!(initial.workability_q16(), u16::MAX);
        let before = l.encode();
        let visible_stock = raw(&l);
        // Actual raster of one full admitted contact cell. It is a
        // controlled native mask fixture, not a measured physical pen tap.
        let dab =
            Dab { center: [0.5, 0.5], radius: 0.5, roundness: 1., angle: 0., alpha: 1., opacity: 1., flip: [false; 2] };
        let extent = l.owner.extent();
        let rect = planes::dab_roi(extent, dab).unwrap().unwrap();
        let mask = planes::raster_contact(
            extent,
            rect,
            dab,
            Tip::new(8, &[255; 64]).unwrap(),
            &vec![true; rect.pixels()],
            Motion::default(),
        )
        .unwrap();
        assert_eq!(mask.touch(), &[ONE, 0]);
        let p = Pulse { rect, writable: mask.writable(), touch: mask.touch() };

        // In the same actual pulse, the old untouched brush inventory
        // funds replacement before it receives the picked old lot. Fresh
        // chemistry and current birth tick are identical to the active ID.
        let mut s = l.fresh_supply(stock(units), Formulation::default(), 0.5, 1., 0.5).unwrap();
        let exchange = stage(&l, l.owner(), Some(&s), 400, &[p], rates(ONE, ONE)).unwrap().unwrap();
        assert_eq!(exchange.receipt().introduced, units);
        assert_eq!(exchange.receipt().deposited_fresh, units.map(u64::from));
        assert_eq!((exchange.receipt().picked, exchange.receipt().deposited), (total, total));
        assert_eq!(exchange.receipt().returned_fresh, [0; CHANNELS]);
        assert_eq!(exchange.returned(), &[ReturnedLot { cohort: Some(id), stock: stock(units) }]);
        let next = exchange.after();
        assert_eq!(next.cohorts().len(), 1);
        assert_eq!(next.fragments(), l.fragments());
        assert_eq!(raw(next), visible_stock, "identical pixels still record a real typed net turnover");
        assert_eq!(next.cohort(id).unwrap().retired_at(), None);
        assert_eq!(next.cohort(id).unwrap().exported(), units.map(u64::from));
        assert_eq!(next.cohort(id).unwrap().chemistry(), initial.chemistry());
        assert_eq!(next.clock(), 0);
        assert_eq!(next.owner().revision(), l.owner().revision() + 1);
        assert_ne!(next.encode(), before);
        assert_eq!(l.encode(), before);
        assert_eq!(s.stock().units(), units);
        let mut same = l.clone();
        exchange.commit_state(&mut same, Some(&mut s)).unwrap();
        assert_eq!(s.stock(), Stock::EMPTY);

        // A *separate committed* complete withdrawal retires the now
        // globally absent cohort. Decode the actual opaque empty planes
        // and retained export book before introducing identical fresh stock.
        let pickup = stage(&l, l.owner(), None, 400, &[p], rates(ONE, 0)).unwrap().unwrap();
        assert_eq!(pickup.receipt().picked, total);
        assert_eq!(pickup.receipt().deposited, 0);
        assert_eq!(pickup.returned(), &[ReturnedLot { cohort: Some(id), stock: stock(units) }]);
        pickup.commit_state(&mut l, None).unwrap();
        assert!(l.fragments().is_empty());
        let retired = *l.cohort(id).unwrap();
        assert_eq!(retired.retired_at(), Some(0));
        assert_eq!(retired.workability_q16(), 0);
        assert_eq!(retired.exported(), units.map(u64::from));
        assert!(l.encode().starts_with(EXPORT_MAGIC));
        let empty = raw(&l);
        assert_eq!(empty, planes::empty_full(extent));
        l = Layer::decode_checked(l.owner(), &l.encode(), &empty).unwrap();
        let mut refill = l.fresh_supply(stock(units), Formulation::default(), 0.5, 1., 0.5).unwrap();
        let refilled = stage(&l, l.owner(), Some(&refill), 400, &[p], rates(0, ONE)).unwrap().unwrap();
        assert_eq!(refilled.receipt().deposited, total);
        assert_eq!(refilled.receipt().picked, 0);
        assert!(refilled.returned().is_empty());
        refilled.commit_state(&mut l, Some(&mut refill)).unwrap();
        assert_eq!(refill.stock(), Stock::EMPTY);
        assert_eq!(l.cohorts().len(), 2);
        let fresh = l.fragments()[0].cohort();
        assert_ne!(fresh, id);
        assert_eq!(l.cohort(id), Some(&retired));
        assert_eq!(l.cohort(fresh).unwrap().born(), 0);
        assert_eq!(l.cohort(fresh).unwrap().chemistry(), initial.chemistry());
        assert_eq!(l.cohort(fresh).unwrap().retired_at(), None);
        assert_eq!(l.cohort(fresh).unwrap().exported(), [0; CHANNELS]);
        assert_eq!(raw(&l), raw(&same));
        assert_ne!(l.encode(), same.encode());
        assert_eq!(l.owner().revision(), same.owner().revision() + 1);
        assert_eq!(Layer::decode_checked(l.owner(), &l.encode(), &raw(&l)).unwrap(), l);
        l.advance(l.owner(), Environment::default(), 8 * 24).unwrap();
        same.advance(same.owner(), Environment::default(), 8 * 24).unwrap();
        assert_eq!(l.cohort(id), Some(&retired));
        assert_eq!(l.cohort(fresh).unwrap().chemistry().ticks(), 8 * 24);
        assert_eq!(same.cohort(id).unwrap().chemistry().ticks(), 8 * 24);
        assert_eq!(l.custody(), same.custody());
        assert_eq!(raw(&l), raw(&same));

        // A local cell may be empty across a committed lift while another
        // cell still owns this same globally active chemistry. It is not
        // a retired cohort and same-tick fresh replacement reuses its ID.
        let mut local = new_layer(3, 1);
        let original = deposit(&mut local, 0, units, 0.5);
        assert_eq!(deposit(&mut local, 1, units, 0.5), original);
        let empty_cell = stage(&local, local.owner(), None, 400, &[p], rates(ONE, 0)).unwrap().unwrap();
        empty_cell.commit_state(&mut local, None).unwrap();
        assert_eq!(local.cell(0).unwrap().height(), 0);
        assert_eq!(local.cell(1).unwrap().height(), total as u32);
        assert_eq!(local.cohort(original).unwrap().retired_at(), None);
        let mut source = local.fresh_supply(stock(units), Formulation::default(), 0.5, 1., 0.5).unwrap();
        let restored = stage(&local, local.owner(), Some(&source), 400, &[p], rates(0, ONE)).unwrap().unwrap();
        restored.commit_state(&mut local, Some(&mut source)).unwrap();
        assert_eq!(local.cohorts().len(), 1);
        assert_eq!(local.cell_fragments(0).unwrap()[0].cohort(), original);
        assert_eq!(local.cell_fragments(1).unwrap()[0].cohort(), original);
        assert_eq!(local.cohort(original).unwrap().exported(), units.map(u64::from));
        assert_eq!(local.cohort_custody(original).unwrap().total(), units.map(|v| u64::from(v) * 2));
    }

    #[test]
    fn original_cell_room_and_brush_space_not_reused_by_same_dab() {
        let mut l = new_layer(2, 1);
        deposit(&mut l, 0, [32000, 0, 0, 0, 33535], 1.0);
        let source = l.fresh_supply(stock([0, 1000, 0, 0, 1000]), Formulation::default(), 2.0, 1.0, 0.5).unwrap();
        let p = point(cell(&l, 0, 0));
        let a = stage(&l, l.owner(), Some(&source), 4000, &[p], rates(ONE, ONE)).unwrap().unwrap();
        assert_eq!(a.receipt().deposited, 0); // original cell full
        assert_eq!(a.receipt().picked, 2000); // original brush space only
        assert_eq!(a.receipt().returned_fresh, source.stock().units());
        let b = stage(&l, l.owner(), Some(&source), 4000, &[p, p], rates(ONE, ONE)).unwrap().unwrap();
        assert!(b.receipt().deposited > 0);
        assert_eq!(b.receipt().picked, 2000); // second pulse started full brush
        assert!(b.after().cell(0).unwrap().height() <= CELL_CAP);
    }

    #[test]
    fn stale_exact_book_and_source_refusal_never_publish_debit() {
        let mut l = new_layer(3, 1);
        deposit(&mut l, 0, [1000, 0, 0, 0, 1000], 1.0);
        let mut source = l.fresh_supply(stock([0, 1000, 0, 0, 1000]), Formulation::default(), 2.0, 1.0, 0.5).unwrap();
        let p = point(cell(&l, 1, 0));
        let a = stage(&l, l.owner(), Some(&source), 5000, &[p], rates(0, ONE)).unwrap().unwrap();
        let mut wrong = l.clone();
        wrong.fragments[0].cell = 2; // still well-formed, but wrong exact prior
        assert_eq!(a.revalidate(&wrong, Some(&source)), Err(Error::Stale));
        let prior = l.encode();
        source.stock = stock([0, 900, 0, 0, 1000]);
        assert_eq!(a.commit_state(&mut l, Some(&mut source)), Err(Error::Stale));
        assert_eq!(l.encode(), prior);
        assert_eq!(source.stock().units(), [0, 900, 0, 0, 1000]);
    }

    #[test]
    fn strict_mask_motion_cap_overlap_and_late_refusal_are_atomic() {
        let mut l = new_layer(3, 2);
        for depth in [0.5, 1.0, 2.0, 3.0] {
            deposit(&mut l, 1, [100, 0, 0, 0, 100], depth);
        }
        let source = l.fresh_supply(stock([0, 1000, 0, 0, 1000]), Formulation::default(), 4.0, 1.0, 0.5).unwrap();
        let before = l.encode();
        let initial = source.stock();
        let p = point(cell(&l, 0, 0));
        let later = point(cell(&l, 1, 0));
        let no = Pulse { rect: p.rect, writable: &[false], touch: &[ONE] };
        let zero = Pulse { rect: p.rect, writable: &[true], touch: &[0] };
        assert!(stage(&l, l.owner(), Some(&source), 5000, &[no, zero], rates(ONE, ONE)).unwrap().is_none());
        assert!(matches!(stage(&l, l.owner(), Some(&source), 5000, &[p, later], rates(0, ONE / 2)), Err(Error::Limit)));
        for r in [
            Rates { drag: 1, ..rates(0, ONE) },
            Rates { leveling: 1, ..rates(0, ONE) },
            Rates { setting: 1, ..rates(0, ONE) },
        ] {
            assert!(matches!(stage(&l, l.owner(), Some(&source), 5000, &[p], r), Err(Error::Unsupported)));
        }
        assert!(matches!(
            stage(&l, l.owner(), Some(&source), 5000, &[p; MAX_DABS + 1], rates(ONE, ONE)),
            Err(Error::Limit)
        ));
        assert!(matches!(stage(&l, l.owner(), Some(&source), 100, &[p], rates(ONE, ONE)), Err(Error::Amount)));
        let bad = Pulse { rect: p.rect, writable: &[true], touch: &[ONE + 1] };
        assert!(matches!(stage(&l, l.owner(), Some(&source), 5000, &[bad], rates(ONE, ONE)), Err(Error::Cell)));
        assert_eq!(l.encode(), before);
        assert_eq!(source.stock(), initial);
    }

    #[test]
    fn version_two_rejects_false_export_phase_retirement_and_unknown_legacy_upgrade() {
        let mut l = new_layer(2, 1);
        let id = deposit(&mut l, 0, [1000, 0, 0, 0, 1000], 0.5);
        l.advance(l.owner(), Environment::default(), 8 * 24).unwrap();
        let old = l.encode();
        assert!(old.starts_with(MAGIC));
        let a = stage(&l, l.owner(), None, 500, &[point(cell(&l, 0, 0))], rates(ONE, 0)).unwrap().unwrap();
        let bytes = a.after().encode();
        assert!(bytes.starts_with(EXPORT_MAGIC));
        let start = HEADER + COHORT_BYTES;
        let mut wrong = bytes.clone();
        wrong[start..start + 2].copy_from_slice(&u16::MAX.to_le_bytes());
        assert!(Layer::decode(&wrong).is_err());
        let mut wrong = bytes.clone();
        wrong[start + 4..start + 12].copy_from_slice(&l.clock().to_le_bytes());
        assert!(Layer::decode(&wrong).is_err());
        let mut no_export = a.after().clone();
        no_export.cohorts[0].phase.exported = [0; CHANNELS];
        assert!(Layer::decode(&no_export.encode()).is_err());
        let mut noncanonical = old.clone();
        noncanonical[7] = b'2';
        let mut extension = vec![0u8; EXPORT_BYTES];
        extension[4..12].copy_from_slice(&u64::MAX.to_le_bytes());
        noncanonical.splice(start..start, extension);
        assert!(Layer::decode(&noncanonical).is_err()); // CH1 is canonical
        assert_eq!(a.after().cohort(id).unwrap().anchor_q16(), l.cohort(id).unwrap().network_q16());
    }
}
