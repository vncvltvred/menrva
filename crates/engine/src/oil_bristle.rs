//! Original reduced-order virtual oil-brush contact model.
//!
//! Dimensionless 12 bristle bundles, overdamped spring relaxation, causal velocity drag,
//! pressure spreading and lean contact. No actual measured bristle coefficients, no fluid
//! or pigment mass authority. Transfer weights are bounded proposals, NOT volume or alpha.
//! See source packet research and native integration contract. No external dependencies.

pub const GROUPS: usize = 12;
pub const MASK_SIDE: usize = 64;
pub const MASK_LEN: usize = MASK_SIDE * MASK_SIDE;
const MAX_GAP_MS: f64 = 250.0;
const MAX_COORD: f64 = 1_000_000.0;
const MAX_SPEED_RADII: f64 = 300.0;
const EXTENT: f64 = 2.5; // mask covers [-EXTENT,EXTENT] in nominal radius units

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layout {
    Round,
    Flat,
    Fan,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Parameters {
    pub layout: Layout,
    /// Dimensionless elastic response: larger is less compliant.
    pub stiffness: f64,
    /// Relaxation time in explicit virtual milliseconds.
    pub relaxation_ms: f64,
    pub splay: f64,
    pub lean: f64,
    pub friction: f64,
    /// Width of the soft contact threshold, dimensionless.
    pub contact_softness: f64,
    /// Dimensionless pickup propensity proposal, not extracted material.
    pub pickup: f64,
}
impl Default for Parameters {
    fn default() -> Self {
        Self {
            layout: Layout::Round,
            stiffness: 0.55,
            relaxation_ms: 45.0,
            splay: 0.8,
            lean: 0.7,
            friction: 0.65,
            contact_softness: 0.30,
            pickup: 0.45,
        }
    }
}
fn unit(x: f64) -> bool {
    x.is_finite() && (0.0..=1.0).contains(&x)
}
fn finite2(x: [f64; 2]) -> bool {
    x.into_iter().all(f64::is_finite)
}
fn len([x, y]: [f64; 2]) -> f64 {
    x.hypot(y)
}
fn add([x, y]: [f64; 2], [a, b]: [f64; 2]) -> [f64; 2] {
    [x + a, y + b]
}
fn sub([x, y]: [f64; 2], [a, b]: [f64; 2]) -> [f64; 2] {
    [x - a, y - b]
}
fn mul([x, y]: [f64; 2], s: f64) -> [f64; 2] {
    [x * s, y * s]
}
fn dot([x, y]: [f64; 2], [a, b]: [f64; 2]) -> f64 {
    x * a + y * b
}
fn mix(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}
fn mix2([x, y]: [f64; 2], [a, b]: [f64; 2], t: f64) -> [f64; 2] {
    [mix(x, a, t), mix(y, b, t)]
}
fn rotate([x, y]: [f64; 2], a: f64) -> [f64; 2] {
    let (s, c) = a.sin_cos();
    [c * x - s * y, s * x + c * y]
}
fn smooth(x: f64) -> f64 {
    let v = x.clamp(0.0, 1.0);
    v * v * (3.0 - 2.0 * v)
}
impl Parameters {
    pub fn validate(self) -> Result<Self, Error> {
        if [self.stiffness, self.splay, self.lean, self.friction, self.contact_softness, self.pickup]
            .into_iter()
            .all(unit)
            && self.contact_softness >= 0.05
            && self.relaxation_ms.is_finite()
            && (4.0..=250.0).contains(&self.relaxation_ms)
        {
            Ok(self)
        } else {
            Err(Error::Parameters)
        }
    }
}

/// Actual sample/settled dab pose in canvas coordinates, with azimuth direction of lean in
/// canvas plane; ferrule_angle is independent barrel/tip orientation. Both angles radians.
/// A host-known break (pen lift/restart) must pass break_before, never stitch a bridge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub position: [f64; 2],
    pub radius_px: f64,
    pub pressure: f64,
    pub tilt: f64,
    pub azimuth: f64,
    pub ferrule_angle: f64,
    pub time_ms: f64,
    pub break_before: bool,
}
impl Pose {
    pub fn validate(self) -> Result<Self, Error> {
        if !finite2(self.position)
            || self.position.into_iter().any(|v| v.abs() > MAX_COORD)
            || !self.radius_px.is_finite()
            || !(0.25..=512.0).contains(&self.radius_px)
            || !unit(self.pressure)
            || !self.tilt.is_finite()
            || !(0.0..=std::f64::consts::FRAC_PI_2).contains(&self.tilt)
            || !self.azimuth.is_finite()
            || self.azimuth.abs() > MAX_COORD
            || !self.ferrule_angle.is_finite()
            || self.ferrule_angle.abs() > MAX_COORD
            || !self.time_ms.is_finite()
            || !(0.0..=1e12).contains(&self.time_ms)
        {
            return Err(Error::Pose);
        }
        Ok(self)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Parameters,
    Pose,
    TimeReversed,
    ConflictingTimestamp,
}

/// Contact geometry in nominal brush-radius units, around the actual supplied center.
/// Each lobe's axes and angle bound a local elliptical contact, not an entire brush stamp.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ContactMark {
    pub offset: [f64; 2],
    pub radii: [f64; 2],
    pub angle: f64,
    pub coverage: f64,
    pub transfer_weight: f64,
    pub pickup_weight: f64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Continuity {
    First,
    Continued,
    ExplicitBreak,
    Gap,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Contact {
    pub pose: Pose,
    pub continuity: Continuity,
    /// Causal velocity, normalized by nominal radius per second, bounded.
    pub velocity: [f64; 2],
    pub bending: [f64; 2],
    pub splay: f64,
    pub marks: [ContactMark; GROUPS],
}
impl Contact {
    pub fn active_groups(&self) -> usize {
        self.marks.iter().filter(|m| m.coverage > 0.0).count()
    }
    pub fn transfer_weight(&self) -> f64 {
        self.marks.iter().map(|m| m.transfer_weight).sum()
    }
    pub fn pickup_weight(&self) -> f64 {
        self.marks.iter().map(|m| m.pickup_weight).sum()
    }
    /// Actual contact envelope in nominal radii, not a claimed measured brush shape.
    pub fn maximum_reach(&self) -> f64 {
        self.marks
            .iter()
            .filter(|m| m.coverage > 0.0)
            .map(|m| len(m.offset) + m.radii.into_iter().fold(0.0, f64::max))
            .fold(0.0, f64::max)
    }
    /// Sample one combined coverage mask, using max coverage rather than stacking amount
    /// per lobe. Bounded cost; native renderer should use analytic lobes or cache bounded
    /// mask states, not upload unlimited dynamic image IDs.
    pub fn rasterize(&self) -> Raster {
        let mut bytes = [0_u8; MASK_LEN];
        for (i, byte) in bytes.iter_mut().enumerate() {
            let p = [
                ((i % MASK_SIDE) as f64 + 0.5) * 2.0 * EXTENT / MASK_SIDE as f64 - EXTENT,
                ((i / MASK_SIDE) as f64 + 0.5) * 2.0 * EXTENT / MASK_SIDE as f64 - EXTENT,
            ];
            let mut coverage = 0.0_f64;
            for m in self.marks.iter().filter(|m| m.coverage > 0.0) {
                let [u, v] = rotate(sub(p, m.offset), -m.angle);
                let [r, s] = m.radii;
                let d = (u / r).hypot(v / s);
                // softness of tip exposure differs from the pressure contact threshold.
                let edge = smooth((1.0 - d) * 5.0);
                coverage = coverage.max(edge * m.coverage);
            }
            *byte = (coverage.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
        Raster { bytes, half_extent_radii: EXTENT }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Raster {
    pub bytes: [u8; MASK_LEN],
    pub half_extent_radii: f64,
}

// Authored rest geometry of 12 coarse tuft groups, not 12 claimed measured hairs.
// Groups are nonrandom; the rest pattern distinguishes rounded, flat and fan tools.
const ROUND: [[f64; 2]; GROUPS] = [
    [-0.23, -0.18],
    [0.21, -0.20],
    [-0.22, 0.20],
    [0.22, 0.22],
    [-0.62, 0.00],
    [0.62, 0.00],
    [0.0, -0.60],
    [0.0, 0.60],
    [-0.44, -0.43],
    [0.44, -0.43],
    [-0.44, 0.43],
    [0.44, 0.43],
];
const FLAT: [[f64; 2]; GROUPS] = [
    [-0.69, -0.16],
    [-0.41, -0.16],
    [-0.14, -0.16],
    [0.14, -0.16],
    [0.41, -0.16],
    [0.69, -0.16],
    [-0.69, 0.16],
    [-0.41, 0.16],
    [-0.14, 0.16],
    [0.14, 0.16],
    [0.41, 0.16],
    [0.69, 0.16],
];
const FAN: [[f64; 2]; GROUPS] = [
    [-0.74, -0.15],
    [-0.45, -0.09],
    [-0.15, -0.03],
    [0.15, -0.03],
    [0.45, -0.09],
    [0.74, -0.15],
    [-0.56, 0.28],
    [-0.34, 0.33],
    [-0.11, 0.36],
    [0.11, 0.36],
    [0.34, 0.33],
    [0.56, 0.28],
];

fn geometry(p: Parameters, pose: Pose, velocity: [f64; 2], bending: [f64; 2], splay: f64) -> [ContactMark; GROUPS] {
    let lean_dir = [pose.azimuth.cos(), pose.azimuth.sin()];
    let lean_amount = pose.tilt.sin();
    let speed = len(velocity);
    let roots = match p.layout {
        Layout::Round => ROUND,
        Layout::Flat => FLAT,
        Layout::Fan => FAN,
    };
    let angle = pose.ferrule_angle.rem_euclid(std::f64::consts::TAU);
    roots.map(|rest| {
        let radial = len(rest).min(1.0);
        let root = rotate(rest, angle);
        let downhill = dot(root, lean_dir);
        // Outer groups require greater pressure to touch; inclined brush touches
        // preferentially down-slope. Contact grows through a smooth compliant interval.
        let threshold = (0.02 + 0.50 * radial - 0.38 * lean_amount * downhill).clamp(0.0, 0.82);
        let engagement =
            if pose.pressure <= 0.0 { 0.0 } else { smooth((pose.pressure - threshold) / p.contact_softness) };
        let from_center = mul(root, 1.0 + splay);
        let bend_scale = 0.72 + 0.48 * radial;
        let offset = add(from_center, mul(bending, bend_scale));
        let (long, wide) = match p.layout {
            Layout::Round => (0.27, 0.22),
            Layout::Flat => (0.22, 0.27),
            Layout::Fan => (0.19, 0.24),
        };
        let radii =
            [long * (0.75 + 0.35 * engagement + 0.55 * splay), wide * (0.75 + 0.35 * engagement + 0.18 * splay)];
        // Geometry coverage and separately bounded transport proposals. Native
        // pressure/flow already scales stamp alpha; don't repeatedly multiply it as
        // if this were a pigment mass. No 12x grant: each group contributes ≤1/12.
        let transfer = engagement / GROUPS as f64;
        let mobility = 0.55 + 0.45 * speed / (10.0 + speed);
        ContactMark {
            offset,
            radii,
            angle,
            coverage: engagement,
            transfer_weight: transfer,
            pickup_weight: transfer * p.pickup * mobility,
        }
    })
}

#[derive(Clone, Debug, PartialEq)]
pub struct BrushContact {
    parameters: Parameters,
    last: Option<Contact>,
}
impl BrushContact {
    pub fn new(parameters: Parameters) -> Result<Self, Error> {
        Ok(Self { parameters: parameters.validate()?, last: None })
    }
    pub fn last(&self) -> Option<&Contact> {
        self.last.as_ref()
    }
    pub fn reset(&mut self) {
        self.last = None;
    }
    /// Closed-form first-order spring x'=k(target-x); exact time subdivision for the same
    /// constant target/velocity, no explicit Euler instability. Piecewise-constant target
    /// uses the newest pose+causal segment velocity. Arbitrary resampling of changing
    /// nonlinear targets is not mathematically invariant and must not be claimed so.
    pub fn advance(&mut self, pose: Pose) -> Result<Contact, Error> {
        let pose = pose.validate()?;
        if let Some(old) = self.last
            && old.pose == pose
        {
            return Ok(old);
        }
        let p = self.parameters;
        let mut velocity = [0.0, 0.0];
        let mut dt = 0.0;
        let continuity = match self.last {
            None => Continuity::First,
            Some(_) if pose.break_before => Continuity::ExplicitBreak,
            Some(old) => {
                dt = pose.time_ms - old.pose.time_ms;
                if dt < 0.0 {
                    return Err(Error::TimeReversed);
                }
                if dt == 0.0 {
                    if old.pose == pose {
                        return Ok(old);
                    }
                    return Err(Error::ConflictingTimestamp);
                }
                if dt > MAX_GAP_MS {
                    Continuity::Gap
                } else {
                    let delta = sub(pose.position, old.pose.position);
                    let average_radius = 0.5 * (pose.radius_px + old.pose.radius_px);
                    let speed = len(delta) * 1000.0 / (dt.max(1e-12) * average_radius);
                    if speed > 0.0 {
                        // Normalize first for numerical safety at subnormal timestamps.
                        let d = len(delta);
                        if d > 0.0 {
                            velocity = mul(delta, speed.min(MAX_SPEED_RADII) / d);
                        }
                    }
                    Continuity::Continued
                }
            }
        };
        let lean_dir = [pose.azimuth.cos(), pose.azimuth.sin()];
        let lean_amount = pose.tilt.sin();
        let speed = len(velocity);
        let compliance = 1.0 - 0.70 * p.stiffness;
        // Drag trails the brush; static lean bends along known actual azimuth.
        // Denominator is in radii/sec, a virtual artistic response scale.
        let drag = mul(velocity, -0.48 * p.friction * compliance / (10.0 + speed));
        let lean = mul(lean_dir, 0.45 * p.lean * compliance * lean_amount);
        let raw = mul(add(lean, drag), pose.pressure.sqrt());
        let target = mul(raw, 0.65 / len(raw).max(0.65)); // bound every lobe within raster support
        let target_splay = (pose.pressure * (0.22 + 0.45 * p.splay) * compliance
            + lean_amount * pose.pressure * 0.14 * p.splay)
            .clamp(0.0, 0.7);
        let (bending, splay) = if continuity == Continuity::Continued {
            let old = self.last.ok_or(Error::Pose)?;
            let tau = p.relaxation_ms * (1.0 + 0.75 * (1.0 - p.stiffness));
            // exp_m1 retains meaningful updates even for submillisecond samples.
            let gain = -(-dt / tau).exp_m1();
            (mix2(old.bending, target, gain), mix(old.splay, target_splay, gain))
        } else {
            (target, target_splay)
        };
        let marks = geometry(p, pose, velocity, bending, splay);
        let contact = Contact { pose, continuity, velocity, bending, splay, marks };
        self.last = Some(contact);
        Ok(contact)
    }
}

/// A bounded per-layout bank: 4 pressure tiers × (straight, 4 slight and 4 strong
/// local-direction deflections). Actual stamp angle rotates the local mask. The bank is
/// intentionally a quantized geometry rendering of the continuous contact state, not the
/// continuous transport weights. No per-dab uploads and no 12× blending.
pub const MASK_STATES: usize = 36;
pub const MASK_RADIUS_SCALE: f64 = EXTENT;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MaskIndex {
    pressure: u8,
    deflection: u8,
}
impl MaskIndex {
    pub fn get(self) -> u32 {
        u32::from(self.pressure) * 9 + u32::from(self.deflection)
    }
    pub fn pressure_tier(self) -> u8 {
        self.pressure
    }
    pub fn deflection_class(self) -> u8 {
        self.deflection
    }
}
impl Contact {
    /// None for no actual contact: caller must suppress the mark, not invent a lowest tier.
    /// A geometric tier ignores the magnitude of pressure alpha; the actual native
    /// stamp keeps its post-easing pressure-flow response.
    pub fn mask_index(&self) -> Option<MaskIndex> {
        if self.active_groups() == 0 {
            return None;
        }
        let p = self.pose.pressure;
        let pressure = if p < 0.32 {
            0
        } else if p < 0.58 {
            1
        } else if p < 0.82 {
            2
        } else {
            3
        };
        let local = rotate(self.bending, -self.pose.ferrule_angle);
        let lean = rotate([self.pose.azimuth.cos(), self.pose.azimuth.sin()], -self.pose.ferrule_angle);
        // Quantized directional geometry incorporates obvious lean even where drag cancels it.
        let signal = add(local, mul(lean, 0.18 * p * self.pose.tilt.sin()));
        let strength = len(signal);
        let deflection = if strength < 0.045 {
            0
        } else {
            let [x, y] = signal;
            let angle = y.atan2(x);
            let direction = ((angle / (std::f64::consts::FRAC_PI_2)).round() as i32).rem_euclid(4) as u8;
            if strength < 0.22 { 1 + direction } else { 5 + direction }
        };
        Some(MaskIndex { pressure, deflection })
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct MaskBank {
    /// Exactly MASK_STATES masks, each MASK_LEN bytes. Own vector lifetime to borrow
    /// once into native Canvas::use_tip_set; do not generate/upload on every mark.
    pub images: Vec<Vec<u8>>,
}
impl MaskBank {
    pub fn build(parameters: Parameters) -> Result<Self, Error> {
        let p = parameters.validate()?;
        let representatives = [0.28, 0.48, 0.70, 0.95];
        let mut images = Vec::with_capacity(MASK_STATES);
        for pressure in representatives {
            for class in 0..9_u8 {
                let (deflection, dir, tilt) = match class {
                    0 => (0.0, 0, 0.0),
                    1..=4 => (0.13, class - 1, 0.25),
                    _ => (0.48, class - 5, 0.65),
                };
                let angle = f64::from(dir) * std::f64::consts::FRAC_PI_2;
                let pose = Pose {
                    position: [0., 0.],
                    radius_px: 1.0,
                    pressure,
                    tilt,
                    azimuth: angle,
                    ferrule_angle: 0.0,
                    time_ms: 0.0,
                    break_before: false,
                };
                let bend = [deflection * angle.cos(), deflection * angle.sin()];
                let compliance = 1.0 - 0.70 * p.stiffness;
                let splay = (pressure * (0.22 + 0.45 * p.splay) * compliance + tilt.sin() * pressure * 0.14 * p.splay)
                    .clamp(0.0, 0.7);
                let marks = geometry(p, pose, [0., 0.], bend, splay);
                let contact =
                    Contact { pose, continuity: Continuity::First, velocity: [0., 0.], bending: bend, splay, marks };
                let mut raster = contact.rasterize().bytes;
                let peak = raster.iter().copied().max().unwrap_or(0);
                // Relative local geometric mask. Native real alpha already carries pressure.
                // Normalizing an existing nonempty mark does not add a contact or pressure
                // floor. It avoids multiplying low-pressure opacity twice and reproducing
                // the earlier 8-bit pressure quantization failure.
                if peak > 0 {
                    for byte in &mut raster {
                        *byte = ((u16::from(*byte) * 255 + u16::from(peak) / 2) / u16::from(peak)) as u8;
                    }
                }
                images.push(raster.to_vec());
            }
        }
        Ok(Self { images })
    }
    pub fn mask(&self, index: MaskIndex) -> Option<&[u8]> {
        self.images.get(index.get() as usize).map(Vec::as_slice)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn pose(x: f64, y: f64, t: f64, p: f64) -> Pose {
        Pose {
            position: [x, y],
            radius_px: 10.0,
            pressure: p,
            tilt: 0.0,
            azimuth: 0.0,
            ferrule_angle: 0.0,
            time_ms: t,
            break_before: false,
        }
    }
    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-11, "{a} != {b}");
    }
    fn ras_energy(r: &Raster) -> u64 {
        r.bytes.iter().map(|&v| u64::from(v)).sum()
    }
    #[test]
    fn contact_is_pressure_and_layout_dependent_not_a_static_stamp() {
        let mut b = BrushContact::new(Parameters::default()).unwrap();
        let low = b.advance(pose(0., 0., 0., 0.28)).unwrap();
        b.reset();
        let high = b.advance(pose(0., 0., 0., 0.95)).unwrap();
        assert!(low.active_groups() > 0 && high.active_groups() > low.active_groups());
        assert!(high.splay > low.splay && high.maximum_reach() > low.maximum_reach());
        assert!(high.transfer_weight() > low.transfer_weight());
        assert!(ras_energy(&high.rasterize()) > ras_energy(&low.rasterize()));
        let flat = BrushContact::new(Parameters { layout: Layout::Flat, ..Parameters::default() })
            .unwrap()
            .advance(pose(0., 0., 0., 0.95))
            .unwrap();
        let fan = BrushContact::new(Parameters { layout: Layout::Fan, ..Parameters::default() })
            .unwrap()
            .advance(pose(0., 0., 0., 0.95))
            .unwrap();
        assert_ne!(high.rasterize(), flat.rasterize());
        assert_ne!(flat.rasterize(), fan.rasterize());
        assert_ne!(high.rasterize(), fan.rasterize());
    }
    #[test]
    fn opposed_lean_and_rotated_flat_change_actual_contact_geometry() {
        let mut b = BrushContact::new(Parameters { layout: Layout::Flat, ..Parameters::default() }).unwrap();
        let mut p = pose(0., 0., 0., 0.45);
        p.tilt = 0.9;
        let a = b.advance(p).unwrap();
        b.reset();
        p.azimuth = std::f64::consts::PI;
        let opposite = b.advance(p).unwrap();
        b.reset();
        assert!(a.bending[0] > 0.0 && opposite.bending[0] < 0.0);
        assert_ne!(a.rasterize(), opposite.rasterize());
        p.azimuth = 0.0;
        p.ferrule_angle = std::f64::consts::FRAC_PI_2;
        let turned = b.advance(p).unwrap();
        assert_ne!(a.rasterize(), turned.rasterize());
        assert!(a.marks.iter().any(|m| m.coverage > 0.0));
    }
    #[test]
    fn constant_condition_subdivision_is_exact_to_float_precision() {
        let mut a = BrushContact::new(Parameters::default()).unwrap();
        let mut b = a.clone();
        a.advance(pose(0., 0., 0., 0.8)).unwrap();
        b.advance(pose(0., 0., 0., 0.8)).unwrap();
        let whole = a.advance(pose(12., 0., 100., 0.8)).unwrap();
        for i in 1..=10 {
            b.advance(pose(1.2 * i as f64, 0., 10. * i as f64, 0.8)).unwrap();
        }
        let split = *b.last().unwrap();
        near(whole.bending[0], split.bending[0]);
        near(whole.bending[1], split.bending[1]);
        near(whole.splay, split.splay);
        near(whole.transfer_weight(), split.transfer_weight());
        assert_eq!(whole.rasterize(), split.rasterize());
        assert!(whole.bending[0] < 0.0);
    }
    #[test]
    fn reversal_has_lag_then_relaxes_without_overshoot() {
        let mut b = BrushContact::new(Parameters::default()).unwrap();
        b.advance(pose(0., 0., 0., 0.9)).unwrap();
        let trailing = b.advance(pose(20., 0., 100., 0.9)).unwrap();
        let reverse = b.advance(pose(18., 0., 105., 0.9)).unwrap();
        assert!(trailing.bending[0] < 0.0 && reverse.bending[0] < 0.0);
        let later = b.advance(pose(-2., 0., 205., 0.9)).unwrap();
        assert!(later.bending[0] > 0.0);
        let rest = b.advance(pose(-2., 0., 305., 0.9)).unwrap();
        assert!(rest.bending[0] >= 0.0 && rest.bending[0] < later.bending[0]);
    }
    #[test]
    fn zero_contact_pause_and_explicit_break_do_not_bridge() {
        let mut b = BrushContact::new(Parameters::default()).unwrap();
        let no = b.advance(pose(0., 0., 0., 0.)).unwrap();
        assert_eq!(no.active_groups(), 0);
        assert_eq!(ras_energy(&no.rasterize()), 0);
        assert_eq!(no.transfer_weight(), 0.0);
        assert_eq!(no.pickup_weight(), 0.0);
        b.advance(pose(2., 0., 10., 0.8)).unwrap();
        let gap = b.advance(pose(100., 50., 400., 0.8)).unwrap();
        assert_eq!(gap.continuity, Continuity::Gap);
        assert_eq!(gap.velocity, [0., 0.]);
        assert_eq!(gap.bending, [0., 0.]);
        let mut p = pose(600., 70., 0., 0.8);
        p.break_before = true;
        let reset = b.advance(p).unwrap();
        assert_eq!(reset.continuity, Continuity::ExplicitBreak);
        assert_eq!(reset.velocity, [0., 0.]);
    }
    #[test]
    fn invalid_or_conflicting_samples_are_atomic_and_duplicates_idempotent() {
        let mut b = BrushContact::new(Parameters::default()).unwrap();
        let a = pose(0., 0., 10., 0.8);
        let one = b.advance(a).unwrap();
        let held = b.clone();
        assert_eq!(b.advance(a), Ok(one));
        assert_eq!(b, held);
        assert_eq!(b.advance(pose(1., 0., 10., 0.8)), Err(Error::ConflictingTimestamp));
        assert_eq!(b, held);
        assert_eq!(b.advance(pose(0., 0., 9., 0.8)), Err(Error::TimeReversed));
        assert_eq!(b, held);
        assert_eq!(b.advance(pose(f64::NAN, 0., 11., 0.8)), Err(Error::Pose));
        assert_eq!(b, held);
        assert!(BrushContact::new(Parameters { relaxation_ms: f64::INFINITY, ..Parameters::default() }).is_err());
    }
    #[test]
    fn extremes_preserve_finite_bounded_contact_and_transport() {
        let mut b = BrushContact::new(Parameters {
            stiffness: 0.,
            relaxation_ms: 4.,
            splay: 1.,
            lean: 1.,
            friction: 1.,
            contact_softness: 0.05,
            pickup: 1.,
            layout: Layout::Fan,
        })
        .unwrap();
        let mut p = pose(0., 0., 0., 1.);
        p.radius_px = 0.25;
        p.tilt = std::f64::consts::FRAC_PI_2;
        b.advance(p).unwrap();
        p.position = [1e6, -1e6];
        p.time_ms = 1e-15;
        p.ferrule_angle = 1e6;
        let r = b.advance(p).unwrap();
        assert!(len(r.velocity) <= MAX_SPEED_RADII + 1e-8);
        assert!(r.maximum_reach() <= EXTENT);
        assert!(r.transfer_weight() <= 1.0 + 1e-12 && r.pickup_weight() <= r.transfer_weight() + 1e-12);
        assert!(r.marks.iter().all(|m| finite2(m.offset)
            && finite2(m.radii)
            && unit(m.coverage)
            && unit(m.transfer_weight)
            && unit(m.pickup_weight)));
    }
    #[test]
    fn bounded_local_mask_bank_covers_pressure_deflection_and_preserves_faint_contact() {
        for layout in [Layout::Round, Layout::Flat, Layout::Fan] {
            let p = Parameters { layout, ..Parameters::default() };
            let bank = MaskBank::build(p).unwrap();
            assert_eq!(bank.images.len(), MASK_STATES);
            assert!(bank.images.iter().all(|m| m.len() == MASK_LEN && m.iter().copied().max() == Some(255)));
            let distinct: std::collections::HashSet<_> = bank.images.iter().collect();
            assert_eq!(distinct.len(), MASK_STATES, "all local bank states distinct for {layout:?}");
            let mut model = BrushContact::new(p).unwrap();
            assert!(model.advance(pose(0., 0., 0., 0.)).unwrap().mask_index().is_none());
            model.reset();
            let faint = model.advance(pose(0., 0., 0., 0.20)).unwrap();
            let i = faint.mask_index().expect("real faint contact remains");
            assert_eq!(i.pressure_tier(), 0);
            assert_eq!(bank.mask(i).unwrap().iter().copied().max(), Some(255));
            model.reset();
            let firm = model.advance(pose(0., 0., 0., 0.95)).unwrap().mask_index().unwrap();
            assert_eq!(firm.pressure_tier(), 3);
            assert_ne!(bank.mask(i), bank.mask(firm));
            assert!(firm.get() < (MASK_STATES as u32));
        }
    }
}
