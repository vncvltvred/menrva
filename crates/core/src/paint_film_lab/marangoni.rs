//! Detached virtual surface-tension-gradient experiment. Film volume and
//! surface tracer mass are two separate conservative integer quantities.
//! No live material, brush, pigment identity, physical time, measured
//! surface tension, liquid chemistry, renderer, or canvas is reachable.
use std::{cmp::Ordering, fmt};

pub const ONE: u16 = 1024;
pub const MAX_TENSION_RESPONSE: u16 = ONE / 2;
pub const MIN_HEIGHT: u16 = 1; // strictly positive illustrative film, no rupture
pub const MAX_CELLS: usize = 64;
pub const MAX_PULSES: u16 = 256;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Geometry {
    #[default]
    Annular,
    Planar,
}
impl Geometry {
    fn area(self, i: usize) -> u32 {
        match self {
            Self::Annular => 2 * i as u32 + 1,
            Self::Planar => 1,
        }
    }
    fn face(self, i: usize) -> u32 {
        match self {
            Self::Annular => 2 * (i as u32 + 1),
            Self::Planar => 1,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Extent,
    Length,
    Height,
    Tracer,
    Rates,
    Pulses,
    Custody,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Extent => "Virtual profile must contain 2–64 cells",
            Self::Length => "Virtual height and surface tracer profile lengths differ",
            Self::Height => "Virtual film stock must remain within its positive height bounds",
            Self::Tracer => "Virtual surface tracer exceeds its area-weighted capacity",
            Self::Rates => "Virtual response rates outside their bounded ranges",
            Self::Pulses => "Virtual replay exceeds 256 pulses",
            Self::Custody => "Virtual volume or surface tracer conservation failed",
        })
    }
}
impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rates {
    /// Positive bounded linear surface-tension proxy sensitivity.
    pub tension: u16,
    /// Shared virtual Marangoni response for depth and surface advection.
    pub marangoni: u16,
    /// Independent area-weighted surface diffusion.
    pub diffusion: u16,
}
impl Default for Rates {
    fn default() -> Self {
        Self { tension: MAX_TENSION_RESPONSE, marangoni: ONE, diffusion: 64 }
    }
}
impl Rates {
    pub fn validate(self) -> Result<(), Error> {
        if self.tension > MAX_TENSION_RESPONSE || self.marangoni > ONE || self.diffusion > ONE {
            return Err(Error::Rates);
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Cell {
    pub volume: u32,
    pub tracer: u32,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Inventory {
    pub volume: u64,
    pub tracer: u64,
}
/// Display-only view of exact stocks and projected area. The solver uses
/// integer numerators/denominators, never these floating approximations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sample {
    pub area: u32,
    pub volume: u32,
    pub tracer: u32,
}
impl Sample {
    pub fn height(self) -> f64 {
        f64::from(self.volume) / f64::from(self.area)
    }
    pub fn concentration(self) -> f64 {
        f64::from(self.tracer) / f64::from(self.area)
    }
    pub fn tension_proxy(self, rates: Rates) -> Result<f64, Error> {
        rates.validate()?;
        Ok(f64::from(ONE) - f64::from(rates.tension) * self.concentration() / f64::from(ONE))
    }
}
/// Signed positive means increasing cell index/radius, negative decreasing.
/// Tracer diffusion and advection are distinct proposals but are admitted
/// together against one surface stock/recipient cap, with no invented
/// allocation of the accepted combined mass to one physical mechanism.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Face {
    pub volume_offer: i64,
    pub tracer_advection_offer: i64,
    pub tracer_diffusion_offer: i64,
    pub volume_accepted: i64,
    pub tracer_accepted: i64,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PulseReceipt {
    pub volume_offered: u64,
    pub volume_donor_admitted: u64,
    pub volume_moved: u64,
    pub volume_faces: u32,
    pub tracer_advection_offered: u64,
    pub tracer_diffusion_offered: u64,
    pub tracer_donor_admitted: u64,
    pub tracer_moved: u64,
    pub tracer_faces: u32,
}
impl PulseReceipt {
    pub fn tracer_offered(self) -> u64 {
        self.tracer_advection_offered + self.tracer_diffusion_offered
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Study {
    pub after: Field,
    pub receipts: Vec<PulseReceipt>,
    pub last_faces: Vec<Face>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    geometry: Geometry,
    cells: Vec<Cell>,
}
impl Field {
    pub fn new(geometry: Geometry, cells: Vec<Cell>) -> Result<Self, Error> {
        if !(2..=MAX_CELLS).contains(&cells.len()) {
            return Err(Error::Extent);
        }
        for (i, &c) in cells.iter().enumerate() {
            validate_cell(c, geometry.area(i))?;
        }
        Ok(Self { geometry, cells })
    }

    /// Integer initial height and areal tracer density. Exact field stock
    /// can later have fractional heights/density through its area ratios.
    pub fn from_profile(geometry: Geometry, heights: &[u16], concentrations: &[u16]) -> Result<Self, Error> {
        if !(2..=MAX_CELLS).contains(&heights.len()) {
            return Err(Error::Extent);
        }
        if heights.len() != concentrations.len() {
            return Err(Error::Length);
        }
        let cells = heights
            .iter()
            .zip(concentrations)
            .enumerate()
            .map(|(i, (&h, &c))| {
                let a = geometry.area(i);
                Cell { volume: a * u32::from(h), tracer: a * u32::from(c) }
            })
            .collect();
        Self::new(geometry, cells)
    }
    pub fn geometry(&self) -> Geometry {
        self.geometry
    }
    pub fn cells(&self) -> &[Cell] {
        &self.cells
    }
    pub fn sample(&self, i: usize) -> Option<Sample> {
        let c = self.cells.get(i)?;
        Some(Sample { area: self.geometry.area(i), volume: c.volume, tracer: c.tracer })
    }
    pub fn area_total(&self) -> u32 {
        (0..self.cells.len()).map(|i| self.geometry.area(i)).sum()
    }
    pub fn inventory(&self) -> Inventory {
        self.cells.iter().fold(Inventory::default(), |mut a, c| {
            a.volume += u64::from(c.volume);
            a.tracer += u64::from(c.tracer);
            a
        })
    }
    /// Compare rational heights exactly; ties are not a fabricated ridge.
    pub fn height_peaks(&self) -> Vec<usize> {
        let mut peaks: Vec<usize> = Vec::with_capacity(self.cells.len());
        let mut best: Option<(u32, u32)> = None;
        for (i, cell) in self.cells.iter().enumerate() {
            let area = self.geometry.area(i);
            if let Some((volume, best_area)) = best {
                let a = u64::from(cell.volume) * u64::from(best_area);
                let b = u64::from(volume) * u64::from(area);
                match a.cmp(&b) {
                    Ordering::Greater => {
                        best = Some((cell.volume, area));
                        peaks.clear();
                        peaks.push(i);
                    }
                    Ordering::Equal => peaks.push(i),
                    Ordering::Less => {}
                }
            } else {
                best = Some((cell.volume, area));
                peaks.push(i);
            }
        }
        peaks
    }
    /// First/last cell at the explicitly chosen positive areal density.
    /// There can be gaps. This is not an exact physical front under diffusion.
    pub fn marker_span(&self, threshold: u16) -> Option<(usize, usize)> {
        if !(1..=ONE).contains(&threshold) {
            return None;
        }
        let mut found = self
            .cells
            .iter()
            .enumerate()
            .filter_map(|(i, cell)| (cell.tracer >= self.geometry.area(i) * u32::from(threshold)).then_some(i));
        let first = found.next()?;
        Some((first, found.next_back().unwrap_or(first)))
    }

    /// Bounded deterministic replay from this unchanged seed. Every pulse
    /// takes one synchronous snapshot; arrivals and outgoing room cannot
    /// be used until the next pulse. No automatic clock or file owner.
    pub fn replay(&self, rates: Rates, pulses: u16) -> Result<Study, Error> {
        rates.validate()?;
        if pulses > MAX_PULSES {
            return Err(Error::Pulses);
        }
        let mut after = self.clone();
        let mut receipts = Vec::with_capacity(pulses as usize);
        let mut last_faces = if pulses == 0 { Vec::new() } else { vec![Face::default(); self.cells.len() - 1] };
        for _ in 0..pulses {
            let report = after.pulse(rates, &mut last_faces)?;
            receipts.push(report);
            if report.volume_moved == 0 && report.tracer_moved == 0 {
                // The exact same state gives the same offers/admission and
                // report, including blocked requests, for later pulses.
                receipts.resize(pulses as usize, report);
                break;
            }
        }
        if after.inventory() != self.inventory() {
            return Err(Error::Custody);
        }
        Ok(Study { after, receipts, last_faces })
    }

    fn pulse(&mut self, rates: Rates, faces: &mut [Face]) -> Result<PulseReceipt, Error> {
        let n = self.cells.len();
        if !(2..=MAX_CELLS).contains(&n) {
            return Err(Error::Custody);
        }
        let f = n - 1;
        if faces.len() != f {
            return Err(Error::Length);
        }
        let mut vol = [0u32; MAX_CELLS];
        let mut tracer = [0u32; MAX_CELLS];
        let mut floor = [0u32; MAX_CELLS];
        let mut limit = [0u32; MAX_CELLS];
        let zeros = [0u32; MAX_CELLS];
        for (i, &c) in self.cells.iter().enumerate() {
            let a = self.geometry.area(i);
            *vol.get_mut(i).ok_or(Error::Custody)? = c.volume;
            *tracer.get_mut(i).ok_or(Error::Custody)? = c.tracer;
            *floor.get_mut(i).ok_or(Error::Custody)? = a * u32::from(MIN_HEIGHT);
            *limit.get_mut(i).ok_or(Error::Custody)? = a * u32::from(ONE);
        }
        let mut volume_faces = [0i64; MAX_CELLS - 1];
        let mut tracer_faces = [0i64; MAX_CELLS - 1];
        let volume_faces = volume_faces.get_mut(..f).ok_or(Error::Custody)?;
        let tracer_faces = tracer_faces.get_mut(..f).ok_or(Error::Custody)?;
        let mut receipt = PulseReceipt::default();
        for (i, face) in faces.iter_mut().enumerate() {
            *face = self.offer(i, rates)?;
            *volume_faces.get_mut(i).ok_or(Error::Custody)? = face.volume_offer;
            *tracer_faces.get_mut(i).ok_or(Error::Custody)? =
                face.tracer_advection_offer.checked_add(face.tracer_diffusion_offer).ok_or(Error::Custody)?;
            receipt.volume_offered += face.volume_offer.unsigned_abs();
            receipt.tracer_advection_offered += face.tracer_advection_offer.unsigned_abs();
            receipt.tracer_diffusion_offered += face.tracer_diffusion_offer.unsigned_abs();
        }
        let vol = vol.get(..n).ok_or(Error::Custody)?;
        let tracer = tracer.get(..n).ok_or(Error::Custody)?;
        let floor = floor.get(..n).ok_or(Error::Custody)?;
        let limit = limit.get(..n).ok_or(Error::Custody)?;
        let zeros = zeros.get(..n).ok_or(Error::Custody)?;
        (receipt.volume_donor_admitted, receipt.volume_moved) = admit(volume_faces, vol, floor, limit)?;
        // Area-weighted tracer has its own stock, lower bound and capacity.
        // It is not consumed or entrained according to accepted bulk volume.
        (receipt.tracer_donor_admitted, receipt.tracer_moved) = admit(tracer_faces, tracer, zeros, limit)?;
        for (i, face) in faces.iter_mut().enumerate() {
            face.volume_accepted = *volume_faces.get(i).ok_or(Error::Custody)?;
            face.tracer_accepted = *tracer_faces.get(i).ok_or(Error::Custody)?;
            receipt.volume_faces += u32::from(face.volume_accepted != 0);
            receipt.tracer_faces += u32::from(face.tracer_accepted != 0);
        }
        if receipt.volume_moved > receipt.volume_donor_admitted
            || receipt.volume_donor_admitted > receipt.volume_offered
            || receipt.tracer_moved > receipt.tracer_donor_admitted
            || receipt.tracer_donor_admitted > receipt.tracer_offered()
        {
            return Err(Error::Custody);
        }
        // Compute the full next field and recheck before publication. Neither
        // failed bounds nor arithmetic can partially mutate the caller seed.
        let mut next = [Cell::default(); MAX_CELLS];
        let mut inv = Inventory::default();
        for (i, (&volume, &tracer_mass)) in vol.iter().zip(tracer).enumerate() {
            let apply = |old: u32, faces: &[i64]| {
                let left = if i == 0 { 0 } else { *faces.get(i - 1).ok_or(Error::Custody)? };
                let right = if i == f { 0 } else { *faces.get(i).ok_or(Error::Custody)? };
                u32::try_from(i64::from(old) + left - right).map_err(|_| Error::Custody)
            };
            let c = Cell { volume: apply(volume, volume_faces)?, tracer: apply(tracer_mass, tracer_faces)? };
            validate_cell(c, self.geometry.area(i))?;
            inv.volume += u64::from(c.volume);
            inv.tracer += u64::from(c.tracer);
            *next.get_mut(i).ok_or(Error::Custody)? = c;
        }
        if inv != self.inventory() {
            return Err(Error::Custody);
        }
        self.cells.copy_from_slice(next.get(..n).ok_or(Error::Custody)?);
        Ok(receipt)
    }

    fn offer(&self, i: usize, rates: Rates) -> Result<Face, Error> {
        let j = i + 1;
        let a = self.sample(i).ok_or(Error::Custody)?;
        let b = self.sample(j).ok_or(Error::Custody)?;
        // Signed Γ_i-Γ_j numerator on exact projected areas. A high areal
        // tracer density lowers the positive virtual tension. Signed
        // Marangoni advection and independent diffusion both point toward
        // lower concentration, not necessarily lower local film height.
        let cross = i64::from(a.tracer) * i64::from(b.area) - i64::from(b.tracer) * i64::from(a.area);
        if cross == 0 {
            return Ok(Face::default());
        }
        let direction = cross.signum();
        let d = if cross > 0 { a } else { b };
        let h = u128::from(d.volume / d.area);
        let c = u128::from(d.tracer / d.area);
        let area = u128::from(a.area) * u128::from(b.area);
        let cross = u128::from(cross.unsigned_abs());
        let width = u128::from(self.geometry.face(i));
        let one = u128::from(ONE);
        // Independent bounded virtual one-pulse coefficients inspired by
        // h² σ_r/2 and h Γ σ_r (neither SI flux nor calibrated PDE).
        let drive = u128::from(rates.tension) * cross / (one * area);
        let m = u128::from(rates.marangoni);
        let volume = width * m * h * h * drive / (2 * one.pow(3));
        let adv = width * m * h * c * drive / one.pow(3);
        // B_left+B_right <= 2*A_cell for both geometries. This quarter
        // coefficient gives a D-only convex areal-density update with
        // total incident weight <=1/2, before integer/cap reduction.
        let diff = width * u128::from(rates.diffusion) * cross / (4 * one * area);
        let signed = |v: u128| i64::try_from(v).map(|v| v * direction).map_err(|_| Error::Custody);
        Ok(Face {
            volume_offer: signed(volume)?,
            tracer_advection_offer: signed(adv)?,
            tracer_diffusion_offer: signed(diff)?,
            ..Face::default()
        })
    }
}

fn validate_cell(c: Cell, area: u32) -> Result<(), Error> {
    if !(area * u32::from(MIN_HEIGHT)..=area * u32::from(ONE)).contains(&c.volume) {
        return Err(Error::Height);
    }
    if c.tracer > area * u32::from(ONE) {
        return Err(Error::Tracer);
    }
    Ok(())
}

/// Stable left-then-right apportionment of a fixed accepted cardinal
/// amount. Prefix floor difference spends exactly that budget, each offer
/// remains an upper bound, and an isolated face is unchanged.
fn quota(offers: [u64; 2], budget: u64) -> [u64; 2] {
    let total = offers[0] + offers[1];
    if total == 0 {
        return [0; 2];
    }
    let budget = budget.min(total);
    let left = (u128::from(budget) * u128::from(offers[0]) / u128::from(total)) as u64;
    [left, budget - left]
}

/// Two-pass synchronous capacity admission on an original closed field.
/// First original donor quantity, then original recipient vacant quantity.
/// A receiver cannot lend space from its outgoing faces in the same pulse.
fn admit(faces: &mut [i64], stock: &[u32], lo: &[u32], hi: &[u32]) -> Result<(u64, u64), Error> {
    let n = stock.len();
    if !(2..=MAX_CELLS).contains(&n)
        || faces.len() != n - 1
        || lo.len() != n
        || hi.len() != n
        || stock.iter().zip(lo).zip(hi).any(|((&s, &l), &h)| s < l || s > h)
    {
        return Err(Error::Custody);
    }
    for (i, (&stock, &lo)) in stock.iter().zip(lo).enumerate() {
        let left = if i > 0 { *faces.get(i - 1).ok_or(Error::Custody)? } else { 0 };
        let right = if i + 1 < n { *faces.get(i).ok_or(Error::Custody)? } else { 0 };
        let offered = [if left < 0 { left.unsigned_abs() } else { 0 }, right.max(0) as u64];
        let accepted = quota(offered, u64::from(stock - lo));
        if left < 0 {
            *faces.get_mut(i - 1).ok_or(Error::Custody)? = -i64::try_from(accepted[0]).map_err(|_| Error::Custody)?;
        }
        if right > 0 {
            *faces.get_mut(i).ok_or(Error::Custody)? = i64::try_from(accepted[1]).map_err(|_| Error::Custody)?;
        }
    }
    // Keep exact intermediate total for the receipt, without allocating a
    // second donor buffer. The receiving pass can only reduce these faces.
    let donor = faces.iter().map(|x| x.unsigned_abs()).sum::<u64>();
    finish_receivers(faces, stock, hi, donor)
}
fn finish_receivers(faces: &mut [i64], stock: &[u32], hi: &[u32], donor: u64) -> Result<(u64, u64), Error> {
    let n = stock.len();
    for (i, (&stock, &hi)) in stock.iter().zip(hi).enumerate() {
        let left = if i > 0 { *faces.get(i - 1).ok_or(Error::Custody)? } else { 0 };
        let right = if i + 1 < n { *faces.get(i).ok_or(Error::Custody)? } else { 0 };
        let offered = [left.max(0) as u64, if right < 0 { right.unsigned_abs() } else { 0 }];
        let accepted = quota(offered, u64::from(hi - stock));
        if left > 0 {
            *faces.get_mut(i - 1).ok_or(Error::Custody)? = i64::try_from(accepted[0]).map_err(|_| Error::Custody)?;
        }
        if right < 0 {
            *faces.get_mut(i).ok_or(Error::Custody)? = -i64::try_from(accepted[1]).map_err(|_| Error::Custody)?;
        }
    }
    Ok((donor, faces.iter().map(|x| x.unsigned_abs()).sum()))
}

#[cfg(test)]
mod tests {
    use super::*;
    fn five(tracer: [u16; 5]) -> Field {
        Field::from_profile(Geometry::Annular, &[512; 5], &tracer).unwrap()
    }
    fn v(f: &Field) -> Vec<u32> {
        f.cells().iter().map(|c| c.volume).collect()
    }
    fn t(f: &Field) -> Vec<u32> {
        f.cells().iter().map(|c| c.tracer).collect()
    }
    fn pure() -> Rates {
        Rates { tension: 512, marangoni: ONE, diffusion: 0 }
    }
    #[test]
    fn annular_outward_inward_and_diffusion_exact_area_weighted_receipts() {
        let seed = five([ONE, ONE, 0, 0, 0]);
        assert_eq!(seed.area_total(), 25);
        assert_eq!(seed.inventory(), Inventory { volume: 12800, tracer: 4096 });
        let out = seed.replay(pure(), 1).unwrap();
        assert_eq!(v(&out.after), [512, 1280, 2816, 3584, 4608]);
        assert_eq!(t(&out.after), [1024, 2048, 1024, 0, 0]);
        assert_eq!(
            out.last_faces[1],
            Face {
                volume_offer: 256,
                tracer_advection_offer: 1024,
                tracer_diffusion_offer: 0,
                volume_accepted: 256,
                tracer_accepted: 1024,
            }
        );
        assert_eq!(
            out.receipts[0],
            PulseReceipt {
                volume_offered: 256,
                volume_donor_admitted: 256,
                volume_moved: 256,
                volume_faces: 1,
                tracer_advection_offered: 1024,
                tracer_diffusion_offered: 0,
                tracer_donor_admitted: 1024,
                tracer_moved: 1024,
                tracer_faces: 1,
            }
        );
        assert_eq!(out.after.inventory(), seed.inventory());
        assert_eq!(out.after.height_peaks(), [2]);
        assert_eq!(out.after.marker_span(ONE / 2), Some((0, 1)));
        assert_eq!(seed.height_peaks(), [0, 1, 2, 3, 4]);
        let diffusion = seed.replay(Rates { marangoni: 0, diffusion: 512, ..pure() }, 1).unwrap();
        assert_eq!(v(&diffusion.after), v(&seed));
        assert_eq!(t(&diffusion.after), [1024, 2560, 512, 0, 0]);
        assert_eq!(
            diffusion.last_faces[1],
            Face { tracer_diffusion_offer: 512, tracer_accepted: 512, ..Face::default() }
        );
        assert_eq!(diffusion.after.inventory(), seed.inventory());
        let inward = five([0, 0, ONE, ONE, ONE]);
        let study = inward.replay(pure(), 1).unwrap();
        assert_eq!(v(&study.after), [512, 1792, 2304, 3584, 4608]);
        assert_eq!(t(&study.after), [0, 1024, 4096, 7168, 9216]);
        assert_eq!(study.last_faces[1].volume_accepted, -256);
        assert_eq!(study.last_faces[1].tracer_accepted, -1024);
        assert_eq!(study.after.height_peaks(), [1]);
        assert_eq!(study.after.inventory(), inward.inventory());
        assert_eq!(seed.inventory(), Inventory { volume: 12800, tracer: 4096 });
        assert_eq!(seed.replay(pure(), 1).unwrap(), out);
        assert_eq!(seed.replay(pure(), 0).unwrap().after, seed);
    }

    #[test]
    fn uniform_areal_density_not_equal_stock_and_zero_drive_are_identity() {
        for g in [Geometry::Annular, Geometry::Planar] {
            let seed = Field::from_profile(g, &[100, 500, 512, 760, ONE], &[777; 5]).unwrap();
            if g == Geometry::Annular {
                assert_ne!(seed.cells()[0].tracer, seed.cells()[1].tracer);
            }
            let s = seed.replay(Rates { diffusion: ONE, ..pure() }, 20).unwrap();
            assert_eq!(s.after, seed);
            assert!(s.receipts.iter().all(|r| *r == PulseReceipt::default()));
            assert!(s.last_faces.iter().all(|f| *f == Face::default()));
            let seed = Field::from_profile(g, &[512; 5], &[ONE, ONE, 0, 0, 0]).unwrap();
            for r in [Rates { tension: 0, ..pure() }, Rates { marangoni: 0, ..pure() }] {
                assert_eq!(seed.replay(r, 8).unwrap().after, seed);
            }
        }
        let quantized = Field::from_profile(Geometry::Annular, &[MIN_HEIGHT; 2], &[1, 0]).unwrap();
        assert_eq!(quantized.replay(pure(), 8).unwrap().after, quantized);
    }

    #[test]
    fn original_donor_and_receiving_room_are_separate_and_stock_channels_independent() {
        let mut incoming = [100, -100];
        assert_eq!(admit(&mut incoming, &[100, 99, 100], &[0; 3], &[100; 3]), Ok((200, 1)));
        assert_eq!(incoming, [0, -1]);
        let mut outgoing = [-100, 100];
        assert_eq!(admit(&mut outgoing, &[0, 5, 0], &[0, 1, 0], &[100; 3]), Ok((4, 4)));
        assert_eq!(outgoing, [-2, 2]);
        let mut chain = [80, 80];
        assert_eq!(admit(&mut chain, &[80, 10, 0], &[0; 3], &[100, 10, 100]), Ok((90, 10)));
        assert_eq!(chain, [0, 10], "a full original receiver cannot borrow outgoing room");
        let mut left = [-8];
        assert_eq!(admit(&mut left, &[0, 4], &[0, 1], &[100; 2]), Ok((3, 3)));
        assert_eq!(left, [-3]);

        // Actual capped film receiver refuses depth transport while the
        // distinct surface tracer stock retains its own free capacity.
        let full = Field::from_profile(Geometry::Planar, &[512, ONE], &[ONE, 0]).unwrap();
        let s = full.replay(pure(), 1).unwrap();
        assert_eq!(v(&s.after), v(&full));
        assert_eq!(s.last_faces[0].volume_offer, 64);
        assert_eq!(s.last_faces[0].volume_accepted, 0);
        assert_eq!(s.last_faces[0].tracer_accepted, 256);
        assert_eq!(t(&s.after), [768, 256]);
        assert_eq!(s.receipts[0].volume_donor_admitted, 64);
        assert_eq!(s.receipts[0].volume_moved, 0);
        assert_eq!(s.after.inventory(), full.inventory());
    }

    #[test]
    fn early_distinct_ridge_directions_and_exact_replay() {
        let high = |i| if i < 4 { ONE } else { 0 };
        let outward: Vec<_> = (0..16).map(high).collect();
        let inward: Vec<_> = outward.iter().map(|&c| ONE - c).collect();
        for (initial, inward) in [(&outward, false), (&inward, true)] {
            let seed = Field::from_profile(Geometry::Annular, &[512; 16], initial).unwrap();
            let rates = Rates::default();
            let one = seed.replay(rates, 1).unwrap();
            assert_eq!(one.after.height_peaks(), if inward { [3] } else { [4] });
            let twentyfour = seed.replay(rates, 24).unwrap();
            assert_eq!(twentyfour.after.height_peaks(), if inward { [0] } else { [6] });
            if inward {
                assert_eq!(twentyfour.after.cells()[0].volume, 971);
            }
            assert_eq!(twentyfour.after.inventory(), seed.inventory());
            assert_eq!(seed.replay(rates, 1).unwrap(), one);
        }
    }

    #[test]
    fn diffusion_only_respects_exact_areal_extrema_and_weighted_variance() {
        let mut r = 7081u32;
        let mut next = |n: u32| {
            r = r.wrapping_mul(1664525).wrapping_add(1013904223);
            (r >> 8) % n
        };
        for _ in 0..2400 {
            let n = (2 + next(7)) as usize;
            let geometry = if next(2) == 0 { Geometry::Annular } else { Geometry::Planar };
            let cells = (0..n)
                .map(|i| {
                    let a = geometry.area(i);
                    Cell { volume: a + next(a * u32::from(ONE) - a + 1), tracer: next(a * u32::from(ONE) + 1) }
                })
                .collect();
            let field = Field::new(geometry, cells).unwrap();
            let rates = Rates { marangoni: 0, diffusion: next(u32::from(ONE) + 1) as u16, ..pure() };
            let after = field.replay(rates, 1).unwrap().after;
            let compare = |a: Sample, b: Sample| {
                (u64::from(a.tracer) * u64::from(b.area)).cmp(&(u64::from(b.tracer) * u64::from(a.area)))
            };
            let lo = (0..n).map(|i| field.sample(i).unwrap()).min_by(|a, b| compare(*a, *b)).unwrap();
            let hi = (0..n).map(|i| field.sample(i).unwrap()).max_by(|a, b| compare(*a, *b)).unwrap();
            for i in 0..n {
                let d = after.sample(i).unwrap();
                assert!(compare(d, lo) != Ordering::Less && compare(d, hi) != Ordering::Greater);
            }
            // Product of <=8 small annular areas exactly clears denominators
            // in sum_i T_i²/A_i. Total T fixed, hence weighted variance falls.
            let common = (0..n).map(|i| u128::from(geometry.area(i))).product::<u128>();
            let energy = |f: &Field| {
                (0..n)
                    .map(|i| {
                        let a = f.sample(i).unwrap();
                        u128::from(a.tracer).pow(2) * (common / u128::from(a.area))
                    })
                    .sum::<u128>()
            };
            assert!(energy(&after) <= energy(&field));
            assert_eq!(after.inventory(), field.inventory());
            assert_eq!(v(&after), v(&field));
        }
    }

    #[test]
    fn random_custody_and_maximum_bounds_are_conservative_and_reversible_by_replay() {
        let mut r = 456701u32;
        let mut next = |n: u32| {
            r = r.wrapping_mul(1664525).wrapping_add(1013904223);
            (r >> 8) % n
        };
        for _ in 0..700 {
            let n = (2 + next((MAX_CELLS - 1) as u32)) as usize;
            let geometry = if next(2) == 0 { Geometry::Annular } else { Geometry::Planar };
            let cells = (0..n)
                .map(|i| {
                    let a = geometry.area(i);
                    Cell { volume: a + next(a * u32::from(ONE) - a + 1), tracer: next(a * u32::from(ONE) + 1) }
                })
                .collect();
            let field = Field::new(geometry, cells).unwrap();
            let rates = Rates {
                tension: next(u32::from(MAX_TENSION_RESPONSE) + 1) as u16,
                marangoni: next(u32::from(ONE) + 1) as u16,
                diffusion: next(u32::from(ONE) + 1) as u16,
            };
            let study = field.replay(rates, 4).unwrap();
            assert_eq!(study.after.inventory(), field.inventory());
            for (i, &c) in study.after.cells().iter().enumerate() {
                validate_cell(c, geometry.area(i)).unwrap();
            }
            assert_eq!(field.replay(rates, 4).unwrap(), study);
        }
        let h = [ONE; MAX_CELLS];
        let colors: Vec<_> = (0..MAX_CELLS).map(|i| if i % 2 == 0 { ONE } else { 0 }).collect();
        let maximal = Field::from_profile(Geometry::Annular, &h, &colors).unwrap();
        let s = maximal.replay(Rates { diffusion: ONE, ..pure() }, MAX_PULSES).unwrap();
        assert_eq!(s.receipts.len(), usize::from(MAX_PULSES));
        assert_eq!(s.after.area_total(), 4096);
        assert_eq!(s.after.inventory(), maximal.inventory());
        assert_eq!(v(&s.after), v(&maximal), "all original volume receivers are full");
        assert_eq!(maximal.replay(pure(), MAX_PULSES + 1), Err(Error::Pulses));
        assert_eq!(maximal.replay(Rates { tension: MAX_TENSION_RESPONSE + 1, ..pure() }, 1), Err(Error::Rates));
        assert_eq!(maximal.replay(Rates { diffusion: ONE + 1, ..pure() }, 1), Err(Error::Rates));
        assert_eq!(Field::from_profile(Geometry::Planar, &[0, 1], &[0; 2]), Err(Error::Height));
        assert_eq!(Field::from_profile(Geometry::Planar, &[1; 2], &[0, ONE + 1]), Err(Error::Tracer));
        assert_eq!(Field::from_profile(Geometry::Planar, &[1; 2], &[1]), Err(Error::Length));
        assert_eq!(Field::from_profile(Geometry::Planar, &[1], &[0]), Err(Error::Extent));
        assert_eq!(
            Field::new(Geometry::Annular, vec![Cell { volume: 1, tracer: 0 }, Cell { volume: 2, tracer: 0 }]),
            Err(Error::Height)
        );
    }
}
