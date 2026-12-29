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

    /// Separate detached boundary experiment: the captured and hypothetical
    /// film inventories stay exactly as in the opaque strata study. Only a
    /// declared passive terminal return and unreturned escape split changes.
    pub fn study_transmission(
        &self,
        added: [u32; spectral::CHANNELS],
        backing: TransmissiveBacking,
    ) -> Result<TransmissionStudy, Error> {
        let actual =
            spectral::combined_stock(self.cell.mobile().units(), self.cell.fixed().units()).map_err(Error::Source)?;
        let actual = spectral::intrinsic_film(&self.palette, actual).map_err(Error::Source)?;
        let virtual_film = spectral::intrinsic_film(&self.palette, added).map_err(Error::Source)?;
        let only = transmission_stack(&self.palette, &actual, &virtual_film, backing, Order::ActualOnly)?;
        let above = transmission_stack(&self.palette, &actual, &virtual_film, backing, Order::AddedAbove)?;
        let below = transmission_stack(&self.palette, &actual, &virtual_film, backing, Order::AddedBelow)?;
        Ok(TransmissionStudy {
            actual: Isolated::of(&actual),
            added: Isolated::of(&virtual_film),
            only,
            above,
            below,
            backing,
            added_stock: added,
        })
    }
}

/// Declared wavelength-independent diffuse BACKING coefficients for front
/// incidence only. No rear illumination or returned light beyond this
/// terminal, no physical substrate or RGB inference, no monitor calibration.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransmissiveBacking {
    reflectance: f64,
    transmission: f64,
}
impl TransmissiveBacking {
    pub fn new(reflectance: f64, transmission: f64) -> Result<Self, Error> {
        if !reflectance.is_finite() || !(0. ..=1.).contains(&reflectance) {
            return Err(Error::Backing);
        }
        if !transmission.is_finite()
            || !(0. ..=1.).contains(&transmission)
            || Self::remaining(reflectance, transmission) < 0.
        {
            // Strict declarations, not the tolerance used to check
            // computed energy closure. Never silently clip either input.
            return Err(Error::Passive);
        }
        Ok(Self { reflectance, transmission })
    }

    // Symmetric signed remainder. If the larger share is >=1/2,
    // subtracting it from 1 is exact by Sterbenz's lemma; the second
    // subtraction cannot hide the sign of a represented excess, even
    // at the least subnormal. Otherwise both shares are <1/2 and the
    // sign is necessarily passive. This is the exact admission sign
    // test, not a promise of correctly rounded positive magnitude when
    // both shares are below 1/2.
    fn remaining(reflectance: f64, transmission: f64) -> f64 {
        (1. - reflectance.max(transmission)) - reflectance.min(transmission)
    }

    /// Greatest representable passive transmission for this exact
    /// reflectance. If the rounded complement is above the true
    /// remaining share, its immediate predecessor is the maximum.
    /// This is an explicit maximum action, not clipping declarations.
    pub fn maximum_transmission(reflectance: f64) -> Result<Self, Error> {
        let rounded = 1. - reflectance;
        match Self::new(reflectance, rounded) {
            Err(Error::Passive) if rounded > 0. => Self::new(reflectance, rounded.next_down()),
            result => result,
        }
    }

