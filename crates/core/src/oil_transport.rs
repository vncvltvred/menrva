//! Bounded conservative wet-film transport, independent of ProCraft canvas and GPU.
//!
//! Integer volume quanta, four caller-owned pigment slots and one binder slot.
//! Coordinates are a local, closed ROI. Amounts, rates, viscosity and setting
//! are virtual artistic parameters, not physical units or calibrated paint.
//! No RGB-to-pigment inference, substrate chemistry, time simulation, optical
//! mixing, solvent/oxygen exchange, full fluid solver or document mutation.
//!
//! Three ordered phases of one explicit pulse: synchronous neighboring flux
//! from the pre-flux film; finite brush exchange from the resulting film and
//! PRE-exchange brush; chosen setting transfers mobile material to fixed film.
//! Brush exchange cannot deposit the material picked up on that pulse.

#[cfg(test)]
mod crowding_tests;
#[cfg(test)]
mod depth_flow_tests;

pub const PIGMENTS: usize = 4;
pub const CHANNELS: usize = PIGMENTS + 1;
pub const BINDER: usize = PIGMENTS;
pub const ONE: u16 = 1024;
pub const MAX_SIDE: usize = 256;
pub const MAX_CELLS: usize = MAX_SIDE * MAX_SIDE;
pub const CELL_CAP: u32 = 65_535;
/// An artistic reference mobile depth in virtual stock quanta per cell,
/// not a measured length or material-specific threshold.
const DEPTH_FLOW_REFERENCE: u32 = 4096;
pub const BRUSH_CAP: u32 = 16_777_216;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Extent,
    Length,
    Amount,
    Rate,
    Motion,
}

/// Exact volume inventory; the channels are stable, caller-bound material
/// identities, NOT RGB components. The last slot is binder.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stock([u32; CHANNELS]);

impl Stock {
    pub const EMPTY: Self = Self([0; CHANNELS]);

    pub fn new(units: [u32; CHANNELS]) -> Result<Self, Error> {
        let volume: u64 = units.iter().map(|&v| u64::from(v)).sum();
        if volume > u64::from(BRUSH_CAP) {
            return Err(Error::Amount);
        }
        Ok(Self(units))
    }
    pub fn units(self) -> [u32; CHANNELS] {
        self.0
    }
    pub fn volume(self) -> u32 {
        self.0.iter().sum()
    }
    pub fn pigment(self, slot: usize) -> Option<u32> {
        if slot < PIGMENTS { self.0.get(slot).copied() } else { None }
    }
    pub fn binder(self) -> u32 {
        self.0.last().copied().unwrap_or_default()
    }

    /// Take a proportional integer sample. Prefix differences exactly sum to
    /// the requested volume; channel rounding error is <1 unit on each take.
    /// A take cannot exceed or counterfeit any of the source channels.
    pub(crate) fn take(&mut self, wanted: u32) -> Self {
        let volume = self.volume();
        assert!(wanted <= volume);
        if wanted == 0 {
            return Self::EMPTY;
        }
        let mut result = [0; CHANNELS];
        let mut prefix = 0u64;
        let mut assigned = 0u64;
        for (source, taken) in self.0.iter_mut().zip(&mut result) {
            prefix += u64::from(*source);
            let next = u64::from(wanted) * prefix / u64::from(volume);
            *taken = (next - assigned) as u32;
            *source -= *taken;
            assigned = next;
        }
        debug_assert_eq!(assigned, u64::from(wanted));
        Self(result)
    }
    fn add(&mut self, other: Self) {
        for (a, b) in self.0.iter_mut().zip(other.0) {
            *a += b;
        }
        debug_assert!(self.volume() <= BRUSH_CAP);
    }
    fn subtract(&mut self, other: Self) {
        for (a, b) in self.0.iter_mut().zip(other.0) {
            *a -= b;
        }
    }
}

/// Partition a *fixed accepted integer inventory* into consecutive recipient
/// portions. The prefix is monotone and its final minus first entry is this
/// node's total stock. At a balanced binary split, floor(q*left/total) and
/// its complementary q-floor(...) are each monotone in q. Recursing both
/// cumulative endpoints therefore gives nonnegative per-channel/lot deltas
/// with an exact sum, bounded by their original quantities. Unlike subtracting
/// independently rounded flat prefix samples, no component can go backwards.
/// Work is O(number of leaves), never O(number of paint quanta).
pub(crate) fn cumulative_quota_delta(prefix: &[u32], before: u32, after: u32, out: &mut [u32]) -> Option<()> {
    if prefix.len() != out.len().checked_add(1)?
        || prefix.windows(2).any(|w| matches!(w, [a, b] if a > b))
        || before > after
        || after > prefix.last()?.checked_sub(*prefix.first()?)?
    {
        return None;
    }
    cumulative_quota_delta_valid(prefix, before, after, out)
}
fn cumulative_quota_delta_valid(prefix: &[u32], before: u32, after: u32, out: &mut [u32]) -> Option<()> {
    let total = prefix.last()?.checked_sub(*prefix.first()?)?;
    if before == after {
        out.fill(0);
        return Some(());
    }
    if out.len() == 1 {
        *out.first_mut()? = after - before;
        return Some(());
    }
    let middle = out.len() / 2;
    let weight = prefix.get(middle)?.checked_sub(*prefix.first()?)?;
    let left = |n: u32| -> u32 {
        if n == 0 || weight == 0 {
            0
        } else if n == total || weight == total {
            if n == total { weight } else { n }
        } else {
            (u64::from(n) * u64::from(weight) / u64::from(total)) as u32
        }
    };
    let (a, b) = (left(before), left(after));
    let (lo, hi) = out.split_at_mut_checked(middle)?;
    cumulative_quota_delta_valid(prefix.get(..=middle)?, a, b, lo)?;
    cumulative_quota_delta_valid(prefix.get(middle..)?, before - a, after - b, hi)
}

/// A single pre-dab proportional stock sample, split exactly across all
/// accepted recipients; no re-sampling the shrinking remainder per cell.
pub(crate) struct StockPortions {
    prefix: [u32; CHANNELS + 1],
    used: u32,
}
impl StockPortions {
    pub(crate) fn new(stock: Stock) -> Self {
        let mut prefix = [0; CHANNELS + 1];
        let mut total = 0;
        for (p, q) in prefix.iter_mut().skip(1).zip(stock.units()) {
            total += q;
            *p = total;
        }
        Self { prefix, used: 0 }
    }
    pub(crate) fn remaining(&self) -> u32 {
        self.prefix.last().copied().unwrap_or_default() - self.used
    }
    pub(crate) fn take(&mut self, wanted: u32) -> Option<Stock> {
        if wanted > self.remaining() {
            return None;
        }
        let next = self.used + wanted;
        let mut units = [0; CHANNELS];
        cumulative_quota_delta(&self.prefix, self.used, next, &mut units)?;
        self.used = next;
        Some(Stock(units))
    }
}

/// All accepted cardinal faces of one ORIGINAL stationary donor share one
/// proportional channel sample. Re-sampling the shrinking remainder per
/// face repeats the same quantization residual, e.g. four one-unit offers
/// from an 8+8 donor can all take binder instead of the accepted 2+2.
pub(crate) fn split_face_stock(mut original: Stock, faces: [u32; 4]) -> Option<(Stock, [Stock; 4])> {
    let total = faces.into_iter().try_fold(0u32, u32::checked_add)?;
    if total > original.volume() {
        return None;
    }
    let mut sample = StockPortions::new(original.take(total));
    let mut split = [Stock::EMPTY; 4];
    for (part, q) in split.iter_mut().zip(faces) {
        *part = sample.take(q)?;
    }
    if sample.remaining() != 0 {
        return None;
    }
    Some((original, split))
}

