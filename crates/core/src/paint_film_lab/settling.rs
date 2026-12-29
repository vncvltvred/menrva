//! Detached virtual pigment/carrier storage column. Each equal-volume cell
//! holds two explicit stocks; pigment crossing a face displaces exactly the
//! same carrier volume in the opposite direction. No live material, paint
//! formulation, calibrated time, chemistry, renderer or canvas is reachable.
use std::fmt;

pub const ONE: u16 = 1024;
pub const MAX_CELLS: usize = 64;
pub const MAX_PULSES: u16 = 256;
pub const MAX_DIFFUSION: u16 = ONE / 2;
pub const MAX_HINDRANCE: u8 = 4;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Extent,
    Pattern,
    Packing,
    Stock,
    Rates,
    Pulses,
    Custody,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Extent => "Virtual column must contain 2–64 equal-volume cells", // i18n: literal
            Self::Pattern => "Virtual band must be at least one cell and shorter than the column", // i18n: literal
            Self::Packing => "Virtual pigment packing cap must be in 0–1024",      // i18n: literal
            Self::Stock => "Cell must have 1024 total stock units and pigment within its packing cap", // i18n: literal
            Self::Rates => "Virtual response rates outside their bounded ranges",  // i18n: literal
            Self::Pulses => "Virtual replay exceeds 256 pulses",                   // i18n: literal
            Self::Custody => "Virtual pigment or carrier conservation failed",     // i18n: literal
        })
    }
}
impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rates {
    /// Fraction of donor pigment requested downward, before hindrance.
    pub settling: u16,
    /// Integer exponent of the virtual concentration-hindrance factor.
    /// Zero is an intentionally unhindered control, not a measured law.
    pub hindrance: u8,
    /// Optional symmetric concentration-gradient exchange. Bounded at
    /// half the stock scale so diffusion alone is a maximum-principle map.
    pub diffusion: u16,
}
impl Default for Rates {
    fn default() -> Self {
        Self { settling: ONE / 2, hindrance: 2, diffusion: ONE / 8 }
    }
}
impl Rates {
    pub fn validate(self) -> Result<(), Error> {
        if self.settling > ONE || self.hindrance > MAX_HINDRANCE || self.diffusion > MAX_DIFFUSION {
            return Err(Error::Rates);
        }
        Ok(())
    }
    pub fn without_diffusion(self) -> Self {
        Self { diffusion: 0, ..self }
    }
    // Discrete R–Z-inspired shape, not its measured exponent or velocity:
    // floor(p * (settling / Q) * ((Q - p) / Q)^n).
    // Bounds give numerator <= 2^60 and denominator <= 2^50.
    fn settling_offer(self, pigment: u16) -> u32 {
        let q = u64::from(ONE);
        let p = u64::from(pigment);
        let n = u32::from(self.hindrance);
        (p * u64::from(self.settling) * (q - p).pow(n) / q.pow(n + 1)) as u32
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    pub pigment: u16,
    pub carrier: u16,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Inventory {
    pub pigment: u32,
    pub carrier: u32,
}
/// Positive signed face exchange means pigment moves down the column
/// (towards increasing cell index), with equal carrier exchange upward.
/// Mechanism offers are combined before shared-stock admission, so
/// accepted exchange is not attributed to independent mechanisms.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Face {
    pub settling_offer: u32,
    pub diffusion_offer: i32,
    pub accepted: i32,
}
impl Face {
    pub fn net_offer(self) -> i32 {
        self.settling_offer as i32 + self.diffusion_offer
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PulseReceipt {
    pub settling_offered: u32,
    pub diffusion_offered: u32,
    pub net_offered: u32,
    pub down: u32,
    pub up: u32,
    pub moving_faces: u16,
}
impl PulseReceipt {
    pub fn moved(self) -> u32 {
        self.down + self.up
    }
    pub fn opposed_offers(self) -> u32 {
        self.settling_offered + self.diffusion_offered - self.net_offered
    }
    pub fn restrained(self) -> u32 {
        self.net_offered - self.moved()
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Study {
    pub after: Column,
    pub receipts: Vec<PulseReceipt>,
    pub last_faces: Vec<Face>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Column {
    packing: u16,
    cells: Vec<Cell>,
}
impl Column {
    /// Admission is exact, not a clamped or renormalized material load.
    pub fn new(packing: u16, cells: Vec<Cell>) -> Result<Self, Error> {
        if !(2..=MAX_CELLS).contains(&cells.len()) {
            return Err(Error::Extent);
        }
        if packing > ONE {
            return Err(Error::Packing);
        }
        for c in &cells {
            if c.pigment > packing || u32::from(c.pigment) + u32::from(c.carrier) != u32::from(ONE) {
                return Err(Error::Stock);
            }
        }
        Ok(Self { packing, cells })
    }
    pub fn from_pigment(packing: u16, pigment: &[u16]) -> Result<Self, Error> {
        if !(2..=MAX_CELLS).contains(&pigment.len()) {
            return Err(Error::Extent);
        }
        if packing > ONE {
            return Err(Error::Packing);
        }
        if pigment.iter().any(|&p| p > packing) {
            return Err(Error::Stock);
        }
        Self::new(packing, pigment.iter().map(|&p| Cell { pigment: p, carrier: ONE - p }).collect())
    }
    pub fn packing(&self) -> u16 {
        self.packing
    }
    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }
    pub fn inventory(&self) -> Inventory {
        let mut stock = Inventory::default();
        for c in &self.cells {
            stock.pigment += u32::from(c.pigment);
            stock.carrier += u32::from(c.carrier);
        }
        stock
    }
    /// Exact pigment stock times zero-based depth index. A one-cell
    /// downward transfer increases this moment by its accepted stock.
    pub fn pigment_moment(&self) -> u64 {
        self.cells.iter().enumerate().map(|(i, c)| i as u64 * u64::from(c.pigment)).sum()
    }
    /// Average center of pigment stock in virtual cell-depth units.
    /// None for an all-carrier column. No physical length is implied.
    pub fn mean_depth(&self) -> Option<f64> {
        let stock = self.inventory().pigment;
        (stock > 0).then(|| self.pigment_moment() as f64 / f64::from(stock) + 0.5)
    }

    pub fn replay(&self, rates: Rates, pulses: u16) -> Result<Study, Error> {
        rates.validate()?;
        if pulses > MAX_PULSES {
            return Err(Error::Pulses);
        }
        let mut after = self.clone();
        let mut receipts = Vec::with_capacity(usize::from(pulses));
        let mut last_faces = Vec::new();
        for _ in 0..pulses {
            let (next, receipt, faces) = after.step(rates)?;
            after = next;
            receipts.push(receipt);
            last_faces = faces;
        }
        Ok(Study { after, receipts, last_faces })
    }

    pub fn step(&self, rates: Rates) -> Result<(Self, PulseReceipt, Vec<Face>), Error> {
        rates.validate()?;
        let mut outgoing = [0u32; MAX_CELLS];
        let mut incoming = [0u32; MAX_CELLS];
        let mut receipt = PulseReceipt::default();
        let mut faces = Vec::with_capacity(self.cells.len() - 1);
        for (i, pair) in self.cells.windows(2).enumerate() {
            let [upper, lower] = pair else { return Err(Error::Custody) };
            let p = upper.pigment;
            let r = lower.pigment;
            // Signed integer division truncates toward zero on both sides,
            // so reversed gradients give exactly reversed diffusion offers.
            let diffusion = (i32::from(p) - i32::from(r)) * i32::from(rates.diffusion) / i32::from(ONE);
            let face = Face { settling_offer: rates.settling_offer(p), diffusion_offer: diffusion, accepted: 0 };
            let net = face.net_offer();
            let amount = net.unsigned_abs();
            receipt.settling_offered += face.settling_offer;
            receipt.diffusion_offered += diffusion.unsigned_abs();
            receipt.net_offered += amount;
            if net != 0 {
                let (donor, receiver) = endpoints(i, net);
                *outgoing.get_mut(donor).ok_or(Error::Custody)? += amount;
                *incoming.get_mut(receiver).ok_or(Error::Custody)? += amount;
            }
            faces.push(face);
        }

        // All faces are offered from the immutable old stocks. In
        // particular, pigment arriving from above cannot be used below
        // in the same pulse. Old recipient space cannot be freed by
        // another simultaneous face. Both ends apply one conservative
        // proportional quota, rounded down without redistribution.
        let mut pigment_delta = [0i32; MAX_CELLS];
        let mut carrier_delta = [0i32; MAX_CELLS];
        for (i, face) in faces.iter_mut().enumerate() {
            let net = face.net_offer();
            if net == 0 {
                continue;
            }
            let amount = net.unsigned_abs();
            let (d, r) = endpoints(i, net);
            let from = self.cells.get(d).ok_or(Error::Custody)?;
            let to = self.cells.get(r).ok_or(Error::Custody)?;
            let donor = u32::from(from.pigment).min(u32::from(ONE - from.carrier));
            let receiver = u32::from(self.packing - to.pigment).min(u32::from(to.carrier));
            let accepted = amount
                .min(amount * donor / *outgoing.get(d).ok_or(Error::Custody)?)
                .min(amount * receiver / *incoming.get(r).ok_or(Error::Custody)?);
            face.accepted = if net > 0 { accepted as i32 } else { -(accepted as i32) };
            *pigment_delta.get_mut(d).ok_or(Error::Custody)? -= accepted as i32;
            *pigment_delta.get_mut(r).ok_or(Error::Custody)? += accepted as i32;
            *carrier_delta.get_mut(d).ok_or(Error::Custody)? += accepted as i32;
            *carrier_delta.get_mut(r).ok_or(Error::Custody)? -= accepted as i32;
            if net > 0 {
                receipt.down += accepted;
            } else {
                receipt.up += accepted;
            }
            receipt.moving_faces += (accepted > 0) as u16;
        }
        let mut cells = Vec::with_capacity(self.cells.len());
        for (i, c) in self.cells.iter().enumerate() {
            // Keep both transported stocks, not an overwritten carrier
            // inferred from a newly clamped pigment fraction.
            cells.push(Cell {
                pigment: u16::try_from(i32::from(c.pigment) + *pigment_delta.get(i).ok_or(Error::Custody)?)
                    .map_err(|_| Error::Custody)?,
                carrier: u16::try_from(i32::from(c.carrier) + *carrier_delta.get(i).ok_or(Error::Custody)?)
                    .map_err(|_| Error::Custody)?,
            });
        }
        let after = Self::new(self.packing, cells)?;
        let expected_moment = self.pigment_moment() as i64 + i64::from(receipt.down) - i64::from(receipt.up);
        if after.inventory() != self.inventory() || after.pigment_moment() as i64 != expected_moment {
            return Err(Error::Custody);
        }
        Ok((after, receipt, faces))
    }
}
fn endpoints(i: usize, sign: i32) -> (usize, usize) {
    if sign > 0 { (i, i + 1) } else { (i + 1, i) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pigment(c: &Column) -> Vec<u16> {
        c.cells().iter().map(|c| c.pigment).collect()
    }
    fn full() -> Rates {
        Rates { settling: ONE, hindrance: 0, diffusion: 0 }
    }

    #[test]
    fn exact_downward_exchange_no_relay_or_reuse_of_freed_space() {
        let seed = Column::from_pigment(300, &[200, 300, 0]).unwrap();
        let (first, receipt, faces) = seed.step(full()).unwrap();
        assert_eq!(pigment(&first), [200, 0, 300]);
        assert_eq!(first.cells()[1].carrier, ONE);
        assert_eq!(faces.iter().map(|f| f.accepted).collect::<Vec<_>>(), [0, 300]);
        assert_eq!(receipt.down, 300);
        assert_eq!(receipt.restrained(), 200);
        assert_eq!(first.inventory(), seed.inventory());
        let second = first.step(full()).unwrap().0;
        assert_eq!(pigment(&second), [0, 200, 300]);
        let top = Column::from_pigment(ONE, &[300, 0, 0]).unwrap();
        let one = top.step(full()).unwrap().0;
        assert_eq!(pigment(&one), [0, 300, 0]);
        assert_eq!(one.cells()[0].carrier, ONE);
        assert_eq!(one.cells()[2].carrier, ONE);
        assert_eq!(pigment(&one.step(full()).unwrap().0), [0, 0, 300]);
    }

    #[test]
    fn shared_old_donor_receiver_quotas_and_opposed_offers() {
        let conflict = Rates { diffusion: MAX_DIFFUSION, ..full() };
        let center = Column::from_pigment(ONE, &[0, ONE, 0]).unwrap();
        let (moved, r, f) = center.step(conflict).unwrap();
        assert_eq!(f.iter().map(|f| f.net_offer()).collect::<Vec<_>>(), [-512, 1536]);
        assert_eq!(f.iter().map(|f| f.accepted).collect::<Vec<_>>(), [-256, 768]);
        assert_eq!(pigment(&moved), [256, 0, 768]);
        assert_eq!((r.down, r.up, r.restrained()), (768, 256, 1024));
        let both = Column::from_pigment(ONE, &[ONE, 0, ONE]).unwrap();
        let (moved, _, f) = both.step(conflict).unwrap();
        assert_eq!(f.iter().map(|f| f.accepted).collect::<Vec<_>>(), [768, -256]);
        assert_eq!(pigment(&moved), [256, ONE, 768]);
        let opposed = Column::from_pigment(ONE, &[256, 768]).unwrap();
        let (same, r, f) = opposed.step(conflict).unwrap();
        assert_eq!((f[0].settling_offer, f[0].diffusion_offer, f[0].accepted), (256, -256, 0));
        assert_eq!(r.opposed_offers(), 512);
        assert_eq!(same, opposed);
    }

    #[test]
    fn exact_virtual_hindrance_diffusion_only_and_zero_controls() {
        let half = Column::from_pigment(ONE, &[512, 0]).unwrap();
        assert_eq!(half.step(full()).unwrap().2[0].settling_offer, 512);
        for n in 0..=MAX_HINDRANCE {
            let rates = Rates { hindrance: n, ..full() };
            assert_eq!(half.step(rates).unwrap().2[0].settling_offer, 512 >> n);
        }
        let diffuse = Rates { settling: 0, diffusion: MAX_DIFFUSION, hindrance: 4 };
        let low = Column::from_pigment(ONE, &[0, 512]).unwrap();
        let (a, r, f) = low.step(diffuse).unwrap();
        assert_eq!(pigment(&a), [256, 256]);
        assert_eq!(r.up, 256);
        assert_eq!(f[0].accepted, -256);
        assert_eq!(a.step(diffuse).unwrap().0, a);
        let zero = Rates { settling: 0, diffusion: 0, hindrance: 4 };
        assert_eq!(half.replay(zero, MAX_PULSES).unwrap().after, half);
        let clear = Column::from_pigment(0, &[0, 0, 0]).unwrap();
        assert_eq!(clear.mean_depth(), None);
        assert_eq!(clear.step(full()).unwrap().0, clear);
        let packed = Column::from_pigment(ONE, &[ONE, ONE]).unwrap();
        assert_eq!(packed.step(full()).unwrap().0, packed);
        let tiny = Column::from_pigment(ONE, &[1, 0]).unwrap();
        let (same, r, _) = tiny.step(Rates { settling: 1, ..full() }).unwrap();
        assert_eq!(same, tiny);
        assert_eq!(r.net_offered, 0);
    }

    #[test]
    fn invalid_admission_and_deterministic_bounded_replay() {
        assert_eq!(Column::from_pigment(ONE, &[0]), Err(Error::Extent));
        assert_eq!(Column::from_pigment(ONE, &[0; MAX_CELLS + 1]), Err(Error::Extent));
        assert_eq!(Column::from_pigment(ONE + 1, &[0, 0]), Err(Error::Packing));
        assert_eq!(Column::from_pigment(5, &[0, 6]), Err(Error::Stock));
        assert_eq!(Column::new(ONE, vec![Cell { pigment: 0, carrier: 0 }; 2]), Err(Error::Stock));
        let seed = Column::from_pigment(800, &[300; MAX_CELLS]).unwrap();
        assert_eq!(seed.replay(Rates::default(), MAX_PULSES + 1), Err(Error::Pulses));
        for rates in [
            Rates { settling: ONE + 1, ..full() },
            Rates { hindrance: MAX_HINDRANCE + 1, ..full() },
            Rates { diffusion: MAX_DIFFUSION + 1, ..full() },
        ] {
            assert_eq!(seed.step(rates), Err(Error::Rates));
        }
        let long = seed.replay(Rates::default(), MAX_PULSES).unwrap();
        assert_eq!(long, seed.replay(Rates::default(), MAX_PULSES).unwrap());
        assert_eq!(long.after.inventory(), seed.inventory());
        assert!(seed.replay(Rates::default(), 0).unwrap().last_faces.is_empty());
    }

    #[test]
    fn seeded_profiles_exact_two_stock_custody_and_diffusion_maximum_principle() {
        let mut rng = 0x24e8_9d4cu32;
        let mut draw = |max: u32| {
            rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
            rng % (max + 1)
        };
        for _ in 0..1200 {
            let n = 2 + draw(MAX_CELLS as u32 - 2) as usize;
            let packing = draw(u32::from(ONE)) as u16;
            let values = (0..n).map(|_| draw(u32::from(packing)) as u16).collect::<Vec<_>>();
            let seed = Column::from_pigment(packing, &values).unwrap();
            let rates = Rates {
                settling: draw(u32::from(ONE)) as u16,
                hindrance: draw(u32::from(MAX_HINDRANCE)) as u8,
                diffusion: draw(u32::from(MAX_DIFFUSION)) as u16,
            };
            for r in [rates, rates.without_diffusion(), Rates { settling: 0, ..rates }] {
                let mut current = seed.clone();
                for _ in 0..4 {
                    let (after, receipt, faces) = current.step(r).unwrap();
                    assert_eq!(after.inventory(), current.inventory());
                    assert_eq!(after.inventory(), seed.inventory());
                    assert_eq!(after.packing(), packing);
                    let mut out = [0u32; MAX_CELLS];
                    let mut input = [0u32; MAX_CELLS];
                    for (i, face) in faces.iter().enumerate() {
                        if face.accepted != 0 {
                            assert_eq!(face.accepted.signum(), face.net_offer().signum());
                            assert!(face.accepted.unsigned_abs() <= face.net_offer().unsigned_abs());
                            let (d, t) = endpoints(i, face.accepted);
                            out[d] += face.accepted.unsigned_abs();
                            input[t] += face.accepted.unsigned_abs();
                        }
                    }
                    for (i, (old, new)) in current.cells().iter().zip(after.cells()).enumerate() {
                        assert!(out[i] <= u32::from(old.pigment));
                        assert!(input[i] <= u32::from(packing - old.pigment));
                        assert_eq!(u32::from(new.pigment) + u32::from(new.carrier), u32::from(ONE));
                        assert_eq!(
                            i64::from(new.pigment),
                            i64::from(old.pigment) + i64::from(input[i]) - i64::from(out[i])
                        );
                        assert_eq!(
                            i64::from(new.carrier),
                            i64::from(old.carrier) + i64::from(out[i]) - i64::from(input[i])
                        );
                    }
                    assert_eq!(
                        after.pigment_moment() as i64 - current.pigment_moment() as i64,
                        i64::from(receipt.down) - i64::from(receipt.up)
                    );
                    if r.diffusion == 0 {
                        assert_eq!(receipt.up, 0);
                        assert!(after.pigment_moment() >= current.pigment_moment());
                    }
                    if r.settling == 0 {
                        let lo = current.cells().iter().map(|c| c.pigment).min().unwrap();
                        let hi = current.cells().iter().map(|c| c.pigment).max().unwrap();
                        assert!(after.cells().iter().all(|c| (lo..=hi).contains(&c.pigment)));
                    }
                    current = after;
                }
            }
        }
    }
}
