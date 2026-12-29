//! Detached, closed-grid, exact-integer surface-energy experiment.
//! Virtual heights and weights, no physical time, measured viscosity,
//! pigment identity, chemical reaction, canvas or live material owner.
//! Sequential local constrained minimization is deliberately not a
//! discretization validated against the continuous thin-film PDE.
use std::fmt;

pub const CHANNELS: usize = 5; // four illustrative pigments + one carrier
pub const MAX_SIDE: usize = 64;
pub const MAX_CELLS: usize = MAX_SIDE * MAX_SIDE;
pub const CELL_CAP: u32 = 65_535;
pub const MAX_WEIGHT: u16 = 1024;
pub const MAX_BARRIER: u32 = 1_000_000_000;
pub const MAX_SWEEPS: u16 = 64;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Extent,
    Length,
    Capacity,
    Parameters,
    Sweeps,
    Custody,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Extent => "Virtual grid exceeds 64 × 64 cells",
            Self::Length => "Virtual grid/owner mask size mismatch",
            Self::Capacity => "Virtual cell stock exceeds its height limit",
            Self::Parameters => "Virtual relaxation controls outside their bounded ranges",
            Self::Sweeps => "Virtual replay exceeds 64 sweeps",
            Self::Custody => "Virtual relaxation failed its exact mass or energy check",
        })
    }
}
impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    mobile: [u16; CHANNELS],
    fixed: [u16; CHANNELS],
}
impl Cell {
    pub fn new(mobile: [u16; CHANNELS], fixed: [u16; CHANNELS]) -> Result<Self, Error> {
        let c = Self { mobile, fixed };
        if c.height() > CELL_CAP {
            return Err(Error::Capacity);
        }
        Ok(c)
    }
    pub fn mobile(self) -> [u16; CHANNELS] {
        self.mobile
    }
    pub fn fixed(self) -> [u16; CHANNELS] {
        self.fixed
    }
    pub fn mobile_height(self) -> u32 {
        self.mobile.into_iter().map(u32::from).sum()
    }
    pub fn fixed_height(self) -> u32 {
        self.fixed.into_iter().map(u32::from).sum()
    }
    pub fn height(self) -> u32 {
        self.mobile_height() + self.fixed_height()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Parameters {
    /// Weight of squared neighboring total-height differences, γ.
    pub surface: u16,
    /// Independent numerical mobile-height penalty, η; zero isolates curvature.
    pub regularization: u16,
    /// Virtual dissipation penalty R on each squared integer face transfer.
    pub resistance: u16,
    /// Virtual threshold Y on each absolute integer face transfer.
    pub barrier: u32,
    /// Bound per visited face for the current sweep, not a time step.
    pub max_face: u16,
}
impl Default for Parameters {
    fn default() -> Self {
        Self { surface: 32, regularization: 0, resistance: 64, barrier: 0, max_face: 512 }
    }
}
impl Parameters {
    pub fn validate(self) -> Result<(), Error> {
        if [self.surface, self.regularization, self.resistance].into_iter().any(|v| v > MAX_WEIGHT)
            || self.barrier > MAX_BARRIER
        {
            return Err(Error::Parameters);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Inventory {
    pub mobile: [u64; CHANNELS],
    pub fixed: [u64; CHANNELS],
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Grid {
    width: usize,
    height: usize,
    cells: Vec<Cell>,
    writable: Vec<bool>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sweep {
    pub energy_before: u64,
    pub energy_after: u64,
    pub moved: u64,
    pub faces: u32,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Study {
    pub initial_energy: u64,
    pub after: Grid,
    pub sweeps: Vec<Sweep>,
}
impl Study {
    pub fn energy(&self) -> u64 {
        self.sweeps.last().map_or(self.initial_energy, |r| r.energy_after)
    }
    pub fn moved(&self) -> u64 {
        self.sweeps.iter().map(|r| r.moved).sum()
    }
}

type Edge = (usize, usize);
impl Grid {
    pub fn new(width: usize, height: usize, cells: Vec<Cell>, writable: Vec<bool>) -> Result<Self, Error> {
        if !(1..=MAX_SIDE).contains(&width) || !(1..=MAX_SIDE).contains(&height) {
            return Err(Error::Extent);
        }
        let n = width * height;
        if n > MAX_CELLS {
            return Err(Error::Extent);
        }
        if cells.len() != n || writable.len() != n {
            return Err(Error::Length);
        }
        if cells.iter().any(|c| c.height() > CELL_CAP) {
            return Err(Error::Capacity);
        }
        Ok(Self { width, height, cells, writable })
    }
    pub fn size(&self) -> (usize, usize) {
        (self.width, self.height)
    }
    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }
    pub fn writable(&self) -> &[bool] {
        &self.writable
    }
    pub fn inventory(&self) -> Inventory {
        let mut s = Inventory::default();
        for c in &self.cells {
            for (total, value) in s.mobile.iter_mut().zip(c.mobile) {
                *total += u64::from(value);
            }
            for (total, value) in s.fixed.iter_mut().zip(c.fixed) {
                *total += u64::from(value);
            }
        }
        s
    }
    fn neighbors(&self, i: usize) -> impl Iterator<Item = usize> + '_ {
        let (x, y) = (i % self.width, i / self.width);
        [
            (y > 0).then(|| i - self.width),
            (x + 1 < self.width).then(|| i + 1),
            (y + 1 < self.height).then(|| i + self.width),
            (x > 0).then(|| i - 1),
        ]
        .into_iter()
        .flatten()
        .filter(move |&j| self.writable.get(j).copied() == Some(true))
    }
    fn edges(&self) -> Vec<Edge> {
        // Each allowed cardinal face once, E then S in row-major order.
        // A closed irregular domain excludes masked cells and incident
        // faces from energy as well as transport. Masked stock is retained.
        let mut edges = Vec::with_capacity(self.cells.len() * 2);
        for (i, &allowed) in self.writable.iter().enumerate() {
            if allowed {
                edges.extend(self.neighbors(i).filter(|&j| j > i).map(|j| (i, j)));
            }
        }
        edges
    }
    fn energy_on(&self, p: Parameters, edges: &[Edge]) -> Result<u64, Error> {
        // Bounds: <=8064 edges, 4096 cells, height <=65535, weights <=1024.
        // Checked public conversion; all products and sums use wide integers.
        let surface = edges.iter().try_fold(0i128, |sum, &(i, j)| {
            let d = i128::from(self.cells.get(i).ok_or(Error::Custody)?.height())
                - i128::from(self.cells.get(j).ok_or(Error::Custody)?.height());
            Ok(sum + d * d)
        })?;
        let regularization = self
            .cells
            .iter()
            .zip(&self.writable)
            .filter(|(_, allowed)| **allowed)
            .map(|(c, _)| i128::from(c.mobile_height()).pow(2))
            .sum::<i128>();
        u64::try_from(i128::from(p.surface) * surface + i128::from(p.regularization) * regularization)
            .map_err(|_| Error::Custody)
    }
    pub fn energy(&self, p: Parameters) -> Result<u64, Error> {
        p.validate()?;
        self.energy_on(p, &self.edges())
    }
    fn laplacian_gradient(&self, i: usize) -> Result<(i128, i128), Error> {
        let h = i128::from(self.cells.get(i).ok_or(Error::Custody)?.height());
        self.neighbors(i).try_fold((0, 0), |(degree, sum), j| {
            Ok((degree + 1, sum + h - i128::from(self.cells.get(j).ok_or(Error::Custody)?.height())))
        })
    }
    fn face(&mut self, p: Parameters, i: usize, j: usize) -> Result<(u32, i128), Error> {
        // A signed transfer x from i to j changes only their mobile heights.
        // E = γ sum_edges(H_i-H_j)^2 + η sum_i(m_i)^2.
        // ΔE = A*x² + 2*g*x. Include the direct edge twice in degrees
        // and its extra +2 because its height difference changes by 2*x.
        let (di, li) = self.laplacian_gradient(i)?;
        let (dj, lj) = self.laplacian_gradient(j)?;
        let a = i128::from(p.surface) * (di + dj + 2) + 2 * i128::from(p.regularization);
        let ci = self.cells.get(i).ok_or(Error::Custody)?;
        let cj = self.cells.get(j).ok_or(Error::Custody)?;
        let mi = ci.mobile_height();
        let mj = cj.mobile_height();
        let g = i128::from(p.surface) * (lj - li) + i128::from(p.regularization) * (i128::from(mj) - i128::from(mi));
        let positive = mi.min(CELL_CAP - cj.height()).min(u32::from(p.max_face));
        let negative = mj.min(CELL_CAP - ci.height()).min(u32::from(p.max_face));
        let x = choose_transfer(a, g, p, positive, negative);
        if x == 0 {
            return Ok((0, 0));
        }
        let delta = a * x * x + 2 * g * x;
        // Never accept a tie at quantization, even if a face could move.
        // Nonzero accepted objective is strictly negative, and the
        // nonnegative resistance/barrier imply strictly negative ΔE.
        if delta >= 0 {
            return Err(Error::Custody);
        }
        let (from, to) = if x > 0 { (i, j) } else { (j, i) };
        let q = u32::try_from(x.abs()).map_err(|_| Error::Custody)?;
        self.move_stock(from, to, q)?;
        Ok((q, delta))
    }
    fn move_stock(&mut self, from: usize, to: usize, q: u32) -> Result<(), Error> {
        let mut a = *self.cells.get(from).ok_or(Error::Custody)?;
        let mut b = *self.cells.get(to).ok_or(Error::Custody)?;
        let volume = a.mobile_height();
        if q == 0 || q > volume || q > CELL_CAP - b.height() {
            return Err(Error::Custody);
        }
        // Exact one-face proportional integer sample. Prefix differences
        // can quantize composition, never fabricate a category or exceed
        // its original amount. Fixed categories are never written.
        let mut prefix = 0u64;
        let mut previous = 0u64;
        for (source, destination) in a.mobile.iter_mut().zip(&mut b.mobile) {
            prefix += u64::from(*source);
            let current = u64::from(q) * prefix / u64::from(volume);
            let part = u16::try_from(current - previous).map_err(|_| Error::Custody)?;
            *source = source.checked_sub(part).ok_or(Error::Custody)?;
            *destination = destination.checked_add(part).ok_or(Error::Custody)?;
            previous = current;
        }
        if previous != u64::from(q) || a.height() > CELL_CAP || b.height() > CELL_CAP {
            return Err(Error::Custody);
        }
        let [source, destination] = self.cells.get_disjoint_mut([from, to]).map_err(|_| Error::Custody)?;
        *source = a;
        *destination = b;
        Ok(())
    }

    /// Exact replay from an immutable seed. Physical dissipation is not
    /// reversible: the UI can return to an earlier model sweep by replay.
    /// Serial accepted local updates use the current stock; a later visited
    /// face may move an arrival in this same sweep, unlike live dab transport.
    /// Alternate traversal order explicitly; no isotropy/convergence claim.
    pub fn relax(&self, p: Parameters, sweeps: u16) -> Result<Study, Error> {
        p.validate()?;
        if sweeps > MAX_SWEEPS {
            return Err(Error::Sweeps);
        }
        let edges = self.edges();
        let initial_energy = self.energy_on(p, &edges)?;
        let inventory = self.inventory();
        let mut after = self.clone();
        let mut reports = Vec::with_capacity(sweeps as usize);
        let mut before = initial_energy;
        for pass in 0..sweeps {
            let mut expected_energy = i128::from(before);
            let mut moved = 0u64;
            let mut faces = 0u32;
            for n in 0..edges.len() {
                let &(i, j) =
                    edges.get(if pass.is_multiple_of(2) { n } else { edges.len() - 1 - n }).ok_or(Error::Custody)?;
                let (q, delta) = after.face(p, i, j)?;
                expected_energy += delta;
                moved += u64::from(q);
                faces += u32::from(q != 0);
            }
            let energy_after = after.energy_on(p, &edges)?;
            // A genuinely independent full-grid sum checks the local ΔE
            // proof every sweep before returning a changed study to its UI.
            if i128::from(energy_after) != expected_energy
                || energy_after > before
                || after.inventory() != inventory
                || after
                    .cells
                    .iter()
                    .zip(&self.cells)
                    .zip(&self.writable)
                    .any(|((a, b), &allowed)| a.height() > CELL_CAP || a.fixed != b.fixed || (!allowed && a != b))
            {
                return Err(Error::Custody);
            }
            reports.push(Sweep { energy_before: before, energy_after, moved, faces });
            before = energy_after;
            if moved == 0 {
                // Every face was tested on the same unchanged state. The
                // alternate traversal cannot create a new opportunity.
                // Keep the exact requested sweep history without repeating
                // an already stationary grid's work.
                reports
                    .resize(sweeps as usize, Sweep { energy_before: before, energy_after: before, moved: 0, faces: 0 });
                break;
            }
        }
        Ok(Study { initial_energy, after, sweeps: reports })
    }
}

/// Minimize ΔE + R*x² + 2*Y*|x| over the admitted integer interval.
/// The convex optimum points opposite g; when |g|≤Y it is exactly zero.
/// Otherwise floor/ceil of the clipped continuous optimum and zero suffice.
/// Keep the smallest magnitude on a tie; never move for zero objective gain.
fn choose_transfer(a: i128, g: i128, p: Parameters, positive: u32, negative: u32) -> i128 {
    let drive = g.abs() - i128::from(p.barrier);
    if drive <= 0 {
        return 0;
    }
    let cap = i128::from(if g < 0 { positive } else { negative });
    let denom = a + i128::from(p.resistance);
    if cap == 0 || denom <= 0 {
        return 0;
    }
    let lo = (drive / denom).min(cap);
    let hi = (lo + 1).min(cap);
    let mut best = 0i128;
    let mut value = 0i128;
    for q in [lo, hi] {
        let cost = denom * q * q - 2 * drive * q;
        if cost < value || (cost == value && q < best) {
            best = q;
            value = cost;
        }
    }
    if g < 0 { best } else { -best }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn cell(m: u16, f: u16, seed: usize) -> Cell {
        let mut mobile = [0; CHANNELS];
        let mut fixed = [0; CHANNELS];
        mobile[seed % 4] = m / 3;
        mobile[4] = m - m / 3;
        fixed[(seed + 1) % 4] = f / 2;
        fixed[4] = f - f / 2;
        Cell::new(mobile, fixed).unwrap()
    }
    fn grid(m: &[u16], f: &[u16], w: usize, h: usize, mask: &[bool]) -> Grid {
        Grid::new(w, h, m.iter().zip(f).enumerate().map(|(i, (&m, &f))| cell(m, f, i)).collect(), mask.to_vec())
            .unwrap()
    }
    fn heights(g: &Grid) -> Vec<u32> {
        g.cells().iter().map(|c| c.mobile_height()).collect()
    }
    fn pure() -> Parameters {
        Parameters { surface: 1, regularization: 0, resistance: 0, barrier: 0, max_face: u16::MAX }
    }

    #[test]
    fn closed_checkerboard_exact_replay_curvature_not_pair_height_diffusion() {
        let seed = grid(&[300, 100, 300, 100, 300, 100, 300, 100, 300], &[50; 9], 3, 3, &[true; 9]);
        let p = Parameters { max_face: 90, ..pure() };
        let first = seed.relax(p, 1).unwrap();
        assert_eq!(first.initial_energy, 480000);
        assert_eq!(heights(&first.after), [120, 305, 156, 259, 153, 236, 214, 215, 242]);
        assert_eq!(first.sweeps, [Sweep { energy_before: 480000, energy_after: 130011, moved: 615, faces: 12 }]);
        let five = seed.relax(p, 5).unwrap();
        assert_eq!(five.sweeps.iter().map(|r| r.energy_after).collect::<Vec<_>>(), [130011, 61757, 29307, 13863, 6797]);
        assert_eq!(heights(&five.after), [179, 227, 199, 218, 201, 221, 214, 217, 224]);
        assert_eq!(five.after.inventory(), seed.inventory());
        assert_eq!(seed.relax(p, 0).unwrap().after, seed);
        assert_eq!(seed.relax(p, 1).unwrap(), first);
        assert_eq!(seed.relax(p, 5).unwrap(), five);
        // Equal adjacent height, different environments: pure pair height
        // leveling would offer zero. The curvature-energy derivative is
        // genuinely different and moves 56 quanta on this actual face.
        let mut equal = grid(&[0, 0, 200, 0, 100, 100, 0, 0, 200], &[0; 9], 3, 3, &[true; 9]);
        let before = equal.energy(pure()).unwrap();
        let (q, de) = equal.face(pure(), 4, 5).unwrap();
        assert_eq!((q, de), (56, -27776));
        assert_eq!(equal.cells()[4].mobile_height(), 44);
        assert_eq!(equal.cells()[5].mobile_height(), 156);
        assert_eq!(i128::from(equal.energy(pure()).unwrap()), i128::from(before) + de);
    }

    #[test]
    fn irregular_t_mask_fixed_and_mobile_categories_are_independent() {
        let mask = [true, true, true, false, true, false, false, true, false];
        let seed =
            grid(&[800, 100, 600, 1000, 300, 1100, 1200, 0, 1300], &[20, 30, 40, 45, 60, 55, 65, 100, 80], 3, 3, &mask);
        let p = Parameters { surface: 3, regularization: 1, resistance: 4, barrier: 15, max_face: 60 };
        let s = seed.relax(p, 5).unwrap();
        assert_eq!(s.initial_energy, 3670100);
        assert_eq!(
            s.sweeps.iter().map(|r| r.energy_after).collect::<Vec<_>>(),
            [1813700, 1379408, 1224829, 1140509, 1078083]
        );
        assert_eq!(heights(&s.after), [614, 423, 482, 1000, 203, 1100, 1200, 78, 1300]);
        assert!((0..CHANNELS).all(|k| seed.inventory().mobile[k] > 0));
        assert_eq!(s.after.inventory(), seed.inventory());
        for (i, (a, b)) in s.after.cells().iter().zip(seed.cells()).enumerate() {
            assert_eq!(a.fixed(), b.fixed());
            if !mask[i] {
                assert_eq!(a, b);
            }
        }
        assert!(s.sweeps.iter().all(|r| r.faces <= 4 && r.energy_after < r.energy_before));
    }

    #[test]
    fn zero_quantization_closed_boundary_and_invalid_requests_never_move_stock() {
        let seed = grid(&[1, 0], &[0; 2], 2, 1, &[true; 2]);
        let s = seed.relax(pure(), 8).unwrap();
        assert_eq!(s.after, seed); // integer midpoint tie: zero, not oscillation
        assert!(s.sweeps.iter().all(|r| r.moved == 0 && r.energy_after == r.energy_before));
        let strong = grid(&[2, 0], &[0; 2], 2, 1, &[true; 2]);
        assert_eq!(heights(&strong.relax(pure(), 1).unwrap().after), [1, 1]);
        for p in [
            Parameters { max_face: 0, ..pure() },
            Parameters { surface: 0, ..pure() },
            Parameters { barrier: MAX_BARRIER, ..pure() },
        ] {
            assert_eq!(strong.relax(p, 8).unwrap().after, strong);
        }
        let full = grid(&[100, 0], &[0, 65535], 2, 1, &[true; 2]);
        assert_eq!(full.relax(pure(), 8).unwrap().after, full);
        let fixed = grid(&[0, 0, 0], &[100, 200, 300], 3, 1, &[true; 3]);
        assert_eq!(fixed.relax(pure(), 8).unwrap().after, fixed);
        for mask in [[true, false], [false, false]] {
            let closed = grid(&[2, 0], &[0; 2], 2, 1, &mask);
            assert_eq!(closed.relax(pure(), 8).unwrap().after, closed);
        }
        assert_eq!(Grid::new(65, 1, Vec::new(), Vec::new()), Err(Error::Extent));
        assert_eq!(Grid::new(2, 1, vec![Cell::default()], vec![true; 2]), Err(Error::Length));
        assert_eq!(Cell::new([65535, 1, 0, 0, 0], [0; 5]), Err(Error::Capacity));
        assert_eq!(strong.relax(Parameters { surface: MAX_WEIGHT + 1, ..pure() }, 1), Err(Error::Parameters));
        assert_eq!(strong.relax(Parameters { barrier: MAX_BARRIER + 1, ..pure() }, 1), Err(Error::Parameters));
        assert_eq!(strong.relax(pure(), MAX_SWEEPS + 1), Err(Error::Sweeps));
        assert_eq!(heights(&strong), [2, 0]);
    }

    #[test]
    fn local_optimum_matches_brute_global_energy_on_many_small_masks() {
        let mut rng = 921u32;
        let mut next = |limit: u32| {
            rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
            (rng >> 8) % limit
        };
        let mut cases = 0;
        for _ in 0..2400 {
            let m = std::array::from_fn::<_, 16, _>(|_| next(20) as u16);
            let f = std::array::from_fn::<_, 16, _>(|_| next(20) as u16);
            let mask = std::array::from_fn::<_, 16, _>(|_| next(4) != 0);
            let seed = grid(&m, &f, 4, 4, &mask);
            let edges = seed.edges();
            if edges.is_empty() {
                continue;
            }
            let p = Parameters {
                surface: next(8) as u16,
                regularization: next(5) as u16,
                resistance: next(12) as u16,
                barrier: next(20),
                max_face: next(14) as u16,
            };
            let (i, j) = edges[next(edges.len() as u32) as usize];
            let before = i128::from(seed.energy(p).unwrap());
            let mut best = (0i128, 0i128);
            let mut bestx = 0i128;
            let max = seed.cells()[i].mobile_height().min(u32::from(p.max_face));
            let min = seed.cells()[j].mobile_height().min(u32::from(p.max_face));
            for x in -i128::from(min)..=i128::from(max) {
                let mut s = seed.clone();
                // Independent scalar-height transfer, not the candidate
                // minimizer or the production proportional stock code.
                let a = i128::from(s.cells[i].mobile_height()) - x;
                let b = i128::from(s.cells[j].mobile_height()) + x;
                s.cells[i].mobile = [0, 0, 0, 0, a as u16];
                s.cells[j].mobile = [0, 0, 0, 0, b as u16];
                let delta = i128::from(s.energy(p).unwrap()) - before;
                let objective = delta + i128::from(p.resistance) * x * x + 2 * i128::from(p.barrier) * x.abs();
                let candidate = (objective, x.abs());
                if candidate < best {
                    best = candidate;
                    bestx = x;
                }
            }
            let mut actual = seed.clone();
            let (q, delta) = actual.face(p, i, j).unwrap();
            assert_eq!(i128::from(q), bestx.abs());
            assert_eq!(i128::from(seed.cells[i].mobile_height()) - i128::from(actual.cells[i].mobile_height()), bestx);
            assert_eq!(i128::from(actual.energy(p).unwrap()) - before, delta);
            assert_eq!(actual.inventory(), seed.inventory());
            assert!(delta <= 0);
            cases += 1;
        }
        assert!(cases > 2300);
    }

    #[test]
    fn admitted_maximum_grid_and_weights_do_not_overflow() {
        let m = vec![u16::MAX; MAX_CELLS];
        let m: Vec<_> = m
            .into_iter()
            .enumerate()
            .map(|(i, x)| if (i / MAX_SIDE + i % MAX_SIDE).is_multiple_of(2) { x } else { 0 })
            .collect();
        let seed = grid(&m, &vec![0; MAX_CELLS], MAX_SIDE, MAX_SIDE, &vec![true; MAX_CELLS]);
        let p = Parameters {
            surface: MAX_WEIGHT,
            regularization: MAX_WEIGHT,
            resistance: MAX_WEIGHT,
            max_face: u16::MAX,
            barrier: 0,
        };
        let s = seed.relax(p, 2).unwrap();
        assert!(s.initial_energy > u64::from(u32::MAX));
        assert!(s.energy() < s.initial_energy);
        assert_eq!(s.after.inventory(), seed.inventory());
        assert!(s.after.cells().iter().all(|c| c.height() <= CELL_CAP));
    }
}
