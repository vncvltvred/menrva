//! Synchronous age-preserving cardinal-face transport for one real dab.
//! No wall-clock chemistry, fixed motion, diagonal hops, opaque direct
//! "settling" or redistribution beyond actual writable contact/ROI.
//! The flow uses pre-flux stock and headroom; age-labeled arrivals are not
//! donors until a subsequent actual dab. Then existing finite brush-exchange
//! phase runs with the post-flux field and pre-exchange brush.
use super::*;
use crate::oil_transport::{Motion, allocate_faces, split_face_stock};

#[derive(Clone, Copy)]
pub struct FlowPulse<'a> {
    pub contact: Pulse<'a>,
    /// Actual signed normalized tangent; abs(x)+abs(y)<=ONE.
    pub motion: Motion,
}

/// Order of every direction array is North (-y), East (+x), South (+y), West (-x).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CohortFlow {
    pub cohort: CohortId,
    pub directions: [Totals; 4],
}
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FlowReceipt {
    pub moved: u64,
    pub edges: u32,
    pub directions: [Totals; 4],
    pub signed: [i64; 2],
    pub cohorts: Vec<CohortFlow>,
}
impl FlowReceipt {
    fn record(&mut self, id: CohortId, d: usize, amount: Amounts) -> Result<(), Error> {
        let row = self.directions.get_mut(d).ok_or(Error::Custody)?;
        for (v, n) in row.iter_mut().zip(amount) {
            *v += u64::from(n);
        }
        let idx = self.cohorts.binary_search_by_key(&id, |c| c.cohort);
        let at = match idx {
            Ok(i) => i,
            Err(i) => {
                if self.cohorts.len() >= MAX_COHORTS {
                    return Err(Error::Custody);
                }
                self.cohorts.insert(i, CohortFlow { cohort: id, directions: [[0; CHANNELS]; 4] });
                i
            }
        };
        let c = self.cohorts.get_mut(at).ok_or(Error::Custody)?.directions.get_mut(d).ok_or(Error::Custody)?;
        for (v, n) in c.iter_mut().zip(amount) {
            *v += u64::from(n);
        }
        Ok(())
    }
    pub(super) fn finalize(&mut self) -> Result<(), Error> {
        let [n, e, s, w] = self.directions.map(|a| a.iter().sum::<u64>());
        if n + e + s + w != self.moved {
            return Err(Error::Custody);
        }
        self.signed = [e as i64 - w as i64, s as i64 - n as i64];
        let mut total = [[0u64; CHANNELS]; 4];
        for c in &self.cohorts {
            for (a, b) in total.iter_mut().zip(c.directions) {
                for (v, n) in a.iter_mut().zip(b) {
                    *v += n;
                }
            }
        }
        if total != self.directions {
            return Err(Error::Custody);
        }
        Ok(())
    }
}
pub struct FlowPrepared {
    pub(super) prepared: Prepared,
    pub(super) flow: FlowReceipt,
}
impl FlowPrepared {
    pub fn prepared(&self) -> &Prepared {
        &self.prepared
    }
    pub fn after(&self) -> &Layer {
        self.prepared.after()
    }
    pub fn receipt(&self) -> Receipt {
        self.prepared.receipt()
    }
    pub fn flow(&self) -> &FlowReceipt {
        &self.flow
    }
    pub fn into_parts(self) -> (Prepared, FlowReceipt) {
        (self.prepared, self.flow)
    }
    pub fn commit_state(
        self,
        current: &mut Layer,
        source: Option<&mut FreshSupply>,
    ) -> Result<(Receipt, FlowReceipt), Error> {
        let r = self.prepared.commit_state(current, source)?;
        Ok((r, self.flow))
    }
}

pub(super) fn valid_motion(m: Motion) -> bool {
    u32::from(m.x.unsigned_abs()) + u32::from(m.y.unsigned_abs()) <= u32::from(ONE)
}
fn directional(m: Motion, d: usize) -> u16 {
    match d {
        0 => (-i32::from(m.y)).max(0) as u16,
        1 => i32::from(m.x).max(0) as u16,
        2 => i32::from(m.y).max(0) as u16,
        3 => (-i32::from(m.x)).max(0) as u16,
        _ => 0,
    }
}
fn neighbor(i: usize, w: usize, h: usize, d: usize) -> Option<usize> {
    let x = i % w;
    let y = i / w;
    match d {
        0 if y > 0 => Some(i - w),
        1 if x + 1 < w => Some(i + 1),
        2 if y + 1 < h => Some(i + w),
        3 if x > 0 => Some(i - 1),
        _ => None,
    }
}
// Responsive stock and cardinal allocation are the same as ordinary
// material. Age contributes only the independently admitted eligible stock.

