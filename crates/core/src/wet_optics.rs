//! Detached finite diffuse spectral strata study of one actually captured oil cell.
//! It is not an optical document compositor, a new retained layer, a chemical
//! inference, or an estimate of the real stack beneath the selected pixel.
//! All optical coefficients and depth scale come from the immutable palette.
//! The second stratum is explicitly declared on paper only.

use crate::{oil_transport::Cell, pigment_mixture as mix, spectral_palette as spectral};
use menrva_engine::document::LayerId;
use std::{fmt, sync::Arc};

const EPS: f64 = 2e-12;

// Ephemeral exact selected owner and plane-version witness. Not a durable
// material ID or authority to write; a change on any private plane is stale.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Identity {
    pub canvas: u64,
    pub layer: LayerId,
    pub version: u64,
    pub revision: u64,
    pub binding: [u8; 32],
    pub planes: [(LayerId, u64); 7],
    pub extent: [u32; 2],
    pub at: [u32; 2],
}

#[derive(Clone, Debug)]
pub struct CapturedCell {
    pub(crate) identity: Identity,
    pub(crate) palette: Arc<spectral::Palette>,
    pub(crate) cell: Cell,
    /// Present only when the actual admitted age-book agrees with this raw
    /// pixel. The optical projection itself still sums mobile + fixed stock.
    pub(crate) clock: Option<u64>,
}
impl CapturedCell {
    pub fn at(&self) -> [u32; 2] {
        self.identity.at
    }
    pub fn extent(&self) -> [u32; 2] {
        self.identity.extent
    }
    pub fn layer(&self) -> u64 {
        self.identity.layer.0
    }
    pub fn revision(&self) -> u64 {
        self.identity.revision
    }
    pub fn palette(&self) -> &spectral::Palette {
        &self.palette
    }
    pub fn cell(&self) -> Cell {
        self.cell
    }
    pub fn age_clock(&self) -> Option<u64> {
        self.clock
    }

    /// A separate same-palette, hypothetical stratum with exact model
    /// quantity units. A neutral opaque Lambertian backing is a declared
    /// fraction, not the actual artwork and not an inferred real substrate.
    pub fn study(&self, added: [u32; spectral::CHANNELS], neutral_backing: f64) -> Result<Study, Error> {
        if !neutral_backing.is_finite() || !(0. ..=1.).contains(&neutral_backing) {
            return Err(Error::Backing);
        }
        let actual =
            spectral::combined_stock(self.cell.mobile().units(), self.cell.fixed().units()).map_err(Error::Source)?;
        let actual = spectral::intrinsic_film(&self.palette, actual).map_err(Error::Source)?;
        let virtual_film = spectral::intrinsic_film(&self.palette, added).map_err(Error::Source)?;
        let only = stack(&self.palette, &actual, &virtual_film, neutral_backing, Order::ActualOnly)?;
        let above = stack(&self.palette, &actual, &virtual_film, neutral_backing, Order::AddedAbove)?;
        let below = stack(&self.palette, &actual, &virtual_film, neutral_backing, Order::AddedBelow)?;
        Ok(Study {
            actual: Isolated::of(&actual),
            added: Isolated::of(&virtual_film),
            only,
            above,
            below,
            neutral_backing,
            added_stock: added,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Source(spectral::Error),
    Backing,
    Passive,
    Balance,
    Display,
}
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Source(e) => write!(f, "{e}"),
            Self::Backing => f.write_str("Use a declared finite neutral reflectance from zero to one."),
            Self::Passive => f.write_str("The optical source is not a passive reciprocal two-port."),
            Self::Balance => f.write_str("Per-band incident energy did not close; no result published."),
            Self::Display => f.write_str("The exact palette's D65 / observer display reference refused the result."),
        }
    }
}
impl std::error::Error for Error {}

