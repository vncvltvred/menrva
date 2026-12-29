//! Detached cyanotype-inspired characteristic curve study.
//! Source pairs are supplied by the user or an explicitly synthetic example.
//! Interpolation is piecewise linear in log10(relative exposure); no process,
//! chemistry, absolute exposure, spectral colour, or treatment is predicted.
pub const MAX_ROWS: usize = 64;
pub const MAX_TEXT_BYTES: usize = 16_384;
pub const MAX_NUMBER_BYTES: usize = 64;
pub const MIN_EXPOSURE_RATIO: f64 = 1e-12;
pub const MAX_EXPOSURE_RATIO: f64 = 1e12;
pub const MAX_DENSITY: f64 = 6.;
pub const MIN_LOG_SPACING: f64 = 1e-9;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    TextTooLong,
    RowCount,
    Columns(usize),
    Number(usize),
    Exposure(usize),
    Density(usize),
    Order(usize),
    Spacing(usize),
    QueryNumber,
    QueryExposure,
    QueryDensity,
    OutsideExposure,
    NoSecondTrace,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trace {
    A,
    B,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Location {
    pub exposure_ratio: f64,
    pub log10_ratio: f64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub at: Location,
    pub density_a: f64,
    pub density_b: Option<f64>,
}
impl Point {
    pub fn density(self, trace: Trace) -> Option<f64> {
        match trace {
            Trace::A => Some(self.density_a),
            Trace::B => self.density_b,
        }
    }
    /// Ratio to the declared signal reference, not spectral reflectance or RGB.
    pub fn signal(self, trace: Trace) -> Option<f64> {
        self.density(trace).map(|d| 10f64.powf(-d))
    }
    pub fn delta_density(self) -> Option<f64> {
        self.density_b.map(|b| b - self.density_a)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    EnteredKnot,
    Interpolated,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Evaluation {
    pub point: Point,
    pub origin: Origin,
}
/// Each closed connected component of the piecewise-linear contour. An equal
/// start/end is one location; a plateau is an interval, never one arbitrary
/// "best" exposure. Disjoint components remain disjoint.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Interval {
    pub start: Location,
    pub end: Location,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Curve {
    points: Vec<Point>,
    paired: bool,
}

fn number(raw: &str) -> Option<f64> {
    if raw.is_empty() || raw.len() > MAX_NUMBER_BYTES {
        return None;
    }
    let value = raw.parse::<f64>().ok().filter(|v| v.is_finite())?;
    // Do not turn a nonzero text magnitude that underflows into a genuine zero.
    let mantissa = raw.split(['e', 'E']).next()?;
    if value == 0. && mantissa.bytes().any(|c| matches!(c, b'1'..=b'9')) {
        return None;
    }
    Some(value)
}
fn exposure(value: f64) -> bool {
    (MIN_EXPOSURE_RATIO..=MAX_EXPOSURE_RATIO).contains(&value)
}
fn density(value: f64) -> bool {
    (0. ..=MAX_DENSITY).contains(&value)
}
pub fn query_number(raw: &str) -> Result<f64, Error> {
    number(raw.trim()).ok_or(Error::QueryNumber)
}
fn location(h: f64) -> Location {
    Location { exposure_ratio: h, log10_ratio: h.log10() }
}
fn mix(a: f64, b: f64, t: f64) -> f64 {
    // Protect only roundoff in the convex arithmetic, not invalid input.
    (a + (b - a) * t).clamp(a.min(b), a.max(b))
}
impl Curve {
    /// Nonempty lines of 2 or 3 whitespace-separated decimals. All rows
    /// must have equal width, in the author's strictly increasing exposure
    /// order. Preserve decreases, plateaus and exact knots; do not fit,
    /// reorder, average, silently drop or extrapolate any measurement.
    pub fn parse(raw: &str) -> Result<Self, Error> {
        if raw.len() > MAX_TEXT_BYTES {
            return Err(Error::TextTooLong);
        }
        let mut points: Vec<Point> = Vec::with_capacity(MAX_ROWS);
        let mut paired = false;
        for (line_index, line) in raw.lines().enumerate() {
            let line_number = line_index + 1;
            let mut fields = line.split_whitespace();
            let Some(first) = fields.next() else { continue };
            if points.len() == MAX_ROWS {
                return Err(Error::RowCount);
            }
            let second = fields.next().ok_or(Error::Columns(line_number))?;
            let third = fields.next();
            if fields.next().is_some() || (!points.is_empty() && third.is_some() != paired) {
                return Err(Error::Columns(line_number));
            }
            paired = third.is_some();
            let h = number(first).ok_or(Error::Number(line_number))?;
            let a = number(second).ok_or(Error::Number(line_number))?;
            let b = third.map(|v| number(v).ok_or(Error::Number(line_number))).transpose()?;
            if !exposure(h) {
                return Err(Error::Exposure(line_number));
            }
            if !density(a) || b.is_some_and(|v| !density(v)) {
                return Err(Error::Density(line_number));
            }
            let at = location(h);
            if let Some(last) = points.last() {
                if h <= last.at.exposure_ratio {
                    return Err(Error::Order(line_number));
                }
                if at.log10_ratio - last.at.log10_ratio < MIN_LOG_SPACING {
                    return Err(Error::Spacing(line_number));
                }
            }
            points.push(Point { at, density_a: a, density_b: b });
        }
        if points.len() < 2 {
            return Err(Error::RowCount);
        }
        Ok(Self { points, paired })
    }
    pub fn points(&self) -> &[Point] {
        &self.points
    }
    pub fn paired(&self) -> bool {
        self.paired
    }
    pub fn evaluate(&self, h: f64) -> Result<Evaluation, Error> {
        if !exposure(h) {
            return Err(Error::QueryExposure);
        }
        match self.points.binary_search_by(|p| p.at.exposure_ratio.total_cmp(&h)) {
            Ok(i) => Ok(Evaluation {
                point: *self.points.get(i).ok_or(Error::OutsideExposure)?,
                origin: Origin::EnteredKnot,
            }),
            Err(i) if i == 0 || i == self.points.len() => Err(Error::OutsideExposure),
            Err(i) => {
                let Some([a, b]) = self.points.get(i - 1..=i) else { return Err(Error::OutsideExposure) };
                let at = location(h);
                let t = ((at.log10_ratio - a.at.log10_ratio) / (b.at.log10_ratio - a.at.log10_ratio)).clamp(0., 1.);
                Ok(Evaluation {
                    point: Point {
                        at,
                        density_a: mix(a.density_a, b.density_a, t),
                        density_b: a.density_b.zip(b.density_b).map(|(a, b)| mix(a, b, t)),
                    },
                    origin: Origin::Interpolated,
                })
            }
        }
    }
    /// Within the admitted range only. Enumerate every crossing and
    /// plateau, with exact entered knot endpoints. Empty is no modeled
    /// solution, not zero exposure nor actual process impossibility.
    pub fn inverse(&self, trace: Trace, target: f64) -> Result<Vec<Interval>, Error> {
        if !density(target) {
            return Err(Error::QueryDensity);
        }
        if trace == Trace::B && !self.paired {
            return Err(Error::NoSecondTrace);
        }
        let mut result: Vec<Interval> = Vec::with_capacity(self.points.len() - 1);
        for &[a, b] in self.points.array_windows::<2>() {
            let [da, db] =
                [a.density(trace).ok_or(Error::NoSecondTrace)?, b.density(trace).ok_or(Error::NoSecondTrace)?];
            if target < da.min(db) || target > da.max(db) {
                continue;
            }
            let next = if da == db {
                // Bound test above implies both exactly equal target.
                Interval { start: a.at, end: b.at }
            } else {
                let at = if target == da {
                    a.at
                } else if target == db {
                    b.at
                } else {
                    let t = (target - da) / (db - da);
                    let log10_ratio = mix(a.at.log10_ratio, b.at.log10_ratio, t);
                    Location {
                        log10_ratio,
                        exposure_ratio: 10f64.powf(log10_ratio).clamp(a.at.exposure_ratio, b.at.exposure_ratio),
                    }
                };
                Interval { start: at, end: at }
            };
            // Adjacent intervals meet only at a true shared target knot.
            // Distinct interior crossings must not be merged just because a
            // floating-point inverse rounds near a knot. Check shared density.
            if target == da
                && let Some(last) = result.last_mut()
                && last.end == a.at
                && next.start == a.at
            {
                last.end = next.end;
            } else {
                result.push(next);
            }
        }
        Ok(result)
    }
    /// Secant slope of entered interval, not a measured derivative.
    pub fn interval_slope(&self, i: usize, trace: Trace) -> Option<f64> {
        let a = self.points.get(i)?;
        let b = self.points.get(i.checked_add(1)?)?;
        Some((b.density(trace)? - a.density(trace)?) / (b.at.log10_ratio - a.at.log10_ratio))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn near(a: f64, b: f64) {
        assert!((a - b).abs() <= 2e-12 * a.abs().max(b.abs()).max(1.), "{a} != {b}");
    }
    #[test]
    fn actual_knots_geometric_midpoint_and_paired_signal() {
        let c = Curve::parse("0.01 0.1 0.1\n0.1 0.2 0.18\n10 1.6 1.3\n100 1.7 1.5").unwrap();
        assert!(c.paired());
        let knot = c.evaluate(0.1).unwrap();
        assert_eq!(knot.origin, Origin::EnteredKnot);
        assert_eq!(knot.point, c.points()[1]);
        let mid = c.evaluate(1.).unwrap();
        assert_eq!(mid.origin, Origin::Interpolated);
        near(mid.point.density_a, 0.9);
        near(mid.point.density_b.unwrap(), 0.74);
        near(mid.point.delta_density().unwrap(), -0.16);
        near(mid.point.signal(Trace::A).unwrap(), 0.12589254117941673);
        near(c.interval_slope(1, Trace::A).unwrap(), 0.7);
        assert_eq!(c.evaluate(0.009), Err(Error::OutsideExposure));
        assert_eq!(c.evaluate(101.), Err(Error::OutsideExposure));
        assert_eq!(c.evaluate(0.), Err(Error::QueryExposure));
        assert_eq!(c.evaluate(f64::NAN), Err(Error::QueryExposure));
    }
    #[test]
    fn reversal_plateau_and_shared_knot_are_not_erased() {
        let c = Curve::parse("0.01 0\n0.1 1\n1 1\n10 2\n100 0\n1000 1").unwrap();
        let i = c.inverse(Trace::A, 1.).unwrap();
        assert_eq!(i.len(), 3);
        assert_eq!(i[0].start, c.points()[1].at);
        assert_eq!(i[0].end, c.points()[2].at);
        near(i[1].start.exposure_ratio, 10f64.powf(1.5));
        assert_eq!(i[1].start, i[1].end);
        assert_eq!(i[2].start, c.points()[5].at);
        assert_eq!(i[2].start, i[2].end);
        let peak = c.inverse(Trace::A, 2.).unwrap();
        assert_eq!(peak, vec![Interval { start: c.points()[3].at, end: c.points()[3].at }]);
        assert!(c.inverse(Trace::A, 3.).unwrap().is_empty());
        assert_eq!(c.inverse(Trace::B, 1.), Err(Error::NoSecondTrace));
        assert_eq!(c.inverse(Trace::A, -1.), Err(Error::QueryDensity));
        assert_eq!(c.inverse(Trace::A, f64::INFINITY), Err(Error::QueryDensity));
        let flat = Curve::parse("0.01 0\n1 0\n100 0").unwrap();
        assert_eq!(
            flat.inverse(Trace::A, 0.).unwrap(),
            vec![Interval { start: flat.points()[0].at, end: flat.points()[2].at }]
        );
    }
    #[test]
    fn invalid_or_incomplete_source_is_not_normalized() {
        assert_eq!(Curve::parse("1 1"), Err(Error::RowCount));
        assert_eq!(Curve::parse("1 0\n2 1 1"), Err(Error::Columns(2)));
        assert_eq!(Curve::parse("1 0\n2 1 1 2"), Err(Error::Columns(2)));
        assert_eq!(Curve::parse("1 1\n1 2"), Err(Error::Order(2)));
        assert_eq!(Curve::parse("2 1\n1 2"), Err(Error::Order(2)));
        assert_eq!(Curve::parse("1 1\n1.0000000001 2"), Err(Error::Spacing(2)));
        assert_eq!(Curve::parse("0 0\n1 1"), Err(Error::Exposure(1)));
        assert_eq!(Curve::parse("1 0\n2 7"), Err(Error::Density(2)));
        assert_eq!(Curve::parse("1 0\n2 -0.2"), Err(Error::Density(2)));
        assert_eq!(Curve::parse("1 0\n2 1 -0.2"), Err(Error::Columns(2)));
        assert_eq!(Curve::parse("1 0 0\n2 1 -0.2"), Err(Error::Density(2)));
        assert_eq!(Curve::parse("1 0\n2 1e-999"), Err(Error::Number(2)));
        assert_eq!(Curve::parse("1 NaN\n2 1"), Err(Error::Number(1)));
        assert_eq!(query_number(" 0e-999 "), Ok(0.));
        assert_eq!(query_number("1e-999"), Err(Error::QueryNumber));
        assert_eq!(Curve::parse(&" ".repeat(MAX_TEXT_BYTES + 1)), Err(Error::TextTooLong));
        let many = (1..=65).map(|n| format!("{n} 0\n")).collect::<String>(); // i18n: literal
        assert_eq!(Curve::parse(&many), Err(Error::RowCount));
        assert_eq!(Curve::parse(&many[..many.rfind("65 0").unwrap()]).unwrap().points().len(), 64);
    }
    #[test]
    fn exposure_reference_rescaling_preserves_tone_and_changes_only_axis() {
        let a = Curve::parse("0.01 0.2 0.3\n0.1 1 0.6\n10 2 1.7").unwrap();
        let b = Curve::parse("1 0.2 0.3\n10 1 0.6\n1000 2 1.7").unwrap();
        for h in [0.01, 0.02, 0.1, 1., 3., 10.] {
            let x = a.evaluate(h).unwrap();
            let y = b.evaluate(h * 100.).unwrap();
            near(x.point.density_a, y.point.density_a);
            near(x.point.density_b.unwrap(), y.point.density_b.unwrap());
            near(y.point.at.log10_ratio - x.point.at.log10_ratio, 2.);
        }
        for (x, y) in a.inverse(Trace::B, 0.8).unwrap().iter().zip(b.inverse(Trace::B, 0.8).unwrap()) {
            near(y.start.exposure_ratio / x.start.exposure_ratio, 100.);
        }
    }
}
