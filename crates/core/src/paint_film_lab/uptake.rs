//! Ideal, detached capillary-uptake comparison of two prepared grounds.
//! One-dimensional, constant-coefficient sharp fronts and a finite mobile
//! liquid supply. All quantities are dimensionless illustrative volume
//! quanta; oil age, real chemistry and the canvas are deliberately absent.
use std::fmt;

pub const ONE: u32 = 1024;
pub const MIN_POROSITY: u32 = 16;
pub const MIN_THICKNESS: u32 = 64;
pub const MAX_THICKNESS: u32 = 4 * ONE;
pub const MIN_VISCOSITY: u32 = 64;
pub const MAX_VISCOSITY: u32 = 4 * ONE;
pub const MAX_STOCK: u32 = 16 * ONE;
pub const MAX_TICKS: u32 = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    GroundRange,
    StockRange,
    Prefill,
    Time,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::GroundRange => "Ground coefficients or thickness outside the bounded study",
            Self::StockRange => "Initial surface stock outside the bounded study",
            Self::Prefill => "Initial pore liquid exceeds the selected ground capacity",
            Self::Time => "Advance must be positive and total virtual time at most 4096 ticks",
        })
    }
}
impl std::error::Error for Error {}

/// Identical paint input is independently replicated into trials A and B.
/// Only eligible mobile vehicle can enter a pore. Fixed stock represents the
/// declared immobile remainder (e.g. excluded pigment/locked binder); it is
/// not a measured chemistry or fractional migration rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Surface {
    pub mobile_vehicle: u32,
    pub fixed: u32,
}
impl Default for Surface {
    fn default() -> Self {
        Self { mobile_vehicle: 800, fixed: 400 }
    }
}

