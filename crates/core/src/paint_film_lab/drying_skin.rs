//! Detached nonreactive solvent-loss / concentration-dependent mobility
//! experiment, in a fixed dry-reference depth coordinate. No real paint,
//! curing network, shrinkage, moving free surface, calibration or canvas.
use std::fmt;

pub const ONE: u16 = 1024;
pub const SOLID_PER_DEPTH: u16 = ONE / 4;
pub const MAX_MOBILITY: u16 = ONE / 4;
pub const MAX_SURFACE: u16 = ONE / 4;
pub const MAX_EXPONENT: u8 = 4;
pub const MAX_WEIGHT: u8 = 8;
pub const MAX_CELLS: usize = 64;
pub const MAX_PULSES: u16 = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Extent,
    Pattern,
    Weight,
    Stock,
    Rates,
    Pulses,
    Custody,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Extent => "Virtual depth profile must have 2–64 matching cells", // i18n: literal
            Self::Pattern => "Virtual surface band must be shorter than the profile", // i18n: literal
            Self::Weight => "Virtual dry-reference cell depth must be in 1–8",     // i18n: literal
            Self::Stock => "Virtual solid and solvent stocks outside their cell bounds", // i18n: literal
            Self::Rates => "Virtual mobility and evaporation weights outside their bounded ranges", // i18n: literal
            Self::Pulses => "Virtual replay exceeds 256 pulses",                   // i18n: literal
            Self::Custody => "Virtual solvent or nonvolatile stock conservation failed", // i18n: literal
        })
    }
}
impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rates {
    /// Upper mobility index at hypothetical pure-solvent fraction.
    pub wet: u16,
    /// Lower mobility index at zero solvent.
    pub dry: u16,
    /// Illustrative integer exponent in the solvent-fraction response.
    /// Zero yields the constant wet value at every concentration.
    pub exponent: u8,
    /// Independent surface sink weight (closed when zero).
    pub surface: u16,
}
impl Default for Rates {
    fn default() -> Self {
        Self { wet: MAX_MOBILITY, dry: 2, exponent: 2, surface: MAX_SURFACE }
    }
}
impl Rates {
    pub fn validate(self) -> Result<(), Error> {
        if self.wet > MAX_MOBILITY || self.dry > self.wet || self.surface > MAX_SURFACE || self.exponent > MAX_EXPONENT
        {
            return Err(Error::Rates);
        }
        Ok(())
    }
    // Polynomial response inspired by Hennessy et al. (2017), Eq. 2.
    // Compute from the *actual* virtual stock fraction, not its rounded
    // display approximation. Integer powers keep the result deterministic.
    // Numerator <= 2^60; denominator <= (10240)^4.
    fn mobility(self, c: Cell) -> u16 {
        let n = u32::from(self.exponent);
        let s = u64::from(c.solvent);
        let total = s + u64::from(c.nonvolatile);
        self.dry + (u64::from(self.wet - self.dry) * s.pow(n) / total.pow(n)) as u16
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Feedback {
    /// Local mobility recalculated from previous-pulse solvent fraction.
    Evolving,
    /// Hold each cell's own exact starting mobility fixed, retaining
    /// any initial spatial differences. No change to seed or surface.
    FrozenSeed,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    /// Width in virtual dry-reference depth units, not actual wet thickness.
    pub weight: u8,
    /// Fixed nonvolatile stock, independently retained.
    pub nonvolatile: u32,
    /// Mobile virtual solvent stock.
    pub solvent: u32,
}
impl Cell {
    pub fn loading(self) -> f64 {
        f64::from(self.solvent) / f64::from(self.weight)
    }
    pub fn solvent_fraction(self) -> f64 {
        f64::from(self.solvent) / f64::from(self.solvent + self.nonvolatile)
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Inventory {
    pub nonvolatile: u32,
    pub initial_solvent: u32,
    pub retained_solvent: u32,
    pub emitted_solvent: u32,
}
/// Face ordering is surface to backing. Positive exchange is toward
/// backing, negative toward the exposed surface; both use old cells.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Face {
    pub mobility: u16,
    pub transferred: i32,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Receipt {
    pub emitted: u32,
    pub toward_backing: u32,
    pub toward_surface: u32,
    pub moving_faces: u16,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Study {
    pub after: Profile,
    pub receipts: Vec<Receipt>,
    pub last_faces: Vec<Face>,
    /// Indices for a possible *next* pulse, not last-pulse face values.
    pub next_mobility: Vec<u16>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    cells: Vec<Cell>,
    initial_solvent: u32,
    emitted: u32,
}
impl Profile {
    /// Admit arbitrary integer stocks, including fractional loading per
    /// reference depth. Fixed nonvolatile density is part of this model.
    pub fn from_stock(cells: Vec<Cell>) -> Result<Self, Error> {
        if !(2..=MAX_CELLS).contains(&cells.len()) {
            return Err(Error::Extent);
        }
        for c in &cells {
            validate_cell(*c)?;
        }
        let initial_solvent = cells.iter().map(|c| c.solvent).sum();
        Ok(Self { cells, initial_solvent, emitted: 0 })
    }
    pub fn from_loading(weights: &[u8], loading: &[u16]) -> Result<Self, Error> {
        if weights.len() != loading.len() || !(2..=MAX_CELLS).contains(&weights.len()) {
            return Err(Error::Extent);
        }
        let cells = weights
            .iter()
            .zip(loading)
            .map(|(&weight, &s)| Cell {
                weight,
                nonvolatile: u32::from(weight) * u32::from(SOLID_PER_DEPTH),
                solvent: u32::from(weight) * u32::from(s),
            })
            .collect();
        Self::from_stock(cells)
    }
    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }
    pub fn depth(&self) -> u32 {
        self.cells.iter().map(|c| u32::from(c.weight)).sum()
    }
    pub fn inventory(&self) -> Inventory {
        Inventory {
            nonvolatile: self.cells.iter().map(|c| c.nonvolatile).sum(),
            initial_solvent: self.initial_solvent,
            retained_solvent: self.cells.iter().map(|c| c.solvent).sum(),
            emitted_solvent: self.emitted,
        }
    }
    /// Display-only contiguous surface region at/below a chosen virtual
    /// mass fraction q/Q. It is not a glass-transition or skin criterion.
    pub fn low_solvent_surface(&self, threshold: u16) -> Result<(usize, u32), Error> {
        if threshold > ONE {
            return Err(Error::Rates);
        }
        let mut count = 0;
        let mut depth = 0;
        for c in &self.cells {
            if u64::from(c.solvent) * u64::from(ONE) > u64::from(c.solvent + c.nonvolatile) * u64::from(threshold) {
                break;
            }
            count += 1;
            depth += u32::from(c.weight);
        }
        Ok((count, depth))
    }

    pub fn replay(&self, rates: Rates, pulses: u16, feedback: Feedback) -> Result<Study, Error> {
        rates.validate()?;
        if pulses > MAX_PULSES {
            return Err(Error::Pulses);
        }
        let mut after = self.clone();
        let mut receipts = Vec::with_capacity(usize::from(pulses));
        // A zero-pulse report has no face records. Otherwise retain one
        // buffer for the final face records throughout this owned replay.
        let mut last_faces = if pulses == 0 { Vec::new() } else { Vec::with_capacity(after.cells.len() - 1) };
        let mut mobility: Vec<_> = self.cells.iter().map(|&c| rates.mobility(c)).collect();
        for _ in 0..pulses {
            let receipt = after.step_replay_owned(rates, &mobility, &mut last_faces)?;
            receipts.push(receipt);
            if feedback == Feedback::Evolving {
                for (m, &c) in mobility.iter_mut().zip(&after.cells) {
                    *m = rates.mobility(c);
                }
            }
        }
        Ok(Study { after, receipts, last_faces, next_mobility: mobility })
    }

    // Caller exclusively owns this working profile and the final-face
    // buffer. All offers and receipts still use the immutable old stock
    // before any cell is changed. On refusal replay drops both working
    // owners, never publishing partially updated cells or face records.
    fn step_replay_owned(&mut self, rates: Rates, mobility: &[u16], faces: &mut Vec<Face>) -> Result<Receipt, Error> {
        let before = self.inventory();
        let mut delta = [0i32; MAX_CELLS];
        let mut outgoing = [0u32; MAX_CELLS];
        let mut incoming = [0u32; MAX_CELLS];
        faces.clear();
        let top = *self.cells.first().ok_or(Error::Custody)?;
        // Surface only: floor(E/Q * old solvent loading). No sink at
        // the backing and no loss of freshly arrived solvent this pulse.
        let emitted = top.solvent * u32::from(rates.surface) / (u32::from(top.weight) * u32::from(ONE));
        delta[0] -= emitted as i32;
        outgoing[0] += emitted;
        let mut receipt = Receipt { emitted, ..Default::default() };
        for (i, pair) in self.cells.windows(2).enumerate() {
            let [a, b] = *pair else { return Err(Error::Custody) };
            let wa = i64::from(a.weight);
            let wb = i64::from(b.weight);
            // Exact gradient in solvent loading per fixed dry-reference
            // unit over the center separation (wa+wb)/2. Match the
            // slower adjacent mobility by construction.
            let m = (*mobility.get(i).ok_or(Error::Custody)?).min(*mobility.get(i + 1).ok_or(Error::Custody)?);
            let difference = i64::from(a.solvent) * wb - i64::from(b.solvent) * wa;
            let amount = 2 * difference * i64::from(m) / (i64::from(ONE) * wa * wb * (wa + wb));
            let signed = amount as i32; // admitted bounds <= 256
            *delta.get_mut(i).ok_or(Error::Custody)? -= signed;
            *delta.get_mut(i + 1).ok_or(Error::Custody)? += signed;
            if signed >= 0 {
                let q = signed as u32;
                *outgoing.get_mut(i).ok_or(Error::Custody)? += q;
                *incoming.get_mut(i + 1).ok_or(Error::Custody)? += q;
                receipt.toward_backing += q;
            } else {
                let q = signed.unsigned_abs();
                *outgoing.get_mut(i + 1).ok_or(Error::Custody)? += q;
                *incoming.get_mut(i).ok_or(Error::Custody)? += q;
                receipt.toward_surface += q;
            }
            receipt.moving_faces += (signed != 0) as u16;
            faces.push(Face { mobility: m, transferred: signed });
        }
        for (i, c) in self.cells.iter_mut().enumerate() {
            let capacity = u32::from(c.weight) * u32::from(ONE);
            if *outgoing.get(i).ok_or(Error::Custody)? > c.solvent
                || *incoming.get(i).ok_or(Error::Custody)? > capacity - c.solvent
            {
                return Err(Error::Custody);
            }
            c.solvent = u32::try_from(i64::from(c.solvent) + i64::from(*delta.get(i).ok_or(Error::Custody)?))
                .map_err(|_| Error::Custody)?;
            validate_cell(*c)?;
        }
        self.emitted = self.emitted.checked_add(emitted).ok_or(Error::Custody)?;
        let now = self.inventory();
        if now.nonvolatile != before.nonvolatile
            || now.initial_solvent != before.initial_solvent
            || before.retained_solvent != now.retained_solvent + emitted
            || now.initial_solvent != now.retained_solvent + now.emitted_solvent
        {
            return Err(Error::Custody);
        }
        Ok(receipt)
    }

    #[cfg(test)]
    fn former_allocating_replay(&self, rates: Rates, pulses: u16, feedback: Feedback) -> Result<Study, Error> {
        rates.validate()?;
        if pulses > MAX_PULSES {
            return Err(Error::Pulses);
        }
        let mut after = self.clone();
        let mut receipts = Vec::with_capacity(usize::from(pulses));
        let mut last_faces = Vec::new();
        let mut mobility: Vec<_> = self.cells.iter().map(|&c| rates.mobility(c)).collect();
        for _ in 0..pulses {
            let (next, receipt, faces) = after.step(rates, &mobility)?;
            after = next;
            receipts.push(receipt);
            last_faces = faces;
            if feedback == Feedback::Evolving {
                for (m, &c) in mobility.iter_mut().zip(&after.cells) {
                    *m = rates.mobility(c);
                }
            }
        }
        Ok(Study { after, receipts, last_faces, next_mobility: mobility })
    }

    // Literal former allocating pulse, retained only as a native oracle.
    #[cfg(test)]
    fn step(&self, rates: Rates, mobility: &[u16]) -> Result<(Self, Receipt, Vec<Face>), Error> {
        let before = self.inventory();
        let mut delta = [0i32; MAX_CELLS];
        let mut outgoing = [0u32; MAX_CELLS];
        let mut incoming = [0u32; MAX_CELLS];
        let mut faces = Vec::with_capacity(self.cells.len() - 1);
        let top = self.cells[0];
        // Surface only: floor(E/Q * old solvent loading). No sink at
        // the backing and no loss of freshly arrived solvent this pulse.
        let emitted = top.solvent * u32::from(rates.surface) / (u32::from(top.weight) * u32::from(ONE));
        delta[0] -= emitted as i32;
        outgoing[0] += emitted;
        let mut receipt = Receipt { emitted, ..Default::default() };
        for (i, pair) in self.cells.windows(2).enumerate() {
            let [a, b] = [pair[0], pair[1]];
            let wa = i64::from(a.weight);
            let wb = i64::from(b.weight);
            // Exact gradient in solvent loading per fixed dry-reference
            // unit over the center separation (wa+wb)/2. Match the
            // slower adjacent mobility by construction.
            let m = mobility[i].min(mobility[i + 1]);
            let difference = i64::from(a.solvent) * wb - i64::from(b.solvent) * wa;
            let amount = 2 * difference * i64::from(m) / (i64::from(ONE) * wa * wb * (wa + wb));
            let signed = amount as i32; // admitted bounds <= 256
            delta[i] -= signed;
            delta[i + 1] += signed;
            if signed >= 0 {
                let q = signed as u32;
                outgoing[i] += q;
                incoming[i + 1] += q;
                receipt.toward_backing += q;
            } else {
                let q = signed.unsigned_abs();
                outgoing[i + 1] += q;
                incoming[i] += q;
                receipt.toward_surface += q;
            }
            receipt.moving_faces += (signed != 0) as u16;
            faces.push(Face { mobility: m, transferred: signed });
        }
        let mut after = self.clone();
        for (i, c) in after.cells.iter_mut().enumerate() {
            let capacity = u32::from(c.weight) * u32::from(ONE);
            if outgoing[i] > c.solvent || incoming[i] > capacity - c.solvent {
                return Err(Error::Custody);
            }
            c.solvent = u32::try_from(i64::from(c.solvent) + i64::from(delta[i])).map_err(|_| Error::Custody)?;
            validate_cell(*c)?;
        }
        after.emitted = after.emitted.checked_add(emitted).ok_or(Error::Custody)?;
        let now = after.inventory();
        if now.nonvolatile != before.nonvolatile
            || now.initial_solvent != before.initial_solvent
            || before.retained_solvent != now.retained_solvent + emitted
            || now.initial_solvent != now.retained_solvent + now.emitted_solvent
        {
            return Err(Error::Custody);
        }
        Ok((after, receipt, faces))
    }
}
fn validate_cell(c: Cell) -> Result<(), Error> {
    if !(1..=MAX_WEIGHT).contains(&c.weight) {
        return Err(Error::Weight);
    }
    if c.nonvolatile != u32::from(c.weight) * u32::from(SOLID_PER_DEPTH)
        || c.solvent > u32::from(c.weight) * u32::from(ONE)
    {
        return Err(Error::Stock);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn amounts(p: &Profile) -> Vec<u32> {
        p.cells().iter().map(|c| c.solvent).collect()
    }
    fn rates(exponent: u8) -> Rates {
        Rates { wet: MAX_MOBILITY, dry: 0, exponent, surface: MAX_SURFACE }
    }

    #[test]
    fn native_drying_replay_reuses_owned_cells_and_final_faces_without_changing_the_old_stock_model() {
        let cells = (0..MAX_CELLS)
            .map(|i| {
                let weight = 1 + (i % usize::from(MAX_WEIGHT)) as u8;
                let nonvolatile = u32::from(weight) * u32::from(SOLID_PER_DEPTH);
                let solvent = if i % 5 == 0 {
                    u32::from(weight) * u32::from(ONE)
                } else if i % 7 == 0 {
                    0
                } else {
                    (301 + 733 * i as u32) % (u32::from(weight) * u32::from(ONE) + 1)
                };
                Cell { weight, nonvolatile, solvent }
            })
            .collect();
        let wide = Profile::from_stock(cells).unwrap();
        let seeds = [
            Profile::from_loading(&[1, 2], &[ONE, 0]).unwrap(),
            Profile::from_loading(&[8, 1, 3, 5], &[0, ONE, 623, 0]).unwrap(),
            Profile::from_loading(&[1, 8], &[0, 0]).unwrap(),
            Profile::from_loading(&[8, 1], &[ONE, ONE]).unwrap(),
            Profile::from_stock(vec![
                Cell { weight: 3, nonvolatile: 768, solvent: 1001 },
                Cell { weight: 1, nonvolatile: 256, solvent: 17 },
            ])
            .unwrap(),
            wide,
        ];
        let rate_cases = [
            Rates::default(),
            rates(0),
            Rates { surface: 0, ..rates(4) },
            Rates { dry: MAX_MOBILITY, exponent: 4, ..rates(0) },
            Rates { wet: 0, dry: 0, surface: 0, exponent: 4 },
            Rates { wet: 0, dry: 0, surface: MAX_SURFACE, exponent: 4 },
        ];
        for seed in &seeds {
            let pristine = seed.clone();
            for r in rate_cases {
                for feedback in [Feedback::Evolving, Feedback::FrozenSeed] {
                    for pulses in [0, 1, 2, 17, MAX_PULSES] {
                        let old = seed.former_allocating_replay(r, pulses, feedback).unwrap();
                        let current = seed.replay(r, pulses, feedback).unwrap();
                        assert_eq!(current, old);
                        assert_eq!(current.receipts.len(), usize::from(pulses));
                        assert_eq!(current.last_faces.len(), if pulses == 0 { 0 } else { seed.cells.len() - 1 });
                        if pulses == 0 {
                            assert_eq!(current.last_faces.capacity(), 0);
                        }
                        assert_eq!(seed, &pristine);
                    }
                }
            }
        }

        // Exercise the actual private step used by replay, not a parallel
        // proposed implementation. Both nonempty buffers retain their
        // original allocation throughout the maximum admitted replay.
        let seed = seeds.last().unwrap();
        let r = Rates::default();
        let mut working = seed.clone();
        let mut faces = Vec::with_capacity(working.cells.len() - 1);
        let ptr_cells = working.cells.as_ptr();
        let cap_cells = working.cells.capacity();
        let ptr_faces = faces.as_ptr();
        let cap_faces = faces.capacity();
        let mut mobility = seed.cells.iter().map(|&c| r.mobility(c)).collect::<Vec<_>>();
        let mut receipts = Vec::with_capacity(usize::from(MAX_PULSES));
        let mut former = seed.clone();
        for _ in 0..MAX_PULSES {
            let (next, former_receipt, former_faces) = former.step(r, &mobility).unwrap();
            let actual_receipt = working.step_replay_owned(r, &mobility, &mut faces).unwrap();
            assert_eq!(working, next);
            assert_eq!(faces, former_faces);
            assert_eq!(actual_receipt, former_receipt);
            assert_eq!((working.cells.as_ptr(), working.cells.capacity()), (ptr_cells, cap_cells));
            assert_eq!((faces.as_ptr(), faces.capacity()), (ptr_faces, cap_faces));
            receipts.push(actual_receipt);
            former = next;
            for (m, &c) in mobility.iter_mut().zip(&working.cells) {
                *m = r.mobility(c);
            }
        }
        let retained = Study { after: working, receipts, last_faces: faces, next_mobility: mobility };
        let actual = seed.replay(r, MAX_PULSES, Feedback::Evolving).unwrap();
        assert_eq!(retained, actual);

        let seed = &seeds[0];
        let bad_rates = Rates { wet: MAX_MOBILITY + 1, ..r };
        assert_eq!(seed.replay(bad_rates, MAX_PULSES + 1, Feedback::Evolving), Err(Error::Rates));
        assert_eq!(seed.replay(r, MAX_PULSES + 1, Feedback::FrozenSeed), Err(Error::Pulses));

        // Internally inconsistent ledger witnesses are not admissible
        // public construction. They prove a refused private update cannot
        // mutate the borrowed source or return an incomplete report.
        let mut bad = seed.clone();
        bad.initial_solvent += 1;
        let prior = bad.clone();
        assert_eq!(bad.former_allocating_replay(r, 1, Feedback::Evolving), Err(Error::Custody));
        assert_eq!(bad.replay(r, 1, Feedback::Evolving), Err(Error::Custody));
        assert_eq!(bad, prior);
        bad = seed.clone();
        bad.emitted = u32::MAX;
        let prior = bad.clone();
        assert_eq!(bad.former_allocating_replay(r, 1, Feedback::FrozenSeed), Err(Error::Custody));
        assert_eq!(bad.replay(r, 1, Feedback::FrozenSeed), Err(Error::Custody));
        assert_eq!(bad, prior);
    }

    #[test]
    fn exact_surface_loss_and_causal_weighted_depth_diffusion() {
        let seed = Profile::from_loading(&[1, 2, 3], &[0, 600, 0]).unwrap();
        let a = seed.replay(rates(0), 1, Feedback::Evolving).unwrap();
        // Two unequal faces transport 100 and 60 from the same old middle
        // cell. Old dry surface cannot emit incoming solvent immediately.
        assert_eq!(amounts(&a.after), [100, 1040, 60]);
        assert_eq!(a.receipts[0], Receipt { emitted: 0, toward_backing: 60, toward_surface: 100, moving_faces: 2 });
        assert_eq!(a.after.inventory(), seed.inventory());
        let b = seed.replay(rates(0), 2, Feedback::Evolving).unwrap();
        assert_eq!(b.receipts[1].emitted, 25);
        assert_eq!(b.after.inventory().emitted_solvent, 25);
        let deep = Profile::from_loading(&[1, 1, 1], &[0, 0, 800]).unwrap();
        let first = deep.replay(rates(0), 1, Feedback::Evolving).unwrap();
        assert_eq!(amounts(&first.after), [0, 200, 600]);
        let second = deep.replay(rates(0), 2, Feedback::Evolving).unwrap();
        assert_eq!(second.after.inventory().emitted_solvent, 0);
        assert_eq!(amounts(&second.after), [50, 250, 500]);
        let third = deep.replay(rates(0), 3, Feedback::Evolving).unwrap();
        assert_eq!(third.receipts[2].emitted, 12);
    }

    #[test]
    fn evolving_concentration_barrier_vs_frozen_seed_has_same_initial_mobility_and_first_pulse() {
        let seed = Profile::from_loading(&[1, 1, 1, 1], &[768; 4]).unwrap();
        let r = rates(2);
        assert_eq!(r.mobility(seed.cells()[0]), 144);
        let a = seed.replay(r, 1, Feedback::Evolving).unwrap();
        let f = seed.replay(r, 1, Feedback::FrozenSeed).unwrap();
        assert_eq!(a.after, f.after);
        assert_eq!(a.last_faces, f.last_faces);
        assert_eq!(a.receipts, f.receipts);
        assert_eq!(amounts(&a.after), [576, 768, 768, 768]);
        assert_eq!(a.next_mobility[0], 122);
        assert_eq!(f.next_mobility, [144; 4]);
        let a = seed.replay(r, 12, Feedback::Evolving).unwrap();
        let f = seed.replay(r, 12, Feedback::FrozenSeed).unwrap();
        assert!(a.after.inventory().emitted_solvent < f.after.inventory().emitted_solvent);
        assert!(a.after.cells()[3].solvent > f.after.cells()[3].solvent);
        assert_eq!(a.after.inventory().nonvolatile, f.after.inventory().nonvolatile);
        for r in [rates(0), Rates { dry: MAX_MOBILITY, ..rates(4) }] {
            assert_eq!(
                seed.replay(r, MAX_PULSES, Feedback::Evolving),
                seed.replay(r, MAX_PULSES, Feedback::FrozenSeed)
            );
        }
    }

    #[test]
    fn exact_closed_boundary_zero_mobility_dry_floor_and_contiguous_indicator() {
        let seed = Profile::from_loading(&[2, 1, 4], &[300, 600, 0]).unwrap();
        let closed = Rates { surface: 0, ..rates(0) };
        let a = seed.replay(closed, 12, Feedback::Evolving).unwrap();
        assert_eq!(a.after.inventory(), seed.inventory());
        assert_ne!(a.after, seed);
        assert_eq!(seed.low_solvent_surface(640), Ok((1, 2)));
        assert_eq!(seed.low_solvent_surface(1024), Ok((3, 7)));
        assert_eq!(seed.low_solvent_surface(0), Ok((0, 0)));
        let dry = Profile::from_loading(&[1, 2], &[0, 800]).unwrap();
        let blocked = dry.replay(rates(2), 12, Feedback::Evolving).unwrap();
        assert_eq!(blocked.after, dry, "a deliberately zero dry floor can fully block diffusion");
        let permeable = dry.replay(Rates { dry: MAX_MOBILITY, ..rates(2) }, 1, Feedback::Evolving).unwrap();
        assert!(permeable.after.cells()[0].solvent > 0);
        assert_eq!(permeable.after.inventory().emitted_solvent, 0);
        let zero = Rates { wet: 0, dry: 0, surface: 0, exponent: 4 };
        assert_eq!(seed.replay(zero, MAX_PULSES, Feedback::Evolving).unwrap().after, seed);
        let only_surface = Rates { surface: MAX_SURFACE, ..zero };
        let one = seed.replay(only_surface, 1, Feedback::Evolving).unwrap();
        assert_eq!(amounts(&one.after), [525, 600, 0]);
        assert_eq!(one.after.inventory().emitted_solvent, 75);
        let all_dry = Profile::from_loading(&[8; 2], &[0; 2]).unwrap();
        assert_eq!(all_dry.replay(rates(2), MAX_PULSES, Feedback::Evolving).unwrap().after, all_dry);
    }

    #[test]
    fn invalid_admission_and_fractional_loading_do_not_round_away_mass() {
        assert_eq!(Profile::from_loading(&[1], &[0]), Err(Error::Extent));
        assert_eq!(Profile::from_loading(&[1, 1], &[0]), Err(Error::Extent));
        assert_eq!(Profile::from_loading(&[0, 1], &[0, 0]), Err(Error::Weight));
        assert_eq!(Profile::from_loading(&[9, 1], &[0, 0]), Err(Error::Weight));
        assert_eq!(Profile::from_loading(&[1, 1], &[0, ONE + 1]), Err(Error::Stock));
        assert_eq!(Profile::from_stock(vec![Cell { weight: 1, nonvolatile: 0, solvent: 0 }; 2]), Err(Error::Stock));
        let seed = Profile::from_stock(vec![
            Cell { weight: 3, nonvolatile: 768, solvent: 1001 },
            Cell { weight: 1, nonvolatile: 256, solvent: 0 },
        ])
        .unwrap();
        assert_eq!(seed.inventory().retained_solvent, 1001);
        let a = seed.replay(Rates { surface: 0, ..rates(0) }, 1, Feedback::Evolving).unwrap();
        assert_eq!(amounts(&a.after), [960, 41]);
        assert_eq!(a.after.inventory(), seed.inventory());
        assert_eq!(seed.replay(rates(0), MAX_PULSES + 1, Feedback::Evolving), Err(Error::Pulses));
        for r in [
            Rates { wet: MAX_MOBILITY + 1, ..rates(0) },
            Rates { dry: MAX_MOBILITY + 1, ..rates(0) },
            Rates { exponent: MAX_EXPONENT + 1, ..rates(0) },
            Rates { surface: MAX_SURFACE + 1, ..rates(0) },
        ] {
            assert_eq!(seed.replay(r, 0, Feedback::FrozenSeed), Err(Error::Rates));
        }
        assert_eq!(seed.low_solvent_surface(ONE + 1), Err(Error::Rates));
    }

    #[test]
    fn seeded_weighted_fields_conserve_both_stocks_and_respect_old_cell_capacity() {
        let mut rng = 0x31c9_d0a5u32;
        let mut draw = |max: u32| {
            rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
            rng % (max + 1)
        };
        for _ in 0..900 {
            let n = 2 + draw(MAX_CELLS as u32 - 2) as usize;
            let cells = (0..n)
                .map(|_| {
                    let weight = 1 + draw(u32::from(MAX_WEIGHT) - 1) as u8;
                    Cell {
                        weight,
                        nonvolatile: u32::from(weight) * u32::from(SOLID_PER_DEPTH),
                        solvent: draw(u32::from(weight) * u32::from(ONE)),
                    }
                })
                .collect();
            let seed = Profile::from_stock(cells).unwrap();
            let wet = draw(u32::from(MAX_MOBILITY)) as u16;
            let r = Rates {
                wet,
                dry: draw(u32::from(wet)) as u16,
                exponent: draw(u32::from(MAX_EXPONENT)) as u8,
                surface: draw(u32::from(MAX_SURFACE)) as u16,
            };
            let initial = seed.inventory();
            for r in [r, Rates { surface: 0, ..r }] {
                for feedback in [Feedback::Evolving, Feedback::FrozenSeed] {
                    let mut old = seed.clone();
                    let mut mobility = old.cells().iter().map(|&c| r.mobility(c)).collect::<Vec<_>>();
                    for pulses in 1..=4 {
                        let (after, rec, faces) = old.step(r, &mobility).unwrap();
                        let mut out = [0u32; MAX_CELLS];
                        let mut input = [0u32; MAX_CELLS];
                        out[0] = rec.emitted;
                        for (i, f) in faces.iter().enumerate() {
                            let q = f.transferred.unsigned_abs();
                            if f.transferred >= 0 {
                                out[i] += q;
                                input[i + 1] += q;
                            } else {
                                input[i] += q;
                                out[i + 1] += q;
                            }
                        }
                        let inv = after.inventory();
                        assert_eq!(initial.nonvolatile, inv.nonvolatile);
                        assert_eq!(initial.initial_solvent, inv.retained_solvent + inv.emitted_solvent);
                        assert_eq!(inv.emitted_solvent, old.emitted + rec.emitted);
                        let extrema = |a: &Cell, b: &Cell| {
                            (a.solvent * u32::from(b.weight)).cmp(&(b.solvent * u32::from(a.weight)))
                        };
                        let lo = old.cells().iter().min_by(|a, b| extrema(a, b)).unwrap();
                        let hi = old.cells().iter().max_by(|a, b| extrema(a, b)).unwrap();
                        for (i, (a, b)) in old.cells().iter().zip(after.cells()).enumerate() {
                            assert_eq!((a.weight, a.nonvolatile), (b.weight, b.nonvolatile));
                            assert!(out[i] <= a.solvent);
                            assert!(input[i] <= u32::from(a.weight) * u32::from(ONE) - a.solvent);
                            assert_eq!(a.solvent + input[i] - out[i], b.solvent);
                            if r.surface == 0 {
                                // Exact weighted maximum principle: comparisons
                                // by cross product, not display rounding.
                                assert!(b.solvent * u32::from(lo.weight) >= lo.solvent * u32::from(b.weight));
                                assert!(b.solvent * u32::from(hi.weight) <= hi.solvent * u32::from(b.weight));
                            }
                        }
                        if feedback == Feedback::Evolving {
                            for (m, &c) in mobility.iter_mut().zip(after.cells()) {
                                *m = r.mobility(c);
                            }
                        }
                        let replay = seed.replay(r, pulses, feedback).unwrap();
                        assert_eq!(replay.after, after);
                        assert_eq!(replay.receipts.last(), Some(&rec));
                        assert_eq!(replay.last_faces, faces);
                        assert_eq!(replay.next_mobility, mobility);
                        old = after;
                    }
                }
            }
        }
    }
}
