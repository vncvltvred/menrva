//! Continuous virtual multi-bundle contact for the CPU-owned Wet Material path.
//! Geometry only. Neither this module nor its weights own pigment, binder, alpha,
//! time-based material setting or the physical accuracy of a real brush.
use crate::oil_bristle::{Contact, Continuity, GROUPS, MASK_RADIUS_SCALE};

pub const BUNDLES: usize = GROUPS * 2;
pub const MAX_SIDE: usize = 256;
pub const MAX_PIXELS: usize = MAX_SIDE * MAX_SIDE;
pub const MAX_DABS: usize = 512;
/// Artist-controlled Q10 magnitude, not a measured fibre modulus.
pub const MAX_RIBBON_STRAIN: u16 = 1024;
/// Artist-controlled Q10 paired-bundle cohesion, not calibrated surface tension.
pub const MAX_BUNDLE_COHESION: u16 = 1024;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Contact,
    Time,
    Bounds,
    Budget,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Elastic {
    trail: [f64; 2],
    compression: f64,
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Lobe {
    offset: [f64; 2],
    radii: [f64; 2],
    angle: f64,
    engagement: f64,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Footprint {
    lobes: [Lobe; BUNDLES],
    peak: f64,
    pressure: f64,
}
fn finite2(a: [f64; 2]) -> bool {
    a.into_iter().all(f64::is_finite)
}
fn norm([x, y]: [f64; 2]) -> f64 {
    x.hypot(y)
}
fn add([x, y]: [f64; 2], [u, v]: [f64; 2]) -> [f64; 2] {
    [x + u, y + v]
}
fn mul([x, y]: [f64; 2], s: f64) -> [f64; 2] {
    [x * s, y * s]
}
fn rotate([x, y]: [f64; 2], s: f64, c: f64) -> [f64; 2] {
    [c * x - s * y, s * x + c * y]
}
fn soften(x: f64) -> f64 {
    let x = x.clamp(0., 1.);
    x * x * (3. - 2. * x)
}
fn ease(a: f64, b: f64, k: f64) -> f64 {
    a + (b - a) * k
}

/// Bounded canvas-axis shape strain. The two components encode an unoriented
/// axis at twice its angle, not a signed drag displacement. Thus a reversal
/// preserves its axis and a real change of direction rotates it causally.
/// Individual tuft trails above still own the signed drag displacement.
#[derive(Clone, Copy, Debug)]
struct RibbonWarp {
    xx: f64,
    xy: f64,
    yy: f64,
}
impl RibbonWarp {
    fn from_strain(strain: [f64; 2], strength: u16) -> Option<Self> {
        let length = norm(strain);
        if strength == 0 || length <= f64::EPSILON {
            return None;
        }
        // Positive, area-preserving map with principal stretches lambda and
        // 1/lambda. The virtual artistic limit is at most 1.60x per lobe.
        let lambda = 1. + 0.60 * f64::from(strength) / f64::from(MAX_RIBBON_STRAIN) * length.min(1.);
        let midpoint = (lambda + 1. / lambda) * 0.5;
        let deviation = (lambda - 1. / lambda) * 0.5;
        let [qx, qy] = mul(strain, 1. / length);
        Some(Self { xx: midpoint + deviation * qx, xy: deviation * qy, yy: midpoint - deviation * qx })
    }
    /// Transform the actual existing ellipse and recover its principal axes.
    /// Its area is unchanged before the already-existing support envelope.
    /// This does not transform offsets, raster alpha or material quantities.
    fn ellipse(self, [a, b]: [f64; 2], angle: f64) -> ([f64; 2], f64) {
        let (s, c) = angle.sin_cos();
        let u = [a * (self.xx * c + self.xy * s), a * (self.xy * c + self.yy * s)];
        let v = [b * (-self.xx * s + self.xy * c), b * (-self.xy * s + self.yy * c)];
        let xx = u[0] * u[0] + v[0] * v[0];
        let yy = u[1] * u[1] + v[1] * v[1];
        let xy = u[0] * u[1] + v[0] * v[1];
        let major = ((xx + yy + (xx - yy).hypot(2. * xy)) * 0.5).sqrt();
        // det(warp)=1; recover the smaller axis from the original determinant,
        // avoiding cancellation in the small eigenvalue.
        ([major, a * b / major], 0.5 * (2. * xy).atan2(xx - yy))
    }
}
fn ribbon_strain(previous: [f64; 2], velocity: [f64; 2], pressure: f64, dt: f64) -> [f64; 2] {
    // Explicit discontinuity (including first contact and >250ms gap) is
    // unloaded shape memory; no artificial deformation from a prior stroke.
    if dt == 0. {
        return [0.; 2];
    }
    let speed = norm(velocity);
    let target = if speed > 0. {
        let [x, y] = velocity.map(|v| v / speed);
        let load = pressure * speed / (12. + speed);
        mul([x * x - y * y, 2. * x * y], load)
    } else {
        [0.; 2]
    };
    // First-order relaxation: constant target has exact time subdivision.
    // This virtual 58ms timescale is NOT a calibrated bristle response.
    let gain = -(-dt / 58.).exp_m1();
    [ease(previous[0], target[0], gain), ease(previous[1], target[1], gain)]
}
/// Preserve the pair centroid and each pre-envelope ellipse while contracting
/// only the two active sibling centers. It has no stock or fluid state.
fn cohere_pair([a, b]: &mut [Lobe; 2], strength: u16) {
    if strength == 0 || a.engagement <= 0. || b.engagement <= 0. {
        return;
    }
    // Keep at least 3/8 of the original separation, an authored virtual limit.
    let keep = 1. - 0.625 * f64::from(strength) / f64::from(MAX_BUNDLE_COHESION);
    let middle = mul(add(a.offset, b.offset), 0.5);
    let half = mul(add(a.offset, mul(b.offset, -1.)), 0.5 * keep);
    a.offset = add(middle, half);
    b.offset = add(middle, mul(half, -1.));
}

fn bound_lobe(lobe: Lobe) -> Lobe {
    // Existing conservative envelope in the native expanded stamp radius.
    let outer = norm(lobe.offset) + lobe.radii.into_iter().fold(0., f64::max);
    let scale = (MASK_RADIUS_SCALE / outer.max(MASK_RADIUS_SCALE)).min(1.);
    Lobe { offset: mul(lobe.offset, scale), radii: mul(lobe.radii, scale), ..lobe }
}

impl Footprint {
    pub fn active(&self) -> usize {
        self.lobes.iter().filter(|l| l.engagement > 0.).count()
    }
    pub fn pressure(&self) -> f64 {
        self.pressure
    }
    /// Traceless orientation descriptor of the FINAL bounded, deformed
    /// canvas-space contact ellipses. Each engaged ellipse contributes its
    /// normalized squared-radius anisotropy, weighted by its own area and
    /// engagement. This is geometric, not a measured fluid mobility tensor.
    /// A circular or unengaged footprint supplies no directional preference.
    pub fn drag_anisotropy(&self) -> [f64; 2] {
        let mut sum = [0.; 2];
        let mut weight = 0.;
        for lobe in self.lobes.iter().filter(|l| l.engagement > 0.) {
            let [a, b] = lobe.radii;
            let (s, c) = lobe.angle.sin_cos();
            let w = a * b * lobe.engagement;
            let q = (a * a - b * b) / (a * a + b * b);
            sum[0] += w * q * (c * c - s * s);
            sum[1] += w * q * 2. * s * c;
            weight += w;
        }
        if weight > 0. { mul(sum, 1. / weight) } else { [0.; 2] }
    }
    /// Dimensionless relative geometric occupancy, NOT material or native pressure.
    pub fn coverage_at(&self, at: [f64; 2]) -> f64 {
        if self.peak <= 0. || !finite2(at) {
            return 0.;
        }
        self.lobes
            .iter()
            .filter(|l| l.engagement > 0.)
            .map(|l| {
                let (s, c) = l.angle.sin_cos();
                let [x, y] = rotate([at[0] - l.offset[0], at[1] - l.offset[1]], -s, c);
                let d = (x / l.radii[0]).hypot(y / l.radii[1]);
                soften((1. - d) * 5.) * l.engagement / self.peak
            })
            .fold(0., f64::max)
            .clamp(0., 1.)
    }
    /// Articulated contact, already in canvas axes relative to the admitted dab.
    /// Use real nominal radius (native expanded stamp radius / MASK_RADIUS_SCALE).
    /// Pixel-center samples of the same analytic geometry for any caller-chosen ROI.
    /// The caller must separately enforce the real complete footprint + flux halo.
    /// This routine NEVER normalizes by clipped ROI or adds native alpha/opacity.
    pub fn raster(&self, center: [f64; 2], radius: f64, rect: Rect) -> Result<Raster, Error> {
        if !finite2(center)
            || center.into_iter().any(|v| v.abs() > 16_777_216.)
            || !radius.is_finite()
            || !(0.1..=24.000_01).contains(&radius)
        {
            return Err(Error::Bounds);
        }
        let count = rect.count()?;
        let mut coverage = vec![0_f32; count];
        let mut work = Work::default();
        if self.peak <= 0. {
            return Ok(Raster { coverage, work });
        }
        let [x0, y0] = rect.origin;
        let [w, h] = rect.size;
        for l in self.lobes.iter().filter(|l| l.engagement > 0.) {
            let (s, c) = l.angle.sin_cos();
            let [a, b] = l.radii.map(|v| v * radius);
            let [x, y] = add(center, mul(l.offset, radius));
            let ex = (a * c).hypot(b * s);
            let ey = (a * s).hypot(b * c);
            let lo_x = ((x - ex - f64::from(x0) - 0.5).ceil() as i64).clamp(0, w as i64) as usize;
            let hi_x = ((x + ex - f64::from(x0) - 0.5).floor() as i64 + 1).clamp(0, w as i64) as usize;
            let lo_y = ((y - ey - f64::from(y0) - 0.5).ceil() as i64).clamp(0, h as i64) as usize;
            let hi_y = ((y + ey - f64::from(y0) - 0.5).floor() as i64 + 1).clamp(0, h as i64) as usize;
            if lo_x >= hi_x || lo_y >= hi_y {
                continue;
            }
            let gain = l.engagement / self.peak;
            // Per-lobe sin/cos, inverse radii and support bounds only once.
            let ia = 1. / a;
            let ib = 1. / b;
            for iy in lo_y..hi_y {
                let dy = f64::from(y0) + iy as f64 + 0.5 - y;
                let dx = f64::from(x0) + lo_x as f64 + 0.5 - x;
                let mut u = (c * dx + s * dy) * ia;
                let mut v = (-s * dx + c * dy) * ib;
                for ix in lo_x..hi_x {
                    work.visits += 1;
                    let d2 = u * u + v * v;
                    if d2 < 1. {
                        let value = (soften((1. - d2.sqrt()) * 5.) * gain) as f32;
                        // Indexed only by validated bounded rect and clipped lobe.
                        if let Some(cell) = coverage.get_mut(iy * w + ix) {
                            *cell = cell.max(value);
                        }
                    }
                    u += c * ia;
                    v -= s * ib;
                }
            }
        }
        // Geometry is relative to actual center, not re-fit to canvas edge.
        Ok(Raster { coverage, work })
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub origin: [i32; 2],
    pub size: [usize; 2],
}
impl Rect {
    fn count(self) -> Result<usize, Error> {
        if self.size.into_iter().any(|v| v == 0 || v > MAX_SIDE)
            || self.origin.into_iter().any(|v| v.unsigned_abs() > 16_777_216)
        {
            return Err(Error::Bounds);
        }
        let [w, h] = self.size;
        w.checked_mul(h).filter(|&n| n <= MAX_PIXELS).ok_or(Error::Bounds)
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Work {
    pub visits: usize,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Raster {
    pub coverage: Vec<f32>,
    pub work: Work,
}
#[derive(Clone, Debug, PartialEq)]
pub struct ContinuousBrush {
    state: [Elastic; BUNDLES],
    last: Option<(Contact, Footprint)>,
    ribbon_strength: u16,
    ribbon_strain: [f64; 2],
    bundle_cohesion: u16,
}
impl Default for ContinuousBrush {
    fn default() -> Self {
        Self {
            state: [Elastic::default(); BUNDLES],
            last: None,
            ribbon_strength: 0,
            ribbon_strain: [0.; 2],
            bundle_cohesion: 0,
        }
    }
}
impl ContinuousBrush {
    /// The neutral value executes the original geometry exactly. Strength is
    /// frozen at construction and cloned along with the native replay state.
    pub fn with_ribbon_strength(strength: u16) -> Result<Self, Error> {
        Self::with_contact_controls(strength, 0)
    }
    /// Separate virtual center cohesion and directional ellipse strain, frozen
    /// with each native stroke. Neither setting changes actual pressure.
    pub fn with_contact_controls(ribbon_strength: u16, bundle_cohesion: u16) -> Result<Self, Error> {
        if ribbon_strength > MAX_RIBBON_STRAIN || bundle_cohesion > MAX_BUNDLE_COHESION {
            return Err(Error::Contact);
        }
        Ok(Self { ribbon_strength, bundle_cohesion, ..Self::default() })
    }
    pub fn reset(&mut self) {
        *self =
            Self { ribbon_strength: self.ribbon_strength, bundle_cohesion: self.bundle_cohesion, ..Self::default() };
    }
    /// Advance exactly once per admitted base Contact. The existing native coarse spring
    /// already owns causal speed, basic pressure, ferrule, tilt and explicit discontinuity.
    /// Paired sub-bundles have unequal relaxation and load. No extra alpha or material.
    pub fn advance(&mut self, base: Contact) -> Result<Footprint, Error> {
        let pose = base.pose.validate().map_err(|_| Error::Contact)?;
        if !finite2(base.velocity)
            || norm(base.velocity) > 300.00001
            || base.marks.iter().any(|m| {
                !finite2(m.offset)
                    || norm(m.offset) > 2.5
                    || !finite2(m.radii)
                    || m.radii.into_iter().any(|v| !(0.01..=1.).contains(&v))
                    || !m.angle.is_finite()
                    || !(0.0..=1.0).contains(&m.coverage)
            })
        {
            return Err(Error::Contact);
        }
        if let Some((old, foot)) = &self.last
            && *old == base
        {
            return Ok(foot.clone());
        }
        let dt = if matches!(base.continuity, Continuity::Continued) {
            let old = self.last.as_ref().ok_or(Error::Time)?.0;
            let dt = pose.time_ms - old.pose.time_ms;
            if dt <= 0. || dt > 250. {
                return Err(Error::Time);
            }
            dt
        } else {
            0.
        };
        let (s, c) = pose.ferrule_angle.sin_cos();
        let [vx, vy] = rotate(base.velocity, -s, c);
        let speed = norm(base.velocity);
        let (strain, warp) = if self.ribbon_strength == 0 {
            ([0.; 2], None)
        } else {
            let strain = ribbon_strain(self.ribbon_strain, base.velocity, pose.pressure, dt);
            (strain, RibbonWarp::from_strain(strain, self.ribbon_strength))
        };
        // First contact, an explicit break or a gap is a fresh mechanical
        // state. Using old + (target - old) at gain 1 can retain rounding
        // from the old compression; starting from default matches a fresh
        // brush bit-for-bit, including the original first-contact arithmetic.
        let mut next = if dt == 0. { [Elastic::default(); BUNDLES] } else { self.state };
        let mut lobes = [Lobe::default(); BUNDLES];
        for (i, ((state, lobe), mark)) in
            next.iter_mut().zip(&mut lobes).zip(base.marks.iter().flat_map(|m| [m, m])).enumerate()
        {
            let side = if i % 2 == 0 { -1. } else { 1. };
            // Paired fibre groups are authored geometry, not measured individual hairs.
            // A stiffer half trails less and recovers faster; outer and inner tufts
            // differ in compliance. Follow actual causal direction in ferrule axes.
            let compliance = if side < 0. { 0.62 } else { 1.0 };
            let tau = if side < 0. { 22. } else { 76. };
            let slip = 1. / (12. + speed);
            // Ferrule axes admit different longitudinal/transverse drag response.
            let target = mul([-0.10 * vx * slip, -0.16 * vy * slip], compliance * pose.pressure.sqrt());
            let target_load = mark.coverage * (if side < 0. { 0.94 } else { 1.0 });
            let gain = if dt == 0. { 1. } else { -(-dt / tau).exp_m1() };
            state.trail = [ease(state.trail[0], target[0], gain), ease(state.trail[1], target[1], gain)];
            state.compression = ease(state.compression, target_load, gain);
            // No contact at a lifted pen or a nonengaged base group, even if it
            // retains historical compression. Immediate small engaged component
            // avoids inventing an initial dead interval.
            let engagement = if pose.pressure == 0. || mark.coverage == 0. {
                0.
            } else {
                mark.coverage * (0.40 + 0.60 * state.compression)
            };
            let load = state.compression.clamp(0., 1.);
            let local = add([side * mark.radii[0] * 0.34, 0.], state.trail);
            let offset = add(mark.offset, rotate(local, s, c));
            let radii = [mark.radii[0] * (0.64 + 0.12 * load), mark.radii[1] * (0.90 + 0.20 * load)];
            let angle = mark.angle + side * (0.04 + 0.20 * load) + state.trail[1] * 0.65;
            let (radii, angle) = warp.map_or((radii, angle), |w| w.ellipse(radii, angle));
            let raw = Lobe { offset, radii, angle, engagement };
            // The default is the old envelope at the original position, with
            // no pair pass. The opt-in acts before that same envelope.
            *lobe = if self.bundle_cohesion == 0 { bound_lobe(raw) } else { raw };
        }
        if self.bundle_cohesion > 0 {
            for pair in lobes.as_chunks_mut::<2>().0 {
                cohere_pair(pair, self.bundle_cohesion);
                for lobe in pair {
                    *lobe = bound_lobe(*lobe);
                }
            }
        }
        let peak = lobes.iter().map(|l| l.engagement).fold(0., f64::max);
        let footprint = Footprint { lobes, peak, pressure: pose.pressure };
        self.state = next;
        self.ribbon_strain = strain;
        self.last = Some((base, footprint.clone()));
        Ok(footprint)
    }
}
// Constant-time persistent journal for native replay/checkpoints. A cloned
// builder shares an immutable prefix and its own state, never mutable history.
use std::sync::Arc;
#[derive(Clone, Debug)]
struct Node {
    previous: Option<Arc<Node>>,
    footprint: Footprint,
}
#[derive(Clone, Debug, Default)]
pub struct Journal {
    tail: Option<Arc<Node>>,
    len: usize,
    overflow: bool,
}
impl Journal {
    pub fn push(&mut self, footprint: Footprint) -> Result<u32, Error> {
        if self.len >= MAX_DABS {
            self.overflow = true;
            return Err(Error::Budget);
        }
        let id = self.len as u32;
        self.tail = Some(Arc::new(Node { previous: self.tail.clone(), footprint }));
        self.len += 1;
        Ok(id)
    }
    /// Exactly bounded settled order; no guessed fallback on overflow.
    pub fn settled(&self) -> Result<Vec<Footprint>, Error> {
        if self.overflow {
            return Err(Error::Budget);
        }
        let mut out = Vec::with_capacity(self.len);
        let mut p = self.tail.as_deref();
        while let Some(node) = p {
            out.push(node.footprint.clone());
            p = node.previous.as_deref();
        }
        if out.len() != self.len {
            return Err(Error::Contact);
        }
        out.reverse();
        Ok(out)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::oil_bristle::{BrushContact, Layout, Parameters, Pose};
    fn pose(x: f64, t: f64, p: f64) -> Pose {
        Pose {
            position: [x, 0.],
            radius_px: 10.,
            pressure: p,
            tilt: 0.55,
            azimuth: 0.3,
            ferrule_angle: 0.18,
            time_ms: t,
            break_before: false,
        }
    }
    fn make() -> (BrushContact, ContinuousBrush) {
        (
            BrushContact::new(Parameters { layout: Layout::Flat, ..Parameters::default() }).unwrap(),
            ContinuousBrush::default(),
        )
    }
    fn advance(a: &mut BrushContact, b: &mut ContinuousBrush, p: Pose) -> Footprint {
        b.advance(a.advance(p).unwrap()).unwrap()
    }
    fn roi() -> Rect {
        Rect { origin: [-24, -24], size: [48, 48] }
    }
    #[test]
    fn continuous_low_pressure_contact_and_exact_no_contact() {
        let (mut a, mut b) = make();
        let low = advance(&mut a, &mut b, pose(0., 0., 0.2));
        let high = advance(&mut a, &mut b, pose(0., 40., 0.9));
        assert!(low.active() > 0 && high.active() > low.active());
        let r = low.raster([0., 0.], 10., roi()).unwrap();
        assert!(r.coverage.iter().any(|&x| x > 0.25));
        let zero = advance(&mut a, &mut b, pose(0., 50., 0.));
        assert_eq!(zero.raster([0., 0.], 10., roi()).unwrap().coverage.iter().copied().fold(0., f32::max), 0.);
    }
    #[test]
    fn distinct_continuous_shapes_within_same_cached_tier() {
        let (mut a, mut b) = make();
        let x = a.advance(pose(0., 0., 0.69)).unwrap();
        let f = b.advance(x).unwrap();
        let y = a.advance(pose(0., 1., 0.71)).unwrap();
        let g = b.advance(y).unwrap();
        assert_eq!(x.mask_index(), y.mask_index());
        assert_ne!(f.raster([0., 0.], 10., roi()).unwrap().coverage, g.raster([0., 0.], 10., roi()).unwrap().coverage);
    }
    #[test]
    fn history_changes_equal_final_pose_and_duplicate_is_idempotent() {
        let (mut a, mut b) = make();
        let (mut c, mut d) = make();
        advance(&mut a, &mut b, pose(0., 0., 0.9));
        advance(&mut c, &mut d, pose(20., 0., 0.9));
        advance(&mut a, &mut b, pose(10., 50., 0.9));
        advance(&mut c, &mut d, pose(10., 50., 0.9));
        let p = pose(10., 55., 0.9);
        let x = advance(&mut a, &mut b, p);
        let y = advance(&mut c, &mut d, p);
        assert_ne!(x, y);
        let held = b.clone();
        assert_eq!(b.advance(a.advance(p).unwrap()).unwrap(), x);
        assert_eq!(b, held);
        let mut broken = p;
        broken.time_ms = 0.;
        broken.break_before = true;
        assert_eq!(advance(&mut a, &mut b, broken), advance(&mut c, &mut d, broken));
    }
    #[test]
    fn raster_matches_scalar_and_clipped_crop_no_refit() {
        let (mut a, mut b) = make();
        let f = advance(&mut a, &mut b, pose(0., 0., 0.84));
        let r = f.raster([0.25, 0.75], 10., roi()).unwrap();
        let (rows, remainder) = r.coverage.as_chunks::<48>();
        assert!(remainder.is_empty());
        assert_eq!(rows.len(), 48);
        for (y, row) in rows.iter().enumerate() {
            for (x, &v) in row.iter().enumerate() {
                let p = [(x as f64 - 24. + 0.5 - 0.25) / 10., (y as f64 - 24. + 0.5 - 0.75) / 10.];
                assert!((f64::from(v) - f.coverage_at(p)).abs() < 1e-6);
            }
        }
        let crop = f.raster([0.25, 0.75], 10., Rect { origin: [-8, -6], size: [16, 12] }).unwrap();
        let (rows, remainder) = crop.coverage.as_chunks::<16>();
        assert!(remainder.is_empty());
        assert_eq!(rows.len(), 12);
        for (y, row) in rows.iter().enumerate() {
            for (&a, &b) in row.iter().zip(&r.coverage[(y + 18) * 48 + 16..(y + 18) * 48 + 32]) {
                assert!((a - b).abs() < 1e-6);
            }
        }
        assert!(r.work.visits < 48 * 48 * BUNDLES / 4);
    }
    #[test]
    fn rejects_bad_bounds_and_atomic_invalid_contact() {
        let (mut a, mut b) = make();
        let f = advance(&mut a, &mut b, pose(0., 0., 0.9));
        assert_eq!(f.raster([0., 0.], 10., Rect { origin: [0, 0], size: [257, 1] }), Err(Error::Bounds));
        assert_eq!(f.raster([0., 0.], f64::NAN, roi()), Err(Error::Bounds));
        let held = b.clone();
        let mut invalid = *a.last().unwrap();
        invalid.marks[0].coverage = f64::NAN;
        assert_eq!(b.advance(invalid), Err(Error::Contact));
        assert_eq!(b, held);
    }
    #[test]
    fn maximum_native_footprint_has_bounded_finite_support() {
        let (mut a, mut b) = make();
        let mut p = pose(0., 0., 1.);
        p.tilt = std::f64::consts::FRAC_PI_2;
        advance(&mut a, &mut b, p);
        p.position = [500., -500.];
        p.time_ms = 100.;
        let f = advance(&mut a, &mut b, p);
        let r = f.raster([0., 0.], 24., Rect { origin: [-61, -61], size: [122, 122] }).unwrap();
        assert_eq!(r.coverage.len(), 122 * 122);
        assert!(r.coverage.iter().all(|&v| (0.0..=1.0).contains(&v)));
        assert!(r.coverage.iter().any(|&v| v > 0.));
        assert!(r.work.visits < 122 * 122 * BUNDLES / 4);
        assert_eq!(f.coverage_at([2.500001, 0.]), 0.);
    }
    #[test]
    #[ignore = "release-mode timing receipt, not a unit-test threshold"]
    fn benchmark_continuous_roi() {
        use std::{hint::black_box, time::Instant};
        let (mut a, mut b) = make();
        let rect = Rect { origin: [-61, -61], size: [122, 122] };
        let start = Instant::now();
        let mut visits = 0usize;
        for i in 0..512 {
            let p = pose((i % 30) as f64, i as f64 * 2., 0.4 + (i % 60) as f64 / 100.);
            let f = advance(&mut a, &mut b, p);
            let r = f.raster([0.1, 0.3], 24., rect).unwrap();
            visits += r.work.visits;
            black_box(r.coverage);
        }
        eprintln!("CONTINUOUS ROI BENCH 512 dabs, visits={visits}, elapsed={:?}", start.elapsed());
        assert!(visits < 512 * 122 * 122 * BUNDLES / 4);
    }
    #[test]
    fn virtual_ribbon_strain_rotates_recovers_and_preserves_pre_envelope_area() {
        // Independent ellipse support: a circle stretches with actual motion
        // along its axis, not along the screen or the ferrule by default.
        let x = RibbonWarp::from_strain([1., 0.], MAX_RIBBON_STRAIN).unwrap();
        let y = RibbonWarp::from_strain([-1., 0.], MAX_RIBBON_STRAIN).unwrap();
        let axis_extent = |r: [f64; 2], a: f64| {
            let (s, c) = a.sin_cos();
            [(r[0] * c).hypot(r[1] * s), (r[0] * s).hypot(r[1] * c)]
        };
        let (rx, ax) = x.ellipse([0.3, 0.3], 0.71);
        let (ry, ay) = y.ellipse([0.3, 0.3], -0.52);
        let ex = axis_extent(rx, ax);
        let ey = axis_extent(ry, ay);
        assert!((ex[0] - 0.48).abs() < 1e-12 && (ex[1] - 0.1875).abs() < 1e-12);
        assert!((ey[1] - 0.48).abs() < 1e-12 && (ey[0] - 0.1875).abs() < 1e-12);
        for (strain, strength) in [([0.3, -0.6], 512), ([-0.72, 0.5], 1024), ([0.1, 0.01], 1)] {
            let w = RibbonWarp::from_strain(strain, strength).unwrap();
            assert!((w.xx * w.yy - w.xy * w.xy - 1.).abs() < 1e-12);
            for a in [-2.1, 0., 0.3, 1.7] {
                let (r, angle) = w.ellipse([0.17, 0.31], a);
                assert!((r[0] * r[1] - 0.17 * 0.31).abs() < 1e-12 && angle.is_finite());
            }
        }
        assert!(RibbonWarp::from_strain([1., 0.], 0).is_none());
        assert!(RibbonWarp::from_strain([0.; 2], MAX_RIBBON_STRAIN).is_none());
        // Real analytic contact poses, exact same supplied input to neutral
        // and strain modes; positive contact is not a new opacity source.
        let (mut a, mut legacy) = make();
        let mut neutral = ContinuousBrush::with_ribbon_strength(0).unwrap();
        let mut ribbon = ContinuousBrush::with_ribbon_strength(MAX_RIBBON_STRAIN).unwrap();
        assert!(ContinuousBrush::with_ribbon_strength(MAX_RIBBON_STRAIN + 1).is_err());
        let mut p = pose(0., 0., 0.9);
        let base = a.advance(p).unwrap();
        let first = legacy.advance(base).unwrap();
        assert_eq!(neutral.advance(base).unwrap(), first);
        assert_eq!(ribbon.advance(base).unwrap(), first);
        p.position = [10., 0.];
        p.time_ms = 50.;
        let base = a.advance(p).unwrap();
        let old = legacy.advance(base).unwrap();
        let f = ribbon.advance(base).unwrap();
        assert_eq!(neutral.advance(base).unwrap(), old);
        assert_eq!(legacy, neutral);
        assert_ne!(f, old);
        assert_eq!((f.peak, f.pressure, f.active()), (old.peak, old.pressure, old.active()));
        assert!(f.lobes.iter().zip(&old.lobes).all(|(r, o)| r.engagement == o.engagement));
        assert!(ribbon.ribbon_strain[0] > 0.1 && ribbon.ribbon_strain[1].abs() < 1e-12);
        let held = ribbon.clone();
        assert_eq!(ribbon.advance(base).unwrap(), f);
        assert_eq!(ribbon, held);
        let mut rest = held.clone();
        let mut rest_base = a.clone();
        let q = norm(rest.ribbon_strain);
        p.time_ms = 100.;
        rest.advance(rest_base.advance(p).unwrap()).unwrap();
        assert!(norm(rest.ribbon_strain) < q && norm(rest.ribbon_strain) > 0.);
        // A fast vertical change first retains the horizontal axis, then
        // flexes into the new motion instead of snapping on the first sample.
        p.position = [10., 1.];
        p.time_ms = 55.;
        ribbon.advance(a.advance(p).unwrap()).unwrap();
        assert!(ribbon.ribbon_strain[0] > 0.);
        p.position = [10., 21.];
        p.time_ms = 155.;
        let turned = ribbon.advance(a.advance(p).unwrap()).unwrap();
        assert!(ribbon.ribbon_strain[0] < 0.);
        let raster = turned.raster([0., 0.], 24., Rect { origin: [-61, -61], size: [122, 122] }).unwrap();
        assert!(raster.coverage.iter().any(|&v| v > 0.));
        assert!(raster.coverage.iter().all(|&v| (0.0..=1.0).contains(&v)));
        assert!(
            turned
                .lobes
                .iter()
                .all(|l| norm(l.offset) + l.radii.into_iter().fold(0., f64::max) <= MASK_RADIUS_SCALE + 1e-12)
        );
        assert!(raster.work.visits < 122 * 122 * BUNDLES / 4);
        // An independent low-load path produces less shape strain; zero
        // pressure is still zero geometric contact despite retained strain.
        let (mut low_base, _) = make();
        let mut low = ContinuousBrush::with_ribbon_strength(MAX_RIBBON_STRAIN).unwrap();
        low.advance(low_base.advance(pose(0., 0., 0.2)).unwrap()).unwrap();
        low.advance(low_base.advance(pose(10., 50., 0.2)).unwrap()).unwrap();
        assert!(norm(low.ribbon_strain) > 0. && norm(low.ribbon_strain) < norm(held.ribbon_strain));
        p.pressure = 0.;
        p.time_ms = 170.;
        let zero = ribbon.advance(a.advance(p).unwrap()).unwrap();
        assert_eq!(zero.active(), 0);
        assert!(zero.raster([0., 0.], 10., roi()).unwrap().coverage.iter().all(|&v| v == 0.));
        p.pressure = 0.9;
        p.time_ms = 471.;
        let gap = a.advance(p).unwrap();
        let f = ribbon.advance(gap).unwrap();
        assert_eq!(ribbon.ribbon_strain, [0.; 2]);
        assert_eq!(f, ContinuousBrush::default().advance(gap).unwrap());
        ribbon.reset();
        assert_eq!(ribbon, ContinuousBrush::with_ribbon_strength(MAX_RIBBON_STRAIN).unwrap());
        // No new orientation at a reverse of the same movement axis.
        let u = ribbon_strain([0.; 2], [20., 0.], 0.9, 50.);
        assert_eq!(u, ribbon_strain([0.; 2], [-20., 0.], 0.9, 50.));
        let split = ribbon_strain(ribbon_strain([0.; 2], [20., 0.], 0.9, 20.), [20., 0.], 0.9, 30.);
        assert!((u[0] - split[0]).abs() < 1e-12 && u[1] == split[1]);
        let subnormal = ribbon_strain([0.; 2], [f64::from_bits(1), 0.], 1., 8.);
        assert!(finite2(subnormal));
    }
    #[test]
    fn virtual_bundle_cohesion_contracts_only_centers_and_preserves_native_contact() {
        // Independent exact dyadic coordinate fixture; a maximum keeps 3/8
        // of the separation. Radii, angle, load and midpoint are unmodified.
        let original = [
            Lobe { offset: [-0.5, 0.25], radii: [0.25, 0.375], angle: 0.5, engagement: 0.75 },
            Lobe { offset: [0.75, -0.5], radii: [0.375, 0.125], angle: -0.5, engagement: 1. },
        ];
        let mut half = original;
        let mut full = original;
        cohere_pair(&mut half, 512);
        cohere_pair(&mut full, MAX_BUNDLE_COHESION);
        assert_eq!(full[0].offset, [-0.109375, 0.015625]);
        assert_eq!(full[1].offset, [0.359375, -0.265625]);
        let sum = add(original[0].offset, original[1].offset);
        for pair in [half, full] {
            assert_eq!(add(pair[0].offset, pair[1].offset), sum);
            for (lobe, old) in pair.into_iter().zip(original) {
                assert_eq!(Lobe { offset: old.offset, ..lobe }, old);
            }
        }
        let separation = |pair: [Lobe; 2]| norm(add(pair[0].offset, mul(pair[1].offset, -1.)));
        assert!((separation(half) / separation(original) - 0.6875).abs() < 1e-12);
        assert!((separation(full) / separation(original) - 0.375).abs() < 1e-12);
        let mut neutral = original;
        cohere_pair(&mut neutral, 0);
        assert_eq!(neutral, original);
        let mut inactive = original;
        inactive[1].engagement = 0.;
        let held = inactive;
        cohere_pair(&mut inactive, MAX_BUNDLE_COHESION);
        assert_eq!(inactive, held);

        let (mut coarse, mut plain) = make();
        let mut explicit = ContinuousBrush::with_contact_controls(0, 0).unwrap();
        let mut cohesive = ContinuousBrush::with_contact_controls(0, MAX_BUNDLE_COHESION).unwrap();
        let mut combined = ContinuousBrush::with_contact_controls(768, MAX_BUNDLE_COHESION).unwrap();
        assert!(ContinuousBrush::with_contact_controls(0, MAX_BUNDLE_COHESION + 1).is_err());
        assert!(ContinuousBrush::with_contact_controls(MAX_RIBBON_STRAIN + 1, 0).is_err());
        for (x, time, pressure) in [(0., 0., 0.9), (6., 25., 0.9), (9., 50., 0.3), (9., 80., 0.)] {
            let base = coarse.advance(pose(x, time, pressure)).unwrap();
            let old = plain.advance(base).unwrap();
            assert_eq!(explicit.advance(base).unwrap(), old);
            let contact = cohesive.advance(base).unwrap();
            let both = combined.advance(base).unwrap();
            assert_eq!(plain, explicit);
            assert_eq!(cohesive.state, plain.state);
            assert_eq!(combined.state, plain.state);
            for changed in [&contact, &both] {
                assert_eq!((changed.peak, changed.pressure, changed.active()), (old.peak, old.pressure, old.active()));
                assert!(changed.lobes.iter().zip(&old.lobes).all(|(a, b)| a.engagement == b.engagement));
                assert!(
                    changed
                        .lobes
                        .iter()
                        .all(|l| norm(l.offset) + l.radii.into_iter().fold(0., f64::max) <= MASK_RADIUS_SCALE + 1e-12)
                );
                let raster = changed.raster([0.25, 0.75], 24., Rect { origin: [-61, -61], size: [122, 122] }).unwrap();
                assert!(raster.coverage.iter().all(|&v| (0.0..=1.0).contains(&v)));
                assert!(raster.work.visits < 122 * 122 * BUNDLES / 4);
                if pressure == 0. {
                    assert!(raster.coverage.iter().all(|&v| v == 0.));
                }
            }
            if pressure > 0. {
                assert_ne!(
                    contact.raster([0., 0.], 10., roi()).unwrap().coverage,
                    old.raster([0., 0.], 10., roi()).unwrap().coverage
                );
            }
            if time == 25. {
                assert_ne!(both, contact, "directional ellipse strain remains independent");
            }
            let replay = cohesive.clone();
            assert_eq!(cohesive.advance(base).unwrap(), contact);
            assert_eq!(cohesive, replay);
        }
        // On a gap, the selected control is still geometry-only; it owns
        // no mechanical state distinct from the ordinary continuous model.
        let base = coarse.advance(pose(9., 400., 0.9)).unwrap();
        let old_gap = plain.advance(base).unwrap();
        let cohesive_gap = cohesive.advance(base).unwrap();
        assert_eq!(cohesive.state, plain.state);
        assert_ne!(cohesive_gap, old_gap);
        cohesive.reset();
        assert_eq!(cohesive, ContinuousBrush::with_contact_controls(0, MAX_BUNDLE_COHESION).unwrap());
    }

    #[test]
    fn actual_bundle_break_and_gap_reset_compression_exactly() {
        // Use the real Flat coarse contact, not a forged contact mark. A
        // large initial compression and small positive engagement after a
        // discontinuity expose the old gain-one cancellation.
        let params = Parameters { layout: Layout::Flat, ..Parameters::default() };
        let high = Pose { tilt: 0., azimuth: 0., ferrule_angle: 0., ..pose(0., 0., 0.9) };
        let mut old_mixing_would_differ = false;
        for strength in [0, MAX_RIBBON_STRAIN] {
            for is_gap in [false, true] {
                for pressure in [0.14, 0.15, 0.16, 0.20, 0.25, 0.30] {
                    let mut base = BrushContact::new(params).unwrap();
                    let mut actual = ContinuousBrush::with_ribbon_strength(strength).unwrap();
                    actual.advance(base.advance(high).unwrap()).unwrap();
                    let before = actual.state;
                    let low =
                        Pose { time_ms: if is_gap { 400. } else { 40. }, pressure, break_before: !is_gap, ..high };
                    let contact = base.advance(low).unwrap();
                    assert_eq!(contact.continuity, if is_gap { Continuity::Gap } else { Continuity::ExplicitBreak });
                    for (i, old) in before.iter().enumerate() {
                        let target = contact.marks[i / 2].coverage * if i % 2 == 0 { 0.94 } else { 1. };
                        old_mixing_would_differ |= target > 0. && ease(old.compression, target, 1.) != target;
                    }
                    let mut fresh = ContinuousBrush::with_ribbon_strength(strength).unwrap();
                    let expected = fresh.advance(contact).unwrap();
                    let result = actual.advance(contact).unwrap();
                    assert_eq!(actual, fresh, "exact fresh mechanical state, not just approximate coverage");
                    assert_eq!(result, expected);
                    assert_eq!(
                        result.raster([0.25, 0.75], 10., roi()).unwrap(),
                        expected.raster([0.25, 0.75], 10., roi()).unwrap()
                    );
                }
            }
        }
        assert!(old_mixing_would_differ, "actual coarse load sequence distinguishes the previous gain-one update");
        // Ordinary continued input still retains history at the exact
        // original relaxation gains, rather than snapping to the target.
        let mut base = BrushContact::new(params).unwrap();
        let mut active = ContinuousBrush::default();
        active.advance(base.advance(high).unwrap()).unwrap();
        let before = active.state;
        let low = base.advance(Pose { time_ms: 40., pressure: 0.2, ..high }).unwrap();
        assert_eq!(low.continuity, Continuity::Continued);
        active.advance(low).unwrap();
        let mut residual = false;
        for (i, (old, new)) in before.iter().zip(active.state).enumerate() {
            let tau = if i % 2 == 0 { 22. } else { 76. };
            let target = low.marks[i / 2].coverage * if i % 2 == 0 { 0.94 } else { 1. };
            let gain = -(-40_f64 / tau).exp_m1();
            assert_eq!(new.compression, ease(old.compression, target, gain));
            residual |= new.compression != target;
        }
        assert!(residual);
    }

    #[test]
    fn actual_final_ellipse_orientation_is_bounded_unoriented_and_uses_deformation() {
        let lobe = Lobe { radii: [0.5, 0.25], angle: std::f64::consts::FRAC_PI_4, engagement: 1., ..Lobe::default() };
        let mut f = Footprint { lobes: [Lobe::default(); BUNDLES], peak: 1., pressure: 1. };
        f.lobes[0] = lobe;
        let q = f.drag_anisotropy();
        assert!(q[0].abs() < 1e-12 && (q[1] - 0.6).abs() < 1e-12);
        f.lobes[0].angle += std::f64::consts::PI;
        let reverse = f.drag_anisotropy();
        assert!((reverse[0] - q[0]).abs() < 1e-12 && (reverse[1] - q[1]).abs() < 1e-12);
        f.lobes[0] = lobe;
        f.lobes[1] = Lobe { angle: -std::f64::consts::FRAC_PI_4, ..lobe };
        assert!(norm(f.drag_anisotropy()) < 1e-12);
        f.lobes[1].engagement = 0.;
        f.lobes[0].radii = [0.5, 0.5];
        assert_eq!(f.drag_anisotropy(), [0.; 2]);
        f.lobes[0].engagement = 0.;
        assert_eq!(f.drag_anisotropy(), [0.; 2]);

        // Two actual continuous builders see the identical coarse input.
        // Only the actual final directional ellipse warp differs.
        let (mut coarse, _) = make();
        let mut plain = ContinuousBrush::with_contact_controls(0, 700).unwrap();
        let mut ribbon = ContinuousBrush::with_contact_controls(MAX_RIBBON_STRAIN, 700).unwrap();
        let first = coarse.advance(pose(0., 0., 0.9)).unwrap();
        let a = plain.advance(first).unwrap();
        let b = ribbon.advance(first).unwrap();
        assert!(norm(add(a.drag_anisotropy(), mul(b.drag_anisotropy(), -1.))) < 1e-12);
        let next = coarse.advance(pose(10., 50., 0.9)).unwrap();
        let a = plain.advance(next).unwrap();
        let b = ribbon.advance(next).unwrap();
        let qa = a.drag_anisotropy();
        let qb = b.drag_anisotropy();
        assert!(norm(add(qa, mul(qb, -1.))) > 0.01);
        assert!(norm(qa) <= 1. && norm(qb) <= 1.);
        // Independent direct rotated-matrix construction from final lobes,
        // not the coarse marks or a stored pre-warp brush angle.
        let mut ref_sum = [0.; 2];
        let mut ref_weight = 0.;
        for l in b.lobes.iter().filter(|l| l.engagement > 0.) {
            let [a, b] = l.radii;
            let (s, c) = l.angle.sin_cos();
            let u = [a * c, a * s];
            let v = [-b * s, b * c];
            let xx = u[0] * u[0] + v[0] * v[0];
            let yy = u[1] * u[1] + v[1] * v[1];
            let xy = u[0] * u[1] + v[0] * v[1];
            let w = a * b * l.engagement;
            ref_sum[0] += w * (xx - yy) / (xx + yy);
            ref_sum[1] += w * (2. * xy) / (xx + yy);
            ref_weight += w;
        }
        let exact = mul(ref_sum, 1. / ref_weight);
        assert!(norm(add(qb, mul(exact, -1.))) < 1e-12);
        let zero = coarse.advance(pose(10., 70., 0.)).unwrap();
        assert_eq!(ribbon.advance(zero).unwrap().drag_anisotropy(), [0.; 2]);
    }

    #[test]
    fn persistent_journal_forks_and_refuses_overflow() {
        let (mut a, mut b) = make();
        let f = advance(&mut a, &mut b, pose(0., 0., 0.9));
        let mut j = Journal::default();
        assert_eq!(j.push(f.clone()), Ok(0));
        let prefix = j.clone();
        let g = advance(&mut a, &mut b, pose(5., 50., 0.9));
        assert_eq!(j.push(g.clone()), Ok(1));
        assert_eq!(prefix.settled().unwrap(), vec![f.clone()]);
        assert_eq!(j.settled().unwrap(), vec![f.clone(), g]);
        for _ in 2..MAX_DABS {
            j.push(f.clone()).unwrap();
        }
        assert_eq!(j.push(f.clone()), Err(Error::Budget));
        assert_eq!(j.settled(), Err(Error::Budget));
    }
}