/// A pulse-local periodic sequence of an ORIGINAL per-cell distribution.
/// Unlike a shrinking brush sample, each pickup has a DIFFERENT donor. The
/// whole period is that donor's exact vector; any cyclic subrange no longer
/// than one period cannot exceed any of its components. Identical donors
/// share only the numerical phase, never stock or capacity.
///
/// Choose each binary split's integer offset so the FIRST requested prefix
/// equals the original canonical flat prefix sample. This is always possible:
/// the canonical assigned left and right counts each differ from their
/// proportional counts by <1, so left differs from its local proportional
/// share of the assigned group by <1 as well. A floor with an offset in
/// [0, group weight) realizes that exact first split. Afterwards both
/// floor(q*left/whole+offset/whole) and q-minus-it are nondecreasing.
/// The period therefore stays monotone, exact and capacity-limited, preserving
/// the old one-shot allocation without repeatedly selecting its residual.
pub(crate) struct CyclicQuota<const N: usize> {
    prefix: [u32; N],
    offset: [u32; N],
    total: u32,
    phase: u32,
}
impl<const N: usize> CyclicQuota<N> {
    fn at(&self, n: usize) -> Option<u32> {
        if n == 0 { Some(0) } else { self.prefix.get(n - 1).copied() }
    }
    fn new(weights: [u32; N], first: u32) -> Option<Self> {
        let mut prefix = [0u32; N];
        let mut total = 0u32;
        for (p, n) in prefix.iter_mut().zip(weights) {
            total = total.checked_add(n)?;
            *p = total;
        }
        // The source is one local cell, not a whole brush or unbounded lot.
        if total == 0 || total > CELL_CAP || first > total {
            return None;
        }
        let mut quota = Self { prefix, offset: [0; N], total, phase: 0 };
        quota.tune(0, N, first)?;
        Some(quota)
    }
    fn tune(&mut self, lo: usize, hi: usize, first: u32) -> Option<()> {
        if hi - lo <= 1 {
            return Some(());
        }
        let mid = (lo + hi) / 2;
        let (start, center, end) = (self.at(lo)?, self.at(mid)?, self.at(hi)?);
        let whole = end - start;
        let left = center - start;
        if whole != 0 {
            let floor = |p: u32| u64::from(first) * u64::from(p) / u64::from(self.total);
            let q = floor(end) - floor(start);
            let l = floor(center) - floor(start);
            let product = q * u64::from(left);
            let offset = (l * u64::from(whole)).saturating_sub(product);
            if offset >= u64::from(whole) || (product + offset) / u64::from(whole) != l {
                return None;
            }
            *self.offset.get_mut(mid)? = offset as u32;
        }
        self.tune(lo, mid, first)?;
        self.tune(mid, hi, first)
    }
    fn delta(&self, lo: usize, hi: usize, before: u32, after: u32, out: &mut [u32; N]) -> Option<()> {
        if before == after {
            out.get_mut(lo..hi)?.fill(0);
            return Some(());
        }
        if hi - lo == 1 {
            *out.get_mut(lo)? = after - before;
            return Some(());
        }
        let mid = (lo + hi) / 2;
        let whole = self.at(hi)? - self.at(lo)?;
        let left = self.at(mid)? - self.at(lo)?;
        let offset = *self.offset.get(mid)?;
        if whole == 0 {
            return None;
        }
        let q = |n: u32| ((u64::from(n) * u64::from(left) + u64::from(offset)) / u64::from(whole)) as u32;
        let (a, b) = (q(before), q(after));
        self.delta(lo, mid, a, b, out)?;
        self.delta(mid, hi, before - a, after - b, out)
    }
    fn take(&mut self, wanted: u32) -> Option<[u32; N]> {
        if wanted > self.total {
            return None;
        }
        let end = self.phase + wanted; // at most 2*CELL_CAP
        let mut out = [0u32; N];
        self.delta(0, N, self.phase, end.min(self.total), &mut out)?;
        if end > self.total {
            let mut rest = [0u32; N];
            self.delta(0, N, 0, end - self.total, &mut rest)?;
            for (a, b) in out.iter_mut().zip(rest) {
                *a += b;
            }
        }
        self.phase = end % self.total;
        Some(out)
    }
}

/// Keys describe the exact immutable local distribution (and, for a cohort's
/// channels, its age identity). No map iteration affects allocation; only
/// canonical pulse visitation advances an entry's phase. These maps live
/// for one bounded dab, not in the project, undo, or following brush pulse.
pub(crate) fn pickup_partition<K: Eq + std::hash::Hash, const N: usize>(
    periods: &mut std::collections::HashMap<K, CyclicQuota<N>>,
    key: K,
    weights: [u32; N],
    wanted: u32,
) -> Option<[u32; N]> {
    use std::collections::hash_map::Entry;
    if wanted == 0 {
        return Some([0; N]);
    }
    let p = match periods.entry(key) {
        Entry::Occupied(e) => e.into_mut(),
        Entry::Vacant(e) => e.insert(CyclicQuota::new(weights, wanted)?),
    };
    p.take(wanted)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    mobile: Stock,
    fixed: Stock,
}
impl Cell {
    pub fn new(mobile: Stock, fixed: Stock) -> Result<Self, Error> {
        if mobile.volume() + fixed.volume() > CELL_CAP {
            return Err(Error::Amount);
        }
        Ok(Self { mobile, fixed })
    }
    pub fn mobile(self) -> Stock {
        self.mobile
    }
    pub fn fixed(self) -> Stock {
        self.fixed
    }
    pub fn height(self) -> u32 {
        self.mobile.volume() + self.fixed.volume()
    }
    pub fn space(self) -> u32 {
        CELL_CAP - self.height()
    }
}

/// Finite brush load. A source can be filled/returned by exact debit outside a
/// dab, so a native host need not mint pigment on movement. The brush does
/// not cure from a cell's setting operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BrushLoad {
    capacity: u32,
    stock: Stock,
}
impl BrushLoad {
    pub fn new(capacity: u32, stock: Stock) -> Result<Self, Error> {
        if capacity == 0 || capacity > BRUSH_CAP || stock.volume() > capacity {
            return Err(Error::Amount);
        }
        Ok(Self { capacity, stock })
    }
    pub fn empty(capacity: u32) -> Result<Self, Error> {
        Self::new(capacity, Stock::EMPTY)
    }
    pub fn capacity(self) -> u32 {
        self.capacity
    }
    pub fn stock(self) -> Stock {
        self.stock
    }
    pub fn space(self) -> u32 {
        self.capacity - self.stock.volume()
    }
    pub fn fill_from(&mut self, source: &mut Stock, wanted: u32) -> u32 {
        let q = wanted.min(source.volume()).min(self.space());
        self.stock.add(source.take(q));
        q
    }
    pub fn return_to(&mut self, source: &mut Stock, wanted: u32) -> u32 {
        let q = wanted.min(self.stock.volume()).min(BRUSH_CAP - source.volume());
        source.add(self.stock.take(q));
        q
    }
}

/// All controls have exact fixed-point range 0..=ONE. No implicit time or
/// speed calibration. High viscosity and low mobility reduce offered motion
/// and pickup. Setting is an explicit fraction per caller-owned pulse,
/// independent of a future oxygen/network reaction model.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rates {
    pub mobility: u16,
    pub viscosity: u16,
    /// Optional composition-dependent mobility of existing local mobile stock.
    /// Zero preserves the previous transport and pickup; not measured PVC.
    pub pigment_crowding: u16,
    /// Opt-in mobile-film depth response for leveling and pressure squeeze.
    /// Zero preserves the original flow. Directional drag and pickup are independent.
    pub film_depth_flow: u16,
    /// Chronological-only signed, virtual surface-tracer gradient flow.
    /// Zero is the original response; positive chooses higher tracer.
    pub volatile_gradient_drag: i16,
    pub drag: u16,
    pub leveling: u16,
    /// Optional outward flow from actual continuous-contact pressure differences.
    /// Zero preserves the original pulse; a nonzero value requires a pressure plane.
    pub pressure_squeeze: u16,
    /// Optional local virtual flow-yield gate (0 = exact original transport).
    /// This affects only cardinal face transport, not pickup, deposit or setting.
    pub yield_threshold: u16,
    pub pickup: u16,
    pub deposit: u16,
    pub setting: u16,
}
impl Default for Rates {
    fn default() -> Self {
        Self {
            mobility: ONE,
            viscosity: 0,
            pigment_crowding: 0,
            film_depth_flow: 0,
            volatile_gradient_drag: 0,
            drag: 0,
            leveling: 0,
            pressure_squeeze: 0,
            yield_threshold: 0,
            pickup: 0,
            deposit: 0,
            setting: 0,
        }
    }
}
impl Rates {
    pub(crate) fn valid(self) -> bool {
        [
            self.mobility,
            self.viscosity,
            self.pigment_crowding,
            self.film_depth_flow,
            self.drag,
            self.leveling,
            self.pressure_squeeze,
            self.yield_threshold,
            self.pickup,
            self.deposit,
            self.setting,
        ]
        .iter()
        .all(|&v| v <= ONE)
            && self.volatile_gradient_drag.unsigned_abs() <= ONE
    }
    pub(crate) fn flow_enabled(self) -> bool {
        self.drag != 0 || self.leveling != 0 || self.pressure_squeeze != 0 || self.volatile_gradient_drag != 0
    }
    /// Explicit pressure is a separate, admitted normalized field. An alpha
    /// value alone is not a pressure measurement. Every positive pressure
    /// entry must have actual effective contact and writable ownership.
    pub(crate) fn valid_pressure(self, contact: Contact<'_>, pressure: Option<&[u16]>) -> bool {
        if self.pressure_squeeze == 0 {
            return pressure.is_none();
        }
        pressure.is_some_and(|p| {
            p.len() == contact.touch.len()
                && p.len() == contact.writable.len()
                && p.iter()
                    .zip(contact.touch)
                    .zip(contact.writable)
                    .all(|((&q, &touch), &writable)| q <= ONE && (q == 0 || (touch != 0 && writable)))
        })
    }
    /// Common responsive mobile-stock budget, used by both actual oil
    /// paths. The caller supplies original eligible stock: all mobile in
    /// legacy oil, chemistry-limited mobile in chronological oil.
    pub(crate) fn wet_response(self, volume: u32) -> u32 {
        scaled(scaled(volume, self.mobility), ONE - self.viscosity)
    }

