//! Detached leading-order Rayleigh scattering of isolated nonabsorbing
//! dielectric spheres: cross section versus fixed particle volume fraction.
//! Not Mie, pigment optics, colour, radiative transport, or canvas.
use std::{f64::consts::PI, fmt};

pub const Q: u32 = 1024;
pub const MIN_RADIUS: u32 = Q;
pub const MAX_RADIUS: u32 = 16 * Q;
pub const MIN_INDEX: u32 = Q;
pub const MAX_INDEX: u32 = 2 * Q;
pub const MAX_VOLUME_PPM: u32 = 1000;
pub const FIRST_NM: u32 = 380;
pub const STEP_NM: u32 = 5;
pub const LAST_NM: u32 = 780;
pub const BANDS: usize = ((LAST_NM - FIRST_NM) / STEP_NM + 1) as usize;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ratio {
    n: i128,
    d: i128,
}
impl Ratio {
    fn new(n: i128, d: i128) -> Self {
        debug_assert!(d > 0);
        let (mut a, mut b) = (n.abs(), d);
        while b != 0 {
            (a, b) = (b, a % b);
        }
        Self { n: n / a, d: d / a }
    }
    pub fn value(self) -> f64 {
        self.n as f64 / self.d as f64
    }
}
impl fmt::Display for Ratio {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.n, self.d)
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Input {
    /// Two independent monodisperse population radii in Q10 nanometers.
    pub radii: [u32; 2],
    /// Shared lossless, nonmagnetic, nondispersive real absolute indices Q10.
    pub medium: u32,
    pub particle: u32,
    /// Shared dilute particle volume fraction in millionths.
    pub volume_ppm: u32,
}
impl Default for Input {
    fn default() -> Self {
        Self { radii: [Q, 3 * Q], medium: 5 * Q / 4, particle: 3 * Q / 2, volume_ppm: 500 }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Radius,
    Index,
    Volume,
    RayleighDomain,
    Ledger,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Radius => "Sphere radius must be 1..16 nanometers", // i18n: literal — localized by the view.
            Self::Index => "Real absolute refractive indices must be 1..2", // i18n: literal — localized by the view.
            Self::Volume => "Particle volume fraction must be 0..1000 millionths", // i18n: literal — localized by the view.
            Self::RayleighDomain => "Conservative external or internal shortest-wavelength size bound exceeds 1/10", // i18n: literal — localized by the view.
            Self::Ledger => "Independent-sphere scattering arithmetic outside numerical domain", // i18n: literal — localized by the view.
        })
    }
}
impl std::error::Error for Error {}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Band {
    pub efficiency: f64,
    pub cross_section_nm2: f64,
    pub independent_bulk_per_m: f64,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Row {
    /// At the shortest vacuum wavelength, [external x, internal m*x].
    pub shortest_size: [f64; 2],
    /// Exact conservative upper bound for both size parameters using pi<22/7.
    pub size_upper_bound: Ratio,
    pub number_density_per_m3: f64,
    pub bands: [Band; BANDS],
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Comparison {
    pub input: Input,
    pub contrast: Ratio,
    /// B/A ratio at one wavelength, per sphere; undefined for index match.
    pub cross_section_ratio: Option<Ratio>,
    /// B/A at equal declared volume concentration, undefined when zero/zero.
    pub bulk_ratio: Option<Ratio>,
    pub number_ratio: Option<Ratio>,
    /// 380 nm/780 nm per-sphere cross section, undefined at index match.
    pub short_long_ratio: Option<Ratio>,
    pub rows: [Row; 2],
}
pub fn wavelength(band: usize) -> u32 {
    assert!(band < BANDS);
    FIRST_NM + STEP_NM * band as u32
}
fn size_bound(input: Input, r: u32) -> Ratio {
    // Require both x=2*pi*n_m*a/lambda and |m*x| for real m=n_p/n_m
    // to be <=1/10 at the shortest wavelength. Rational upper bound
    // pi<22/7 makes the gate exact and deliberately conservative.
    Ratio::new(
        44 * i128::from(input.medium.max(input.particle)) * i128::from(r),
        7 * i128::from(FIRST_NM) * i128::from(Q).pow(2),
    )
}
fn row(input: Input, r: u32, contrast: Ratio) -> Result<Row, Error> {
    let bound = size_bound(input, r);
    if 10 * bound.n > bound.d {
        return Err(Error::RayleighDomain);
    }
    let a = f64::from(r) / f64::from(Q);
    let nm = f64::from(input.medium) / f64::from(Q);
    let np = f64::from(input.particle) / f64::from(Q);
    let fraction = f64::from(input.volume_ppm) / 1_000_000.;
    let sphere_volume_m3 = 4. * PI / 3. * (a * 1e-9).powi(3);
    let count = fraction / sphere_volume_m3;
    let polarization = contrast.value().powi(2);
    let shortest_size = [2. * PI * nm * a / f64::from(FIRST_NM), 2. * PI * np * a / f64::from(FIRST_NM)];
    let bands = std::array::from_fn(|j| {
        let x = 2. * PI * nm * a / f64::from(wavelength(j));
        let efficiency = 8. / 3. * x.powi(4) * polarization;
        let cross_section = PI * a * a * efficiency;
        let independent_bulk = 3. * fraction / (4. * a) * efficiency * 1e9;
        Band { efficiency, cross_section_nm2: cross_section, independent_bulk_per_m: independent_bulk }
    });
    let matched = input.medium == input.particle;
    let occupied = input.volume_ppm > 0;
    // Independent N*C identity in SI units and positive nonzero tails.
    // No clipping or physical error bound inferred from roundoff.
    if !count.is_finite()
        || count < 0.
        || shortest_size.iter().any(|x| !x.is_finite() || *x <= 0. || *x > bound.value())
        || bands.iter().any(|b| {
            let check = count * b.cross_section_nm2 * 1e-18;
            !b.efficiency.is_finite()
                || !b.cross_section_nm2.is_finite()
                || !b.independent_bulk_per_m.is_finite()
                || b.efficiency < 0.
                || b.cross_section_nm2 < 0.
                || b.independent_bulk_per_m < 0.
                || (b.cross_section_nm2 == 0.) != matched
                || (b.independent_bulk_per_m == 0.) != (matched || !occupied)
                || (b.independent_bulk_per_m - check).abs() > 3e-14 * check
        })
    {
        return Err(Error::Ledger);
    }
    Ok(Row { shortest_size, size_upper_bound: bound, number_density_per_m3: count, bands })
}
pub fn compare(input: Input) -> Result<Comparison, Error> {
    let [a, b] = input.radii;
    if [a, b].into_iter().any(|r| !(MIN_RADIUS..=MAX_RADIUS).contains(&r)) {
        return Err(Error::Radius);
    }
    if [input.medium, input.particle].into_iter().any(|n| !(MIN_INDEX..=MAX_INDEX).contains(&n)) {
        return Err(Error::Index);
    }
    if input.volume_ppm > MAX_VOLUME_PPM {
        return Err(Error::Volume);
    }
    let nm = i128::from(input.medium).pow(2);
    let np = i128::from(input.particle).pow(2);
    // Polarizability factor (m²-1)/(m²+2), avoiding cancellation near matched indices.
    let contrast = Ratio::new(np - nm, np + 2 * nm);
    let rows = [row(input, a, contrast)?, row(input, b, contrast)?];
    let (a, b) = (i128::from(a), i128::from(b));
    let nonzero = input.medium != input.particle;
    let occupied = input.volume_ppm > 0;
    Ok(Comparison {
        input,
        contrast,
        rows,
        cross_section_ratio: nonzero.then(|| Ratio::new(b.pow(6), a.pow(6))),
        bulk_ratio: (nonzero && occupied).then(|| Ratio::new(b.pow(3), a.pow(3))),
        number_ratio: occupied.then(|| Ratio::new(a.pow(3), b.pow(3))),
        short_long_ratio: nonzero.then(|| Ratio::new(i128::from(LAST_NM).pow(4), i128::from(FIRST_NM).pow(4))),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn close(a: f64, b: f64) {
        assert!((a - b).abs() <= 1e-12 * b.abs().max(1e-40), "{a} != {b}");
    }
    #[test]
    fn sixth_power_per_sphere_third_power_at_equal_volume_and_spectral_fourth_power() {
        let c = compare(Input::default()).unwrap();
        assert_eq!(c.contrast, Ratio::new(11, 86));
        assert_eq!(c.cross_section_ratio, Some(Ratio::new(729, 1)));
        assert_eq!(c.bulk_ratio, Some(Ratio::new(27, 1)));
        assert_eq!(c.number_ratio, Some(Ratio::new(1, 27)));
        let [a, b] = c.rows;
        close(a.bands[0].cross_section_nm2, 2.501106654968679e-8);
        close(a.bands[34].cross_section_nm2, 5.6992254912804005e-9);
        close(b.bands[34].cross_section_nm2, 4.154735383143412e-6);
        close(a.bands[34].independent_bulk_per_m, 0.0006802949315494585);
        close(b.bands[34].independent_bulk_per_m, 0.01836796315183538);
        close(a.number_density_per_m3, 1.193662073189215e23);
        for (aa, bb) in a.bands.into_iter().zip(b.bands) {
            close(bb.cross_section_nm2 / aa.cross_section_nm2, 729.);
            close(bb.independent_bulk_per_m / aa.independent_bulk_per_m, 27.);
        }
        close(b.bands[0].cross_section_nm2 / b.bands[BANDS - 1].cross_section_nm2, c.short_long_ratio.unwrap().value());
        let reversed = compare(Input { radii: [c.input.radii[1], c.input.radii[0]], ..c.input }).unwrap();
        assert_eq!(reversed.rows, [b, a]);
        assert_eq!(reversed.cross_section_ratio, Some(Ratio::new(1, 729)));
    }
    #[test]
    fn exact_domain_boundary_zero_and_adjacent_index() {
        let base = Input::default();
        // Exact pi-upper-bound admission at one authored radius quantum.
        let r = ((7 * u128::from(FIRST_NM) * u128::from(Q).pow(2)) / (440 * u128::from(base.particle))) as u32;
        assert_eq!(r, 4127);
        assert!(compare(Input { radii: [base.radii[0], r], ..base }).is_ok());
        assert_eq!(compare(Input { radii: [base.radii[0], r + 1], ..base }), Err(Error::RayleighDomain));
        let empty = compare(Input { volume_ppm: 0, ..base }).unwrap();
        assert_eq!(empty.cross_section_ratio, Some(Ratio::new(729, 1)));
        assert_eq!(empty.bulk_ratio, None);
        assert_eq!(empty.number_ratio, None);
        assert!(empty.rows.iter().all(|r| r.number_density_per_m3 == 0.
            && r.bands.iter().all(|b| b.independent_bulk_per_m == 0. && b.cross_section_nm2 > 0.)));
        let matched = compare(Input { particle: base.medium, ..base }).unwrap();
        assert_eq!(matched.contrast, Ratio::new(0, 1));
        assert_eq!(matched.cross_section_ratio, None);
        assert_eq!(matched.bulk_ratio, None);
        assert_eq!(matched.short_long_ratio, None);
        assert_eq!(matched.number_ratio, Some(Ratio::new(1, 27)));
        assert!(matched.rows.iter().all(|r| {
            r.bands.iter().all(|b| b.cross_section_nm2 == 0. && b.efficiency == 0. && b.independent_bulk_per_m == 0.)
        }));
        let adjacent = compare(Input { particle: base.medium + 1, ..base }).unwrap();
        assert!(
            adjacent
                .rows
                .iter()
                .all(|r| r.bands.iter().all(|b| b.cross_section_nm2 > 0. && b.independent_bulk_per_m > 0.))
        );
        let lower = compare(Input { particle: base.medium - 1, ..base }).unwrap();
        assert!(
            lower.contrast.value() < 0. && lower.rows.iter().all(|r| r.bands.iter().all(|b| b.cross_section_nm2 > 0.))
        );
        assert_eq!(compare(Input { radii: [0, base.radii[1]], ..base }), Err(Error::Radius));
        assert_eq!(compare(Input { medium: MIN_INDEX - 1, ..base }), Err(Error::Index));
        assert_eq!(compare(Input { volume_ppm: MAX_VOLUME_PPM + 1, ..base }), Err(Error::Volume));
        // No special bypass of size criteria on zero scattering/stock.
        assert_eq!(
            compare(Input { radii: [base.radii[0], MAX_RADIUS], particle: base.medium, volume_ppm: 0, ..base }),
            Err(Error::RayleighDomain)
        );
    }
}