#[derive(Default)]
struct CellBefore {
    cell: u32,
    parts: Vec<Fragment>,
    eligible: u32,
    height: u32,
    writable: bool,
    // Exact offers for these same ordered unspent snapshot fragments.
    offers: [u32; MAX_COHORTS_PER_CELL],
}

/// These rows are tied to this pulse's actual ordered donor snapshots.
/// Retain allocation capacity only; reset every active row from Stage.
/// All fields and arrivals are dropped at stroke end, never persisted.
#[derive(Default)]
pub(super) struct FlowScratch {
    field: Vec<CellBefore>,
    flux: Vec<[u32; 4]>,
    arrivals: Vec<Vec<Fragment>>,
    // Lazily allocated only for opt-in chronology. No default-path field
    // copy, retained model state or per-cell full chemistry.
    tracer: Vec<Option<u16>>,
}
impl FlowScratch {
    fn active<T: Default>(storage: &mut Vec<T>, n: usize) -> Result<&mut [T], Error> {
        if n > transport::MAX_CELLS {
            return Err(Error::Limit);
        }
        // High-water allocation amortizes varying actual footprints.
        // Do not eagerly reserve the maximum or use inactive entries.
        if n > storage.len() {
            if n > storage.capacity() {
                let target = n.next_power_of_two().min(transport::MAX_CELLS);
                storage.reserve_exact(target - storage.len());
            }
            storage.resize_with(n, T::default);
        }
        storage.get_mut(..n).ok_or(Error::Custody)
    }
}
impl CellBefore {
    fn capture(&mut self, stage: &mut Stage<'_>, brush: &Brush, cell: u32, writable: bool) -> Result<(), Error> {
        self.cell = cell;
        self.eligible = 0;
        self.height = 0;
        self.offers = [0; MAX_COHORTS_PER_CELL];
        self.writable = writable;
        if !writable {
            self.parts.clear();
            return Ok(());
        }
        // A fresh snapshot even for the same cell, count, and total mass.
        // A previous exchange may have replaced its exact cohort identities,
        // mobile stock or order. Allocation reuse is not eligibility reuse.
        self.parts.clone_from(stage.load(cell)?);
        let mut eligible = 0u64;
        let mut height = 0u32;
        for (i, f) in self.parts.iter().enumerate() {
            let q = brush.cohort_offer(f)?;
            *self.offers.get_mut(i).ok_or(Error::Custody)? = u32::try_from(q).map_err(|_| Error::Custody)?;
            eligible += q;
            height += f.height();
        }
        if height > CELL_CAP || eligible > u64::from(height) {
            return Err(Error::Custody);
        }
        self.eligible = eligible as u32;
        self.height = height;
        Ok(())
    }
}

// Positive chooses toward higher retained surface tracer; negative toward
// lower. This is a virtual sign, not an inferred surface tension coefficient.
fn tracer_drive(strength: i16, from: Option<u16>, to: Option<u16>, touch: u16) -> u16 {
    let (Some(from), Some(to)) = (from, to) else { return 0 };
    let difference = if strength > 0 { to.saturating_sub(from) } else { from.saturating_sub(to) };
    let relative = (u64::from(difference) * u64::from(ONE) / Q) as u16;
    scale(scale(u32::from(strength.unsigned_abs()), relative), touch) as u16
}

fn insert_mobile(dst: &mut Vec<Fragment>, cell: u32, id: CohortId, amount: Amounts) -> Result<(), Error> {
    match dst.binary_search_by_key(&id, |f| f.cohort) {
        Ok(i) => combine(&mut dst.get_mut(i).ok_or(Error::Custody)?.mobile, amount),
        Err(i) => {
            if dst.len() >= MAX_COHORTS_PER_CELL {
                return Err(Error::Limit);
            }
            dst.insert(i, Fragment { cell, cohort: id, mobile: amount, fixed: [0; CHANNELS] });
            Ok(())
        }
    }
}