    /// Donor-local virtual suspension resistance. The actual mobile binder
    /// share b/v supplies the dilute-to-crowded contrast; fixed material,
    /// RGB, fresh brush charge, and the chemical age offer do not enter it.
    /// The bounded quadratic is an original artistic surrogate, not a
    /// measured constitutive law or a calibrated pigment volume fraction.
    #[inline]
    pub(crate) fn crowding_gate(self, mobile: u32, binder: u32) -> u16 {
        debug_assert!(binder <= mobile && mobile <= CELL_CAP);
        if self.pigment_crowding == 0 || mobile == 0 || mobile == binder {
            return ONE;
        }
        let v2 = u64::from(mobile).pow(2);
        let b2 = u64::from(binder).pow(2);
        let s = u64::from(self.pigment_crowding);
        (((u64::from(ONE) - s) * v2 + s * b2) / v2) as u16
    }

    // Keep the original global response and integer ordering. The donor's
    // one gate attenuates that response before any specific mechanism spends
    // the existing stock budget; never apply the same gate again to a face.
    #[inline]
    pub(crate) fn wet_response_with_crowding(self, amount: u32, gate: u16) -> u32 {
        let base = self.wet_response(amount);
        if gate == ONE { base } else { scaled(base, gate) }
    }

    pub(crate) fn film_depth_enabled(self) -> bool {
        self.film_depth_flow != 0 && (self.leveling != 0 || self.pressure_squeeze != 0)
    }

    /// Virtual pressure/leveling mobility response inspired by thickness
    /// dependence of thin-film lubrication, not a capillary PDE or actual
    /// measured thickness. The original eligible cap already scales with
    /// mobile amount; a bounded quadratic gives additional thin-depth
    /// resistance. Only actual original mobile stock counts, not fixed
    /// relief, a brush charge, or age-eligible volume.
    #[inline]
    pub(crate) fn film_depth_gate(self, mobile: u32) -> u16 {
        if !self.film_depth_enabled() || mobile >= DEPTH_FLOW_REFERENCE {
            return ONE;
        }
        let reference = u64::from(DEPTH_FLOW_REFERENCE).pow(2);
        let depth = u64::from(mobile).pow(2);
        let strength = u64::from(self.film_depth_flow);
        (((u64::from(ONE) - strength) * reference + strength * depth) / reference) as u16
    }

    #[inline]
    pub(crate) fn depth_response(amount: u32, gate: u16) -> u32 {
        if gate == ONE { amount } else { scaled(amount, gate) }
    }

    /// Shared local drive gate for both ordinary and chronological transport.
    /// The old already bounded directed+leveling offer is never increased.
    /// The Q10 drive surrogate sums admitted touch × signed face tangent × drag
    /// and the original face height difference / CELL_CAP × leveling. This
    /// is a virtual threshold response, not a stress measurement, Bingham
    /// constitutive solver, calibrated pressure or change to chemical age.
    /// Donor/receiver limits and exact stock apportionment still apply after it.
    #[inline]
    pub(crate) fn flow_offer(self, offered: u32, slope: u32, touch: u16, direction: u16) -> u32 {
        self.flow_offer_with_squeeze_drive(offered, slope, touch, direction, 0)
    }

    /// Separate pressure-driven offer, not more opacity or another stock
    /// budget. A positive face drop tends outward even on level film and
    /// a stationary dab. This is a virtual finite-volume surrogate, not
    /// an SI pressure, force, viscosity or thin-film PDE solver.
    #[inline]
    pub(crate) fn face_offer(
        self,
        offered: u32,
        squeeze_cap: u32,
        slope: u32,
        touch: u16,
        direction: u16,
        pressure_drop: u16,
    ) -> u32 {
        self.face_offer_with_extra_drive(offered, squeeze_cap, slope, touch, direction, pressure_drop, 0)
    }

    // The chronological adapter can supply an independent bounded gradient
    // drive alongside the extra offer. Keep the original yield equation and
    // pressure arithmetic exactly when that source is disabled or absent.
    #[inline]
    pub(crate) fn face_offer_with_extra_drive(
        self,
        offered: u32,
        squeeze_cap: u32,
        slope: u32,
        touch: u16,
        direction: u16,
        pressure_drop: u16,
        extra_drive: u16,
    ) -> u32 {
        if self.pressure_squeeze == 0 || pressure_drop == 0 {
            return if extra_drive == 0 {
                self.flow_offer(offered, slope, touch, direction)
            } else {
                self.flow_offer_with_squeeze_drive(offered, slope, touch, direction, u32::from(extra_drive))
            };
        }
        let drive = u32::from(self.pressure_squeeze) * u32::from(pressure_drop);
        // The caller may attenuate this pressure-specific offer by original
        // mobile-film depth; pressure drive and the shared total donor cap
        // stay independent. This changes mobility, not pressure/threshold.
        let squeezed = (u64::from(squeeze_cap) * u64::from(drive) / (4 * u64::from(ONE).pow(2))) as u32;
        self.flow_offer_with_squeeze_drive(
            offered + squeezed,
            slope,
            touch,
            direction,
            drive / u32::from(ONE) + u32::from(extra_drive),
        )
    }
    #[inline]
    fn flow_offer_with_squeeze_drive(
        self,
        offered: u32,
        slope: u32,
        touch: u16,
        direction: u16,
        squeeze_drive: u32,
    ) -> u32 {
        // Exact compatibility at zero, with no extra products or division.
        if self.yield_threshold == 0 || offered == 0 {
            return offered;
        }
        let drag_drive = scaled(scaled(u32::from(self.drag), touch), direction);
        let slope_q = ((u64::from(slope.min(CELL_CAP)) * u64::from(ONE)) / u64::from(CELL_CAP)) as u32;
        let level_drive = scaled(slope_q, self.leveling);
        let drive = (drag_drive + level_drive + squeeze_drive).min(u32::from(ONE));
        let excess = drive.saturating_sub(u32::from(self.yield_threshold));
        if excess == 0 {
            return 0;
        }
        (u64::from(offered) * u64::from(excess) / u64::from(drive)) as u32
    }
}

/// One normalized signed tangent: abs(x)+abs(y) <= ONE. A native larger move
/// must be subdivided into actual accepted contact pulses, not silently clamped.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Motion {
    pub x: i16,
    pub y: i16,
}
impl Motion {
    fn valid(self) -> bool {
        u32::from(self.x.unsigned_abs()) + u32::from(self.y.unsigned_abs()) <= u32::from(ONE)
    }
    fn in_direction(self, d: usize) -> u16 {
        match d {
            0 => (-i32::from(self.y)).max(0) as u16, // north
            1 => i32::from(self.x).max(0) as u16,    // east
            2 => i32::from(self.y).max(0) as u16,    // south
            _ => (-i32::from(self.x)).max(0) as u16, // west
        }
    }
}