// Reciprocal diffuse two-port: distinct front/back reflection is admitted,
// but the same transmittance applies from both sides. Passivity bounds each
// incident direction independently; loss belongs to each individual slab.
#[derive(Clone, Copy, Debug)]
struct Port {
    front: f64,
    back: f64,
    t: f64,
    front_loss: f64,
    back_loss: f64,
}
fn unit(x: f64) -> Result<f64, Error> {
    if !x.is_finite() || !(-EPS..=1. + EPS).contains(&x) {
        return Err(Error::Passive);
    }
    Ok(x.clamp(0., 1.))
}
impl Port {
    fn admit_rt(front: f64, back: f64, t: f64) -> Result<(f64, f64, f64), Error> {
        let (front, back, t) = (unit(front)?, unit(back)?, unit(t)?);
        if front + t > 1. + EPS || back + t > 1. + EPS {
            return Err(Error::Passive);
        }
        // Only bounded floating-point excess permitted; choose the same reciprocal T in
        // both directions. No independent spectral component clipping.
        Ok((front, back, t.min(1. - front).min(1. - back)))
    }
    // Synthetic asymmetric test ports supply R/T only, not a physical K/S
    // loss. Native homogeneous spectral bands always supply direct loss.
    #[cfg(test)]
    fn new(front: f64, back: f64, t: f64) -> Result<Self, Error> {
        let (front, back, t) = Self::admit_rt(front, back, t)?;
        Ok(Self { front, back, t, front_loss: unit(1. - front - t)?, back_loss: unit(1. - back - t)? })
    }
    fn from_band(b: mix::Band) -> Result<Self, Error> {
        let (front, back, t) = Self::admit_rt(b.reflectance, b.reflectance, b.transmittance)?;
        let loss = unit(b.absorption)?;
        if (loss - (1. - front - t)).abs() > EPS {
            return Err(Error::Passive);
        }
        // The subtraction above is only the existing absolute passivity
        // check. Never discard the actual stable loss into that residual.
        Ok(Self { front, back, t, front_loss: loss, back_loss: loss })
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Flux {
    pub(crate) reflected: f64,
    pub(crate) loss: [f64; 2],
    pub(crate) ground: f64,
    pub(crate) residual: f64,
}

/// Unit incident diffuse flux, one or two layers top to bottom, a declared
/// opaque ground. B[i] is the upward return from the remaining stack.
/// Stable denominator (1-r_back)+r_back*(1-B) avoids cancellation near
/// mirrors. A closed perfect-return cavity with zero T admits no incident
/// flux from above. Reciprocal passivity makes t/denominator at most one.
fn trace(layers: &[Port], rho: f64) -> Result<Flux, Error> {
    if layers.is_empty() || layers.len() > 2 || !rho.is_finite() || !(0. ..=1.).contains(&rho) {
        return Err(Error::Passive);
    }
    let n = layers.len();
    let mut returned = [0.; 3];
    let mut reach = [0.; 2];
    returned[n] = rho;
    for i in (0..n).rev() {
        let p = layers[i];
        let b = returned[i + 1];
        let denom = (1. - p.back) + p.back * (1. - b);
        let x = if denom == 0. {
            if p.t != 0. {
                return Err(Error::Passive);
            }
            0.
        } else {
            unit(p.t / denom)?
        };
        reach[i] = x;
        returned[i] = unit(p.front + p.t * x * b)?;
    }
    let mut d = 1.;
    let mut loss = [0.; 2];
    for i in 0..n {
        let p = layers[i];
        let down = d * reach[i];
        let up = returned[i + 1] * down;
        loss[i] = unit(p.front_loss * d + p.back_loss * up)?;
        d = down;
    }
    let ground = unit((1. - rho) * d)?;
    let residual = (returned[0] + loss[0] + loss[1] + ground - 1.).abs();
    if residual > EPS {
        return Err(Error::Balance);
    }
    Ok(Flux { reflected: returned[0], loss, ground, residual })
}

/// Reuse the actual passive trace for detached homogeneous K/S films.
/// There is no dependency on a captured wet-material store or CIE reference.
pub(crate) fn trace_symmetric(upper: mix::Band, lower: Option<mix::Band>, rho: f64) -> Result<Flux, Error> {
    let upper = Port::from_band(upper)?;
    match lower {
        Some(lower) => trace(&[upper, Port::from_band(lower)?], rho),
        None => trace(&[upper], rho),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Isolated {
    pub thickness: f64,
    pub reflection: mix::Spectrum,
    pub transmission: mix::Spectrum,
}
impl Isolated {
    fn of(f: &mix::FilmResult) -> Self {
        Self {
            thickness: f.thickness,
            reflection: f.bands.map(|b| b.reflectance),
            transmission: f.bands.map(|b| b.transmittance),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct StackView {
    pub reflectance: mix::Spectrum,
    pub captured_absorption: mix::Spectrum,
    pub added_absorption: mix::Spectrum,
    pub backing_absorption: mix::Spectrum,
    pub display: mix::DisplayReference,
    /// [returned, captured slab loss, hypothetical slab loss, backing loss]
    /// D65 / CIE 1931 relative Y percentages; sum 100. These are a
    /// luminance-weighted diagnostic, not radiant energy percentages.
    pub relative_y: [f64; 4],
    /// Largest absolute per-band incident power closure error, fractions.
    pub max_balance_error: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Study {
    pub actual: Isolated,
    pub added: Isolated,
    pub only: StackView,
    pub above: StackView,
    pub below: StackView,
    pub neutral_backing: f64,
    pub added_stock: [u32; spectral::CHANNELS],
}
#[derive(Clone, Copy)]
enum Order {
    ActualOnly,
    AddedAbove,
    AddedBelow,
}

fn stack(
    p: &spectral::Palette,
    a: &mix::FilmResult,
    b: &mix::FilmResult,
    rho: f64,
    order: Order,
) -> Result<StackView, Error> {
    let (mut r, mut ca, mut aa, mut ba) = ([0.; mix::N], [0.; mix::N], [0.; mix::N], [0.; mix::N]);
    let mut max_balance_error = 0.0_f64;
    for i in 0..mix::N {
        let actual = Port::from_band(a.bands[i])?;
        let added = Port::from_band(b.bands[i])?;
        let (f, ci, ai) = match order {
            Order::ActualOnly => (trace(&[actual], rho)?, 0, 1),
            Order::AddedAbove => (trace(&[added, actual], rho)?, 1, 0),
            Order::AddedBelow => (trace(&[actual, added], rho)?, 0, 1),
        };
        r[i] = f.reflected;
        ca[i] = f.loss[ci];
        aa[i] = f.loss[ai];
        ba[i] = f.ground;
        max_balance_error = max_balance_error.max(f.residual);
    }
    // These are the palette's actual authenticated original reference files,
    // not arbitrary similarly named SPD/observer or an RGB spectral guess.
    let response = |s: &mix::Spectrum| {
        mix::relative_response(s, p.light().values(), p.observer().values()).map_err(|_| Error::Display)
    };
    let display = mix::d65_display_reference(response(&r)?).map_err(|_| Error::Display)?;
    let relative_y =
        [display.sampled.object[1], response(&ca)?.object[1], response(&aa)?.object[1], response(&ba)?.object[1]];
    if (relative_y.iter().sum::<f64>() - 100.).abs() > 1e-8 {
        return Err(Error::Balance);
    }
    Ok(StackView {
        reflectance: r,
        captured_absorption: ca,
        added_absorption: aa,
        backing_absorption: ba,
        display,
        relative_y,
        max_balance_error,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn near(a: f64, b: f64) {
        assert!((a - b).abs() < 1e-11, "{a:.17} != {b:.17}");
    }

    #[test]
    fn wet_strata_two_port_matches_independent_energy_and_order() {
        let a = Port::new(0.1, 0.1, 0.7).unwrap();
        let b = Port::new(0.5, 0.5, 0.4).unwrap();
        let f = trace(&[a, b], 0.8).unwrap();
        near(f.reflected, 0.47638190954773874);
        near(f.loss[0], 0.3075376884422112);
        near(f.loss[1], 0.11557788944723615);
        near(f.ground, 0.10050251256281403);
        let reverse = trace(&[b, a], 0.8).unwrap();
        near(reverse.reflected, 0.6142182890855458);
        let clear = Port::new(0., 0., 1.).unwrap();
        let mirror = Port::new(1., 1., 0.).unwrap();
        let absorber = Port::new(0., 0., 0.).unwrap();
        for rho in [0., 0.2, 0.7, 1.] {
            let t = trace(&[clear, clear], rho).unwrap();
            near(t.reflected, rho);
            near(t.ground, 1. - rho);
            near(t.loss.iter().sum(), 0.);
            let t = trace(&[mirror, clear], rho).unwrap();
            near(t.reflected, 1.);
            near(t.ground, 0.);
            near(t.loss.iter().sum(), 0.);
            let t = trace(&[absorber, mirror], rho).unwrap();
            near(t.reflected, 0.);
            near(t.loss[0], 1.);
            near(t.loss[1] + t.ground, 0.);
        }
        assert!(Port::new(0.8, 0.2, 0.4).is_err());
        assert!(Port::new(0., f64::NAN, 0.4).is_err());
        assert!(trace(&[clear], -0.01).is_err());
        assert!(trace(&[], 0.9).is_err());
        // Asymmetric reciprocal T and near-mirror conditions: direct
        // independently derived single-layer backed solution and energy.
        for p in [Port::new(0.1, 0.7, 0.3).unwrap(), Port::new(1. - 1e-12, 1. - 1e-12, 1e-13).unwrap()] {
            for rho in [0., 0.3, 0.99, 1.] {
                let f = trace(&[p], rho).unwrap();
                let den = (1. - p.back) + p.back * (1. - rho);
                near(f.reflected, p.front + p.t * p.t * rho / den);
                near(f.ground, p.t * (1. - rho) / den);
                near(f.reflected + f.loss[0] + f.ground, 1.);
            }
        }
        eprintln!("WET STRATA TWO PORT EXECUTED analytic passive/order/singular cases");
    }

    #[test]
    fn wet_strata_direct_band_absorption_survives_repeated_return() {
        let c = mix::Coefficients::new([0.; mix::N], [0.1; mix::N]).unwrap();
        let tiny = mix::Coefficients::new([1e-20; mix::N], [0.1; mix::N]).unwrap();
        let pure = mix::film(&c, 7., &[0.; mix::N]).unwrap().bands[0];
        let slight = mix::film(&tiny, 7., &[0.; mix::N]).unwrap().bands[0];
        assert_eq!(pure.absorption, 0.);
        assert_eq!(1. - pure.reflectance - pure.transmittance, f64::EPSILON / 2.);
        assert!((slight.absorption - 7e-20).abs() < 2e-34);
        let p = Port::from_band(pure).unwrap();
        let q = Port::from_band(slight).unwrap();
        for rho in [0., 0.1, 0.37, 0.999999999999, 1.] {
            let stack = trace(&[p, p], rho).unwrap();
            assert_eq!(stack.loss, [0., 0.]);
            near(stack.reflected + stack.ground, 1.);
            // The same actual two-port route is used by finite backing
            // studies; exact band loss is retained, not rebuilt from R/T.
            let f = trace_symmetric(slight, Some(pure), rho).unwrap();
            assert_eq!(f.loss[1], 0.);
            let lower = mix::film(&c, 7., &[rho; mix::N]).unwrap();
            let upper = mix::film(&tiny, 7., &lower.reflectance).unwrap();
            let expected = upper.film_absorption[0];
            assert!(expected > 0. && expected < 3e-19);
            assert!((f.loss[0] - expected).abs() < 4e-34);
            let reverse = trace(&[p, q], rho).unwrap();
            assert_eq!(reverse.loss[0], 0.);
            assert!(reverse.loss[1] > 0. && reverse.loss[1] < 3e-19);
            near(f.reflected + f.loss.iter().sum::<f64>() + f.ground, 1.);
        }
        eprintln!("WET STRATA DIRECT ABSORPTION EXECUTED exact zero and tiny nonzero losses");
    }

    #[test]
    fn wet_strata_matches_existing_slab_and_split_identical_film() {
        // Independent single-film engine: pure absorption, pure scattering,
        // zero stock, and moderate/high optical depth. A slab split into
        // two identical halves with no interface must compose exactly.
        for (k, s) in [(0., 0.), (0.3, 0.), (0., 1.2), (0.45, 1.2), (30., 20.)] {
            let c = mix::Coefficients::new([k; mix::N], [s; mix::N]).unwrap();
            for depth in [0., 0.031, 1., 5.] {
                for rho in [0., 0.06, 0.5, 0.99, 1.] {
                    let full = mix::film(&c, depth, &[rho; mix::N]).unwrap();
                    let half = mix::film(&c, depth / 2., &[0.; mix::N]).unwrap();
                    let p = Port::from_band(half.bands[0]).unwrap();
                    let f = trace(&[p, p], rho).unwrap();
                    near(f.reflected, full.reflectance[0]);
                    near(f.loss.iter().sum(), full.film_absorption[0]);
                    near(f.ground, full.backing_absorption[0]);
                }
            }
        }
        eprintln!("WET STRATA SPLIT SLAB EXECUTED single and split exact");
    }
}
