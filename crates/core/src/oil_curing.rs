//! Depth-resolved, bounded oxidative curing *study* for a virtual oil film.
//!
//! This is a reduced reaction/transport model, not measured oil-paint chemistry,
//! a drying schedule, a solvent recipe, or a conservation prediction. "Hours",
//! thickness and oxygen inventories are model coordinates. No pigment identity,
//! color, real density, height, temperature measurement or material ownership
//! is inferred from an ordinary brush or from RGB.
//!
//! Sources (structural choices, NOT numeric parameter fits):
//! - Thomson, G. (1978), Oxygen Starvation in Paint and Other Films,
//!   National Gallery Technical Bulletin 2: reaction vs depth diffusion.
//!   https://www.nationalgallery.org.uk/media/15858/thomson1978.pdf
//! - DePolo et al. (2024), time-resolved ATR-FTIR of five drying oils,
//!   https://doi.org/10.1021/acs.macromol.4c01164 (PMC11394013):
//!   competing network/oxidation pathways and composition/temperature effects.
//! - Modugno et al. (2019), RH, oxidation and hydrolysis of model oil paint,
//!   https://doi.org/10.1038/s41598-019-41893-9 (PMC6445089):
//!   humidity matters but is not a universal numerical cure multiplier.
//! - Ranquet et al. (2023), wet rheology, impasto and curing,
//!   https://doi.org/10.1038/s41467-023-36859-5 (PMC10050151).
//!   Yield stress, viscosity and actual wrinkling depend on formulation,
//!   pigmentation, microstructure and many other omitted mechanisms.
//!
//! Eight equal-volume depth cells, impermeable backing, one exposed top.
//! Conserved binder-site surrogate: U -> P -> {N, X} (unreacted, oxidative
//! intermediate, network, retained non-network products). This is not
//! a literal molecular stoichiometry. Oxygen-equivalent uptake is separate
//! from the binder-site ledger. Volatile-medium tracer evaporation is also
//! separate; it can change workability without curing or consuming binder.
//! No pigment migration, hydrolysis, long-term oxidation, volume change,
//! emitted chemistry, fracture, shrinkage or toxicology is simulated.

pub const DEPTH_CELLS: usize = 8;
pub const TICKS_PER_MODEL_HOUR: u32 = 8;
pub const MAX_ADVANCE_TICKS: u32 = 4096;
pub const MAX_MODEL_TICKS: u64 = 2 * 365 * 24 * 8;
pub const MIN_DEPTH: f64 = 0.5;
pub const MAX_DEPTH: f64 = 8.0;
pub const MIN_TEMPERATURE_C: f64 = 5.0;
pub const MAX_TEMPERATURE_C: f64 = 40.0;
const DT: f64 = 1.0 / TICKS_PER_MODEL_HOUR as f64;
const OXYGEN_PER_ACTIVATED_SITE: f64 = 0.65;
const OXYGEN_SURFACE_EXCHANGE: f64 = 0.10;
const VOLATILE_SURFACE_EXCHANGE: f64 = 0.06;
const VOLATILE_DIFFUSION: f64 = 0.004;
const DIFFUSION_TEMPERATURE_SLOPE: f64 = 0.010;
const REACTION_TEMPERATURE_SLOPE: f64 = 0.035;
const MAGIC: &[u8; 8] = b"PCOILCR1";
pub const WIRE_LEN: usize = 80 + DEPTH_CELLS * 48;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Input,
    StepLimit,
    InvalidState,
    Wire,
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Input => "oil curing study input is outside its finite model range",
            Self::StepLimit => "oil curing study exceeds its bounded explicit time window",
            Self::InvalidState => "oil curing study state violates its material ledger",
            Self::Wire => "invalid or unsupported oil curing study snapshot",
        })
    }
}
impl std::error::Error for Error {}

/// Illustrative selectable oil families; not measurements of a particular oil
/// brand, pigment mixture or recipe. Even the relative speed is conditional.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum OilFamily {
    LinseedLike = 1,
    WalnutLike = 2,
    PoppyLike = 3,
    SafflowerLike = 4,
}
impl OilFamily {
    pub const ALL: [Self; 4] = [Self::LinseedLike, Self::WalnutLike, Self::PoppyLike, Self::SafflowerLike];
    pub fn label(self) -> &'static str {
        match self {
            Self::LinseedLike => "Linseed-like study",
            Self::WalnutLike => "Walnut-like study",
            Self::PoppyLike => "Poppy-like study",
            Self::SafflowerLike => "Safflower-like study",
        }
    }
    fn code(x: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|o| *o as u8 == x)
    }
    // Authored coefficients in virtual units. The cited spectroscopy study
    // does not establish a universal speed order for real paints.
    fn parameters(self) -> OilParameters {
        let (activation, network_rate, network_share, diffusion) = match self {
            Self::LinseedLike => (0.065, 0.100, 0.88, 0.0035),
            Self::WalnutLike => (0.050, 0.080, 0.82, 0.0038),
            Self::PoppyLike => (0.045, 0.072, 0.76, 0.0040),
            Self::SafflowerLike => (0.030, 0.062, 0.74, 0.0039),
        };
        OilParameters { activation, network_rate, network_share, diffusion }
    }
}

#[derive(Clone, Copy)]
struct OilParameters {
    activation: f64,
    network_rate: f64,
    network_share: f64,
    diffusion: f64,
}

/// Separate artistic medium behavior. The volatile tracer is an abstract
/// retained solvent-like inventory; its starting value is NOT a real mixing
/// proportion. Bodied/fast-setting modifiers are not actual alkyd, stand oil
/// manufacture, metallic driers or any chemical recipe.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(u8)]
pub enum Medium {
    Neat = 1,
    Bodied = 2,
    VolatileBearing = 3,
    FastSetting = 4,
}
impl Medium {
    pub const ALL: [Self; 4] = [Self::Neat, Self::Bodied, Self::VolatileBearing, Self::FastSetting];
    pub fn label(self) -> &'static str {
        match self {
            Self::Neat => "Neat study",
            Self::Bodied => "Bodied study",
            Self::VolatileBearing => "Volatile-bearing study",
            Self::FastSetting => "Fast-setting study",
        }
    }
    fn code(x: u8) -> Option<Self> {
        Self::ALL.into_iter().find(|o| *o as u8 == x)
    }
    fn parameters(self) -> MediumParameters {
        let (activation, network_rate, diffusion, volatile_start, resistance_floor, workability_floor) = match self {
            Self::Neat => (1.00, 1.00, 1.00, 0.00, 0.08, 1.00),
            Self::Bodied => (0.70, 0.80, 0.55, 0.00, 0.32, 0.85),
            Self::VolatileBearing => (0.95, 1.00, 1.25, 0.30, 0.03, 0.82),
            Self::FastSetting => (1.45, 1.50, 1.00, 0.00, 0.12, 0.96),
        };
        MediumParameters { activation, network_rate, diffusion, volatile_start, resistance_floor, workability_floor }
    }
}

#[derive(Clone, Copy)]
struct MediumParameters {
    activation: f64,
    network_rate: f64,
    diffusion: f64,
    volatile_start: f64,
    resistance_floor: f64,
    workability_floor: f64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Formulation {
    pub oil: OilFamily,
    pub medium: Medium,
}
impl Default for Formulation {
    fn default() -> Self {
        Self { oil: OilFamily::LinseedLike, medium: Medium::Neat }
    }
}

fn finite_between(x: f64, lo: f64, hi: f64) -> bool {
    x.is_finite() && x >= lo && x <= hi
}
fn unit(x: f64) -> bool {
    finite_between(x, 0.0, 1.0)
}
fn zero(x: f64) -> f64 {
    if x == 0.0 { 0.0 } else { x }
}
fn near(a: f64, b: f64) -> bool {
    a.is_finite() && b.is_finite() && (a - b).abs() <= 2.0e-10 * (1.0 + a.abs().max(b.abs()))
}

/// Explicit bounded environmental hypotheses, never sensed from the PC.
/// oxygen_activity 0..1 is a normalized dissolved-oxygen boundary activity,
/// not the atmosphere's literal oxygen percentage. The original `new`
/// constructor links all three modeled surface exchange factors (0..1).
/// `new_independent` permits separate virtual oxygen, volatile-loss and
/// reversible-conditioning exchange factors. These are hypotheses, not
/// measurements of airflow, vapor concentration, or a real barrier's
/// species-specific permeance; no bottom or edge leakage is modeled.
/// RH is a fraction, affects only a separate reversible conditioning proxy
/// here, not the irreversible oxidation rate. Temperatures affect modeled
/// rates through simple bounded illustrative factors, not an Arrhenius fit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Environment {
    temperature_c: f64,
    relative_humidity: f64,
    oxygen_activity: f64,
    exposure: f64,
    volatile_exchange: f64,
    conditioning_exchange: f64,
}
impl Environment {
    /// Original linked exchange: identical operations and coefficients.
    pub fn new(temperature_c: f64, relative_humidity: f64, oxygen_activity: f64, exposure: f64) -> Result<Self, Error> {
        Self::new_independent(temperature_c, relative_humidity, oxygen_activity, exposure, exposure, exposure)
    }