/// One measured ROI, in row-major order. 'writable' is the actual owner guard
/// (selection/layer/ROI/hole). A forbidden cell cannot donate, receive, be
/// picked up, receive brush paint, or set. A zero-touch writable cell may be
/// a flux receiver, but no brush exchange occurs there.
#[derive(Clone, Copy)]
pub struct Contact<'a> {
    pub writable: &'a [bool],
    pub touch: &'a [u16],
    pub motion: Motion,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub moved: u64,
    pub flux_edges: u32,
    pub picked: u64,
    pub deposited: u64,
    pub fixed: u64,
}
/// Storage owned by one accepted native stroke, never by a document or
/// the renderer. Flux and exchange are disjoint ordered phases, so their
/// four words per cell can share one allocation. Reset logical contents
/// before each phase; only storage capacity, never paint or quota phase,
/// is reused between actual dabs.
#[derive(Default)]
pub(crate) struct PulseScratch {
    words: Vec<[u32; 4]>,
    donors: Vec<Stock>,
    pickup_periods: std::collections::HashMap<[u32; CHANNELS], CyclicQuota<CHANNELS>>,
}
impl PulseScratch {
    fn clear_for<T>(storage: &mut Vec<T>, n: usize) {
        debug_assert!(n <= MAX_CELLS);
        storage.clear();
        if storage.capacity() < n {
            // Grow geometrically only to the existing local ROI bound.
            // Do not eagerly allocate the maximum for a small brush.
            let request = storage.capacity().saturating_mul(2).max(n).min(MAX_CELLS);
            storage.reserve_exact(request);
        }
    }
    fn reset_words(&mut self, n: usize) {
        Self::clear_for(&mut self.words, n);
        self.words.resize(n, [0; 4]);
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Film {
    width: usize,
    height: usize,
    cells: Vec<Cell>,
}
impl Film {
    fn extent(width: usize, height: usize) -> Result<usize, Error> {
        if width == 0 || height == 0 || width > MAX_SIDE || height > MAX_SIDE {
            return Err(Error::Extent);
        }
        width.checked_mul(height).filter(|&n| n <= MAX_CELLS).ok_or(Error::Extent)
    }
    pub fn empty(width: usize, height: usize) -> Result<Self, Error> {
        let n = Self::extent(width, height)?;
        Ok(Self { width, height, cells: vec![Cell::default(); n] })
    }
    pub fn from_cells(width: usize, height: usize, cells: Vec<Cell>) -> Result<Self, Error> {
        if Self::extent(width, height)? != cells.len() {
            return Err(Error::Length);
        }
        Ok(Self { width, height, cells })
    }
    pub fn size(&self) -> (usize, usize) {
        (self.width, self.height)
    }
    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }
    pub fn cell(&self, x: usize, y: usize) -> Option<Cell> {
        if x < self.width && y < self.height { self.cells.get(y * self.width + x).copied() } else { None }
    }
    /// Channel-wise exact film + brush sums. No floating tolerance is needed.
    pub fn totals(&self, brush: &BrushLoad) -> [u64; CHANNELS] {
        let mut result = brush.stock.0.map(u64::from);
        for cell in &self.cells {
            for ((sum, m), d) in result.iter_mut().zip(cell.mobile.0).zip(cell.fixed.0) {
                *sum += u64::from(m) + u64::from(d);
            }
        }
        result
    }

    /// No-op on validation error. Callers wanting native atomic publication
    /// stage an owned Film and BrushLoad, then bind their revision to the
    /// actual layer and history transaction; this kernel owns no canvas.
    pub fn step(&mut self, brush: &mut BrushLoad, contact: Contact<'_>, rates: Rates) -> Result<Report, Error> {
        self.step_with_scratch(brush, contact, rates, &mut PulseScratch::default())
    }
    /// Same validated pulse, with storage owned by the caller's bounded
    /// stroke. Validation precedes all material and scratch mutations.
    pub(crate) fn step_with_scratch(
        &mut self,
        brush: &mut BrushLoad,
        contact: Contact<'_>,
        rates: Rates,
        scratch: &mut PulseScratch,
    ) -> Result<Report, Error> {
        self.step_with_pressure(brush, contact, None, rates, scratch)
    }
    pub(crate) fn step_with_pressure(
        &mut self,
        brush: &mut BrushLoad,
        contact: Contact<'_>,
        pressure: Option<&[u16]>,
        rates: Rates,
        scratch: &mut PulseScratch,
    ) -> Result<Report, Error> {
        let n = self.cells.len();
        if contact.writable.len() != n || contact.touch.len() != n {
            return Err(Error::Length);
        }
        if !rates.valid()
            || rates.volatile_gradient_drag != 0 // This owner has no actual chronological tracer.
            || contact.touch.iter().any(|&v| v > ONE)
            || !rates.valid_pressure(contact, pressure)
        {
            return Err(Error::Rate);
        }
        if !contact.motion.valid() {
            return Err(Error::Motion);
        }
        let mut report = Report::default();
        self.advect(contact, pressure, rates, &mut report, scratch)?;
        self.exchange(brush, contact, rates, &mut report, scratch)?;
        if rates.setting > 0 {
            for (cell, &allowed) in self.cells.iter_mut().zip(contact.writable) {
                if !allowed {
                    continue;
                }
                let v = cell.mobile.volume();
                // Round up a nonzero setting dose so a final tiny remainder
                // can finish. This is a quantized virtual phase transition,
                // NOT evaporation, oxidation or a real drying clock.
                let q = (u64::from(v) * u64::from(rates.setting)).div_ceil(u64::from(ONE)) as u32;
                cell.fixed.add(cell.mobile.take(q));
                report.fixed += u64::from(q);
            }
        }
        Ok(report)
    }

    /// North/east/south/west; no wrap, no edge drain, no diagonal jump.
    fn neighbor(&self, i: usize, d: usize) -> Option<usize> {
        let x = i % self.width;
        let y = i / self.width;
        match d {
            0 if y > 0 => Some(i - self.width),
            1 if x + 1 < self.width => Some(i + 1),
            2 if y + 1 < self.height => Some(i + self.width),
            3 if x > 0 => Some(i - 1),
            _ => None,
        }
    }
    fn advect(
        &mut self,
        c: Contact<'_>,
        pressure: Option<&[u16]>,
        r: Rates,
        report: &mut Report,
        scratch: &mut PulseScratch,
    ) -> Result<(), Error> {
        if r.mobility == 0 || r.viscosity == ONE || !r.flow_enabled() {
            return Ok(());
        }
        let n = self.cells.len();
        scratch.reset_words(n);
        let flux = &mut scratch.words;
        // Donor and destination amounts are all ORIGINAL for this phase.
        // Movement-directed drag and downhill leveling are separate offers.
        for (i, request) in flux.iter_mut().enumerate() {
            if !*c.writable.get(i).ok_or(Error::Length)? {
                continue;
            }
            let source = *self.cells.get(i).ok_or(Error::Length)?;
            let wet = source.mobile.volume();
            let crowd = r.crowding_gate(wet, source.mobile.binder());
            let cap = r.wet_response_with_crowding(wet, crowd);
            if cap == 0 {
                continue;
            }
            let depth = r.film_depth_gate(wet);
            let squeeze_cap = Rates::depth_response(cap, depth);
            let touch = *c.touch.get(i).ok_or(Error::Length)?;
            let drag = scaled(scaled(cap, r.drag), touch);
            let mut wanted = [0u32; 4];
            for (d, w) in wanted.iter_mut().enumerate() {
                let Some(j) = self.neighbor(i, d) else { continue };
                if !*c.writable.get(j).ok_or(Error::Length)? {
                    continue;
                }
                let dest = *self.cells.get(j).ok_or(Error::Length)?;
                let slope = source.height().saturating_sub(dest.height());
                // Bounded local leveling: at most a quarter of the chosen
                // height difference per face, and never move fixed film.
                let level =
                    Rates::depth_response(scaled(r.wet_response_with_crowding(slope, crowd), r.leveling) / 4, depth);
                let direction = c.motion.in_direction(d);
                let directed = scaled(drag, direction);
                let drop = match pressure {
                    Some(p) => p.get(i).ok_or(Error::Length)?.saturating_sub(*p.get(j).ok_or(Error::Length)?),
                    None => 0,
                };
                *w = r.face_offer(directed + level, squeeze_cap, slope, touch, direction, drop).min(dest.space());
            }
            // Drag, leveling and squeeze all spend one responsive original
            // mobile-stock budget; no control can bypass mobility/viscosity.
            *request = allocate_faces(wanted, cap);
        }
        // Several sources may converge. Each recipient's ORIGINAL free space
        // is apportioned across its incoming face offers. This cannot borrow
        // room from another outgoing edge in the same phase.
        for i in 0..n {
            if !*c.writable.get(i).ok_or(Error::Length)? {
                continue;
            }
            let mut incoming = [0u32; 4];
            for (d, q) in incoming.iter_mut().enumerate() {
                if let Some(j) = self.neighbor(i, d) {
                    *q = *flux.get(j).and_then(|row| row.get((d + 2) % 4)).ok_or(Error::Length)?;
                }
            }
            let accepted = allocate_faces(incoming, self.cells.get(i).ok_or(Error::Length)?.space());
            for (d, &q) in accepted.iter().enumerate() {
                if let Some(j) = self.neighbor(i, d) {
                    *flux.get_mut(j).and_then(|row| row.get_mut((d + 2) % 4)).ok_or(Error::Length)? = q;
                }
            }
        }
        // Keep the original donor composition separate from incoming amounts.
        // A receiver never sends the just-arrived material farther this pulse.
        // Capture EVERY original mobile donor before the first mutation;
        // incoming material never becomes part of the same-phase snapshot.
        PulseScratch::clear_for(&mut scratch.donors, n);
        scratch.donors.extend(self.cells.iter().map(|cell| cell.mobile));
        for (i, (donor, &faces)) in scratch.donors.iter().copied().zip(flux.iter()).enumerate() {
            if faces == [0; 4] {
                continue;
            }
            let (_, portions) = split_face_stock(donor, faces).ok_or(Error::Amount)?;
            for (d, (q, portion)) in faces.into_iter().zip(portions).enumerate() {
                if q == 0 {
                    continue;
                }
                let j = self.neighbor(i, d).ok_or(Error::Extent)?;
                let [src, dst] = self.cells.get_disjoint_mut([i, j]).map_err(|_| Error::Length)?;
                src.mobile.subtract(portion);
                dst.mobile.add(portion);
                report.moved += u64::from(q);
                report.flux_edges += 1;
            }
        }
        Ok(())
    }

    fn exchange(
        &mut self,
        brush: &mut BrushLoad,
        c: Contact<'_>,
        r: Rates,
        report: &mut Report,
        scratch: &mut PulseScratch,
    ) -> Result<(), Error> {
        if r.pickup == 0 && r.deposit == 0 {
            return Ok(());
        }
        let n = self.cells.len();
        // Advection is finished. Reuse its zeroed four words per cell as
        // the four original, disjoint contiguous row-major exchange arrays.
        scratch.reset_words(n);
        let (wants, rest) =
            scratch.words.as_mut_slice().as_flattened_mut().split_at_mut_checked(n).ok_or(Error::Length)?;
        let (weights, rest) = rest.split_at_mut_checked(n).ok_or(Error::Length)?;
        let (pickups, deposits) = rest.split_at_mut_checked(n).ok_or(Error::Length)?;
        let mut max_touch = 0u16;
        for ((((cell, &allowed), &touch), want), weight) in
            self.cells.iter().zip(c.writable).zip(c.touch).zip(wants.iter_mut()).zip(weights.iter_mut())
        {
            if !allowed || touch == 0 {
                continue;
            }
            if r.pickup != 0 {
                let wet = cell.mobile.volume();
                let crowd = r.crowding_gate(wet, cell.mobile.binder());
                *want = scaled(scaled(r.wet_response_with_crowding(wet, crowd), r.pickup), touch);
            }
            if cell.space() > 0 {
                *weight = u32::from(touch);
                max_touch = max_touch.max(touch);
            }
        }
        let total: u64 = wants.iter().map(|&q| u64::from(q)).sum();
        allocate(wants, total.min(u64::from(brush.space())), pickups);
        // Original brush paint only; pickup and deposit cannot increase one
        // another's budget within one exchange. Deposition is driven by the
        // explicitly supplied brush load, not synthesized from target opacity.
        let volume = scaled(scaled(brush.stock.volume(), r.deposit), max_touch);
        // Deposit weights are not capacity offers; distribute volume by
        // normalized footprint weight, then use ORIGINAL cell headroom.
        distribute(weights, u64::from(volume), deposits);
        // Capacity clipping is still local (unused offers stay on the
        // brush). Determine the EXACT accepted total before any pickup,
        // sample composition once, then share that sample cumulatively.
        // Repeated take(1) on a shrinking 50/50 stock otherwise drains
        // binder first and leaves a falsely pigment-rich returned brush.
        for (d, cell) in deposits.iter_mut().zip(&self.cells) {
            *d = (*d).min(cell.space());
        }
        let accepted = deposits.iter().copied().sum::<u32>();
        let mut old_brush = brush.stock;
        let mut sample = StockPortions::new(old_brush.take(accepted));
        let mut got = Stock::EMPTY;
        // Keep table allocation only. A numerical quota phase belongs to
        // this one pulse, never to a later dab with an identical donor.
        scratch.pickup_periods.clear();
        for ((cell, &q), &d) in self.cells.iter_mut().zip(pickups.iter()).zip(deposits.iter()) {
            // Eligibility and room were measured after flux, before this
            // cell's pickup; no new room is borrowed from that pickup.
            let source = cell.mobile.units();
            let carried = Stock(pickup_partition(&mut scratch.pickup_periods, source, source, q).ok_or(Error::Amount)?);
            let placed = sample.take(d).ok_or(Error::Amount)?;
            cell.mobile.subtract(carried);
            got.add(carried);
            cell.mobile.add(placed);
            report.picked += u64::from(q);
            report.deposited += u64::from(d);
        }
        scratch.pickup_periods.clear();
        debug_assert_eq!(sample.remaining(), 0);
        old_brush.add(got);
        brush.stock = old_brush;
        debug_assert!(brush.stock.volume() <= brush.capacity);
        Ok(())
    }
}

fn scaled(value: u32, rate: u16) -> u32 {
    (u64::from(value) * u64::from(rate) / u64::from(ONE)) as u32
}

/// Deterministic proportional assignment with an exact sum and integer
/// prefix carry. Linear work, no heap sort or unbounded remainder search.
/// If budget<=sum(weights), every share is <= its own weight.
fn distribute(weights: &[u32], budget: u64, out: &mut [u32]) {
    debug_assert_eq!(weights.len(), out.len());
    let total: u64 = weights.iter().map(|&v| u64::from(v)).sum();
    if total == 0 || budget == 0 {
        out.fill(0);
        return;
    }
    let mut prefix = 0u64;
    let mut assigned = 0u64;
    for (&offer, accepted) in weights.iter().zip(out.iter_mut()) {
        prefix += u64::from(offer);
        // Wide products rule out overflow at the largest admitted ROI/brush.
        let next = (u128::from(budget) * u128::from(prefix) / u128::from(total)) as u64;
        *accepted = (next - assigned) as u32;
        assigned = next;
    }
    debug_assert_eq!(assigned, budget);
}
fn allocate(weights: &[u32], budget: u64, out: &mut [u32]) {
    debug_assert!(budget <= weights.iter().map(|&v| u64::from(v)).sum());
    distribute(weights, budget, out);
    debug_assert!(out.iter().zip(weights).all(|(a, b)| a <= b));
}

/// Shared exact cardinal-face apportionment. The donor's responsive
/// inventory and each recipient's original free volume are separate
/// upper bounds; neither path can spend an arrival/outgoing room here.
pub(crate) fn allocate_faces(offers: [u32; 4], budget: u32) -> [u32; 4] {
    let total = offers.iter().map(|&n| u64::from(n)).sum();
    let mut accepted = [0; 4];
    allocate(&offers, u64::from(budget).min(total), &mut accepted);
    accepted
}

#[cfg(test)]
mod deposit_tests;
#[cfg(test)]
mod face_quota_tests;
#[cfg(test)]
mod pickup_tests;
#[cfg(test)]
mod scratch_tests;

#[cfg(test)]
mod tests {
    use super::*;
    fn s(a: u32, b: u32, binder: u32) -> Stock {
        Stock::new([a, b, 0, 0, binder]).unwrap()
    }
    fn wet(stock: Stock) -> Cell {
        Cell::new(stock, Stock::EMPTY).unwrap()
    }
    fn fixed(stock: Stock) -> Cell {
        Cell::new(Stock::EMPTY, stock).unwrap()
    }
    fn film(w: usize, h: usize, cells: Vec<Cell>) -> Film {
        Film::from_cells(w, h, cells).unwrap()
    }
    fn pulse(f: &mut Film, b: &mut BrushLoad, touch: &[u16], allowed: &[bool], motion: Motion, r: Rates) -> Report {
        let before = f.totals(b);
        let old = f.cells.clone();
        let report = f.step(b, Contact { writable: allowed, touch, motion }, r).unwrap();
        assert_eq!(f.totals(b), before);
        assert!(f.cells.iter().all(|cell| cell.height() <= CELL_CAP));
        assert!(b.stock().volume() <= b.capacity());
        for ((after, before), allow) in f.cells.iter().zip(&old).zip(allowed) {
            if !allow {
                assert_eq!(after, before);
            }
            for (next, prior) in after.fixed.0.into_iter().zip(before.fixed.0) {
                assert!(next >= prior);
            }
        }
        report
    }

