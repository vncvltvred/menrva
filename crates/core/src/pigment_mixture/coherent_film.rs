//! Detached coherent single transparent film. Smooth parallel lossless
//! isotropic media, constant indices and propagating waves only. No
//! scattering platelets, pigment identity, actual film or canvas owner.
use super::{self as mix, DisplayReference, N, Spectrum};
use crate::munsell::spectral::{Illuminant, Observer, Official};

pub const MAX_THICKNESS_NM: f64 = 600.;
pub const MAX_INCIDENCE: f64 = 80.;
/// Model-domain numerical margin, not a material threshold. Exclude
/// grazing/evanescent branches or frustrated total internal reflection.
pub const MIN_COSINE: f64 = 0.05;
const EPS: f64 = 2e-12;

#[cfg(test)]
std::thread_local! {
    static COHERENT_PHASE_WORK: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    static COHERENT_SPECTRUM_WORK: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Index,
    Thickness,
    Incidence,
    Propagation,
    Numerical,
    Standard,
    Display,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Axis {
    S,
    P,
    #[default]
    Unpolarized,
}
impl Axis {
    pub const ALL: [Self; 3] = [Self::S, Self::P, Self::Unpolarized];
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Film {
    /// Incident medium, film, exit medium. Nondispersive virtual indices.
    pub indices: [f64; 3],
    pub thickness_nm: f64,
}
impl Default for Film {
    fn default() -> Self {
        Self { indices: [1., 2.2, 1.5], thickness_nm: 160. }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Input {
    pub film: Film,
    /// Two angles from the same film's normal, independent of polarization.
    pub incidence: [f64; 2],
}
impl Default for Input {
    fn default() -> Self {
        Self { film: Film::default(), incidence: [0., 50.] }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Power {
    pub reflected: f64,
    pub transmitted: f64,
}
impl Power {
    fn average(self, b: Self) -> Self {
        Self { reflected: (self.reflected + b.reflected) * 0.5, transmitted: (self.transmitted + b.transmitted) * 0.5 }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct AxisSpectrum {
    reflected: Spectrum,
    transmitted: Spectrum,
    phase_average: Power,
}
impl AxisSpectrum {
    pub fn reflected(&self) -> &Spectrum {
        &self.reflected
    }
    pub fn transmitted(&self) -> &Spectrum {
        &self.transmitted
    }
    /// Uniform optical-phase comparator at the same interface angles.
    /// Independent of thickness; not a scattering or actual rough-film model.
    pub fn phase_average(&self) -> Power {
        self.phase_average
    }
    fn average(a: &Self, b: &Self) -> Self {
        let mean = |left: &Spectrum, right: &Spectrum| {
            let mut values = *left;
            for (x, &y) in values.iter_mut().zip(right) {
                *x = (*x + y) * 0.5;
            }
            values
        };
        Self {
            reflected: mean(&a.reflected, &b.reflected),
            transmitted: mean(&a.transmitted, &b.transmitted),
            phase_average: a.phase_average.average(b.phase_average),
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct FilmSpectrum {
    axes: [AxisSpectrum; 3],
    pub incidence: f64,
    /// Both refracted directions in degrees, for the admitted smooth geometry.
    pub refraction: [f64; 2],
}
impl FilmSpectrum {
    pub fn axis(&self, axis: Axis) -> &AxisSpectrum {
        let [s, p, unpolarized] = &self.axes;
        match axis {
            Axis::S => s,
            Axis::P => p,
            Axis::Unpolarized => unpolarized,
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Comparison {
    pub a: FilmSpectrum,
    pub b: FilmSpectrum,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preview {
    pub reflected: DisplayReference,
    pub transmitted: DisplayReference,
    pub phase_reflected: DisplayReference,
    pub phase_transmitted: DisplayReference,
}
#[derive(Clone, Copy)]
struct Interface {
    amplitude: f64,
    forward_flux: f64,
}
impl Interface {
    fn between(a: f64, b: f64) -> Self {
        let sum = a + b;
        Self { amplitude: (a - b) / sum, forward_flux: 4. * a * b / sum.powi(2) }
    }
    fn direct(self) -> Power {
        let reflected = self.amplitude.powi(2);
        Power { reflected, transmitted: 1. - reflected }
    }
}

fn bounded(v: f64, low: f64, high: f64) -> bool {
    v.is_finite() && (low..=high).contains(&v)
}
fn normalized(reflected_n: f64, transmitted_n: f64, denominator: f64) -> Result<Power, Error> {
    // Two independently evaluated nonnegative numerators must agree
    // with the analytical amplitude-denominator square. Normalize their
    // positive sum rather than clipping a rounded reflectance residual.
    let sum = reflected_n + transmitted_n;
    if !(reflected_n.is_finite()
        && transmitted_n.is_finite()
        && reflected_n >= 0.
        && transmitted_n >= 0.
        && sum.is_finite()
        && sum > 0.
        && denominator.is_finite()
        && denominator > 0.)
        || (sum - denominator).abs() > EPS * denominator
    {
        return Err(Error::Numerical);
    }
    let p = Power { reflected: reflected_n / sum, transmitted: transmitted_n / sum };
    if !bounded(p.reflected, 0., 1.)
        || !bounded(p.transmitted, 0., 1.)
        || (p.reflected + p.transmitted - 1.).abs() > EPS
    {
        return Err(Error::Numerical);
    }
    Ok(p)
}
fn phase_average(front: Interface, back: Interface) -> Result<Power, Error> {
    if front.amplitude == 0. {
        return Ok(back.direct());
    }
    if back.amplitude == 0. {
        return Ok(front.direct());
    }
    let ra = front.amplitude.powi(2);
    let rb = back.amplitude.powi(2);
    let m = (front.amplitude * back.amplitude).abs();
    normalized(
        ra * back.forward_flux + rb * front.forward_flux,
        front.forward_flux * back.forward_flux,
        (1. - m) * (1. + m),
    )
}
#[derive(Clone, Copy)]
struct PhaseSquares {
    sin2: f64,
    cos2: f64,
}

/// One angle's exact nondispersive optical phase is shared by s and p.
/// Keep the cache local to that angle, lazily evaluated only for branches
/// which actually use coherent interference (not matched/absent layers).
struct PhaseSamples {
    phase_nm: f64,
    squares: [Option<PhaseSquares>; N],
}
impl PhaseSamples {
    fn new(phase_nm: f64) -> Self {
        Self { phase_nm, squares: [None; N] }
    }
    fn cached(slot: &mut Option<PhaseSquares>, phase_nm: f64, wavelength: u16) -> PhaseSquares {
        *slot.get_or_insert_with(|| {
            #[cfg(test)]
            COHERENT_PHASE_WORK.with(|work| work.set(work.get() + 1));
            let (sin, cos) = (phase_nm / f64::from(wavelength)).sin_cos();
            PhaseSquares { sin2: sin.powi(2), cos2: cos.powi(2) }
        })
    }
}

fn coherent(front: Interface, back: Interface, phase: impl FnOnce() -> PhaseSquares) -> Result<Power, Error> {
    if front.amplitude == 0. {
        return Ok(back.direct());
    }
    if back.amplitude == 0. {
        return Ok(front.direct());
    }
    // phase is the one-way optical phase. Resolve the coherent
    // amplitude modulus in squared sum/difference form to retain the
    // small residual close to destructive cancellation.
    let PhaseSquares { sin2, cos2 } = phase();
    let (a, b) = (front.amplitude, back.amplitude);
    let m = a * b;
    normalized(
        (a + b).powi(2) * cos2 + (a - b).powi(2) * sin2,
        front.forward_flux * back.forward_flux,
        (1. + m).powi(2) * cos2 + (1. - m).powi(2) * sin2,
    )
}

fn spectrum_axis(q: [f64; 3], zero_thickness: bool, phases: &mut PhaseSamples) -> Result<AxisSpectrum, Error> {
    let [q0, q1, q2] = q;
    let front = Interface::between(q0, q1);
    let back = Interface::between(q1, q2);
    let phase_average = phase_average(front, back)?;
    let mut reflected = [0.; N];
    let mut transmitted = [0.; N];
    let direct = Interface::between(q0, q2).direct();
    let outputs = reflected.iter_mut().zip(&mut transmitted);
    for ((wavelength, slot), (r, t)) in mix::wavelengths().into_iter().zip(&mut phases.squares).zip(outputs) {
        let power = if zero_thickness {
            // The absent layer is exactly the direct entrance/exit
            // boundary, not a thickness-independent incoherent film.
            direct
        } else {
            coherent(front, back, || PhaseSamples::cached(slot, phases.phase_nm, wavelength))?
        };
        *r = power.reflected;
        *t = power.transmitted;
    }
    Ok(AxisSpectrum { reflected, transmitted, phase_average })
}

pub fn spectrum(film: Film, incidence: f64) -> Result<FilmSpectrum, Error> {
    #[cfg(test)]
    COHERENT_SPECTRUM_WORK.with(|work| work.set(work.get() + 1));
    if !film.indices.into_iter().all(|v| bounded(v, 1., 4.)) {
        return Err(Error::Index);
    }
    if !bounded(film.thickness_nm, 0., MAX_THICKNESS_NM) {
        return Err(Error::Thickness);
    }
    if !bounded(incidence, 0., MAX_INCIDENCE) {
        return Err(Error::Incidence);
    }
    let [n0, n1, n2] = film.indices;
    let tangent = n0 * incidence.to_radians().sin();
    let sin = film.indices.map(|n| tangent / n);
    // Strict admission for all three propagating real directions. Do
    // not substitute an approximate total-reflection intensity, which
    // can be physically wrong for a thin evanescent layer.
    if sin.into_iter().any(|v| !bounded(v, 0., 1.)) {
        return Err(Error::Propagation);
    }
    let cos = sin.map(|v| ((1. - v) * (1. + v)).sqrt());
    if cos.into_iter().any(|v| v < MIN_COSINE || !v.is_finite()) {
        return Err(Error::Propagation);
    }
    let [c0, c1, c2] = cos;
    let q_s = [n0 * c0, n1 * c1, n2 * c2];
    let q_p = [n0 / c0, n1 / c1, n2 / c2];
    let phase_nm = 2. * std::f64::consts::PI * n1 * film.thickness_nm * c1;
    let mut phases = PhaseSamples::new(phase_nm);
    let s = spectrum_axis(q_s, film.thickness_nm == 0., &mut phases)?;
    let p = spectrum_axis(q_p, film.thickness_nm == 0., &mut phases)?;
    let unpolarized = AxisSpectrum::average(&s, &p);
    Ok(FilmSpectrum {
        axes: [s, p, unpolarized],
        incidence,
        refraction: [sin[1].asin().to_degrees(), sin[2].asin().to_degrees()],
    })
}

pub fn compare(input: Input) -> Result<Comparison, Error> {
    let a = spectrum(input.film, input.incidence[0])?;
    // Both sides describe the same immutable film. Exact angle identity
    // after successful A admission guarantees the same entire spectrum.
    // Keep complete independent value owners and distinguish +0 / -0,
    // including their stored incidence and refracted-direction bits.
    let b = if input.incidence[0].to_bits() == input.incidence[1].to_bits() {
        a.clone()
    } else {
        spectrum(input.film, input.incidence[1])?
    };
    Ok(Comparison { a, b })
}

/// Optional numerical spectral-power preview, not a diffuse object
/// reflectance prediction. Only the existing authenticated D65/1931
/// source receipts permit sRGB conversion; no guessed RGB or observer.
pub fn preview(s: &AxisSpectrum, light: &Illuminant, observer: &Observer) -> Result<Preview, Error> {
    if light.receipt().official() != Some(Official::D65) || observer.verified_cie() != Some(Official::Cie1931) {
        return Err(Error::Standard);
    }
    let display = |power: &Spectrum| {
        mix::relative_response(power, light.values(), observer.values())
            .and_then(mix::d65_display_reference)
            .map_err(|_| Error::Display)
    };
    let reflected = display(s.reflected())?;
    let transmitted = display(s.transmitted())?;
    let phase_reflected = display(&[s.phase_average.reflected; N])?;
    let phase_transmitted = display(&[s.phase_average.transmitted; N])?;
    for (r, t) in [(reflected, transmitted), (phase_reflected, phase_transmitted)] {
        if r.sampled
            .white
            .into_iter()
            .zip(r.sampled.object)
            .zip(t.sampled.object)
            .any(|((w, a), b)| (w - a - b).abs() > EPS * 100.)
        {
            return Err(Error::Display);
        }
    }
    Ok(Preview { reflected, transmitted, phase_reflected, phase_transmitted })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < EPS, "{a} != {b}");
    }
    fn all_flat(s: &AxisSpectrum, expected: f64) {
        for (&r, &t) in s.reflected().iter().zip(s.transmitted()) {
            near(r, expected);
            near(t, 1. - expected);
        }
    }
    #[test]
    fn coherent_film_absent_and_matching_interface_controls() {
        let [n0, n2] = [1.0_f64, 1.5];
        let direct = ((n0 - n2) / (n0 + n2)).powi(2);
        let absent = spectrum(Film { indices: [n0, 3.2, n2], thickness_nm: 0. }, 0.).unwrap();
        let front_match = spectrum(Film { indices: [n0, n0, n2], thickness_nm: 600. }, 0.).unwrap();
        let back_match = spectrum(Film { indices: [n0, n2, n2], thickness_nm: 300. }, 0.).unwrap();
        let all_match = spectrum(Film { indices: [1.7; 3], thickness_nm: 239. }, 40.).unwrap();
        for axis in Axis::ALL {
            all_flat(absent.axis(axis), direct);
            all_flat(front_match.axis(axis), direct);
            all_flat(back_match.axis(axis), direct);
            all_flat(all_match.axis(axis), 0.);
            near(front_match.axis(axis).phase_average().reflected, direct);
            near(back_match.axis(axis).phase_average().reflected, direct);
            near(all_match.axis(axis).phase_average().reflected, 0.);
        }
        // Symmetric outer media with half-wave resonance at the 500 nm
        // grid point, and independent quarter-wave anti-reflection.
        let i = usize::from((500 - mix::FIRST_NM) / mix::STEP_NM);
        let half = spectrum(Film { indices: [1., 2., 1.], thickness_nm: 125. }, 0.).unwrap();
        near(half.axis(Axis::S).reflected()[i], 0.);
        near(half.axis(Axis::S).transmitted()[i], 1.);
        let quarter = spectrum(Film { indices: [1., 1.5, 2.25], thickness_nm: 500. / 6. }, 0.).unwrap();
        near(quarter.axis(Axis::P).reflected()[i], 0.);
        near(quarter.axis(Axis::P).transmitted()[i], 1.);
        assert!(quarter.axis(Axis::P).phase_average().reflected > 0.05);
    }

    #[test]
    fn native_coherent_film_reuses_exact_angle_local_phase_squares_without_changing_power_or_refusals() {
        // Literal former coherent phase evaluation; use the exact same
        // normalized power kernel, but compute each axis's phase anew.
        fn former_coherent(
            front: Interface,
            back: Interface,
            phase: f64,
            work: &std::cell::Cell<usize>,
        ) -> Result<Power, Error> {
            if front.amplitude == 0. {
                return Ok(back.direct());
            }
            if back.amplitude == 0. {
                return Ok(front.direct());
            }
            work.set(work.get() + 1);
            let (sin, cos) = phase.sin_cos();
            let (sin2, cos2) = (sin.powi(2), cos.powi(2));
            let (a, b) = (front.amplitude, back.amplitude);
            let m = a * b;
            normalized(
                (a + b).powi(2) * cos2 + (a - b).powi(2) * sin2,
                front.forward_flux * back.forward_flux,
                (1. + m).powi(2) * cos2 + (1. - m).powi(2) * sin2,
            )
        }
        fn former_axis(
            q: [f64; 3],
            phase_nm: f64,
            zero_thickness: bool,
            work: &std::cell::Cell<usize>,
        ) -> Result<AxisSpectrum, Error> {
            let [q0, q1, q2] = q;
            let front = Interface::between(q0, q1);
            let back = Interface::between(q1, q2);
            let phase_average = phase_average(front, back)?;
            let mut reflected = [0.; N];
            let mut transmitted = [0.; N];
            let direct = Interface::between(q0, q2).direct();
            for (i, wavelength) in mix::wavelengths().into_iter().enumerate() {
                let power = if zero_thickness {
                    direct
                } else {
                    former_coherent(front, back, phase_nm / f64::from(wavelength), work)?
                };
                reflected[i] = power.reflected;
                transmitted[i] = power.transmitted;
            }
            Ok(AxisSpectrum { reflected, transmitted, phase_average })
        }
        // Complete former admission and geometry, including error order
        // and both separate per-axis calls. No lookup or sampled inference.
        fn former_spectrum(film: Film, incidence: f64, work: &std::cell::Cell<usize>) -> Result<FilmSpectrum, Error> {
            if !film.indices.into_iter().all(|v| bounded(v, 1., 4.)) {
                return Err(Error::Index);
            }
            if !bounded(film.thickness_nm, 0., MAX_THICKNESS_NM) {
                return Err(Error::Thickness);
            }
            if !bounded(incidence, 0., MAX_INCIDENCE) {
                return Err(Error::Incidence);
            }
            let [n0, _, _] = film.indices;
            let tangent = n0 * incidence.to_radians().sin();
            let sin = film.indices.map(|n| tangent / n);
            if sin.into_iter().any(|v| !bounded(v, 0., 1.)) {
                return Err(Error::Propagation);
            }
            let cos = sin.map(|v| ((1. - v) * (1. + v)).sqrt());
            if cos.into_iter().any(|v| v < MIN_COSINE || !v.is_finite()) {
                return Err(Error::Propagation);
            }
            let q_s = std::array::from_fn(|i| film.indices[i] * cos[i]);
            let q_p = std::array::from_fn(|i| film.indices[i] / cos[i]);
            let phase_nm = 2. * std::f64::consts::PI * film.indices[1] * film.thickness_nm * cos[1];
            let s = former_axis(q_s, phase_nm, film.thickness_nm == 0., work)?;
            let p = former_axis(q_p, phase_nm, film.thickness_nm == 0., work)?;
            let unpolarized = AxisSpectrum::average(&s, &p);
            Ok(FilmSpectrum {
                axes: [s, p, unpolarized],
                incidence,
                refraction: [sin[1].asin().to_degrees(), sin[2].asin().to_degrees()],
            })
        }
        fn axis_bits(actual: &AxisSpectrum, expected: &AxisSpectrum) {
            for (a, b) in actual.reflected().iter().zip(expected.reflected()) {
                assert_eq!(a.to_bits(), b.to_bits());
            }
            for (a, b) in actual.transmitted().iter().zip(expected.transmitted()) {
                assert_eq!(a.to_bits(), b.to_bits());
            }
            assert_eq!(actual.phase_average().reflected.to_bits(), expected.phase_average().reflected.to_bits());
            assert_eq!(actual.phase_average().transmitted.to_bits(), expected.phase_average().transmitted.to_bits());
        }
        fn spectrum_bits(actual: &FilmSpectrum, expected: &FilmSpectrum) {
            assert_eq!(actual.incidence.to_bits(), expected.incidence.to_bits());
            assert_eq!(actual.refraction.map(f64::to_bits), expected.refraction.map(f64::to_bits));
            for axis in Axis::ALL {
                axis_bits(actual.axis(axis), expected.axis(axis));
            }
        }

        let old_work = std::cell::Cell::new(0);
        let input = Input::default();
        let expected_a = former_spectrum(input.film, input.incidence[0], &old_work).unwrap();
        let expected_b = former_spectrum(input.film, input.incidence[1], &old_work).unwrap();
        assert_eq!(old_work.get(), 4 * N);
        COHERENT_PHASE_WORK.with(|work| work.set(0));
        let actual = compare(input).unwrap();
        assert_eq!(
            COHERENT_PHASE_WORK.with(std::cell::Cell::get),
            2 * N,
            "two exact angles, one shared phase array per angle"
        );
        spectrum_bits(&actual.a, &expected_a);
        spectrum_bits(&actual.b, &expected_b);

        for indices in [
            [1., 4., 1.],
            [1.5, 1., 2.5],
            [4., 4., 4.],
            [1., 2.2, 1.5],
            [1., 1., 1.5],
            [1., 1.5, 1.5],
            [1., 2., 1.],
            [1., 1.5, 2.25],
        ] {
            for thickness_nm in [0., 0.01, 73., 125., 500. / 6., 160., 600.] {
                for incidence in [0., 15., 45., 80.] {
                    let film = Film { indices, thickness_nm };
                    old_work.set(0);
                    let expected = former_spectrum(film, incidence, &old_work);
                    COHERENT_PHASE_WORK.with(|work| work.set(0));
                    let actual = spectrum(film, incidence);
                    let work = COHERENT_PHASE_WORK.with(std::cell::Cell::get);
                    assert!(work <= old_work.get());
                    match (actual, expected) {
                        (Ok(actual), Ok(expected)) => {
                            spectrum_bits(&actual, &expected);
                            assert_eq!(work, if old_work.get() == 0 { 0 } else { N });
                            if thickness_nm == 0. || indices[0] == indices[1] || indices[1] == indices[2] {
                                assert_eq!(work, 0, "absent or matched interface never evaluates phase");
                            }
                        }
                        (Err(a), Err(b)) => assert_eq!(a, b),
                        _ => panic!("different native input admission"),
                    }
                }
            }
        }

        // A matched first axis must not fill the cache eagerly. The
        // second coherent axis computes exactly its real wavelength
        // phases, and a different coefficient pair at the same angle
        // can reuse them without mixing their power numerators.
        let mut phase = PhaseSamples::new(1234.5);
        COHERENT_PHASE_WORK.with(|work| work.set(0));
        for (q, expected_count) in [([1., 1., 1.5], 0), ([1., 2., 1.5], N), ([1.5, 2.2, 1.2], N), ([1., 2., 2.], N)] {
            let actual = spectrum_axis(q, false, &mut phase).unwrap();
            let expected = former_axis(q, 1234.5, false, &old_work).unwrap();
            axis_bits(&actual, &expected);
            assert_eq!(COHERENT_PHASE_WORK.with(std::cell::Cell::get), expected_count);
        }
        let mut absent = PhaseSamples::new(0.);
        COHERENT_PHASE_WORK.with(|work| work.set(0));
        axis_bits(
            &spectrum_axis([1., 2., 1.5], true, &mut absent).unwrap(),
            &former_axis([1., 2., 1.5], 0., true, &old_work).unwrap(),
        );
        assert_eq!(COHERENT_PHASE_WORK.with(std::cell::Cell::get), 0);

        for (film, incidence) in [
            (Film { indices: [0., 2., 1.], thickness_nm: f64::NAN }, 90.),
            (Film { thickness_nm: f64::NAN, ..Film::default() }, 90.),
            (Film::default(), f64::NAN),
            (Film { indices: [4., 1., 4.], thickness_nm: 10. }, 45.),
        ] {
            old_work.set(0);
            COHERENT_PHASE_WORK.with(|work| work.set(0));
            assert_eq!(spectrum(film, incidence), former_spectrum(film, incidence, &old_work));
            assert_eq!(old_work.get(), 0);
            assert_eq!(COHERENT_PHASE_WORK.with(std::cell::Cell::get), 0);
        }
    }

    #[test]
    fn native_coherent_equal_angle_pair_reuses_only_exact_admitted_spectrum() {
        fn bits(actual: &FilmSpectrum, old: &FilmSpectrum) {
            assert_eq!(actual.incidence.to_bits(), old.incidence.to_bits());
            assert_eq!(actual.refraction.map(f64::to_bits), old.refraction.map(f64::to_bits));
            for axis in Axis::ALL {
                let a = actual.axis(axis);
                let b = old.axis(axis);
                for (ar, br) in a.reflected().iter().zip(b.reflected()) {
                    assert_eq!(ar.to_bits(), br.to_bits());
                }
                for (at, bt) in a.transmitted().iter().zip(b.transmitted()) {
                    assert_eq!(at.to_bits(), bt.to_bits());
                }
                assert_eq!(a.phase_average().reflected.to_bits(), b.phase_average().reflected.to_bits());
                assert_eq!(a.phase_average().transmitted.to_bits(), b.phase_average().transmitted.to_bits());
            }
        }
        let reset = || {
            COHERENT_PHASE_WORK.with(|work| work.set(0));
            COHERENT_SPECTRUM_WORK.with(|work| work.set(0));
        };
        let count =
            || (COHERENT_SPECTRUM_WORK.with(std::cell::Cell::get), COHERENT_PHASE_WORK.with(std::cell::Cell::get));
        let verify = |input: Input| {
            reset();
            let old = (|| {
                Ok::<_, Error>(Comparison {
                    a: spectrum(input.film, input.incidence[0])?,
                    b: spectrum(input.film, input.incidence[1])?,
                })
            })();
            let old_count = count();
            reset();
            let new = compare(input);
            let new_count = count();
            let matched = input.incidence[0].to_bits() == input.incidence[1].to_bits();
            match (&old, &new) {
                (Ok(old), Ok(new)) => {
                    bits(&new.a, &old.a);
                    bits(&new.b, &old.b);
                    if matched {
                        assert_eq!(old_count.0, 2);
                        assert_eq!(new_count, (1, old_count.1 / 2));
                        bits(&new.a, &new.b);
                        assert_ne!(new.a.axis(Axis::S).reflected().as_ptr(), new.b.axis(Axis::S).reflected().as_ptr());
                    } else {
                        assert_eq!(new_count, old_count);
                    }
                }
                (Err(a), Err(b)) => {
                    assert_eq!(a, b);
                    assert_eq!(new_count, old_count);
                }
                _ => panic!("different input admission"),
            }
            new
        };
        for indices in [[1., 2.2, 1.5], [1., 1., 1.5], [1., 1.5, 1.5], [1.7; 3], [4., 1., 4.], [1., 4., 1.]] {
            for thickness_nm in [0., 0.01, 160., 600.] {
                let film = Film { indices, thickness_nm };
                for angle in [-0.0, 0., 15., 45., 80., 81., f64::NAN] {
                    let _ = verify(Input { film, incidence: [angle, angle] });
                    let _ = verify(Input { film, incidence: [0., angle] });
                }
            }
        }
        for incidence in [[-0., 0.], [0., -0.]] {
            let actual = verify(Input { film: Film::default(), incidence }).unwrap();
            assert_eq!(count(), (2, 2 * N));
            assert_eq!(actual.a.incidence.to_bits(), incidence[0].to_bits());
            assert_eq!(actual.b.incidence.to_bits(), incidence[1].to_bits());
        }
        let actual = verify(Input { incidence: [30., 30.], ..Input::default() }).unwrap();
        assert_eq!(count(), (1, N));
        bits(&actual.a, &actual.b);
        let _ = verify(Input::default()).unwrap();
        assert_eq!(count(), (2, 2 * N));

        for (input, error, calls) in [
            (
                Input { film: Film { indices: [0., 2., 1.], thickness_nm: f64::NAN }, incidence: [90.; 2] },
                Error::Index,
                1,
            ),
            (
                Input { film: Film { thickness_nm: f64::NAN, ..Film::default() }, incidence: [90.; 2] },
                Error::Thickness,
                1,
            ),
            (Input { incidence: [f64::NAN; 2], ..Input::default() }, Error::Incidence, 1),
            (
                Input { film: Film { indices: [4., 1., 4.], thickness_nm: 10. }, incidence: [45.; 2] },
                Error::Propagation,
                1,
            ),
            (Input { incidence: [0., 81.], ..Input::default() }, Error::Incidence, 2),
        ] {
            assert!(matches!(verify(input), Err(e) if e == error));
            assert_eq!(count().0, calls);
        }
    }

    #[test]
    fn coherent_film_angle_color_phase_average_and_energy() {
        let c = compare(Input::default()).unwrap();
        let zero = c.a.axis(Axis::Unpolarized);
        let oblique = c.b.axis(Axis::Unpolarized);
        assert_ne!(zero.reflected(), oblique.reflected());
        let first = zero.reflected()[0];
        assert!(zero.reflected().iter().any(|r| (r - first).abs() > 0.05));
        let changed = spectrum(Film { thickness_nm: 300., ..Film::default() }, 0.).unwrap();
        assert_ne!(zero.reflected(), changed.axis(Axis::Unpolarized).reflected());
        assert_eq!(zero.phase_average(), changed.axis(Axis::Unpolarized).phase_average());
        for indices in [[1., 4., 1.], [1.5, 1., 2.5], [4., 4., 4.], [1., 2.2, 1.5]] {
            for thickness_nm in [0., 0.01, 73., 160., 600.] {
                for angle in [0., 15., 45., 80.] {
                    let f = match spectrum(Film { indices, thickness_nm }, angle) {
                        Ok(v) => v,
                        Err(Error::Propagation) => continue,
                        Err(e) => panic!("unexpected admitted numerical failure: {e:?}"),
                    };
                    for i in 0..N {
                        let s = f.axis(Axis::S);
                        let p = f.axis(Axis::P);
                        let u = f.axis(Axis::Unpolarized);
                        for a in [s, p, u] {
                            near(a.reflected()[i] + a.transmitted()[i], 1.);
                            assert!(bounded(a.reflected()[i], 0., 1.) && bounded(a.transmitted()[i], 0., 1.));
                            near(a.phase_average().reflected + a.phase_average().transmitted, 1.);
                        }
                        assert_eq!(u.reflected()[i], (s.reflected()[i] + p.reflected()[i]) * 0.5);
                    }
                    if f.refraction[1] <= MAX_INCIDENCE {
                        let reversed = spectrum(
                            Film { indices: [indices[2], indices[1], indices[0]], thickness_nm },
                            f.refraction[1],
                        )
                        .unwrap();
                        for axis in Axis::ALL {
                            for (a, b) in f.axis(axis).reflected().iter().zip(reversed.axis(axis).reflected()) {
                                near(*a, *b);
                            }
                        }
                    }
                }
            }
        }
        assert_eq!(spectrum(Film { indices: [4., 1., 4.], thickness_nm: 10. }, 45.), Err(Error::Propagation));
        assert_eq!(spectrum(Film { indices: [1., 2.2, 0.], ..Film::default() }, 0.), Err(Error::Index));
        assert_eq!(spectrum(Film { thickness_nm: f64::NAN, ..Film::default() }, 0.), Err(Error::Thickness));
        assert_eq!(spectrum(Film::default(), 90.), Err(Error::Incidence));
    }
    #[test]
    fn coherent_film_real_standard_required_for_optional_preview() {
        let mut light = String::from("wavelength_nm,relative_spd\n");
        let mut observer = String::from("wavelength_nm,x_bar,y_bar,z_bar\n");
        for nm in mix::wavelengths() {
            light.push_str(&format!("{nm},1\n"));
            observer.push_str(&format!("{nm},0.9,1,0.7\n"));
        }
        // Numerical files can be admitted for arbitrary spectral
        // arithmetic but never masquerade as authenticated CIE inputs.
        let light = Illuminant::from_csv("D65 misleading name", light.as_bytes()).unwrap();
        let observer = Observer::from_csv("1931 misleading name", observer.as_bytes()).unwrap();
        let f = spectrum(Film::default(), 0.).unwrap();
        assert_eq!(preview(f.axis(Axis::S), &light, &observer), Err(Error::Standard));
    }
    #[test]
    #[ignore = "requires original local public CIE files (documented env paths)"]
    fn coherent_film_actual_cie_power_previews_and_complements() {
        let paths = ["PROCRAFT_PIGMENT_D65_CSV", "PROCRAFT_PIGMENT_CMF_CSV"].map(|v| std::env::var_os(v).unwrap());
        let [light_bytes, observer_bytes] = paths.map(|v| std::fs::read(v).unwrap());
        let light = Illuminant::from_csv("Original D65", &light_bytes).unwrap();
        let observer = Observer::from_csv("Original 1931", &observer_bytes).unwrap();
        let c = compare(Input::default()).unwrap();
        let a = preview(c.a.axis(Axis::Unpolarized), &light, &observer).unwrap();
        let b = preview(c.b.axis(Axis::Unpolarized), &light, &observer).unwrap();
        assert_eq!((a.reflected.rgb, b.reflected.rgb), (0x427f8f, 0x377393));
        assert_eq!((a.transmitted.rgb, b.transmitted.rgb), (0xf9e6dd, 0xfbebdb));
        assert!((a.reflected.sampled.object[1] - 18.32094361816742).abs() < 2e-10);
        assert!((b.reflected.sampled.object[1] - 15.15000825417326).abs() < 2e-10);
        for d in [a, b] {
            near(d.reflected.sampled.object[1] + d.transmitted.sampled.object[1], 100.);
            near(d.phase_reflected.sampled.object[1] + d.phase_transmitted.sampled.object[1], 100.);
        }
    }
}