    /// Explicit independently authored boundary hypotheses for an advance.
    /// Zero closes only that *external* exchange, not the already dissolved
    /// oxygen, internal diffusion, precursor conversion, or the model clock.
    /// Volatile loss stays one-way to the original zero-tracer reservoir.
    pub fn new_independent(
        temperature_c: f64,
        relative_humidity: f64,
        oxygen_activity: f64,
        oxygen_exchange: f64,
        volatile_exchange: f64,
        conditioning_exchange: f64,
    ) -> Result<Self, Error> {
        if !finite_between(temperature_c, MIN_TEMPERATURE_C, MAX_TEMPERATURE_C)
            || !unit(relative_humidity)
            || !unit(oxygen_activity)
            || !unit(oxygen_exchange)
            || !unit(volatile_exchange)
            || !unit(conditioning_exchange)
        {
            return Err(Error::Input);
        }
        Ok(Self {
            temperature_c,
            relative_humidity: zero(relative_humidity),
            oxygen_activity: zero(oxygen_activity),
            exposure: zero(oxygen_exchange),
            volatile_exchange: zero(volatile_exchange),
            conditioning_exchange: zero(conditioning_exchange),
        })
    }
    pub fn temperature_c(self) -> f64 {
        self.temperature_c
    }
    pub fn relative_humidity(self) -> f64 {
        self.relative_humidity
    }
    pub fn oxygen_activity(self) -> f64 {
        self.oxygen_activity
    }
    /// The original exposure accessor; the oxygen boundary factor in either mode.
    pub fn exposure(self) -> f64 {
        self.exposure
    }
    pub fn oxygen_exchange(self) -> f64 {
        self.exposure
    }
    pub fn volatile_exchange(self) -> f64 {
        self.volatile_exchange
    }
    pub fn conditioning_exchange(self) -> f64 {
        self.conditioning_exchange
    }
    fn reaction_factor(self) -> f64 {
        1.0 + REACTION_TEMPERATURE_SLOPE * (self.temperature_c - 20.0)
    }
    fn diffusion_factor(self) -> f64 {
        1.0 + DIFFUSION_TEMPERATURE_SLOPE * (self.temperature_c - 20.0)
    }
}
impl Default for Environment {
    fn default() -> Self {
        Self {
            temperature_c: 20.0,
            relative_humidity: 0.5,
            oxygen_activity: 1.0,
            exposure: 1.0,
            volatile_exchange: 1.0,
            conditioning_exchange: 1.0,
        }
    }
}