    #[test]
    fn clipped_brush_return_retains_every_unaccepted_channel() {
        let charge = Stock::new([2, 4, 6, 8, 10]).unwrap();
        let mut brush = BrushLoad::new(30, charge).unwrap();
        let mut palette = Stock::new([BRUSH_CAP - 15, 0, 0, 0, 0]).unwrap();
        // Exactly half of each constituent fits. A repeated return cannot
        // silently discard the other half when the palette is full.
        assert_eq!(brush.return_to(&mut palette, u32::MAX), 15);
        assert_eq!(palette.units(), [BRUSH_CAP - 14, 2, 3, 4, 5]);
        assert_eq!(brush.stock().units(), [1, 2, 3, 4, 5]);
        let full = (palette, brush);
        assert_eq!(brush.return_to(&mut palette, u32::MAX), 0);
        assert_eq!((palette, brush), full);

        let mut reserve = Stock::EMPTY;
        assert_eq!(brush.return_to(&mut reserve, u32::MAX), 15);
        assert_eq!(brush.stock(), Stock::EMPTY);
        assert_eq!(reserve.units(), [1, 2, 3, 4, 5]);
        assert_eq!(brush.fill_from(&mut reserve, u32::MAX), 15);
        assert_eq!(reserve, Stock::EMPTY);
        assert_eq!((palette, brush), full);
    }

