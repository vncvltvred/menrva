//! Detached directional brushstroke highlight study.
//! Ward's elliptical Gaussian half-vector shape (1992, Eq. 5a) with an
//! explicitly conservative illustrative reciprocal envelope, NOT the
//! original BRDF normalization or a calibrated painted-surface BRDF.
//! No artwork, material library, live chemistry or measured gloss units.
use std::fmt;

pub const MIN_ROUGHNESS: f64 = 0.02;
pub const MAX_ROUGHNESS: f64 = 1.0;
/// Angles use integer tenths of a degree. Strictly above the tangent plane.
pub const MAX_POLAR: u16 = 899;
pub const AZIMUTH_PERIOD: u16 = 3600;
pub const STROKE_PERIOD: u16 = 1800;
pub const QUARTER_TURN: u16 = 900;
pub const SWEEP_STEPS: usize = 72;
pub const SWEEP_POINTS: usize = SWEEP_STEPS + 1;
/// Deterministic projected-disk midpoint quadrature, not a measured integral.
pub const ENERGY_RINGS: usize = 48;
pub const ENERGY_AZIMUTHS: usize = 144;
pub const ENERGY_SAMPLES: usize = ENERGY_RINGS * ENERGY_AZIMUTHS;

#[cfg(test)]
std::thread_local! {
    // Actual sweep lobes, contour points and projected quadrature lobes.
    static PROFILE_BUILD_WORK: std::cell::Cell<[usize; 3]> = const { std::cell::Cell::new([0; 3]) };
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Surface {
    /// Independent illustrative widths in the longitudinal/transverse slope
    /// coordinates. These are not fitted surface data or image-derived RMS.
    pub longitudinal: f64,
    pub transverse: f64,
    /// Axial direction of a stroke, modulo 180 degrees, in tenths.
    pub orientation: u16,
}
impl Default for Surface {
    fn default() -> Self {
        Self { longitudinal: 0.12, transverse: 0.35, orientation: 250 }
    }
}
impl Surface {
    pub fn rotated_90(self) -> Self {
        Self {
            orientation: ((u32::from(self.orientation) + u32::from(QUARTER_TURN)) % u32::from(STROKE_PERIOD)) as u16,
            ..self
        }
    }
    fn valid(self) -> Result<(), Error> {
        if !finite(self.longitudinal, MIN_ROUGHNESS, MAX_ROUGHNESS) {
            return Err(Error::Longitudinal);
        }
        if !finite(self.transverse, MIN_ROUGHNESS, MAX_ROUGHNESS) {
            return Err(Error::Transverse);
        }
        if self.orientation >= STROKE_PERIOD {
            return Err(Error::Orientation);
        }
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Direction {
    /// Polar angle from the normal, in tenths of a degree.
    pub polar: u16,
    pub azimuth: u16,
}
impl Direction {
    fn valid(self) -> bool {
        self.polar <= MAX_POLAR && self.azimuth < AZIMUTH_PERIOD
    }
    fn vector(self) -> [f64; 3] {
        let (sin_theta, cos_theta) = sin_cos_tenths(self.polar);
        let (sin_phi, cos_phi) = sin_cos_tenths(self.azimuth);
        [sin_theta * cos_phi, sin_theta * sin_phi, cos_theta]
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Budget {
    /// Upper bound on total virtual reflected fraction, independent of lobe shape.
    pub reflectance_ceiling: f64,
    /// Fraction of that upper bound allocated to the virtual directional lobe.
    pub directional_share: f64,
}
impl Default for Budget {
    fn default() -> Self {
        Self { reflectance_ceiling: 0.8, directional_share: 0.65 }
    }
}
impl Budget {
    fn valid(self) -> Result<(), Error> {
        if !finite(self.reflectance_ceiling, 0., 1.) {
            return Err(Error::Budget);
        }
        if !finite(self.directional_share, 0., 1.) {
            return Err(Error::Share);
        }
        Ok(())
    }
    /// R * [(1-g)+gH]. For a small directional share, subtract the
    /// complementary fraction from one; for g>=1/2, compute the convex
    /// combination directly (1-g is exact by Sterbenz). This preserves very
    /// small H when g=1, guarantees the ceiling, and avoids clipping a BRDF.
    fn index(self, h: f64) -> f64 {
        let g = self.directional_share;
        let mix = if g < 0.5 { 1. - g * (1. - h) } else { (1. - g) + g * h };
        self.reflectance_ceiling * mix
    }
    pub fn evaluate_highlight(self, h: f64) -> Result<f64, Error> {
        self.valid()?;
        if !finite(h, 0., 1.) {
            return Err(Error::Numerical);
        }
        let i = self.index(h);
        if !finite(i, 0., self.reflectance_ceiling) {
            return Err(Error::Numerical);
        }
        Ok(i)
    }
    pub fn diffuse_ceiling(self) -> Result<f64, Error> {
        self.valid()?;
        Ok(self.reflectance_ceiling * (1. - self.directional_share))
    }
    pub fn directional_ceiling(self) -> Result<f64, Error> {
        self.valid()?;
        Ok(self.reflectance_ceiling * self.directional_share)
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Input {
    pub surface: Surface,
    /// Both light and viewer vectors point away from the flat virtual surface.
    pub light: Direction,
    pub viewer: Direction,
    pub budget: Budget,
}
impl Default for Input {
    fn default() -> Self {
        Self {
            surface: Surface::default(),
            light: Direction { polar: 350, azimuth: 200 },
            viewer: Direction { polar: 400, azimuth: 1700 },
            budget: Budget::default(),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Longitudinal,
    Transverse,
    Orientation,
    Light,
    Viewer,
    Budget,
    Share,
    Numerical,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Longitudinal => "Invalid longitudinal virtual roughness", // i18n: literal
            Self::Transverse => "Invalid transverse virtual roughness",     // i18n: literal
            Self::Orientation => "Invalid axial stroke orientation",        // i18n: literal
            Self::Light => "Invalid strictly upper hemisphere light direction", // i18n: literal
            Self::Viewer => "Invalid strictly upper hemisphere viewer direction", // i18n: literal
            Self::Budget => "Invalid virtual reflectance ceiling",          // i18n: literal
            Self::Share => "Invalid virtual directional share",             // i18n: literal
            Self::Numerical => "Directional highlight calculation outside its numerical bounds", // i18n: literal
        })
    }
}
impl std::error::Error for Error {}
fn finite(v: f64, low: f64, high: f64) -> bool {
    v.is_finite() && (low..=high).contains(&v)
}

/// Exact permutations/signs for cardinal rotations, even when the input
/// angle is not itself cardinal. Quarter-turns use the same residual trig
/// evaluation, avoiding accumulated angle-rounding asymmetry.
fn sin_cos_tenths(angle: u16) -> (f64, f64) {
    let angle = angle % AZIMUTH_PERIOD;
    let residual = angle % QUARTER_TURN;
    let (s, c) = if residual == 0 { (0., 1.) } else { (f64::from(residual) * std::f64::consts::PI / 1800.).sin_cos() };
    match angle / QUARTER_TURN {
        0 => (s, c),
        1 => (c, -s),
        2 => (-s, -c),
        _ => (-c, s),
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lobe {
    /// Half-vector slope components in stable surface x/y coordinates.
    pub half_slope: [f64; 2],
    /// Same slope resolved along/across the brushstroke.
    pub stroke_slope: [f64; 2],
    /// Nonnegative squared scaled half-vector slope; Ward's Gaussian exponent.
    pub exponent: f64,
    /// Peak-normalized Ward shape H in [0,1], not a BRDF or gloss unit.
    pub highlight: f64,
}
fn half_slope(light: [f64; 3], viewer: [f64; 3]) -> [f64; 2] {
    // Normalizing L+V cancels in h_x/h_z and h_y/h_z. Both input
    // directions are strictly above the tangent plane, so z>0.
    let z = light[2] + viewer[2];
    [(light[0] + viewer[0]) / z, (light[1] + viewer[1]) / z]
}
#[derive(Clone, Copy)]
struct Kernel {
    longitudinal: f64,
    transverse: f64,
    sin: f64,
    cos: f64,
}
impl Kernel {
    fn new(surface: Surface) -> Self {
        let (sin, cos) = sin_cos_tenths(surface.orientation);
        Self { longitudinal: surface.longitudinal, transverse: surface.transverse, sin, cos }
    }
    fn lobe(self, [x, y]: [f64; 2]) -> Lobe {
        let along = self.cos * x + self.sin * y;
        let across = -self.sin * x + self.cos * y;
        // Exact isotropic independence, even for noncardinal orientations:
        // when widths equal, the exponent is independent of the tangent frame.
        let exponent = if self.longitudinal == self.transverse {
            (x / self.longitudinal).powi(2) + (y / self.longitudinal).powi(2)
        } else {
            (along / self.longitudinal).powi(2) + (across / self.transverse).powi(2)
        };
        Lobe { half_slope: [x, y], stroke_slope: [along, across], exponent, highlight: (-exponent).exp() }
    }
}
impl Lobe {
    fn admitted(self) -> bool {
        self.half_slope.into_iter().chain(self.stroke_slope).all(f64::is_finite)
            && self.exponent.is_finite()
            && self.exponent >= 0.
            && finite(self.highlight, 0., 1.)
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub lobe: Lobe,
    /// R[(1-g)+gH], a virtual coefficient bounded by R, not physical luminance.
    pub directional_index: f64,
    /// Virtual reciprocal envelope f=R[(1-g)+gH]/π in sr⁻¹.
    pub envelope_per_sr: f64,
    /// Directional index weighted separately by incident cosine.
    pub incident_weighted_index: f64,
}
fn sample(kernel: Kernel, budget: Budget, half: [f64; 2], incident_cosine: f64) -> Result<Sample, Error> {
    let lobe = kernel.lobe(half);
    if !lobe.admitted() {
        return Err(Error::Numerical);
    }
    let directional_index = budget.evaluate_highlight(lobe.highlight)?;
    let envelope_per_sr = directional_index / std::f64::consts::PI;
    let incident_weighted_index = directional_index * incident_cosine;
    if !finite(incident_weighted_index, 0., budget.reflectance_ceiling) || !envelope_per_sr.is_finite() {
        return Err(Error::Numerical);
    }
    Ok(Sample { lobe, directional_index, envelope_per_sr, incident_weighted_index })
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Comparison {
    pub current: Sample,
    pub quarter_turn: Sample,
    pub incident_cosine: f64,
}
pub fn compare(input: Input) -> Result<Comparison, Error> {
    input.surface.valid()?;
    if !input.light.valid() {
        return Err(Error::Light);
    }
    if !input.viewer.valid() {
        return Err(Error::Viewer);
    }
    input.budget.valid()?;
    let light = input.light.vector();
    let half = half_slope(light, input.viewer.vector());
    Ok(Comparison {
        current: sample(Kernel::new(input.surface), input.budget, half, light[2])?,
        quarter_turn: sample(Kernel::new(input.surface.rotated_90()), input.budget, half, light[2])?,
        incident_cosine: light[2],
    })
}

/// Exact dependencies of the angular sweep and hemisphere quadrature. The
/// chosen viewer azimuth and reflectance budget affect scalar comparisons,
/// not this cached shape or its energy-weighted mean.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ProfileKey {
    pub surface: Surface,
    pub light: Direction,
    pub viewer_polar: u16,
}
impl Input {
    pub fn profile_key(self) -> ProfileKey {
        // The equal-width contour and lobe are orientation-independent;
        // a normal light direction likewise has no azimuth dependence.
        // Never canonicalize an invalid angle into an admitted one.
        let mut surface = self.surface;
        if surface.longitudinal == surface.transverse && surface.orientation < STROKE_PERIOD {
            surface.orientation = 0;
        }
        let mut light = self.light;
        if light.polar == 0 && light.azimuth < AZIMUTH_PERIOD {
            light.azimuth = 0;
        }
        ProfileKey { surface, light, viewer_polar: self.viewer.polar }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    pub key: ProfileKey,
    /// 0..360 degrees, endpoints identical, independent fixed [0,1] scale.
    pub sweep: [[f64; 2]; SWEEP_POINTS],
    /// Fixed-world slope-space H=e⁻¹ contour, current and quarter-turned.
    /// This is the Gaussian shape, not a reconstructed physical stroke.
    pub contours: [[[f64; 2]; SWEEP_POINTS]; 2],
    /// Cosine projected solid-angle mean of H from the fixed disk quadrature.
    pub projected_means: [f64; 2],
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EnergyEstimate {
    pub diffuse_fraction: f64,
    pub directional_estimates: [f64; 2],
    pub total_estimates: [f64; 2],
    /// Rigorous analytical continuous-envelope upper bound; not the estimated integral.
    pub analytical_ceiling: f64,
}
impl Profile {
    pub fn energy(&self, budget: Budget) -> Result<EnergyEstimate, Error> {
        budget.valid()?;
        let diffuse_fraction = budget.diffuse_ceiling()?;
        let directional_ceiling = budget.directional_ceiling()?;
        let total_estimates =
            [budget.evaluate_highlight(self.projected_means[0])?, budget.evaluate_highlight(self.projected_means[1])?];
        let directional_estimates = self.projected_means.map(|h| directional_ceiling * h);
        if !directional_estimates.into_iter().all(|v| finite(v, 0., directional_ceiling)) {
            return Err(Error::Numerical);
        }
        Ok(EnergyEstimate {
            diffuse_fraction,
            directional_estimates,
            total_estimates,
            analytical_ceiling: budget.reflectance_ceiling,
        })
    }
}
fn profile_context(key: ProfileKey) -> Result<([f64; 3], [Kernel; 2]), Error> {
    key.surface.valid()?;
    if !key.light.valid() {
        return Err(Error::Light);
    }
    if key.viewer_polar > MAX_POLAR {
        return Err(Error::Viewer);
    }
    Ok((key.light.vector(), [Kernel::new(key.surface), Kernel::new(key.surface.rotated_90())]))
}
fn sweep_at(viewer_polar: u16, light: [f64; 3], kernels: [Kernel; 2]) -> Result<[[f64; 2]; SWEEP_POINTS], Error> {
    let mut sweep = [[0.; 2]; SWEEP_POINTS];
    for (j, row) in sweep.iter_mut().take(SWEEP_STEPS).enumerate() {
        let view =
            Direction { polar: viewer_polar, azimuth: (j * usize::from(AZIMUTH_PERIOD) / SWEEP_STEPS) as u16 }.vector();
        let half = half_slope(light, view);
        for (value, kernel) in row.iter_mut().zip(kernels) {
            #[cfg(test)]
            PROFILE_BUILD_WORK.with(|work| {
                let [sweep, contours, quadrature] = work.get();
                work.set([sweep + 1, contours, quadrature]);
            });
            let lobe = kernel.lobe(half);
            if !lobe.admitted() {
                return Err(Error::Numerical);
            }
            *value = lobe.highlight;
        }
    }
    sweep[SWEEP_STEPS] = sweep[0];
    Ok(sweep)
}

/// Exact independently admitted sweep for a new viewer polar angle.
/// Contours and projected-disk quadrature are functions of the admitted
/// surface/light only; the caller must retain those from a successful
/// profile of the same exact shape/light, not an unrelated or refused one.
pub fn profile_sweep(key: ProfileKey) -> Result<[[f64; 2]; SWEEP_POINTS], Error> {
    let (light, kernels) = profile_context(key)?;
    sweep_at(key.viewer_polar, light, kernels)
}

pub fn profile(key: ProfileKey) -> Result<Profile, Error> {
    let (light, kernels) = profile_context(key)?;
    let sweep = sweep_at(key.viewer_polar, light, kernels)?;
    let contours = kernels.map(|kernel| {
        let mut points = [[0.; 2]; SWEEP_POINTS];
        for (j, point) in points.iter_mut().take(SWEEP_STEPS).enumerate() {
            #[cfg(test)]
            PROFILE_BUILD_WORK.with(|work| {
                let [sweep, contours, quadrature] = work.get();
                work.set([sweep, contours + 1, quadrature]);
            });
            let (s, c) = sin_cos_tenths((j * usize::from(AZIMUTH_PERIOD) / SWEEP_STEPS) as u16);
            let u = kernel.longitudinal * c;
            let v = kernel.transverse * s;
            *point = [kernel.cos * u - kernel.sin * v, kernel.sin * u + kernel.cos * v];
        }
        points[SWEEP_STEPS] = points[0];
        points
    });

    // ∫_hemisphere H cosθ dω / π equals the mean over the projected
    // unit disk. Uniform-area rings (r² midpoint), fixed equal azimuth
    // slices, no hidden data, rejection sampling or canvas-sized work.
    // All actual H samples ≤1 so the finite mean is also ≤1.
    let azimuths: [[f64; 2]; ENERGY_AZIMUTHS] = std::array::from_fn(|j| {
        let (s, c) = sin_cos_tenths((j * usize::from(AZIMUTH_PERIOD) / ENERGY_AZIMUTHS) as u16);
        [c, s]
    });
    let mut sums = [0.; 2];
    for ring in 0..ENERGY_RINGS {
        let r_squared = (ring as f64 + 0.5) / ENERGY_RINGS as f64;
        let radial = r_squared.sqrt();
        let z = (1. - r_squared).sqrt();
        for &[c, s] in &azimuths {
            let view = [radial * c, radial * s, z];
            let half = half_slope(light, view);
            for (sum, kernel) in sums.iter_mut().zip(kernels) {
                #[cfg(test)]
                PROFILE_BUILD_WORK.with(|work| {
                    let [sweep, contours, quadrature] = work.get();
                    work.set([sweep, contours, quadrature + 1]);
                });
                let lobe = kernel.lobe(half);
                if !lobe.admitted() {
                    return Err(Error::Numerical);
                }
                *sum += lobe.highlight;
            }
        }
    }
    let projected_means = sums.map(|sum| sum / ENERGY_SAMPLES as f64);
    if !projected_means.into_iter().all(|m| finite(m, 0., 1.)) {
        return Err(Error::Numerical);
    }
    Ok(Profile { key, sweep, contours, projected_means })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn close(a: f64, b: f64) {
        assert!((a - b).abs() <= 4e-13 * (1. + a.abs().max(b.abs())), "{a:.17e} != {b:.17e}");
    }
    #[test]
    fn mirror_and_normal_incidence_are_exact_and_reciprocal_shape_is_not_incident_weight() {
        let mut i = Input {
            light: Direction { polar: 437, azimuth: 217 },
            viewer: Direction { polar: 437, azimuth: 2017 },
            ..Input::default()
        };
        let c = compare(i).unwrap();
        for v in [c.current, c.quarter_turn] {
            assert_eq!(v.lobe.half_slope, [0., 0.]);
            assert_eq!(v.lobe.highlight, 1.);
            assert_eq!(v.directional_index, i.budget.reflectance_ceiling);
            close(v.envelope_per_sr, i.budget.reflectance_ceiling / std::f64::consts::PI);
        }
        i.light = Direction { polar: 0, azimuth: 3451 };
        i.viewer = Direction { polar: 0, azimuth: 1567 };
        assert_eq!(compare(i).unwrap().current.lobe.highlight, 1.);
        let a = Input::default();
        let b = Input { light: a.viewer, viewer: a.light, ..a };
        let x = compare(a).unwrap();
        let y = compare(b).unwrap();
        assert_eq!(x.current.lobe, y.current.lobe);
        assert_eq!(x.current.directional_index, y.current.directional_index);
        assert_eq!(x.current.envelope_per_sr, y.current.envelope_per_sr);
        assert_ne!(x.current.incident_weighted_index, y.current.incident_weighted_index);
    }
    #[test]
    fn native_directional_profile_polar_sweep_matches_full_exact_profile_without_contour_or_quadrature_work() {
        fn pairs_bits(actual: &[[f64; 2]; SWEEP_POINTS], expected: &[[f64; 2]; SWEEP_POINTS]) {
            for (a, b) in actual.iter().zip(expected) {
                assert_eq!((*a).map(f64::to_bits), (*b).map(f64::to_bits));
            }
        }
        let base = Input::default();
        for (surface, light) in [
            (base.surface, base.light),
            (Surface { longitudinal: 0.28, transverse: 0.28, orientation: 0 }, base.light),
            (
                Surface { longitudinal: MIN_ROUGHNESS, transverse: MAX_ROUGHNESS, orientation: 1799 },
                Direction { polar: MAX_POLAR, azimuth: AZIMUTH_PERIOD - 1 },
            ),
            (base.surface.rotated_90(), Direction { polar: 0, azimuth: 0 }),
        ] {
            let initial_key = ProfileKey { surface, light, viewer_polar: 400 };
            PROFILE_BUILD_WORK.with(|work| work.set([0; 3]));
            let held = profile(initial_key).unwrap();
            assert_eq!(
                PROFILE_BUILD_WORK.with(std::cell::Cell::get),
                [2 * SWEEP_STEPS, 2 * SWEEP_STEPS, 2 * ENERGY_SAMPLES]
            );
            for viewer_polar in [0, 1, 350, 400, 701, MAX_POLAR] {
                let key = ProfileKey { viewer_polar, ..initial_key };
                PROFILE_BUILD_WORK.with(|work| work.set([0; 3]));
                let full = profile(key).unwrap();
                assert_eq!(
                    PROFILE_BUILD_WORK.with(std::cell::Cell::get),
                    [2 * SWEEP_STEPS, 2 * SWEEP_STEPS, 2 * ENERGY_SAMPLES]
                );
                PROFILE_BUILD_WORK.with(|work| work.set([0; 3]));
                let sweep = profile_sweep(key).unwrap();
                assert_eq!(PROFILE_BUILD_WORK.with(std::cell::Cell::get), [2 * SWEEP_STEPS, 0, 0]);
                pairs_bits(&sweep, &full.sweep);
                for (a, b) in held.contours.iter().zip(&full.contours) {
                    pairs_bits(a, b);
                }
                assert_eq!(held.projected_means.map(f64::to_bits), full.projected_means.map(f64::to_bits));
                let reused = Profile { key, sweep, contours: held.contours, projected_means: held.projected_means };
                assert_eq!(reused, full);
                for budget in [
                    Budget::default(),
                    Budget { reflectance_ceiling: 0., directional_share: 1. },
                    Budget { reflectance_ceiling: 1., directional_share: 1. },
                ] {
                    assert_eq!(reused.energy(budget), full.energy(budget));
                }
            }
            assert_eq!(held.key, initial_key);
        }
        let key = base.profile_key();
        for invalid in [
            ProfileKey { viewer_polar: MAX_POLAR + 1, ..key },
            ProfileKey { light: Direction { polar: MAX_POLAR + 1, azimuth: 0 }, viewer_polar: MAX_POLAR + 1, ..key },
            ProfileKey {
                surface: Surface { longitudinal: f64::NAN, ..key.surface },
                viewer_polar: MAX_POLAR + 1,
                ..key
            },
        ] {
            PROFILE_BUILD_WORK.with(|work| work.set([0; 3]));
            assert_eq!(profile_sweep(invalid).err(), profile(invalid).err());
            assert_eq!(PROFILE_BUILD_WORK.with(std::cell::Cell::get), [0; 3]);
        }
    }

    #[test]
    fn equal_width_is_exactly_isotropic_and_axis_swap_quarter_turn_is_exact() {
        let base = Input::default();
        let even = Surface { longitudinal: 0.28, transverse: 0.28, ..base.surface };
        let reference = compare(Input { surface: even, ..base }).unwrap().current;
        for orientation in (0..STROKE_PERIOD).step_by(7) {
            let c = compare(Input { surface: Surface { orientation, ..even }, ..base }).unwrap();
            assert_eq!(c.current.lobe.exponent, reference.lobe.exponent);
            assert_eq!(c.current.lobe.highlight, reference.lobe.highlight);
            assert_eq!(c.current.directional_index, reference.directional_index);
            assert_eq!(c.current.lobe.highlight, c.quarter_turn.lobe.highlight);
        }
        for orientation in (0..STROKE_PERIOD).step_by(7) {
            let s = Surface { orientation, ..base.surface };
            let original = compare(Input { surface: s, ..base }).unwrap();
            let swapped = Surface { longitudinal: s.transverse, transverse: s.longitudinal, ..s.rotated_90() };
            let c = compare(Input { surface: swapped, ..base }).unwrap();
            assert_eq!(c.current.lobe.exponent, original.current.lobe.exponent);
            assert_eq!(c.current.lobe.highlight, original.current.lobe.highlight);
            assert_eq!(c.current.directional_index, original.current.directional_index);
            assert_eq!(c.current.envelope_per_sr, original.current.envelope_per_sr);
        }
        let p = profile(base.profile_key()).unwrap();
        let s = base.surface;
        let swap = Input {
            surface: Surface { longitudinal: s.transverse, transverse: s.longitudinal, ..s.rotated_90() },
            ..base
        };
        let q = profile(swap.profile_key()).unwrap();
        assert_eq!(p.sweep, q.sweep);
        assert_eq!(p.projected_means, q.projected_means);
        let p = profile(Input { surface: even, ..base }.profile_key()).unwrap();
        assert_eq!(p.key, Input { surface: Surface { orientation: 1377, ..even }, ..base }.profile_key());
        let l0 = Input { light: Direction { polar: 0, azimuth: 1234 }, ..base }.profile_key();
        assert_eq!(l0, Input { light: Direction { polar: 0, azimuth: 3333 }, ..base }.profile_key());
        assert!(p.sweep.iter().all(|v| v[0] == v[1]));
        assert_eq!(p.projected_means[0], p.projected_means[1]);
        for (contour, surface) in p.contours.into_iter().zip([p.key.surface, p.key.surface.rotated_90()]) {
            assert_eq!(contour[0], contour[SWEEP_STEPS]);
            for point in contour {
                let lobe = Kernel::new(surface).lobe(point);
                close(lobe.exponent, 1.);
                close(lobe.highlight, (-1f64).exp());
            }
        }
    }
    #[test]
    fn orthogonal_half_slope_probes_resolve_the_two_roughness_widths() {
        let i = Input {
            surface: Surface { longitudinal: 0.1, transverse: 0.4, orientation: 0 },
            light: Direction { polar: 0, azimuth: 0 },
            viewer: Direction { polar: 300, azimuth: 0 },
            ..Input::default()
        };
        let along = compare(i).unwrap();
        let across = compare(Input { viewer: Direction { azimuth: 900, ..i.viewer }, ..i }).unwrap();
        assert!(along.current.lobe.highlight < across.current.lobe.highlight);
        assert_eq!(along.current.lobe.highlight, across.quarter_turn.lobe.highlight);
        assert_eq!(across.current.lobe.highlight, along.quarter_turn.lobe.highlight);
        let tan = (15f64.to_radians()).tan();
        close(along.current.lobe.highlight, (-(tan / 0.1).powi(2)).exp());
        close(across.current.lobe.highlight, (-(tan / 0.4).powi(2)).exp());
    }
    #[test]
    fn budget_is_analytical_ceiling_with_independent_cosine_quadrature_estimate() {
        let base = Input::default();
        for light in [base.light, Direction { polar: 0, azimuth: 217 }, Direction { polar: 899, azimuth: 1799 }] {
            let i = Input { light, ..base };
            let p = profile(i.profile_key()).unwrap();
            assert_eq!(p.sweep.len(), SWEEP_POINTS);
            assert_eq!(p.sweep[0], p.sweep[SWEEP_STEPS]);
            assert!(p.sweep.iter().flatten().all(|&v| finite(v, 0., 1.)));
            for budget in [
                Budget { reflectance_ceiling: 0., directional_share: 1. },
                Budget { reflectance_ceiling: 1., directional_share: 0. },
                Budget { reflectance_ceiling: 1., directional_share: 1. },
                Budget { reflectance_ceiling: 0.6, directional_share: 0.72 },
            ] {
                let e = p.energy(budget).unwrap();
                assert_eq!(e.analytical_ceiling, budget.reflectance_ceiling);
                for j in [0, 1] {
                    assert!(finite(e.total_estimates[j], 0., e.analytical_ceiling));
                    close(e.total_estimates[j], e.diffuse_fraction + e.directional_estimates[j]);
                }
                let c = compare(Input { budget, ..i }).unwrap();
                for v in [c.current, c.quarter_turn] {
                    assert!(finite(v.directional_index, 0., e.analytical_ceiling));
                    assert!(finite(v.incident_weighted_index, 0., v.directional_index));
                    assert!(v.envelope_per_sr <= e.analytical_ceiling / std::f64::consts::PI);
                }
            }
        }
        let i = Input { budget: Budget { reflectance_ceiling: 1., directional_share: 1. }, ..base };
        assert_eq!(i.budget.evaluate_highlight(1e-90).unwrap(), 1e-90, "full directional share preserves weak lobe");
        let p = profile(i.profile_key()).unwrap();
        assert_eq!(
            i.profile_key(),
            Input {
                viewer: Direction { azimuth: 2555, ..i.viewer },
                budget: Budget { reflectance_ceiling: 0.3, directional_share: 0.2 },
                ..i
            }
            .profile_key()
        );
        let another = Budget { reflectance_ceiling: 0.3, directional_share: 0.2 };
        let e = p.energy(another).unwrap();
        assert_eq!(e.analytical_ceiling, 0.3);
        assert_ne!(e, p.energy(i.budget).unwrap());
    }
    #[test]
    fn reject_invalid_independent_parameters_and_agree_with_ward_angular_exponent() {
        let base = Input::default();
        for bad in [f64::NAN, f64::INFINITY, 0., -1., MAX_ROUGHNESS + 1.] {
            assert_eq!(
                compare(Input { surface: Surface { longitudinal: bad, ..base.surface }, ..base }),
                Err(Error::Longitudinal)
            );
            assert_eq!(
                compare(Input { surface: Surface { transverse: bad, ..base.surface }, ..base }),
                Err(Error::Transverse)
            );
        }
        assert_eq!(
            compare(Input { surface: Surface { orientation: STROKE_PERIOD, ..base.surface }, ..base }),
            Err(Error::Orientation)
        );
        assert_eq!(compare(Input { light: Direction { polar: 900, ..base.light }, ..base }), Err(Error::Light));
        assert_eq!(
            compare(Input { viewer: Direction { azimuth: AZIMUTH_PERIOD, ..base.viewer }, ..base }),
            Err(Error::Viewer)
        );
        assert_eq!(profile(ProfileKey { viewer_polar: 900, ..base.profile_key() }), Err(Error::Viewer));
        for bad in [f64::NAN, f64::INFINITY, -0.01, 1.01] {
            assert_eq!(
                compare(Input { budget: Budget { reflectance_ceiling: bad, ..base.budget }, ..base }),
                Err(Error::Budget)
            );
            assert_eq!(
                compare(Input { budget: Budget { directional_share: bad, ..base.budget }, ..base }),
                Err(Error::Share)
            );
        }
        let mut seed = 0x93b15d2811u64;
        let mut next = || {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            (seed >> 32) as u32
        };
        for _ in 0..3000 {
            let a = Direction { polar: (next() % 900) as u16, azimuth: (next() % 3600) as u16 };
            let b = Direction { polar: (next() % 900) as u16, azimuth: (next() % 3600) as u16 };
            let longitudinal =
                MIN_ROUGHNESS + (MAX_ROUGHNESS - MIN_ROUGHNESS) * f64::from(next()) / f64::from(u32::MAX);
            let transverse = MIN_ROUGHNESS + (MAX_ROUGHNESS - MIN_ROUGHNESS) * f64::from(next()) / f64::from(u32::MAX);
            let s = Surface { longitudinal, transverse, orientation: (next() % 1800) as u16 };
            let r = compare(Input { surface: s, light: a, viewer: b, ..base }).unwrap().current.lobe;
            let vector = |d: Direction| {
                let theta = f64::from(d.polar).to_radians() / 10.;
                let phi = f64::from(d.azimuth).to_radians() / 10.;
                [theta.sin() * phi.cos(), theta.sin() * phi.sin(), theta.cos()]
            };
            let l = vector(a);
            let v = vector(b);
            let sum = [l[0] + v[0], l[1] + v[1], l[2] + v[2]];
            let theta = sum[0].hypot(sum[1]).atan2(sum[2]);
            let phi = sum[1].atan2(sum[0]) - f64::from(s.orientation).to_radians() / 10.;
            let q = theta.tan().powi(2) * ((phi.cos() / s.longitudinal).powi(2) + (phi.sin() / s.transverse).powi(2));
            close(r.exponent, q);
            close(r.highlight, (-q).exp());
        }
    }
}