/// One immutable donor opportunity, then bounded cardinal portions.
/// First choose the accepted aggregate share of each original eligible age.
/// Split that fixed inventory across the already accepted face volumes,
/// then sample each donor cohort's original channels once and partition
/// its stock. No face borrows another face/age's capacity or fresh arrivals.
fn cohort_face_portions(
    parts: &mut [Fragment],
    offers: &[u32],
    faces: [u32; 4],
) -> Result<[[Amounts; MAX_COHORTS_PER_CELL]; 4], Error> {
    if parts.len() != offers.len() || parts.len() > MAX_COHORTS_PER_CELL {
        return Err(Error::Custody);
    }
    let mut weights = [0u32; MAX_COHORTS_PER_CELL];
    for ((part, &offer), weight) in parts.iter().zip(offers).zip(&mut weights) {
        if offer > volume(part.mobile) {
            return Err(Error::Custody);
        }
        *weight = offer;
    }
    let total = faces.into_iter().sum::<u32>();
    if total > weights.into_iter().sum::<u32>() {
        return Err(Error::Custody);
    }
    // Exactly the original single-face proportional age admission, now
    // applied once to the full accepted total before any part is depleted.
    let accepted = allocate_faces(weights, total);
    if accepted.into_iter().sum::<u32>() != total {
        return Err(Error::Custody);
    }
    let mut prefix = [0u32; MAX_COHORTS_PER_CELL + 1];
    let mut cumulative = 0;
    for (p, q) in prefix.iter_mut().skip(1).zip(accepted) {
        cumulative += q;
        *p = cumulative;
    }
    let mut lot_faces = [[0u32; 4]; MAX_COHORTS_PER_CELL];
    let mut placed = 0u32;
    for (d, wanted) in faces.into_iter().enumerate() {
        let end = placed + wanted;
        let mut shares = [0u32; MAX_COHORTS_PER_CELL];
        cumulative_quota_delta(&prefix, placed, end, &mut shares).ok_or(Error::Custody)?;
        if shares.into_iter().sum::<u32>() != wanted {
            return Err(Error::Custody);
        }
        for (row, q) in lot_faces.iter_mut().zip(shares) {
            *row.get_mut(d).ok_or(Error::Custody)? = q;
        }
        placed = end;
    }
    let mut amounts = [[[0u16; CHANNELS]; MAX_COHORTS_PER_CELL]; 4];
    for (i, ((part, faces), accepted)) in parts.iter_mut().zip(lot_faces).zip(accepted).enumerate() {
        if faces.into_iter().sum::<u32>() != accepted {
            return Err(Error::Custody);
        }
        if accepted == 0 {
            continue;
        }
        let source = Stock::new(part.mobile.map(u32::from))?;
        let (remaining, portions) = split_face_stock(source, faces).ok_or(Error::Custody)?;
        part.mobile = remaining.units().map(|n| n as u16);
        for (row, stock) in amounts.iter_mut().zip(portions) {
            *row.get_mut(i).ok_or(Error::Custody)? = stock.units().map(|n| n as u16);
        }
    }
    Ok(amounts)
}