    #[test]
    fn finite_volume_split_every_quantum_and_channel() {
        let original = Stock::new([37, 13, 97, 1, 42]).unwrap();
        for q in 0..=original.volume() {
            let mut left = original;
            let portion = left.take(q);
            assert_eq!(portion.volume(), q);
            for ((a, b), c) in left.0.into_iter().zip(portion.0).zip(original.0) {
                assert_eq!(a + b, c);
            }
        }
        let weights = [11, 0, 17, 5, 7];
        for budget in 0..=40 {
            let mut got = [0; 5];
            allocate(&weights, budget, &mut got);
            assert_eq!(got.iter().map(|&n| u64::from(n)).sum::<u64>(), budget);
            assert!(got.iter().zip(weights).all(|(&a, b)| a <= b));
        }
    }

    #[test]
    fn drag_one_face_per_pulse_closed_edge_and_reverse() {
        let paint = s(65, 0, 35);
        let mut f = film(3, 1, vec![wet(paint), Cell::default(), Cell::default()]);
        let mut b = BrushLoad::empty(100).unwrap();
        let r = Rates { drag: ONE, ..Rates::default() };
        let p = Motion { x: ONE as i16, y: 0 };
        let all = [true; 3];
        let touch = [ONE; 3];
        let a = pulse(&mut f, &mut b, &touch, &all, p, r);
        assert_eq!((a.moved, a.flux_edges), (100, 1));
        assert_eq!(f.cells, [Cell::default(), wet(paint), Cell::default()]);
        pulse(&mut f, &mut b, &touch, &all, p, r);
        assert_eq!(f.cells, [Cell::default(), Cell::default(), wet(paint)]);
        assert_eq!(pulse(&mut f, &mut b, &touch, &all, p, r).moved, 0);
        pulse(&mut f, &mut b, &touch, &all, Motion { x: -(ONE as i16), y: 0 }, r);
        assert_eq!(f.cells, [Cell::default(), wet(paint), Cell::default()]);
    }

    #[test]
    fn diagonal_is_two_cardinal_fluxes_no_corner_cut_or_mask_bypass() {
        let mut cells = vec![Cell::default(); 9];
        cells[4] = wet(s(60, 20, 20));
        let mut f = film(3, 3, cells);
        let mut b = BrushLoad::empty(20).unwrap();
        let mut allowed = [true; 9];
        allowed[5] = false;
        let motion = Motion { x: 512, y: 512 };
        let r = Rates { drag: ONE, ..Rates::default() };
        let a = pulse(&mut f, &mut b, &[ONE; 9], &allowed, motion, r);
        assert_eq!((a.moved, a.flux_edges), (50, 1));
        assert_eq!(f.cells[4].height(), 50);
        assert_eq!(f.cells[7].height(), 50);
        assert_eq!(f.cells[5], Cell::default());
        assert_eq!(f.cells[8], Cell::default());
    }

    #[test]
    fn convergent_faces_respect_original_headroom_and_fixed_height() {
        let mut cells = vec![Cell::default(); 5];
        cells[0] = wet(s(CELL_CAP, 0, 0));
        cells[1] = fixed(s(0, 0, CELL_CAP - 7));
        cells[2] = wet(s(0, CELL_CAP, 0));
        let mut f = film(5, 1, cells);
        let mut b = BrushLoad::empty(100).unwrap();
        let r = Rates { leveling: ONE, ..Rates::default() };
        // Side cells 3 and 4 excluded, so only the two face donors compete.
        let a = pulse(&mut f, &mut b, &[0; 5], &[true, true, true, false, false], Motion::default(), r);
        // Initial donors 65,535 vs fixed height 65,528 => slope 7 => 1 each.
        assert_eq!(a.moved, 2);
        assert_eq!(f.cells[1].height(), CELL_CAP - 5);
        assert_eq!(f.cells[1].fixed().binder(), CELL_CAP - 7);
        // A separate genuinely contested reservoir: add a directed offer
        // from each of two distinct neighbors into seven free slots.
        let mut cells = vec![Cell::default(); 9];
        cells[1] = wet(s(CELL_CAP, 0, 0));
        cells[3] = wet(s(0, CELL_CAP, 0));
        cells[4] = fixed(s(0, 0, CELL_CAP - 7));
        let mut f = film(3, 3, cells);
        let mut allow = [false; 9];
        allow[1] = true;
        allow[3] = true;
        allow[4] = true;
        let a = pulse(
            &mut f,
            &mut b,
            &[ONE; 9],
            &allow,
            Motion { x: 512, y: 512 },
            Rates { drag: ONE, ..Rates::default() },
        );
        assert_eq!(a.moved, 7);
        assert_eq!(a.flux_edges, 2);
        assert_eq!(f.cells[4].height(), CELL_CAP);
        assert_eq!(f.cells[4].mobile().volume(), 7);
        assert_eq!(f.cells[4].fixed().binder(), CELL_CAP - 7);
        assert!(f.cells[4].mobile().0[0] > 0 && f.cells[4].mobile().0[1] > 0);
    }

