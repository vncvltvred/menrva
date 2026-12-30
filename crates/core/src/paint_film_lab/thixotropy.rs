//! Detached reversible structure-kinetics and viscosity-history study.
//! One homogeneous virtual material element; no physical stock transport,
//! chemical aging, spatial gradients, clock, real brush, or canvas owner.
use std::fmt;

pub const ONE: u32 = 1024;
pub const MAX_RATE: u32 = 8 * ONE;
pub const MAX_SHEAR: u32 = 8 * ONE;
pub const MIN_VISCOSITY: u32 = ONE / 8;
pub const MAX_VISCOSITY: u32 = 64 * ONE;
pub const MAX_HOLD: u32 = 16 * ONE;
pub const MAX_TIME: u32 = 2048 * ONE;
pub const MIN_LEVELS: u32 = 2;
pub const MAX_LEVELS: u32 = 32;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    MaterialRange,
    ViscosityOrder,
    HoldRange,
    Time,
    ProtocolRange,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::MaterialRange => "Virtual structure or rate outside bounded model",
            Self::ViscosityOrder => "Structured viscosity must be at least the broken-state viscosity",
            Self::HoldRange => "Virtual shear or hold duration outside bounded model",
            Self::Time => "Virtual total time limit exceeded",
            Self::ProtocolRange => "Protocol needs 2–32 distinct shear intervals and a positive bounded hold",
        })
    }
}
impl std::error::Error for Error {}

