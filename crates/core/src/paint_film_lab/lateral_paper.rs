//! Detached finite surface-water and lateral pore-water experiment.
//! All quantities are virtual integer quanta. The passive label marks a
//! subset of the liquid, not a pigment, dye chemistry or optical colour.
pub const Q: u32 = 1024;
pub const MAX_SIDE: usize = 31;
pub const MIN_STUDY_SIDE: usize = 9;
pub const MAX_SURFACE: u32 = 4096;
pub const MAX_BASE: u32 = 128;
pub const MAX_FACE_RATE: u32 = 256;
pub const MAX_BATCH: u32 = 32;
pub const MAX_PULSES: u32 = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Extent,
    CellCount,
    Stock,
    Rates,
    Setup,
    Time,
    WetThreshold,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Water {
    pub volume: u32,
    /// Labelled volume is a strict subset of the carrier, not added stock.
    pub labelled: u32,
}
impl Water {
    fn valid(self, cap: u32) -> bool {
        self.labelled <= self.volume && self.volume <= cap
    }
    fn aliquot(self, amount: u32) -> Self {
        debug_assert!(amount <= self.volume);
        let labelled = (self.labelled * amount).checked_div(self.volume).unwrap_or(0);
        Self { volume: amount, labelled }
    }
    fn add(&mut self, other: Self) {
        self.volume += other.volume;
        self.labelled += other.labelled;
    }
    fn remove(&mut self, other: Self) {
        self.volume -= other.volume;
        self.labelled -= other.labelled;
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    pub capacity: u32,
    pub pore: Water,
    pub surface: Water,
}
impl Cell {
    fn valid(self) -> bool {
        self.capacity <= Q && self.pore.valid(self.capacity) && self.surface.valid(MAX_SURFACE)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rates {
    /// Absolute maximum local admission from the old surface pool per pulse.
    pub absorption: u32,
    /// Q10 dimensionless conductance in the two lattice directions.
    pub horizontal: u32,
    pub vertical: u32,
}
impl Rates {
    fn valid(self) -> bool {
        self.absorption <= Q
            && self.horizontal <= MAX_FACE_RATE
            && self.vertical <= MAX_FACE_RATE
            && self.horizontal + self.vertical <= MAX_FACE_RATE
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Transfer {
    pub absorbed: u64,
    pub labelled_absorbed: u64,
    /// Sum of admitted water volumes across faces, counted once per face.
    pub lateral: u64,
    pub labelled_lateral: u64,
}
impl Transfer {
    fn add(&mut self, other: Self) {
        self.absorbed += other.absorbed;
        self.labelled_absorbed += other.labelled_absorbed;
        self.lateral += other.lateral;
        self.labelled_lateral += other.labelled_lateral;
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub capacity: u64,
    pub pore: u64,
    pub surface: u64,
    pub labelled_pore: u64,
    pub labelled_surface: u64,
    pub wet_cells: usize,
    /// Inclusive min-x/min-y/max-x/max-y of displayed wet cells.
    pub wet_bounds: Option<[usize; 4]>,
    /// Exact sums of labelled pore water times doubled-coordinate distance²
    /// from the geometric grid centre. Divide by four times labelled_pore
    /// to obtain the mean square displacement in virtual cell².
    pub labelled_moment_x4: [u64; 2],
}
impl Stats {
    pub fn water(self) -> u64 {
        self.pore + self.surface
    }
    pub fn labelled(self) -> u64 {
        self.labelled_pore + self.labelled_surface
    }
    pub fn mean_square_displacement(self) -> Option<[f64; 2]> {
        (self.labelled_pore != 0).then(|| self.labelled_moment_x4.map(|m| m as f64 / (4. * self.labelled_pore as f64)))
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grid {
    width: usize,
    height: usize,
    cells: Vec<Cell>,
}
/// One reusable bounded work area per admitted batch, no per-cell or
/// per-pulse allocation. Each face request reads only the old field.
struct Scratch {
    next: Vec<Cell>,
    absorption: Vec<Water>,
    outgoing: Vec<[u32; 4]>,
}
impl Scratch {
    fn new(g: &Grid) -> Self {
        Self {
            next: g.cells.clone(),
            absorption: vec![Water::default(); g.cells.len()],
            outgoing: vec![[0; 4]; g.cells.len()],
        }
    }
}
impl Grid {
    pub fn new(width: usize, height: usize, cells: Vec<Cell>) -> Result<Self, Error> {
        if !(1..=MAX_SIDE).contains(&width) || !(1..=MAX_SIDE).contains(&height) {
            return Err(Error::Extent);
        }
        if cells.len() != width * height {
            return Err(Error::CellCount);
        }
        if cells.iter().any(|c| !c.valid()) {
            return Err(Error::Stock);
        }
        Ok(Self { width, height, cells })
    }
    pub fn extent(&self) -> (usize, usize) {
        (self.width, self.height)
    }
    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }
    fn neighbor(&self, i: usize, direction: usize) -> Option<usize> {
        let x = i % self.width;
        let y = i / self.width;
        match direction {
            0 if y > 0 => Some(i - self.width),               // north
            1 if x + 1 < self.width => Some(i + 1),           // east
            2 if y + 1 < self.height => Some(i + self.width), // south
            3 if x > 0 => Some(i - 1),                        // west
            _ => None,
        }
    }
    /// No-flow exterior and impermeable capacity-zero cells. Wetness is a
    /// display threshold on old/current pore occupancy, never a flow gate.
    pub fn wet(cell: Cell, threshold: u32) -> bool {
        threshold <= Q
            && cell.valid()
            && cell.capacity != 0
            && cell.pore.volume != 0
            && cell.pore.volume * Q >= cell.capacity * threshold
    }
    pub fn stats(&self, threshold: u32) -> Result<Stats, Error> {
        if threshold > Q {
            return Err(Error::WetThreshold);
        }
        let mut s = Stats::default();
        for (i, c) in self.cells.iter().copied().enumerate() {
            let x = i % self.width;
            let y = i / self.width;
            s.capacity += u64::from(c.capacity);
            s.pore += u64::from(c.pore.volume);
            s.surface += u64::from(c.surface.volume);
            s.labelled_pore += u64::from(c.pore.labelled);
            s.labelled_surface += u64::from(c.surface.labelled);
            for (moment, d) in s
                .labelled_moment_x4
                .iter_mut()
                .zip([2 * x as i64 - (self.width - 1) as i64, 2 * y as i64 - (self.height - 1) as i64])
            {
                *moment += u64::from(c.pore.labelled) * (d * d) as u64;
            }
            if Self::wet(c, threshold) {
                s.wet_cells += 1;
                s.wet_bounds = Some(
                    s.wet_bounds.map_or([x, y, x, y], |[x0, y0, x1, y1]| [x.min(x0), y.min(y0), x.max(x1), y.max(y1)]),
                );
            }
        }
        Ok(s)
    }
    /// Validated batch, no hidden clock. Invalid settings leave the entire
    /// field untouched. Study below supplies a separate bounded timeline.
    pub fn advance(&mut self, rates: Rates, count: u32) -> Result<Transfer, Error> {
        if !rates.valid() {
            return Err(Error::Rates);
        }
        if !(1..=MAX_BATCH).contains(&count) {
            return Err(Error::Time);
        }
        self.advance_valid(rates, count)
    }
    fn advance_valid(&mut self, rates: Rates, count: u32) -> Result<Transfer, Error> {
        let mut scratch = Scratch::new(self);
        let mut sum = Transfer::default();
        for _ in 0..count {
            sum.add(self.pulse(rates, &mut scratch)?);
        }
        Ok(sum)
    }
    fn pulse(&mut self, rates: Rates, scratch: &mut Scratch) -> Result<Transfer, Error> {
        if self.cells.len() != scratch.next.len()
            || self.cells.len() != scratch.absorption.len()
            || self.cells.len() != scratch.outgoing.len()
        {
            return Err(Error::CellCount);
        }
        let mut transfer = Transfer::default();
        scratch.next.copy_from_slice(&self.cells);
        scratch.outgoing.fill([0; 4]);
        // Reserve old pore headroom locally for the old surface admission.
        // This water and its label are not available to any lateral offer
        // until the subsequent pulse.
        for ((c, absorption), next) in self.cells.iter().copied().zip(&mut scratch.absorption).zip(&mut scratch.next) {
            let a = c.surface.aliquot(c.surface.volume.min(rates.absorption).min(c.capacity - c.pore.volume));
            *absorption = a;
            next.surface.remove(a);
            next.pore.add(a);
            transfer.absorbed += u64::from(a.volume);
            transfer.labelled_absorbed += u64::from(a.labelled);
        }
        // Each undirected face visited once. Its sign follows only the
        // old normalized pore-occupancy difference, not incoming transfers.
        for (i, &a) in self.cells.iter().enumerate() {
            for (direction, rate) in [(1, rates.horizontal), (2, rates.vertical)] {
                if let Some(j) = self.neighbor(i, direction) {
                    let b = *self.cells.get(j).ok_or(Error::CellCount)?;
                    if a.capacity == 0 || b.capacity == 0 {
                        continue;
                    }
                    let left = a.pore.volume * b.capacity;
                    let right = b.pore.volume * a.capacity;
                    if left > right {
                        let absorption = scratch.absorption.get(j).ok_or(Error::CellCount)?.volume;
                        let slot = scratch
                            .outgoing
                            .get_mut(i)
                            .and_then(|faces| faces.get_mut(direction))
                            .ok_or(Error::CellCount)?;
                        *slot = offer(a, b, left - right, rate, absorption);
                    } else if right > left {
                        let absorption = scratch.absorption.get(i).ok_or(Error::CellCount)?.volume;
                        let slot = scratch
                            .outgoing
                            .get_mut(j)
                            .and_then(|faces| faces.get_mut((direction + 2) % 4))
                            .ok_or(Error::CellCount)?;
                        *slot = offer(b, a, right - left, rate, absorption);
                    }
                }
            }
        }
        // Prefix apportion the label from each OLD donor across its admitted
        // faces in fixed N/E/S/W order. Total label sent is floor(T*out/W);
        // the unlabelled amount is ceil((W-T)*out/W) and fits old unlabelled
        // stock. Independent round-down on each face would violate that
        // bound when multiple tiny faces draw from highly labelled liquid.
        for (i, (cell, amounts)) in self.cells.iter().zip(&scratch.outgoing).enumerate() {
            let old = cell.pore;
            let mut prefix = 0;
            let mut label_prefix = 0;
            for (direction, &amount) in amounts.iter().enumerate() {
                if amount == 0 {
                    continue;
                }
                prefix += amount;
                let next_label = old.aliquot(prefix).labelled;
                let parcel = Water { volume: amount, labelled: next_label - label_prefix };
                label_prefix = next_label;
                let j = self.neighbor(i, direction).ok_or(Error::Extent)?;
                scratch.next.get_mut(i).ok_or(Error::CellCount)?.pore.remove(parcel);
                scratch.next.get_mut(j).ok_or(Error::CellCount)?.pore.add(parcel);
                transfer.lateral += u64::from(amount);
                transfer.labelled_lateral += u64::from(parcel.labelled);
            }
        }
        debug_assert!(scratch.next.iter().all(|c| c.valid()));
        std::mem::swap(&mut self.cells, &mut scratch.next);
        Ok(transfer)
    }
}

/// q = floor(rate/Q * min(Ca,Cb) * (Wa/Ca - Wb/Cb)), limited by
/// the receiving face's share of OLD unreserved pore headroom. The
/// normalized difference cross-product is exact in admitted integer bounds.
/// Each face is at most rate/Q times old donor stock and receiver room;
/// the sum of rates incident to one cell <= 512 (Q/2).
fn offer(a: Cell, b: Cell, diff: u32, rate: u32, receiver_absorption: u32) -> u32 {
    let raw = diff * rate / (Q * a.capacity.max(b.capacity));
    let room = b.capacity - b.pore.volume - receiver_absorption;
    raw.min(room * rate / Q)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pattern {
    #[default]
    Uniform,
    Stripes,
    Mottled,
    GappedBarrier,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Axis {
    #[default]
    Horizontal,
    Vertical,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Setup {
    pub side: usize,
    pub capacity: u32,
    /// Fraction of capacity that may be lost in the virtual pattern.
    pub variation: u32,
    pub pattern: Pattern,
    pub prewet: u32,
    pub source: u32,
    pub absorption: u32,
    /// Isotropic per-face rate, also the mean of oriented rates.
    pub base: u32,
    pub anisotropy: u32,
    pub axis: Axis,
}
impl Default for Setup {
    fn default() -> Self {
        Self {
            side: 21,
            capacity: 512,
            variation: 640,
            pattern: Pattern::Uniform,
            prewet: 128,
            source: 4096,
            absorption: 256,
            base: 128,
            anisotropy: 768,
            axis: Axis::Horizontal,
        }
    }
}
impl Setup {
    fn valid(self) -> bool {
        (MIN_STUDY_SIDE..=MAX_SIDE).contains(&self.side)
            && self.side % 2 == 1
            && (1..=Q).contains(&self.capacity)
            && self.variation <= Q
            && self.prewet <= Q
            && self.source <= MAX_SURFACE
            && self.absorption <= Q
            && self.base <= MAX_BASE
            && self.anisotropy <= Q
    }
    pub fn rates(self) -> Result<[Rates; 2], Error> {
        if !self.valid() {
            return Err(Error::Setup);
        }
        let bias = self.base * self.anisotropy / Q;
        let iso = Rates { absorption: self.absorption, horizontal: self.base, vertical: self.base };
        let [horizontal, vertical] = match self.axis {
            Axis::Horizontal => [self.base + bias, self.base - bias],
            Axis::Vertical => [self.base - bias, self.base + bias],
        };
        Ok([Rates { absorption: self.absorption, horizontal, vertical }, iso])
    }
    pub fn seed(self) -> Result<Grid, Error> {
        if !self.valid() {
            return Err(Error::Setup);
        }
        let mid = self.side / 2;
        let mut cells = Vec::with_capacity(self.side * self.side);
        for y in 0..self.side {
            for x in 0..self.side {
                let level = match self.pattern {
                    Pattern::Uniform | Pattern::GappedBarrier => 0,
                    Pattern::Stripes => {
                        if x % 2 == 0 {
                            0
                        } else {
                            Q
                        }
                    }
                    Pattern::Mottled => ((x * 197 + y * 137 + x * y * 31 + (x ^ y) * 53) % (Q as usize + 1)) as u32,
                };
                let barrier = self.pattern == Pattern::GappedBarrier && x == mid + 2 && y.abs_diff(mid) != 2;
                let capacity =
                    if barrier { 0 } else { (self.capacity - self.capacity * self.variation * level / (Q * Q)).max(1) };
                let (volume, labelled) = if x == mid && y == mid { (self.source, self.source) } else { (0, 0) };
                cells.push(Cell {
                    capacity,
                    pore: Water { volume: capacity * self.prewet / Q, labelled: 0 },
                    surface: Water { volume, labelled },
                });
            }
        }
        Grid::new(self.side, self.side, cells)
    }
}

/// Two independently evolving copies of exactly the same seed. The
/// control replaces directional bias alone, preserving incident rate sum,
/// local absorption, starting inventories, geometry and pore capacities.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Comparison {
    setup: Setup,
    seed: Grid,
    fields: [Grid; 2],
    totals: [Transfer; 2],
    pulses: u32,
}
impl Comparison {
    pub fn new(setup: Setup) -> Result<Self, Error> {
        let seed = setup.seed()?;
        Ok(Self { setup, fields: [seed.clone(), seed.clone()], seed, totals: [Transfer::default(); 2], pulses: 0 })
    }
    pub fn replay(setup: Setup, target: u32) -> Result<Self, Error> {
        if target > MAX_PULSES {
            return Err(Error::Time);
        }
        let mut c = Self::new(setup)?;
        while c.pulses < target {
            c.advance((target - c.pulses).min(MAX_BATCH))?;
        }
        Ok(c)
    }
    pub fn advance(&mut self, n: u32) -> Result<(), Error> {
        let next = self
            .pulses
            .checked_add(n)
            .filter(|&p| (1..=MAX_BATCH).contains(&n) && p <= MAX_PULSES)
            .ok_or(Error::Time)?;
        let rates = self.setup.rates()?;
        for ((total, field), rate) in self.totals.iter_mut().zip(&mut self.fields).zip(rates) {
            total.add(field.advance_valid(rate, n)?);
        }
        self.pulses = next;
        Ok(())
    }
    pub fn setup(&self) -> Setup {
        self.setup
    }
    pub fn seed(&self) -> &Grid {
        &self.seed
    }
    pub fn fields(&self) -> &[Grid; 2] {
        &self.fields
    }
    pub fn transfers(&self) -> [Transfer; 2] {
        self.totals
    }
    pub fn pulses(&self) -> u32 {
        self.pulses
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cell(c: u32, w: u32, t: u32, s: u32, st: u32) -> Cell {
        Cell { capacity: c, pore: Water { volume: w, labelled: t }, surface: Water { volume: s, labelled: st } }
    }
    fn rates(h: u32, v: u32, a: u32) -> Rates {
        Rates { horizontal: h, vertical: v, absorption: a }
    }
    #[test]
    fn old_state_cardinals_anisotropy_and_exact_labelled_stock() {
        let mut cells = vec![cell(Q, 0, 0, 0, 0); 9];
        cells[4] = cell(Q, Q, Q - 1, 0, 0);
        let mut g = Grid::new(3, 3, cells).unwrap();
        let before = g.stats(0).unwrap();
        let moved = g.advance(rates(192, 64, 0), 1).unwrap();
        assert_eq!(
            g.cells().iter().map(|c| c.pore.volume).collect::<Vec<_>>(),
            vec![0, 64, 0, 192, 512, 192, 0, 64, 0]
        );
        assert_eq!(moved, Transfer { lateral: 512, labelled_lateral: 511, ..Default::default() });
        assert_eq!(g.cells()[4].pore.labelled, 512);
        assert_eq!(g.stats(0).unwrap().labelled(), before.labelled());
        assert_eq!(g.stats(0).unwrap().water(), before.water());
        assert!(g.cells().iter().all(|c| c.valid()));
        // Two distinct nontraced quanta cannot be manufactured by per-face floors.
        assert_eq!(g.cells().iter().map(|c| c.pore.volume - c.pore.labelled).sum::<u32>(), 1);
    }
    #[test]
    fn no_same_pulse_relay_and_receiving_surface_reservation() {
        let mut g = Grid::new(3, 1, vec![cell(Q, Q, Q, 0, 0), cell(Q, 0, 0, Q, 0), cell(Q, 0, 0, 0, 0)]).unwrap();
        let b = g.advance(rates(256, 0, 768), 1).unwrap();
        assert_eq!(b.absorbed, 768);
        assert_eq!(b.lateral, 64);
        assert_eq!(g.cells()[0].pore.volume, 960);
        assert_eq!(g.cells()[1], cell(Q, 832, 64, 256, 0));
        assert_eq!(g.cells()[2].pore.volume, 0);
        assert_eq!(g.stats(0).unwrap().water(), 2 * u64::from(Q));
        assert_eq!(g.stats(0).unwrap().labelled(), u64::from(Q));
        g.advance(rates(256, 0, 768), 1).unwrap();
        assert!(g.cells()[2].pore.volume > 0);
        // Newly admitted surface parcel does not distribute on the same pulse.
        let mut source = Grid::new(2, 1, vec![cell(Q, 0, 0, Q, Q), cell(Q, 0, 0, 0, 0)]).unwrap();
        assert_eq!(source.advance(rates(256, 0, Q), 1).unwrap().lateral, 0);
        assert_eq!(source.cells()[1].pore.volume, 0);
        assert_eq!(source.advance(rates(256, 0, Q), 1).unwrap().lateral, 256);
        assert_eq!(source.cells()[1].pore.labelled, 256);
    }
    #[test]
    fn capacity_normalization_zero_rate_quantization_and_closed_gap() {
        let mut equal = Grid::new(2, 1, vec![cell(256, 128, 0, 0, 0), cell(Q, 512, 512, 0, 0)]).unwrap();
        let before = equal.clone();
        assert_eq!(equal.advance(rates(256, 0, 0), 1).unwrap(), Transfer::default());
        assert_eq!(equal, before);
        let mut blocked = Grid::new(3, 1, vec![cell(Q, Q, Q, 0, 0), cell(0, 0, 0, 0, 0), cell(Q, 0, 0, 0, 0)]).unwrap();
        let old = blocked.clone();
        blocked.advance(rates(128, 128, Q), 32).unwrap();
        assert_eq!(blocked, old);
        assert_eq!(blocked.advance(rates(256, 1, 0), 1), Err(Error::Rates));
        assert_eq!(blocked.advance(rates(128, 128, 0), 0), Err(Error::Time));
        assert_eq!(blocked, old);
        assert_eq!(Grid::new(1, 1, vec![cell(0, 1, 0, 0, 0)]), Err(Error::Stock));
        assert_eq!(Grid::new(1, 1, vec![cell(Q, 1, 2, 0, 0)]), Err(Error::Stock));
        let mut tiny = Grid::new(2, 1, vec![cell(Q, 1, 1, 0, 0), cell(Q, 0, 0, 0, 0)]).unwrap();
        assert_eq!(tiny.advance(rates(256, 0, 0), 1).unwrap().lateral, 0);
        assert_eq!(tiny.stats(0).unwrap().wet_cells, 1);
        assert_eq!(tiny.stats(Q).unwrap().wet_cells, 0);
        assert_eq!(tiny.stats(Q + 1), Err(Error::WetThreshold));
    }
    #[test]
    fn same_seed_axis_comparison_rotation_and_replay() {
        let setup = Setup { side: 15, prewet: 0, ..Default::default() };
        let initial = Comparison::new(setup).unwrap();
        assert_eq!(initial.fields()[0], initial.fields()[1]);
        let mut a = initial.clone();
        a.advance(8).unwrap();
        a.advance(8).unwrap();
        let replay = Comparison::replay(setup, 16).unwrap();
        assert_eq!(a, replay);
        let oriented = a.fields()[0].stats(128).unwrap();
        let control = a.fields()[1].stats(128).unwrap();
        let base = a.seed().stats(128).unwrap();
        for s in [oriented, control] {
            assert_eq!(s.water(), base.water());
            assert_eq!(s.labelled(), base.labelled());
        }
        let om = oriented.mean_square_displacement().unwrap();
        let cm = control.mean_square_displacement().unwrap();
        assert!(om[0] > om[1]);
        assert_eq!(cm[0], cm[1]);
        let b = Comparison::replay(Setup { axis: Axis::Vertical, ..setup }, 16).unwrap();
        for y in 0..setup.side {
            for x in 0..setup.side {
                assert_eq!(a.fields()[0].cells()[y * setup.side + x], b.fields()[0].cells()[x * setup.side + y]);
            }
        }
        let identity = Comparison::replay(Setup { anisotropy: 0, ..setup }, 16).unwrap();
        assert_eq!(identity.fields()[0], identity.fields()[1]);
        assert_eq!(identity.transfers()[0], identity.transfers()[1]);
        let none = Comparison::replay(Setup { base: 0, absorption: 0, ..setup }, 16).unwrap();
        assert!(none.fields().iter().all(|f| f == none.seed()));
        let invalid = a.clone();
        assert_eq!(a.advance(MAX_BATCH + 1), Err(Error::Time));
        assert_eq!(a, invalid);
        assert_eq!(Comparison::replay(setup, MAX_PULSES + 1), Err(Error::Time));
    }
    #[test]
    fn irregular_capacity_grids_preserve_both_stocks_and_saturation_extrema() {
        let n = 9;
        let cells = (0..n)
            .map(|i| {
                let c = (i as u32 * 113 + 31) % Q + 1;
                let w = (i as u32 * 157 + 10) % (c + 1);
                cell(c, w, w / 3, 0, 0)
            })
            .collect::<Vec<_>>();
        let mut g = Grid::new(3, 3, cells).unwrap();
        for _ in 0..32 {
            let old = g.clone();
            let b = old.stats(128).unwrap();
            g.advance(rates(155, 101, 0), 1).unwrap();
            let a = g.stats(128).unwrap();
            assert_eq!(b.water(), a.water());
            assert_eq!(b.labelled(), a.labelled());
            for c in g.cells() {
                assert!(c.valid());
                assert!(old.cells().iter().any(|o| o.pore.volume * c.capacity <= c.pore.volume * o.capacity));
                assert!(old.cells().iter().any(|o| o.pore.volume * c.capacity >= c.pore.volume * o.capacity));
            }
        }
        let barrier = Setup { pattern: Pattern::GappedBarrier, prewet: 0, ..Default::default() };
        let seeded = barrier.seed().unwrap();
        assert_eq!(seeded.cells().iter().filter(|c| c.capacity == 0).count(), barrier.side - 2);
        let trial = Comparison::replay(barrier, 64).unwrap();
        for field in trial.fields() {
            assert!(field.cells().iter().filter(|c| c.capacity == 0).all(|c| c.pore.volume == 0));
            assert_eq!(field.stats(0).unwrap().water(), u64::from(barrier.source));
        }
    }
}
