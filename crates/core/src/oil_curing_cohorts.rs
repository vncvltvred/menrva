//! Explicit chronological virtual paint cohorts over exact kind-3 material custody.
//! One shared depth-resolved curing model per admitted deposit cohort; sparse
//! per-cell allocations in the existing five channel identities. The model
//! does NOT know a paint brand, mass in grams, actual film thickness, chemical
//! kinetics, pigment reactivity, shared oxygen between mixed cohorts, or wall
//! clock time. Cohorts retain their independently authored column assumptions
//! through mixing; this is not a stratified multi-formulation reaction solver.
//!
//! Every quantized network advance converts EXACT existing mobile channel
//! units to immobile fixed units. Fixed material never moves. New paint
//! requires a finite explicitly fresh supply and a binder-bearing cohort.
//! Existing kind-3 paint without a cohort receipt has UNKNOWN age; do not
//! reconstruct it as fresh, or admit bare old fixed quantities as chemistry.

use crate::oil_curing::{self as curing, Environment, Film as Chemistry, Formulation};
use crate::oil_transport::{self as transport, BINDER, CELL_CAP, CHANNELS, Cell, Stock};
use crate::oil_transport_planes::{self as planes, Extent, Owner, Rect, Region};

pub const MAX_COHORTS: usize = 64;
pub const MAX_FRAGMENTS: usize = 65_536;
pub const MAX_COHORTS_PER_CELL: usize = 4;
const MAX_SIDE: u32 = 1024; // actual native kind-3 admission
const Q: u64 = u16::MAX as u64;
/// Conservative explicit operation work budget, not a benchmark or wall time.
pub const MAX_ADVANCE_WORK: u64 = 33_554_432;
const MAGIC: &[u8; 8] = b"PCOILCH1";
const EXPORT_MAGIC: &[u8; 8] = b"PCOILCH2";
const EXPORT_BYTES: usize = 2 + 2 + 8 + 2 * 8 * CHANNELS;
const HEADER: usize = 52;
const COHORT_BYTES: usize = 8 + curing::WIRE_LEN;
const FRAGMENT_BYTES: usize = 4 + 2 + 2 + 4 * CHANNELS;
pub const MAX_WIRE_BYTES: usize = HEADER + MAX_COHORTS * (COHORT_BYTES + EXPORT_BYTES) + MAX_FRAGMENTS * FRAGMENT_BYTES;

