//! Local two-state paper dimension/coordinate arithmetic.
//! No specimen is measured here, and no physical response law, force,
//! moisture sorption, treatment, paper layer, or instrument is inferred.
pub const MIN_LENGTH_MM: f64 = 1e-4;
pub const MAX_LENGTH_MM: f64 = 1e6;
pub const MAX_COORD_MM: f64 = 1e6;
pub const MIN_SINE: f64 = 1e-3;
pub const MAX_GAUGE_RATIO: f64 = 1e3;
pub const MIN_STRETCH: f64 = 1e-3;
pub const MAX_STRETCH: f64 = 1e3;
pub const MIN_MOISTURE_DELTA: f64 = 1e-8;
pub const COORD_RESOLUTION_MULTIPLIER: f64 = 1e6;
/// Numerical (not experimental) near-isotropic principal-axis guard.
pub const AXIS_REL_GAP: f64 = 1e-10;
pub type Point = [f64; 2];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum LengthUnit {
    Micrometre,
    #[default]
    Millimetre,
    Centimetre,
    Metre,
    Inch,
}
impl LengthUnit {
    pub const ALL: [Self; 5] = [Self::Micrometre, Self::Millimetre, Self::Centimetre, Self::Metre, Self::Inch];
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Micrometre => "µm",
            Self::Millimetre => "mm",
            Self::Centimetre => "cm",
            Self::Metre => "m",
            Self::Inch => "in",
        }
    }
    pub fn mm(self) -> f64 {
        match self {
            Self::Micrometre => 0.001,
            Self::Millimetre => 1.,
            Self::Centimetre => 10.,
            Self::Metre => 1000.,
            Self::Inch => 25.4,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Before,
    After,
}
impl State {
    pub const ALL: [Self; 2] = [Self::Before, Self::After];
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MoistureBasis {
    RelativeHumidity,
    DryMassPercent,
    WetMassPercent,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moisture {
    pub basis: MoistureBasis,
    pub before: f64,
    pub after: f64,
}
impl Moisture {
    fn allowed(self, x: f64) -> bool {
        match self.basis {
            MoistureBasis::RelativeHumidity => (0. ..=100.).contains(&x),
            MoistureBasis::DryMassPercent => (0. ..=1000.).contains(&x),
            MoistureBasis::WetMassPercent => (0. ..100.).contains(&x),
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Geometry {
    /// Measured gauge lengths without angles/coordinates. Do not infer
    /// orthogonality, shear, area, principal strains or rotation from these.
    Lengths { before: [f64; 2], after: [f64; 2] },
    /// Three matching point coordinates O/A/B in separately declared
    /// units, with consistent handedness. Optional independent fourth
    /// witness at D before/after is NOT used to fit the affine map.
    Coordinates { before: [Point; 3], after: [Point; 3], witness: Option<[Point; 2]> },
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Input {
    pub geometry: Geometry,
    pub units: [LengthUnit; 2],
    pub moisture: Option<Moisture>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Length(State, usize),
    Coordinate(State, usize),
    IllConditioned(State),
    Witness(State),
    Orientation,
    Stretch,
    Moisture(State),
    Numerical,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gauge {
    pub before_mm: f64,
    pub after_mm: f64,
    pub stretch: f64,
    /// Engineering change (after-before)/before, not stress.
    pub strain: f64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Witness {
    /// Relative vectors from O, before and after; origins removed.
    pub before_mm: Point,
    pub actual_after_mm: Point,
    pub predicted_after_mm: Point,
    pub residual_mm: Point,
    pub residual_norm_mm: f64,
    /// Relative to the larger after gauge length; not an error bar.
    pub residual_fraction: f64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Affine {
    /// Source and target gauge vectors from O, in mm, not translated.
    pub before_vectors_mm: [Point; 2],
    pub after_vectors_mm: [Point; 2],
    /// Row-major F, mapping source-relative to target-relative coordinates.
    pub deformation: [Point; 2],
    /// [E_xx, E_xy, E_yy] in the declared original Cartesian coordinates.
    /// E=(F^T F-I)/2; E_xy is tensor shear, not twice this component.
    pub green: [f64; 3],
    /// Descending principal stretches and their Green-Lagrange strains.
    pub principal_stretches: [f64; 2],
    pub principal_green: [f64; 2],
    /// Major reference-axis azimuth modulo π (undefined near isotropy).
    pub major_axis_radians: Option<f64>,
    /// Proper polar rotation relative to the entered coordinate frames.
    pub polar_rotation_radians: f64,
    pub area_before_mm2: f64,
    pub area_after_mm2: f64,
    pub area_ratio: f64,
    pub witness: Option<Witness>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoistureReceipt {
    pub source: Moisture,
    pub delta_percentage_points: f64,
    /// Engineering strain percent per percentage-point change of only
    /// the declared basis. Undefined for equal/near-equal endpoints.
    pub gauge_percent_per_point: Option<[f64; 2]>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Receipt {
    pub gauges: [Gauge; 2],
    pub affine: Option<Affine>,
    pub moisture: Option<MoistureReceipt>,
}

fn norm(a: Point) -> f64 {
    a[0].hypot(a[1])
}
fn dot(a: Point, b: Point) -> f64 {
    a[0].mul_add(b[0], a[1] * b[1])
}
fn cross(a: Point, b: Point) -> f64 {
    a[0].mul_add(b[1], -(a[1] * b[0]))
}
fn difference(a: Point, b: Point, mm: f64) -> Point {
    [(a[0] - b[0]) * mm, (a[1] - b[1]) * mm]
}
fn valid_length(x: f64) -> bool {
    (MIN_LENGTH_MM..=MAX_LENGTH_MM).contains(&x)
}
fn valid_stretch(x: f64) -> bool {
    (MIN_STRETCH..=MAX_STRETCH).contains(&x)
}
fn gauge(before: f64, after: f64) -> Result<Gauge, Error> {
    let stretch = after / before;
    if !valid_stretch(stretch) {
        return Err(Error::Stretch);
    }
    let strain = (after - before) / before;
    Ok(Gauge { before_mm: before, after_mm: after, stretch, strain })
}
fn lengths(values: [f64; 2], unit: LengthUnit, state: State) -> Result<[f64; 2], Error> {
    let v = values.map(|x| x * unit.mm());
    for (i, x) in v.into_iter().enumerate() {
        if !valid_length(x) {
            return Err(Error::Length(state, i));
        }
    }
    Ok(v)
}
#[derive(Clone, Copy)]
struct Frame {
    vectors: [Point; 2],
    lengths: [f64; 2],
    det: f64,
    witness: Option<Point>,
}
fn frame(points: [Point; 3], witness: Option<Point>, unit: LengthUnit, state: State) -> Result<Frame, Error> {
    let mm = unit.mm();
    let mut max_abs = 0.0f64;
    for (i, p) in points.into_iter().chain(witness).enumerate() {
        for coord in p {
            let value = coord * mm;
            if !value.is_finite() || value.abs() > MAX_COORD_MM || (value == 0. && coord != 0.) {
                return Err(Error::Coordinate(state, i));
            }
            max_abs = max_abs.max(value.abs());
        }
    }
    // A coordinate origin is allowed anywhere within bounds. Subtract
    // entered coordinates before conversion to avoid a second cancellation.
    // Refuse gauges too small for the supplied coordinate scale; this is
    // a binary64 numerical guard, not measurement uncertainty.
    let resolution = MIN_LENGTH_MM.max(COORD_RESOLUTION_MULTIPLIER * f64::EPSILON * max_abs);
    let vectors = [difference(points[1], points[0], mm), difference(points[2], points[0], mm)];
    let lengths = vectors.map(norm);
    for (i, length) in lengths.into_iter().enumerate() {
        if !valid_length(length) || length < resolution {
            return Err(Error::Length(state, i));
        }
    }
    let det = cross(vectors[0], vectors[1]);
    let sine = det.abs() / (lengths[0] * lengths[1]);
    let ratio = lengths[0].max(lengths[1]) / lengths[0].min(lengths[1]);
    if !sine.is_finite() || sine < MIN_SINE || ratio > MAX_GAUGE_RATIO {
        return Err(Error::IllConditioned(state));
    }
    let witness = if let Some(p) = witness {
        // A point already used in the fit cannot serve as an independent
        // witness. Also refuse sub-resolution or unbounded separations.
        if points.into_iter().any(|q| {
            let d = norm(difference(p, q, mm));
            !valid_length(d) || d < resolution
        }) {
            return Err(Error::Witness(state));
        }
        Some(difference(p, points[0], mm))
    } else {
        None
    };
    Ok(Frame { vectors, lengths, det, witness })
}
fn matrix(a: Frame, b: Frame) -> Result<Affine, Error> {
    if a.det.is_sign_positive() != b.det.is_sign_positive() {
        return Err(Error::Orientation);
    }
    let [u, v] = a.vectors;
    let [s, t] = b.vectors;
    // F=[s,t][u,v]^-1, computed directly from the independent gauge vectors.
    let row = |s: f64, t: f64| [s.mul_add(v[1], -(t * u[1])) / a.det, t.mul_add(u[0], -(s * v[0])) / a.det];
    let f = [row(s[0], t[0]), row(s[1], t[1])];
    let fcol = [[f[0][0], f[1][0]], [f[0][1], f[1][1]]];
    // The exact geometric area ratio of the entered triangles gives the
    // product of singular stretches; avoid a canceling small eigenvalue.
    let area_ratio = b.det / a.det;
    let plus = (f[0][0] + f[1][1]).hypot(f[1][0] - f[0][1]);
    let minus = (f[0][0] - f[1][1]).hypot(f[1][0] + f[0][1]);
    let major = (plus + minus) * 0.5;
    let minor = area_ratio / major;
    if !valid_stretch(major) || !valid_stretch(minor) || minor > major * (1. + AXIS_REL_GAP) {
        return Err(Error::Stretch);
    }
    // A numerical near-isotropic reversal can round the computed minor
    // microscopically above major. Sort only after the numerical gap guard,
    // keeping both values and their area product.
    let [major, minor] = [major.max(minor), major.min(minor)];
    let cxx = dot(fcol[0], fcol[0]);
    let cyy = dot(fcol[1], fcol[1]);
    let cxy = dot(fcol[0], fcol[1]);
    let green = [(cxx - 1.) * 0.5, cxy * 0.5, (cyy - 1.) * 0.5];
    let principal_stretches = [major, minor];
    let principal_green = principal_stretches.map(|s| (s - 1.) * (s + 1.) * 0.5);
    let major_axis_radians = (major - minor > AXIS_REL_GAP * major).then(|| {
        let a = (0.5 * (2. * cxy).atan2(cxx - cyy)).rem_euclid(std::f64::consts::PI);
        if a >= std::f64::consts::PI { 0. } else { a }
    });
    let polar_rotation_radians = (f[1][0] - f[0][1]).atan2(f[0][0] + f[1][1]);
    let witness = a.witness.zip(b.witness).map(|(before, actual)| {
        let predicted = [dot(f[0], before), dot(f[1], before)];
        let residual = [actual[0] - predicted[0], actual[1] - predicted[1]];
        let residual_norm_mm = norm(residual);
        Witness {
            before_mm: before,
            actual_after_mm: actual,
            predicted_after_mm: predicted,
            residual_mm: residual,
            residual_norm_mm,
            residual_fraction: residual_norm_mm / b.lengths[0].max(b.lengths[1]),
        }
    });
    let area_before_mm2 = a.det.abs() * 0.5;
    let area_after_mm2 = b.det.abs() * 0.5;
    if f.into_iter()
        .flatten()
        .chain(green)
        .chain(principal_green)
        .chain([area_ratio, area_before_mm2, area_after_mm2, polar_rotation_radians])
        .any(|x| !x.is_finite())
        || major_axis_radians.is_some_and(|x| !x.is_finite())
        || witness.is_some_and(|w| !w.residual_norm_mm.is_finite() || !w.residual_fraction.is_finite())
    {
        return Err(Error::Numerical);
    }
    Ok(Affine {
        before_vectors_mm: a.vectors,
        after_vectors_mm: b.vectors,
        deformation: f,
        green,
        principal_stretches,
        principal_green,
        major_axis_radians,
        polar_rotation_radians,
        area_before_mm2,
        area_after_mm2,
        area_ratio,
        witness,
    })
}
pub fn evaluate(input: Input) -> Result<Receipt, Error> {
    let (a, b, affine) = match input.geometry {
        Geometry::Lengths { before, after } => {
            (lengths(before, input.units[0], State::Before)?, lengths(after, input.units[1], State::After)?, None)
        }
        Geometry::Coordinates { before, after, witness } => {
            let source = frame(before, witness.map(|p| p[0]), input.units[0], State::Before)?;
            let target = frame(after, witness.map(|p| p[1]), input.units[1], State::After)?;
            (source.lengths, target.lengths, Some(matrix(source, target)?))
        }
    };
    let gauges = [gauge(a[0], b[0])?, gauge(a[1], b[1])?];
    let moisture = if let Some(m) = input.moisture {
        if !m.allowed(m.before) {
            return Err(Error::Moisture(State::Before));
        }
        if !m.allowed(m.after) {
            return Err(Error::Moisture(State::After));
        }
        let delta = m.after - m.before;
        let gauge_percent_per_point =
            (delta.abs() >= MIN_MOISTURE_DELTA).then(|| gauges.map(|g| 100. * g.strain / delta));
        Some(MoistureReceipt { source: m, delta_percentage_points: delta, gauge_percent_per_point })
    } else {
        None
    };
    Ok(Receipt { gauges, affine, moisture })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn near(a: f64, b: f64) {
        assert!((a - b).abs() <= 3e-11 * a.abs().max(b.abs()).max(1.), "{a} != {b}");
    }
    fn coords(before: [Point; 3], after: [Point; 3], witness: Option<[Point; 2]>) -> Input {
        Input {
            geometry: Geometry::Coordinates { before, after, witness },
            units: [LengthUnit::Millimetre; 2],
            moisture: None,
        }
    }
    #[test]
    fn independent_length_units_and_moisture_secant_do_not_infer_tensor() {
        let i = Input {
            geometry: Geometry::Lengths { before: [10., 8.], after: [101., 82.4] },
            units: [LengthUnit::Centimetre, LengthUnit::Millimetre],
            moisture: Some(Moisture { basis: MoistureBasis::RelativeHumidity, before: 40., after: 60. }),
        };
        let r = evaluate(i).unwrap();
        near(r.gauges[0].strain, 0.01);
        near(r.gauges[1].strain, 0.03);
        assert!(r.affine.is_none());
        let m = r.moisture.unwrap();
        near(m.delta_percentage_points, 20.);
        near(m.gauge_percent_per_point.unwrap()[0], 0.05);
        near(m.gauge_percent_per_point.unwrap()[1], 0.15);
        let same = evaluate(Input { moisture: Some(Moisture { before: 40., after: 40., ..m.source }), ..i }).unwrap();
        assert_eq!(same.moisture.unwrap().gauge_percent_per_point, None);
        let tiny =
            evaluate(Input { moisture: Some(Moisture { before: 40., after: 40. + 1e-10, ..m.source }), ..i }).unwrap();
        assert_eq!(tiny.moisture.unwrap().gauge_percent_per_point, None);
        let dry = evaluate(Input { moisture: Some(Moisture { before: 60., after: 40., ..m.source }), ..i }).unwrap();
        near(dry.moisture.unwrap().gauge_percent_per_point.unwrap()[0], -0.05);
        let wet = Moisture { basis: MoistureBasis::WetMassPercent, before: 0., after: 100. };
        assert_eq!(evaluate(Input { moisture: Some(wet), ..i }), Err(Error::Moisture(State::After)));
        assert_eq!(
            evaluate(Input { geometry: Geometry::Lengths { before: [0., 8.], after: [101., 82.4] }, ..i }),
            Err(Error::Length(State::Before, 0))
        );
    }
    #[test]
    fn rotation_translation_objective_tensor_and_reflective_refusal() {
        let before = [[10., 20.], [110., 20.], [10., 100.]];
        let target = [[30., 40.], [30., 141.], [-52.4, 42.]];
        let unrotated = [[50., 60.], [151., 60.], [52., 142.4]];
        let a = evaluate(coords(before, target, Some([[60., 60.], [-11.2, 91.5]]))).unwrap().affine.unwrap();
        let b = evaluate(coords(before, unrotated, None)).unwrap().affine.unwrap();
        near(a.deformation[0][0], 0.);
        near(a.deformation[1][0], 1.01);
        near(a.deformation[0][1], -1.03);
        near(a.deformation[1][1], 0.025);
        near(a.area_ratio, 1.0403);
        near(a.area_before_mm2, 4000.);
        near(a.area_after_mm2, 4161.2);
        for i in 0..3 {
            near(a.green[i], b.green[i]);
        }
        for i in 0..2 {
            near(a.principal_stretches[i], b.principal_stretches[i]);
        }
        near(a.major_axis_radians.unwrap(), b.major_axis_radians.unwrap());
        near(a.witness.unwrap().residual_norm_mm, 0.);
        let rotated = [[30., 40.], [30., 140.], [-50., 40.]];
        let rigid = evaluate(coords(before, rotated, None)).unwrap().affine.unwrap();
        for e in rigid.green {
            near(e, 0.);
        }
        assert!(rigid.major_axis_radians.is_none());
        near(rigid.area_ratio, 1.);
        near(rigid.polar_rotation_radians, std::f64::consts::FRAC_PI_2);
        let mirrored = [[30., 40.], [130., 40.], [30., -40.]];
        assert_eq!(evaluate(coords(before, mirrored, None)), Err(Error::Orientation));
        let reverse_order =
            evaluate(coords([before[0], before[2], before[1]], [target[0], target[2], target[1]], None))
                .unwrap()
                .affine
                .unwrap();
        for i in 0..3 {
            near(a.green[i], reverse_order.green[i]);
        }
    }
    #[test]
    fn independent_witness_residual_and_geometry_refusals() {
        let before = [[0., 0.], [100., 0.], [0., 100.]];
        let after = [[0., 0.], [100., 0.], [0., 100.]];
        let none = evaluate(coords(before, after, None)).unwrap();
        let r = evaluate(coords(before, after, Some([[50., 50.], [52., 47.]]))).unwrap();
        let a = r.affine.unwrap();
        assert_eq!(a.deformation, none.affine.unwrap().deformation);
        let w = a.witness.unwrap();
        near(w.residual_mm[0], 2.);
        near(w.residual_mm[1], -3.);
        near(w.residual_norm_mm, 13f64.sqrt());
        near(w.residual_fraction, 13f64.sqrt() / 100.);
        assert_eq!(evaluate(coords(before, after, Some([[50., 50.], [0., 0.]]))), Err(Error::Witness(State::After)));
        assert_eq!(
            evaluate(coords([[0., 0.], [1., 0.], [2., 0.001]], after, None)),
            Err(Error::IllConditioned(State::Before))
        );
        assert_eq!(
            evaluate(coords(before, [[0., 0.], [100., 0.], [0., 0.]], None)),
            Err(Error::Length(State::After, 1))
        );
        assert_eq!(
            evaluate(coords(before, [[0., 0.], [f64::NAN, 0.], [0., 100.]], None)),
            Err(Error::Coordinate(State::After, 1))
        );
        assert_eq!(evaluate(coords(before, [[0., 0.], [100_001., 0.], [0., 100_001.]], None)), Err(Error::Stretch));
        let remote = [[999_999., 999_999.], [999_999.000_15, 999_999.], [999_999., 999_999.000_15]];
        assert_eq!(evaluate(coords(remote, after, None)), Err(Error::Length(State::Before, 0)));
    }
    #[test]
    fn principal_stretches_and_unit_scaling_are_invariant() {
        let before = [[0., 0.], [100., 0.], [0., 50.]];
        let after = [[0., 0.], [102., 0.], [0., 49.5]];
        let a = evaluate(coords(before, after, None)).unwrap().affine.unwrap();
        near(a.principal_stretches[0], 1.02);
        near(a.principal_stretches[1], 0.99);
        near(a.major_axis_radians.unwrap(), 0.);
        near(a.green[0], 0.0202);
        near(a.green[2], -0.00995);
        near(a.area_ratio, 1.0098);
        let scale = |p: [Point; 3], k: f64| p.map(|v| v.map(|x| x * k));
        let b = evaluate(Input {
            geometry: Geometry::Coordinates { before: scale(before, 1000.), after: scale(after, 0.1), witness: None },
            units: [LengthUnit::Micrometre, LengthUnit::Centimetre],
            moisture: None,
        })
        .unwrap()
        .affine
        .unwrap();
        for i in 0..3 {
            near(a.green[i], b.green[i]);
        }
        near(a.area_ratio, b.area_ratio);
    }
}