    #[test]
    fn no_same_pulse_room_borrow_when_full_neighbor_moves_out() {
        let a = s(CELL_CAP, 0, 0);
        let bpaint = s(0, CELL_CAP, 0);
        let mut f = film(3, 1, vec![wet(a), wet(bpaint), Cell::default()]);
        let mut b = BrushLoad::empty(10).unwrap();
        let r = Rates { drag: ONE, ..Rates::default() };
        let motion = Motion { x: ONE as i16, y: 0 };
        let p = pulse(&mut f, &mut b, &[ONE; 3], &[true; 3], motion, r);
        assert_eq!(p.moved, u64::from(CELL_CAP));
        assert_eq!(f.cells, [wet(a), Cell::default(), wet(bpaint)]);
    }

    #[test]
    fn viscosity_mobility_and_leveling_are_real_distinct_responses() {
        let mut delta = Vec::new();
        for (mob, visc) in [(ONE, 0), (ONE, 512), (512, 512), (0, 0), (ONE, ONE)] {
            let mut f = film(2, 1, vec![wet(s(100, 0, 0)), Cell::default()]);
            let mut b = BrushLoad::empty(10).unwrap();
            let a = pulse(
                &mut f,
                &mut b,
                &[ONE; 2],
                &[true; 2],
                Motion { x: ONE as i16, y: 0 },
                Rates { mobility: mob, viscosity: visc, drag: ONE, ..Rates::default() },
            );
            delta.push(a.moved);
        }
        assert_eq!(delta, [100, 50, 25, 0, 0]);
        let mut f = film(2, 1, vec![wet(s(100, 0, 0)), Cell::default()]);
        let mut b = BrushLoad::empty(20).unwrap();
        let r = Rates { leveling: ONE, ..Rates::default() };
        assert_eq!(pulse(&mut f, &mut b, &[0; 2], &[true; 2], Motion::default(), r).moved, 25);
        assert_eq!(f.cells[0].height(), 75);
        assert_eq!(f.cells[1].height(), 25);
        let equal = wet(s(50, 0, 0));
        let mut f = film(2, 1, vec![equal, equal]);
        assert_eq!(pulse(&mut f, &mut b, &[0; 2], &[true; 2], Motion::default(), r).moved, 0);
    }

    #[test]
    fn finite_source_fill_return_brush_carries_exact_wet_pigment_and_binder() {
        let mut palette = s(30, 0, 70);
        let mut b = BrushLoad::empty(40).unwrap();
        assert_eq!(b.fill_from(&mut palette, 90), 40);
        assert_eq!((b.stock(), palette), (s(12, 0, 28), s(18, 0, 42)));
        assert_eq!(b.fill_from(&mut palette, 3), 0);
        assert_eq!(b.return_to(&mut palette, 99), 40);
        assert_eq!(palette, s(30, 0, 70));
        let mut f = film(2, 1, vec![wet(s(30, 0, 70)), Cell::default()]);
        let r = Rates { pickup: ONE, deposit: ONE, ..Rates::default() };
        let a = pulse(&mut f, &mut b, &[ONE, 0], &[true; 2], Motion::default(), r);
        assert_eq!((a.picked, a.deposited), (40, 0));
        assert_eq!(b.stock(), s(12, 0, 28));
        assert_eq!(f.cells[0].mobile(), s(18, 0, 42));
        // A second independent brush contact deposits the exact carried
        // composition, not the owner's current color or a new brush refill.
        let a = pulse(&mut f, &mut b, &[0, ONE], &[true; 2], Motion::default(), r);
        assert_eq!((a.picked, a.deposited), (0, 40));
        assert_eq!(f.cells[1].mobile(), s(12, 0, 28));
        assert_eq!(b.stock(), Stock::EMPTY);
    }

    #[test]
    fn simultaneous_exchange_preserves_old_load_and_no_borrowed_capacity() {
        let mut f = film(1, 1, vec![wet(s(50, 0, 0))]);
        let mut b = BrushLoad::new(100, s(0, 30, 20)).unwrap();
        let r = Rates { pickup: ONE, deposit: ONE, ..Rates::default() };
        let p = pulse(&mut f, &mut b, &[ONE], &[true], Motion::default(), r);
        assert_eq!((p.picked, p.deposited), (50, 50));
        assert_eq!(b.stock(), s(50, 0, 0));
        assert_eq!(f.cells[0].mobile(), s(0, 30, 20));
        let mut f = film(1, 1, vec![wet(s(CELL_CAP, 0, 0))]);
        let mut b = BrushLoad::new(10, s(0, 10, 0)).unwrap();
        assert_eq!(pulse(&mut f, &mut b, &[ONE], &[true], Motion::default(), r), Report::default());
        // A full cell can donate to an empty brush but cannot borrow room
        // from that same pickup to receive earlier brush stock.
        let mut b = BrushLoad::new(20, s(0, 10, 0)).unwrap();
        let p = pulse(&mut f, &mut b, &[ONE], &[true], Motion::default(), r);
        assert_eq!((p.picked, p.deposited), (10, 0));
        assert_eq!(b.stock(), s(10, 10, 0));
        assert_eq!(f.cells[0].height(), CELL_CAP - 10);
    }

    #[test]
    fn actual_setting_refuses_dry_drag_and_pickup_but_new_wet_is_separate() {
        let original = s(101, 15, 77);
        let mut f = film(2, 1, vec![wet(original), Cell::default()]);
        let mut b = BrushLoad::empty(300).unwrap();
        let c =
            pulse(&mut f, &mut b, &[0; 2], &[true; 2], Motion::default(), Rates { setting: ONE, ..Rates::default() });
        assert_eq!(c.fixed, u64::from(original.volume()));
        assert_eq!(f.cells[0], fixed(original));
        let p = pulse(
            &mut f,
            &mut b,
            &[ONE; 2],
            &[true; 2],
            Motion { x: ONE as i16, y: 0 },
            Rates { pickup: ONE, drag: ONE, leveling: ONE, ..Rates::default() },
        );
        assert_eq!(p, Report::default());
        assert_eq!(f.cells, [fixed(original), Cell::default()]);
        let mut palette = s(0, 40, 20);
        assert_eq!(b.fill_from(&mut palette, 60), 60);
        let p =
            pulse(&mut f, &mut b, &[ONE, 0], &[true; 2], Motion::default(), Rates { deposit: ONE, ..Rates::default() });
        assert_eq!(p.deposited, 60);
        assert_eq!(f.cells[0].fixed(), original);
        assert_eq!(f.cells[0].mobile(), s(0, 40, 20));
    }

    #[test]
    fn setting_partial_and_clipped_cells_unchanged() {
        let original = wet(s(8, 1, 0));
        let mut f = film(2, 1, vec![original, original]);
        let mut b = BrushLoad::empty(10).unwrap();
        let a = pulse(
            &mut f,
            &mut b,
            &[ONE; 2],
            &[true, false],
            Motion::default(),
            Rates { setting: 512, ..Rates::default() },
        );
        assert_eq!(a.fixed, 5);
        assert_eq!(f.cells[0].mobile().volume(), 4);
        assert_eq!(f.cells[0].fixed().volume(), 5);
        assert_eq!(f.cells[1], original);
        for _ in 0..4 {
            pulse(&mut f, &mut b, &[0; 2], &[true, false], Motion::default(), Rates { setting: 1, ..Rates::default() });
        }
        assert_eq!(f.cells[0], fixed(s(8, 1, 0)));
        assert_eq!(f.cells[1], original);
    }

    #[test]
    fn invalid_extent_amount_mask_and_motion_refuse_without_change() {
        assert_eq!(Film::empty(0, 1), Err(Error::Extent));
        assert_eq!(Film::empty(MAX_SIDE + 1, 1), Err(Error::Extent));
        assert_eq!(Film::from_cells(1, 1, vec![]), Err(Error::Length));
        assert_eq!(Stock::new([u32::MAX, 0, 0, 0, 1]), Err(Error::Amount));
        assert_eq!(Cell::new(s(CELL_CAP, 0, 0), s(1, 0, 0)), Err(Error::Amount));
        assert_eq!(BrushLoad::new(10, s(11, 0, 0)), Err(Error::Amount));
        let original = film(1, 1, vec![wet(s(30, 0, 70))]);
        let brush = BrushLoad::new(100, s(0, 10, 10)).unwrap();
        let mut f = original.clone();
        let mut b = brush;
        assert_eq!(
            f.step(&mut b, Contact { writable: &[], touch: &[ONE], motion: Motion::default() }, Rates::default()),
            Err(Error::Length)
        );
        assert_eq!(
            f.step(
                &mut b,
                Contact { writable: &[true], touch: &[ONE + 1], motion: Motion::default() },
                Rates::default()
            ),
            Err(Error::Rate)
        );
        assert_eq!(
            f.step(
                &mut b,
                Contact { writable: &[true], touch: &[ONE], motion: Motion { x: i16::MIN, y: 0 } },
                Rates::default()
            ),
            Err(Error::Motion)
        );
        assert_eq!(
            f.step(
                &mut b,
                Contact { writable: &[true], touch: &[ONE], motion: Motion::default() },
                Rates { viscosity: ONE + 1, ..Rates::default() }
            ),
            Err(Error::Rate)
        );
        assert_eq!(f, original);
        assert_eq!(b, brush);
    }