    pub fn reflectance(self) -> f64 {
        self.reflectance
    }
    pub fn transmission(self) -> f64 {
        self.transmission
    }
    pub fn absorption(self) -> f64 {
        let hi = self.reflectance.max(self.transmission);
        let lo = self.reflectance.min(self.transmission);
        if hi >= 0.5 {
            // First subtraction is exact by Sterbenz, second rounds
            // the true remaining fraction once. Keep this former path.
            return (1. - hi) - lo;
        }
        // FastTwoSum with magnitude ordering returns an error-free
        // high/low sum for these finite, bounded binary64 numbers.
        // Admission stays independently governed by the signed test.
        let split = |a: f64, b: f64| {
            let (a, b) = if a.abs() >= b.abs() { (a, b) } else { (b, a) };
            let s = a + b;
            (s, (a - s) + b)
        };
        let (s, tail) = split(hi, lo);
        if s >= 0.5 {
            // Sterbenz again: 1-s is exact; retain the exact low
            // component of hi+lo before rounding the remainder.
            return (1. - s) - tail;
        }
        let (head, err) = split(1., -s);
        let (change, small) = split(err, -tail);
        let (rounded, rest) = split(head, change);
        if small == 0. {
            return rounded;
        }
        // Exact remainder is rounded + rest + small. Here rounded
        // lies near [0.5,1]; small is below a second-order ULP and
        // can only tip an adjacent midpoint. Compare its sign on
        // each actual half-spacing, including the unequal spacings
        // at powers of two. Near equality the first subtraction is
        // exact by Sterbenz; away from equality the tiny second-order
        // component cannot change its sign.
        let up = rounded.next_up();
        let down = rounded.next_down();
        let above = (rest - (up - rounded) * 0.5) + small;
        let below = (rest + (rounded - down) * 0.5) + small;
        let odd = rounded.to_bits() & 1 != 0;
        if above > 0. || (above == 0. && odd) {
            up
        } else if below < 0. || (below == 0. && odd) {
            down
        } else {
            rounded
        }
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
    // Internal downward flux at the original opaque backing location,
    // needed only to split nonreturn into absorption and open rear exit.
    incident_on_backing: f64,
}

/// Unit incident diffuse flux, one or two layers top to bottom, a declared
/// opaque ground. B[i] is the upward return from the remaining stack.
/// Retain its independently solved nonreturn N[i] as well. The denominator
/// (1-r_back)+r_back*N avoids cancellation near mirrors, even when B rounds
/// to one. A closed perfect-return cavity with zero T admits no incident
/// flux from above. Reciprocal passivity makes t/denominator at most one.
fn trace(layers: &[Port], rho: f64) -> Result<Flux, Error> {
    trace_opaque(layers, rho, 1. - rho)
}

/// An analytical, physically opaque terminal can have separately
/// calculated nonreturn even when its reflectance rounds to one.
/// Declared ordinary reflectance grounds still use exactly 1-rho.
fn trace_opaque(layers: &[Port], rho: f64, terminal_loss: f64) -> Result<Flux, Error> {
    if layers.is_empty()
        || layers.len() > 2
        || !rho.is_finite()
        || !(0. ..=1.).contains(&rho)
        || !terminal_loss.is_finite()
        || !(0. ..=1.).contains(&terminal_loss)
        || (rho + terminal_loss - 1.).abs() > EPS
    {
        return Err(Error::Passive);
    }
    let n = layers.len();
    let mut returned = [0.; 3];
    let mut nonreturned = [0.; 3];
    let mut reach = [0.; 2];
    *returned.get_mut(n).ok_or(Error::Balance)? = rho;
    *nonreturned.get_mut(n).ok_or(Error::Balance)? = terminal_loss;
    for i in (0..n).rev() {
        let p = *layers.get(i).ok_or(Error::Balance)?;
        let b = *returned.get(i + 1).ok_or(Error::Balance)?;
        let below = *nonreturned.get(i + 1).ok_or(Error::Balance)?;
        let denom = (1. - p.back) + p.back * below;
        let x = if denom == 0. {
            if p.t != 0. {
                return Err(Error::Passive);
            }
            0.
        } else {
            unit(p.t / denom)?
        };
        *reach.get_mut(i).ok_or(Error::Balance)? = x;
        let direct_return = unit(p.front + p.t * x * b)?;
        // For unit incidence on this slab: front loss, plus the
        // downward flux times back-side loss of its returned portion
        // and the lower stack's full nonreturn. No subtraction of B.
        let direct_nonreturn = unit(p.front_loss + x * (p.back_loss * b + below))?;
        // Check the independently calculated pair before selecting the
        // more stable boundary form. Never normalize invalid energy.
        if (direct_return + direct_nonreturn - 1.).abs() > EPS {
            return Err(Error::Balance);
        }
        *nonreturned.get_mut(i).ok_or(Error::Balance)? = direct_nonreturn;
        *returned.get_mut(i).ok_or(Error::Balance)? = mix::near_unit_return(direct_return, direct_nonreturn);
    }
    let mut d = 1.;
    let mut loss = [0.; 2];
    for i in 0..n {
        let p = *layers.get(i).ok_or(Error::Balance)?;
        let down = d * reach.get(i).ok_or(Error::Balance)?;
        let up = returned.get(i + 1).ok_or(Error::Balance)? * down;
        *loss.get_mut(i).ok_or(Error::Balance)? = unit(p.front_loss * d + p.back_loss * up)?;
        d = down;
    }
    let ground = unit(terminal_loss * d)?;
    let residual = (returned[0] + loss[0] + loss[1] + ground - 1.).abs();
    if residual > EPS {
        return Err(Error::Balance);
    }
    Ok(Flux { reflected: returned[0], loss, ground, residual, incident_on_backing: d })
}

#[derive(Clone, Copy, Debug)]
struct TransmissionFlux {
    reflected: f64,
    loss: [f64; 2],
    backing_loss: f64,
    rear_exit: f64,
    residual: f64,
}
fn trace_transmission(layers: &[Port], backing: TransmissiveBacking) -> Result<TransmissionFlux, Error> {
    // The terminal return R determines all repeated returns above it;
    // separating the nonreturn into absorption and transmission cannot
    // change the actual slab optical solution. Reuse that exact trace.
    let f = trace(layers, backing.reflectance())?;
    if backing.transmission() == 0. {
        return Ok(TransmissionFlux {
            reflected: f.reflected,
            loss: f.loss,
            backing_loss: f.ground,
            rear_exit: 0.,
            residual: f.residual,
        });
    }
    let backing_loss = unit(backing.absorption() * f.incident_on_backing)?;
    let rear_exit = unit(backing.transmission() * f.incident_on_backing)?;
    let residual = (f.reflected + f.loss[0] + f.loss[1] + backing_loss + rear_exit - 1.).abs();
    if (backing_loss + rear_exit - f.ground).abs() > EPS || residual > EPS {
        return Err(Error::Balance);
    }
    Ok(TransmissionFlux { reflected: f.reflected, loss: f.loss, backing_loss, rear_exit, residual })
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

/// Analytical semi-infinite lower film: its nonreturn is explicitly
/// absorbed in that film, not inferred from its rounded R.
pub(crate) fn trace_symmetric_opaque_limit(upper: mix::Band, limit: mix::Band) -> Result<Flux, Error> {
    if limit.transmittance != 0. {
        return Err(Error::Passive);
    }
    trace_opaque(&[Port::from_band(upper)?], limit.reflectance, limit.absorption)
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
        let actual = Port::from_band(*a.bands.get(i).ok_or(Error::Balance)?)?;
        let added = Port::from_band(*b.bands.get(i).ok_or(Error::Balance)?)?;
        let (f, ci, ai) = match order {
            Order::ActualOnly => (trace(&[actual], rho)?, 0, 1),
            Order::AddedAbove => (trace(&[added, actual], rho)?, 1, 0),
            Order::AddedBelow => (trace(&[actual, added], rho)?, 0, 1),
        };
        *r.get_mut(i).ok_or(Error::Balance)? = f.reflected;
        *ca.get_mut(i).ok_or(Error::Balance)? = *f.loss.get(ci).ok_or(Error::Balance)?;
        *aa.get_mut(i).ok_or(Error::Balance)? = *f.loss.get(ai).ok_or(Error::Balance)?;
        *ba.get_mut(i).ok_or(Error::Balance)? = f.ground;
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

#[derive(Clone, Debug, PartialEq)]
pub struct TransmissionStackView {
    pub reflectance: mix::Spectrum,
    pub transmission: mix::Spectrum,
    pub captured_absorption: mix::Spectrum,
    pub added_absorption: mix::Spectrum,
    pub backing_absorption: mix::Spectrum,
    pub reflected_display: mix::DisplayReference,
    pub transmitted_display: mix::DisplayReference,
    /// [front return, captured loss, declared loss, backing loss, rear exit]
    /// relative D65/CIE 1931 Y percentages, not measured radiant power.
    pub relative_y: [f64; 5],
    pub max_balance_error: f64,
}
#[derive(Clone, Debug, PartialEq)]
pub struct TransmissionStudy {
    pub actual: Isolated,
    pub added: Isolated,
    pub only: TransmissionStackView,
    pub above: TransmissionStackView,
    pub below: TransmissionStackView,
    pub backing: TransmissiveBacking,
    pub added_stock: [u32; spectral::CHANNELS],
}
fn transmission_stack(
    p: &spectral::Palette,
    a: &mix::FilmResult,
    b: &mix::FilmResult,
    backing: TransmissiveBacking,
    order: Order,
) -> Result<TransmissionStackView, Error> {
    let (mut r, mut t, mut ca, mut aa, mut ba) = ([0.; mix::N], [0.; mix::N], [0.; mix::N], [0.; mix::N], [0.; mix::N]);
    let mut max_balance_error = 0.0_f64;
    for i in 0..mix::N {
        let actual = Port::from_band(*a.bands.get(i).ok_or(Error::Balance)?)?;
        let added = Port::from_band(*b.bands.get(i).ok_or(Error::Balance)?)?;
        let (f, ci, ai) = match order {
            Order::ActualOnly => (trace_transmission(&[actual], backing)?, 0, 1),
            Order::AddedAbove => (trace_transmission(&[added, actual], backing)?, 1, 0),
            Order::AddedBelow => (trace_transmission(&[actual, added], backing)?, 0, 1),
        };
        *r.get_mut(i).ok_or(Error::Balance)? = f.reflected;
        *t.get_mut(i).ok_or(Error::Balance)? = f.rear_exit;
        *ca.get_mut(i).ok_or(Error::Balance)? = *f.loss.get(ci).ok_or(Error::Balance)?;
        *aa.get_mut(i).ok_or(Error::Balance)? = *f.loss.get(ai).ok_or(Error::Balance)?;
        *ba.get_mut(i).ok_or(Error::Balance)? = f.backing_loss;
        max_balance_error = max_balance_error.max(f.residual);
    }
    let response = |s: &mix::Spectrum| {
        mix::relative_response(s, p.light().values(), p.observer().values()).map_err(|_| Error::Display)
    };
    let reflected_display = mix::d65_display_reference(response(&r)?).map_err(|_| Error::Display)?;
    let transmitted_display = mix::d65_display_reference(response(&t)?).map_err(|_| Error::Display)?;
    let relative_y = [
        reflected_display.sampled.object[1],
        response(&ca)?.object[1],
        response(&aa)?.object[1],
        response(&ba)?.object[1],
        transmitted_display.sampled.object[1],
    ];
    if (relative_y.iter().sum::<f64>() - 100.).abs() > 1e-8 {
        return Err(Error::Balance);
    }
    Ok(TransmissionStackView {
        reflectance: r,
        transmission: t,
        captured_absorption: ca,
        added_absorption: aa,
        backing_absorption: ba,
        reflected_display,
        transmitted_display,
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
    fn wet_strata_transmissive_terminal_preserves_exact_return_and_splits_passive_nonreturn() {
        let a = Port::new(0.1, 0.1, 0.7).unwrap();
        let b = Port::new(0.5, 0.5, 0.4).unwrap();
        let terminal = TransmissiveBacking::new(0.3, 0.4).unwrap();
        let f = trace_transmission(&[a, b], terminal).unwrap();
        // Independently solved five shares of exact rational network:
        // front, two actual slab losses, terminal absorption, rear exit.
        near(f.reflected, 15602. / 40135.);
        near(f.loss[0], 11338. / 40135.);
        near(f.loss[1], 679. / 8027.);
        near(f.backing_loss, 840. / 8027.);
        near(f.rear_exit, 1120. / 8027.);
        let old = trace(&[a, b], 0.3).unwrap();
        let opaque = trace_transmission(&[a, b], TransmissiveBacking::new(0.3, 0.).unwrap()).unwrap();
        assert_eq!(
            (opaque.reflected, opaque.loss, opaque.backing_loss, opaque.residual),
            (old.reflected, old.loss, old.ground, old.residual)
        );
        assert_eq!(opaque.rear_exit, 0.);
        assert_eq!(f.reflected, old.reflected);
        assert_eq!(f.loss, old.loss);
        near(f.backing_loss + f.rear_exit, old.ground);
        near(f.reflected + f.loss.iter().sum::<f64>() + f.backing_loss + f.rear_exit, 1.);
        assert!(f.residual <= EPS);
        let reverse = trace_transmission(&[b, a], terminal).unwrap();
        assert!((f.reflected - reverse.reflected).abs() > 0.01);

        let clear = Port::new(0., 0., 1.).unwrap();
        let mirror = Port::new(1., 1., 0.).unwrap();
        let open = TransmissiveBacking::new(0., 1.).unwrap();
        let f = trace_transmission(&[clear, clear], open).unwrap();
        assert_eq!((f.reflected, f.loss, f.backing_loss, f.rear_exit), (0., [0.; 2], 0., 1.));
        for (r, t) in [(0., 0.), (0., 0.25), (0.25, 0.5), (0.5, 0.5), (1., 0.)] {
            let terminal = TransmissiveBacking::new(r, t).unwrap();
            let f = trace_transmission(&[clear], terminal).unwrap();
            assert_eq!((f.reflected, f.loss, f.backing_loss, f.rear_exit), (r, [0.; 2], terminal.absorption(), t));
            let reflected = trace_transmission(&[mirror, clear], terminal).unwrap();
            assert_eq!(
                (reflected.reflected, reflected.loss, reflected.backing_loss, reflected.rear_exit),
                (1., [0.; 2], 0., 0.)
            );
        }
        // Separate exact single pure-absorber slab, with return through
        // the film and a transmitted terminal; retain direct slab loss.
        let coeff = mix::Coefficients::new([2.; mix::N], [0.; mix::N]).unwrap();
        let band = mix::film(&coeff, 0.5, &[0.; mix::N]).unwrap().bands[0];
        let p = Port::from_band(band).unwrap();
        let t = (-1_f64).exp();
        let f = trace_transmission(&[p], terminal).unwrap();
        near(f.reflected, t * t * 0.3);
        near(f.rear_exit, t * 0.4);
        near(f.backing_loss, t * 0.3);
        near(f.loss[0], (1. - t) * (1. + 0.3 * t));
        for (r, t) in
            [(f64::NAN, 0.), (0., f64::INFINITY), (-0.1, 0.), (0., -0.1), (0.75, 0.5), (1., f64::MIN_POSITIVE)]
        {
            assert!(TransmissiveBacking::new(r, t).is_err());
        }
        eprintln!("WET STRATA TRANSMISSION EXECUTED passive terminal and independent exact split");
    }

    #[test]
    fn wet_strata_terminal_passivity_and_maximum_are_symmetric_at_representable_boundary() {
        let small = 2_f64.powi(-54);
        let near_one = 1_f64.next_down();
        let least = f64::from_bits(1);
        // Literal former direction-sensitive comparison and absorption.
        assert_eq!(1. - small, 1.);
        assert!(1. <= 1. - small);
        assert_eq!((1. - small) - near_one, 2. * small);
        for excess in [small, least] {
            assert_eq!(TransmissiveBacking::new(excess, 1.), Err(Error::Passive));
            assert_eq!(TransmissiveBacking::new(1., excess), Err(Error::Passive));
        }
        let clear = Port::new(0., 0., 1.).unwrap();
        for (r, t, loss) in [
            (small, near_one, small),
            (near_one, small, small),
            (0.25, 0.75, 0.),
            (0.75, 0.25, 0.),
            (0., 1., 0.),
            (1., 0., 0.),
            (least, near_one, 1. - near_one),
            (near_one, least, 1. - near_one),
        ] {
            let b = TransmissiveBacking::new(r, t).unwrap();
            assert_eq!(b.reflectance().to_bits(), r.to_bits());
            assert_eq!(b.transmission().to_bits(), t.to_bits());
            assert_eq!(b.absorption().to_bits(), loss.to_bits());
            assert_eq!(TransmissiveBacking::new(t, r).unwrap().absorption().to_bits(), loss.to_bits());
            let f = trace_transmission(&[clear], b).unwrap();
            assert_eq!((f.reflected, f.loss, f.backing_loss, f.rear_exit), (r, [0.; 2], loss, t));
            assert!(f.residual <= EPS);
        }
        // The explicit maximum does not return an invalid rounded-up
        // complement, and the next representable transmission is refused.
        for r in [0., least, small, 0.1, 0.25, 0.3, 0.5, near_one, 1.] {
            let b = TransmissiveBacking::maximum_transmission(r).unwrap();
            let t = b.transmission();
            assert_eq!(b.reflectance().to_bits(), r.to_bits());
            assert_eq!(TransmissiveBacking::new(r, t), Ok(b));
            assert!(TransmissiveBacking::new(r, t.next_up()).is_err());
            let f = trace_transmission(&[clear], b).unwrap();
            assert_eq!((f.reflected, f.backing_loss, f.rear_exit), (r, b.absorption(), t));
        }
        assert_eq!(TransmissiveBacking::maximum_transmission(small).unwrap().transmission(), near_one);
        assert_eq!(TransmissiveBacking::maximum_transmission(small).unwrap().absorption(), small);
        assert_eq!(TransmissiveBacking::maximum_transmission(least).unwrap().transmission(), near_one);
        assert_eq!(TransmissiveBacking::maximum_transmission(f64::NAN), Err(Error::Backing));
        assert_eq!(TransmissiveBacking::maximum_transmission(-0.1), Err(Error::Backing));
        eprintln!("WET STRATA TERMINAL STRICT SYMMETRIC REPRESENTABLE PASSIVITY AND MAXIMUM EXECUTED");
    }

    #[test]
    fn wet_strata_terminal_exact_rounded_absorption_preserves_both_small_shares_and_midpoints() {
        let h = 2_f64.powi(-54);
        let least = f64::from_bits(1);
        let prev = 1_f64.next_down();
        let almost_half = 0.5_f64.next_down();
        // The sign gate already admitted both exact passive shares, but
        // sequential subtraction rounded the same half ULP away twice.
        assert_eq!(TransmissiveBacking::remaining(h, h), 1.);
        assert_eq!(TransmissiveBacking::new(h, h).unwrap().absorption(), prev);
        // Summing the shares first also loses the min-subnormal sticky
        // part just beyond a halfway value; both naive expressions fail.
        assert_eq!(1. - (h + least), 1.);
        assert_eq!(TransmissiveBacking::remaining(h, least), 1.);
        assert_eq!(TransmissiveBacking::new(h, least).unwrap().absorption(), prev);
        let clear = Port::new(0., 0., 1.).unwrap();
        for (r, t, expected) in [
            (h, h, prev),
            (h, least, prev),
            (h, 0., 1.),
            (3. * h, 0., prev.next_down()),
            (3. * h, least, prev.next_down()),
            (h, h.next_down(), prev),
            (least, 0., 1.),
            (0.1, 0.2, 0.7),
            (almost_half, almost_half, 2_f64.powi(-53)),
            (0.25, 0.25_f64.next_down(), 0.5),
            (prev, h, h),
            (1., 0., 0.),
            (1. - 2_f64.powi(-53), 2_f64.powi(-53).next_down(), 2_f64.powi(-106)),
        ] {
            // Both operand orders, exact source bits, actual transparent
            // slab partition, retained declared R/T, unchanged sign gate.
            for (r, t) in [(r, t), (t, r)] {
                let b = TransmissiveBacking::new(r, t).unwrap();
                assert_eq!(b.reflectance().to_bits(), r.to_bits());
                assert_eq!(b.transmission().to_bits(), t.to_bits());
                assert_eq!(b.absorption().to_bits(), expected.to_bits());
                let f = trace_transmission(&[clear], b).unwrap();
                assert_eq!((f.reflected, f.backing_loss, f.rear_exit), (r, expected, t));
                assert_eq!(f.loss, [0.; 2]);
                assert!(f.residual <= EPS);
            }
        }
        assert_eq!(TransmissiveBacking::new(1., least), Err(Error::Passive));
        assert_eq!(TransmissiveBacking::new(least, 1.), Err(Error::Passive));
        let max = TransmissiveBacking::maximum_transmission(h).unwrap();
        assert_eq!((max.transmission(), max.absorption()), (prev, h));
        assert_eq!(TransmissiveBacking::new(h, 1.), Err(Error::Passive));
        eprintln!(
            "WET STRATA TERMINAL ROUNDED ABSORPTION EXECUTED both small shares, true midpoint and exact passive seam"
        );
    }

    #[test]
    fn wet_strata_transmission_split_identical_film_and_tiny_direct_losses() {
        for (k, s) in [(0., 0.), (0.3, 0.), (0., 1.2), (0.45, 1.2), (30., 20.)] {
            let coeff = mix::Coefficients::new([k; mix::N], [s; mix::N]).unwrap();
            for d in [0., 0.031, 1., 5.] {
                let full = mix::film(&coeff, d, &[0.; mix::N]).unwrap().bands[0];
                let half = mix::film(&coeff, d / 2., &[0.; mix::N]).unwrap().bands[0];
                for (r, t) in [(0., 1.), (0.25, 0.5), (0.7, 0.1), (1. - 1e-12, 0.), (1., 0.)] {
                    let b = TransmissiveBacking::new(r, t).unwrap();
                    let joined = trace_transmission(&[Port::from_band(full).unwrap()], b).unwrap();
                    let split =
                        trace_transmission(&[Port::from_band(half).unwrap(), Port::from_band(half).unwrap()], b)
                            .unwrap();
                    near(joined.reflected, split.reflected);
                    near(joined.rear_exit, split.rear_exit);
                    near(joined.backing_loss, split.backing_loss);
                    near(joined.loss.iter().sum(), split.loss.iter().sum());
                    assert!(joined.residual <= EPS && split.residual <= EPS);
                }
            }
        }
        let tiny = mix::Coefficients::new([1e-20; mix::N], [0.1; mix::N]).unwrap();
        let p = Port::from_band(mix::film(&tiny, 7., &[0.; mix::N]).unwrap().bands[0]).unwrap();
        let f = trace_transmission(&[p], TransmissiveBacking::new(0.25, 0.5).unwrap()).unwrap();
        assert!(f.loss[0] > 0. && f.loss[0] < 1e-18);
        assert!(f.rear_exit > 0. && f.residual <= EPS);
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
    fn wet_strata_near_unit_recursive_nonreturn_preserves_single_split_and_escape() {
        let k = 2_f64.powi(-55);
        let coeff = mix::Coefficients::new([k; mix::N], [0.; mix::N]).unwrap();
        let half = mix::film(&coeff, 1., &[0.; mix::N]).unwrap().bands[0];
        let joined = mix::film(&coeff, 2., &[0.; mix::N]).unwrap().bands[0];
        assert_eq!((half.transmittance, joined.transmittance), (1., 1.));
        assert_eq!(trace_symmetric(half, None, 1.).unwrap().reflected, 1.);
        // Independent two passes through total thickness 2 on the
        // perfect mirror. Neither half is changed or normalized.
        let expected_r = (-4. * k).exp();
        let expected_a = -(-4. * k).exp_m1();
        assert_eq!(expected_r, 1_f64.next_down());
        let full = trace_symmetric(joined, None, 1.).unwrap();
        let split = trace_symmetric(half, Some(half), 1.).unwrap();
        assert_eq!(full.reflected.to_bits(), expected_r.to_bits());
        assert_eq!(split.reflected.to_bits(), full.reflected.to_bits());
        assert_eq!(split.loss, [2_f64.powi(-54); 2]);
        assert_eq!(split.loss.iter().sum::<f64>(), expected_a);
        assert_eq!(full.loss[0], expected_a);
        assert_eq!((full.ground, split.ground), (0., 0.));
        assert!(split.residual <= EPS && full.residual <= EPS);
        // Exact same shared path when the terminal explicitly opens its
        // rear; no source stock or partition changes for opacity.
        let terminal = TransmissiveBacking::new(1., 0.).unwrap();
        let f = trace_transmission(&[Port::from_band(half).unwrap(); 2], terminal).unwrap();
        assert_eq!((f.reflected, f.loss, f.backing_loss, f.rear_exit), (split.reflected, split.loss, 0., 0.));

        let strong = mix::slab(0., 1e6, 64.).unwrap();
        let recurred = trace_symmetric(strong, Some(half), 1.).unwrap();
        // The lower return itself still rounds to one. Its direct loss
        // nevertheless changes the high-reflection upper denominator.
        // Independent pure scatter/absorb network, Decimal 130 digits:
        assert_eq!((recurred.reflected, recurred.loss[0], recurred.ground), (1., 0., 0.));
        assert!((recurred.loss[1] - 5.55111510340426e-17).abs() < 2e-31);
        assert!(recurred.loss[1] < 2_f64.powi(-54));

        let clear = Port::new(0., 0., 1.).unwrap();
        let scatter = Port::from_band(mix::slab(0., 0.1, 7.).unwrap()).unwrap();
        let mirror = Port::new(1., 1., 0.).unwrap();
        for rho in [0., f64::from_bits(1), 0.37, 0.75, 1_f64.next_down(), 1.] {
            let f = trace(&[clear, clear], rho).unwrap();
            assert_eq!((f.reflected, f.loss, f.ground), (rho, [0.; 2], 1. - rho));
        }
        for layers in [[scatter, scatter], [mirror, scatter]] {
            let f = trace(&layers, 1.).unwrap();
            assert_eq!((f.reflected, f.loss, f.ground), (1., [0.; 2], 0.));
        }
        // A real terminal with a positive reflected min-subnormal
        // must not be rounded to zero by its rounded nonreturn.
        let f = trace_transmission(&[clear, clear], TransmissiveBacking::new(f64::from_bits(1), 0.).unwrap()).unwrap();
        assert_eq!(f.reflected.to_bits(), 1);
        assert_eq!(f.rear_exit, 0.);
        assert!(trace_opaque(&[clear], 1., 0.25).is_err());
        eprintln!(
            "WET STRATA RECURSIVE DIRECT NONRETURN EXECUTED single/split exact mirror, escape and low-return controls"
        );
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
