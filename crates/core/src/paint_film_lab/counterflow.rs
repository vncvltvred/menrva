//! Detached one-pulse four-compartment flow and nonvolatile tracer ledger.
//! Evaporation-driven reference replenishment and a prescribed closed
//! circulation superpose on signed faces. No solved Marangoni velocity,
//! wetting, real pigment deposition, canvas, or physical time owner.
use std::fmt;

pub const ONE: u32 = 1024;
pub const MAX_EVAP: u32 = 256;
pub const MAX_CIRCULATION: i32 = 512;
/// Inner upper, rim upper, inner lower, rim lower; common π omitted.
pub const AREAS: [u32; 4] = [1, 3, 1, 3];
/// Upper radial, lower radial, inner downward, rim downward. A positive
/// face is oriented from its first cell to its second.
pub const FACES: [(usize, usize); 4] = [(0, 1), (2, 3), (0, 2), (1, 3)];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Branch {
    Reference,
    Circulation,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Input,
    Donor { branch: Branch, cell: usize },
    Receiver { branch: Branch, cell: usize },
    Dry { branch: Branch, cell: usize },
    Custody,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Input => f.write_str("Virtual flow ledger input outside bounded range"), // i18n: literal — localized by the view.
            Self::Donor { branch, cell } => write!(f, "{branch:?} old solvent insufficient in cell {cell}"),
            Self::Receiver { branch, cell } => {
                write!(f, "{branch:?} old recipient headroom insufficient in cell {cell}")
            }
            Self::Dry { branch, cell } => write!(f, "{branch:?} cell {cell} would leave positive wet-stock model"),
            Self::Custody => f.write_str("Virtual flow ledger custody mismatch"), // i18n: literal — localized by the view.
        }
    }
}
impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Input {
    /// Same initial solvent height per unit area in each of two depth
    /// compartments, not physical length or a fitted droplet profile.
    pub height: u32,
    /// Solvent loss demand per projected area in the upper layer only.
    pub evaporation_base: u32,
    pub evaporation_rim_extra: u32,
    /// Fraction of nonnegative reference replenishment allocated to the
    /// upper radial face, in Q10. Remaining units go along the lower face.
    pub upper_share: u32,
    /// Signed prescribed volume around the four-cell closed loop.
    /// Positive: surface inward, lower outward, inner down, rim up.
    pub circulation: i32,
    /// Independent authored nonvolatile tracer stock per 1024 solvent
    /// units in upper/lower compartments. Actual seed is floored.
    pub tracer_ratio: [u32; 2],
}
impl Default for Input {
    fn default() -> Self {
        Self {
            height: 512,
            evaporation_base: 0,
            evaporation_rim_extra: 128,
            upper_share: 512,
            circulation: 96,
            tracer_ratio: [512, 128],
        }
    }
}
impl Input {
    fn validate(self) -> Result<(), Error> {
        if !(1..=ONE).contains(&self.height)
            || self.evaporation_base > MAX_EVAP
            || self.evaporation_rim_extra > MAX_EVAP
            || self.upper_share > ONE
            || !(-MAX_CIRCULATION..=MAX_CIRCULATION).contains(&self.circulation)
            || self.tracer_ratio.iter().any(|&x| x > ONE)
        {
            return Err(Error::Input);
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    pub solvent: u32,
    pub tracer: u32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Pulse {
    pub faces: [i32; 4],
    pub tracer_faces: [i32; 4],
    pub after: [Cell; 4],
}
impl Pulse {
    pub fn net_radial_solvent(self) -> i32 {
        self.faces[0] + self.faces[1]
    }
    pub fn net_radial_tracer(self) -> i32 {
        self.tracer_faces[0] + self.tracer_faces[1]
    }
    pub fn inventory(self) -> Cell {
        inventory(self.after)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Comparison {
    pub input: Input,
    pub initial: [Cell; 4],
    pub evaporation: [u32; 4],
    pub replenishment: u32,
    pub reference: Pulse,
    pub circulation: Pulse,
}
impl Comparison {
    pub fn initial_inventory(self) -> Cell {
        inventory(self.initial)
    }
}
fn inventory(cells: [Cell; 4]) -> Cell {
    cells
        .into_iter()
        .fold(Cell::default(), |total, c| Cell { solvent: total.solvent + c.solvent, tracer: total.tracer + c.tracer })
}
fn oriented((low, high): (usize, usize), signed: i32) -> (usize, usize, u32) {
    if signed < 0 { (high, low, signed.unsigned_abs()) } else { (low, high, signed.unsigned_abs()) }
}

fn pulse(initial: [Cell; 4], evaporation: [u32; 4], faces: [i32; 4], branch: Branch) -> Result<Pulse, Error> {
    let mut outgoing = [0u32; 4];
    let mut incoming = [0u32; 4];
    for (face, q) in FACES.into_iter().zip(faces) {
        let (donor, receptor, amount) = oriented(face, q);
        *outgoing.get_mut(donor).ok_or(Error::Custody)? += amount;
        *incoming.get_mut(receptor).ok_or(Error::Custody)? += amount;
    }
    // Reject the WHOLE pulse rather than clip a single edge and destroy
    // the circulation's zero-divergence constraint. Reserve evaporation
    // and all outgoing stock from the original cells. No new receiving
    // room from an outgoing face, or re-donation of an incoming face.
    let mut after = [Cell::default(); 4];
    for (i, (&cell, result)) in initial.iter().zip(&mut after).enumerate() {
        let loss = *evaporation.get(i).ok_or(Error::Custody)?;
        let out = *outgoing.get(i).ok_or(Error::Custody)?;
        let inc = *incoming.get(i).ok_or(Error::Custody)?;
        let area = *AREAS.get(i).ok_or(Error::Custody)?;
        if loss + out > cell.solvent {
            return Err(Error::Donor { branch, cell: i });
        }
        if inc > area * ONE - cell.solvent {
            return Err(Error::Receiver { branch, cell: i });
        }
        let solvent = cell.solvent - loss - out + inc;
        if solvent == 0 {
            return Err(Error::Dry { branch, cell: i });
        }
        *result = Cell { solvent, tracer: cell.tracer };
    }
    let mut tracer_faces = [0i32; 4];
    // At most 8192 admitted original solvent/tracer units total; every
    // face product fits u32. Advection samples *old* donor stock ratios
    // and one net flow on each face, never opposing gross offers. Since
    // all outgoing liquid <= original solvent, all floored tracer debits
    // <= original tracer. Fresh arrivals cannot augment a debit.
    for ((face, q), tracer_face) in FACES.into_iter().zip(faces).zip(&mut tracer_faces) {
        let (donor, receptor, amount) = oriented(face, q);
        let old_donor = initial.get(donor).ok_or(Error::Custody)?;
        let tracer = old_donor.tracer * amount / old_donor.solvent;
        after.get_mut(donor).ok_or(Error::Custody)?.tracer -= tracer;
        after.get_mut(receptor).ok_or(Error::Custody)?.tracer += tracer;
        *tracer_face = if q < 0 { -(tracer as i32) } else { tracer as i32 };
    }
    let old = inventory(initial);
    let new = inventory(after);
    if new.solvent + evaporation.into_iter().sum::<u32>() != old.solvent || new.tracer != old.tracer {
        return Err(Error::Custody);
    }
    Ok(Pulse { faces, tracer_faces, after })
}

/// Same declared geometry and evaporation for both branches. The reference
/// mismatch is the inner disk's share of total evaporation (area 1/4)
/// minus its own actual declared loss, inspired by integrated continuity.
/// Positive circulation adds [-C,+C,+C,-C] to the four signed faces;
/// its divergence is zero in each cell. This is a prescribed flow ledger,
/// not a capillary/surface-tension constitutive prediction.
pub fn compare(input: Input) -> Result<Comparison, Error> {
    input.validate()?;
    let [upper_ratio, lower_ratio] = input.tracer_ratio;
    let mut initial = AREAS.map(|area| Cell { solvent: area * input.height, tracer: 0 });
    for (cell, ratio) in initial.iter_mut().zip([upper_ratio, upper_ratio, lower_ratio, lower_ratio]) {
        cell.tracer = cell.solvent * ratio / ONE;
    }
    let evaporation = [input.evaporation_base, 3 * (input.evaporation_base + input.evaporation_rim_extra), 0, 0];
    let replenishment = evaporation.into_iter().sum::<u32>() / 4 - evaporation[0];
    let upper = (replenishment * input.upper_share / ONE) as i32;
    let lower = replenishment as i32 - upper;
    let reference = pulse(initial, evaporation, [upper, lower, 0, 0], Branch::Reference)?;
    let c = input.circulation;
    let circulation = pulse(initial, evaporation, [upper - c, lower + c, c, -c], Branch::Circulation)?;
    if reference.net_radial_solvent() != replenishment as i32
        || circulation.net_radial_solvent() != replenishment as i32
        || reference.after.iter().zip(circulation.after).any(|(a, b)| a.solvent != b.solvent)
    {
        return Err(Error::Custody);
    }
    Ok(Comparison { input, initial, evaporation, replenishment, reference, circulation })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn counterflow_same_volume_opposite_radial_tracer_and_old_snapshot_custody() {
        let c = compare(Input::default()).unwrap();
        assert_eq!(c.initial.map(|s| s.solvent), [512, 1536, 512, 1536]);
        assert_eq!(c.initial.map(|s| s.tracer), [256, 768, 64, 192]);
        assert_eq!(c.evaporation, [0, 384, 0, 0]);
        assert_eq!(c.replenishment, 96);
        assert_eq!(c.reference.faces, [48, 48, 0, 0]);
        assert_eq!(c.circulation.faces, [-48, 144, 96, -96]);
        assert_eq!(c.reference.after.map(|s| s.solvent), [464, 1200, 464, 1584]);
        assert_eq!(c.reference.after.map(|s| s.solvent), c.circulation.after.map(|s| s.solvent));
        assert_eq!(c.reference.tracer_faces, [24, 6, 0, 0]);
        assert_eq!(c.circulation.tracer_faces, [-24, 18, 48, -12]);
        assert_eq!(c.reference.after.map(|s| s.tracer), [232, 792, 58, 198]);
        assert_eq!(c.circulation.after.map(|s| s.tracer), [232, 756, 94, 198]);
        assert_eq!((c.reference.net_radial_tracer(), c.circulation.net_radial_tracer()), (30, -6));
        assert_eq!(c.initial_inventory(), Cell { solvent: 4096, tracer: 1280 });
        assert_eq!(c.reference.inventory(), Cell { solvent: 3712, tracer: 1280 });
        assert_eq!(c.circulation.inventory(), c.reference.inventory());
    }
    #[test]
    fn counterflow_equal_concentration_reversed_depth_and_closed_loop_controls() {
        let input = Input::default();
        let reversed = compare(Input { tracer_ratio: [128, 512], ..input }).unwrap();
        assert_eq!((reversed.reference.net_radial_tracer(), reversed.circulation.net_radial_tracer()), (30, 66));
        let uniform = compare(Input { tracer_ratio: [256, 256], ..input }).unwrap();
        assert_eq!((uniform.reference.net_radial_tracer(), uniform.circulation.net_radial_tracer()), (24, 24));
        let reversed_loop = compare(Input { circulation: -96, ..input }).unwrap();
        assert_eq!(reversed_loop.circulation.faces, [144, -48, -96, 96]);
        assert_eq!(reversed_loop.circulation.net_radial_tracer(), 66);
        let no_loop = compare(Input { circulation: 0, ..input }).unwrap();
        assert_eq!(no_loop.reference, no_loop.circulation);
        let lossless = compare(Input { evaporation_rim_extra: 0, ..input }).unwrap();
        assert_eq!(lossless.reference.faces, [0; 4]);
        assert_eq!(lossless.circulation.faces, [-96, 96, 96, -96]);
        assert_eq!(lossless.circulation.inventory(), lossless.initial_inventory());
        assert_eq!(lossless.circulation.net_radial_tracer(), -36);
        assert_eq!(lossless.circulation.after.map(|s| s.solvent), lossless.initial.map(|s| s.solvent));
    }
    #[test]
    fn counterflow_rejects_inseparable_loop_without_new_donor_or_headroom() {
        let input = Input::default();
        assert_eq!(
            compare(Input { circulation: 512, ..input }),
            Err(Error::Donor { branch: Branch::Circulation, cell: 2 })
        );
        assert_eq!(
            compare(Input { height: ONE, ..input }),
            Err(Error::Receiver { branch: Branch::Reference, cell: 1 })
        );
        assert_eq!(
            compare(Input { height: 1, evaporation_base: 1, evaporation_rim_extra: 0, circulation: 0, ..input }),
            Err(Error::Dry { branch: Branch::Reference, cell: 0 })
        );
        assert_eq!(compare(Input { upper_share: 1025, ..input }), Err(Error::Input));
        assert_eq!(compare(Input { circulation: i32::MIN, ..input }), Err(Error::Input));
        let full = compare(Input { height: ONE, evaporation_rim_extra: 0, circulation: 0, ..input }).unwrap();
        assert_eq!(full.reference.after, full.initial);
        assert_eq!(full.circulation.after, full.initial);
    }
}