#[cfg(test)]
pub(super) fn advect(
    stage: &mut Stage<'_>,
    brush: &Brush,
    p: Pulse<'_>,
    motion: Motion,
    rates: Rates,
    receipt: &mut FlowReceipt,
    scratch: &mut FlowScratch,
) -> Result<(), Error> {
    advect_with_pressure(stage, brush, p, motion, None, rates, receipt, scratch)
}
pub(super) fn advect_with_pressure(
    stage: &mut Stage<'_>,
    brush: &Brush,
    p: Pulse<'_>,
    motion: Motion,
    pressure: Option<&[u16]>,
    rates: Rates,
    receipt: &mut FlowReceipt,
    scratch: &mut FlowScratch,
) -> Result<(), Error> {
    if !valid_motion(motion) {
        return Err(Error::Amount);
    }
    // Native stage preflight already admitted this exact pressure sidecar.
    if rates.mobility == 0 || rates.viscosity == ONE || !rates.flow_enabled() {
        return Ok(());
    }
    if rates.leveling == 0
        && rates.pressure_squeeze == 0
        && rates.volatile_gradient_drag == 0
        && motion == Motion::default()
    {
        return Ok(());
    }
    let (x, y, w, h) = p.rect.xywh();
    let (wu, hu) = (w as usize, h as usize);
    let canvas_w = stage.original.owner.extent().size().0;
    let n = p.rect.pixels();
    let field = FlowScratch::active(&mut scratch.field, n)?;
    // Original data for every writable donor and receiver in this closed ROI.
    // A zero-contact cell may receive flow; explicit leveling may donate
    // within this same writable ROI, as in existing unbound transport.
    for (i, (row, &allowed)) in field.iter_mut().zip(p.writable).enumerate() {
        let cell = (y + i as u32 / w) * canvas_w + x + i as u32 % w;
        row.capture(stage, brush, cell, allowed)?;
    }

    let tracer = if rates.volatile_gradient_drag != 0 {
        let rows = FlowScratch::active(&mut scratch.tracer, n)?;
        for (out, row) in rows.iter_mut().zip(field.iter()) {
            *out = if row.writable { brush.mobile_surface_tracer(&row.parts)? } else { None };
        }
        Some(&*rows)
    } else {
        None
    };

    // Face requests from original source/recipient geometry only. Aging
    // offers cap combined flow across all faces; directional drag, leveling
    // and squeeze cannot each spend the same original eligible stock.
    let flux = FlowScratch::active(&mut scratch.flux, n)?;
    flux.fill([0; 4]);
    for (i, (src, out)) in field.iter().zip(flux.iter_mut()).enumerate() {
        if !src.writable || src.eligible == 0 {
            continue;
        }
        let (crowd, depth) = flow_gates(rates, &src.parts);
        let cap = rates.wet_response_with_crowding(src.eligible, crowd);
        if cap == 0 {
            continue;
        }
        let squeeze_cap = Rates::depth_response(cap, depth);
        let touch = p.touch.get(i).copied().ok_or(Error::Custody)?;
        let drag = scale(scale(cap, rates.drag), touch);
        let mut wanted = [0u32; 4];
        for (d, offer) in wanted.iter_mut().enumerate() {
            let Some(j) = neighbor(i, wu, hu, d) else {
                continue;
            };
            let dest = field.get(j).ok_or(Error::Custody)?;
            if !dest.writable {
                continue;
            }
            let slope = src.height.saturating_sub(dest.height);
            let level =
                Rates::depth_response(scale(rates.wet_response_with_crowding(slope, crowd), rates.leveling) / 4, depth);
            let direction = directional(motion, d);
            let directed = scale(drag, direction);
            let drop = match pressure {
                Some(p) => p.get(i).ok_or(Error::Custody)?.saturating_sub(*p.get(j).ok_or(Error::Custody)?),
                None => 0,
            };
            let face = if let Some(s) = tracer {
                let gradient = tracer_drive(
                    rates.volatile_gradient_drag,
                    *s.get(i).ok_or(Error::Custody)?,
                    *s.get(j).ok_or(Error::Custody)?,
                    touch,
                );
                let gradient_offer = scale(cap, gradient) / 4;
                rates.face_offer_with_extra_drive(
                    directed + level + gradient_offer,
                    squeeze_cap,
                    slope,
                    touch,
                    direction,
                    drop,
                    gradient,
                )
            } else {
                // Preserve the original default face path with no extra
                // zero-gradient arithmetic or chemistry table reads.
                rates.face_offer(directed + level, squeeze_cap, slope, touch, direction, drop)
            };
            *offer = face.min(CELL_CAP - dest.height);
        }
        *out = allocate_faces(wanted, cap);
    }
    // Simultaneous convergent capacity: each receiver can admit only its
    // ORIGINAL vacant volume. Outgoing flux cannot lend it extra headroom.
    for (i, dest) in field.iter().enumerate() {
        if !dest.writable {
            continue;
        }
        let mut incoming = [0u32; 4];
        for (d, q) in incoming.iter_mut().enumerate() {
            if let Some(j) = neighbor(i, wu, hu, d) {
                *q = flux.get(j).and_then(|a| a.get((d + 2) % 4)).copied().ok_or(Error::Custody)?;
            }
        }
        let accepted = allocate_faces(incoming, CELL_CAP - dest.height);
        for (d, q) in accepted.into_iter().enumerate() {
            if let Some(j) = neighbor(i, wu, hu, d) {
                *flux.get_mut(j).and_then(|a| a.get_mut((d + 2) % 4)).ok_or(Error::Custody)? = q;
            }
        }
    }

    if flux.iter().all(|a| *a == [0; 4]) {
        return Ok(());
    }
    let arrivals = FlowScratch::active(&mut scratch.arrivals, n)?;
    for row in arrivals.iter_mut() {
        row.clear();
    }
    // Source rows in 'field' still contain ONLY original stationary material.
    // Incoming lots are staged separately. No face can send an earlier
    // arriving lot onwards within the same actual dab.
    for (i, (src, &out)) in field.iter_mut().zip(flux.iter()).enumerate() {
        if !src.writable || out == [0; 4] {
            continue;
        }
        // Neither workability nor these original snapshot rows has
        // changed since capture. Determine the complete accepted age and
        // channel sample once, then visit the original face order.
        let eligible = src.offers.get(..src.parts.len()).ok_or(Error::Custody)?;
        if out.into_iter().sum::<u32>() > src.eligible {
            return Err(Error::Custody);
        }
        let portions = cohort_face_portions(&mut src.parts, eligible, out)?;
        for (d, (wanted, portion)) in out.into_iter().zip(portions).enumerate() {
            if wanted == 0 {
                continue;
            }
            let j = neighbor(i, wu, hu, d).ok_or(Error::Custody)?;
            let cell = (y + j as u32 / w) * canvas_w + x + j as u32 % w;
            let dst = arrivals.get_mut(j).ok_or(Error::Custody)?;
            for (part, amount) in src.parts.iter().zip(portion) {
                if amount == [0; CHANNELS] {
                    continue;
                }
                insert_mobile(dst, cell, part.cohort, amount)?;
                receipt.record(part.cohort, d, amount)?;
            }
            receipt.moved += u64::from(wanted);
            receipt.edges += 1;
        }
        src.parts.retain(|p| !p.empty());
    }
    // Merge all arrivals into remaining source rows only after every donor
    // has spent its original volume. Exact final four-cohort capacity: do
    // not drop one age to make convergent flux fit.
    let (mut old_rows, mut new_rows) = (0usize, 0usize);
    for (src, got) in field.iter_mut().zip(arrivals.iter_mut()) {
        if !src.writable {
            if !got.is_empty() {
                return Err(Error::Custody);
            }
            continue;
        }
        for f in got.drain(..) {
            insert_mobile(&mut src.parts, src.cell, f.cohort, f.mobile)?;
        }
        let height = src.parts.iter().map(|f| f.height()).sum::<u32>();
        if height > CELL_CAP {
            return Err(Error::Capacity);
        }
        let old = stage.changed.get(&src.cell).ok_or(Error::Custody)?;
        old_rows += old.len();
        new_rows += src.parts.len();
        if *old != src.parts {
            mark(&mut stage.dirty, src.cell % canvas_w, src.cell / canvas_w);
        }
    }
    stage.rows = stage.rows.checked_sub(old_rows).and_then(|n| n.checked_add(new_rows)).ok_or(Error::Custody)?;
    if stage.rows > MAX_FRAGMENTS {
        return Err(Error::Limit);
    }
    for src in field.iter_mut().filter(|s| s.writable) {
        // Transfer the exact final rows into their already loaded stage
        // slots. The replaced old Vec is allocation scratch for a later
        // pulse, not retained source truth; capture always clones afresh.
        let dst = stage.changed.get_mut(&src.cell).ok_or(Error::Custody)?;
        std::mem::swap(dst, &mut src.parts);
    }
    Ok(())
}

