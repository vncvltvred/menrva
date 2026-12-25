//! Opt-in planar projective construction. No guide/artwork/pose mutation and
//! no assertion that user-clicked geometry is a physically calibrated camera.
//! User-declared parallelism, coplanarity and rectangle aspect are assumptions.
use crate::scientific_reference::{Point, polygon_area};

const MAX_COORD: f64 = 1e9;
pub const MAX_SEGMENTS: usize = 32;
pub const MAX_DIVISIONS: usize = 64;
const MAX_CIRCLE_STEPS: usize = 256;

#[derive(Clone, Copy, Debug, thiserror::Error, PartialEq, Eq)]
pub enum ProjectiveError {
    #[error("invalid or out-of-range coordinates")]
    Coordinates,
    #[error("two or more distinct line segments are needed (maximum 32)")]
    Segments,
    #[error("convergence is singular or numerically poorly conditioned")]
    Unstable,
    #[error("explicit parallel assumption is inconsistent with these segments")]
    NotParallel,
    #[error("use four distinct convex corners in perimeter order")]
    Quad,
    #[error("this construction crosses or approaches a projective horizon")]
    Horizon,
    #[error("point is outside the declared closed plane chart")]
    Outside,
    #[error("the two rectified line segments are not parallel")]
    Directions,
    #[error("a nonzero reference length or simple polygon is required")]
    Degenerate,
    #[error("invalid or unsupported rectangular aspect / circle extent")]
    Circle,
}
type Result<T> = std::result::Result<T, ProjectiveError>;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Segment {
    pub a: Point,
    pub b: Point,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Vanishing {
    Finite(Point),
    /// Unoriented unit line direction in the image, not an image position.
    AtInfinity(Point),
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FitMode {
    Converging,
    Parallel,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResidualUnits {
    ImagePixels,
    DirectionDegrees,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct VanishingFit {
    pub point: Vanishing,
    pub rms: f64,
    pub max_error: f64,
    pub units: ResidualUnits,
    /// Dimensionless normalized rank (finite fit) or axial directional
    /// coherence (parallel fit); neither is confidence/probability.
    pub conditioning: f64,
}

fn p(x: f64, y: f64) -> Point {
    Point { x, y }
}
fn add(a: Point, b: Point) -> Point {
    p(a.x + b.x, a.y + b.y)
}
fn sub(a: Point, b: Point) -> Point {
    p(a.x - b.x, a.y - b.y)
}
fn mul(a: Point, k: f64) -> Point {
    p(a.x * k, a.y * k)
}
fn norm(a: Point) -> f64 {
    a.x.hypot(a.y)
}
fn dot(a: Point, b: Point) -> f64 {
    a.x * b.x + a.y * b.y
}
fn cross(a: Point, b: Point) -> f64 {
    a.x * b.y - a.y * b.x
}
fn valid(a: Point) -> bool {
    a.x.is_finite() && a.y.is_finite() && a.x.abs() <= MAX_COORD && a.y.abs() <= MAX_COORD
}
fn chart(a: Point) -> bool {
    valid(a) && (0.0..=1.0).contains(&a.x) && (0.0..=1.0).contains(&a.y)
}
fn normalize(a: Point) -> Option<Point> {
    let n = norm(a);
    (n.is_finite() && n > 1e-12).then(|| mul(a, 1.0 / n))
}
fn canonical_direction(a: Point) -> Option<Point> {
    let a = normalize(a)?;
    Some(if a.x < 0.0 || (a.x == 0.0 && a.y < 0.0) { mul(a, -1.0) } else { a })
}
#[derive(Clone, Copy)]
struct Frame {
    center: Point,
    scale: f64,
}
impl Frame {
    fn from_points(pts: &[Point]) -> Result<Self> {
        if pts.is_empty() || pts.iter().any(|&q| !valid(q)) {
            return Err(ProjectiveError::Coordinates);
        }
        let n = pts.len() as f64;
        let center = pts.iter().fold(p(0.0, 0.0), |sum, &q| add(sum, mul(q, 1.0 / n)));
        let scale = pts.iter().map(|&q| norm(sub(q, center))).fold(0.0f64, f64::max);
        if scale <= 1e-9 || !scale.is_finite() {
            return Err(ProjectiveError::Unstable);
        }
        Ok(Self { center, scale })
    }
    fn local(self, q: Point) -> Point {
        mul(sub(q, self.center), 1.0 / self.scale)
    }
    fn image(self, q: Point) -> Result<Point> {
        let q = add(self.center, mul(q, self.scale));
        if valid(q) { Ok(q) } else { Err(ProjectiveError::Unstable) }
    }
}

/// Fit a declared family of parallel scene lines in the image. Converging
/// mode solves normalized perpendicular line-distance least squares, refusing
/// singular/near-parallel geometry. Parallel mode explicitly assumes a point
/// at infinity and estimates a direction, rather than guessing that a faraway
/// finite convergence is physically infinite.
pub fn fit_vanishing(segments: &[Segment], mode: FitMode) -> Result<VanishingFit> {
    if !(2..=MAX_SEGMENTS).contains(&segments.len()) {
        return Err(ProjectiveError::Segments);
    }
    let endpoints: Vec<_> = segments.iter().flat_map(|s| [s.a, s.b]).collect();
    let frame = Frame::from_points(&endpoints)?;
    let mut lines = Vec::with_capacity(segments.len());
    for s in segments {
        let a = frame.local(s.a);
        let b = frame.local(s.b);
        let d = sub(b, a);
        // Reject very short segments relative to the study span, not solely
        // numerically equal endpoints.
        if norm(d) <= 1e-5 {
            return Err(ProjectiveError::Degenerate);
        }
        let t = normalize(d).ok_or(ProjectiveError::Degenerate)?;
        let m = mul(add(a, b), 0.5);
        let n = p(-t.y, t.x);
        lines.push((t, n, m));
    }
    let n = lines.len() as f64;
    match mode {
        FitMode::Converging => {
            let (mut xx, mut xy, mut yy, mut xc, mut yc) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for &(_, normal, mid) in &lines {
                let c = dot(normal, mid);
                xx += normal.x * normal.x;
                xy += normal.x * normal.y;
                yy += normal.y * normal.y;
                xc += normal.x * c;
                yc += normal.y * c;
            }
            let trace = xx + yy;
            let det = xx * yy - xy * xy;
            let conditioning = det / (trace * trace);
            if !conditioning.is_finite() || conditioning <= 1e-8 {
                return Err(ProjectiveError::Unstable);
            }
            let local = p((xc * yy - yc * xy) / det, (yc * xx - xc * xy) / det);
            if norm(local) > 1e6 {
                return Err(ProjectiveError::Unstable);
            }
            let at = frame.image(local)?;
            let (mut squared, mut max_error) = (0.0, 0.0f64);
            for &(_, normal, mid) in &lines {
                let error = dot(normal, sub(local, mid)).abs() * frame.scale;
                squared += error * error / n;
                max_error = max_error.max(error);
            }
            Ok(VanishingFit {
                point: Vanishing::Finite(at),
                rms: squared.sqrt(),
                max_error,
                units: ResidualUnits::ImagePixels,
                conditioning,
            })
        }
        FitMode::Parallel => {
            // Doubled-angle sum treats opposite segment orders as one axis.
            let (mut c, mut s) = (0.0, 0.0);
            for &(t, _, _) in &lines {
                c += t.x * t.x - t.y * t.y;
                s += 2.0 * t.x * t.y;
            }
            let coherence = c.hypot(s) / n;
            if coherence < 0.98 {
                return Err(ProjectiveError::NotParallel);
            }
            let theta = 0.5 * s.atan2(c);
            let direction = canonical_direction(p(theta.cos(), theta.sin())).ok_or(ProjectiveError::Unstable)?;
            let normal = p(-direction.y, direction.x);
            let (mut lo, mut hi) = (f64::INFINITY, f64::NEG_INFINITY);
            let (mut squared, mut max_error) = (0.0, 0.0f64);
            for &(t, _, mid) in &lines {
                let offset = dot(normal, mid);
                lo = lo.min(offset);
                hi = hi.max(offset);
                let error = cross(t, direction).abs().atan2(dot(t, direction).abs()).to_degrees();
                squared += error * error / n;
                max_error = max_error.max(error);
            }
            if hi - lo <= 1e-5 {
                return Err(ProjectiveError::Degenerate);
            }
            if max_error > 5.0 {
                return Err(ProjectiveError::NotParallel);
            }
            Ok(VanishingFit {
                point: Vanishing::AtInfinity(direction),
                rms: squared.sqrt(),
                max_error,
                units: ResidualUnits::DirectionDegrees,
                conditioning: coherence,
            })
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Axis {
    U,
    V,
}

/// Homography of a declared unit parallelogram chart. Input corner order:
/// (0,0), (1,0), (1,1), (0,1). Unit coordinates establish an affine frame only
/// under the user's parallelogram/coplanarity assumption. They are NOT
/// inferred Euclidean lengths or proof that the original object is a square.
#[derive(Clone, Copy)]
pub struct Plane {
    frame: Frame,
    a: f64,
    b: f64,
    c: f64,
    d: f64,
    e: f64,
    f: f64,
    g: f64,
    h: f64,
    margin: f64,
}
impl Plane {
    pub fn from_quad(corners: [Point; 4]) -> Result<Self> {
        let frame = Frame::from_points(&corners)?;
        let [a, b, c, d] = corners.map(|q| frame.local(q));
        let signs = [
            cross(sub(b, a), sub(c, b)),
            cross(sub(c, b), sub(d, c)),
            cross(sub(d, c), sub(a, d)),
            cross(sub(a, d), sub(b, a)),
        ];
        if !signs.iter().all(|&v| v > 1e-8) && !signs.iter().all(|&v| v < -1e-8) {
            return Err(ProjectiveError::Quad);
        }
        // Exact quadrilateral-to-square homography on normalized image axes.
        let x1 = b.x - c.x;
        let x2 = d.x - c.x;
        let x3 = a.x - b.x + c.x - d.x;
        let y1 = b.y - c.y;
        let y2 = d.y - c.y;
        let y3 = a.y - b.y + c.y - d.y;
        let det = x1 * y2 - x2 * y1;
        if det.abs() <= 1e-8 {
            return Err(ProjectiveError::Quad);
        }
        let g = (x3 * y2 - x2 * y3) / det;
        let h = (x1 * y3 - x3 * y1) / det;
        let denom = [1.0, 1.0 + g, 1.0 + h, 1.0 + g + h];
        let minimum = denom.into_iter().fold(f64::INFINITY, f64::min);
        let maximum = denom.into_iter().fold(0.0f64, f64::max);
        let margin = minimum / maximum;
        // Affine denominator: its extrema on the entire closed chart occur
        // at corners. No part of the chart is admitted across a horizon.
        if !margin.is_finite() || margin <= 1e-6 {
            return Err(ProjectiveError::Horizon);
        }
        let plane = Self {
            frame,
            a: b.x - a.x + g * b.x,
            b: d.x - a.x + h * d.x,
            c: a.x,
            d: b.y - a.y + g * b.y,
            e: d.y - a.y + h * d.y,
            f: a.y,
            g,
            h,
            margin,
        };
        for (uv, expected) in [p(0.0, 0.0), p(1.0, 0.0), p(1.0, 1.0), p(0.0, 1.0)].into_iter().zip(corners) {
            if norm(sub(plane.project(uv)?, expected)) > 1e-7 * frame.scale {
                return Err(ProjectiveError::Unstable);
            }
            let got = plane.unproject(expected)?;
            if norm(sub(got, uv)) > 1e-6 {
                return Err(ProjectiveError::Unstable);
            }
        }
        Ok(plane)
    }
    /// Minimum/maximum homogeneous denominator over the closed chart,
    /// numerical conditioning diagnostic, not physical confidence.
    pub fn horizon_margin(self) -> f64 {
        self.margin
    }
    pub fn project(self, uv: Point) -> Result<Point> {
        if !chart(uv) {
            return Err(ProjectiveError::Outside);
        }
        let w = 1.0 + self.g * uv.x + self.h * uv.y;
        if !w.is_finite() || w <= 0.0 {
            return Err(ProjectiveError::Horizon);
        }
        self.frame.image(p((self.a * uv.x + self.b * uv.y + self.c) / w, (self.d * uv.x + self.e * uv.y + self.f) / w))
    }
    pub fn unproject(self, image: Point) -> Result<Point> {
        if !valid(image) {
            return Err(ProjectiveError::Coordinates);
        }
        let q = self.frame.local(image);
        let (a, b, c, d) = (self.a - self.g * q.x, self.b - self.h * q.x, self.d - self.g * q.y, self.e - self.h * q.y);
        let (rx, ry) = (q.x - self.c, q.y - self.f);
        let det = a * d - b * c;
        let size = a * a + b * b + c * c + d * d;
        if !size.is_finite() || det.abs() <= size * 1e-10 {
            return Err(ProjectiveError::Unstable);
        }
        let uv = p((d * rx - b * ry) / det, (a * ry - c * rx) / det);
        // A bounded numerical tolerance for inverse corner rounding, not
        // permission to measure outside the chart.
        if !valid(uv) || uv.x < -1e-7 || uv.y < -1e-7 || uv.x > 1.0 + 1e-7 || uv.y > 1.0 + 1e-7 {
            return Err(ProjectiveError::Outside);
        }
        Ok(p(uv.x.clamp(0.0, 1.0), uv.y.clamp(0.0, 1.0)))
    }
    pub fn axis_vanishing(self, axis: Axis) -> Result<Vanishing> {
        let (num, den) = match axis {
            Axis::U => (p(self.a, self.d), self.g),
            Axis::V => (p(self.b, self.e), self.h),
        };
        let n = norm(num);
        if n <= 1e-12 {
            return Err(ProjectiveError::Unstable);
        }
        // Numerical zero for an affine chart. A merely near-zero (finite)
        // denominator is refused, not asserted to be at infinite distance.
        if den.abs() <= n * 1e-12 {
            return Ok(Vanishing::AtInfinity(canonical_direction(num).ok_or(ProjectiveError::Unstable)?));
        }
        if den.abs() <= n * 1e-6 {
            return Err(ProjectiveError::Unstable);
        }
        Ok(Vanishing::Finite(self.frame.image(mul(num, 1.0 / den))?))
    }
    /// Equal intervals in the user-declared plane, NOT equal screen intervals.
    pub fn repeated(self, from: Point, to: Point, divisions: usize) -> Result<Vec<Point>> {
        if !chart(from) || !chart(to) {
            return Err(ProjectiveError::Outside);
        }
        if !(1..=MAX_DIVISIONS).contains(&divisions) || norm(sub(from, to)) <= 1e-12 {
            return Err(ProjectiveError::Degenerate);
        }
        (0..=divisions)
            .map(|i| {
                let t = i as f64 / divisions as f64;
                let q = add(mul(from, 1.0 - t), mul(to, t));
                self.project(p(q.x.clamp(0.0, 1.0), q.y.clamp(0.0, 1.0)))
            })
            .collect()
    }
    /// Compare nonzero PARALLEL segments within this declared plane. A general
    /// affine frame cannot compare arbitrary directions without a metric.
    pub fn parallel_ratio(self, first: Segment, second: Segment) -> Result<f64> {
        let u = sub(self.unproject(first.b)?, self.unproject(first.a)?);
        let v = sub(self.unproject(second.b)?, self.unproject(second.a)?);
        let (a, b) = (norm(u), norm(v));
        if a <= 1e-9 || b <= 1e-9 {
            return Err(ProjectiveError::Degenerate);
        }
        if cross(u, v).abs() > a * b * 1e-6 {
            return Err(ProjectiveError::Directions);
        }
        Ok(a / b)
    }
    /// Area ratios of two simple polygons in a single declared plane; the
    /// unknown constant affine area scale cancels. No absolute area claim.
    pub fn area_ratio(self, first: &[Point], second: &[Point]) -> Result<f64> {
        if !(3..=64).contains(&first.len()) || !(3..=64).contains(&second.len()) {
            return Err(ProjectiveError::Degenerate);
        }
        let a: Vec<_> = first.iter().map(|&q| self.unproject(q)).collect::<Result<_>>()?;
        let b: Vec<_> = second.iter().map(|&q| self.unproject(q)).collect::<Result<_>>()?;
        let a = polygon_area(&a).ok_or(ProjectiveError::Degenerate)?;
        let b = polygon_area(&b).ok_or(ProjectiveError::Degenerate)?;
        Ok(a / b)
    }
    /// Sample the actual projected conic locus of a circle on an explicitly
    /// assumed or known rectangular plane. aspect=physical width/height;
    /// radius is expressed in plane-height units. The chart and circle must
    /// lie wholly before the horizon. Polyline sampling is a drawing aid.
    pub fn projected_circle(self, center: Point, radius: f64, aspect: f64, steps: usize) -> Result<Vec<Point>> {
        if !chart(center)
            || !radius.is_finite()
            || radius <= 0.0
            || !aspect.is_finite()
            || !(0.01..=100.0).contains(&aspect)
            || !(16..=MAX_CIRCLE_STEPS).contains(&steps)
        {
            return Err(ProjectiveError::Circle);
        }
        let rx = radius / aspect;
        if center.x - rx < 0.0 || center.x + rx > 1.0 || center.y - radius < 0.0 || center.y + radius > 1.0 {
            return Err(ProjectiveError::Circle);
        }
        (0..=steps)
            .map(|i| {
                let angle = std::f64::consts::TAU * i as f64 / steps as f64;
                self.project(p(center.x + rx * angle.cos(), center.y + radius * angle.sin()))
            })
            .collect()
    }
}

/// Signed same-line affine ratio (origin→candidate)/(origin→reference)
/// given the vanishing point for that direction. Collinearity tolerance is
/// an explicit image-pixel residual; no inference for off-line or beyond-pole
/// coordinates. At-infinity direction uses angular tolerance 1e-5 radians.
pub fn collinear_ratio(
    origin: Point,
    candidate: Point,
    reference: Point,
    vanishing: Vanishing,
    tolerance_pixels: f64,
) -> Result<f64> {
    if [origin, candidate, reference].iter().any(|&q| !valid(q))
        || !tolerance_pixels.is_finite()
        || !(0.0..=10.0).contains(&tolerance_pixels)
    {
        return Err(ProjectiveError::Coordinates);
    }
    let base = sub(reference, origin);
    let length = norm(base);
    if length <= 1e-9 {
        return Err(ProjectiveError::Degenerate);
    }
    let u = mul(base, 1.0 / length);
    let delta = sub(candidate, origin);
    if cross(delta, u).abs() > tolerance_pixels {
        return Err(ProjectiveError::Directions);
    }
    let t = dot(delta, u);
    match vanishing {
        Vanishing::AtInfinity(dir) => {
            if !valid(dir) {
                return Err(ProjectiveError::Coordinates);
            }
            let d = normalize(dir).ok_or(ProjectiveError::Degenerate)?;
            if cross(d, u).abs() > 1e-5 {
                return Err(ProjectiveError::Directions);
            }
            Ok(t / length)
        }
        Vanishing::Finite(v) => {
            if !valid(v) {
                return Err(ProjectiveError::Coordinates);
            }
            let d = sub(v, origin);
            if cross(d, u).abs() > tolerance_pixels {
                return Err(ProjectiveError::Directions);
            }
            let pole = dot(d, u);
            let eps = (1e-8 * length.max(pole.abs())).max(tolerance_pixels);
            let a = pole - t;
            let b = pole - length;
            if pole.abs() <= eps
                || a.abs() <= eps
                || b.abs() <= eps
                || a.signum() != pole.signum()
                || b.signum() != pole.signum()
            {
                return Err(ProjectiveError::Horizon);
            }
            Ok(t * b / (length * a))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-7, "{a} vs {b}");
    }
    fn near_p(a: Point, b: Point) {
        near(a.x, b.x);
        near(a.y, b.y);
    }
    fn seg(a: Point, b: Point) -> Segment {
        Segment { a, b }
    }
    #[test]
    fn finite_vanishing_and_explicit_infinite_direction_are_distinct() {
        let at = p(400.0, -100.0);
        let lines = [
            seg(p(0.0, 0.0), p(200.0, -50.0)),
            seg(p(0.0, 200.0), p(200.0, 50.0)),
            seg(p(300.0, 300.0), p(350.0, 100.0)),
        ];
        let fit = fit_vanishing(&lines, FitMode::Converging).unwrap();
        let Vanishing::Finite(got) = fit.point else { panic!("finite") };
        near_p(got, at);
        near(fit.rms, 0.0);
        assert_eq!(fit.units, ResidualUnits::ImagePixels);
        let mut noisy = lines;
        noisy[2].b.x += 4.0;
        let noisy = fit_vanishing(&noisy, FitMode::Converging).unwrap();
        assert!(noisy.rms > 0.0 && noisy.max_error >= noisy.rms && noisy.conditioning > 1e-8);
        let parallel = [seg(p(0.0, 0.0), p(100.0, 50.0)), seg(p(100.0, 80.0), p(0.0, 30.0))];
        assert_eq!(fit_vanishing(&parallel, FitMode::Converging), Err(ProjectiveError::Unstable));
        let fit = fit_vanishing(&parallel, FitMode::Parallel).unwrap();
        let Vanishing::AtInfinity(dir) = fit.point else { panic!("infinite") };
        near_p(dir, mul(p(1.0, 0.5), 1.0 / 1.25f64.sqrt()));
        near(fit.rms, 0.0);
        assert_eq!(fit.units, ResidualUnits::DirectionDegrees);
        assert!(fit_vanishing(&lines, FitMode::Parallel).is_err());
        let coincident = [parallel[0], seg(p(40.0, 20.0), p(80.0, 40.0))];
        assert!(fit_vanishing(&coincident, FitMode::Parallel).is_err());
        let near_parallel = [seg(p(0.0, 0.0), p(100.0, 50.0)), seg(p(0.0, 30.0), p(100.0, 80.00001))];
        assert_eq!(fit_vanishing(&near_parallel, FitMode::Converging), Err(ProjectiveError::Unstable));
    }
    // Independent analytic pinhole plane image, not the implemented fitted
    // coefficients: scale and denominator are intentionally unequal by axis.
    fn oracle(uv: Point) -> Point {
        let w = 1.0 + 0.7 * uv.x + 0.2 * uv.y;
        p((100.0 + 500.0 * uv.x + 20.0 * uv.y) / w, (80.0 + 45.0 * uv.x + 420.0 * uv.y) / w)
    }
    fn plan() -> Plane {
        Plane::from_quad([oracle(p(0.0, 0.0)), oracle(p(1.0, 0.0)), oracle(p(1.0, 1.0)), oracle(p(0.0, 1.0))]).unwrap()
    }
    #[test]
    fn actual_projective_round_trip_repeated_spacing_and_axis_vanishing() {
        let h = plan();
        assert!(h.horizon_margin() > 0.0);
        for uv in [p(0.0, 0.0), p(0.25, 0.5), p(0.9, 0.2), p(1.0, 1.0)] {
            near_p(h.project(uv).unwrap(), oracle(uv));
            near_p(h.unproject(oracle(uv)).unwrap(), uv);
        }
        let divisions = h.repeated(p(0.0, 0.0), p(1.0, 0.0), 4).unwrap();
        assert_eq!(divisions.len(), 5);
        near_p(divisions[1], oracle(p(0.25, 0.0)));
        let intervals: Vec<_> = divisions.windows(2).map(|w| norm(sub(w[1], w[0]))).collect();
        assert!(intervals[0] > intervals[1] && intervals[1] > intervals[2] && intervals[2] > intervals[3]);
        let Vanishing::Finite(u) = h.axis_vanishing(Axis::U).unwrap() else { panic!("u") };
        near_p(u, p(500.0 / 0.7, 45.0 / 0.7));
        let straight = Plane::from_quad([p(0.0, 0.0), p(9.0, 2.0), p(10.0, 8.0), p(1.0, 6.0)]).unwrap();
        assert!(matches!(straight.axis_vanishing(Axis::U), Ok(Vanishing::AtInfinity(_))));
    }
    #[test]
    fn affine_measurement_requires_parallel_lengths_but_allows_area_ratio() {
        let q = |x, y| oracle(p(x, y));
        let h = plan();
        near(h.parallel_ratio(seg(q(0.0, 0.0), q(0.5, 0.0)), seg(q(0.0, 0.8), q(1.0, 0.8))).unwrap(), 0.5);
        assert_eq!(
            h.parallel_ratio(seg(q(0.0, 0.0), q(0.5, 0.0)), seg(q(0.0, 0.0), q(0.0, 0.5))),
            Err(ProjectiveError::Directions)
        );
        near(
            h.area_ratio(&[q(0.0, 0.0), q(0.5, 0.0), q(0.0, 0.5)], &[q(0.0, 0.0), q(1.0, 0.0), q(0.0, 1.0)]).unwrap(),
            0.25,
        );
    }
    #[test]
    fn projected_conic_is_actual_circle_only_under_declared_aspect() {
        let h = plan();
        let center = p(0.5, 0.5);
        let points = h.projected_circle(center, 0.22, 2.0, 64).unwrap();
        assert_eq!(points.len(), 65);
        near_p(points[0], points[64]);
        // Inverse through the independent ground plane and compare actual
        // metric-circle relation under stated aspect, not screen radius.
        for at in points {
            let uv = h.unproject(at).unwrap();
            near((2.0 * (uv.x - center.x)).powi(2) + (uv.y - center.y).powi(2), 0.22f64.powi(2));
            near_p(at, oracle(uv));
        }
        assert!(h.projected_circle(center, 0.22, 0.0, 64).is_err());
        assert!(h.projected_circle(center, 0.6, 2.0, 64).is_err());
    }
    #[test]
    fn collinear_ratio_changes_with_finite_vanishing_and_refuses_pole() {
        near(
            collinear_ratio(p(0.0, 0.0), p(5.0, 0.0), p(10.0, 0.0), Vanishing::Finite(p(20.0, 0.0)), 0.0).unwrap(),
            1.0 / 3.0,
        );
        near(
            collinear_ratio(p(0.0, 0.0), p(5.0, 0.0), p(10.0, 0.0), Vanishing::AtInfinity(p(1.0, 0.0)), 0.0).unwrap(),
            0.5,
        );
        assert_eq!(
            collinear_ratio(p(0.0, 0.0), p(20.0, 0.0), p(10.0, 0.0), Vanishing::Finite(p(20.0, 0.0)), 0.0),
            Err(ProjectiveError::Horizon)
        );
        assert_eq!(
            collinear_ratio(p(0.0, 0.0), p(5.0, 1.0), p(10.0, 0.0), Vanishing::Finite(p(20.0, 0.0)), 0.1),
            Err(ProjectiveError::Directions)
        );
    }
    #[test]
    fn degenerate_nonplanar_assumptions_and_closed_chart_refusals() {
        assert!(Plane::from_quad([p(0.0, 0.0), p(1.0, 1.0), p(0.0, 1.0), p(1.0, 0.0)]).is_err());
        assert!(Plane::from_quad([p(0.0, 0.0), p(1.0, 0.0), p(2.0, 1e-12), p(3.0, 0.0)]).is_err());
        let h = plan();
        assert_eq!(h.project(p(1.01, 0.0)), Err(ProjectiveError::Outside));
        assert_eq!(h.unproject(oracle(p(1.1, 0.2))), Err(ProjectiveError::Outside));
        assert!(h.repeated(p(0.0, 0.0), p(1.0, 1.0), 65).is_err());
        assert!(fit_vanishing(&[seg(p(0.0, 0.0), p(f64::NAN, 0.0))], FitMode::Converging).is_err());
    }
}