    #[test]
    fn virtual_yield_face_gate_exact_arithmetic_defaults_and_two_forces() {
        let r = Rates { drag: ONE, leveling: ONE, ..Rates::default() };
        let initial = film(2, 1, vec![wet(s(16_384, 0, 0)), Cell::default()]);
        let mut brush = BrushLoad::empty(100_000).unwrap();
        let touch = [ONE / 4, 0];
        let motion = Motion { x: ONE as i16, y: 0 };
        let run = |rates: Rates| {
            let mut f = initial.clone();
            let mut b = brush;
            let report = pulse(&mut f, &mut b, &touch, &[true; 2], motion, rates);
            assert_eq!(b, brush);
            (f, report.moved)
        };
        // One east face, slope=16384 (normalized height gradient=256).
        // Directed offer=4096 and leveling offer=4096, drives=256 each.
        assert_eq!(r.flow_offer(8192, 16_384, ONE / 4, ONE), 8192);
        let (old, n) = run(r);
        assert_eq!(n, 8192);
        let (gated, n) = run(Rates { yield_threshold: 384, ..r });
        assert_eq!(n, 2048);
        assert_eq!(gated.cell(1, 0).unwrap().mobile().volume(), 2048);
        assert_ne!(old, gated);
        assert_eq!(run(Rates { yield_threshold: 512, ..r }), (initial.clone(), 0));
        assert_eq!(run(Rates { yield_threshold: ONE, ..r }), (initial.clone(), 0));
        assert_eq!(run(Rates { leveling: 0, yield_threshold: 384, ..r }), (initial.clone(), 0));
        assert_eq!(run(Rates { drag: 0, yield_threshold: 384, ..r }), (initial.clone(), 0));
        // A low individual drag force crosses its own threshold only if sufficient.
        assert_eq!(run(Rates { leveling: 0, yield_threshold: ONE / 8, ..r }).1, 2048);
        assert_eq!(run(Rates { leveling: 0, yield_threshold: ONE / 4, ..r }), (initial.clone(), 0));
        let mut f = initial.clone();
        let before = brush;
        assert_eq!(
            f.step(
                &mut brush,
                Contact { writable: &[true; 2], touch: &touch, motion },
                Rates { yield_threshold: ONE + 1, ..r }
            ),
            Err(Error::Rate)
        );
        assert_eq!(f, initial);
        assert_eq!(brush, before);
    }

    #[test]
    fn virtual_yield_offer_is_monotone_in_threshold_without_extra_stock() {
        for slope in [0, 1, 63, 64, 8192, CELL_CAP / 2, CELL_CAP] {
            for touch in [0, 1, ONE / 4, ONE] {
                for direction in [0, ONE / 2, ONE] {
                    let base = Rates { drag: ONE, leveling: ONE, ..Rates::default() };
                    let offered = 32_768;
                    let mut previous = base.flow_offer(offered, slope, touch, direction);
                    assert_eq!(previous, offered);
                    for threshold in 1..=ONE {
                        let next =
                            Rates { yield_threshold: threshold, ..base }.flow_offer(offered, slope, touch, direction);
                        assert!(next <= previous && next <= offered);
                        previous = next;
                    }
                    assert_eq!(previous, 0);
                }
            }
        }
    }

    #[test]
    fn yield_stops_flow_not_exchange_or_fixed_custody_and_respects_original_room() {
        let moving = Cell::new(s(1200, 800, 200), s(0, 500, 500)).unwrap();
        let initial = film(3, 1, vec![moving, fixed(s(CELL_CAP - 2000, 0, 0)), Cell::default()]);
        let brush = BrushLoad::new(10000, s(900, 100, 200)).unwrap();
        let r = Rates { drag: ONE, leveling: 0, pickup: ONE / 2, deposit: ONE / 2, ..Rates::default() };
        let touch = [ONE, 0, ONE];
        let allowed = [true, true, false];
        let motion = Motion { x: ONE as i16, y: 0 };
        let mut blocked = initial.clone();
        let mut b = brush;
        let mut no_flow = initial.clone();
        let mut b2 = brush;
        let got = pulse(&mut blocked, &mut b, &touch, &allowed, motion, Rates { yield_threshold: ONE, ..r });
        let expected = pulse(&mut no_flow, &mut b2, &touch, &allowed, motion, Rates { drag: 0, ..r });
        assert_eq!((blocked, b, got), (no_flow, b2, expected));
        assert_eq!(got.moved, 0);
        assert!(got.picked > 0 && got.deposited > 0);
        let mut f = initial.clone();
        let mut b = brush;
        let moved = pulse(
            &mut f,
            &mut b,
            &touch,
            &allowed,
            motion,
            Rates { yield_threshold: ONE / 2, pickup: 0, deposit: 0, ..r },
        );
        assert_eq!(moved.moved, 1100);
        assert_eq!(f.cell(0, 0).unwrap().fixed(), moving.fixed());
        assert_eq!(f.cell(1, 0).unwrap().fixed(), initial.cell(1, 0).unwrap().fixed());
        assert_eq!(f.cell(2, 0), initial.cell(2, 0));
    }

    #[test]
    fn deterministic_random_pressure_flow_caps_and_all_five_custody_channels() {
        fn random(x: &mut u64) -> u32 {
            *x = x.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            (*x >> 32) as u32
        }
        let mut seed = 0xb5e1900feeb1u64;
        let mut cells = Vec::new();
        for _ in 0..256 {
            let stock = Stock::new(std::array::from_fn(|_| random(&mut seed) % 500)).unwrap();
            let fixed = Stock::new(std::array::from_fn(|_| random(&mut seed) % 300)).unwrap();
            cells.push(Cell::new(stock, fixed).unwrap());
        }
        let mut f = film(16, 16, cells);
        let mut b = BrushLoad::new(5000, Stock::new([300, 400, 500, 600, 700]).unwrap()).unwrap();
        let conserved = f.totals(&b);
        let mut f2 = f.clone();
        let mut b2 = b;
        let mut effects = [0u64; 4];
        for _ in 0..250 {
            let touch: Vec<u16> = (0..256).map(|_| (random(&mut seed) % 1025) as u16).collect();
            let allow: Vec<bool> = (0..256).map(|_| !random(&mut seed).is_multiple_of(6)).collect();
            let x = (random(&mut seed) % 2049) as i16 - 1024;
            let rem = 1024 - x.unsigned_abs();
            let y = (random(&mut seed) % (u32::from(rem) * 2 + 1)) as i16 - rem as i16;
            let mut rate = || (random(&mut seed) % 1025) as u16;
            let r = Rates {
                mobility: rate(),
                viscosity: rate(),
                pigment_crowding: 0,
                film_depth_flow: 0,
                volatile_gradient_drag: 0,
                drag: rate(),
                leveling: rate(),
                pressure_squeeze: 0,
                yield_threshold: 0,
                pickup: rate(),
                deposit: rate(),
                setting: rate() / 40,
            };
            let p = pulse(&mut f, &mut b, &touch, &allow, Motion { x, y }, r);
            let q = f2.step(&mut b2, Contact { writable: &allow, touch: &touch, motion: Motion { x, y } }, r).unwrap();
            assert_eq!(p, q);
            assert_eq!(f, f2);
            assert_eq!(b, b2);
            assert_eq!(f.totals(&b), conserved);
            for (a, v) in effects.iter_mut().zip([p.moved, p.picked, p.deposited, p.fixed]) {
                *a += v;
            }
        }
        assert!(effects.iter().all(|&x| x > 0));
    }
}