/// Q10 virtual coefficients and initial fraction, not real units or
/// calibrated material constants. The model is the elementary reversible
/// linear Moore law and a positive affine viscosity surrogate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Material {
    pub initial_structure: u32,
    pub recovery: u32,
    pub breakdown: u32,
    pub eta_broken: u32,
    pub eta_structured: u32,
}
impl Default for Material {
    fn default() -> Self {
        Self { initial_structure: ONE, recovery: ONE, breakdown: 3 * ONE, eta_broken: ONE, eta_structured: 8 * ONE }
    }
}
impl Material {
    fn validate(self) -> Result<(), Error> {
        if self.initial_structure > ONE
            || self.recovery > MAX_RATE
            || self.breakdown > MAX_RATE
            || !(MIN_VISCOSITY..=MAX_VISCOSITY).contains(&self.eta_broken)
            || !(MIN_VISCOSITY..=MAX_VISCOSITY).contains(&self.eta_structured)
        {
            return Err(Error::MaterialRange);
        }
        if self.eta_structured < self.eta_broken {
            return Err(Error::ViscosityOrder);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    /// Exact Q10 virtual elapsed time / imposed shear magnitude.
    pub time: u32,
    pub shear: u32,
    /// Dimensionless phenomenological structure level, not pigment mass.
    pub structure: f64,
    pub viscosity: f64,
    /// Nonnegative virtual scalar shear stress eta * shear. At rest this
    /// is 0; the reported viscosity is a constitutive value, not a rheometer
    /// reading inferred by dividing stress by a zero shear rate.
    pub stress: f64,
}
impl Point {
    pub fn unstructured(self) -> f64 {
        1. - self.structure
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HoldReceipt {
    pub before: Point,
    /// Instant of imposing the requested shear, with the undisturbed
    /// starting structure and prior elapsed time. Separates the immediate
    /// shear stress change from time-dependent structural evolution.
    pub imposed: Point,
    pub after: Point,
    /// None when neither recovery nor breakdown is active. In that case
    /// all starting structure levels remain stationary.
    pub equilibrium: Option<f64>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    material: Material,
    structure: f64,
    time: u32,
    shear: u32,
}
impl Sample {
    pub fn new(material: Material) -> Result<Self, Error> {
        material.validate()?;
        Ok(Self { material, structure: q(material.initial_structure), time: 0, shear: 0 })
    }
    pub fn material(self) -> Material {
        self.material
    }
    pub fn point(self) -> Point {
        let eta_lo = q(self.material.eta_broken);
        let eta_hi = q(self.material.eta_structured);
        let viscosity = eta_lo + (eta_hi - eta_lo) * self.structure;
        Point {
            time: self.time,
            shear: self.shear,
            structure: self.structure,
            viscosity,
            stress: viscosity * q(self.shear),
        }
    }
    pub fn reset(&mut self) {
        self.structure = q(self.material.initial_structure);
        self.time = 0;
        self.shear = 0;
    }
    /// A prevalidated constant imposed shear hold; no intermediate Euler
    /// truncation or frame rate. All state is committed only after admission.
    pub fn advance(&mut self, shear: u32, duration: u32) -> Result<HoldReceipt, Error> {
        if shear > MAX_SHEAR || !(1..=MAX_HOLD).contains(&duration) {
            return Err(Error::HoldRange);
        }
        let time = self.time.checked_add(duration).filter(|&t| t <= MAX_TIME).ok_or(Error::Time)?;
        let before = self.point();
        let imposed = Self { shear, ..*self }.point();
        let a = q(self.material.recovery);
        let loss = q(self.material.breakdown) * q(shear);
        let k = a + loss;
        let equilibrium = if k == 0. { None } else { Some(a / k) };
        let next = equilibrium.map_or(self.structure, |eq| {
            // dλ/dt = a(1-λ) - b*g*λ, with constant imposed g.
            // Use expm1: short holds at low rates need not lose their
            // small update to subtraction of two nearly equal exponentials.
            let weight = -(-k * q(duration)).exp_m1();
            let result = self.structure + (eq - self.structure) * weight;
            // Convex combination already lies between these endpoints.
            // This clamp only removes floating-point endpoint roundoff.
            result.clamp(self.structure.min(eq), self.structure.max(eq))
        });
        self.structure = next;
        self.time = time;
        self.shear = shear;
        Ok(HoldReceipt { before, imposed, after: self.point(), equilibrium })
    }
}
fn q(v: u32) -> f64 {
    f64::from(v) / f64::from(ONE)
}

/// End-of-dwell samples on a stepped increasing/decreasing shear grid.
/// An actual continuous ramp is *not* integrated or implied here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Protocol {
    pub peak: u32,
    pub levels: u32,
    pub dwell: u32,
    pub final_rest: u32,
}
impl Default for Protocol {
    fn default() -> Self {
        Self { peak: 2 * ONE, levels: 4, dwell: ONE / 2, final_rest: ONE }
    }
}
impl Protocol {
    fn validate(self) -> Result<(), Error> {
        if !(MIN_LEVELS..=MAX_LEVELS).contains(&self.levels)
            || self.peak < self.levels
            || self.peak > MAX_SHEAR
            || !(1..=MAX_HOLD).contains(&self.dwell)
            || self.final_rest > MAX_HOLD
        {
            return Err(Error::ProtocolRange);
        }
        Ok(())
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct LoopReport {
    pub protocol: Protocol,
    /// Both arrays use the same strictly increasing actual Q10 grid for
    /// comparisons. Down-sweep times therefore decrease with index.
    pub up: Vec<Point>,
    pub down: Vec<Point>,
    /// Signed trapezoid integral of up-stress minus down-stress over the
    /// sampled shear grid, not dissipated energy or an intrinsic coefficient.
    pub signed_stress_gap: f64,
    /// Optional rest occurs after the complete down-sweep, not inside its
    /// loop area. None if the requested final rest is zero.
    pub recovered: Option<Point>,
}

/// Independent protocol starts from the specified material's declared
/// initial state, never from an unrelated manual experiment. The peak is
/// sampled exactly once; the up and down graphs share that same receipt.
pub fn stepped_loop(material: Material, protocol: Protocol) -> Result<LoopReport, Error> {
    protocol.validate()?;
    let mut sample = Sample::new(material)?;
    let n = protocol.levels as usize;
    let shear = |i: usize| protocol.peak * i as u32 / protocol.levels;
    let mut up = Vec::with_capacity(n + 1);
    for i in 0..=n {
        up.push(sample.advance(shear(i), protocol.dwell)?.after);
    }
    let mut down = vec![*up.last().ok_or(Error::ProtocolRange)?; n + 1];
    for (i, point) in down.iter_mut().enumerate().take(n).rev() {
        *point = sample.advance(shear(i), protocol.dwell)?.after;
    }
    let mut signed_stress_gap = 0.;
    for (i, ([u0, u1], [d0, d1])) in up.array_windows::<2>().zip(down.array_windows::<2>()).enumerate() {
        let width = q(shear(i + 1) - shear(i));
        let left = u0.stress - d0.stress;
        let right = u1.stress - d1.stress;
        signed_stress_gap += 0.5 * width * (left + right);
    }
    let recovered = if protocol.final_rest == 0 { None } else { Some(sample.advance(0, protocol.final_rest)?.after) };
    Ok(LoopReport { protocol, up, down, signed_stress_gap, recovered })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 2e-12, "{a} != {b}");
    }
    #[test]
    fn actual_constant_shear_breakdown_and_rest_rebuild_preserve_complementary_structure() {
        let mut s = Sample::new(Material::default()).unwrap();
        let p = s.advance(ONE, ONE).unwrap();
        assert_eq!(p.before.structure, 1.);
        assert_eq!(p.before.stress, 0.);
        assert_eq!(p.imposed.stress, 8.);
        assert_eq!(p.imposed.structure, p.before.structure);
        assert_eq!(p.imposed.time, p.before.time);
        assert_eq!(p.equilibrium, Some(0.25));
        near(p.after.structure, 0.2637367291665506);
        near(p.after.viscosity, 2.8461571041658544);
        near(p.after.stress, p.after.viscosity);
        let r = s.advance(0, ONE).unwrap();
        assert_eq!(r.equilibrium, Some(1.));
        near(r.after.structure, 0.7291438793707323);
        near(r.after.structure + r.after.unstructured(), 1.);
        assert_eq!(r.after.stress, 0.);
        assert_eq!(r.after.time, 2 * ONE);
        assert!(r.after.viscosity > p.after.viscosity);
        s.reset();
        assert_eq!(s, Sample::new(Material::default()).unwrap());
    }
    #[test]
    fn zero_rates_unstructured_limit_small_hold_and_invalid_advance_are_distinct() {
        let m = Material { recovery: 0, breakdown: 0, initial_structure: ONE / 4, ..Material::default() };
        let mut s = Sample::new(m).unwrap();
        let p = s.advance(8 * ONE, MAX_HOLD).unwrap();
        assert_eq!(p.equilibrium, None);
        assert_eq!(p.after.structure, 0.25);
        assert_eq!(p.after.viscosity, 2.75);
        assert_eq!(p.after.stress, 22.);
        let mut s = Sample::new(Material { recovery: 0, breakdown: 1, ..Material::default() }).unwrap();
        let p = s.advance(1, 1).unwrap();
        assert!(p.after.structure < 1. && p.after.structure > 0.999999999);
        let q = s.advance(0, MAX_HOLD).unwrap();
        assert_eq!(q.after.structure, p.after.structure);
        let before = s;
        for (shear, duration) in [(MAX_SHEAR + 1, ONE), (0, 0), (0, MAX_HOLD + 1)] {
            assert_eq!(s.advance(shear, duration), Err(Error::HoldRange));
            assert_eq!(s, before);
        }
        let mut s = Sample::new(m).unwrap();
        for _ in 0..MAX_TIME / MAX_HOLD {
            s.advance(0, MAX_HOLD).unwrap();
        }
        let before = s;
        assert_eq!(s.advance(0, 1), Err(Error::Time));
        assert_eq!(s, before);
        assert_eq!(
            Sample::new(Material { eta_structured: MIN_VISCOSITY, ..Material::default() }),
            Err(Error::ViscosityOrder)
        );
        assert_eq!(
            Sample::new(Material { initial_structure: ONE + 1, ..Material::default() }),
            Err(Error::MaterialRange)
        );
    }
    #[test]
    fn matched_hysteresis_samples_and_recovery_have_exact_grid_custody() {
        let m = Material::default();
        let protocol = Protocol::default();
        let r = stepped_loop(m, protocol).unwrap();
        assert_eq!(r.up.len(), 5);
        assert_eq!(r.down.len(), 5);
        assert_eq!(r.up[4], r.down[4]);
        for i in 0..5 {
            assert_eq!(r.up[i].shear, r.down[i].shear);
            assert_eq!(r.up[i].shear, (i as u32) * ONE / 2);
            assert_eq!(r.up[i].time, (i as u32 + 1) * ONE / 2);
            assert_eq!(r.down[i].time, (9 - i as u32) * ONE / 2);
            assert!(r.up[i].structure >= r.down[i].structure);
        }
        near(r.up[1].structure, 0.5719028781161141);
        near(r.down[1].structure, 0.3542874607481441);
        near(r.signed_stress_gap, 0.6168508134282036);
        near(r.down[0].structure, 0.6083555475828522);
        let rest = r.recovered.unwrap();
        near(rest.structure, 0.8559220577068841);
        assert_eq!(rest.time, 11 * ONE / 2);
        assert_eq!(rest.shear, 0);
        let neutral = stepped_loop(Material { eta_structured: m.eta_broken, ..m }, protocol).unwrap();
        assert_eq!(neutral.signed_stress_gap, 0.);
        assert_ne!(neutral.up[1].structure, neutral.down[1].structure);
        let neutral = stepped_loop(Material { breakdown: 0, ..m }, protocol).unwrap();
        assert_eq!(neutral.signed_stress_gap, 0.);
        assert_eq!(neutral.up[2].structure, neutral.down[2].structure);
        let r = stepped_loop(m, Protocol { peak: 513, levels: 32, final_rest: 0, ..protocol }).unwrap();
        assert!(r.up.windows(2).all(|w| w[0].shear < w[1].shear));
        assert_eq!(r.up.last().unwrap(), r.down.last().unwrap());
        assert_eq!(r.down[0].time, 65 * protocol.dwell);
        assert_eq!(r.recovered, None);
        for p in [
            Protocol { peak: 1, ..protocol },
            Protocol { levels: 1, ..protocol },
            Protocol { levels: MAX_LEVELS + 1, ..protocol },
            Protocol { dwell: 0, ..protocol },
            Protocol { final_rest: MAX_HOLD + 1, ..protocol },
        ] {
            assert_eq!(stepped_loop(m, p), Err(Error::ProtocolRange));
        }
    }
    #[test]
    fn many_admitted_holds_are_passive_bounded_and_partition_invariant() {
        let mut rng = 917u64;
        let mut r = |n: u32| {
            rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1);
            ((rng >> 32) as u32) % (n + 1)
        };
        for _ in 0..8192 {
            let lo = MIN_VISCOSITY + r(MAX_VISCOSITY - MIN_VISCOSITY);
            let m = Material {
                initial_structure: r(ONE),
                recovery: r(MAX_RATE),
                breakdown: r(MAX_RATE),
                eta_broken: lo,
                eta_structured: lo + r(MAX_VISCOSITY - lo),
            };
            let mut s = Sample::new(m).unwrap();
            let mut two = s;
            let g = r(MAX_SHEAR);
            let first = 1 + r(MAX_HOLD - 2);
            let second = 1 + r(MAX_HOLD - first - 1);
            let p = s.advance(g, first + second).unwrap();
            two.advance(g, first).unwrap();
            two.advance(g, second).unwrap();
            near(p.after.structure, two.point().structure);
            assert_eq!(p.after.time, two.point().time);
            assert!((0.0..=1.).contains(&p.after.structure));
            near(p.after.structure + p.after.unstructured(), 1.);
            assert!(p.after.viscosity >= q(m.eta_broken) && p.after.viscosity <= q(m.eta_structured));
            assert!(p.after.stress >= 0. && p.after.stress * q(g) >= 0.);
            if let Some(eq) = p.equilibrium {
                assert!((p.before.structure.min(eq)..=p.before.structure.max(eq)).contains(&p.after.structure));
            } else {
                assert_eq!(p.before.structure, p.after.structure);
            }
        }
    }
}