/// Read-only normalized state of one depth cell. All four binder-site
/// fractions must sum to one; dissolved oxygen and the volatile tracer are
/// independent inventories per model volume, not additional binder.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cell {
    pub unreacted: f64,
    pub intermediate: f64,
    pub network: f64,
    pub non_network: f64,
    pub oxygen: f64,
    pub volatile: f64,
}
impl Cell {
    fn fresh(oxygen: f64, volatile: f64) -> Self {
        Self { unreacted: 1.0, intermediate: 0.0, network: 0.0, non_network: 0.0, oxygen, volatile }
    }
    fn valid(self, max_volatile: f64, network_share: f64) -> bool {
        unit(self.unreacted)
            && unit(self.intermediate)
            && unit(self.network)
            && unit(self.non_network)
            && unit(self.oxygen)
            && finite_between(self.volatile, 0.0, max_volatile)
            && near(self.unreacted + self.intermediate + self.network + self.non_network, 1.0)
            && near(self.network, network_share * (self.network + self.non_network))
    }
    /// An uncalibrated binder mobility proxy, decreasing across each admitted
    /// reaction. This does not permit a cured network to flow again.
    pub fn binder_mobility(self) -> f64 {
        (self.unreacted + 0.55 * self.intermediate + 0.20 * self.non_network).clamp(0.0, 1.0)
    }
    fn permeability(self) -> f64 {
        let open = 1.0 - self.network;
        // A gel/skin slows, but never absolutely blocks, inward oxygen.
        0.10 + 0.90 * open * open
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rheology {
    pub binder_mobility: f64,
    pub workability: f64,
    /// Artist-control proxy in 0..1, not Pascals or a real material law.
    pub yield_resistance: f64,
    /// Artist-control proxy in 0..1, independent of actual transport custody.
    pub leveling: f64,
    pub tack: f64,
    pub pickup_hint: f64,
}
fn rheology(c: Cell, m: MediumParameters, conditioning: f64) -> Rheology {
    let mobility = c.binder_mobility();
    let volatile = if m.volatile_start > 0.0 { c.volatile / m.volatile_start } else { 0.0 };
    let workability = mobility * (m.workability_floor + (1.0 - m.workability_floor) * volatile);
    let set = 1.0 - workability;
    // A small, separately reversible humidity-conditioning hypothesis.
    // This does not create solvent, erase network, or change chemical time.
    let humid = 1.0 - 0.12 * (conditioning - 0.5) * c.network;
    let resistance = ((m.resistance_floor + (1.0 - m.resistance_floor) * set * set) * humid).clamp(0.0, 1.0);
    let leveling = (workability * (1.0 - resistance)).clamp(0.0, 1.0);
    Rheology {
        binder_mobility: mobility,
        workability,
        yield_resistance: resistance,
        leveling,
        tack: (4.0 * workability * (1.0 - workability)).clamp(0.0, 1.0),
        pickup_hint: leveling,
    }
}

/// Digital working states only; not actual dry-to-touch or safe handling times.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WorkingStage {
    Open,
    Tacky,
    SurfaceSet,
    ThroughSet,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Inventory {
    /// All are per unit virtual column area, not physical grams or moles.
    pub binder_sites: f64,
    pub initial_oxygen: f64,
    pub oxygen_in: f64,
    pub oxygen_out: f64,
    pub oxygen_consumed: f64,
    pub oxygen_remaining: f64,
    pub initial_volatile: f64,
    pub volatile_emitted: f64,
    pub volatile_remaining: f64,
}
impl Inventory {
    pub fn oxygen_balance_error(self) -> f64 {
        self.initial_oxygen + self.oxygen_in - self.oxygen_out - self.oxygen_consumed - self.oxygen_remaining
    }
    pub fn volatile_balance_error(self) -> f64 {
        self.initial_volatile - self.volatile_emitted - self.volatile_remaining
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Summary {
    pub ticks: u64,
    pub stage: WorkingStage,
    pub surface: Rheology,
    pub deepest: Rheology,
    pub average_network: f64,
    pub deepest_network: f64,
    pub conditioning: f64,
    pub inventory: Inventory,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Advance {
    pub ticks: u32,
    pub oxygen_supplied: f64,
    pub oxygen_released: f64,
    pub oxygen_consumed: f64,
    pub volatile_emitted: f64,
    pub network_gain: f64,
}

/// All mutation goes through validated explicit time steps. Copying the
/// value is bounded; a rejected step leaves the caller's state unchanged.
/// A film represents ONE uniform formulation's one-dimensional column.
/// It is deliberately not a per-pixel GPU store or a mixed-paint mass owner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Film {
    formulation: Formulation,
    depth: f64,
    cells: [Cell; DEPTH_CELLS],
    ticks: u64,
    initial_oxygen_concentration: f64,
    conditioning: f64,
    oxygen_in: f64,
    oxygen_out: f64,
    oxygen_consumed: f64,
    volatile_emitted: f64,
}

impl Film {
    pub fn new(
        formulation: Formulation,
        depth: f64,
        initial_oxygen_concentration: f64,
        conditioning: f64,
    ) -> Result<Self, Error> {
        if !finite_between(depth, MIN_DEPTH, MAX_DEPTH) || !unit(initial_oxygen_concentration) || !unit(conditioning) {
            return Err(Error::Input);
        }
        let initial_oxygen_concentration = zero(initial_oxygen_concentration);
        let m = formulation.medium.parameters();
        Ok(Self {
            formulation,
            depth,
            cells: [Cell::fresh(initial_oxygen_concentration, m.volatile_start); DEPTH_CELLS],
            ticks: 0,
            initial_oxygen_concentration,
            conditioning: zero(conditioning),
            oxygen_in: 0.0,
            oxygen_out: 0.0,
            oxygen_consumed: 0.0,
            volatile_emitted: 0.0,
        })
    }
    pub fn formulation(&self) -> Formulation {
        self.formulation
    }
    pub fn depth(&self) -> f64 {
        self.depth
    }
    pub fn ticks(&self) -> u64 {
        self.ticks
    }
    pub fn model_hours(&self) -> f64 {
        self.ticks as f64 * DT
    }
    pub fn cells(&self) -> &[Cell; DEPTH_CELLS] {
        &self.cells
    }
    fn dz(&self) -> f64 {
        self.depth / DEPTH_CELLS as f64
    }
    pub fn inventory(&self) -> Inventory {
        let dz = self.dz();
        let m = self.formulation.medium.parameters();
        Inventory {
            binder_sites: dz
                * self.cells.iter().map(|c| c.unreacted + c.intermediate + c.network + c.non_network).sum::<f64>(),
            initial_oxygen: self.initial_oxygen_concentration * self.depth,
            oxygen_in: self.oxygen_in,
            oxygen_out: self.oxygen_out,
            oxygen_consumed: self.oxygen_consumed,
            oxygen_remaining: dz * self.cells.iter().map(|c| c.oxygen).sum::<f64>(),
            initial_volatile: m.volatile_start * self.depth,
            volatile_emitted: self.volatile_emitted,
            volatile_remaining: dz * self.cells.iter().map(|c| c.volatile).sum::<f64>(),
        }
    }
    pub fn rheology_at(&self, depth_cell: usize) -> Option<Rheology> {
        self.cells.get(depth_cell).map(|c| rheology(*c, self.formulation.medium.parameters(), self.conditioning))
    }
    pub fn summary(&self) -> Summary {
        let m = self.formulation.medium.parameters();
        let [top, .., bottom] = self.cells;
        let surface = rheology(top, m, self.conditioning);
        let deepest = rheology(bottom, m, self.conditioning);
        let closed =
            self.cells.iter().all(|c| rheology(*c, m, self.conditioning).workability <= 0.18 && c.network >= 0.45);
        let stage = if surface.workability > 0.72 {
            WorkingStage::Open
        } else if surface.workability > 0.18 {
            WorkingStage::Tacky
        } else if closed {
            WorkingStage::ThroughSet
        } else {
            WorkingStage::SurfaceSet
        };
        Summary {
            ticks: self.ticks,
            stage,
            surface,
            deepest,
            average_network: self.cells.iter().map(|c| c.network).sum::<f64>() / DEPTH_CELLS as f64,
            deepest_network: bottom.network,
            conditioning: self.conditioning,
            inventory: self.inventory(),
        }
    }

    pub fn advance(&mut self, environment: Environment, ticks: u32) -> Result<Advance, Error> {
        let end = self.ticks.checked_add(u64::from(ticks)).ok_or(Error::StepLimit)?;
        if ticks > MAX_ADVANCE_TICKS || end > MAX_MODEL_TICKS {
            return Err(Error::StepLimit);
        }
        if !self.valid() {
            return Err(Error::InvalidState);
        }
        let before = self.summary();
        let mut staged = *self;
        for _ in 0..ticks {
            staged.tick(environment);
        }
        if !staged.valid() {
            return Err(Error::InvalidState);
        }
        let after = staged.summary();
        let result = Advance {
            ticks,
            oxygen_supplied: after.inventory.oxygen_in - before.inventory.oxygen_in,
            oxygen_released: after.inventory.oxygen_out - before.inventory.oxygen_out,
            oxygen_consumed: after.inventory.oxygen_consumed - before.inventory.oxygen_consumed,
            volatile_emitted: after.inventory.volatile_emitted - before.inventory.volatile_emitted,
            network_gain: (after.average_network - before.average_network) * self.depth,
        };
        *self = staged;
        Ok(result)
    }

    fn tick(&mut self, env: Environment) {
        let h = self.dz();
        let oil = self.formulation.oil.parameters();
        let medium = self.formulation.medium.parameters();
        let tr = env.reaction_factor();
        let td = env.diffusion_factor();
        let old = self.cells;
        let [top, ..] = old;
        let oxygen_diffusion = old.map(|c| oil.diffusion * medium.diffusion * c.permeability() * td);
        let volatile_diffusion = old.map(|c| VOLATILE_DIFFUSION * medium.diffusion * c.permeability() * td);
        // Fick-like finite-volume flux, calculated only from the old cell
        // concentrations. Top boundary can supply OR release oxygen; the
        // substrate has no flux. Nonlocal sources are not invented.
        let (oxygen, oxygen_boundary) = diffuse(
            old.map(|c| c.oxygen),
            oxygen_diffusion,
            h,
            OXYGEN_SURFACE_EXCHANGE * env.exposure * (0.45 + 0.55 * top.permeability()) * td,
            env.oxygen_activity,
            1.0,
        );
        let (volatile, volatile_boundary) = diffuse(
            old.map(|c| c.volatile),
            volatile_diffusion,
            h,
            VOLATILE_SURFACE_EXCHANGE * env.volatile_exchange * tr,
            0.0,
            medium.volatile_start,
        );
        let oxygen_boundary = oxygen_boundary * h;
        if oxygen_boundary >= 0.0 {
            self.oxygen_in += oxygen_boundary;
        } else {
            self.oxygen_out -= oxygen_boundary;
        }
        self.volatile_emitted -= volatile_boundary * h;

        for ((c, o), v) in self.cells.iter_mut().zip(oxygen).zip(volatile) {
            // An induction-like initial factor; not a quantified free-radical
            // rate law. Rate is substrate and local-oxygen limited.
            let activated =
                (DT * oil.activation * medium.activation * tr * c.unreacted * o * (0.25 + 0.75 * (1.0 - c.unreacted)))
                    .min(c.unreacted)
                    .min(o / OXYGEN_PER_ACTIVATED_SITE);
            // Explicit old-intermediate conversion. Fresh P cannot become N
            // in the same substep. Network and retained side product compete.
            let converted = (DT * oil.network_rate * medium.network_rate * tr * c.intermediate).min(c.intermediate);
            let linked = converted * oil.network_share;
            c.unreacted -= activated;
            c.intermediate += activated - converted;
            c.network += linked;
            c.non_network += converted - linked;
            c.oxygen = (o - activated * OXYGEN_PER_ACTIVATED_SITE).clamp(0.0, 1.0);
            c.volatile = v;
            self.oxygen_consumed += activated * OXYGEN_PER_ACTIVATED_SITE * h;
        }
        // A reversible bounded environmental-conditioning hypothesis only.
        self.conditioning += DT * 0.05 * env.conditioning_exchange * (env.relative_humidity - self.conditioning);
        self.ticks += 1;
    }

    fn valid(&self) -> bool {
        let oil = self.formulation.oil.parameters();
        let medium = self.formulation.medium.parameters();
        if self.ticks > MAX_MODEL_TICKS
            || !finite_between(self.depth, MIN_DEPTH, MAX_DEPTH)
            || !unit(self.initial_oxygen_concentration)
            || !unit(self.conditioning)
            || !self.cells.iter().all(|c| c.valid(medium.volatile_start, oil.network_share))
        {
            return false;
        }
        // At most DT*0.10*1.20 model oxygen equivalents can cross the
        // external face in each step; bound the cumulative signed ledger.
        let max_exchange = self.ticks as f64 * 0.016 + 1.0e-10;
        if !finite_between(self.oxygen_in, 0.0, max_exchange)
            || !finite_between(self.oxygen_out, 0.0, max_exchange)
            || self.oxygen_in + self.oxygen_out > max_exchange
            || !finite_between(self.oxygen_consumed, 0.0, self.depth * OXYGEN_PER_ACTIVATED_SITE + 1.0e-9)
            || !finite_between(self.volatile_emitted, 0.0, self.depth * medium.volatile_start + 1.0e-9)
        {
            return false;
        }
        if self.ticks == 0
            && (self.oxygen_in != 0.0
                || self.oxygen_out != 0.0
                || self.oxygen_consumed != 0.0
                || self.volatile_emitted != 0.0
                || self
                    .cells
                    .iter()
                    .any(|c| *c != Cell::fresh(self.initial_oxygen_concentration, medium.volatile_start)))
        {
            return false;
        }
        let inv = self.inventory();
        let activated = self.cells.iter().map(|c| 1.0 - c.unreacted).sum::<f64>() * self.dz();
        near(inv.binder_sites, self.depth)
            && near(inv.oxygen_consumed, activated * OXYGEN_PER_ACTIVATED_SITE)
            && near(inv.initial_oxygen + inv.oxygen_in, inv.oxygen_out + inv.oxygen_consumed + inv.oxygen_remaining)
            && near(inv.initial_volatile, inv.volatile_emitted + inv.volatile_remaining)
    }

    /// Necessary oxygen-depth causality for a wire snapshot, independent of
    /// its unknown sequence of explicit climates. Let q_i=O_i+0.65(1-U_i):
    /// reaction only changes its partition, and each old-concentration
    /// cardinal face is the only exchange with the suffix below that face.
    /// A uniform column cannot transmit a disturbance from the top beyond
    /// one face per tick. For zero initial oxygen, nonnegative q gives
    /// a stronger cumulative arrival bound (see depth_arrival_limits).
    /// This refuses impossible ledgers, not every possible fabricated
    /// history; replay is deliberately not inferred from metadata.
    fn valid_oxygen_depth(&self) -> bool {
        let first_unreached = self.ticks.min(DEPTH_CELLS as u64) as usize;
        let Some(suffix) = self.cells.get(first_unreached..) else { return false };
        // Initial cells are identical. Until the top disturbance reaches
        // them, their synchronous local reactions have identical inputs.
        // Volatile is independent and not part of this oxygen test.
        let same = |a: &Cell, b: &Cell| {
            a.unreacted == b.unreacted
                && a.intermediate == b.intermediate
                && a.network == b.network
                && a.non_network == b.non_network
                && a.oxygen == b.oxygen
        };
        if suffix.windows(2).any(|w| match w {
            [a, b] => !same(a, b),
            _ => true,
        }) {
            return false;
        }
        let empty = self.initial_oxygen_concentration == 0.0;
        if empty
            && suffix.iter().any(|c| {
                c.oxygen != 0.0
                    || c.unreacted != 1.0
                    || c.intermediate != 0.0
                    || c.network != 0.0
                    || c.non_network != 0.0
            })
        {
            return false;
        }

        // Permeability and exposure are each <=1. Use the largest allowed
        // temperature factor, original oil/medium diffusion, and actual
        // depth. Bounds are necessary, not an estimate of the actual flux.
        let h = self.dz();
        let factor = 1.0 + DIFFUSION_TEMPERATURE_SLOPE * (MAX_TEMPERATURE_C - 20.0);
        let face =
            DT * self.formulation.oil.parameters().diffusion * self.formulation.medium.parameters().diffusion * factor
                / (h * h);
        let surface = DT * OXYGEN_SURFACE_EXCHANGE * factor / h;
        let arrival = empty.then(|| depth_arrival_limits(self.ticks, face, surface));
        let slack = causal_depth_slack(self.ticks);
        let mut sum = 0.0;
        for (j, c) in self.cells.iter().enumerate().rev() {
            sum += c.oxygen + OXYGEN_PER_ACTIVATED_SITE * (1.0 - c.unreacted);
            if j > 0 {
                // The interface just above cell j could not transmit a
                // nonzero original gradient during its first j ticks.
                // Afterwards each absolute net flux <= face (concentrations
                // are in [0,1]); local reaction cannot create oxygen.
                let initial = (DEPTH_CELLS - j) as f64 * self.initial_oxygen_concentration;
                let largest = self.ticks.saturating_sub(j as u64) as f64 * face;
                if (sum - initial).abs() > largest + slack {
                    return false;
                }
            }
            if arrival.as_ref().is_some_and(|limit| limit.get(j).is_none_or(|&value| sum > value + slack)) {
                return false;
            }
        }
        true
    }

    /// The tracer has no local creation, reaction or replenishment. Its
    /// depletion D_i=initial_volatile−V_i is nonnegative and transported
    /// by the same old-state faces, with an external source of depletion
    /// only at the top. These necessary ceilings are separate from oxygen
    /// or humidity and do not reconstruct actual solvent exposure.
    fn valid_volatile_depth(&self) -> bool {
        let medium = self.formulation.medium.parameters();
        let start = medium.volatile_start;
        if start == 0.0 {
            return self.volatile_emitted == 0.0;
        }

        let first_unreached = self.ticks.min(DEPTH_CELLS as u64) as usize;
        if self.cells.get(first_unreached..).is_none_or(|suffix| suffix.iter().any(|c| c.volatile != start)) {
            return false;
        }
        let h = self.dz();
        let max_dt = 1.0 + DIFFUSION_TEMPERATURE_SLOPE * (MAX_TEMPERATURE_C - 20.0);
        let max_tr = 1.0 + REACTION_TEMPERATURE_SLOPE * (MAX_TEMPERATURE_C - 20.0);
        let face = DT * VOLATILE_DIFFUSION * medium.diffusion * max_dt / (h * h);
        let surface = DT * VOLATILE_SURFACE_EXCHANGE * max_tr * start / h;
        let arrival = depth_arrival_limits(self.ticks, face, surface);
        let slack = causal_depth_slack(self.ticks);
        // The wire ledger uses depth-weighted quantities, not the local
        // normalized concentrations in the suffix bound.
        let most_emitted = DT * VOLATILE_SURFACE_EXCHANGE * max_tr * start * self.ticks as f64;
        if self.volatile_emitted > most_emitted + slack * h {
            return false;
        }
        let mut deficit = 0.0;
        for (j, c) in self.cells.iter().enumerate().rev() {
            deficit += start - c.volatile;
            if j > 0 {
                // At most the face coefficient times the initial tracer
                // concentration can leave a suffix through its only face;
                // its first j ticks could not have any such gradient.
                let most_face = self.ticks.saturating_sub(j as u64) as f64 * face * start;
                if deficit > most_face + slack {
                    return false;
                }
            }
            if arrival.get(j).is_none_or(|&value| deficit > value + slack) {
                return false;
            }
        }
        true
    }

    /// Canonical, exact finite snapshot for the independent study kernel.
    /// Host must additionally bind the snapshot to its actual retained
    /// material owner/revision and outer transaction. This is not an
    /// authentication or proof of a painting's chemistry/history.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(WIRE_LEN);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&[self.formulation.oil as u8, self.formulation.medium as u8, 0, 0, 0, 0, 0, 0]);
        out.extend_from_slice(&self.ticks.to_le_bytes());
        for value in [
            self.depth,
            self.initial_oxygen_concentration,
            self.conditioning,
            self.oxygen_in,
            self.oxygen_out,
            self.oxygen_consumed,
            self.volatile_emitted,
        ] {
            out.extend_from_slice(&zero(value).to_le_bytes());
        }
        for c in self.cells {
            for value in [c.unreacted, c.intermediate, c.network, c.non_network, c.oxygen, c.volatile] {
                out.extend_from_slice(&zero(value).to_le_bytes());
            }
        }
        out
    }
    pub fn decode(bytes: &[u8]) -> Result<Self, Error> {
        if bytes.len() != WIRE_LEN {
            return Err(Error::Wire);
        }
        let mut at = bytes;
        if take::<8>(&mut at) != Some(*MAGIC) {
            return Err(Error::Wire);
        }
        let [oil, medium, a, b, c, d, e, f] = take::<8>(&mut at).ok_or(Error::Wire)?;
        if [a, b, c, d, e, f] != [0; 6] {
            return Err(Error::Wire);
        }
        let formulation = Formulation {
            oil: OilFamily::code(oil).ok_or(Error::Wire)?,
            medium: Medium::code(medium).ok_or(Error::Wire)?,
        };
        let ticks = u64::from_le_bytes(take::<8>(&mut at).ok_or(Error::Wire)?);
        let depth = read_f64(&mut at)?;
        let initial_oxygen_concentration = read_f64(&mut at)?;
        let conditioning = read_f64(&mut at)?;
        let oxygen_in = read_f64(&mut at)?;
        let oxygen_out = read_f64(&mut at)?;
        let oxygen_consumed = read_f64(&mut at)?;
        let volatile_emitted = read_f64(&mut at)?;
        let mut cells = [Cell::fresh(0.0, 0.0); DEPTH_CELLS];
        for c in &mut cells {
            *c = Cell {
                unreacted: read_f64(&mut at)?,
                intermediate: read_f64(&mut at)?,
                network: read_f64(&mut at)?,
                non_network: read_f64(&mut at)?,
                oxygen: read_f64(&mut at)?,
                volatile: read_f64(&mut at)?,
            };
        }
        let f = Self {
            formulation,
            depth,
            cells,
            ticks,
            initial_oxygen_concentration,
            conditioning,
            oxygen_in,
            oxygen_out,
            oxygen_consumed,
            volatile_emitted,
        };
        // The runtime finite-volume solver remains byte-for-byte the
        // same. Check necessary causal depth budgets at wire admission,
        // not inside each repeated chemistry/age model substep.
        if !at.is_empty() || !f.valid() || !f.valid_oxygen_depth() || !f.valid_volatile_depth() || f.encode() != bytes {
            return Err(Error::Wire);
        }
        Ok(f)
    }
}

/// Upper envelope for nonnegative initially absent or depleted quantities
/// with the only external input at depth zero. For suffix S_j the actual
/// single cardinal face gives S_j(t+1)-S_j(t)<=face*S_{j-1}(t), while
/// S_0(t)<=surface*t. Repeated summation yields
/// S_j(t)<=surface*face^j*C(t,j+1). Evaluate only eight terms (no replay,
/// power/factorial overflow, or work proportional to the archived clock).
fn depth_arrival_limits(ticks: u64, face: f64, surface: f64) -> [f64; DEPTH_CELLS] {
    let mut bound = surface * ticks as f64;
    std::array::from_fn(|j| {
        if j > 0 {
            bound *= face * ticks.saturating_sub(j as u64) as f64 / (j + 1) as f64;
        }
        bound
    })
}
/// Deliberately generous accumulated floating-point tolerance in eight
/// normalized concentrations, not an additional oxygen/solvent source.
fn causal_depth_slack(ticks: u64) -> f64 {
    2.0e-10 * (1.0 + DEPTH_CELLS as f64) + ticks as f64 * 2.0e-13
}

/// Simultaneous conservative interface flux: old concentration differences
/// determine every transfer. Min adjacent permeability is a deliberately
/// conservative interface law. For admitted input ranges, interior face
/// DT*D/dz^2 <= 0.192; both together <= 0.384. The top oxygen boundary
/// DT*h_exchange/dz <= 0.24, and the volatile boundary <= 0.204. Hence each
/// updated concentration is a convex combination: no negative donor,
/// overshoot or artificial transfer through the bottom. Clamps protect
/// round-off only; independently audited budgets detect lost material.
fn diffuse(
    old: [f64; DEPTH_CELLS],
    diffusion: [f64; DEPTH_CELLS],
    depth_cell: f64,
    exchange: f64,
    ambient: f64,
    max: f64,
) -> ([f64; DEPTH_CELLS], f64) {
    let mut flux = [0.0; DEPTH_CELLS - 1];
    let ratio = DT / (depth_cell * depth_cell);
    for (f, (o, d)) in flux.iter_mut().zip(old.windows(2).zip(diffusion.windows(2))) {
        if let ([left, right], [dl, dr]) = (o, d) {
            *f = ratio * dl.min(*dr) * (left - right);
        }
    }
    let [top, ..] = old;
    let boundary = DT * exchange / depth_cell * (ambient - top);
    let next = std::array::from_fn(|i| {
        let entering = if i == 0 { boundary } else { flux.get(i - 1).copied().unwrap_or_default() };
        let leaving = flux.get(i).copied().unwrap_or_default();
        (old.get(i).copied().unwrap_or_default() + entering - leaving).clamp(0.0, max)
    });
    (next, boundary)
}

fn take<const N: usize>(at: &mut &[u8]) -> Option<[u8; N]> {
    let (head, rest) = at.split_first_chunk::<N>()?;
    *at = rest;
    Some(*head)
}
fn read_f64(at: &mut &[u8]) -> Result<f64, Error> {
    let x = f64::from_le_bytes(take::<8>(at).ok_or(Error::Wire)?);
    if x.is_finite() { Ok(x) } else { Err(Error::Wire) }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fresh(depth: f64, oil: OilFamily, medium: Medium, oxygen: f64) -> Film {
        Film::new(Formulation { oil, medium }, depth, oxygen, 0.5).unwrap()
    }
    fn standard(depth: f64) -> Film {
        fresh(depth, OilFamily::LinseedLike, Medium::Neat, 0.0)
    }
    fn env(t: f64, rh: f64, o: f64, e: f64) -> Environment {
        Environment::new(t, rh, o, e).unwrap()
    }
    fn run(f: &mut Film, e: Environment, hours: u32) {
        let mut left = hours * TICKS_PER_MODEL_HOUR;
        while left > 0 {
            let n = left.min(MAX_ADVANCE_TICKS);
            f.advance(e, n).unwrap();
            left -= n;
        }
    }
    fn conserved(f: &Film) {
        assert!(f.valid());
        let i = f.inventory();
        assert!((i.binder_sites - f.depth()).abs() < 1.0e-9);
        assert!(i.oxygen_balance_error().abs() < 1.0e-9, "{i:?}");
        assert!(i.volatile_balance_error().abs() < 1.0e-9, "{i:?}");
        assert!(i.oxygen_consumed >= 0.0 && i.volatile_emitted >= 0.0);
    }

    #[test]
    fn canonical_oxygen_depth_rejects_balanced_teleport_before_or_after_first_arrival() {
        // All three impossible snapshots pass the ordinary finite global
        // ledger and canonical encoding. They refuse specifically at the
        // new necessary depth-causality admission.
        let mut early = standard(1.);
        early.ticks = 1;
        early.cells[7].oxygen = 0.008;
        early.oxygen_in = 0.001;
        assert!(early.valid(), "original global ledger is satisfied");
        assert!(!early.valid_oxygen_depth());
        assert_eq!(Film::decode(&early.encode()), Err(Error::Wire));

        // An oxygen-free deep cell also cannot consume oxygen/react long
        // before the sole exposed boundary has had time to reach it.
        let mut reacted = standard(1.);
        reacted.ticks = 1;
        reacted.cells[7].unreacted = 0.99;
        reacted.cells[7].intermediate = 0.01;
        let consumed = (1.0 - reacted.cells[7].unreacted) * OXYGEN_PER_ACTIVATED_SITE * reacted.dz();
        reacted.oxygen_in = consumed;
        reacted.oxygen_consumed = consumed;
        assert!(reacted.valid());
        assert!(!reacted.valid_oxygen_depth());
        assert_eq!(Film::decode(&reacted.encode()), Err(Error::Wire));

        // At eight ticks the bottom is no longer outside the finite
        // frontier. Its fake 0.001 concentration is below even one maximum
        // face flux (0.0336), but well above the entire physically
        // reachable zero-initial suffix-arrival envelope (~5.8e-12).
        let mut late = standard(1.);
        late.ticks = 8;
        late.cells[7].oxygen = 0.001;
        late.oxygen_in = 0.000125;
        let limit = depth_arrival_limits(8, 0.0336, 0.12)[7];
        assert!((limit - 5.8017122855965124e-12).abs() < 1e-24);
        assert!(late.cells[7].oxygen < 0.0336 && late.cells[7].oxygen > limit + causal_depth_slack(8));
        assert!(late.valid());
        assert!(!late.valid_oxygen_depth());
        assert_eq!(Film::decode(&late.encode()), Err(Error::Wire));

        // Uniform pre-existing dissolved oxygen can be consumed locally;
        // do not use the zero-initial arrival bound on it. Its deep suffix
        // ledger still cannot be shifted by more than the actual interface
        // could have passed after that interface first sees a disturbance.
        let mut shifted = fresh(1., OilFamily::LinseedLike, Medium::Neat, 0.5);
        shifted.ticks = 8;
        shifted.cells[6].oxygen = 0.3;
        shifted.cells[7].oxygen = 0.7;
        assert!(shifted.valid(), "equal and opposite depth shifts conserve the global total");
        assert!(!shifted.valid_oxygen_depth());
        assert_eq!(Film::decode(&shifted.encode()), Err(Error::Wire));
    }

    #[test]
    fn actual_oxygen_frontier_and_independent_depth_climates_keep_exact_canonical_replay() {
        let mut real = standard(1.);
        let hot = env(40., 0.5, 1., 1.);
        real.advance(hot, 1).unwrap();
        assert!(real.cells()[0].oxygen > 0.0);
        assert!(real.cells()[1..].iter().all(|c| *c == Cell::fresh(0.0, 0.0)));
        assert_eq!(Film::decode(&real.encode()).unwrap(), real);
        real.advance(hot, 7).unwrap();
        let bottom = real.cells()[7];
        let arrived = bottom.oxygen + OXYGEN_PER_ACTIVATED_SITE * (1.0 - bottom.unreacted);
        assert!(arrived > 0.0 && arrived < depth_arrival_limits(8, 0.0336, 0.12)[7]);
        assert_eq!(Film::decode(&real.encode()).unwrap(), real);

        // Real mixed explicit climates, initial zero and nonzero, fastest
        // and slowest depth geometries and every oil/medium. Positive
        // oxygen entry and release or a closed boundary all remain legal.
        for oil in OilFamily::ALL {
            for medium in Medium::ALL {
                for depth in [MIN_DEPTH, MAX_DEPTH] {
                    for initial in [0., 0.4] {
                        let mut whole = fresh(depth, oil, medium, initial);
                        let mut replay = whole;
                        for (ticks, climate) in [
                            (1, env(40., 0.05, 1., 1.)),
                            (1, env(20., 0.3, 0., 1.)),
                            (2, Environment::new_independent(5., 0.95, 1., 0., 0.6, 0.4).unwrap()),
                            (3, Environment::new_independent(31., 0.3, 0.4, 0.8, 0., 1.).unwrap()),
                            (1, env(40., 0.7, 1., 1.)),
                            (17, env(5., 0.5, 0., 1.)),
                            (127, env(25., 0.4, 0.3, 0.6)),
                        ] {
                            whole.advance(climate, ticks).unwrap();
                            replay.advance(climate, ticks).unwrap();
                            assert!(whole.valid_oxygen_depth());
                            let wire = replay.encode();
                            replay = Film::decode(&wire).unwrap();
                            assert_eq!(whole.encode(), replay.encode());
                            conserved(&whole);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn canonical_volatile_depth_refuses_balanced_unreachable_emission_and_depletion() {
        let base = fresh(1., OilFamily::LinseedLike, Medium::VolatileBearing, 0.);
        // Round37 direct negative: balance alone once admitted an entire
        // released tracer reservoir in one tick.
        let mut gone = base;
        gone.ticks = 1;
        for cell in &mut gone.cells {
            cell.volatile = 0.0;
        }
        gone.volatile_emitted = 0.3;
        assert!(gone.valid() && gone.valid_oxygen_depth());
        assert!(!gone.valid_volatile_depth());
        assert_eq!(Film::decode(&gone.encode()), Err(Error::Wire));

        // All unreached depths remain correct, but the forged top
        // emission 0.005 exceeds the maximum 0.003825 per model tick.
        let mut surface = base;
        surface.ticks = 1;
        surface.cells[0].volatile = 0.26;
        surface.volatile_emitted = 0.005;
        assert!(surface.valid() && surface.valid_oxygen_depth());
        assert!(!surface.valid_volatile_depth());
        assert_eq!(Film::decode(&surface.encode()), Err(Error::Wire));

        // This forged 8-tick deep deficit is smaller than both gross
        // emission capacity and the last face's maximum individual flux,
        // and is outside the untouched frontier. The cumulative causal
        // depletion transfer (~1.8e-11) still cannot admit 0.001.
        let mut late = base;
        late.ticks = 8;
        late.cells[7].volatile = 0.299;
        late.volatile_emitted = 0.000125;
        let bound = depth_arrival_limits(8, 0.048, 0.0306)[7];
        assert!(bound > 1.0e-11 && bound < 2.0e-11);
        assert!((0.3 - late.cells[7].volatile) > bound + causal_depth_slack(8));
        assert!((0.3 - late.cells[7].volatile) < 0.048 * 0.3);
        assert!(late.valid() && late.valid_oxygen_depth());
        assert!(!late.valid_volatile_depth());
        assert_eq!(Film::decode(&late.encode()), Err(Error::Wire));
    }

    #[test]
    fn actual_volatile_causal_limits_keep_emission_controls_and_exact_partition_replay() {
        let base = fresh(1., OilFamily::LinseedLike, Medium::VolatileBearing, 0.);
        let mut ordinary = base;
        let mut hot = base;
        let mut blocked = base;
        let climate = |t, loss| Environment::new_independent(t, 0.5, 0., 0., loss, 0.).unwrap();
        ordinary.advance(climate(20., 1.), 1).unwrap();
        hot.advance(climate(40., 1.), 1).unwrap();
        blocked.advance(climate(40., 0.), 1).unwrap();
        assert!((ordinary.inventory().volatile_emitted - 0.00225).abs() < 1e-15);
        assert!((hot.inventory().volatile_emitted - 0.003825).abs() < 1e-15);
        assert_eq!(blocked.inventory().volatile_emitted, 0.0);
        assert!(hot.cells()[1..].iter().all(|c| c.volatile == 0.3));
        hot.advance(climate(40., 1.), 7).unwrap();
        let arrived = 0.3 - hot.cells()[7].volatile;
        assert!(arrived > 0.0 && arrived < depth_arrival_limits(8, 0.048, 0.0306)[7] + 1e-13);
        for f in [ordinary, hot, blocked] {
            assert!(f.valid_volatile_depth());
            assert_eq!(Film::decode(&f.encode()).unwrap(), f);
        }

        for oil in OilFamily::ALL {
            for depth in [MIN_DEPTH, MAX_DEPTH] {
                for initial in [0., 0.4] {
                    let mut whole = fresh(depth, oil, Medium::VolatileBearing, initial);
                    let mut replay = whole;
                    for (ticks, e) in [
                        (1, Environment::new_independent(40., 0.5, 1., 0.9, 1., 0.).unwrap()),
                        (1, Environment::new_independent(5., 0.95, 0., 1., 0., 1.).unwrap()),
                        (2, Environment::new_independent(27., 0.6, 1., 0., 0.2, 0.).unwrap()),
                        (4, Environment::new_independent(40., 0.1, 1., 1., 1., 1.).unwrap()),
                        (127, Environment::new_independent(12., 0.7, 0., 0.5, 0.6, 0.4).unwrap()),
                    ] {
                        whole.advance(e, ticks).unwrap();
                        replay.advance(e, ticks).unwrap();
                        assert!(whole.valid_volatile_depth());
                        replay = Film::decode(&replay.encode()).unwrap();
                        assert_eq!(replay.encode(), whole.encode());
                        conserved(&whole);
                    }
                }
            }
        }
    }

    #[test]
    fn finite_input_and_bounded_atomic_advance() {
        for bad in [f64::NAN, f64::INFINITY, -0.001, 1.001] {
            assert_eq!(Environment::new(20.0, bad, 1.0, 1.0), Err(Error::Input));
            assert_eq!(Environment::new(20.0, 0.5, bad, 1.0), Err(Error::Input));
            assert_eq!(Environment::new(20.0, 0.5, 1.0, bad), Err(Error::Input));
            assert_eq!(Film::new(Formulation::default(), 1.0, bad, 0.5), Err(Error::Input));
        }
        for bad in [f64::NAN, f64::INFINITY, 4.9, 40.1] {
            assert_eq!(Environment::new(bad, 0.5, 1.0, 1.0), Err(Error::Input));
        }
        for bad in [f64::NAN, 0.0, 0.499, 8.001, f64::INFINITY] {
            assert_eq!(Film::new(Formulation::default(), bad, 0.0, 0.5), Err(Error::Input));
        }
        let mut f = standard(1.0);
        let old = f;
        assert_eq!(f.advance(Environment::default(), MAX_ADVANCE_TICKS + 1), Err(Error::StepLimit));
        assert_eq!(old, f);
        let step = f.advance(Environment::default(), 0).unwrap();
        assert_eq!(step.network_gain, 0.0);
        assert_eq!(f, old);
    }

    #[test]
    fn oxygen_requires_actual_supply_and_sealed_trapped_inventory_is_finite() {
        let mut dry = standard(0.5);
        run(&mut dry, env(20.0, 0.5, 0.0, 1.0), 72);
        assert_eq!(dry.summary().average_network, 0.0);
        assert_eq!(dry.inventory().oxygen_in, 0.0);
        assert_eq!(dry.inventory().oxygen_consumed, 0.0);

        let mut sealed = fresh(1.0, OilFamily::LinseedLike, Medium::Neat, 0.12);
        run(&mut sealed, env(20.0, 0.5, 1.0, 0.0), 168);
        let ledger = sealed.inventory();
        assert_eq!(ledger.oxygen_in, 0.0);
        assert_eq!(ledger.oxygen_out, 0.0);
        assert!(ledger.oxygen_consumed > 0.0 && ledger.oxygen_consumed <= ledger.initial_oxygen + 1.0e-10);
        assert!(sealed.summary().average_network > 0.0);
        assert!(sealed.summary().average_network < 0.2, "trapped oxygen cannot cure all binder");
        conserved(&sealed);

        let mut reexposed = dry;
        run(&mut reexposed, Environment::default(), 72);
        assert!(reexposed.summary().average_network > 0.35);
        assert!(reexposed.inventory().oxygen_in > 0.0);
        conserved(&reexposed);
    }

    #[test]
    fn real_depth_transport_and_skin_distinguish_surface_from_deep() {
        let mut thin = standard(0.5);
        let mut thick = standard(4.0);
        run(&mut thin, Environment::default(), 72);
        run(&mut thick, Environment::default(), 72);
        let t = thin.summary();
        let h = thick.summary();
        assert_eq!(h.stage, WorkingStage::SurfaceSet);
        assert!(h.surface.workability < 0.18 && h.deepest.workability > 0.95);
        assert!(t.deepest_network > h.deepest_network + 0.25);
        assert!(t.average_network > h.average_network + 0.30);
        assert!(thick.cells()[0].oxygen > thick.cells()[DEPTH_CELLS - 1].oxygen + 0.8);
        assert!(thick.cells()[0].permeability() < 0.25);
        assert!(thick.cells()[DEPTH_CELLS - 1].permeability() > 0.99);
        run(&mut thin, Environment::default(), 720);
        assert_eq!(thin.summary().stage, WorkingStage::ThroughSet);
        conserved(&thin);
        conserved(&thick);
    }

    #[test]
    fn precursor_lags_uptake_and_network_does_not_reverse_when_covered() {
        let mut f = standard(0.5);
        let first = f.advance(Environment::default(), 1).unwrap();
        assert!(first.oxygen_consumed > 0.0);
        assert_eq!(first.network_gain, 0.0);
        assert!(f.cells()[0].intermediate > 0.0);
        run(&mut f, Environment::default(), 48);
        let prior = f;
        run(&mut f, env(20.0, 0.5, 0.0, 0.0), 12);
        assert!(f.summary().average_network >= prior.summary().average_network);
        for (a, b) in prior.cells().iter().zip(f.cells()) {
            assert!(b.network >= a.network && b.unreacted <= a.unreacted);
            assert!(b.binder_mobility() <= a.binder_mobility() + 1.0e-12);
        }
        conserved(&f);
    }

    #[test]
    fn actual_model_oils_medium_temperature_and_humidity_discriminate_mechanisms() {
        let mut a = standard(0.5);
        let mut b = fresh(0.5, OilFamily::SafflowerLike, Medium::Neat, 0.0);
        run(&mut a, env(20.0, 0.5, 1.0, 1.0), 72);
        run(&mut b, env(20.0, 0.5, 1.0, 1.0), 72);
        assert!(a.summary().average_network > b.summary().average_network + 0.20);
        let mut cool = standard(0.5);
        let mut warm = cool;
        run(&mut cool, env(5.0, 0.5, 1.0, 1.0), 72);
        run(&mut warm, env(40.0, 0.5, 1.0, 1.0), 72);
        assert!(warm.summary().average_network > cool.summary().average_network + 0.20);
        let mut humid = standard(0.5);
        let mut arid = humid;
        run(&mut humid, env(20.0, 0.95, 1.0, 1.0), 48);
        run(&mut arid, env(20.0, 0.05, 1.0, 1.0), 48);
        // No unsupported universally monotonic RH chemistry claim.
        assert_eq!(humid.cells(), arid.cells());
        assert_eq!(humid.inventory(), arid.inventory());
        assert!(humid.summary().conditioning > arid.summary().conditioning + 0.5);
        assert!(humid.summary().surface.yield_resistance < arid.summary().surface.yield_resistance);

        let mut neat = standard(1.0);
        let mut bodied = fresh(1.0, OilFamily::LinseedLike, Medium::Bodied, 0.0);
        let mut fast = fresh(1.0, OilFamily::LinseedLike, Medium::FastSetting, 0.0);
        assert!(bodied.summary().surface.yield_resistance > neat.summary().surface.yield_resistance);
        run(&mut neat, Environment::default(), 72);
        run(&mut bodied, Environment::default(), 72);
        run(&mut fast, Environment::default(), 72);
        assert!(fast.summary().surface.workability < neat.summary().surface.workability);
        assert!(bodied.summary().average_network < neat.summary().average_network);
        for f in [&a, &b, &cool, &warm, &humid, &arid, &neat, &bodied, &fast] {
            conserved(f);
        }
    }

    #[test]
    fn volatile_loss_is_not_chemical_curing_and_respects_exposure() {
        let mut open = fresh(0.5, OilFamily::LinseedLike, Medium::VolatileBearing, 0.0);
        let mut covered = open;
        let initially = open.summary();
        run(&mut open, env(20.0, 0.5, 0.0, 1.0), 72);
        run(&mut covered, env(20.0, 0.5, 0.0, 0.0), 72);
        assert_eq!(open.summary().average_network, 0.0);
        assert_eq!(open.inventory().oxygen_consumed, 0.0);
        assert!(open.inventory().volatile_emitted > 0.05);
        assert_eq!(covered.inventory().volatile_emitted, 0.0);
        assert_eq!(covered.inventory().volatile_remaining, covered.inventory().initial_volatile);
        assert!(open.summary().surface.workability < initially.surface.workability);
        assert_eq!(open.summary().surface.binder_mobility, 1.0);
        conserved(&open);
        conserved(&covered);
    }

    #[test]
    fn independently_bounded_exchange_keeps_linked_default_and_validates_every_factor() {
        assert_eq!(Environment::default(), Environment::new(20., 0.5, 1., 1.).unwrap());
        for factor in [0.0, -0.0, 0.375, 1.0] {
            let linked = env(27.0, 0.8, 0.75, factor);
            let independent = Environment::new_independent(27.0, 0.8, 0.75, factor, factor, factor).unwrap();
            assert_eq!(linked, independent);
            assert_eq!(independent.exposure(), independent.oxygen_exchange());
            assert_eq!(independent.volatile_exchange(), factor);
            assert_eq!(independent.conditioning_exchange(), factor);
            let mut a = fresh(0.5, OilFamily::WalnutLike, Medium::VolatileBearing, 0.12);
            let mut b = a;
            a.advance(linked, 257).unwrap();
            b.advance(independent, 257).unwrap();
            assert_eq!(a.encode(), b.encode());
        }
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -0.001, 1.001] {
            for [o, v, h] in [[bad, 0., 1.], [0., bad, 1.], [0., 1., bad]] {
                assert_eq!(Environment::new_independent(20., 0.5, 1., o, v, h), Err(Error::Input));
            }
        }
    }

    #[test]
    fn independent_boundary_exchange_isolates_external_processes_without_stopping_internal_reaction() {
        let start = fresh(0.5, OilFamily::LinseedLike, Medium::VolatileBearing, 0.0);
        let mut evaporation = start;
        let mut oxidation = start;
        let mut conditioning = start;
        let mut covered = start;
        let climate = |o, v, h| Environment::new_independent(20., 0.95, 1., o, v, h).unwrap();
        let r = evaporation.advance(climate(0., 1., 0.), 576).unwrap();
        assert!(r.volatile_emitted > 0.0);
        assert_eq!((r.oxygen_supplied, r.oxygen_released, r.oxygen_consumed, r.network_gain), (0., 0., 0., 0.));
        assert_eq!(evaporation.summary().conditioning, 0.5);
        assert!(evaporation.summary().surface.workability < start.summary().surface.workability);
        let r = oxidation.advance(climate(1., 0., 0.), 576).unwrap();
        assert!(r.oxygen_supplied > 0.0 && r.oxygen_consumed > 0.0 && r.network_gain > 0.0);
        assert_eq!(r.volatile_emitted, 0.0);
        assert_eq!(oxidation.inventory().volatile_remaining, start.inventory().volatile_remaining);
        assert_eq!(oxidation.summary().conditioning, 0.5);
        let r = conditioning.advance(climate(0., 0., 1.), 576).unwrap();
        assert_eq!(
            (r.oxygen_supplied, r.oxygen_released, r.oxygen_consumed, r.volatile_emitted, r.network_gain),
            (0., 0., 0., 0., 0.)
        );
        assert_eq!(conditioning.cells(), start.cells());
        assert!(conditioning.summary().conditioning > 0.9);
        conditioning.advance(Environment::new_independent(20., 0.05, 1., 0., 0., 1.).unwrap(), 576).unwrap();
        assert_eq!(conditioning.cells(), start.cells());
        assert!(conditioning.summary().conditioning < 0.1);
        covered.advance(climate(0., 0., 0.), 576).unwrap();
        assert_eq!(covered.cells(), start.cells());
        assert_eq!(covered.inventory(), start.inventory());
        assert_eq!(covered.summary().conditioning, 0.5);
        assert_eq!(covered.ticks(), 576);
        let before = covered;
        covered.advance(climate(1., 1., 1.), 0).unwrap();
        assert_eq!(before.encode(), covered.encode());

        let mut trapped = fresh(0.5, OilFamily::LinseedLike, Medium::VolatileBearing, 0.12);
        let r = trapped.advance(climate(0., 0., 0.), 576).unwrap();
        assert_eq!((r.oxygen_supplied, r.oxygen_released, r.volatile_emitted), (0., 0., 0.));
        assert!(r.oxygen_consumed > 0.0 && r.network_gain > 0.0);
        assert!(r.oxygen_consumed <= trapped.inventory().initial_oxygen + 1e-10);
        for f in [&evaporation, &oxidation, &conditioning, &covered, &trapped] {
            conserved(f);
        }
    }

    #[test]
    fn independent_exchange_schedule_partition_and_roundtrip_are_exact_without_new_wire() {
        let mut whole = fresh(1.5, OilFamily::PoppyLike, Medium::VolatileBearing, 0.1);
        let mut split = whole;
        for climate in [
            Environment::new_independent(31., 0.2, 0.8, 0.2, 0.9, 0.0).unwrap(),
            Environment::new_independent(12., 0.9, 0.5, 0.0, 0.0, 1.0).unwrap(),
            Environment::new_independent(22., 0.5, 0.1, 1.0, 0.2, 0.4).unwrap(),
        ] {
            whole.advance(climate, 511).unwrap();
            split.advance(climate, 173).unwrap();
            let wire = split.encode();
            assert_eq!(wire.len(), WIRE_LEN);
            assert_eq!(&wire[..8], MAGIC);
            split = Film::decode(&wire).unwrap();
            split.advance(climate, 338).unwrap();
            assert_eq!(whole.encode(), split.encode());
            conserved(&whole);
        }
    }

    #[test]
    fn deterministic_partition_and_canonical_wire_no_fabricated_balance() {
        let mut whole = fresh(2.0, OilFamily::WalnutLike, Medium::VolatileBearing, 0.12);
        let mut split = whole;
        let e = env(31.0, 0.4, 0.7, 0.65);
        whole.advance(e, 503).unwrap();
        split.advance(e, 127).unwrap();
        let wire = split.encode();
        assert_eq!(wire.len(), WIRE_LEN);
        split = Film::decode(&wire).unwrap();
        split.advance(e, 376).unwrap();
        assert_eq!(whole.encode(), split.encode());
        let wire = whole.encode();
        for n in [0, 8, 80, WIRE_LEN - 1] {
            assert_eq!(Film::decode(&wire[..n]), Err(Error::Wire));
        }
        let mut extra = wire.clone();
        extra.push(0);
        assert_eq!(Film::decode(&extra), Err(Error::Wire));
        for offset in [0, 8, 9, 15] {
            let mut bad = wire.clone();
            bad[offset] = 255;
            assert_eq!(Film::decode(&bad), Err(Error::Wire));
        }
        for offset in [24, 32, 40, 48, 56, 64, 72, 80, 88, 96, 104, 112, 120] {
            let mut bad = wire.clone();
            bad[offset..offset + 8].copy_from_slice(&f64::NAN.to_le_bytes());
            assert_eq!(Film::decode(&bad), Err(Error::Wire));
        }
        let mut bad = wire.clone();
        bad[64..72].copy_from_slice(&0.0f64.to_le_bytes());
        assert_eq!(Film::decode(&bad), Err(Error::Wire), "forged zero oxygen-consumption receipt");
        let mut bad = wire.clone();
        bad[80..88].copy_from_slice(&1.0f64.to_le_bytes());
        assert_eq!(Film::decode(&bad), Err(Error::Wire), "forged mobile fraction");
        conserved(&whole);
    }

    #[test]
    fn extremes_all_oils_and_media_keep_nonnegative_inventories_and_exact_replay() {
        for oil in OilFamily::ALL {
            for medium in Medium::ALL {
                for (depth, t) in [(MIN_DEPTH, MAX_TEMPERATURE_C), (MAX_DEPTH, MIN_TEMPERATURE_C)] {
                    let mut x = fresh(depth, oil, medium, 0.4);
                    for e in [env(t, 1.0, 1.0, 1.0), env(t, 0.0, 0.0, 1.0), env(t, 0.5, 1.0, 0.0)] {
                        x.advance(e, MAX_ADVANCE_TICKS).unwrap();
                        conserved(&x);
                        assert_eq!(Film::decode(&x.encode()).unwrap(), x);
                    }
                }
            }
        }
    }
}