#[cfg(test)]
pub(super) mod fresh_reference;
#[cfg(test)]
mod scratch_tests;

#[cfg(test)]
mod tests {
    use super::*;
    fn layer(w: u32, h: u32) -> Layer {
        Layer::empty(Owner::new(27, 1, Extent::new(w, h).unwrap(), planes::PALETTE_LAYOUT).unwrap()).unwrap()
    }
    fn add(l: &mut Layer, i: u32, n: [u32; CHANNELS], depth: f64) -> CohortId {
        let stock = Stock::new(n).unwrap();
        let mut supply = l.fresh_supply(stock, Formulation::default(), depth, 1.0, 0.5).unwrap();
        l.deposit(l.owner(), &mut supply, i, true, stock.volume()).unwrap().cohort
    }
    fn motion(x: i16, y: i16) -> Motion {
        Motion { x, y }
    }
    fn rates(drag: u16, leveling: u16) -> Rates {
        Rates { drag, leveling, pickup: 0, deposit: 0, setting: 0, ..Rates::default() }
    }
    fn extent(l: &Layer) -> Rect {
        let (w, h) = l.owner().extent().size();
        Rect::new(l.owner().extent(), 0, 0, w, h).unwrap()
    }
    fn pulse<'a>(l: &Layer, allowed: &'a [bool], touch: &'a [u16], m: Motion) -> FlowPulse<'a> {
        FlowPulse { contact: Pulse { rect: extent(l), writable: allowed, touch }, motion: m }
    }
    #[test]
    fn shared_yield_face_gate_reduces_actual_two_age_transfer_without_chemical_changes() {
        let mut l = layer(2, 1);
        let old = add(&mut l, 0, [4000, 0, 0, 0, 4000], 0.5);
        l.advance(l.owner(), Environment::default(), 8 * 24).unwrap();
        let fresh = add(&mut l, 0, [0, 4000, 0, 0, 4000], 2.0);
        assert_ne!(old, fresh);
        assert!(l.cell(0).unwrap().fixed().volume() > 0);
        let original = l.encode();
        let p = pulse(&l, &[true; 2], &[ONE / 4, 0], motion(ONE as i16, 0));
        let r = rates(ONE, 0);
        let base = stage_with_flow(&l, l.owner(), None, 65535, &[p], r).unwrap().unwrap();
        let gated = stage_with_flow(&l, l.owner(), None, 65535, &[p], Rates { yield_threshold: ONE / 8, ..r })
            .unwrap()
            .unwrap();
        assert!(base.flow().moved > 0 && gated.flow().moved > 0);
        assert_eq!(gated.flow().moved, base.flow().moved / 2);
        assert_eq!(gated.flow().edges, 1);
        assert_eq!(gated.flow().signed, [gated.flow().moved as i64, 0]);
        assert_eq!(gated.after().custody(), l.custody());
        assert_eq!(gated.after().clock(), l.clock());
        assert_eq!(gated.after().cohorts(), l.cohorts());
        assert_eq!(gated.after().cell(0).unwrap().fixed(), l.cell(0).unwrap().fixed());
        for id in [old, fresh] {
            assert_eq!(gated.after().cohort(id), l.cohort(id));
            assert_eq!(gated.after().cohort_custody(id), l.cohort_custody(id));
            assert!(gated.flow().cohorts.iter().any(|f| f.cohort == id));
        }
        assert!(
            stage_with_flow(&l, l.owner(), None, 65535, &[p], Rates { yield_threshold: ONE / 4, ..r })
                .unwrap()
                .is_none()
        );
        assert!(
            stage_with_flow(&l, l.owner(), None, 65535, &[p], Rates { yield_threshold: ONE, ..r }).unwrap().is_none()
        );
        assert!(matches!(
            stage_with_flow(&l, l.owner(), None, 65535, &[p], Rates { yield_threshold: ONE + 1, ..r }),
            Err(Error::Amount)
        ));
        assert_eq!(l.encode(), original);
    }

