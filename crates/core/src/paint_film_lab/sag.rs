//! Isolated, dimensionless gravity-driven film sag study. The strip carries
//! virtual QUANTA OF ONE homogeneous mixture, not independent pigment
//! species, chemistry, age, real time, or artwork stock. No paint owner,
//! palette, actual brush, GPU or file I/O is reachable from this solver.
//!
//! Local ideal Bingham gravity-only flux on an inclined plane. Derived
//! from the yielded depth of an inertialess, flat-supported film:
//! Hinton, Hewitt & Hogg (2023), JFM 964 A35, Eq. 2.3–2.5,
//! https://doi.org/10.1017/jfm.2023.389. Gradients, curvature and other
//! rheology are intentionally excluded. The independently measured
//! architectural-coating results of Eley & Schwartz (2002) motivate
//! separating thickness, inclination and resistance, not fitting them.

/// Each cell's total virtual height/closed numerical capacity. Mobile
/// thickness h for the flow law is mobile/HEIGHT; fixed is immobile and
/// occupies capacity only, not a new moving/curing part of the model.
pub const HEIGHT: u32 = 4096;
pub const ONE: u16 = 1024;
/// C <= 1/3 suffices for non-overspending monotone scalar upwind flux
/// on normalized mobile thickness h in [0,1]. At Q10 the exact ceiling
/// is deliberately below 1/3. Recipient capacity can only reduce flux.
pub const MAX_STEP: u16 = ONE / 3;
pub const MAX_CELLS: usize = 128;
pub const MAX_BATCH: u32 = 64;
pub const MAX_PULSES: u32 = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Extent,
    Thickness,
    Controls,
    PulseLimit,
    Custody,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Extent => "Sag strip requires 1–128 cells.",
            Self::Thickness => "Each cell's combined mobile/fixed height must be at most 4096 virtual units.",
            Self::Controls => {
                "Sag requires a signed inclination in −1024..1024, yield in 0..1024 and step coefficient in 0..341."
            }
            Self::PulseLimit => "Sag permits up to 64 explicit pulses per action and 4096 per strip.",
            Self::Custody => "The staged sag did not preserve the exact virtual strip inventory.",
        })
    }
}
impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    mobile: u32,
    fixed: u32,
}
impl Cell {
    pub fn new(mobile: u32, fixed: u32) -> Result<Self, Error> {
        if mobile.checked_add(fixed).is_none_or(|h| h > HEIGHT) {
            return Err(Error::Thickness);
        }
        Ok(Self { mobile, fixed })
    }
    pub fn mobile(self) -> u32 {
        self.mobile
    }
    pub fn fixed(self) -> u32 {
        self.fixed
    }
    pub fn height(self) -> u32 {
        self.mobile + self.fixed
    }
    fn room(self) -> u32 {
        HEIGHT - self.height()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rates {
    /// Q10 signed sine of inclination: positive moves toward increasing
    /// cell index (down in the study), negative to decreasing index.
    pub incline: i16,
    /// Q10 hypothetical normalized yield resistance Y; neither Pa nor
    /// a fitted chemical-age/viscosity parameter.
    pub yield_stress: u16,
    /// Q10 explicit normalized step/coefficient C, not seconds.
    pub step: u16,
}
impl Default for Rates {
    fn default() -> Self {
        Self { incline: ONE as i16, yield_stress: ONE / 2, step: ONE / 4 }
    }
}
impl Rates {
    pub fn validate(self) -> Result<(), Error> {
        if self.incline.unsigned_abs() > ONE || self.yield_stress > ONE || self.step > MAX_STEP {
            return Err(Error::Controls);
        }
        Ok(())
    }
    fn yields(self, mobile: u32) -> bool {
        u64::from(self.incline.unsigned_abs()) * u64::from(mobile) > u64::from(self.yield_stress) * u64::from(HEIGHT)
    }
}

/// Exact integer offer for one donor, BEFORE receiver admission. For
/// h=mobile/HEIGHT, s=|incline|/ONE, Y=yield/ONE, C=step/ONE:
/// - no flux if s*h<=Y
/// - d=h-Y/s, q=C*s*d^2*(3h-d)/2 otherwise.
///
/// This is the factorized nonnegative form of C*(s*h^3−1.5*Y*h^2+
/// Y^3/(2*s^2)), avoiding cancellation near the yield boundary.
/// The declared flux quantizes downward once to whole mixture units;
/// all intermediates fit u128 even at the largest admitted controls.
pub fn requested(mobile: u32, rates: Rates) -> Result<u32, Error> {
    rates.validate()?;
    if mobile > HEIGHT {
        return Err(Error::Thickness);
    }
    Ok(offer(mobile, rates))
}
fn offer(mobile: u32, rates: Rates) -> u32 {
    if !rates.yields(mobile) || rates.step == 0 {
        return 0;
    }
    let s = u128::from(rates.incline.unsigned_abs());
    let y = u128::from(rates.yield_stress);
    let h = u128::from(HEIGHT);
    let one = u128::from(ONE);
    let m = u128::from(mobile);
    let a = s * m - y * h; // strictly positive, represents d*h_ref*s in integer units
    let numerator = u128::from(rates.step) * a * a * (3 * m * s - a);
    let denominator = 2 * one * one * h * h * s * s;
    let q = (numerator / denominator) as u32;
    // dq/dh = 3 C h (s*h-Y) <= 3 C <= 1. In the admitted domain
    // the offer cannot exceed all of the original mobile inventory.
    debug_assert!(q <= mobile);
    q
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Inventory {
    pub mobile: u64,
    pub fixed: u64,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub pulses: u32,
    pub requested: u64,
    pub moved: u64,
    pub blocked: u64,
    /// Number of cells × pulses above the virtual yield threshold;
    /// a yielded cell can still quantize to a zero-unit offer.
    pub yielded_cell_pulses: u32,
    pub flowing_face_pulses: u32,
    /// Exact change in the first mobile moment (units × cell index).
    pub signed_moment: i64,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Strip {
    cells: Vec<Cell>,
    pulses: u32,
}
impl Strip {
    pub fn new(cells: Vec<Cell>) -> Result<Self, Error> {
        if cells.is_empty() || cells.len() > MAX_CELLS {
            return Err(Error::Extent);
        }
        if cells.iter().any(|c| c.mobile.checked_add(c.fixed).is_none_or(|h| h > HEIGHT)) {
            return Err(Error::Thickness);
        }
        Ok(Self { cells, pulses: 0 })
    }
    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }
    pub fn pulses(&self) -> u32 {
        self.pulses
    }
    pub fn inventory(&self) -> Inventory {
        self.cells.iter().fold(Inventory::default(), |mut sum, c| {
            sum.mobile += u64::from(c.mobile);
            sum.fixed += u64::from(c.fixed);
            sum
        })
    }
    pub fn first_mobile_moment(&self) -> u64 {
        self.cells.iter().enumerate().map(|(i, c)| i as u64 * u64::from(c.mobile)).sum()
    }
    pub fn mobile_centroid(&self) -> Option<f64> {
        let n = self.inventory().mobile;
        (n > 0).then(|| self.first_mobile_moment() as f64 / n as f64)
    }

    /// Explicit bounded all-or-nothing study advance. No clocks, pressure
    /// changes, implicit movement, or diffusion from incoming stock. Every
    /// pulse computes each neighboring flux from the *original* field
    /// and admits only original receiver room, not simultaneous outflow.
    pub fn advance(&mut self, rates: Rates, pulses: u32) -> Result<Report, Error> {
        rates.validate()?;
        let end = self.pulses.checked_add(pulses).filter(|&n| n <= MAX_PULSES).ok_or(Error::PulseLimit)?;
        if pulses > MAX_BATCH {
            return Err(Error::PulseLimit);
        }
        if pulses == 0 {
            return Ok(Report::default());
        }
        let before = self.inventory();
        let moment = self.first_mobile_moment();
        let mut staged = self.cells.clone();
        let mut receipt = Report::default();
        // One bounded outflow vector is retained across the batch.
        let mut out = vec![0u32; staged.len()];
        let mut incoming = vec![0u32; staged.len()];
        for _ in 0..pulses {
            one_pulse(&mut staged, rates, &mut out, &mut incoming, &mut receipt)?;
        }
        let next = Self { cells: staged, pulses: end };
        if next.inventory() != before
            || next.cells.iter().zip(&self.cells).any(|(n, o)| n.fixed != o.fixed)
            || next.first_mobile_moment() as i64 - moment as i64 != receipt.signed_moment
            || receipt.pulses != pulses
            || receipt.requested != receipt.moved + receipt.blocked
        {
            return Err(Error::Custody);
        }
        *self = next;
        Ok(receipt)
    }
}
fn one_pulse(
    cells: &mut [Cell],
    rates: Rates,
    out: &mut [u32],
    incoming: &mut [u32],
    receipt: &mut Report,
) -> Result<(), Error> {
    if cells.len() != out.len() || cells.len() != incoming.len() {
        return Err(Error::Custody);
    }
    out.fill(0);
    incoming.fill(0);
    for (i, &cell) in cells.iter().enumerate() {
        receipt.yielded_cell_pulses += u32::from(rates.yields(cell.mobile));
        let wanted = offer(cell.mobile, rates);
        if wanted == 0 {
            continue;
        }
        receipt.requested += u64::from(wanted);
        let target = if rates.incline > 0 { i.checked_add(1).filter(|&j| j < cells.len()) } else { i.checked_sub(1) };
        let accepted = if let Some(j) = target {
            let q = wanted.min(cells.get(j).ok_or(Error::Custody)?.room());
            // Each receiver has at most one original donor. No cross-cell
            // room borrowing and no end drainage or wrap.
            *incoming.get_mut(j).ok_or(Error::Custody)? = q;
            *out.get_mut(i).ok_or(Error::Custody)? = q;
            q
        } else {
            0
        };
        receipt.blocked += u64::from(wanted - accepted);
        receipt.moved += u64::from(accepted);
        receipt.flowing_face_pulses += u32::from(accepted > 0);
        receipt.signed_moment += if rates.incline > 0 { i64::from(accepted) } else { -i64::from(accepted) };
    }
    for ((cell, &leave), &arrive) in cells.iter_mut().zip(out.iter()).zip(incoming.iter()) {
        let next = cell.mobile.checked_sub(leave).and_then(|n| n.checked_add(arrive)).ok_or(Error::Custody)?;
        *cell = Cell::new(next, cell.fixed)?;
    }
    receipt.pulses += 1;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn strip(m: &[u32]) -> Strip {
        Strip::new(m.iter().map(|&v| Cell::new(v, 0).unwrap()).collect()).unwrap()
    }
    fn mobile(s: &Strip) -> Vec<u32> {
        s.cells().iter().map(|c| c.mobile()).collect()
    }
    #[test]
    fn exact_inclined_bingham_sag_yield_stoppage_reversal_and_pulse_partition() {
        let rate = Rates::default();
        let mut s = strip(&[4096, 0, 0]);
        let before = s.inventory();
        let one = s.advance(rate, 1).unwrap();
        assert_eq!(mobile(&s), [3776, 320, 0]);
        assert_eq!(one.moved, 320);
        assert_eq!(one.requested, 320);
        assert_eq!(one.blocked, 0);
        assert_eq!(one.signed_moment, 320);
        assert_eq!(s.mobile_centroid(), Some(320. / 4096.));
        let two = s.advance(rate, 1).unwrap();
        assert_eq!(mobile(&s), [3563, 533, 0]);
        assert_eq!(two.moved, 213);
        assert_eq!(s.inventory(), before);
        assert_eq!(s.pulses(), 2);
        let mut batch = strip(&[4096, 0, 0]);
        assert_eq!(batch.advance(rate, 2).unwrap().moved, 533);
        assert_eq!(batch, s);
        let mut reverse = strip(&[0, 0, 4096]);
        let r = reverse.advance(Rates { incline: -(ONE as i16), ..rate }, 2).unwrap();
        assert_eq!(mobile(&reverse), [0, 533, 3563]);
        assert_eq!(r.signed_moment, -533);
        assert_eq!(requested(4096, Rates { yield_stress: 0, ..rate }).unwrap(), 1024);
        assert_eq!(requested(4096, Rates { incline: 0, ..rate }).unwrap(), 0);
        assert_eq!(requested(4096, Rates { yield_stress: ONE, ..rate }).unwrap(), 0);
        assert_eq!(requested(2048, rate).unwrap(), 0); // exact yield boundary
        assert_eq!(requested(4096, Rates { incline: ONE as i16 / 2, ..rate }).unwrap(), 0);
        assert_eq!(requested(4096, Rates { incline: ONE as i16 / 2, yield_stress: 0, ..rate }).unwrap(), 512);
        assert_eq!(requested(4096, Rates { step: 0, ..rate }).unwrap(), 0);
    }
    #[test]
    fn sag_keeps_original_receiver_room_fixed_immobile_and_never_relays_or_wraps() {
        let rate = Rates { yield_stress: 0, ..Rates::default() };
        let mut s =
            Strip::new(vec![Cell::new(4096, 0).unwrap(), Cell::new(4090, 0).unwrap(), Cell::default()]).unwrap();
        let before = s.inventory();
        let r = s.advance(rate, 1).unwrap();
        assert_eq!(s.cells[0].mobile(), 4090); // only six ORIGINAL vacant units
        assert!(s.cells[2].mobile() > 0); // its own pre-pulse donor, not new arrival
        assert_eq!(s.cells[1].mobile() + s.cells[2].mobile(), 4096);
        assert!(r.blocked > 0);
        assert_eq!(s.inventory(), before);
        let mut blocked =
            Strip::new(vec![Cell::new(4096, 0).unwrap(), Cell::new(0, 4096).unwrap(), Cell::default()]).unwrap();
        let old = blocked.clone();
        let r = blocked.advance(rate, 1).unwrap();
        assert_eq!(r.requested, 1024);
        assert_eq!(r.moved, 0);
        assert_eq!(r.blocked, 1024);
        assert_eq!(blocked.cells(), old.cells());
        let mut end = strip(&[0, 4096]);
        let r = end.advance(rate, 1).unwrap();
        assert_eq!(mobile(&end), [0, 4096]);
        assert_eq!(r.blocked, 1024);
        let mut one = strip(&[4096, 0, 0]);
        one.advance(rate, 1).unwrap();
        assert_eq!(mobile(&one), [3072, 1024, 0]);
        let mut fixed = Strip::new(vec![Cell::new(1024, 3072).unwrap(), Cell::default()]).unwrap();
        let r = fixed.advance(rate, 1).unwrap();
        assert_eq!(r.moved, 16); // mobile h=1/4, not total height one
        assert_eq!(fixed.cells()[0].fixed(), 3072);
        assert_eq!(fixed.cells()[1].fixed(), 0);
        assert_eq!(fixed.inventory(), Inventory { mobile: 1024, fixed: 3072 });
    }
    #[test]
    fn bounded_monotone_integer_flux_and_invalid_edits_are_atomic() {
        for slope in [0, 1, 128, 512, 1024] {
            for y in [0, 1, 256, 512, 1024] {
                for step in [0, 128, 256, MAX_STEP] {
                    let r = Rates { incline: slope, yield_stress: y, step };
                    let mut prev = 0;
                    for h in 0..=HEIGHT {
                        let q = requested(h, r).unwrap();
                        assert!(q >= prev && q - prev <= 1 && q <= h);
                        prev = q;
                    }
                }
            }
        }
        assert_eq!(Cell::new(4096, 1), Err(Error::Thickness));
        assert_eq!(Cell::new(u32::MAX, 1), Err(Error::Thickness));
        assert_eq!(Strip::new(vec![]), Err(Error::Extent));
        assert_eq!(Strip::new(vec![Cell::default(); MAX_CELLS + 1]), Err(Error::Extent));
        assert_eq!(requested(HEIGHT + 1, Rates::default()), Err(Error::Thickness));
        let mut s = strip(&[4096, 0, 0]);
        let before = s.clone();
        assert_eq!(s.advance(Rates { incline: i16::MIN, ..Rates::default() }, 1), Err(Error::Controls));
        assert_eq!(s.advance(Rates { step: MAX_STEP + 1, ..Rates::default() }, 1), Err(Error::Controls));
        assert_eq!(s.advance(Rates { yield_stress: ONE + 1, ..Rates::default() }, 1), Err(Error::Controls));
        assert_eq!(s.advance(Rates::default(), MAX_BATCH + 1), Err(Error::PulseLimit));
        assert_eq!(s, before);
        assert_eq!(s.advance(Rates::default(), 0), Ok(Report::default()));
        assert_eq!(s, before);
        for _ in 0..MAX_PULSES / MAX_BATCH {
            s.advance(Rates { incline: 0, ..Rates::default() }, MAX_BATCH).unwrap();
        }
        let full = s.clone();
        assert_eq!(s.advance(Rates::default(), 1), Err(Error::PulseLimit));
        assert_eq!(s, full);
    }
    #[test]
    fn deterministic_many_fields_conserve_fixed_mobile_and_signed_moment_under_reversed_steps() {
        let mut seed = 42u32;
        let mut next = || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            seed >> 8
        };
        for k in 0..128 {
            let cells = (0..16)
                .map(|_| {
                    let fixed = next() % (HEIGHT + 1);
                    Cell::new(next() % (HEIGHT - fixed + 1), fixed).unwrap()
                })
                .collect::<Vec<_>>();
            let mut s = Strip::new(cells.clone()).unwrap();
            let total = s.inventory();
            for pulse in 0..32 {
                let rate = Rates {
                    incline: if (k + pulse) % 2 == 0 { -((next() % 1025) as i16) } else { (next() % 1025) as i16 },
                    yield_stress: (next() % 1025) as u16,
                    step: (next() % (u32::from(MAX_STEP) + 1)) as u16,
                };
                let moment = s.first_mobile_moment();
                let r = s.advance(rate, 1).unwrap();
                assert_eq!(s.inventory(), total);
                assert_eq!(s.first_mobile_moment() as i64 - moment as i64, r.signed_moment);
                assert_eq!(r.moved + r.blocked, r.requested);
                assert!(s.cells().iter().zip(&cells).all(|(a, b)| a.fixed() == b.fixed() && a.height() <= HEIGHT));
            }
        }
    }
}
