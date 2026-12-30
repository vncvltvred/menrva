//! Visible-only virtual Stokes fluorescence on an independently
//! passive elastic base. A power redistribution exercise, not a
//! fluorescent pigment, chemical yield, optical layer or RGB inference.
use super::{BRADFORD, BRADFORD_INV, FIRST_NM, N, STEP_NM, Spectrum, Triple, XYZ_TO_RGB, encode, mul, wavelengths};
use crate::munsell::spectral::{Illuminant, Observer, Official};

const EPS: f64 = 2e-12;
const LAST_NM: u16 = FIRST_NM + STEP_NM * (N as u16 - 1);
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Base,
    Light,
    Bands,
    Strength,
    Yield,
    Energy,
    Standard,
    Display,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Band {
    pub first: u16,
    pub last: u16,
}
impl Band {
    fn valid(self) -> bool {
        self.first <= self.last
            && [self.first, self.last]
                .into_iter()
                .all(|v| (FIRST_NM..=LAST_NM).contains(&v) && (v - FIRST_NM).is_multiple_of(STEP_NM))
    }
    fn contains(self, nm: u16) -> bool {
        (self.first..=self.last).contains(&nm)
    }
    fn count(self) -> f64 {
        f64::from((self.last - self.first) / STEP_NM + 1)
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    pub excitation: Band,
    pub emission: Band,
    /// Fraction of otherwise unreturned excitation-band input redirected
    /// into the hypothetical fluorescer, not a real absorptance spectrum.
    pub capture: f64,
    /// Emitted escaping photon-count proxy per collected excitation
    /// photon-count proxy. No hidden outcoupling, quantum data or material.
    pub yield_fraction: f64,
}
impl Default for Settings {
    fn default() -> Self {
        Self {
            excitation: Band { first: 400, last: 480 },
            emission: Band { first: 560, last: 580 },
            capture: 0.9,
            yield_fraction: 0.85,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum LightOrigin {
    Synthetic,
    OfficialD65,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Light {
    normalized: Spectrum,
    origin: LightOrigin,
}
impl Light {
    fn from_weights(weights: &Spectrum, origin: LightOrigin) -> Result<Self, Error> {
        if weights.iter().any(|&v| !v.is_finite() || !(0. ..=1e12).contains(&v)) {
            return Err(Error::Light);
        }
        let max = weights.iter().copied().fold(0., f64::max);
        if max <= 0. {
            return Err(Error::Light);
        }
        let scaled = weights.map(|v| v / max);
        let total = scaled.iter().sum::<f64>();
        Ok(Self { normalized: scaled.map(|v| v / total), origin })
    }
    /// Declared numerical spectral-power weights, never a named standard.
    pub fn synthetic(weights: &Spectrum) -> Result<Self, Error> {
        Self::from_weights(weights, LightOrigin::Synthetic)
    }
    pub fn d65(source: &Illuminant) -> Result<Self, Error> {
        if source.receipt().official() != Some(Official::D65) {
            return Err(Error::Standard);
        }
        Self::from_weights(source.values(), LightOrigin::OfficialD65)
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Budget {
    pub incident: f64,
    pub elastic: f64,
    pub excitation: f64,
    pub other_unreturned: f64,
    pub excitation_photons: f64,
    pub emitted_photons: f64,
    pub emitted: f64,
    /// Excitation power not returned via the synthetic emission rule.
    pub excitation_unreturned: f64,
    pub returned: f64,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Response {
    incoming: Spectrum,
    elastic: Spectrum,
    excitation: Spectrum,
    emitted: Spectrum,
    outgoing: Spectrum,
    pub budget: Budget,
}
impl Response {
    pub fn incoming(&self) -> &Spectrum {
        &self.incoming
    }
    pub fn elastic(&self) -> &Spectrum {
        &self.elastic
    }
    pub fn excitation(&self) -> &Spectrum {
        &self.excitation
    }
    pub fn emitted(&self) -> &Spectrum {
        &self.emitted
    }
    pub fn outgoing(&self) -> &Spectrum {
        &self.outgoing
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Comparison {
    /// Both evaluations use the same original unit incident-power basis.
    /// B removes the nominated excitation band without renormalizing.
    a: Response,
    b: Response,
    reference: Light,
}
impl Comparison {
    pub fn a(&self) -> &Response {
        &self.a
    }
    pub fn b(&self) -> &Response {
        &self.b
    }
}
fn unit(v: f64) -> bool {
    v.is_finite() && (0. ..=1.).contains(&v)
}
fn validate(base: &Spectrum, s: Settings) -> Result<(), Error> {
    if base.iter().any(|&v| !unit(v)) {
        return Err(Error::Base);
    }
    if !s.excitation.valid() || !s.emission.valid() || s.emission.first <= s.excitation.last {
        return Err(Error::Bands);
    }
    if !unit(s.capture) {
        return Err(Error::Strength);
    }
    if !unit(s.yield_fraction) {
        return Err(Error::Yield);
    }
    Ok(())
}

fn response(incoming: Spectrum, base: &Spectrum, s: Settings) -> Result<Response, Error> {
    let mut elastic = [0.; N];
    let mut excitation = [0.; N];
    let mut budget = Budget::default();
    let inputs = incoming.iter().zip(base);
    let outputs = elastic.iter_mut().zip(&mut excitation);
    for ((nm, (&e, &r)), (returned, captured)) in wavelengths().into_iter().zip(inputs).zip(outputs) {
        *returned = e * r;
        // The explicit co-located budget uses only power that the
        // independently declared base did not elastically return.
        let left = e - *returned;
        *captured = if s.excitation.contains(nm) { left * s.capture } else { 0. };
        budget.incident += e;
        budget.elastic += *returned;
        budget.excitation += *captured;
        budget.other_unreturned += left - *captured;
        // Photon-count proxy is E * wavelength in nm; common hc
        // factor omitted. This is not radiant energy.
        budget.excitation_photons += *captured * f64::from(nm);
    }
    let photons = budget.excitation_photons * s.yield_fraction;
    let per_emission_bin = photons / s.emission.count();
    let mut emitted = [0.; N];
    for (nm, power) in wavelengths().into_iter().zip(&mut emitted) {
        if s.emission.contains(nm) {
            *power = per_emission_bin / f64::from(nm);
            budget.emitted += *power;
            budget.emitted_photons += *power * f64::from(nm);
        }
    }
    let mut outgoing = elastic;
    for (total, &extra) in outgoing.iter_mut().zip(&emitted) {
        *total += extra;
    }
    budget.returned = outgoing.iter().sum();
    budget.excitation_unreturned = budget.excitation - budget.emitted;
    // The strictly disjoint longer-wavelength rule makes positive
    // emission lower in energy than captured excitation; no out-of-band
    // photons are invented and blocked illumination is not renormalized.
    if [
        budget.incident,
        budget.elastic,
        budget.excitation,
        budget.other_unreturned,
        budget.excitation_photons,
        budget.emitted_photons,
        budget.emitted,
        budget.excitation_unreturned,
        budget.returned,
    ]
    .into_iter()
    .any(|v| !v.is_finite() || v < 0.)
        || (budget.incident - budget.elastic - budget.excitation - budget.other_unreturned).abs() > EPS
        || (budget.incident - budget.returned - budget.other_unreturned - budget.excitation_unreturned).abs() > EPS
        || (budget.emitted_photons - photons).abs() > EPS * f64::from(LAST_NM)
        || budget.emitted_photons > budget.excitation_photons + EPS * f64::from(LAST_NM)
    {
        return Err(Error::Energy);
    }
    Ok(Response { incoming, elastic, excitation, emitted, outgoing, budget })
}
pub fn compare(base: &Spectrum, light: &Light, s: Settings) -> Result<Comparison, Error> {
    validate(base, s)?;
    let a = response(light.normalized, base, s)?;
    let mut blocked = light.normalized;
    for (nm, power) in wavelengths().into_iter().zip(&mut blocked) {
        if s.excitation.contains(nm) {
            *power = 0.;
        }
    }
    let b = response(blocked, base, s)?;
    Ok(Comparison { a, b, reference: light.clone() })
}

/// Relative radiance-like spectral-power readout under the original
/// common reference white. May exceed white by spectral redistribution.
/// Never called passive reflectance, diffuser color or a paint match.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Display {
    pub xyz: Triple,
    pub linear_srgb: Triple,
    pub rgb: u32,
    pub in_gamut: bool,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RadiancePreview {
    pub original_white: Triple,
    pub elastic_a: Display,
    pub total_a: Display,
    pub total_b: Display,
}
pub fn preview(c: &Comparison, observer: &Observer) -> Result<RadiancePreview, Error> {
    if c.reference.origin != LightOrigin::OfficialD65 || observer.verified_cie() != Some(Official::Cie1931) {
        return Err(Error::Standard);
    }
    let integrate = |power: &Spectrum| {
        let mut value = [0.; 3];
        for (&e, cmf) in power.iter().zip(observer.values()) {
            for (v, &f) in value.iter_mut().zip(cmf) {
                *v += e * f;
            }
        }
        value
    };
    let mut white = integrate(&c.reference.normalized);
    if !white[1].is_finite() || white[1] <= 0. {
        return Err(Error::Display);
    }
    let scale = 100. / white[1];
    white = white.map(|v| v * scale);
    let target = [0.3127 / 0.3290, 1., (1. - 0.3127 - 0.3290) / 0.3290];
    let unit_white = white.map(|v| v / 100.);
    if !unit_white.iter().zip(target).all(|(&a, b)| a.is_finite() && (a - b).abs() < 0.005) {
        return Err(Error::Display);
    }
    let cone = mul(BRADFORD, unit_white);
    let corrected = mul(BRADFORD, target);
    if cone.iter().any(|v| !v.is_finite() || *v <= 0.) {
        return Err(Error::Display);
    }
    let project = |power: &Spectrum| -> Result<Display, Error> {
        // The outgoing spectrum is already relative power. DO NOT
        // multiply again by the input illuminant or impose XYZ<=white.
        let xyz = integrate(power).map(|v| v * scale);
        if xyz.iter().any(|v| !v.is_finite() || *v < 0.) {
            return Err(Error::Display);
        }
        let mut cone_xyz = mul(BRADFORD, xyz.map(|v| v / 100.));
        for ((value, target), source) in cone_xyz.iter_mut().zip(corrected).zip(cone) {
            *value = *value * target / source;
        }
        let adapted = mul(BRADFORD_INV, cone_xyz);
        let linear_srgb = mul(XYZ_TO_RGB, adapted);
        if linear_srgb.iter().any(|v| !v.is_finite()) {
            return Err(Error::Display);
        }
        let in_gamut = linear_srgb.iter().all(|&v| (-1e-8..=1. + 1e-8).contains(&v));
        let [r, g, b] = linear_srgb.map(encode);
        Ok(Display { xyz, linear_srgb, rgb: (r << 16) | (g << 8) | b, in_gamut })
    };
    Ok(RadiancePreview {
        original_white: white,
        elastic_a: project(c.a.elastic())?,
        total_a: project(c.a.outgoing())?,
        total_b: project(c.b.outgoing())?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < EPS, "{a} != {b}");
    }
    fn index(nm: u16) -> usize {
        usize::from((nm - FIRST_NM) / STEP_NM)
    }
    #[test]
    fn fluorescence_single_bin_photon_budget_and_blocked_excitation() {
        let mut weights = [0.; N];
        weights[index(400)] = 1.;
        let light = Light::synthetic(&weights).unwrap();
        let s = Settings {
            excitation: Band { first: 400, last: 400 },
            emission: Band { first: 600, last: 600 },
            capture: 1.,
            yield_fraction: 0.5,
        };
        let c = compare(&[0.25; N], &light, s).unwrap();
        let a = c.a.budget;
        near(a.incident, 1.);
        near(a.elastic, 0.25);
        near(a.excitation, 0.75);
        near(a.excitation_photons, 300.);
        near(a.emitted_photons, 150.);
        near(a.emitted, 0.25);
        near(a.excitation_unreturned, 0.5);
        near(a.returned, 0.5);
        assert_eq!(c.a.incoming()[index(600)], 0.);
        assert_eq!(c.a.outgoing()[index(600)], 0.25);
        assert_eq!(c.a.elastic()[index(600)], 0.);
        assert_eq!(c.b.budget, Budget::default());
        assert_eq!(c.b.outgoing(), &[0.; N]);
        // The emission peak is radiant power, not an impossible
        // infinite scalar reflectance at the unilluminated wavelength.
        assert!(c.a.outgoing()[index(600)] > c.a.incoming()[index(600)]);
    }
    #[test]
    fn fluorescence_uniform_reference_zero_controls_nonnegative_and_invalid() {
        let light = Light::synthetic(&[1.; N]).unwrap();
        let s = Settings::default();
        let c = compare(&[0.25; N], &light, s).unwrap();
        near(c.a.budget.incident, 1.);
        assert!(c.a.budget.emitted > 0.);
        assert_eq!(c.b.budget.emitted, 0.);
        assert_eq!(c.b.budget.excitation_photons, 0.);
        assert!(c.b.budget.incident < c.a.budget.incident);
        assert!(c.a.outgoing().iter().zip(c.a.incoming()).any(|(out, inc)| out > inc));
        for (i, nm) in wavelengths().into_iter().enumerate() {
            if !s.excitation.contains(nm) {
                assert_eq!(c.a.elastic()[i], c.b.elastic()[i]);
            } else {
                assert_eq!(c.b.incoming()[i], 0.);
            }
            if !s.emission.contains(nm) {
                assert_eq!(c.a.emitted()[i], 0.);
            }
        }
        for control in [
            compare(&[1.; N], &light, s).unwrap(),
            compare(&[0.25; N], &light, Settings { capture: 0., ..s }).unwrap(),
            compare(&[0.25; N], &light, Settings { yield_fraction: 0., ..s }).unwrap(),
        ] {
            assert_eq!(control.a.emitted(), &[0.; N]);
            assert_eq!(control.a.outgoing(), control.a.elastic());
        }
        for capture in [0., 0.1, 0.5, 1.] {
            for yield_fraction in [0., 0.5, 1.] {
                for base in [0., 0.1, 0.99, 1.] {
                    let c = compare(&[base; N], &light, Settings { capture, yield_fraction, ..s }).unwrap();
                    for f in [&c.a, &c.b] {
                        let b = f.budget;
                        near(b.incident, b.returned + b.excitation_unreturned + b.other_unreturned);
                        assert!(b.emitted <= b.excitation && b.excitation_photons + EPS >= b.emitted_photons);
                    }
                }
            }
        }
        assert_eq!(compare(&[1.1; N], &light, s), Err(Error::Base));
        assert_eq!(
            compare(&[0.25; N], &light, Settings { emission: Band { first: 480, last: 500 }, ..s }),
            Err(Error::Bands)
        );
        assert_eq!(
            compare(&[0.25; N], &light, Settings { excitation: Band { first: 401, last: 450 }, ..s }),
            Err(Error::Bands)
        );
        assert_eq!(compare(&[0.25; N], &light, Settings { yield_fraction: f64::NAN, ..s }), Err(Error::Yield));
        assert_eq!(Light::synthetic(&[0.; N]), Err(Error::Light));
    }
    #[test]
    fn fluorescence_synthetic_light_and_matching_functions_cannot_claim_standard() {
        let mut light = String::from("wavelength_nm,relative_spd\n");
        let mut observer = String::from("wavelength_nm,x_bar,y_bar,z_bar\n");
        for nm in wavelengths() {
            light.push_str(&format!("{nm},1\n"));
            observer.push_str(&format!("{nm},0.9,1,0.7\n"));
        }
        let l = Illuminant::from_csv("D65 misleading name", light.as_bytes()).unwrap();
        let o = Observer::from_csv("1931 misleading name", observer.as_bytes()).unwrap();
        assert_eq!(Light::d65(&l), Err(Error::Standard));
        let c = compare(&[0.25; N], &Light::synthetic(&[1.; N]).unwrap(), Settings::default()).unwrap();
        assert_eq!(preview(&c, &o), Err(Error::Standard));
    }
    #[test]
    #[ignore = "requires original local public CIE files (documented env paths)"]
    fn fluorescence_original_d65_direct_power_colorimetry_not_passive_reflectance() {
        let paths = ["PROCRAFT_PIGMENT_D65_CSV", "PROCRAFT_PIGMENT_CMF_CSV"].map(|v| std::env::var_os(v).unwrap());
        let [light, observer] = paths.map(|v| std::fs::read(v).unwrap());
        let l = Illuminant::from_csv("Original D65", &light).unwrap();
        let o = Observer::from_csv("Original 1931", &observer).unwrap();
        let light = Light::d65(&l).unwrap();
        let c = compare(&[0.25; N], &light, Settings::default()).unwrap();
        let d = preview(&c, &o).unwrap();
        let old = super::super::relative_response(&[0.25; N], l.values(), o.values()).unwrap();
        let old = super::super::d65_display_reference(old).unwrap();
        assert_eq!(d.elastic_a.rgb, old.rgb);
        for (a, b) in d.elastic_a.xyz.into_iter().zip(old.sampled.object) {
            assert!((a - b).abs() < 2e-10);
        }
        assert_eq!((d.elastic_a.rgb, d.total_a.rgb, d.total_b.rgb), (0x898989, 0xcfd07a, 0x878d00));
        assert!((d.total_a.xyz[1] - 59.804409971448685).abs() < 2e-10);
        assert!((d.total_b.xyz[1] - 24.111942268708873).abs() < 2e-10);
        assert!(!d.total_b.in_gamut);
        // An arbitrary fluorescent spectrum may exceed its incident
        // per-band power, including total XYZ component white bounds.
        // The direct output route is independently admitted as radiance.
        let s = Settings {
            excitation: Band { first: 380, last: 545 },
            emission: Band { first: 555, last: 555 },
            capture: 1.,
            yield_fraction: 1.,
        };
        let c = compare(&[0.; N], &light, s).unwrap();
        let d = preview(&c, &o).unwrap();
        assert!(c.a.outgoing()[index(555)] > c.a.incoming()[index(555)]);
        assert!(d.total_a.xyz[1] > d.original_white[1]);
        assert!((d.total_a.xyz[1] - 134.77838668333754).abs() < 2e-10);
        assert_eq!(d.total_a.rgb, 0x70ff00);
        assert!(!d.total_a.in_gamut);
        assert_eq!(d.total_b.xyz, [0.; 3]);
    }
}