    #[test]
    fn exact_one_face_per_real_pulse_preserves_age_and_signed_custody() {
        let mut l = layer(3, 1);
        let id = add(&mut l, 0, [100, 0, 0, 0, 100], 0.5);
        let p = pulse(&l, &[true; 3], &[ONE; 3], motion(ONE as i16, 0));
        let before = l.encode();
        assert!(matches!(stage(&l, l.owner(), None, 1000, &[p.contact], rates(ONE, 0)), Err(Error::Unsupported)));
        let a = stage_with_flow(&l, l.owner(), None, 1000, &[p], rates(ONE, 0)).unwrap().unwrap();
        assert_eq!(a.after().cell(0).unwrap().height(), 0);
        assert_eq!(a.after().cell(1).unwrap().height(), 200);
        assert_eq!(a.after().cell(2).unwrap().height(), 0);
        assert_eq!(a.after().cell_fragments(1).unwrap()[0].cohort(), id);
        assert_eq!(a.after().cohort(id), l.cohort(id));
        assert_eq!(a.flow().moved, 200);
        assert_eq!(a.flow().edges, 1);
        assert_eq!(a.flow().signed, [200, 0]);
        assert_eq!(a.flow().directions[1], [100, 0, 0, 0, 100]);
        assert_eq!(a.flow().cohorts[0].cohort, id);
        assert_eq!(l.encode(), before);
        let b = stage_with_flow(&l, l.owner(), None, 1000, &[p, p], rates(ONE, 0)).unwrap().unwrap();
        assert_eq!(b.after().cell(2).unwrap().height(), 200);
        assert_eq!(b.flow().moved, 400);
        assert_eq!(b.flow().edges, 2);
        assert_eq!(b.flow().signed, [400, 0]);
        assert_eq!(b.after().owner().revision(), l.owner().revision() + 1);
        assert_eq!(b.after().custody(), l.custody());
        assert!(b.after().encode().starts_with(MAGIC));
        let (_, receipt) = b.commit_state(&mut l, None).unwrap();
        assert_eq!(receipt.signed, [400, 0]);
        assert_eq!(l.cell(2).unwrap().height(), 200);
    }
    #[test]
    fn aged_mixed_donor_moves_mobile_channels_and_same_exact_history_only() {
        let mut l = layer(3, 1);
        let old = add(&mut l, 0, [4000, 0, 0, 0, 4000], 0.5);
        l.advance(l.owner(), Environment::default(), 8 * 36).unwrap();
        let young = add(&mut l, 0, [0, 4000, 0, 0, 4000], 2.0);
        let old_phase = *l.cohort(old).unwrap();
        let young_phase = *l.cohort(young).unwrap();
        let fixed = l.cell(0).unwrap().fixed();
        assert!(fixed.volume() > 0);
        let p = pulse(&l, &[true; 3], &[ONE; 3], motion(ONE as i16, 0));
        let a = stage_with_flow(&l, l.owner(), None, 2000, &[p], rates(ONE, 0)).unwrap().unwrap();
        assert_eq!(a.after().cell(0).unwrap().fixed(), fixed);
        assert_eq!(a.after().cell(1).unwrap().fixed(), Stock::EMPTY);
        assert_eq!(a.after().cell_fragments(1).unwrap().len(), 2);
        assert_eq!(*a.after().cohort(old).unwrap(), old_phase);
        assert_eq!(*a.after().cohort(young).unwrap(), young_phase);
        assert_eq!(a.after().custody(), l.custody());
        assert_eq!(a.after().cohort_custody(old), l.cohort_custody(old));
        assert_eq!(a.after().cohort_custody(young), l.cohort_custody(young));
        assert_eq!(a.flow().cohorts.len(), 2);
        let older = &a.flow().cohorts[0];
        let younger = &a.flow().cohorts[1];
        assert!(older.directions[1][0] > 0 && younger.directions[1][1] > 0);
        assert!(older.directions[1].iter().sum::<u64>() < younger.directions[1].iter().sum::<u64>());
        assert_eq!(a.after().cell(2).unwrap().height(), 0);
        assert_eq!(Layer::decode(&a.after().encode()).unwrap(), *a.after());
    }
    #[test]
    fn actual_convergence_uses_original_recipient_space_not_outgoing_credit() {
        let mut l = layer(3, 3);
        // North and west are higher than the almost-full center. East is
        // empty: center has real east outflow, but that cannot lend capacity
        // to the converging original west-drag/north-level faces.
        let north = add(&mut l, 1, [32000, 0, 0, 0, 33535], 0.5);
        let west = add(&mut l, 3, [0, 32000, 0, 0, 33535], 1.0);
        let mid = add(&mut l, 4, [0, 0, 32000, 0, 33530], 2.0);
        let allowed = [false, true, false, true, true, true, false, false, false];
        let p = pulse(&l, &allowed, &[ONE; 9], motion(ONE as i16, 0));
        let a = stage_with_flow(&l, l.owner(), None, 10000, &[p], rates(ONE, ONE)).unwrap().unwrap();
        let c = a.after().cell_fragments(4).unwrap();
        let incoming: u32 = c.iter().filter(|f| f.cohort() != mid).map(|f| f.height()).sum();
        assert!(incoming > 0 && incoming <= 5);
        assert!(a.after().cell_fragments(5).unwrap().iter().any(|f| f.cohort() == mid));
        assert!(a.flow().cohorts.iter().any(|f| f.cohort == west));
        // At tiny one-quantum cap north's share may round away in face order;
        // no more than original center room is EVER accepted from both.
        assert!(a.after().cohort_custody(north) == l.cohort_custody(north));
        assert!(a.after().cohort_custody(west) == l.cohort_custody(west));
        assert_eq!(a.after().custody(), l.custody());
    }
    #[test]
    fn masked_and_diagonal_actual_contact_never_corner_jumps_or_moves_forbidden() {
        let mut l = layer(2, 2);
        let id = add(&mut l, 0, [100, 0, 0, 0, 100], 0.5);
        let p = pulse(&l, &[true, false, true, true], &[ONE; 4], motion(512, 512));
        let a = stage_with_flow(&l, l.owner(), None, 1000, &[p], rates(ONE, 0)).unwrap().unwrap();
        assert_eq!(a.after().cell(0).unwrap().height(), 100);
        assert_eq!(a.after().cell(1).unwrap().height(), 0);
        assert_eq!(a.after().cell(2).unwrap().height(), 100);
        assert_eq!(a.after().cell(3).unwrap().height(), 0);
        assert_eq!(a.after().cell_fragments(2).unwrap()[0].cohort(), id);
        assert_eq!(a.flow().signed, [0, 100]);
        let z = pulse(&l, &[true; 4], &[0; 4], motion(ONE as i16, 0));
        assert!(stage_with_flow(&l, l.owner(), None, 1000, &[z], rates(ONE, 0)).unwrap().is_none());
        let no = pulse(&l, &[false, true, true, true], &[ONE; 4], motion(ONE as i16, 0));
        assert!(stage_with_flow(&l, l.owner(), None, 1000, &[no], rates(ONE, ONE)).unwrap().is_none());
    }
    #[test]
    fn real_levelling_moves_down_total_height_without_contact_direction_or_fixed() {
        let mut l = layer(2, 1);
        add(&mut l, 0, [4000, 0, 0, 0, 4000], 0.5);
        l.advance(l.owner(), Environment::default(), 8 * 24).unwrap();
        let fixed = l.cell(0).unwrap().fixed();
        assert!(fixed.volume() > 0);
        let p = pulse(&l, &[true; 2], &[0; 2], Motion::default());
        let a = stage_with_flow(&l, l.owner(), None, 1000, &[p], rates(0, ONE)).unwrap().unwrap();
        assert!(a.flow().moved > 0);
        assert!(a.flow().signed[0] > 0);
        assert_eq!(a.after().cell(0).unwrap().fixed(), fixed);
        assert_eq!(a.after().cell(1).unwrap().fixed(), Stock::EMPTY);
        assert_eq!(a.after().custody(), l.custody());
        let mut b = layer(2, 1);
        add(&mut b, 0, [100, 0, 0, 0, 100], 0.5);
        add(&mut b, 1, [0, 100, 0, 0, 100], 0.5);
        assert!(
            stage_with_flow(
                &b,
                b.owner(),
                None,
                1000,
                &[pulse(&b, &[true; 2], &[ONE; 2], Motion::default())],
                rates(0, ONE)
            )
            .unwrap()
            .is_none()
        );
    }
    #[test]
    fn overfull_four_age_recipient_refuses_entire_stage_without_dropping_cohort() {
        let mut l = layer(3, 1);
        add(&mut l, 0, [100, 0, 0, 0, 100], 0.5);
        for d in [1., 2., 3., 4.] {
            add(&mut l, 1, [0, 100, 0, 0, 100], d);
        }
        let before = l.encode();
        let p = pulse(&l, &[true; 3], &[ONE; 3], motion(ONE as i16, 0));
        // Use partial mobility so each of four old cohorts remains in cell1.
        let r = Rates { mobility: ONE / 2, ..rates(ONE, 0) };
        assert!(matches!(stage_with_flow(&l, l.owner(), None, 1000, &[p], r), Err(Error::Limit)));
        assert_eq!(l.encode(), before);
    }
    #[test]
    fn actual_flow_then_pickup_cannot_redeposit_same_dab_and_export_stays_typed() {
        let mut l = layer(3, 1);
        let id = add(&mut l, 0, [100, 0, 0, 0, 100], 0.5);
        let p = pulse(&l, &[true; 3], &[ONE; 3], motion(ONE as i16, 0));
        let r = Rates { pickup: ONE, deposit: ONE, ..rates(ONE, 0) };
        let a = stage_with_flow(&l, l.owner(), None, 1000, &[p], r).unwrap().unwrap();
        assert_eq!(a.flow().moved, 200);
        assert_eq!(a.receipt().picked, 200);
        assert_eq!(a.receipt().deposited, 0);
        assert!(a.after().fragments().is_empty());
        assert_eq!(a.prepared().returned()[0].cohort, Some(id));
        assert_eq!(a.prepared().returned()[0].stock.volume(), 200);
        assert_eq!(a.after().cohort(id).unwrap().retired_at(), Some(0));
        assert!(a.after().encode().starts_with(EXPORT_MAGIC));
        assert_eq!(Layer::decode(&a.after().encode()).unwrap(), *a.after());
    }
    #[test]
    fn invalid_tangent_unsupported_setting_and_disabled_flow_keep_legacy_exact() {
        let mut l = layer(2, 1);
        add(&mut l, 0, [100, 0, 0, 0, 100], 1.0);
        let p = pulse(&l, &[true; 2], &[ONE; 2], motion(ONE as i16, 1));
        let before = l.encode();
        assert!(matches!(stage_with_flow(&l, l.owner(), None, 1000, &[p], rates(ONE, 0)), Err(Error::Amount)));
        let p = pulse(&l, &[true; 2], &[ONE; 2], Motion::default());
        assert!(matches!(
            stage_with_flow(&l, l.owner(), None, 1000, &[p], Rates { setting: 1, ..rates(ONE, 0) }),
            Err(Error::Unsupported)
        ));
        let r = Rates { pickup: ONE / 2, deposit: 0, ..rates(0, 0) };
        let a = stage(&l, l.owner(), None, 1000, &[p.contact], r).unwrap().unwrap();
        let b = stage_with_flow(&l, l.owner(), None, 1000, &[p], r).unwrap().unwrap();
        assert_eq!(a.after().encode(), b.after().encode());
        assert_eq!(a.receipt(), b.receipt());
        assert_eq!(*b.flow(), FlowReceipt::default());
        assert_eq!(l.encode(), before);
    }
}