/// Each coefficient is Q10 (dimensionless, dividing by ONE). Thickness is
/// Q10 depth in a unit-area column. Prefill is exact liquid-volume quanta,
/// assumed to occupy the same connected pore space from its entrance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ground {
    pub thickness: u32,
    pub porosity: u32,
    pub permeability: u32,
    pub suction: u32,
    pub viscosity: u32,
    pub prefill: u32,
}
impl Default for Ground {
    fn default() -> Self {
        Self { thickness: 2048, porosity: 512, permeability: 128, suction: 512, viscosity: 1024, prefill: 0 }
    }
}
impl Ground {
    /// Nominal pore capacity rounded down to a whole volume quantum.
    pub fn capacity(self) -> Result<u32, Error> {
        if !(MIN_THICKNESS..=MAX_THICKNESS).contains(&self.thickness)
            || !(MIN_POROSITY..=ONE).contains(&self.porosity)
            || self.permeability > ONE
            || self.suction > ONE
            || !(MIN_VISCOSITY..=MAX_VISCOSITY).contains(&self.viscosity)
        {
            return Err(Error::GroundRange);
        }
        let capacity = self.thickness * self.porosity / ONE;
        if self.prefill > capacity {
            return Err(Error::Prefill);
        }
        Ok(capacity)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Receipt {
    pub surface_mobile: u32,
    pub surface_fixed: u32,
    pub ground_initial: u32,
    pub ground_from_surface: u32,
    pub ground_capacity: u32,
    pub ground_thickness: u32,
    pub ground_porosity: u32,
    pub no_capillary_drive: bool,
}
impl Receipt {
    pub fn ground_total(self) -> u32 {
        self.ground_initial + self.ground_from_surface
    }
    pub fn vehicle_total(self) -> u32 {
        self.surface_mobile + self.ground_total()
    }
    pub fn source_empty(self) -> bool {
        self.surface_mobile == 0
    }
    pub fn pore_full(self) -> bool {
        self.ground_total() == self.ground_capacity
    }
    /// Q10 depth derived from the integer ratio m*ONE / phi for display.
    /// No assertion that the last discarded subquantum is physically full.
    pub fn front_depth_q(self) -> f64 {
        f64::from(self.ground_total()) * f64::from(ONE) / f64::from(self.ground_porosity)
    }
    pub fn front_fraction(self) -> f64 {
        self.front_depth_q() / f64::from(self.ground_thickness)
    }
}

/// Every trial advances analytically from its validated loaded state. No
/// incremental rounding of rates, hidden clocks, evaporation, refill, or
/// further uptake from a depleted source. No control can change loaded
/// material in place: create another comparison to change parameters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Comparison {
    surface: Surface,
    grounds: [Ground; 2],
    capacities: [u32; 2],
    ticks: u32,
}
impl Comparison {
    pub fn new(surface: Surface, grounds: [Ground; 2]) -> Result<Self, Error> {
        if surface.mobile_vehicle > MAX_STOCK || surface.fixed > MAX_STOCK {
            return Err(Error::StockRange);
        }
        let capacities = [grounds[0].capacity()?, grounds[1].capacity()?];
        Ok(Self { surface, grounds, capacities, ticks: 0 })
    }
    pub fn ticks(self) -> u32 {
        self.ticks
    }
    pub fn surface(self) -> Surface {
        self.surface
    }
    pub fn grounds(self) -> [Ground; 2] {
        self.grounds
    }
    pub fn current(self) -> [Receipt; 2] {
        self.at_valid(self.ticks)
    }
    pub fn at(self, ticks: u32) -> Result<[Receipt; 2], Error> {
        if ticks > MAX_TICKS {
            return Err(Error::Time);
        }
        Ok(self.at_valid(ticks))
    }
    fn at_valid(self, ticks: u32) -> [Receipt; 2] {
        [
            trial(self.surface, self.grounds[0], self.capacities[0], ticks),
            trial(self.surface, self.grounds[1], self.capacities[1], ticks),
        ]
    }
    /// O(log capacity), independent of the requested time increment. A
    /// refused request leaves both trials' model time and stock unchanged.
    pub fn advance(&mut self, delta: u32) -> Result<[Receipt; 2], Error> {
        let next = self.ticks.checked_add(delta).filter(|&t| delta > 0 && t <= MAX_TICKS).ok_or(Error::Time)?;
        let receipts = self.at_valid(next);
        self.ticks = next;
        Ok(receipts)
    }
    pub fn reset(&mut self) {
        self.ticks = 0;
    }
}

fn trial(surface: Surface, ground: Ground, capacity: u32, ticks: u32) -> Receipt {
    // For unit area, Darcy flux q = k*P/(mu*x), and m = phi*x.
    // Thus m^2 = m0^2 + (2*phi*k*P/mu)*t for the constant-property,
    // horizontal/shallow, fully filled sharp-front idealization. In Q10
    // volume quanta, after cross multiplication:
    // m_q^2 * mu_q <= m0_q^2 * mu_q + 2*phi_q*k_q*P_q*t.
    // Binary search the greatest feasible whole quantum. The additional cap
    // is the *same* loaded source and pore capacity, not a reset at each tick.
    // With admitted bounds the RHS is less than 2^44; use u64 throughout.
    let mu = u64::from(ground.viscosity);
    let m0 = u64::from(ground.prefill);
    let bound = m0 * m0 * mu
        + 2 * u64::from(ground.porosity)
            * u64::from(ground.permeability)
            * u64::from(ground.suction)
            * u64::from(ticks);
    let mut lo = ground.prefill;
    let mut hi = capacity.min(ground.prefill + surface.mobile_vehicle);
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        let m = u64::from(mid);
        if m * m * mu <= bound {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    let absorbed = lo - ground.prefill;
    Receipt {
        surface_mobile: surface.mobile_vehicle - absorbed,
        surface_fixed: surface.fixed,
        ground_initial: ground.prefill,
        ground_from_surface: absorbed,
        ground_capacity: capacity,
        ground_thickness: ground.thickness,
        ground_porosity: ground.porosity,
        no_capillary_drive: ground.permeability == 0 || ground.suction == 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn default_comparison() -> Comparison {
        let a = Ground::default();
        let b = Ground { permeability: 8, ..a };
        Comparison::new(Surface::default(), [a, b]).unwrap()
    }
    #[test]
    fn exact_darcy_washburn_squared_growth_and_finite_source_stop() {
        let c = default_comparison();
        for (ticks, a, b) in
            [(0, 0, 0), (1, 256, 64), (4, 512, 128), (9, 768, 192), (16, 800, 256), (64, 800, 512), (4096, 800, 800)]
        {
            let [ra, rb] = c.at(ticks).unwrap();
            assert_eq!([ra.ground_from_surface, rb.ground_from_surface], [a, b]);
            for r in [ra, rb] {
                assert_eq!(r.surface_mobile + r.ground_from_surface, 800);
                assert_eq!(r.surface_fixed, 400);
                assert_eq!(r.vehicle_total(), 800);
                assert_eq!(r.ground_capacity, 1024);
                assert_eq!(r.source_empty(), r.ground_from_surface == 800);
                assert!(!r.pore_full());
                assert_eq!(r.front_depth_q(), f64::from(r.ground_total() * 2));
            }
        }
        let same = Ground::default();
        let c =
            Comparison::new(Surface { mobile_vehicle: 2000, fixed: 400 }, [Ground { thickness: 1024, ..same }, same])
                .unwrap();
        let [a, b] = c.at(16).unwrap();
        assert_eq!([a.ground_from_surface, b.ground_from_surface], [512, 1024]);
        assert!(a.pore_full() && b.pore_full());
        assert!(!a.source_empty() && !b.source_empty());
        assert_eq!(a.front_fraction(), 1.);
        assert_eq!(b.front_fraction(), 1.);
    }
    #[test]
    fn exact_one_quantum_pore_capacity_seam_does_not_make_geometric_front_full() {
        let surface = Surface::default();
        let a = Ground { thickness: 127, porosity: 16, permeability: 1, suction: 96, viscosity: 1024, prefill: 1 };
        let b = Ground { thickness: 128, ..a };
        assert_eq!(a.capacity(), Ok(1)); // 2032 / 1024 = 1 + 1008 / 1024, floor
        assert_eq!(b.capacity(), Ok(2)); // 2048 / 1024 = 2, exact
        let mut c = Comparison::new(surface, [a, b]).unwrap();
        let seed = c.current();
        assert_eq!(seed.map(|r| r.ground_capacity), [1, 2]);
        assert_eq!(seed.map(|r| r.ground_total()), [1, 1]);
        assert_eq!(seed.map(|r| r.pore_full()), [true, false]);
        assert_eq!(seed.map(|r| r.front_depth_q()), [64., 64.]);
        assert_eq!(seed.map(|r| r.front_fraction()), [64. / 127., 0.5]);
        // At t=1, M=2 meets the squared-drive inequality at exact
        // equality: 2^2*1024 = 1^2*1024 + 2*16*1*96 = 4096.
        // Only the second ground actually has room for that quantum.
        let [ra, rb] = c.advance(1).unwrap();
        assert_eq!([ra.ground_from_surface, rb.ground_from_surface], [0, 1]);
        assert_eq!([ra.surface_mobile, rb.surface_mobile], [800, 799]);
        assert_eq!([ra.ground_total(), rb.ground_total()], [1, 2]);
        assert_eq!([ra.front_depth_q(), rb.front_depth_q()], [64., 128.]);
        assert_eq!([ra.front_fraction(), rb.front_fraction()], [64. / 127., 1.]);
        for r in [ra, rb] {
            assert!(r.pore_full() && !r.source_empty() && !r.no_capillary_drive);
            assert_eq!(r.ground_initial, 1);
            assert_eq!(r.surface_fixed, 400);
            assert_eq!(r.vehicle_total(), 801);
        }
        assert_eq!(c.at(MAX_TICKS).unwrap(), [ra, rb]);
        assert_eq!(c.advance(1).unwrap(), [ra, rb]);
        c.reset();
        assert_eq!(c.current(), seed);

        // Just below drive equality, M=2 costs 4096 while the first
        // tick provides 4064. The same existing capacity does not itself
        // authorize stock movement; the later exact bound does.
        let below = Ground { suction: 95, ..b };
        let mut drive = Comparison::new(surface, [below, b]).unwrap();
        assert_eq!(drive.advance(1).unwrap().map(|r| r.ground_from_surface), [0, 1]);
        assert_eq!(drive.advance(1).unwrap().map(|r| r.ground_from_surface), [1, 1]);
        assert_eq!(Ground { prefill: 2, ..a }.capacity(), Err(Error::Prefill));
        assert_eq!(Ground { prefill: 2, ..b }.capacity(), Ok(2));
        assert_eq!(Comparison::new(surface, [Ground { prefill: 2, ..a }, b]), Err(Error::Prefill));
    }

    #[test]
    fn prefilled_ground_keeps_origin_and_viscosity_or_closed_drive_are_distinct() {
        let a = Ground { prefill: 300, ..Ground::default() };
        let c = Comparison::new(Surface::default(), [a, Ground { viscosity: 4096, ..a }]).unwrap();
        let [fast, slow] = c.at(1).unwrap();
        assert_eq!(fast.ground_total(), 394);
        assert_eq!(fast.ground_from_surface, 94);
        assert_eq!(slow.ground_total(), 326);
        assert_eq!(slow.ground_from_surface, 26);
        for r in [fast, slow] {
            assert_eq!(r.ground_initial, 300);
            assert_eq!(r.vehicle_total(), 1100);
            assert_eq!(r.surface_fixed, 400);
        }
        let c =
            Comparison::new(Surface::default(), [Ground { permeability: 0, ..a }, Ground { suction: 0, ..a }]).unwrap();
        for r in c.at(MAX_TICKS).unwrap() {
            assert!(r.no_capillary_drive);
            assert_eq!(r.ground_total(), 300);
            assert_eq!(r.surface_mobile, 800);
        }
        let c = Comparison::new(Surface { mobile_vehicle: 0, fixed: 27 }, [a, a]).unwrap();
        for r in c.at(MAX_TICKS).unwrap() {
            assert!(r.source_empty());
            assert!(!r.no_capillary_drive);
            assert_eq!(r.ground_from_surface, 0);
            assert_eq!(r.surface_fixed, 27);
        }
    }
    #[test]
    fn advance_partition_restart_and_invalid_drafts_are_exact() {
        let mut direct = default_comparison();
        let mut partitioned = direct;
        direct.advance(4096).unwrap();
        for _ in 0..256 {
            partitioned.advance(16).unwrap();
        }
        assert_eq!(direct, partitioned);
        assert_eq!(direct.current(), partitioned.current());
        for delta in [0, 1, u32::MAX] {
            let before = direct;
            assert_eq!(direct.advance(delta), Err(Error::Time));
            assert_eq!(direct, before);
        }
        assert_eq!(direct.at(MAX_TICKS + 1), Err(Error::Time));
        direct.reset();
        assert_eq!(direct, default_comparison());
        let a = Ground::default();
        for g in [
            Ground { porosity: 0, ..a },
            Ground { thickness: 0, ..a },
            Ground { viscosity: 0, ..a },
            Ground { permeability: ONE + 1, ..a },
            Ground { suction: ONE + 1, ..a },
        ] {
            assert_eq!(Comparison::new(Surface::default(), [a, g]), Err(Error::GroundRange));
        }
        assert_eq!(Comparison::new(Surface::default(), [a, Ground { prefill: 1025, ..a }]), Err(Error::Prefill));
        assert_eq!(
            Comparison::new(Surface { fixed: MAX_STOCK + 1, ..Surface::default() }, [a, a]),
            Err(Error::StockRange)
        );
    }
    #[test]
    fn quantized_front_bound_monotonic_and_conservative_across_many_admitted_cases() {
        let mut rng = 17u64;
        let mut r = |max: u32| {
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
            ((rng >> 32) as u32) % (max + 1)
        };
        for _ in 0..4096 {
            let mut g = Ground {
                thickness: MIN_THICKNESS + r(MAX_THICKNESS - MIN_THICKNESS),
                porosity: MIN_POROSITY + r(ONE - MIN_POROSITY),
                permeability: r(ONE),
                suction: r(ONE),
                viscosity: MIN_VISCOSITY + r(MAX_VISCOSITY - MIN_VISCOSITY),
                prefill: 0,
            };
            let c = g.capacity().unwrap();
            g.prefill = r(c);
            let s = Surface { mobile_vehicle: r(MAX_STOCK), fixed: r(MAX_STOCK) };
            let model = Comparison::new(s, [g, g]).unwrap();
            let mut last = g.prefill;
            for t in [0, 1, 3, 16, 64, 256, MAX_TICKS] {
                let [a, b] = model.at(t).unwrap();
                assert_eq!(a, b);
                let m = a.ground_total();
                let cap = c.min(g.prefill + s.mobile_vehicle);
                assert!(last <= m && m <= cap);
                let numerator = u64::from(g.prefill).pow(2) * u64::from(g.viscosity)
                    + 2 * u64::from(g.porosity) * u64::from(g.permeability) * u64::from(g.suction) * u64::from(t);
                assert!(u64::from(m).pow(2) * u64::from(g.viscosity) <= numerator);
                if m < cap {
                    assert!(u64::from(m + 1).pow(2) * u64::from(g.viscosity) > numerator);
                }
                assert_eq!(a.surface_mobile + a.ground_from_surface, s.mobile_vehicle);
                assert_eq!(a.surface_fixed, s.fixed);
                assert_eq!(a.vehicle_total(), s.mobile_vehicle + g.prefill);
                assert!((0.0..=1.).contains(&a.front_fraction()));
                last = m;
            }
        }
    }
}
