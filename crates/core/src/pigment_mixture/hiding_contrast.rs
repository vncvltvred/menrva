//! Detached hiding-contrast thickness worksheet. Historical 98% criterion:
//! H.D. Bruce, Bureau of Standards Technologic Paper 306 (1926), p.177.
//! This is a numerical conditional film comparison, not a physical hiding
//! power test, spreading rate, visibility or standards-conformance claim.
//! Reuse existing passive diffuse finite slab and support calculation.

use super::{Coefficients, MatchingFunctions, N, Spectrum};
use crate::munsell::spectral::{Illuminant, Observer, Official};
use std::collections::BTreeMap;

pub const MAX_DEPTH_MILLI: u32 = 64_000;
pub const MAX_SCATTER_Q: u32 = 64 * 1024;
pub const SCATTER_SCALE: u32 = 1024;
pub const MAX_PLOT_STEPS: u32 = 128;
const BACKING_SCALE: u32 = 1000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Input {
    pub dark_permille: u32,
    pub light_permille: u32,
    pub max_depth_milli: u32,
}
impl Default for Input {
    fn default() -> Self {
        Self { dark_permille: 0, light_permille: 1000, max_depth_milli: MAX_DEPTH_MILLI }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Backings,
    AlreadySimilar,
    Depth,
    Scattering,
    BlackRequired,
    Standard,
    BrightUndefined,
    NumericalOrder,
    Optical(super::Error),
}
impl From<super::Error> for Error {
    fn from(e: super::Error) -> Self {
        Self::Optical(e)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ratio {
    pub numerator: u128,
    pub denominator: u128,
}
impl Ratio {
    fn new(numerator: u128, denominator: u128) -> Self {
        let (mut a, mut b) = (numerator, denominator);
        while b != 0 {
            let t = a % b;
            a = b;
            b = t;
        }
        Self { numerator: numerator / a, denominator: denominator / a }
    }
    fn meets(self) -> bool {
        50 * self.numerator >= 49 * self.denominator
    }
    fn value(self) -> f64 {
        self.numerator as f64 / self.denominator as f64
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub depth_milli: u32,
    /// Uniform model return ×100, or actual relative spectral Y (Yw=100)
    /// depending on the explicitly chosen study basis.
    pub dark: f64,
    pub light: f64,
    pub contrast: f64,
    /// Exact rational thickness/support result only for uniform K=0.
    pub exact: Option<Ratio>,
    pub meets: bool,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Reach {
    Bracket { below: Point, first: Point },
    OutsideCap { last: Point },
}
#[derive(Clone, Debug, PartialEq)]
pub struct Study {
    pub input: Input,
    pub samples: Vec<Point>,
    pub reach: Reach,
}
fn admit(input: Input) -> Result<(), Error> {
    if input.light_permille > BACKING_SCALE || input.dark_permille >= input.light_permille {
        return Err(Error::Backings);
    }
    // Similar uncoated supports already meeting 98% cannot meaningfully
    // demonstrate a hiding threshold based on a reduction of contrast.
    if 50 * input.dark_permille >= 49 * input.light_permille {
        return Err(Error::AlreadySimilar);
    }
    if !(1..=MAX_DEPTH_MILLI).contains(&input.max_depth_milli) {
        return Err(Error::Depth);
    }
    Ok(())
}

/// Compare the represented finite nonnegative IEEE binary64 numbers
/// against the exact rational 49/50 (not the displayed percentage or
/// an already rounded quotient). Multiply the exact significands by
/// small integers, compare their leading binary exponents, then align
/// only if necessary. No overflow even for subnormal positive Y values.
fn meets_binary(dark: f64, light: f64) -> bool {
    if dark == 0. {
        return false;
    }
    let decompose = |v: f64, factor: u128| {
        let bits = v.to_bits();
        let exp = ((bits >> 52) & 0x7ff) as i32;
        let mantissa = bits & ((1_u64 << 52) - 1);
        if exp == 0 {
            (u128::from(mantissa) * factor, -1074)
        } else {
            (u128::from(mantissa | (1_u64 << 52)) * factor, exp - 1023 - 52)
        }
    };
    let (a, ea) = decompose(dark, 50);
    let (b, eb) = decompose(light, 49);
    let ta = ea + 127 - (a.leading_zeros() as i32);
    let tb = eb + 127 - (b.leading_zeros() as i32);
    if ta != tb {
        return ta > tb;
    }
    // Same top exponent implies a shift no larger than the two
    // integer significand widths (at most 58 bits).
    if ea >= eb { (a << ((ea - eb) as u32)) >= b } else { a >= (b << ((eb - ea) as u32)) }
}
fn point(depth_milli: u32, dark: f64, light: f64, exact: Option<Ratio>) -> Result<Point, Error> {
    if !dark.is_finite() || !light.is_finite() || light <= 0. || dark < 0. || dark > light {
        return Err(Error::BrightUndefined);
    }
    let (contrast, meets) = match exact {
        Some(r) => (r.value(), r.meets()),
        None => (dark / light, meets_binary(dark, light)),
    };
    Ok(Point { depth_milli, dark, light, contrast, exact, meets })
}

/// Monotonic admitted comparison on integer depth quanta (0.001 common
/// length). Use cached exact depth evaluations for endpoints, chart and
/// binary bracket. Never round a ratio to infer that it meets 98%.
fn search(input: Input, mut evaluate: impl FnMut(u32) -> Result<Point, Error>) -> Result<Study, Error> {
    let mut cache = BTreeMap::<u32, Point>::new();
    let mut at = |d| -> Result<Point, Error> {
        if let Some(p) = cache.get(&d) {
            return Ok(*p);
        }
        let p = evaluate(d)?;
        cache.insert(d, p);
        Ok(p)
    };
    let start = at(0)?;
    if start.meets {
        return Err(Error::AlreadySimilar);
    }
    let last = at(input.max_depth_milli)?;
    let reach = if !last.meets {
        Reach::OutsideCap { last }
    } else {
        let (mut low, mut high) = (0, input.max_depth_milli);
        while high - low > 1 {
            let mid = low + (high - low) / 2;
            if at(mid)?.meets {
                high = mid;
            } else {
                low = mid;
            }
        }
        let below = at(low)?;
        let first = at(high)?;
        if below.meets || !first.meets {
            return Err(Error::NumericalOrder);
        }
        Reach::Bracket { below, first }
    };
    let steps = input.max_depth_milli.min(MAX_PLOT_STEPS);
    let mut samples = Vec::with_capacity(steps as usize + 1);
    for j in 0..=steps {
        samples.push(at(input.max_depth_milli * j / steps)?);
    }
    // A sampled threshold-order contradiction is a numerical refusal,
    // not a fabricated result. Theory justifies the monotone bracket
    // only for the admitted domains documented below.
    for p in cache.values() {
        let expected = match reach {
            Reach::Bracket { first, .. } => p.depth_milli >= first.depth_milli,
            Reach::OutsideCap { .. } => false,
        };
        if expected != p.meets {
            return Err(Error::NumericalOrder);
        }
    }
    Ok(Study { input, samples, reach })
}

/// Uniform nonabsorbing scattering coefficient S/1024 and two chosen
/// uniform opaque supports. R_g=(g+Sd(1-g))/(1+Sd(1-g)), for which the
/// darker/lighter ratio is nondecreasing. Use exact integer parts for
/// threshold membership, independent of floating optical display.
pub fn uniform(input: Input, scattering_q: u32) -> Result<Study, Error> {
    admit(input)?;
    if scattering_q > MAX_SCATTER_Q {
        return Err(Error::Scattering);
    }
    search(input, |d| {
        let s = f64::from(scattering_q) / f64::from(SCATTER_SCALE);
        let band = super::slab(0., s, f64::from(d) / 1000.)?;
        let dark = super::backed(band, f64::from(input.dark_permille) / 1000.)?.reflected * 100.;
        let light = super::backed(band, f64::from(input.light_permille) / 1000.)?.reflected * 100.;
        let x = u128::from(scattering_q) * u128::from(d);
        let xden = u128::from(SCATTER_SCALE) * 1000;
        let r = |g: u32| {
            let g = u128::from(g);
            let add = x * (1000 - g);
            (g * xden + add, 1000 * xden + add)
        };
        // Bounds: each component < 5e12 and cross products ×50 < 2e27.
        let (a, b) = r(input.dark_permille);
        let (c, e) = r(input.light_permille);
        let exact = Ratio::new(a * e, b * c);
        point(d, dark, light, Some(exact))
    })
}

fn spectral_point(
    input: Input,
    c: &Coefficients,
    d: u32,
    light: &Spectrum,
    observer: &MatchingFunctions,
) -> Result<Point, Error> {
    let mut a = [0.; N];
    let mut b = [0.; N];
    let g = f64::from(input.light_permille) / 1000.;
    let coefficients = c.absorption().iter().zip(c.scattering());
    for ((a, b), (&absorption, &scattering)) in a.iter_mut().zip(&mut b).zip(coefficients) {
        // One slab per band, identical model condition on both supports.
        let band = super::slab(absorption, scattering, f64::from(d) / 1000.)?;
        *a = super::backed(band, 0.)?.reflected;
        *b = super::backed(band, g)?.reflected;
    }
    let a = super::relative_response(&a, light, observer)?.object[1];
    let b = super::relative_response(&b, light, observer)?.object[1];
    point(d, a, b, None)
}

/// True source-backed spectral path admits only ideal black dark and
/// a positive lighter uniform support; both verified original CIE files.
/// For each band black return r is nondecreasing, and additional supported
/// return g*t²/(1-r*g) is nonincreasing. With A=K+S, r'=S-2Ar+Sr²,
/// t'/t=-A+Sr; the latter term's log derivative multiplied by (1-rg)
/// equals -2K-S(1-r)(2-g(1+r)) <=0. Positive Y weights preserve the
/// inequalities; hence integrated black/(black+extra) is nondecreasing
/// whenever the denominator is positive. Nonblack dark spectral sources
/// aren't silently assumed monotone here.
pub fn spectral(input: Input, c: &Coefficients, light: &Illuminant, observer: &Observer) -> Result<Study, Error> {
    admit(input)?;
    if input.dark_permille != 0 {
        return Err(Error::BlackRequired);
    }
    if light.receipt().official() != Some(Official::D65) || observer.verified_cie() != Some(Official::Cie1931) {
        return Err(Error::Standard);
    }
    search(input, |d| spectral_point(input, c, d, light.values(), observer.values()))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn hiding_contrast_exact_uniform_boundary_and_unreachable_rounded() {
        let input = Input::default();
        let r = uniform(input, 2048).unwrap();
        let Reach::Bracket { below, first } = r.reach else {
            panic!("uniform crossing");
        };
        assert_eq!((below.depth_milli, first.depth_milli), (24499, 24500));
        assert_eq!(first.exact, Some(Ratio::new(49, 50)));
        assert_eq!(first.dark, 98.);
        assert!((first.light - 100.).abs() < 1e-12);
        assert_eq!(first.contrast, 0.98);
        assert!(!below.meets && first.meets);
        assert!(matches!(
            uniform(Input { max_depth_milli: 24499, ..input }, 2048).unwrap().reach,
            Reach::OutsideCap { .. }
        ));
        let nonblack = Input { dark_permille: 200, light_permille: 800, ..input };
        let Reach::OutsideCap { last } = uniform(nonblack, 178).unwrap().reach else {
            panic!("rounded 98% must not pass");
        };
        assert!((last.contrast - 0.9799649386).abs() < 1e-10);
        assert_eq!(format!("{:.1}%", last.contrast * 100.), "98.0%");
        assert!(!last.meets);
        let Reach::Bracket { below, first } = uniform(nonblack, 192).unwrap().reach else {
            panic!("nonblack uniform crossing");
        };
        assert_eq!((below.depth_milli, first.depth_milli), (59396, 59397));
        assert!(!below.meets && first.meets);
        let Reach::Bracket { below, first } = uniform(Input { light_permille: 800, ..input }, 1024).unwrap().reach
        else {
            panic!("black / 0.8 uniform crossing");
        };
        assert_eq!((below.depth_milli, first.depth_milli), (11721, 11722));
        assert!(matches!(uniform(input, 0).unwrap().reach, Reach::OutsideCap { .. }));
        assert_eq!(uniform(Input { dark_permille: 980, ..input }, 2048), Err(Error::AlreadySimilar));
        assert_eq!(uniform(Input { light_permille: 0, ..input }, 2048), Err(Error::Backings));
        assert_eq!(uniform(Input { max_depth_milli: 0, ..input }, 2048), Err(Error::Depth));
        assert_eq!(uniform(input, MAX_SCATTER_Q + 1), Err(Error::Scattering));
    }

    #[test]
    fn hiding_contrast_exact_binary_boundary_and_undefined_return() {
        // Binary64 0.98 is slightly below the exact decimal 49/50.
        assert!(!meets_binary(0.98, 1.));
        assert!(meets_binary(f64::from_bits(0.98_f64.to_bits() + 1), 1.));
        assert!(meets_binary(49., 50.));
        assert!(!meets_binary(48., 50.));
        assert!(meets_binary(f64::from_bits(49), f64::from_bits(50)));
        assert!(!meets_binary(f64::from_bits(48), f64::from_bits(50)));
        assert_eq!(point(100, 0., 0., None), Err(Error::BrightUndefined));
        // Internal numerical constant-spectrum control only, not an
        // authenticated CIE source. Public spectral mode independently
        // requires both exact original official receipts.
        let c = Coefficients::new([0.; N], [2.; N]).unwrap();
        let light = [1.; N];
        let observer = [[1., 1., 1.]; N];
        let p = spectral_point(Input::default(), &c, 24499, &light, &observer).unwrap();
        assert!(!p.meets && p.exact.is_none());
        let p = spectral_point(Input::default(), &c, 24501, &light, &observer).unwrap();
        assert!(p.meets);
        // A user table bearing a standard-looking label is not the
        // original authenticated weighting owner.
        let mut light_csv = String::from("wavelength_nm,relative_spd\n");
        let mut observer_csv = String::from("wavelength_nm,x_bar,y_bar,z_bar\n");
        for nm in super::super::wavelengths() {
            light_csv.push_str(&format!("{nm},1\n"));
            observer_csv.push_str(&format!("{nm},1,1,1\n"));
        }
        let fake_light = Illuminant::from_csv("D65", light_csv.as_bytes()).unwrap();
        let fake_observer = Observer::from_csv("CIE 1931", observer_csv.as_bytes()).unwrap();
        assert_eq!(spectral(Input::default(), &c, &fake_light, &fake_observer), Err(Error::Standard));
        assert_eq!(
            spectral(Input { dark_permille: 200, ..Input::default() }, &c, &fake_light, &fake_observer),
            Err(Error::BlackRequired)
        );
        let absorber = Coefficients::new([100.; N], [0.; N]).unwrap();
        assert_eq!(spectral_point(Input::default(), &absorber, 64000, &light, &observer), Err(Error::BrightUndefined));
    }
}