pub type Amounts = [u16; CHANNELS];
pub type Totals = [u64; CHANNELS];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Extent,
    Owner,
    UnknownHistory,
    Cell,
    Amount,
    Capacity,
    Limit,
    Clock,
    Stale,
    Custody,
    BinderCustody,
    Wire,
    Unsupported,
    Chemistry(curing::Error),
    Plane(planes::Error),
    Transport(transport::Error),
}
impl From<curing::Error> for Error {
    fn from(e: curing::Error) -> Self {
        Self::Chemistry(e)
    }
}
impl From<planes::Error> for Error {
    fn from(e: planes::Error) -> Self {
        Self::Plane(e)
    }
}
impl From<transport::Error> for Error {
    fn from(e: transport::Error) -> Self {
        Self::Transport(e)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct CohortId(u16);
impl CohortId {
    pub fn raw(self) -> u16 {
        self.0
    }
    fn index(self) -> Option<usize> {
        self.0.checked_sub(1).map(usize::from)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Custody {
    pub mobile: Totals,
    pub fixed: Totals,
}
impl Custody {
    pub fn total(self) -> Totals {
        std::array::from_fn(|i| self.mobile.get(i).copied().unwrap_or(0) + self.fixed.get(i).copied().unwrap_or(0))
    }
    fn add(&mut self, part: &Fragment) {
        for ((m, f), (a, b)) in self.mobile.iter_mut().zip(&mut self.fixed).zip(part.mobile.into_iter().zip(part.fixed))
        {
            *m += u64::from(a);
            *f += u64::from(b);
        }
    }
}

/// A net mobile export can remove paint without removing any existing
/// fixed network. Re-anchor the conditional network progression at that
/// exact event; otherwise recomputing the original fraction from a smaller
/// total would unfix older paint or get stuck. No arbitrary re-anchoring:
/// only a real returned, previously deposited cohort lot changes this.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct ExportPhase {
    q: u16,
    fixed: Totals,
    exported: Totals,
    retired_at: Option<u64>,
}
impl ExportPhase {
    fn target(self, total: u64, base_fixed: u64, q: u64) -> Result<u64, Error> {
        let anchor = u64::from(self.q);
        if anchor >= Q || q < anchor || q > Q {
            return Err(Error::Custody);
        }
        let eligible = total.checked_sub(base_fixed).ok_or(Error::Custody)?;
        let extra = (u128::from(eligible) * u128::from(q - anchor) / u128::from(Q - anchor)) as u64;
        base_fixed.checked_add(extra).ok_or(Error::Custody)
    }
    fn present(self) -> bool {
        self != Self::default()
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cohort {
    born: u64,
    chemistry: Chemistry,
    phase: ExportPhase,
}
impl Cohort {
    pub fn born(self) -> u64 {
        self.born
    }
    pub fn chemistry(&self) -> &Chemistry {
        &self.chemistry
    }
    pub fn network_q16(&self) -> u16 {
        network(&self.chemistry) as u16
    }
    pub fn retired_at(&self) -> Option<u64> {
        self.phase.retired_at
    }
    pub fn exported(&self) -> Totals {
        self.phase.exported
    }
    pub fn anchor_q16(&self) -> u16 {
        self.phase.q
    }
    pub fn anchor_fixed(&self) -> Totals {
        self.phase.fixed
    }
    pub fn workability_q16(&self) -> u16 {
        if self.phase.retired_at.is_some() {
            return 0;
        }
        // The exposed surface bounds a deliberately conservative *offered*
        // mobile amount. Actual native contact/selection/drag remains separate.
        fraction(self.chemistry.summary().surface.workability) as u16
    }
}
fn fraction(v: f64) -> u64 {
    (v.clamp(0.0, 1.0) * Q as f64).floor() as u64
}
fn network(f: &Chemistry) -> u64 {
    fraction(f.summary().average_network)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fragment {
    cell: u32,
    cohort: CohortId,
    mobile: Amounts,
    fixed: Amounts,
}
impl Fragment {
    pub fn cell(self) -> u32 {
        self.cell
    }
    pub fn cohort(self) -> CohortId {
        self.cohort
    }
    pub fn mobile(self) -> Amounts {
        self.mobile
    }
    pub fn fixed(self) -> Amounts {
        self.fixed
    }
    fn key(self) -> (u32, CohortId) {
        (self.cell, self.cohort)
    }
    fn height(self) -> u32 {
        volume(self.mobile) + volume(self.fixed)
    }
    fn empty(self) -> bool {
        self.height() == 0
    }
}
fn volume(a: Amounts) -> u32 {
    a.into_iter().map(u32::from).sum()
}
fn combine(a: &mut Amounts, b: Amounts) -> Result<(), Error> {
    for (v, add) in a.iter_mut().zip(b) {
        *v = v.checked_add(add).ok_or(Error::Capacity)?;
    }
    Ok(())
}
fn target(total: u64, fraction: u64) -> u64 {
    total * fraction / Q
}

/// An explicit finite introduced source for a current-model-time deposition
/// session. Not a copyable receipt or an aged brush. In a native host this
/// comes only from a real new supply transaction; never from untracked
/// pickup, RGB, or the layer's existing mobile stock. Unused stock remains
/// with the caller and must be accounted for at session end.
#[derive(Debug, PartialEq)]
pub struct FreshSupply {
    layer: u64,
    extent: Extent,
    revision: u64,
    born: u64,
    chemistry: Chemistry,
    stock: Stock,
}
impl FreshSupply {
    pub fn stock(&self) -> Stock {
        self.stock
    }
    pub fn born(&self) -> u64 {
        self.born
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Deposit {
    pub cohort: CohortId,
    pub cell: u32,
    pub amount: Amounts,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transfer {
    pub from: u32,
    pub to: u32,
    pub amount: Totals,
    pub cohorts_moved: u8,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dirty {
    pub x0: u32,
    pub y0: u32,
    pub x1: u32,
    pub y1: u32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Advance {
    pub ticks: u32,
    pub clock: u64,
    pub fixed_gain: Totals,
    pub dirty: Option<Dirty>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Layer {
    owner: Owner,
    clock: u64,
    cohorts: Vec<Cohort>,
    // Canonically sorted strictly by (row-major cell, cohort ID).
    fragments: Vec<Fragment>,
}

impl Layer {
    /// For a new empty owner only. Existing raw planes must go through
    /// admit_empty or decode_checked. Native scope/generation/undo remains
    /// the host's responsibility; a cloned value is a staging copy, not title.
    pub fn empty(owner: Owner) -> Result<Self, Error> {
        valid_owner(owner)?;
        Ok(Self { owner, clock: 0, cohorts: Vec::new(), fragments: Vec::new() })
    }
    pub fn admit_empty(owner: Owner, raw: &[Vec<u8>]) -> Result<Self, Error> {
        let layer = Self::empty(owner)?;
        let stock = planes::validate_full(owner.extent(), raw)?;
        if stock.mobile != [0; CHANNELS] || stock.fixed != [0; CHANNELS] {
            return Err(Error::UnknownHistory);
        }
        Ok(layer)
    }
    pub fn owner(&self) -> Owner {
        self.owner
    }
    pub fn clock(&self) -> u64 {
        self.clock
    }
    pub fn cohorts(&self) -> &[Cohort] {
        &self.cohorts
    }
    pub fn fragments(&self) -> &[Fragment] {
        &self.fragments
    }
    pub fn cohort(&self, id: CohortId) -> Option<&Cohort> {
        self.cohorts.get(id.index()?)
    }
    pub fn custody(&self) -> Custody {
        let mut out = Custody::default();
        for part in &self.fragments {
            out.add(part);
        }
        out
    }
    pub fn cohort_custody(&self, id: CohortId) -> Option<Custody> {
        self.cohort(id)?;
        let mut out = Custody::default();
        for part in self.fragments.iter().filter(|f| f.cohort == id) {
            out.add(part);
        }
        Some(out)
    }
    pub fn index(&self, x: u32, y: u32) -> Result<u32, Error> {
        let (w, h) = self.owner.extent().size();
        if x >= w || y >= h {
            return Err(Error::Cell);
        }
        Ok(y * w + x)
    }
    fn coords(&self, i: u32) -> Result<(u32, u32), Error> {
        let (w, h) = self.owner.extent().size();
        if i >= w * h {
            return Err(Error::Cell);
        }
        Ok((i % w, i / w))
    }
    fn cell_range(&self, i: u32) -> std::ops::Range<usize> {
        let from = self.fragments.partition_point(|f| f.cell < i);
        let to = self.fragments.partition_point(|f| f.cell <= i);
        from..to
    }
    pub fn cell_fragments(&self, i: u32) -> Result<&[Fragment], Error> {
        self.coords(i)?;
        self.fragments.get(self.cell_range(i)).ok_or(Error::Custody)
    }
    pub fn cell(&self, i: u32) -> Result<Cell, Error> {
        material_cell(self.cell_fragments(i)?)
    }
    fn check(&self, expected: Owner) -> Result<(), Error> {
        if self.owner != expected { Err(Error::Stale) } else { Ok(()) }
    }

    pub fn fresh_supply(
        &self,
        stock: Stock,
        formulation: Formulation,
        depth: f64,
        initial_oxygen: f64,
        conditioning: f64,
    ) -> Result<FreshSupply, Error> {
        if stock.binder() == 0 {
            return Err(Error::Amount);
        }
        let chemistry = Chemistry::new(formulation, depth, initial_oxygen, conditioning)?;
        Ok(FreshSupply {
            layer: self.owner.layer(),
            extent: self.owner.extent(),
            revision: self.owner.revision(),
            born: self.clock,
            chemistry,
            stock,
        })
    }

    /// Exact proportional finite introduction at this model tick. A zero
    /// amount, stale supply, missing binder for a newly created cohort,
    /// forbidden cell or over-budget overlap leaves BOTH owners untouched.
    /// Identical age-zero chemistry at this same birth tick shares one model.
    pub fn deposit(
        &mut self,
        expected: Owner,
        supply: &mut FreshSupply,
        cell: u32,
        writable: bool,
        wanted: u32,
    ) -> Result<Deposit, Error> {
        self.check(expected)?;
        self.coords(cell)?;
        if supply.layer != self.owner.layer()
            || supply.extent != self.owner.extent()
            || supply.revision != self.owner.revision()
            || supply.born != self.clock
        {
            return Err(Error::Stale);
        }
        if !writable {
            return Err(Error::Cell);
        }
        if wanted == 0 || wanted > supply.stock.volume() {
            return Err(Error::Amount);
        }
        let current_cell = self.cell(cell)?;
        if wanted > current_cell.space() {
            return Err(Error::Capacity);
        }
        let (amount, rest) = take_fresh(supply.stock, wanted)?;
        let existing = self
            .cohorts
            .iter()
            .position(|c| c.phase.retired_at.is_none() && c.born == self.clock && c.chemistry == supply.chemistry);
        let is_new = existing.is_none();
        let ci = existing.unwrap_or(self.cohorts.len());
        if ci >= MAX_COHORTS {
            return Err(Error::Limit);
        }
        if is_new && amount.get(BINDER).copied().unwrap_or(0) == 0 {
            return Err(Error::Amount);
        }
        let id = CohortId((ci + 1) as u16);
        let key = (cell, id);
        let search = self.fragments.binary_search_by_key(&key, |f| f.key());
        let mut staged = match search {
            Ok(at) => *self.fragments.get(at).ok_or(Error::Custody)?,
            Err(_) => {
                if self.fragments.len() >= MAX_FRAGMENTS || self.cell_fragments(cell)?.len() >= MAX_COHORTS_PER_CELL {
                    return Err(Error::Limit);
                }
                Fragment { cell, cohort: id, mobile: [0; CHANNELS], fixed: [0; CHANNELS] }
            }
        };
        combine(&mut staged.mobile, amount)?;
        let next = self.owner.advanced()?;
        // All prospective fallible checks, including debit, precede publish.
        match search {
            Ok(at) => *self.fragments.get_mut(at).ok_or(Error::Custody)? = staged,
            Err(at) => self.fragments.insert(at, staged),
        }
        if is_new {
            self.cohorts.push(Cohort { born: self.clock, chemistry: supply.chemistry, phase: ExportPhase::default() });
        }
        supply.stock = rest;
        supply.revision = next.revision();
        self.owner = next;
        Ok(Deposit { cohort: id, cell, amount })
    }

    /// One exact adjacent, caller-admitted contact transfer. Sample all
    /// participating age cohorts by offered *mobile* volume, then sample
    /// their channels proportionally. No selective separation by component,
    /// distant motion, or movement of fixed stock. This is a custody primitive,
    /// not yet the native bristle/path solver; the actual host must supply
    /// its independent contact/boundary/selection and motion allowance.
    pub fn transfer(
        &mut self,
        expected: Owner,
        from: u32,
        to: u32,
        writable: [bool; 2],
        wanted: u32,
    ) -> Result<Transfer, Error> {
        self.check(expected)?;
        let (ax, ay) = self.coords(from)?;
        let (bx, by) = self.coords(to)?;
        if ax.abs_diff(bx) + ay.abs_diff(by) != 1 || writable != [true, true] {
            return Err(Error::Cell);
        }
        if wanted == 0 {
            return Err(Error::Amount);
        }
        if wanted > self.cell(to)?.space() {
            return Err(Error::Capacity);
        }
        let src_range = self.cell_range(from);
        let dst_range = self.cell_range(to);
        let mut src = self.fragments.get(src_range.clone()).ok_or(Error::Custody)?.to_vec();
        let mut dst = self.fragments.get(dst_range.clone()).ok_or(Error::Custody)?.to_vec();
        let offered = src
            .iter()
            .map(|p| {
                let phase = self.cohort(p.cohort).ok_or(Error::Custody)?;
                Ok(target(u64::from(volume(p.mobile)), u64::from(phase.workability_q16())))
            })
            .collect::<Result<Vec<_>, Error>>()?;
        let available: u64 = offered.iter().sum();
        if u64::from(wanted) > available {
            return Err(Error::Amount);
        }
        let mut cumulative = 0u64;
        let mut assigned = 0u64;
        let mut moved = [0u64; CHANNELS];
        let mut count = 0u8;
        for (part, offer) in src.iter_mut().zip(offered) {
            cumulative += offer;
            let next = u64::from(wanted) * cumulative / available;
            let n = (next - assigned) as u32;
            assigned = next;
            if n == 0 {
                continue;
            }
            let (amount, rest) = proportional(part.mobile, n)?;
            part.mobile = rest;
            for (a, b) in moved.iter_mut().zip(amount) {
                *a += u64::from(b);
            }
            let found = dst.binary_search_by_key(&part.cohort, |f| f.cohort);
            match found {
                Ok(at) => {
                    let d = dst.get_mut(at).ok_or(Error::Custody)?;
                    combine(&mut d.mobile, amount)?;
                }
                Err(at) => {
                    if dst.len() >= MAX_COHORTS_PER_CELL {
                        return Err(Error::Limit);
                    }
                    dst.insert(at, Fragment { cell: to, cohort: part.cohort, mobile: amount, fixed: [0; CHANNELS] });
                }
            }
            count += 1;
        }
        src.retain(|p| !p.empty());
        let rows = self.fragments.len() - src_range.len() - dst_range.len() + src.len() + dst.len();
        if rows > MAX_FRAGMENTS || moved.iter().sum::<u64>() != u64::from(wanted) {
            return Err(Error::Limit);
        }
        let next = self.owner.advanced()?;
        // Replace farther row range first, so old earlier indices stay valid.
        if from < to {
            drop(self.fragments.splice(dst_range, dst));
            drop(self.fragments.splice(src_range, src));
        } else {
            drop(self.fragments.splice(src_range, src));
            drop(self.fragments.splice(dst_range, dst));
        }
        self.owner = next;
        Ok(Transfer { from, to, amount: moved, cohorts_moved: count })
    }

    /// Effective work budget lets the UI show the largest legal explicit
    /// time action. Retain the original conservative admission limit even
    /// though spatial apportionment now runs just once at the final target.
    /// Its worst case is 33 threshold scans and one assignment scan per
    /// fragment/channel (<11.2M at MAX_FRAGMENTS). For <=34 ticks this plus
    /// 128*MAX_COHORTS*34 fits MAX_ADVANCE_WORK; for longer actions the old
    /// per-tick fragment charge already covers the complete spatial pass.
    /// No automatic background or wall-clock advancement.
    pub fn max_advance_ticks(&self) -> u32 {
        let cost = (self.fragments.len() as u64 * CHANNELS as u64 + self.cohorts.len() as u64 * 128).max(1);
        (MAX_ADVANCE_WORK / cost)
            .min(u64::from(curing::MAX_ADVANCE_TICKS))
            .min(curing::MAX_MODEL_TICKS.saturating_sub(self.clock)) as u32
    }

    /// Advance each existing cohort by the same explicit model time. The
    /// exact existing chemistry substeps and export-anchor network target
    /// are unchanged. Only the spatial allocation of newly due fixed
    /// quanta changes: use earliest proportional midpoint deadlines from
    /// each fragment's immutable total and current fixed lower bound.
    /// This conserves the target, cannot unfix or overfill a cell, and is
    /// independent of how a user partitions the same substeps into actions.
    /// Existing fixed bias due to prior painting/import is never undone.
    /// Because stocks do not move during this action and q is monotone, all
    /// incremental target gains telescope to one final exact selection of
    /// the same ordered available deadlines. No spatial per-tick scan or
    /// hidden ageing cursor is needed.
    pub fn advance(&mut self, expected: Owner, climate: Environment, ticks: u32) -> Result<Advance, Error> {
        self.check(expected)?;
        if ticks > self.max_advance_ticks() {
            return Err(Error::Limit);
        }
        let end = self.clock.checked_add(u64::from(ticks)).ok_or(Error::Clock)?;
        let mut receipt = Advance { ticks, clock: end, fixed_gain: [0; CHANNELS], dirty: None };
        if ticks == 0 {
            return Ok(receipt);
        }
        let next_owner = self.owner.advanced()?;
        let mut staged = self.clone();
        // One bounded index construction, not a full fragments-by-cohorts
        // nested scan for each chemistry tick.
        let mut groups = vec![Vec::<usize>::new(); staged.cohorts.len()];
        let mut sums = vec![Custody::default(); staged.cohorts.len()];
        for (i, f) in staged.fragments.iter().enumerate() {
            let id = f.cohort.index().ok_or(Error::Custody)?;
            groups.get_mut(id).ok_or(Error::Custody)?.push(i);
            sums.get_mut(id).ok_or(Error::Custody)?.add(f);
        }
        let (w, _) = staged.owner.extent().size();
        for ((cohort, indices), accum) in staged.cohorts.iter_mut().zip(&groups).zip(&mut sums) {
            if cohort.phase.retired_at.is_some() {
                continue;
            }
            let before_q = network(&cohort.chemistry);
            let mut q = before_q;
            // Preserve EACH independent chemistry substep and its validity
            // check, just as before. No coupling to spatial film allocation
            // or to another cohort is introduced.
            for _ in 0..ticks {
                cohort.chemistry.advance(climate, 1)?;
                let next = network(&cohort.chemistry);
                if next < q {
                    return Err(Error::Custody);
                }
                q = next;
            }
            if q == before_q {
                continue;
            }
            let total = accum.total();
            for (channel, (((total, base), (mobile, fixed)), gain)) in total
                .into_iter()
                .zip(cohort.phase.fixed)
                .zip(accum.mobile.iter_mut().zip(&mut accum.fixed))
                .zip(&mut receipt.fixed_gain)
                .enumerate()
            {
                let due = cohort.phase.target(total, base, q)?.checked_sub(*fixed).ok_or(Error::Custody)?;
                if due == 0 {
                    continue;
                }
                // Per-channel deadlines use actual mobile+fixed quantities.
                // This cannot borrow from another channel or old fixed stock.
                apportion_fixed(&mut staged.fragments, indices, channel, due, *mobile, w, &mut receipt.dirty)?;
                *mobile = mobile.checked_sub(due).ok_or(Error::Custody)?;
                *fixed = fixed.checked_add(due).ok_or(Error::Custody)?;
                *gain = gain.checked_add(due).ok_or(Error::Custody)?;
            }
        }
        staged.clock = end;
        staged.owner = next_owner;
        staged.validate()?;
        if staged.custody().total() != self.custody().total() {
            return Err(Error::Custody);
        }
        *self = staged;
        Ok(receipt)
    }

    /// Exact occupied cells in a real bounded ROI, sorted in local
    /// row-major order. The canonical book already owns every fragment;
    /// only genuine gaps in those sorted rows are omitted. No age, stock
    /// or spatial data is inferred from a visible color or from a cache.
    pub(crate) fn occupied_projection(
        &self,
        rect: Rect,
    ) -> Result<impl Iterator<Item = Result<(usize, Cell), Error>> + '_, Error> {
        let (x, y, w, h) = rect.xywh();
        let valid = Rect::new(self.owner.extent(), x, y, w, h)?;
        if valid != rect {
            return Err(Error::Extent);
        }
        let width = self.owner.extent().size().0;
        let fragments = self.fragments.as_slice();
        Ok((0..h).flat_map(move |row| {
            let start = (y + row) * width + x;
            let end = start + w;
            // Two row-bound seeks, then contiguous same-cell groups. No
            // per-empty-cell lookup or dense intermediate Cell buffer.
            let (_, tail) = fragments.split_at(fragments.partition_point(|f| f.cell < start));
            let (occupied, _) = tail.split_at(tail.partition_point(|f| f.cell < end));
            occupied.chunk_by(|a, b| a.cell == b.cell).map(move |parts| {
                let id = parts.first().ok_or(Error::Custody)?.cell;
                let col = id.checked_sub(start).filter(|&col| col < w).ok_or(Error::Custody)?;
                let cell = material_cell(parts)?;
                if cell.height() == 0 {
                    return Err(Error::Custody);
                }
                Ok(((row * w + col) as usize, cell))
            })
        }))
    }

    fn sparse_projection(&self, rect: Rect) -> Result<planes::SparseRegionWriter, Error> {
        let occupied = self.occupied_projection(rect)?;
        let mut writer = planes::SparseRegionWriter::new(rect);
        for part in occupied {
            let (index, cell) = part?;
            writer.push(index, cell)?;
        }
        Ok(writer)
    }

    /// Stream canonical occupied cells into the single admitted kind-3
    /// byte codec. Empty opaque raw padding is exactly initialized once.
    /// The returned complete rectangular Region has identical data, not
    /// a new sparse file format, material revision or GPU owner.
    pub fn projection(&self, rect: Rect) -> Result<Region, Error> {
        Ok(self.sparse_projection(rect)?.finish()?)
    }

    /// Exact prior dense implementation, retained only as an independent
    /// byte-level work/validation oracle for native core tests.
    #[cfg(test)]
    pub(crate) fn reference_projection(&self, rect: Rect) -> Result<Region, Error> {
        let (x, y, w, h) = rect.xywh();
        let valid = Rect::new(self.owner.extent(), x, y, w, h)?;
        if valid != rect {
            return Err(Error::Extent);
        }
        let mut cells = Vec::with_capacity(rect.pixels());
        let width = self.owner.extent().size().0;
        for row in y..y + h {
            let start = row * width + x;
            let mut cursor = self.fragments.partition_point(|f| f.cell < start);
            for id in start..start + w {
                let lo = cursor;
                while self.fragments.get(cursor).is_some_and(|f| f.cell == id) {
                    cursor += 1;
                }
                cells.push(material_cell(self.fragments.get(lo..cursor).ok_or(Error::Custody)?)?);
            }
        }
        let film = transport::Film::from_cells(w as usize, h as usize, cells)?;
        Ok(Region::of_film(rect, &film)?)
    }
    /// Complete original owner validation and exact projected plane equality,
    /// one <=256-square tile at a time. History must match EVERY channel and
    /// location, not just totals. No naked nonempty kind-3 migration.
    pub fn verify_projection(&self, raw: &[Vec<u8>]) -> Result<(), Error> {
        let e = self.owner.extent();
        if raw.len() != planes::PLANES || raw.iter().any(|p| p.len() != e.plane_bytes()) {
            return Err(Error::Plane(planes::Error::Length));
        }
        let (w, h) = e.size();
        let tile = transport::MAX_SIDE as u32;
        // Same tile ordering and failure classes as extract->validate->
        // project->encode->compare. No matching raw data is trusted by hash,
        // aggregate totals or metadata only. A valid mismatch waits until
        // this tile has passed all raw validation; invalid alpha/reserved/cap
        // later in the same tile remains Plane(Cell), even after disagreement.
        for y in (0..h).step_by(tile as usize) {
            for x in (0..w).step_by(tile as usize) {
                let r = Rect::new(e, x, y, (w - x).min(tile), (h - y).min(tile))?;
                let (_, _, rw, rh) = r.xywh();
                let mut matched = true;
                for row in y..y + rh {
                    let start = row * w + x;
                    let end = start + rw;
                    let mut cursor = self.fragments.partition_point(|f| f.cell < start);
                    let mut cell = start;
                    while cell < end {
                        let next = self.fragments.get(cursor).map_or(end, |f| f.cell.min(end));
                        if next > cell {
                            matched &= planes::matches_empty_span(raw, cell as usize * 4, (next - cell) as usize)?;
                            cell = next;
                            continue;
                        }
                        let lo = cursor;
                        while self.fragments.get(cursor).is_some_and(|f| f.cell == cell) {
                            cursor += 1;
                        }
                        let expected = material_cell(self.fragments.get(lo..cursor).ok_or(Error::Custody)?)?;
                        matched &= planes::matches_cell_at(raw, cell as usize * 4, expected)?;
                        cell += 1;
                    }
                }
                if !matched {
                    return Err(Error::Custody);
                }
            }
        }
        Ok(())
    }

    #[cfg(test)]
    fn reference_verify_projection(&self, raw: &[Vec<u8>]) -> Result<(), Error> {
        let e = self.owner.extent();
        if raw.len() != planes::PLANES || raw.iter().any(|p| p.len() != e.plane_bytes()) {
            return Err(Error::Plane(planes::Error::Length));
        }
        let (w, h) = e.size();
        let tile = transport::MAX_SIDE as u32;
        for y in (0..h).step_by(tile as usize) {
            for x in (0..w).step_by(tile as usize) {
                let r = Rect::new(e, x, y, (w - x).min(tile), (h - y).min(tile))?;
                let actual = planes::extract(e, r, raw)?;
                if self.reference_projection(r)? != actual {
                    return Err(Error::Custody);
                }
            }
        }
        Ok(())
    }

    fn validate(&self) -> Result<(), Error> {
        valid_owner(self.owner)?;
        if self.clock > curing::MAX_MODEL_TICKS
            || self.cohorts.len() > MAX_COHORTS
            || self.fragments.len() > MAX_FRAGMENTS
        {
            return Err(Error::Limit);
        }
        let mut old_birth = 0;
        for c in &self.cohorts {
            let end = c.phase.retired_at.unwrap_or(self.clock);
            if c.born < old_birth || end > self.clock || end.checked_sub(c.born) != Some(c.chemistry.ticks()) {
                return Err(Error::Clock);
            }
            old_birth = c.born;
        }
        if self.cohorts.iter().enumerate().any(|(i, c)| {
            c.phase.retired_at.is_none()
                && c.born == self.clock
                && self
                    .cohorts
                    .iter()
                    .take(i)
                    .any(|a| a.phase.retired_at.is_none() && a.born == c.born && a.chemistry == c.chemistry)
        }) {
            return Err(Error::Custody);
        }
        let mut prev = None;
        let mut cell = None;
        let mut height = 0u32;
        let mut count = 0usize;
        let mut sums = vec![Custody::default(); self.cohorts.len()];
        for f in &self.fragments {
            self.coords(f.cell)?;
            if prev.is_some_and(|key| key >= f.key()) || f.empty() {
                return Err(Error::Custody);
            }
            prev = Some(f.key());
            if cell != Some(f.cell) {
                cell = Some(f.cell);
                height = 0;
                count = 0;
            }
            count += 1;
            height += f.height();
            if count > MAX_COHORTS_PER_CELL || height > CELL_CAP {
                return Err(Error::Capacity);
            }
            sums.get_mut(f.cohort.index().ok_or(Error::Custody)?).ok_or(Error::Custody)?.add(f);
        }
        for (cohort, sum) in self.cohorts.iter().zip(sums) {
            let totals = sum.total();
            let phase = cohort.phase;
            let retired = phase.retired_at.is_some();
            let q = network(&cohort.chemistry);
            if u64::from(phase.q) > q
                || u64::from(phase.q) >= Q
                || (phase.present() && phase.exported == [0; CHANNELS])
                || (retired != (totals == [0; CHANNELS]))
                || (!retired && totals.get(BINDER).copied().unwrap_or(0) == 0)
            {
                return Err(Error::Custody);
            }
            let ever_binder = totals
                .get(BINDER)
                .copied()
                .unwrap_or(0)
                .checked_add(phase.exported.get(BINDER).copied().unwrap_or(0))
                .ok_or(Error::Custody)?;
            if ever_binder == 0 {
                return Err(Error::Custody);
            }
            for (((n, f), base), exported) in totals.into_iter().zip(sum.fixed).zip(phase.fixed).zip(phase.exported) {
                let ever = n.checked_add(exported).ok_or(Error::Custody)?;
                // A past fixed anchor cannot exceed what all historically
                // introduced units could have fixed at that phase, even
                // before the exact exported mobile units left.
                let max_base = (u128::from(ever) * u128::from(phase.q) / u128::from(Q)) as u64;
                if base > f || base > max_base || phase.target(n, base, q)? != f {
                    return Err(Error::Custody);
                }
            }
        }
        Ok(())
    }

    /// Canonical bounded companion record. Embed in the same validated
    /// outer material/history transaction as exact seven planes; never write
    /// it as an independent mutable preference or a late optional sidecar.
    /// Not authentication, or proof of the external deposit history.
    pub fn encode(&self) -> Vec<u8> {
        let exports = self.cohorts.iter().any(|c| c.phase.present());
        let cohort_bytes = COHORT_BYTES + if exports { EXPORT_BYTES } else { 0 };
        let mut out =
            Vec::with_capacity(HEADER + self.cohorts.len() * cohort_bytes + self.fragments.len() * FRAGMENT_BYTES);
        let (w, h) = self.owner.extent().size();
        out.extend_from_slice(if exports { EXPORT_MAGIC } else { MAGIC });
        out.extend_from_slice(&self.owner.layer().to_le_bytes());
        out.extend_from_slice(&self.owner.revision().to_le_bytes());
        for n in [w, h, self.owner.layout()] {
            out.extend_from_slice(&n.to_le_bytes());
        }
        out.extend_from_slice(&self.clock.to_le_bytes());
        out.extend_from_slice(&(self.cohorts.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(self.fragments.len() as u32).to_le_bytes());
        for c in &self.cohorts {
            out.extend_from_slice(&c.born.to_le_bytes());
            out.extend_from_slice(&c.chemistry.encode());
            if exports {
                out.extend_from_slice(&c.phase.q.to_le_bytes());
                out.extend_from_slice(&0u16.to_le_bytes());
                out.extend_from_slice(&c.phase.retired_at.unwrap_or(u64::MAX).to_le_bytes());
                for n in c.phase.fixed.into_iter().chain(c.phase.exported) {
                    out.extend_from_slice(&n.to_le_bytes());
                }
            }
        }
        for f in &self.fragments {
            out.extend_from_slice(&f.cell.to_le_bytes());
            out.extend_from_slice(&f.cohort.raw().to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            for n in f.mobile.into_iter().chain(f.fixed) {
                out.extend_from_slice(&n.to_le_bytes());
            }
        }
        out
    }
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() < HEADER || bytes.len() > MAX_WIRE_BYTES {
            return Err(Error::Wire);
        }
        let mut at = bytes;
        let exports = match &take::<8>(&mut at)? {
            m if m == MAGIC => false,
            m if m == EXPORT_MAGIC => true,
            _ => return Err(Error::Wire),
        };
        let cohort_bytes = COHORT_BYTES + if exports { EXPORT_BYTES } else { 0 };
        let layer = read64(&mut at)?;
        let revision = read64(&mut at)?;
        let w = read32(&mut at)?;
        let h = read32(&mut at)?;
        let layout = read32(&mut at)?;
        let clock = read64(&mut at)?;
        let nc = usize::from(read16(&mut at)?);
        if read16(&mut at)? != 0 {
            return Err(Error::Wire);
        }
        let nf = read32(&mut at)? as usize;
        if nc > MAX_COHORTS || nf > MAX_FRAGMENTS || bytes.len() != HEADER + nc * cohort_bytes + nf * FRAGMENT_BYTES {
            return Err(Error::Wire);
        }
        let owner = Owner::new(layer, revision, Extent::new(w, h)?, layout)?;
        valid_owner(owner)?;
        let mut cohorts = Vec::with_capacity(nc);
        for _ in 0..nc {
            let born = read64(&mut at)?;
            let wire = take::<{ curing::WIRE_LEN }>(&mut at)?;
            let chemistry = Chemistry::decode(&wire)?;
            let phase = if exports {
                let q = read16(&mut at)?;
                if read16(&mut at)? != 0 {
                    return Err(Error::Wire);
                }
                let end = read64(&mut at)?;
                let retired_at = (end != u64::MAX).then_some(end);
                let mut fixed = [0; CHANNELS];
                let mut exported = [0; CHANNELS];
                for n in fixed.iter_mut().chain(&mut exported) {
                    *n = read64(&mut at)?;
                }
                ExportPhase { q, fixed, exported, retired_at }
            } else {
                ExportPhase::default()
            };
            cohorts.push(Cohort { born, chemistry, phase });
        }
        let mut fragments = Vec::with_capacity(nf);
        for _ in 0..nf {
            let cell = read32(&mut at)?;
            let cohort = CohortId(read16(&mut at)?);
            if read16(&mut at)? != 0 {
                return Err(Error::Wire);
            }
            let mut mobile = [0; CHANNELS];
            let mut fixed = [0; CHANNELS];
            for n in mobile.iter_mut().chain(&mut fixed) {
                *n = read16(&mut at)?;
            }
            fragments.push(Fragment { cell, cohort, mobile, fixed });
        }
        let state = Self { owner, clock, cohorts, fragments };
        if !at.is_empty() {
            return Err(Error::Wire);
        }
        state.validate()?;
        if state.encode() != bytes {
            return Err(Error::Wire);
        }
        Ok(state)
    }
    pub fn decode_checked(expected: Owner, bytes: &[u8], raw: &[Vec<u8>]) -> Result<Self, Error> {
        let out = Self::decode(bytes)?;
        out.check(expected)?;
        out.verify_projection(raw)?;
        Ok(out)
    }
}

fn valid_owner(owner: Owner) -> Result<(), Error> {
    let (w, h) = owner.extent().size();
    if w > MAX_SIDE || h > MAX_SIDE || owner.layout() != planes::PALETTE_LAYOUT {
        return Err(Error::Owner);
    }
    Ok(())
}

fn material_cell(parts: &[Fragment]) -> Result<Cell, Error> {
    let mut m = [0u32; CHANNELS];
    let mut f = [0u32; CHANNELS];
    for p in parts {
        for ((a, b), (c, d)) in m.iter_mut().zip(&mut f).zip(p.mobile.into_iter().zip(p.fixed)) {
            *a += u32::from(c);
            *b += u32::from(d);
        }
    }
    Ok(Cell::new(Stock::new(m)?, Stock::new(f)?)?)
}

/// Exact fixed-point deadline ordering. Every nonzero channel total is at
/// most CELL_CAP (65535). Distinct fractions with those denominators differ
/// by at least 1/CELL_CAP^2 > 1/2^32, so their ceil-scaled keys cannot collide.
/// Equal rationals retain exactly equal keys. A next unit k has marginal
/// weighted squared fixed-fraction cost (2*k-1)/total, in (0,2).
const FIXED_DEADLINE_SCALE: u64 = 1u64 << 32;
const FIXED_DEADLINE_LAST: u64 = 2 * FIXED_DEADLINE_SCALE;

fn fixed_units_through(m: u16, f: u16, key: u64) -> u64 {
    let total = u64::from(m) + u64::from(f);
    // 2*k-1 <= floor(key*total/2^32). The product fits within 49 bits.
    let max_k = (key * total / FIXED_DEADLINE_SCALE).div_ceil(2);
    max_k.saturating_sub(u64::from(f)).min(u64::from(m))
}

/// Among all choices with monotonic per-cell fixed stock and this exact
/// global target, selecting the earliest available marginal costs minimizes
/// sum(fixed_i^2/total_i), or equivalently the cell-mass-weighted squared
/// disparity of fixed fractions. This is a digital allocation policy, not
/// a material kinetics/transport law. The global chemistry target is supplied
/// by the existing phase; an already overrepresented fixed cell is left alone.
/// Search the threshold with at most 33 linear scans, then assign lower keys
/// plus exact-threshold ties in canonical cell order. No per-quantum loops,
/// global sorting, fractional state, or guessing the original pre-edit film.
fn apportion_fixed(
    fragments: &mut [Fragment],
    indices: &[usize],
    channel: usize,
    need: u64,
    available: u64,
    width: u32,
    dirty: &mut Option<Dirty>,
) -> Result<(), Error> {
    if need == 0 {
        return Ok(());
    }
    if need > available || channel >= CHANNELS || indices.is_empty() {
        return Err(Error::Custody);
    }
    // The all-mobile case needs no threshold scans. If only some stock
    // is due, every available deadline is uniquely ordered except genuine
    // equal-ratio ties, selected by the existing canonical cell order.
    let (low, high, mut ties) = if need == available {
        (FIXED_DEADLINE_LAST, FIXED_DEADLINE_LAST, 0u64)
    } else {
        let (mut lo, mut hi, mut below) = (0u64, FIXED_DEADLINE_LAST, 0u64);
        while hi - lo > 1 {
            let key = lo + (hi - lo) / 2;
            let mut n = 0u64;
            for &at in indices {
                let p = fragments.get(at).ok_or(Error::Custody)?;
                n = n
                    .checked_add(fixed_units_through(
                        *p.mobile.get(channel).ok_or(Error::Custody)?,
                        *p.fixed.get(channel).ok_or(Error::Custody)?,
                        key,
                    ))
                    .ok_or(Error::Custody)?;
                if n >= need {
                    break;
                }
            }
            if n >= need {
                hi = key;
            } else {
                lo = key;
                below = n;
            }
        }
        (lo, hi, need.checked_sub(below).ok_or(Error::Custody)?)
    };
    let mut assigned = 0u64;
    for &at in indices {
        let p = fragments.get_mut(at).ok_or(Error::Custody)?;
        let m = *p.mobile.get(channel).ok_or(Error::Custody)?;
        let f = *p.fixed.get(channel).ok_or(Error::Custody)?;
        let below = fixed_units_through(m, f, low);
        let at_key = fixed_units_through(m, f, high).checked_sub(below).ok_or(Error::Custody)?;
        if at_key > 1 {
            return Err(Error::Custody);
        }
        let extra = ties.min(at_key);
        ties -= extra;
        let n = below.checked_add(extra).ok_or(Error::Custody)?;
        if n == 0 {
            continue;
        }
        let gain = u16::try_from(n).map_err(|_| Error::Custody)?;
        *p.mobile.get_mut(channel).ok_or(Error::Custody)? = m.checked_sub(gain).ok_or(Error::Custody)?;
        *p.fixed.get_mut(channel).ok_or(Error::Custody)? = f.checked_add(gain).ok_or(Error::Custody)?;
        assigned = assigned.checked_add(n).ok_or(Error::Custody)?;
        mark(dirty, p.cell % width, p.cell / width);
    }
    if ties != 0 || assigned != need {
        return Err(Error::Custody);
    }
    Ok(())
}

#[cfg(test)]
mod drying_apportionment_tests;
pub mod stroke;

/// Source-ordered prefix apportionment exactly conserves wanted units, without
/// silently preferentially drawing binder or any particular pigment slot.
fn proportional(source: Amounts, wanted: u32) -> Result<(Amounts, Amounts), Error> {
    let mut rest = source.map(u32::from);
    let got = take_units(&mut rest, wanted)?;
    Ok((got, rest.map(|n| n as u16)))
}
fn take_fresh(source: Stock, wanted: u32) -> Result<(Amounts, Stock), Error> {
    let mut rest = source.units();
    let got = take_units(&mut rest, wanted)?;
    Ok((got, Stock::new(rest)?))
}
fn take_units(rest: &mut [u32; CHANNELS], wanted: u32) -> Result<Amounts, Error> {
    let total = rest.iter().map(|&n| u64::from(n)).sum::<u64>();
    if wanted == 0 || u64::from(wanted) > total || wanted > CELL_CAP {
        return Err(Error::Amount);
    }
    let mut result = [0u16; CHANNELS];
    let mut prefix = 0u64;
    let mut assigned = 0u64;
    for (n, taken) in rest.iter_mut().zip(&mut result) {
        prefix += u64::from(*n);
        let next = u64::from(wanted) * prefix / total;
        *taken = u16::try_from(next - assigned).map_err(|_| Error::Amount)?;
        *n = n.checked_sub(u32::from(*taken)).ok_or(Error::Custody)?;
        assigned = next;
    }
    if assigned != u64::from(wanted) {
        return Err(Error::Custody);
    }
    Ok(result)
}
fn mark(dirty: &mut Option<Dirty>, x: u32, y: u32) {
    *dirty = Some(match *dirty {
        None => Dirty { x0: x, y0: y, x1: x + 1, y1: y + 1 },
        Some(d) => Dirty { x0: x.min(d.x0), y0: y.min(d.y0), x1: (x + 1).max(d.x1), y1: (y + 1).max(d.y1) },
    });
}
fn take<const N: usize>(at: &mut &[u8]) -> Result<[u8; N], Error> {
    let (head, rest) = at.split_first_chunk::<N>().ok_or(Error::Wire)?;
    *at = rest;
    Ok(*head)
}
fn read16(at: &mut &[u8]) -> Result<u16, Error> {
    Ok(u16::from_le_bytes(take(at)?))
}
fn read32(at: &mut &[u8]) -> Result<u32, Error> {
    Ok(u32::from_le_bytes(take(at)?))
}
fn read64(at: &mut &[u8]) -> Result<u64, Error> {
    Ok(u64::from_le_bytes(take(at)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::oil_curing::{Medium, OilFamily};

    fn owner(w: u32, h: u32) -> Owner {
        Owner::new(19, 7, Extent::new(w, h).unwrap(), planes::PALETTE_LAYOUT).unwrap()
    }
    fn layer(w: u32, h: u32) -> Layer {
        Layer::empty(owner(w, h)).unwrap()
    }
    fn stock(n: [u32; CHANNELS]) -> Stock {
        Stock::new(n).unwrap()
    }
    fn add(layer: &mut Layer, i: u32, n: [u32; CHANNELS], d: f64) -> Deposit {
        let mut source = layer.fresh_supply(stock(n), Formulation::default(), d, 0.5, 0.5).unwrap();
        let wanted = source.stock().volume();
        let r = layer.deposit(layer.owner(), &mut source, i, true, wanted).unwrap();
        assert_eq!(source.stock(), Stock::EMPTY);
        r
    }
    fn full_small(layer: &Layer) -> planes::RawPlanes {
        let (w, h) = layer.owner().extent().size();
        layer.projection(Rect::new(layer.owner().extent(), 0, 0, w, h).unwrap()).unwrap().into_planes()
    }
    fn verify_cohort(layer: &Layer, id: CohortId) {
        let c = layer.cohort(id).unwrap();
        let s = layer.cohort_custody(id).unwrap();
        let totals = s.total();
        assert_eq!(s.fixed, totals.map(|n| target(n, u64::from(c.network_q16()))));
        let inv = c.chemistry().inventory();
        assert!(inv.oxygen_balance_error().abs() < 1e-9);
        assert!(inv.volatile_balance_error().abs() < 1e-9);
    }

    #[test]
    fn actual_age_book_refuses_balanced_impossible_deep_oxygen_without_changing_stock() {
        let mut l = layer(4, 2);
        let original = stock([400, 0, 0, 0, 400]);
        let mut fresh = l.fresh_supply(original, Formulation::default(), 1., 0., 0.5).unwrap();
        let id = l.deposit(l.owner(), &mut fresh, 0, true, original.volume()).unwrap().cohort;
        let before = full_small(&l);
        let totals = l.custody();
        l.advance(l.owner(), Environment::new(20., 0.5, 0., 0.).unwrap(), 8).unwrap();
        let raw = full_small(&l);
        let valid = l.encode();
        assert_eq!(raw, before);
        assert_eq!(l.custody(), totals);
        assert_eq!(l.cohort(id).unwrap().network_q16(), 0);
        assert_eq!(Layer::decode_checked(l.owner(), &valid, &raw).unwrap(), l);
        // Correct owner, revision, age/birth, all raw planes and network
        // remain identical. Change only a globally balanced impossible
        // oxygen distribution in the actual nested canonical chemistry.
        let mut fake = valid.clone();
        let chemistry = HEADER + 8; // first cohort's birth precedes its real PCOILCR1 record
        assert_eq!(&fake[chemistry..chemistry + 8], b"PCOILCR1");
        let oxygen_in = chemistry + 48;
        let bottom_oxygen = chemistry + 80 + 7 * 48 + 32;
        fake[oxygen_in..oxygen_in + 8].copy_from_slice(&0.000125f64.to_le_bytes());
        fake[bottom_oxygen..bottom_oxygen + 8].copy_from_slice(&0.001f64.to_le_bytes());
        assert_eq!(Layer::decode_checked(l.owner(), &fake, &raw), Err(Error::Chemistry(curing::Error::Wire)));
        assert_eq!(l.encode(), valid);
        assert_eq!(full_small(&l), raw);
        assert_eq!(l.custody(), totals);
    }

    #[test]
    fn actual_age_book_refuses_balanced_impossible_deep_volatile_without_changing_stock() {
        let mut l = layer(4, 2);
        let stock = stock([400, 0, 0, 0, 400]);
        let formulation = Formulation { oil: OilFamily::LinseedLike, medium: Medium::VolatileBearing };
        let mut fresh = l.fresh_supply(stock, formulation, 1., 0., 0.5).unwrap();
        l.deposit(l.owner(), &mut fresh, 0, true, stock.volume()).unwrap();
        let before = full_small(&l);
        let totals = l.custody();
        l.advance(l.owner(), Environment::new(20., 0.5, 0., 0.).unwrap(), 8).unwrap();
        let raw = full_small(&l);
        let valid = l.encode();
        assert_eq!(raw, before);
        assert_eq!(l.custody(), totals);
        assert_eq!(Layer::decode_checked(l.owner(), &valid, &raw).unwrap(), l);
        let mut fake = valid.clone();
        let chemistry = HEADER + 8;
        assert_eq!(&fake[chemistry..chemistry + 8], b"PCOILCR1");
        let emitted = chemistry + 72;
        let bottom_volatile = chemistry + 80 + 7 * 48 + 40;
        fake[emitted..emitted + 8].copy_from_slice(&0.000125f64.to_le_bytes());
        fake[bottom_volatile..bottom_volatile + 8].copy_from_slice(&0.299f64.to_le_bytes());
        assert_eq!(Layer::decode_checked(l.owner(), &fake, &raw), Err(Error::Chemistry(curing::Error::Wire)));
        assert_eq!(l.encode(), valid);
        assert_eq!(full_small(&l), raw);
        assert_eq!(l.custody(), totals);
    }

    #[test]
    fn finite_fresh_source_exact_debit_same_birth_merge_and_revision_guard() {
        let mut l = layer(4, 2);
        let original = stock([400, 300, 200, 100, 1000]);
        let mut a = l.fresh_supply(original, Formulation::default(), 1.0, 0.5, 0.5).unwrap();
        let mut stale = l.fresh_supply(original, Formulation::default(), 1.0, 0.5, 0.5).unwrap();
        let initial = l.owner();
        let first = l.deposit(initial, &mut a, 0, true, 800).unwrap();
        assert_eq!(first.amount, [160, 120, 80, 40, 400]);
        assert_eq!(a.stock().units(), [240, 180, 120, 60, 600]);
        let state = l.encode();
        assert_eq!(l.deposit(initial, &mut a, 1, true, 800), Err(Error::Stale));
        assert_eq!(l.deposit(l.owner(), &mut stale, 1, true, 800), Err(Error::Stale));
        assert_eq!(stale.stock(), original);
        assert_eq!(l.encode(), state);
        let second = l.deposit(l.owner(), &mut a, 1, true, 1200).unwrap();
        assert_eq!(first.cohort, second.cohort);
        assert_eq!(l.cohorts().len(), 1);
        assert_eq!(a.stock(), Stock::EMPTY);
        assert_eq!(l.custody().total(), original.units().map(u64::from));
        assert_eq!(l.custody().fixed, [0; CHANNELS]);
        l.validate().unwrap();
    }

    #[test]
    fn older_network_survives_fresh_overlap_and_actual_age_is_not_reset() {
        let mut l = layer(3, 2);
        let old = add(&mut l, 0, [3000, 200, 700, 100, 6000], 0.5).cohort;
        let r = l.advance(l.owner(), Environment::default(), 8 * 72).unwrap();
        assert_eq!(r.dirty, Some(Dirty { x0: 0, y0: 0, x1: 1, y1: 1 }));
        assert!(r.fixed_gain[BINDER] > 0);
        let old_phase = *l.cohort(old).unwrap();
        let old_mass = l.cohort_custody(old).unwrap();
        let fresh = add(&mut l, 0, [200, 4000, 100, 700, 5000], 4.0).cohort;
        assert_ne!(old, fresh);
        assert_eq!(*l.cohort(old).unwrap(), old_phase);
        assert_eq!(l.cohort_custody(old).unwrap(), old_mass);
        assert_eq!(l.cohort(fresh).unwrap().born(), 8 * 72);
        assert_eq!(l.cohort(fresh).unwrap().chemistry().ticks(), 0);
        assert_eq!(l.cohort_custody(fresh).unwrap().fixed, [0; CHANNELS]);
        assert_eq!(l.cell_fragments(0).unwrap().len(), 2);
        let all = l.custody().total();
        l.advance(l.owner(), Environment::default(), 8 * 24).unwrap();
        assert_eq!(l.custody().total(), all);
        assert_eq!(l.cohort(old).unwrap().chemistry().ticks(), 8 * 96);
        assert_eq!(l.cohort(fresh).unwrap().chemistry().ticks(), 8 * 24);
        assert!(l.cohort(old).unwrap().network_q16() > l.cohort(fresh).unwrap().network_q16());
        verify_cohort(&l, old);
        verify_cohort(&l, fresh);
    }

    #[test]
    fn actual_adjacent_mix_preserves_each_age_fixed_stock_and_exact_channels() {
        let mut l = layer(3, 2);
        let a = add(&mut l, 0, [3000, 0, 1000, 0, 6000], 0.5).cohort;
        l.advance(l.owner(), Environment::default(), 8 * 48).unwrap();
        let b = add(&mut l, 0, [0, 3000, 0, 1000, 6000], 2.0).cohort;
        let before = l.custody();
        let fixed = l.cell(0).unwrap().fixed();
        let ages = l.cohorts().to_vec();
        assert!(fixed.volume() > 0);
        let invalid = l.encode();
        assert_eq!(l.transfer(l.owner(), 0, 2, [true, true], 500), Err(Error::Cell));
        assert_eq!(l.transfer(l.owner(), 0, 1, [true, false], 500), Err(Error::Cell));
        assert_eq!(l.encode(), invalid);
        let moved = l.transfer(l.owner(), 0, 1, [true, true], 2000).unwrap();
        assert_eq!(moved.amount.iter().sum::<u64>(), 2000);
        assert_eq!(moved.cohorts_moved, 2);
        assert_eq!(l.cell_fragments(1).unwrap().len(), 2);
        assert_eq!(l.cell(0).unwrap().fixed(), fixed);
        assert_eq!(l.cell(1).unwrap().fixed(), Stock::EMPTY);
        assert_eq!(l.cohorts(), ages);
        assert_eq!(l.custody(), before);
        verify_cohort(&l, a);
        verify_cohort(&l, b);
        l.advance(l.owner(), Environment::default(), 8 * 24).unwrap();
        assert_eq!(l.custody().total(), before.total());
        assert!(l.cell(0).unwrap().fixed().volume() >= fixed.volume());
        assert!(l.cell(1).unwrap().fixed().volume() > 0);
        verify_cohort(&l, a);
        verify_cohort(&l, b);
    }

    #[test]
    fn identical_substep_replay_and_time_partition_produce_exact_physical_state() {
        let mut a = layer(3, 2);
        // Unequal and tiny fragments exercise both integer apportionment and
        // the accumulated quantized target, independent of action grouping.
        add(&mut a, 0, [17, 19, 23, 29, 37], 1.0);
        add(&mut a, 2, [925, 31, 55, 71, 927], 1.0);
        add(&mut a, 3, [0, 1, 2, 0, 5], 1.0);
        add(&mut a, 5, [100, 0, 123, 321, 999], 4.0);
        let mut b = a.clone();
        let climate = Environment::new(28.0, 0.7, 0.8, 0.75).unwrap();
        a.advance(a.owner(), climate, 900).unwrap();
        b.advance(b.owner(), climate, 313).unwrap();
        b = Layer::decode(&b.encode()).unwrap();
        b.advance(b.owner(), climate, 587).unwrap();
        assert_eq!(a.clock(), b.clock());
        assert_eq!(a.cohorts(), b.cohorts());
        assert_eq!(a.fragments(), b.fragments());
        assert_eq!(full_small(&a), full_small(&b));
        assert_ne!(a.owner().revision(), b.owner().revision());
        let mut reopened = Layer::decode_checked(a.owner(), &a.encode(), &full_small(&a)).unwrap();
        let c = Environment::new(9.0, 0.35, 0.42, 0.25).unwrap();
        a.advance(a.owner(), c, 128).unwrap();
        reopened.advance(reopened.owner(), c, 128).unwrap();
        assert_eq!(a.encode(), reopened.encode());
    }

    #[test]
    fn independent_exchange_keeps_exact_ages_and_stock_across_two_deposit_dates() {
        let mut l = layer(3, 2);
        let formulation = Formulation { oil: OilFamily::LinseedLike, medium: Medium::VolatileBearing };
        let mut supply = l.fresh_supply(stock([2000, 0, 0, 0, 2000]), formulation, 0.5, 0., 0.5).unwrap();
        let old = l.deposit(l.owner(), &mut supply, 0, true, 4000).unwrap().cohort;
        let early = Environment::new_independent(20., 0.95, 1., 0., 1., 0.).unwrap();
        l.advance(l.owner(), early, 384).unwrap();
        assert_eq!(l.cohort(old).unwrap().network_q16(), 0);
        assert!(l.cohort(old).unwrap().chemistry().inventory().volatile_emitted > 0.);
        let mut supply = l.fresh_supply(stock([0, 3000, 0, 0, 5000]), formulation, 0.5, 0., 0.5).unwrap();
        let young = l.deposit(l.owner(), &mut supply, 0, true, 8000).unwrap().cohort;
        assert_ne!(old, young);
        assert_eq!(l.cohort(young).unwrap().born(), 384);
        assert_eq!(l.cohort(young).unwrap().chemistry().ticks(), 0);
        let raw = full_small(&l);
        let s = l.custody();
        let before = l.encode();
        let owner = l.owner();
        let humid = Environment::new_independent(20., 0.95, 1., 0., 0., 1.).unwrap();
        assert_eq!(l.advance(owner, humid, 0).unwrap().dirty, None);
        assert_eq!(l.encode(), before);
        let a = l.advance(owner, humid, 96).unwrap();
        assert_eq!(a.fixed_gain, [0; CHANNELS]);
        assert_eq!(a.dirty, None);
        assert_eq!(l.custody(), s);
        assert_eq!(full_small(&l), raw);
        for (id, ticks, birth) in [(old, 480, 0), (young, 96, 384)] {
            let c = l.cohort(id).unwrap();
            assert_eq!(c.chemistry().ticks(), ticks);
            assert_eq!(c.born(), birth);
            assert!(c.chemistry().summary().conditioning > 0.5);
            assert_eq!(c.network_q16(), 0);
        }
        let old_emitted = l.cohort(old).unwrap().chemistry().inventory().volatile_emitted;
        let mut split = l.clone();
        let cure = Environment::new_independent(20., 0.05, 1., 1., 0., 0.).unwrap();
        let gain = l.advance(l.owner(), cure, 576).unwrap();
        split.advance(split.owner(), cure, 213).unwrap();
        split = Layer::decode_checked(split.owner(), &split.encode(), &full_small(&split)).unwrap();
        split.advance(split.owner(), cure, 363).unwrap();
        assert!(gain.fixed_gain[BINDER] > 0);
        assert_eq!(l.custody().total(), s.total());
        assert_eq!(l.cohorts(), split.cohorts());
        assert_eq!(l.fragments(), split.fragments());
        assert_eq!(full_small(&l), full_small(&split));
        assert_eq!(l.cohort(old).unwrap().chemistry().inventory().volatile_emitted, old_emitted);
        assert_eq!(l.cohort(young).unwrap().chemistry().inventory().volatile_emitted, 0.);
        for id in [old, young] {
            verify_cohort(&l, id);
        }
    }

    #[test]
    fn volatile_loss_alone_keeps_actual_stock_mobile_but_retains_time_revision() {
        let mut l = layer(1, 1);
        let formulation = Formulation { oil: OilFamily::LinseedLike, medium: Medium::VolatileBearing };
        let mut s = l.fresh_supply(stock([1000, 0, 0, 0, 1000]), formulation, 1.0, 0.0, 0.5).unwrap();
        let id = l.deposit(l.owner(), &mut s, 0, true, 2000).unwrap().cohort;
        let old_raw = full_small(&l);
        let old_owner = l.owner();
        let r = l.advance(old_owner, Environment::new(20.0, 0.5, 0.0, 1.0).unwrap(), 800).unwrap();
        let c = l.cohort(id).unwrap().chemistry();
        assert!(c.inventory().volatile_emitted > 0.0);
        assert_eq!(c.summary().average_network, 0.0);
        assert_eq!(c.ticks(), 800);
        assert_eq!(r.fixed_gain, [0; CHANNELS]);
        assert_eq!(r.dirty, None);
        assert_eq!(l.custody().fixed, [0; CHANNELS]);
        assert_eq!(old_raw, full_small(&l));
        assert_ne!(l.owner(), old_owner);
        assert_eq!(Layer::decode_checked(l.owner(), &l.encode(), &old_raw).unwrap(), l);
    }

    #[test]
    fn genuine_different_virtual_depths_drive_distinct_exact_fixed_channels() {
        let mut l = layer(2, 1);
        let n = [2000, 500, 500, 1000, 6000];
        let a = add(&mut l, 0, n, 0.5).cohort;
        let b = add(&mut l, 1, n, 4.0).cohort;
        l.advance(l.owner(), Environment::default(), 8 * 72).unwrap();
        let ca = l.cohort(a).unwrap();
        let cb = l.cohort(b).unwrap();
        assert!(ca.network_q16() > cb.network_q16());
        let aa = l.cohort_custody(a).unwrap();
        let bb = l.cohort_custody(b).unwrap();
        assert!(aa.fixed.into_iter().zip(bb.fixed).all(|(x, y)| x > y));
        assert_eq!(aa.total(), bb.total());
        assert!(l.cell(0).unwrap().mobile().volume() < l.cell(1).unwrap().mobile().volume());
        verify_cohort(&l, a);
        verify_cohort(&l, b);
    }

    #[test]
    fn exact_plane_binding_rejects_unknown_age_wrong_location_and_wire_corruption() {
        let mut l = layer(3, 2);
        let empty = planes::empty_full(l.owner().extent());
        assert_eq!(Layer::admit_empty(l.owner(), &empty).unwrap(), l);
        add(&mut l, 0, [600, 500, 400, 300, 2200], 0.5);
        l.advance(l.owner(), Environment::default(), 8 * 24).unwrap();
        let bytes = l.encode();
        let raw = full_small(&l);
        assert_eq!(bytes.len(), HEADER + COHORT_BYTES + FRAGMENT_BYTES);
        assert_eq!(Layer::admit_empty(l.owner(), &raw), Err(Error::UnknownHistory));
        assert_eq!(Layer::decode_checked(l.owner(), &bytes, &raw).unwrap(), l);
        assert_eq!(Layer::decode_checked(l.owner().advanced().unwrap(), &bytes, &raw), Err(Error::Stale));
        assert!(Layer::decode(&bytes[..bytes.len() - 1]).is_err());
        let mut trailing = bytes.clone();
        trailing.push(0);
        assert!(Layer::decode(&trailing).is_err());
        let mut novel = bytes.clone();
        novel[7] = b'2';
        assert!(Layer::decode(&novel).is_err());
        let mut count = bytes.clone();
        count[48..52].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(Layer::decode(&count).is_err());
        let mut wrong_clock = bytes.clone();
        wrong_clock[36..44].copy_from_slice(&0u64.to_le_bytes());
        assert!(Layer::decode(&wrong_clock).is_err());
        let row = HEADER + COHORT_BYTES;
        let mut bad_id = bytes.clone();
        bad_id[row + 4..row + 6].copy_from_slice(&0u16.to_le_bytes());
        assert!(Layer::decode(&bad_id).is_err());
        let mut spare = bytes.clone();
        spare[row + 6] = 1;
        assert!(Layer::decode(&spare).is_err());
        let mut mass = l.clone();
        mass.fragments[0].mobile[BINDER] -= 1;
        mass.fragments[0].fixed[BINDER] += 1;
        assert!(Layer::decode(&mass.encode()).is_err());
        let mut displaced = l.clone();
        displaced.fragments[0].cell = 1;
        assert!(Layer::decode(&displaced.encode()).is_ok()); // well-formed, wrong owner content
        assert_eq!(Layer::decode_checked(l.owner(), &displaced.encode(), &raw), Err(Error::Custody));
        let mut corrupted = raw.clone();
        corrupted[0][3] = 254;
        assert!(Layer::decode_checked(l.owner(), &bytes, &corrupted).is_err());
    }

    #[test]
    fn distinct_cohort_overlap_limit_and_stale_supply_are_atomic() {
        let mut l = layer(2, 2);
        for depth in [0.5, 1.0, 2.0, 3.0] {
            add(&mut l, 0, [200, 0, 0, 0, 200], depth);
        }
        let mut fifth = l.fresh_supply(stock([100, 0, 0, 0, 100]), Formulation::default(), 4.0, 0.5, 0.5).unwrap();
        let before = l.encode();
        let stock_before = fifth.stock();
        assert_eq!(l.deposit(l.owner(), &mut fifth, 0, true, 200), Err(Error::Limit));
        assert_eq!(l.encode(), before);
        assert_eq!(fifth.stock(), stock_before);
        let fifth_id = l.deposit(l.owner(), &mut fifth, 1, true, 200).unwrap().cohort;
        assert_eq!(l.cohorts().len(), 5);
        let before = l.encode();
        assert_eq!(l.transfer(l.owner(), 1, 0, [true, true], 100), Err(Error::Limit));
        assert_eq!(l.encode(), before);
        // No accidental exposure reset: a dated fresh source cannot enter
        // after even a chemistry-only tick (even if the raw planes didn't move).
        let mut s = l.fresh_supply(stock([100, 0, 0, 0, 100]), Formulation::default(), 4.0, 0.5, 0.5).unwrap();
        l.advance(l.owner(), Environment::default(), 1).unwrap();
        let before = l.encode();
        assert_eq!(l.deposit(l.owner(), &mut s, 2, true, 200), Err(Error::Stale));
        assert_eq!(l.encode(), before);
        assert_eq!(l.cohort(fifth_id).unwrap().chemistry().ticks(), 1);
    }

    #[test]
    fn sparse_large_layer_has_exact_bound_and_refuses_excess_work_before_mutation() {
        let mut l = layer(257, 256);
        let mut s = l
            .fresh_supply(stock([0, 0, 0, 0, MAX_FRAGMENTS as u32 + 1]), Formulation::default(), 1.0, 0.5, 0.5)
            .unwrap();
        for i in 0..MAX_FRAGMENTS as u32 {
            l.deposit(l.owner(), &mut s, i, true, 1).unwrap();
        }
        assert_eq!(l.fragments().len(), MAX_FRAGMENTS);
        assert_eq!(l.cohorts().len(), 1);
        let next = l.max_advance_ticks() + 1;
        assert!(next < curing::MAX_ADVANCE_TICKS);
        let before = l.encode();
        assert!(before.len() < MAX_WIRE_BYTES);
        assert_eq!(l.deposit(l.owner(), &mut s, MAX_FRAGMENTS as u32, true, 1), Err(Error::Limit));
        assert_eq!(s.stock().binder(), 1);
        assert_eq!(l.advance(l.owner(), Environment::default(), next), Err(Error::Limit));
        assert_eq!(l.encode(), before);
        assert_eq!(Layer::decode(&before).unwrap(), l);
        // Existing room in an existing parcel is still admissible at cap.
        l.deposit(l.owner(), &mut s, 0, true, 1).unwrap();
        assert_eq!(s.stock(), Stock::EMPTY);
        assert_eq!(l.fragments().len(), MAX_FRAGMENTS);
        verify_cohort(&l, CohortId(1));
    }

    #[test]
    fn tiling_projection_validates_far_sparse_pixels_and_exact_empty_padding() {
        let mut l = layer(513, 2);
        add(&mut l, 0, [2, 3, 5, 7, 11], 0.5);
        add(&mut l, 1025, [19, 23, 29, 31, 37], 2.0);
        l.advance(l.owner(), Environment::default(), 8 * 48).unwrap();
        let e = l.owner().extent();
        let mut full = planes::empty_full(e);
        for x in [0, 256, 512] {
            let w = (513 - x).min(256);
            let r = Rect::new(e, x, 0, w, 2).unwrap();
            let p = l.projection(r).unwrap();
            for (src, dst) in p.planes().iter().zip(&mut full) {
                for y in 0..2usize {
                    let n = w as usize * 4;
                    let a = (y * 513 + x as usize) * 4;
                    dst[a..a + n].copy_from_slice(&src[y * n..(y + 1) * n]);
                }
            }
        }
        assert_eq!(Layer::decode_checked(l.owner(), &l.encode(), &full).unwrap(), l);
        // Valid material at a formerly empty location with unchanged source
        // metadata: should fail even far outside the first occupied tile.
        full[0][(512 * 4) as usize] = 1;
        assert_eq!(l.verify_projection(&full), Err(Error::Custody));
    }
}

#[cfg(test)]
mod projection_streaming_tests {
    use super::*;
    /// A synthetic validated core book for deterministic cost/proof only,
    /// not a claimed native stroke: use actual finite owner admission for
    /// the cohort identity; populate immutable test fragments in canonical
    /// row order, validate complete custody, and make real projection bytes.
    fn fixture(w: u32, h: u32, shape: u8) -> Layer {
        let e = Extent::new(w, h).unwrap();
        let mut layer = Layer::empty(Owner::new(99, 4, e, planes::PALETTE_LAYOUT).unwrap()).unwrap();
        if shape == 0 {
            return layer;
        }
        let mut source =
            layer.fresh_supply(Stock::new([31, 17, 3, 9, 40]).unwrap(), Formulation::default(), 0.5, 0.5, 0.5).unwrap();
        let id = layer.deposit(layer.owner(), &mut source, 0, true, 100).unwrap().cohort;
        let original = layer.fragments[0];
        layer.fragments = (0..w * h)
            .filter(|&i| match shape {
                1 => i % 257 == 0,               // widely scattered, actual zero runs
                2 => i % 16 == 0,                // full canvas at fragment cap
                3 => i % w < 256 && i / w < 256, // maximally dense tiled block
                4 => i % w < 128 && i / w < 128, // four overlapping age cohorts
                _ => false,
            })
            .take(MAX_FRAGMENTS)
            .map(|cell| Fragment { cell, ..original })
            .collect();
        if shape == 4 {
            // Populate four separately authored actual source cohorts with
            // distinct depths, then reconstitute exact canonical test rows.
            for depth in [0.7, 1.1, 1.6] {
                let fund = Stock::new([11, 13, 5, 7, 64]).unwrap();
                let mut source = layer.fresh_supply(fund, Formulation::default(), depth, 0.5, 0.5).unwrap();
                layer.deposit(layer.owner(), &mut source, 0, true, fund.volume()).unwrap();
            }
            let cohort_rows = layer.cell_fragments(0).unwrap().to_vec();
            assert_eq!(cohort_rows.len(), 4);
            layer.fragments = (0..w * h)
                .filter(|&i| i % w < 128 && i / w < 128)
                .take(MAX_FRAGMENTS / 4)
                .flat_map(|cell| cohort_rows.iter().copied().map(move |f| Fragment { cell, ..f }))
                .collect();
        }
        assert_eq!(id, CohortId(1));
        layer.validate().unwrap();
        layer
    }
    fn raw(layer: &Layer) -> planes::RawPlanes {
        let e = layer.owner.extent();
        let (w, h) = e.size();
        let mut raw = planes::empty_full(e);
        for y in (0..h).step_by(transport::MAX_SIDE) {
            for x in (0..w).step_by(transport::MAX_SIDE) {
                let r = Rect::new(
                    e,
                    x,
                    y,
                    (w - x).min(transport::MAX_SIDE as u32),
                    (h - y).min(transport::MAX_SIDE as u32),
                )
                .unwrap();
                let (_, _, rw, rh) = r.xywh();
                let tile = layer.projection(r).unwrap();
                for (dst, src) in raw.iter_mut().zip(tile.planes()) {
                    for row in 0..rh as usize {
                        let from = row * rw as usize * 4;
                        let to = ((y as usize + row) * w as usize + x as usize) * 4;
                        let n = rw as usize * 4;
                        dst[to..to + n].copy_from_slice(&src[from..from + n]);
                    }
                }
            }
        }
        raw
    }
    fn check(layer: &Layer, raw: &[Vec<u8>], expected: Result<(), Error>) {
        assert_eq!(layer.reference_verify_projection(raw), expected);
        assert_eq!(layer.verify_projection(raw), expected);
    }
    #[test]
    fn sparse_raw_projection_exact_tiles_and_actual_encoded_work() {
        for (w, h, shape) in [(1024, 1024, 0), (1024, 1024, 1), (271, 259, 2), (256, 256, 3), (128, 128, 4)] {
            let l = fixture(w, h, shape);
            let e = l.owner.extent();
            let before = l.encode();
            let mut rects =
                vec![Rect::new(e, 0, 0, w.min(256), h.min(256)).unwrap(), Rect::new(e, w - 1, h - 1, 1, 1).unwrap()];
            if w > 256 && h > 256 {
                rects.push(Rect::new(e, 255, 255, (w - 255).min(256), (h - 255).min(256)).unwrap());
            }
            for r in rects {
                let reference = l.reference_projection(r).unwrap();
                let actual_occupied = reference.film().unwrap().cells().iter().filter(|c| c.height() > 0).count();
                let writer = l.sparse_projection(r).unwrap();
                let work = writer.encoded_cells();
                assert_eq!(work, actual_occupied);
                assert_eq!(writer.finish().unwrap(), reference);
                assert_eq!(l.projection(r).unwrap(), reference);
                if shape == 0 {
                    assert_eq!(work, 0);
                }
                if shape == 1 && r.pixels() > 1 {
                    assert!(work < r.pixels() / 2);
                }
                if (shape == 3 || shape == 4) && r.pixels() > 1 {
                    assert_eq!(work, r.pixels());
                }
                println!(
                    "SPARSE_RAW_PROJECTION shape={shape} roi={r:?} old_cell_slots={} old_encoded={} new_encoded={work} eliminated_dense_scratch_bytes={}",
                    r.pixels(),
                    r.pixels(),
                    r.pixels() * std::mem::size_of::<Cell>()
                );
            }
            assert_eq!(l.encode(), before);
        }
        // Actual chemistry partitions stock into both mobile and fixed.
        // Neither the retained book nor the projected bytes depend on
        // tile partition or the sparse writer's skipped canonical zeros.
        let mut l = fixture(271, 259, 1);
        l.advance(l.owner(), Environment::default(), 8 * 48).unwrap();
        assert!(l.custody().fixed[BINDER] > 0);
        let full = raw(&l);
        let before = l.encode();
        let e = l.owner.extent();
        for y in (0..259u32).step_by(64) {
            for x in (0..271u32).step_by(64) {
                let r = Rect::new(e, x, y, (271 - x).min(64), (259 - y).min(64)).unwrap();
                assert_eq!(l.projection(r).unwrap(), l.reference_projection(r).unwrap());
                assert_eq!(l.projection(r).unwrap(), planes::extract(e, r, &full).unwrap());
            }
        }
        assert_eq!(Layer::decode_checked(l.owner, &before, &full).unwrap().encode(), before);
        assert_eq!(l.encode(), before);
        // A valid rectangle of another owner cannot allocate or emit
        // a believable region outside the actual book's extent.
        let foreign = Rect::new(Extent::new(1024, 1024).unwrap(), 900, 900, 1, 1).unwrap();
        assert_eq!(l.projection(foreign), Err(Error::Plane(planes::Error::Rect)));
        assert_eq!(l.encode(), before);
    }

    #[test]
    fn streaming_projection_empty_sparse_dense_four_cohort_and_full_metadata_match() {
        for (w, h, shape) in [(65, 21, 0), (271, 259, 1), (256, 256, 3), (128, 128, 4)] {
            let layer = fixture(w, h, shape);
            let raw = raw(&layer);
            check(&layer, &raw, Ok(()));
            let canonical = layer.encode();
            let restored = Layer::decode_checked(layer.owner(), &canonical, &raw).unwrap();
            assert_eq!(restored, layer);
            assert_eq!(restored.encode(), canonical);
        }
        // Actual age advance changes exact fixed markers; the independent
        // old verifier and streaming comparison must agree after movement.
        let mut l = fixture(31, 29, 1);
        l.advance(l.owner(), Environment::default(), 8 * 48).unwrap();
        assert!(l.custody().fixed[BINDER] > 0);
        check(&l, &raw(&l), Ok(()));
    }
    #[test]
    fn streaming_projection_strict_all_physical_bytes_and_legacy_error_precedence() {
        let l = fixture(271, 259, 1);
        let o = raw(&l);
        let mut r = o.clone();
        r[0][4] = 1; // occupied valid wrong empty pixel
        check(&l, &r, Err(Error::Custody));
        r[6][(270 * 4) + 2] = 1; // reserved malformed in *next* tile
        check(&l, &r, Err(Error::Custody));
        let mut r = o.clone();
        r[0][4] = 1;
        r[6][(250 * 4) + 2] = 1; // reserved malformed later same tile
        check(&l, &r, Err(Error::Plane(planes::Error::Cell)));
        let mut r = o.clone();
        r[3][3] = 254; // bad alpha on actual occupied cell
        check(&l, &r, Err(Error::Plane(planes::Error::Cell)));
        let mut r = o.clone();
        let at = 4;
        for p in &mut r {
            p[at..at + 3].fill(255);
        }
        r[6][at + 2] = 0; // exact noncanonical total, not reserved issue
        check(&l, &r, Err(Error::Plane(planes::Error::Cell)));
        let mut r = o.clone();
        // Relocate real entire occupied cell to empty cell. Identical totals
        // and valid raw bytes do NOT admit wrong per-coordinate provenance.
        for p in &mut r {
            for i in 0..4 {
                p.swap(i, 4 + i);
            }
        }
        assert_eq!(planes::validate_full(l.owner.extent(), &r), planes::validate_full(l.owner.extent(), &o));
        check(&l, &r, Err(Error::Custody));
        let mut r = o;
        r[6].pop();
        check(&l, &r, Err(Error::Plane(planes::Error::Length)));
    }
    #[test]
    #[ignore = "release CPU benchmark; no GPU/reopen wall-time or chemistry claim"]
    fn streaming_projection_benchmark_same_complete_owner_old_and_new() {
        use std::{hint::black_box, time::Instant};
        fn quantiles(mut ns: Vec<u128>) -> (f64, f64) {
            ns.sort_unstable();
            let p = (95 * ns.len()).div_ceil(100) - 1;
            (ns[ns.len() / 2] as f64 / 1e6, ns[p] as f64 / 1e6)
        }
        for (w, h, shape, label) in [
            (256, 256, 3, "dense one cohort"),
            (128, 128, 4, "dense four cohorts"),
            (1024, 1024, 0, "full blank"),
            (1024, 1024, 1, "full scattered sparse"),
            (1024, 1024, 2, "full scattered cap"),
            (1024, 1024, 3, "full dense block"),
        ] {
            let l = fixture(w, h, shape);
            let raw = raw(&l);
            let canonical = l.encode();
            check(&l, &raw, Ok(()));
            for decode in [false, true] {
                let mut old = Vec::new();
                let mut new = Vec::new();
                for i in 0..21 {
                    let run = |prior: bool| {
                        let t = Instant::now();
                        let result = if decode {
                            let rest = Layer::decode(black_box(&canonical)).unwrap();
                            rest.check(l.owner()).unwrap();
                            if prior {
                                rest.reference_verify_projection(black_box(&raw))
                            } else {
                                rest.verify_projection(black_box(&raw))
                            }
                        } else if prior {
                            l.reference_verify_projection(black_box(&raw))
                        } else {
                            l.verify_projection(black_box(&raw))
                        };
                        let dt = t.elapsed().as_nanos();
                        assert_eq!(result, Ok(()));
                        dt
                    };
                    let (a, b) = if i % 2 == 0 {
                        (run(true), run(false))
                    } else {
                        let b = run(false);
                        (run(true), b)
                    };
                    if i >= 3 {
                        old.push(a);
                        new.push(b);
                    }
                }
                let (om, op) = quantiles(old);
                let (nm, np) = quantiles(new);
                println!(
                    "{label} {w}x{h} fragments={} full decode={decode}: old median={om:.2}ms p95={op:.2}, streaming median={nm:.2}ms p95={np:.2} (18 alternating samples)",
                    l.fragments.len()
                );
            }
        }
    }
}
