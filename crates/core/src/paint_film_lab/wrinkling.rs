//! Infinitesimal sinusoidal stability of a stiff elastic film on a
//! compliant elastic half-space. No actual wrinkles, amplitude or kinetics.
use std::{cmp::Ordering, f64::consts::TAU, fmt};

pub const Q: u32 = 1024;
pub const MIN_THICKNESS: u32 = Q / 4;
pub const MAX_THICKNESS: u32 = 4 * Q;
pub const MIN_CONTRAST: u32 = 375;
pub const MAX_CONTRAST: u32 = 192_000;
pub const LOAD_SCALE: u32 = 1_000_000;
pub const MAX_LOAD: u32 = 10_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Film {
    /// Plane-strain film/substrate modulus ratio, not an individual modulus.
    pub contrast: u32,
    /// Film thickness, Q10 of one unassigned length.
    pub thickness: u32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Input {
    pub films: [Film; 2],
    /// Positive magnitude |N_11^0|/(h Ebar_f) in millionths.
    pub compression: u32,
}
impl Default for Input {
    fn default() -> Self {
        Self {
            films: [Film { contrast: 3000, thickness: Q }, Film { contrast: 24_000, thickness: 2 * Q }],
            compression: 2000,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Contrast,
    Thickness,
    Load,
    Model,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Contrast => "Film/substrate plane-strain modulus ratio must be 375..192000", // i18n: literal — localized by the view.
            Self::Thickness => "Virtual film thickness must be 1/4..4 reference lengths", // i18n: literal — localized by the view.
            Self::Load => "Normalized compressive membrane force must be 0..10000 millionths", // i18n: literal — localized by the view.
            Self::Model => "Ideal wrinkling stability calculation outside numerical domain", // i18n: literal — localized by the view.
        })
    }
}
impl std::error::Error for Error {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stability {
    Below,
    At,
    Above,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    /// Open interval of unstable trial wavelengths in reference length units.
    pub short: f64,
    pub long: f64,
    /// Neutral-edge nondimensional wavenumbers kh (ascending).
    pub kh: [f64; 2],
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    pub stability: Stability,
    pub critical_load: f64,
    /// Preferred infinitesimal onset mode, also below/equal to onset.
    pub critical_wavelength: f64,
    pub critical_kh: f64,
    /// Applied/critical load minus one; evaluated with exact integer sign.
    pub relative_excess: f64,
    /// Sign of the optimal quadratic term; actual coefficient omits
    /// positive k² A² h Ebar_f / 4 normalization.
    pub optimal_margin: f64,
    pub band: Option<Band>,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Comparison {
    pub input: Input,
    pub rows: [Row; 2],
}

// Huang, Hong & Suo (2005), Eq. 13 and 17, half-space g = 1/2.
// x = kh, R = Ebar_f/Ebar_s.
// f(x) = x²/12 + 1/(2Rx), x*³=3/R, f*=x*²/4.
// For u=x/x*, (f(u*x*)/f*)-1=(u-1)²(u+2)/(3u).
// Use the factored excess to avoid cancelling near the double root u=1.
fn extra(u: f64) -> f64 {
    let d = u - 1.;
    d * d * (u + 2.) / (3. * u)
}
fn roots(excess: f64) -> [f64; 2] {
    let (mut lo, mut hi) = (0., 1.);
    // On 0<u<1, extra falls from infinity to zero.
    for _ in 0..72 {
        let mid = (lo + hi) / 2.;
        if extra(mid) > excess {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let left = (lo + hi) / 2.;
    // On u>1 it rises to infinity; the right bound follows from
    // f/f* = (u²+2/u)/3 >= u²/3.
    let (mut lo, mut hi) = (1., (3. * (1. + excess)).sqrt());
    for _ in 0..72 {
        let mid = (lo + hi) / 2.;
        if extra(mid) < excess {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    [left, (lo + hi) / 2.]
}
fn row(film: Film, load: u32) -> Result<Row, Error> {
    let r = f64::from(film.contrast);
    let h = f64::from(film.thickness) / f64::from(Q);
    let x = (3. / r).cbrt();
    let critical = x * x / 4.;
    let lambda = TAU * h / x;
    // Exact cube comparison: e³ versus 9/(64R²).
    let lhs = 64 * u128::from(load).pow(3) * u128::from(film.contrast).pow(2);
    let rhs = 9 * u128::from(LOAD_SCALE).pow(3);
    let state = match lhs.cmp(&rhs) {
        Ordering::Less => Stability::Below,
        Ordering::Equal => Stability::At,
        Ordering::Greater => Stability::Above,
    };
    // Let z=e/ecrit. Express z-1=(z³-1)/(z²+z+1), with exact
    // integer numerator difference. At equality this is exactly zero.
    let z = (lhs as f64 / rhs as f64).cbrt();
    let magnitude = lhs.abs_diff(rhs) as f64 / rhs as f64 / (z * z + z + 1.);
    let delta = match state {
        Stability::Below => -magnitude,
        Stability::At => 0.,
        Stability::Above => magnitude,
    };
    let margin = if state == Stability::At { 0. } else { -critical * delta };
    let band = if state == Stability::Above {
        let [left, right] = roots(delta);
        let b = Band { short: lambda / right, long: lambda / left, kh: [x * left, x * right] };
        // All admitted compression <= .01 implies an unstable kh
        // smaller than sqrt(12*.01); the chosen numerical limit .35
        // is strictly beyond that bound. It is not a calibrated thin-film gate.
        if !(0. < left
            && left < 1.
            && 1. < right
            && 0. < b.short
            && b.short < lambda
            && lambda < b.long
            && b.long.is_finite()
            && b.kh[1] < 0.35)
            || (extra(left) - delta).abs() > 1e-10 * delta
            || (extra(right) - delta).abs() > 1e-10 * delta
        {
            return Err(Error::Model);
        }
        Some(b)
    } else {
        None
    };
    if !(critical > 0.
        && critical.is_finite()
        && lambda > 0.
        && lambda.is_finite()
        && delta.is_finite()
        && margin.is_finite())
    {
        return Err(Error::Model);
    }
    Ok(Row {
        stability: state,
        critical_load: critical,
        critical_wavelength: lambda,
        critical_kh: x,
        relative_excess: delta,
        optimal_margin: margin,
        band,
    })
}
pub fn compare(input: Input) -> Result<Comparison, Error> {
    if input.compression > MAX_LOAD {
        return Err(Error::Load);
    }
    for film in input.films {
        if !(MIN_CONTRAST..=MAX_CONTRAST).contains(&film.contrast) {
            return Err(Error::Contrast);
        }
        if !(MIN_THICKNESS..=MAX_THICKNESS).contains(&film.thickness) {
            return Err(Error::Thickness);
        }
    }
    Ok(Comparison { input, rows: [row(input.films[0], input.compression)?, row(input.films[1], input.compression)?] })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn close(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-11 * b.abs().max(1e-12), "{a} != {b}");
    }
    #[test]
    fn exact_onset_classification_and_independent_mode_boundaries() {
        let c = compare(Input::default()).unwrap();
        let [a, b] = c.rows;
        assert_eq!(a.stability, Stability::Below);
        assert_eq!(b.stability, Stability::Above);
        assert_eq!(a.band, None);
        close(a.critical_load, 0.0025);
        close(a.critical_kh, 0.1);
        close(a.critical_wavelength, 20. * std::f64::consts::PI);
        close(a.relative_excess, -0.2);
        close(b.critical_load, 0.000625);
        close(b.critical_wavelength, 80. * std::f64::consts::PI);
        close(b.relative_excess, 2.2);
        let band = b.band.unwrap();
        close(band.kh[0], 0.010464412258490656);
        close(band.kh[1], 0.14942183376969576);
        close(band.short, 84.09996248424946);
        close(band.long, 1200.867311411878);
        let f = |x: f64| x * x / 12. + 1. / (2. * 24_000. * x);
        close(f(band.kh[0]), 0.002);
        close(f(band.kh[1]), 0.002);
        assert!(f(b.critical_kh) < 0.002);
        assert!(f(band.kh[0] * 0.99) > 0.002 && f(band.kh[1] * 1.01) > 0.002);
        // Closest positive integer load/contrast pair to the threshold in this domain.
        let near =
            compare(Input { films: [Film { contrast: 98_389, thickness: Q }, c.input.films[1]], compression: 244 })
                .unwrap()
                .rows[0];
        assert_eq!(near.stability, Stability::Above);
        close(near.relative_excess, 2.8119175894348977e-8);
        close(near.band.unwrap().kh[0], 0.031235759825038425);
        close(near.band.unwrap().kh[1], 0.031246237289391106);
        for (load, expected) in [(2499, Stability::Below), (2500, Stability::At), (2501, Stability::Above)] {
            let r = compare(Input { compression: load, ..c.input }).unwrap().rows[0];
            assert_eq!(r.stability, expected);
            if expected == Stability::At {
                assert_eq!(r.relative_excess, 0.);
                assert_eq!(r.optimal_margin, 0.);
                assert_eq!(r.band, None);
            }
            assert_eq!(r.band.is_some(), expected == Stability::Above);
        }
    }
    #[test]
    fn thickness_control_zero_compression_and_complete_admission() {
        let base = Input::default();
        let same = Input {
            films: [Film { contrast: 24_000, thickness: Q }, Film { contrast: 24_000, thickness: 4 * Q }],
            ..base
        };
        let [a, b] = compare(same).unwrap().rows;
        assert_eq!(a.stability, b.stability);
        assert_eq!(a.critical_load, b.critical_load);
        assert_eq!(a.critical_kh, b.critical_kh);
        close(b.critical_wavelength, 4. * a.critical_wavelength);
        close(b.band.unwrap().short, 4. * a.band.unwrap().short);
        close(b.band.unwrap().long, 4. * a.band.unwrap().long);
        assert_eq!(a.band.unwrap().kh, b.band.unwrap().kh);
        let zero = Input { compression: 0, ..same };
        assert!(
            compare(zero)
                .unwrap()
                .rows
                .iter()
                .all(|r| r.stability == Stability::Below && r.relative_excess == -1. && r.band.is_none())
        );
        let bounds = Input {
            films: [
                Film { contrast: MIN_CONTRAST, thickness: MIN_THICKNESS },
                Film { contrast: MAX_CONTRAST, thickness: MAX_THICKNESS },
            ],
            compression: MAX_LOAD,
        };
        let r = compare(bounds).unwrap();
        assert_eq!(r.rows[0].stability, Stability::At);
        assert_eq!(r.rows[1].stability, Stability::Above);
        assert_eq!(compare(Input { compression: MAX_LOAD + 1, ..bounds }), Err(Error::Load));
        let bad = Input { films: [Film { contrast: MIN_CONTRAST - 1, ..zero.films[0] }, zero.films[1]], ..zero };
        assert_eq!(compare(bad), Err(Error::Contrast));
        let bad = Input { films: [Film { thickness: MIN_THICKNESS - 1, ..zero.films[0] }, zero.films[1]], ..zero };
        assert_eq!(compare(bad), Err(Error::Thickness));
    }
}
