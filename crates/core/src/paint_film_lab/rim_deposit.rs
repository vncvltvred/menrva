//! Detached annular evaporative redistribution experiment. A fixed
//! reference shape biases replenishment demands; actual accepted fluxes
//! are bounded, not a solved pinned meniscus or measured hydrodynamics.
//! Separate solvent, mobile pigment and immobilized deposit ledgers.
use std::fmt;

pub const ONE: u16 = 1024;
pub const MAX_HEIGHT: u16 = ONE;
pub const MAX_EVAPORATION: u16 = ONE / 4;
pub const MAX_CELLS: usize = 64;
pub const MAX_PULSES: u16 = 256;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Extent,
    Height,
    Concentration,
    Rates,
    Pulses,
    Custody,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Extent => "Virtual rim profile must contain 2–64 matching annuli", // i18n: literal
            Self::Height => "Virtual solvent height outside its bounded range",      // i18n: literal
            Self::Concentration => "Virtual mobile pigment ratio exceeds its retention cap", // i18n: literal
            Self::Rates => "Virtual evaporation or replenishment response outside its range", // i18n: literal
            Self::Pulses => "Virtual replay exceeds 256 pulses",                     // i18n: literal
            Self::Custody => "Virtual solvent or pigment stock conservation failed", // i18n: literal
        })
    }
}
impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rates {
    /// Uniform exposed-area loss demand, virtual volume per area per pulse.
    pub base: u16,
    /// Additional demand increasing linearly toward the rim. This is not
    /// the singular vapor diffusion solution of the source paper.
    pub edge: u16,
    /// Fraction of reference-shape mismatch requested as radial exchange.
    pub replenishment: u16,
}
impl Default for Rates {
    fn default() -> Self {
        Self { base: 12, edge: 32, replenishment: ONE }
    }
}
impl Rates {
    pub fn validate(self) -> Result<(), Error> {
        if self.base > MAX_EVAPORATION || self.edge > MAX_EVAPORATION || self.replenishment > ONE {
            return Err(Error::Rates);
        }
        Ok(())
    }
    pub fn without_replenishment(self) -> Self {
        Self { replenishment: 0, ..self }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    pub solvent: u32,
    pub mobile: u32,
    pub deposited: u32,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Inventory {
    pub initial_solvent: u32,
    pub retained_solvent: u32,
    pub emitted_solvent: u32,
    pub initial_pigment: u32,
    pub mobile_pigment: u32,
    pub deposited_pigment: u32,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Face {
    /// Positive means outward, negative toward center.
    pub reference_mismatch: i32,
    pub requested_solvent: i32,
    pub admitted_solvent: i32,
    pub admitted_pigment: i32,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Receipt {
    pub evaporated: u32,
    pub requested: u32,
    pub solvent_outward: u32,
    pub solvent_inward: u32,
    pub pigment_outward: u32,
    pub pigment_inward: u32,
    pub captured: u32,
}
impl Receipt {
    pub fn restrained(self) -> u32 {
        self.requested - self.solvent_outward - self.solvent_inward
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Study {
    pub after: Field,
    pub receipts: Vec<Receipt>,
    pub last_faces: Vec<Face>,
    pub last_evaporation: Vec<u32>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    cells: Vec<Cell>,
    reference: Vec<u32>,
    retention: u16,
    initial_solvent: u32,
    initial_pigment: u32,
    emitted: u32,
}
/// Area of annulus i (radii i and i+1, common pi omitted).
fn area(i: usize) -> u32 {
    2 * i as u32 + 1
}
impl Field {
    /// Load integer virtual height and pigment-to-solvent ratio per Q.
    /// The reference loss distribution is the volume of this immutable
    /// initial shape. No pigment starts above its local retention cap.
    pub fn from_profile(height: &[u16], concentration: &[u16], retention: u16) -> Result<Self, Error> {
        let n = height.len();
        if !(2..=MAX_CELLS).contains(&n) || concentration.len() != n {
            return Err(Error::Extent);
        }
        if retention > ONE || concentration.iter().any(|&p| p > retention) {
            return Err(Error::Concentration);
        }
        if height.iter().any(|&h| h > MAX_HEIGHT) {
            return Err(Error::Height);
        }
        let mut cells = Vec::with_capacity(n);
        let mut reference = Vec::with_capacity(n);
        for (i, (&h, &p)) in height.iter().zip(concentration).enumerate() {
            let solvent = area(i) * u32::from(h);
            let mobile = solvent * u32::from(p) / u32::from(ONE);
            cells.push(Cell { solvent, mobile, deposited: 0 });
            reference.push(solvent);
        }
        let initial_solvent = cells.iter().map(|c| c.solvent).sum();
        let initial_pigment = cells.iter().map(|c| c.mobile).sum();
        Ok(Self { cells, reference, retention, initial_solvent, initial_pigment, emitted: 0 })
    }
    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }
    pub fn reference(&self) -> &[u32] {
        &self.reference
    }
    pub fn annular_area(&self, i: usize) -> Option<u32> {
        (i < self.cells.len()).then(|| area(i))
    }
    pub fn total_area(&self) -> u32 {
        (self.cells.len() * self.cells.len()) as u32
    }
    pub fn retention(&self) -> u16 {
        self.retention
    }
    pub fn inventory(&self) -> Inventory {
        Inventory {
            initial_solvent: self.initial_solvent,
            retained_solvent: self.cells.iter().map(|c| c.solvent).sum(),
            emitted_solvent: self.emitted,
            initial_pigment: self.initial_pigment,
            mobile_pigment: self.cells.iter().map(|c| c.mobile).sum(),
            deposited_pigment: self.cells.iter().map(|c| c.deposited).sum(),
        }
    }
    /// Outer-most annulus's deposit per area divided by whole-footprint
    /// average deposit density. Undefined until any pigment is captured.
    pub fn rim_enrichment(&self) -> Option<f64> {
        let deposited = self.inventory().deposited_pigment;
        if deposited == 0 {
            return None;
        }
        let rim = self.cells.last()?.deposited;
        let rim_area = area(self.cells.len() - 1);
        Some(f64::from(rim) * f64::from(self.total_area()) / (f64::from(rim_area) * f64::from(deposited)))
    }
    pub fn replay(&self, rates: Rates, pulses: u16) -> Result<Study, Error> {
        rates.validate()?;
        if pulses > MAX_PULSES {
            return Err(Error::Pulses);
        }
        let mut after = self.clone();
        let mut receipts = Vec::with_capacity(usize::from(pulses));
        let mut last_faces = Vec::new();
        let mut last_evaporation = Vec::new();
        for _ in 0..pulses {
            let (next, receipt, faces, evaporation) = after.step(rates)?;
            after = next;
            receipts.push(receipt);
            last_faces = faces;
            last_evaporation = evaporation;
        }
        Ok(Study { after, receipts, last_faces, last_evaporation })
    }
    pub fn step(&self, rates: Rates) -> Result<(Self, Receipt, Vec<Face>, Vec<u32>), Error> {
        rates.validate()?;
        let n = self.cells.len();
        if !(2..=MAX_CELLS).contains(&n) || self.reference.len() != n {
            return Err(Error::Custody);
        }
        let before = self.inventory();
        let evaporation: Vec<_> = self
            .cells
            .iter()
            .enumerate()
            .map(|(i, c)| {
                let demand = u32::from(rates.base) + u32::from(rates.edge) * i as u32 / (n as u32 - 1);
                c.solvent.min(area(i) * demand)
            })
            .collect();
        let total_evaporation: u32 = evaporation.iter().sum();
        let mut receipt = Receipt { evaporated: total_evaporation, ..Default::default() };
        // Pure reference tendency: desired shape-proportional annular
        // loss vs local *old-stock capped* actual evaporation. Prefix
        // mismatch is the net reference outward demand through this
        // face, analogous to integrated continuity, not a solved flow.
        let mut ref_prefix = 0u32;
        let mut ev_prefix = 0u32;
        let mut outgoing = [0u32; MAX_CELLS];
        let mut incoming = [0u32; MAX_CELLS];
        let mut faces = Vec::with_capacity(n - 1);
        for (i, (&reference, &evaporated)) in self.reference.iter().zip(&evaporation).take(n - 1).enumerate() {
            ref_prefix += reference;
            ev_prefix += evaporated;
            let target = if self.initial_solvent == 0 {
                0
            } else {
                (u64::from(total_evaporation) * u64::from(ref_prefix) / u64::from(self.initial_solvent)) as u32
            };
            let mismatch = i32::try_from(target).map_err(|_| Error::Custody)?
                - i32::try_from(ev_prefix).map_err(|_| Error::Custody)?;
            let request = (i64::from(mismatch) * i64::from(rates.replenishment) / i64::from(ONE)) as i32;
            let amount = request.unsigned_abs();
            if request != 0 {
                let (d, r) = endpoints(i, request);
                *outgoing.get_mut(d).ok_or(Error::Custody)? += amount;
                *incoming.get_mut(r).ok_or(Error::Custody)? += amount;
            }
            receipt.requested += amount;
            faces.push(Face { reference_mismatch: mismatch, requested_solvent: request, ..Default::default() });
        }

        let mut solvent_delta = [0i64; MAX_CELLS];
        let mut pigment_delta = [0i64; MAX_CELLS];
        let mut pigment_sent = [0u32; MAX_CELLS];
        let mut solvent_sent = [0u32; MAX_CELLS];
        let mut solvent_received = [0u32; MAX_CELLS];
        for (delta, &e) in solvent_delta.iter_mut().zip(&evaporation) {
            *delta -= i64::from(e);
        }
        for (i, face) in faces.iter_mut().enumerate() {
            let sign = face.requested_solvent;
            if sign == 0 {
                continue;
            }
            let amount = sign.unsigned_abs();
            let (d, r) = endpoints(i, sign);
            let donor = *self.cells.get(d).ok_or(Error::Custody)?;
            let receiver = *self.cells.get(r).ok_or(Error::Custody)?;
            let available = donor.solvent - *evaporation.get(d).ok_or(Error::Custody)?;
            let room = area(r) * u32::from(MAX_HEIGHT) - receiver.solvent;
            // Proportional quotas from prior stocks only. Reserve all
            // old local evaporation first and never reuse that newly
            // freed receiver capacity during this pulse. No relay.
            let outgoing = u64::from(*outgoing.get(d).ok_or(Error::Custody)?);
            let incoming = u64::from(*incoming.get(r).ok_or(Error::Custody)?);
            let solvent = u64::from(amount)
                .min(u64::from(amount) * u64::from(available) / outgoing)
                .min(u64::from(amount) * u64::from(room) / incoming) as u32;
            let pigment = if solvent == 0 {
                0
            } else {
                (u64::from(donor.mobile) * u64::from(solvent) / u64::from(donor.solvent)) as u32
            };
            *solvent_delta.get_mut(d).ok_or(Error::Custody)? -= i64::from(solvent);
            *solvent_delta.get_mut(r).ok_or(Error::Custody)? += i64::from(solvent);
            *pigment_delta.get_mut(d).ok_or(Error::Custody)? -= i64::from(pigment);
            *pigment_delta.get_mut(r).ok_or(Error::Custody)? += i64::from(pigment);
            *pigment_sent.get_mut(d).ok_or(Error::Custody)? += pigment;
            *solvent_sent.get_mut(d).ok_or(Error::Custody)? += solvent;
            *solvent_received.get_mut(r).ok_or(Error::Custody)? += solvent;
            face.admitted_solvent = if sign > 0 { solvent as i32 } else { -(solvent as i32) };
            face.admitted_pigment = if sign > 0 { pigment as i32 } else { -(pigment as i32) };
            if sign > 0 {
                receipt.solvent_outward += solvent;
                receipt.pigment_outward += pigment;
            } else {
                receipt.solvent_inward += solvent;
                receipt.pigment_inward += pigment;
            }
        }
        let mut next = self.clone();
        for (i, c) in next.cells.iter_mut().enumerate() {
            if *solvent_sent.get(i).ok_or(Error::Custody)? + *evaporation.get(i).ok_or(Error::Custody)? > c.solvent
                || *solvent_received.get(i).ok_or(Error::Custody)? > area(i) * u32::from(MAX_HEIGHT) - c.solvent
                || *pigment_sent.get(i).ok_or(Error::Custody)? > c.mobile
            {
                return Err(Error::Custody);
            }
            c.solvent = u32::try_from(i64::from(c.solvent) + *solvent_delta.get(i).ok_or(Error::Custody)?)
                .map_err(|_| Error::Custody)?;
            let mobile = u32::try_from(i64::from(c.mobile) + *pigment_delta.get(i).ok_or(Error::Custody)?)
                .map_err(|_| Error::Custody)?;
            // A separate irreversible *virtual* local hold limit is not
            // modeled chemistry, adsorption kinetics, or wet solubility.
            let capacity = c.solvent * u32::from(self.retention) / u32::from(ONE);
            let capture = mobile.saturating_sub(capacity);
            c.mobile = mobile - capture;
            c.deposited = c.deposited.checked_add(capture).ok_or(Error::Custody)?;
            receipt.captured += capture;
        }
        next.emitted = next.emitted.checked_add(total_evaporation).ok_or(Error::Custody)?;
        let now = next.inventory();
        if now.initial_solvent != now.retained_solvent + now.emitted_solvent
            || before.retained_solvent != now.retained_solvent + total_evaporation
            || now.initial_pigment != now.mobile_pigment + now.deposited_pigment
            || now.deposited_pigment != before.deposited_pigment + receipt.captured
        {
            return Err(Error::Custody);
        }
        Ok((next, receipt, faces, evaporation))
    }
}
fn endpoints(i: usize, sign: i32) -> (usize, usize) {
    if sign > 0 { (i, i + 1) } else { (i + 1, i) }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn solvent(f: &Field) -> Vec<u32> {
        f.cells().iter().map(|c| c.solvent).collect()
    }
    #[test]
    fn exact_shape_mismatch_and_paired_ledger() {
        let seed = Field::from_profile(&[100; 3], &[128; 3], ONE).unwrap();
        let r = Rates { base: 10, edge: 10, replenishment: ONE };
        let (a, receipt, faces, ev) = seed.step(r).unwrap();
        assert_eq!(ev, [10, 45, 100]);
        assert_eq!(faces.iter().map(|f| f.reference_mismatch).collect::<Vec<_>>(), [7, 13]);
        assert_eq!(faces.iter().map(|f| f.admitted_solvent).collect::<Vec<_>>(), [7, 13]);
        assert_eq!(faces.iter().map(|f| f.admitted_pigment).collect::<Vec<_>>(), [0, 1]);
        assert_eq!(solvent(&a), [83, 249, 413]);
        assert_eq!(a.cells().iter().map(|c| c.mobile).collect::<Vec<_>>(), [12, 36, 63]);
        assert_eq!(receipt.evaporated, 155);
        assert_eq!(receipt.solvent_outward, 20);
        let b = seed.step(r.without_replenishment()).unwrap().0;
        assert_eq!(solvent(&b), [90, 255, 400]);
        assert_eq!(a.inventory().retained_solvent, b.inventory().retained_solvent);
        assert_eq!(a.inventory().initial_pigment, b.inventory().initial_pigment);
    }
    #[test]
    fn no_relay_no_reuse_of_newly_freed_capacity_and_immobile_deposit() {
        let seed = Field::from_profile(&[100; 3], &[512, 0, 0], ONE).unwrap();
        let r = Rates { base: 10, edge: 10, replenishment: ONE };
        let (a, _, faces, _) = seed.step(r).unwrap();
        assert_eq!(faces[1].admitted_pigment, 0);
        assert_eq!(a.cells()[2].mobile, 0);
        assert!(a.cells()[1].mobile > 0);
        let saturated = Field::from_profile(&[100, ONE, ONE], &[128; 3], ONE).unwrap();
        let (_, _, faces, e) = saturated.step(Rates { base: 0, edge: 100, replenishment: ONE }).unwrap();
        assert!(e[1] > 0 && e[2] > 0);
        assert!(faces[0].requested_solvent > 0);
        assert_eq!(faces[0].admitted_solvent, 0); // old room, not after evaporation
        let seed = Field::from_profile(&[10; 3], &[128; 3], 128).unwrap();
        let (dry, rec, _, _) = seed.step(Rates { base: 20, edge: 0, replenishment: ONE }).unwrap();
        assert_eq!(dry.inventory().retained_solvent, 0);
        assert_eq!(dry.inventory().mobile_pigment, 0);
        assert_eq!(dry.inventory().deposited_pigment, seed.inventory().initial_pigment);
        assert_eq!(rec.captured, seed.inventory().initial_pigment);
        assert_eq!(dry.step(r).unwrap().0, dry);
    }
    #[test]
    fn exact_uniform_control_and_edge_enrichment_witness() {
        let seed = Field::from_profile(&[768; 8], &[96; 8], 256).unwrap();
        let uniform = Rates { edge: 0, ..Rates::default() };
        assert_eq!(seed.replay(uniform, 128).unwrap(), seed.replay(uniform.without_replenishment(), 128).unwrap());
        let r = Rates::default();
        let a = seed.replay(r, 128).unwrap();
        let b = seed.replay(r.without_replenishment(), 128).unwrap();
        assert_eq!(a.after.inventory().retained_solvent, 0);
        assert_eq!(b.after.inventory().retained_solvent, 0);
        assert_eq!(a.after.inventory().deposited_pigment, 4608);
        assert_eq!(b.after.inventory().deposited_pigment, 4608);
        assert_eq!(a.after.cells()[7].deposited, 1700);
        assert_eq!(b.after.cells()[7].deposited, 1080);
        assert!(a.after.rim_enrichment() > b.after.rim_enrichment());
        assert_eq!(seed.rim_enrichment(), None);
        assert_eq!(b.after.rim_enrichment(), Some(1.));
    }
    #[test]
    fn invalid_inputs_zero_evaporation_dry_seed_and_replay() {
        assert_eq!(Field::from_profile(&[10], &[0], ONE), Err(Error::Extent));
        assert_eq!(Field::from_profile(&[100, 100], &[0], ONE), Err(Error::Extent));
        assert_eq!(Field::from_profile(&[ONE + 1, 1], &[0, 0], ONE), Err(Error::Height));
        assert_eq!(Field::from_profile(&[100, 100], &[6, 0], 5), Err(Error::Concentration));
        let a = Field::from_profile(&[10, 4], &[128; 2], 256).unwrap();
        let r = Rates { base: 0, edge: 0, replenishment: ONE };
        assert_eq!(a.replay(r, MAX_PULSES).unwrap().after, a);
        assert_eq!(a.replay(r, MAX_PULSES + 1), Err(Error::Pulses));
        let empty = Field::from_profile(&[0; MAX_CELLS], &[0; MAX_CELLS], ONE).unwrap();
        assert_eq!(empty.replay(Rates::default(), MAX_PULSES).unwrap().after, empty);
        for r in [
            Rates { base: MAX_EVAPORATION + 1, ..r },
            Rates { edge: MAX_EVAPORATION + 1, ..r },
            Rates { replenishment: ONE + 1, ..r },
        ] {
            assert_eq!(a.step(r), Err(Error::Rates));
        }
    }
    #[test]
    fn seeded_fields_are_conservative_and_use_only_prior_stocks() {
        let mut rng = 0xa8b9_72c1u32;
        let mut draw = |m: u32| {
            rng = rng.wrapping_mul(1664525).wrapping_add(1013904223);
            rng % (m + 1)
        };
        for _ in 0..800 {
            let n = 2 + draw(MAX_CELLS as u32 - 2) as usize;
            let cap = draw(u32::from(ONE)) as u16;
            let hs = (0..n).map(|_| draw(u32::from(MAX_HEIGHT)) as u16).collect::<Vec<_>>();
            let ps = (0..n).map(|_| draw(u32::from(cap)) as u16).collect::<Vec<_>>();
            let seed = Field::from_profile(&hs, &ps, cap).unwrap();
            let r = Rates {
                base: draw(u32::from(MAX_EVAPORATION)) as u16,
                edge: draw(u32::from(MAX_EVAPORATION)) as u16,
                replenishment: draw(u32::from(ONE)) as u16,
            };
            for r in [r, r.without_replenishment()] {
                let mut old = seed.clone();
                for pulse in 1..=4 {
                    let (after, rec, faces, e) = old.step(r).unwrap();
                    let inv = after.inventory();
                    assert_eq!(inv.initial_pigment, inv.mobile_pigment + inv.deposited_pigment);
                    assert_eq!(inv.initial_solvent, inv.retained_solvent + inv.emitted_solvent);
                    assert_eq!(old.inventory().retained_solvent, inv.retained_solvent + rec.evaporated);
                    let mut out = [0u32; MAX_CELLS];
                    let mut input = [0u32; MAX_CELLS];
                    let mut pout = [0u32; MAX_CELLS];
                    for (i, f) in faces.iter().enumerate() {
                        let q = f.admitted_solvent.unsigned_abs();
                        if q > 0 {
                            let (d, t) = endpoints(i, f.admitted_solvent);
                            out[d] += q;
                            input[t] += q;
                            pout[d] += f.admitted_pigment.unsigned_abs();
                        }
                        assert!(q <= f.requested_solvent.unsigned_abs());
                    }
                    for (i, (a, b)) in old.cells().iter().zip(after.cells()).enumerate() {
                        assert!(out[i] + e[i] <= a.solvent);
                        assert!(input[i] <= area(i) * u32::from(MAX_HEIGHT) - a.solvent);
                        assert!(pout[i] <= a.mobile);
                        assert_eq!(a.solvent + input[i] - out[i] - e[i], b.solvent);
                        assert!(b.deposited >= a.deposited);
                        assert!(b.mobile <= b.solvent * u32::from(cap) / u32::from(ONE));
                    }
                    let replay = seed.replay(r, pulse).unwrap();
                    assert_eq!(replay.after, after);
                    assert_eq!(replay.last_faces, faces);
                    assert_eq!(replay.last_evaporation, e);
                    assert_eq!(replay.receipts.last(), Some(&rec));
                    old = after;
                }
            }
        }
    }
}
