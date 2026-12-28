//! Native, local oil-curing study. Only explicit sample reset/advance produces
//! chemical model state. No artwork, live oil store, brush, profile, clock or
//! save owner is reachable here. The explicit setting proposal is a transient
//! artistic target, not proof that a selected painted layer has this history.

use egui::{Align2, Color32, FontId, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use menrva_core::{
    oil_curing::{
        Advance, DEPTH_CELLS, Environment, Error, Film, Formulation, Inventory, MAX_DEPTH, MAX_TEMPERATURE_C,
        MIN_DEPTH, MIN_TEMPERATURE_C, Medium, OilFamily, Rheology, Summary, TICKS_PER_MODEL_HOUR, WorkingStage,
    },
    tr,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Hash)]
pub(crate) enum Sample {
    A,
    B,
}
impl Sample {
    fn label(self) -> &'static str {
        match self {
            Self::A => "A",
            Self::B => "B",
        }
    }
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Target {
    Both,
    A,
    B,
}
impl Target {
    fn includes(self, sample: Sample) -> bool {
        matches!(self, Self::Both) || matches!((self, sample), (Self::A, Sample::A) | (Self::B, Sample::B))
    }
    fn label(self) -> &'static str {
        match self {
            Self::Both => tr("Both"),
            Self::A => "A",
            Self::B => "B",
        }
    }
}

/// An immutable explicit model-sample proposal. Mean network is an
/// absolute fixed-fraction target (Q16 denominator 65535), NOT "1 -
/// workability", volatile loss, a measured drying time or a fraction to
/// subtract again from whatever mobile paint remains. The actual material
/// owner must validate the selected region, revision, stock and undo and
/// obtain an explicit separate application. This panel cannot do so.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SettingProposal {
    pub sample: Sample,
    film: Film,
    /// The admitted reset that created this film, not the editable setup
    /// or next-advance climate. Initial conditioning cannot be recovered
    /// from an evolved Film's current reversible conditioning proxy.
    loaded_setup: Setup,
}
impl SettingProposal {
    fn new(sample: Sample, film: Film, loaded_setup: Setup) -> Self {
        Self { sample, film, loaded_setup }
    }
    pub fn target_fixed_q16(self) -> u16 {
        (self.film.summary().average_network.clamp(0.0, 1.0) * f64::from(u16::MAX)).floor() as u16
    }
    pub fn surface_workability(self) -> f64 {
        self.film.summary().surface.workability
    }
    pub fn pickup_hint(self) -> f64 {
        self.film.summary().surface.pickup_hint
    }
    pub fn model_ticks(self) -> u64 {
        self.film.ticks()
    }
    /// Same immutable sample identity, explicit model time and exact
    /// absolute Q16 target shown at the actual material-owner boundary.
    pub(crate) fn material_target_label(self) -> String {
        let target = self.target_fixed_q16();
        format!(
            "{} {} · {} {} ({:.3} {}) · {}/65535 ({:.2}% {})",
            tr("Prepared sample"),
            self.sample.label(),
            self.model_ticks(),
            tr("model ticks"),
            self.film.model_hours(),
            tr("model hours"),
            target,
            100. * f64::from(target) / f64::from(u16::MAX),
            tr("absolute fixed fraction")
        )
    }
    pub fn formulation(self) -> Formulation {
        self.film.formulation()
    }
    pub fn depth(self) -> f64 {
        self.film.depth()
    }

    /// Pure arithmetic only. The caller owns the actual finite channel
    /// and must still stage its exact mobile->fixed custody transaction.
    /// Converting to an absolute target rather than a fraction of the
    /// remainder makes the same target idempotent, with no rewetting.
    pub fn mobile_to_fixed(self, mobile: u16, fixed: u16) -> Option<u16> {
        let total = u64::from(mobile) + u64::from(fixed);
        if total > u64::from(u16::MAX) {
            return None;
        }
        let target = total * u64::from(self.target_fixed_q16()) / u64::from(u16::MAX);
        let delta = target.saturating_sub(u64::from(fixed)).min(u64::from(mobile));
        u16::try_from(delta).ok()
    }

    fn receipt(self) -> String {
        let formulation = self.formulation();
        let s = self.film.summary();
        let example = self.mobile_to_fixed(u16::MAX, 0).unwrap_or_default();
        format!(
            "{} {}\n{}: {} / {}\n{}: {}\n{}: {}\n{}: {}\n{}: {} ({:.3} {})\n{}: {:.8}\n{}: {}/65535\n{}: {:.8}\n{}: {:.8}\n{}: {}\n{}\n{}",
            tr("Illustrative setting proposal from study"),
            self.sample.label(),
            tr("Formulation"),
            tr(formulation.oil.label()),
            tr(formulation.medium.label()),
            tr("Virtual film depth"),
            self.depth(),
            tr("Loaded starting oxygen activity"),
            self.loaded_setup.oxygen,
            tr("Loaded starting conditioning proxy"),
            self.loaded_setup.conditioning,
            tr("Explicit model ticks"),
            self.model_ticks(),
            self.film.model_hours(),
            tr("model hours"),
            tr("Mean network fraction"),
            s.average_network,
            tr("Conservative fixed target"),
            self.target_fixed_q16(),
            tr("Surface workability hint"),
            self.surface_workability(),
            tr("Surface pickup hint"),
            self.pickup_hint(),
            tr("Example fixed units from a fully mobile 65535-unit channel"),
            example,
            tr("Starting values describe the admitted reset, not current chemistry or a complete climate history."),
            tr("No artwork or material layer changed. No physical curing history is asserted.")
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Setup {
    formulation: Formulation,
    depth: f64,
    oxygen: f64,
    conditioning: f64,
}
impl Setup {
    fn fresh(depth: f64) -> Self {
        Self { formulation: Formulation::default(), depth, oxygen: 0.0, conditioning: 0.5 }
    }
    fn film(self) -> Result<Film, Error> {
        Film::new(self.formulation, self.depth, self.oxygen, self.conditioning)
    }
    fn show(&mut self, ui: &mut Ui, id: Sample) -> [Rect; 2] {
        egui::ComboBox::from_id_salt(("curing oil", id)).selected_text(tr(self.formulation.oil.label())).show_ui(
            ui,
            |ui| {
                for oil in OilFamily::ALL {
                    ui.selectable_value(&mut self.formulation.oil, oil, tr(oil.label()));
                }
            },
        );
        egui::ComboBox::from_id_salt(("curing medium", id)).selected_text(tr(self.formulation.medium.label())).show_ui(
            ui,
            |ui| {
                for medium in Medium::ALL {
                    ui.selectable_value(&mut self.formulation.medium, medium, tr(medium.label()));
                }
            },
        );
        number(ui, tr("Virtual film depth"), &mut self.depth, MIN_DEPTH..=MAX_DEPTH, 0.05);
        let oxygen = number_rect(ui, tr("Starting oxygen activity"), &mut self.oxygen, 0.0..=1.0, 0.01);
        let conditioning = number_rect(ui, tr("Starting conditioning proxy"), &mut self.conditioning, 0.0..=1.0, 0.01);
        [oxygen, conditioning]
    }
}

/// Shared next-advance draft for both the independent sample study and real
/// retained material. No edit here advances time or changes a saved cohort.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct BoundaryExchangeDraft {
    exposure: f64,
    independent: bool,
    volatile: f64,
    conditioning: f64,
    #[cfg(test)]
    independence_rect: Option<Rect>,
}
impl Default for BoundaryExchangeDraft {
    fn default() -> Self {
        let e = Environment::default();
        Self {
            exposure: e.exposure(),
            independent: false,
            volatile: e.volatile_exchange(),
            conditioning: e.conditioning_exchange(),
            #[cfg(test)]
            independence_rect: None,
        }
    }
}
impl BoundaryExchangeDraft {
    pub(crate) fn environment(self, temperature: f64, rh: f64, oxygen: f64) -> Result<Environment, Error> {
        if self.independent {
            Environment::new_independent(temperature, rh, oxygen, self.exposure, self.volatile, self.conditioning)
        } else {
            Environment::new(temperature, rh, oxygen, self.exposure)
        }
    }
    pub(crate) fn show(&mut self, ui: &mut Ui, mut control: impl FnMut(&mut Ui, &str, &mut f64)) {
        let label =
            if self.independent { tr("Oxygen exchange factor (0–1)") } else { tr("Exposed surface factor (0–1)") };
        control(ui, label, &mut self.exposure);
        let response = ui.checkbox(&mut self.independent, tr("Independent boundary exchange"));
        #[cfg(test)]
        {
            self.independence_rect = Some(response.rect);
        }
        // Opening independent control starts from the exact linked values;
        // returning to linked mode uses the common/oxygen factor.
        if response.changed() && self.independent {
            self.volatile = self.exposure;
            self.conditioning = self.exposure;
        }
        if self.independent {
            control(ui, tr("Volatile loss factor (0–1)"), &mut self.volatile);
            control(ui, tr("Humidity conditioning factor (0–1)"), &mut self.conditioning);
            ui.small(tr("Virtual boundary hypotheses only. Zero closes external exchange for that process, not trapped oxygen or internal reactions. No real airflow or barrier prediction."));
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Climate {
    temperature_c: f64,
    rh: f64,
    oxygen: f64,
    boundary: BoundaryExchangeDraft,
}
impl Default for Climate {
    fn default() -> Self {
        let e = Environment::default();
        Self {
            temperature_c: e.temperature_c(),
            rh: e.relative_humidity(),
            oxygen: e.oxygen_activity(),
            boundary: BoundaryExchangeDraft::default(),
        }
    }
}
impl Climate {
    fn environment(self) -> Result<Environment, Error> {
        self.boundary.environment(self.temperature_c, self.rh, self.oxygen)
    }
    fn show(&mut self, ui: &mut Ui) {
        number(
            ui,
            tr("Temperature hypothesis (°C)"),
            &mut self.temperature_c,
            MIN_TEMPERATURE_C..=MAX_TEMPERATURE_C,
            0.25,
        );
        number(ui, tr("Relative humidity (0–1)"), &mut self.rh, 0.0..=1.0, 0.01);
        number(ui, tr("Ambient oxygen activity (0–1)"), &mut self.oxygen, 0.0..=1.0, 0.01);
        self.boundary.show(ui, |ui, label, value| number(ui, label, value, 0.0..=1.0, 0.01));
    }
}
fn number(ui: &mut Ui, label: &str, value: &mut f64, range: std::ops::RangeInclusive<f64>, speed: f64) {
    let _ = number_rect(ui, label, value, range, speed);
}
fn number_rect(ui: &mut Ui, label: &str, value: &mut f64, range: std::ops::RangeInclusive<f64>, speed: f64) -> Rect {
    ui.horizontal_wrapped(|ui| {
        ui.label(label);
        ui.add(egui::DragValue::new(value).range(range).speed(speed).max_decimals(3))
    })
    .inner
    .rect
}
#[derive(Clone, Copy, Default)]
struct CardAction {
    reset: bool,
    proposal: Option<SettingProposal>,
}
struct Study {
    setup: Setup,
    /// Exact admitted starting values that created the current film.
    /// Current oxygen and conditioning evolve; neither is an initial setup receipt.
    loaded_setup: Option<Setup>,
    climate: Climate,
    film: Option<Film>,
    last: Option<Advance>,
    error: Option<String>,
    #[cfg(test)]
    reset_rect: Option<Rect>,
    #[cfg(test)]
    proposal_rect: Option<Rect>,
    #[cfg(test)]
    setup_rects: Option<[Rect; 2]>,
}
impl Study {
    fn new(depth: f64) -> Self {
        let setup = Setup::fresh(depth);
        let (film, loaded_setup, error) = match setup.film() {
            Ok(f) => (Some(f), Some(setup), None),
            Err(e) => (None, None, Some(e.to_string())),
        };
        Self {
            setup,
            loaded_setup,
            climate: Climate::default(),
            film,
            last: None,
            error,
            #[cfg(test)]
            reset_rect: None,
            #[cfg(test)]
            proposal_rect: None,
            #[cfg(test)]
            setup_rects: None,
        }
    }
    fn has_setup_draft(&self) -> bool {
        self.film.is_some() && self.loaded_setup != Some(self.setup)
    }
    fn advanced(&self, ticks: u32) -> Result<(Film, Advance), Error> {
        let mut f = self.film.ok_or(Error::InvalidState)?;
        let step = f.advance(self.climate.environment()?, ticks)?;
        Ok((f, step))
    }
    fn install(&mut self, step: (Film, Advance)) {
        self.film = Some(step.0);
        self.last = Some(step.1);
        self.error = None;
    }
    fn reset(&mut self) -> bool {
        match self.setup.film() {
            Ok(f) => {
                self.film = Some(f);
                self.loaded_setup = Some(self.setup);
                self.last = None;
                self.error = None;
                true
            }
            Err(e) => {
                self.error = Some(e.to_string());
                false
            }
        }
    }
    fn card(&mut self, ui: &mut Ui, id: Sample) -> CardAction {
        let mut result = CardAction::default();
        ui.group(|ui| {
            ui.heading(format!("{} {}", tr("Film"), id.label()));
            // Draft source identity and future climate are independent of the
            // actual current film. Neither checkbox/edit mutates model time.
            egui::CollapsingHeader::new(tr("New sample setup")).id_salt(("curing setup", id)).default_open(true).show(
                ui,
                |ui| {
                    let _setup_rects = self.setup.show(ui, id);
                    #[cfg(test)]
                    {
                        self.setup_rects = Some(_setup_rects);
                    }
                    let reset = ui.button(format!("{} {}", tr("Reset film"), id.label()));
                    #[cfg(test)]
                    {
                        self.reset_rect = Some(reset.rect);
                    }
                    if reset.clicked() {
                        result.reset = self.reset();
                    }
                },
            );
            egui::CollapsingHeader::new(tr("Next advance conditions"))
                .id_salt(("curing climate", id))
                .default_open(true)
                .show(ui, |ui| self.climate.show(ui));
            if let Some(error) = &self.error {
                ui.label(error);
            }
            ui.separator();
            let Some(film) = self.film else {
                ui.label(tr("Reset a valid sample to begin."));
                return;
            };
            let actual = film.formulation();
            ui.label(format!("{} / {}", tr(actual.oil.label()), tr(actual.medium.label())));
            ui.monospace(format!(
                "{} {:.2}  ·  {} {:.3}  ·  {} {}",
                tr("Actual depth"),
                film.depth(),
                tr("Model hours"),
                film.model_hours(),
                tr("Ticks"),
                film.ticks()
            ));
            if let Some(loaded) = self.loaded_setup {
                ui.small(format!(
                    "{} {:.3} · {} {:.3}",
                    tr("Loaded starting oxygen activity"),
                    loaded.oxygen,
                    tr("Loaded starting conditioning proxy"),
                    loaded.conditioning
                ))
                .on_hover_text(format!(
                    "{} {:.17e}\n{} {:.17e}", // i18n: literal
                    tr("Loaded starting oxygen activity"),
                    loaded.oxygen,
                    tr("Loaded starting conditioning proxy"),
                    loaded.conditioning
                ));
            }
            // Compare to the admitted setup, not evolving film chemistry or
            // next-advance climate. Returning exactly to it clears the warning.
            if self.has_setup_draft() {
                ui.small(tr("New setup is a draft; Reset film is required to replace this sample."));
            }
            let summary = film.summary();
            ui.strong(stage(summary.stage));
            depth_plot(ui, &film);
            endpoints(ui, summary);
            inventory(ui, summary.inventory);
            if let Some(last) = self.last {
                ui.small(format!(
                    "{}: {} {} · {} {:.6} · {} {:.6} · {} {:.6} / {:.6}",
                    tr("Last advance"),
                    last.ticks,
                    tr("ticks"),
                    tr("Network gain"),
                    last.network_gain,
                    tr("Oxygen consumed"),
                    last.oxygen_consumed,
                    tr("Oxygen supplied / released"),
                    last.oxygen_supplied,
                    last.oxygen_released
                ));
                ui.small(format!("{}: {:.6}", tr("Volatile tracer emitted"), last.volatile_emitted));
            }
            let prepare = ui.button(format!("{} {}", tr("Prepare setting target from film"), id.label()));
            #[cfg(test)]
            {
                self.proposal_rect = Some(prepare.rect);
            }
            if prepare.clicked() {
                result.proposal = self.loaded_setup.map(|setup| SettingProposal::new(id, film, setup));
            }
        });
        result
    }
}

pub(crate) struct CuringPanel {
    samples: [Study; 2],
    target: Target,
    prepared: Option<SettingProposal>,
    status: Option<String>,
    #[cfg(test)]
    day_rect: Option<Rect>,
    #[cfg(test)]
    target_rects: [Option<Rect>; 3],
    #[cfg(test)]
    copy_rect: Option<Rect>,
    #[cfg(test)]
    clear_rect: Option<Rect>,
}
#[cfg(test)]
#[derive(Clone, Copy)]
pub(crate) enum FixtureAction {
    Target(Option<Sample>),
    Day,
    Prepare(Sample),
    Reset(Sample),
    Copy,
    Clear,
}
impl Default for CuringPanel {
    fn default() -> Self {
        Self {
            samples: [Study::new(0.5), Study::new(4.0)],
            target: Target::Both,
            prepared: None,
            status: None,
            #[cfg(test)]
            day_rect: None,
            #[cfg(test)]
            target_rects: [None; 3],
            #[cfg(test)]
            copy_rect: None,
            #[cfg(test)]
            clear_rect: None,
        }
    }
}
impl CuringPanel {
    /// Sole authoritative proposal. An explicitly prepared target lives
    /// here until its own sample is replaced/advanced or it is cleared.
    /// A different sample's change or a refused operation preserves it.
    pub(crate) fn prepared_proposal(&self) -> Option<SettingProposal> {
        self.prepared
    }
    #[cfg(test)]
    pub(crate) fn fixture_action_rect(&self, action: FixtureAction) -> Option<Rect> {
        match action {
            FixtureAction::Target(None) => self.target_rects[0],
            FixtureAction::Target(Some(Sample::A)) => self.target_rects[1],
            FixtureAction::Target(Some(Sample::B)) => self.target_rects[2],
            FixtureAction::Day => self.day_rect,
            FixtureAction::Prepare(Sample::A) => self.samples[0].proposal_rect,
            FixtureAction::Prepare(Sample::B) => self.samples[1].proposal_rect,
            FixtureAction::Reset(Sample::A) => self.samples[0].reset_rect,
            FixtureAction::Reset(Sample::B) => self.samples[1].reset_rect,
            FixtureAction::Copy => self.copy_rect,
            FixtureAction::Clear => self.clear_rect,
        }
    }
    #[cfg(test)]
    pub(crate) fn fixture_advance(&mut self, ticks: u32) {
        self.advance(ticks);
    }
    fn advance(&mut self, ticks: u32) {
        let [a, b] = &mut self.samples;
        // An explicitly paired advance is staged atomically. On refusal
        // neither sample advances; the previous prepared proposal survives.
        let next_a = if self.target.includes(Sample::A) { a.advanced(ticks).map(Some) } else { Ok(None) };
        let next_b = if self.target.includes(Sample::B) { b.advanced(ticks).map(Some) } else { Ok(None) };
        match (next_a, next_b) {
            (Ok(a_next), Ok(b_next)) => {
                if let Some(n) = a_next {
                    a.install(n);
                }
                if let Some(n) = b_next {
                    b.install(n);
                }
                if self.prepared.is_some_and(|p| self.target.includes(p.sample)) {
                    self.prepared = None;
                }
                self.status = Some(format!(
                    "{} {} {} · {}",
                    tr("Advanced"),
                    ticks,
                    tr("explicit model ticks"),
                    self.target.label()
                ));
            }
            (Err(e), _) | (_, Err(e)) => {
                self.status = Some(format!("{}: {e}", tr("No sample advanced")));
            }
        }
    }

    fn accept_card_action(&mut self, sample: Sample, action: CardAction) {
        if action.reset && self.prepared.is_some_and(|p| p.sample == sample) {
            self.prepared = None;
        }
        if let Some(proposal) = action.proposal {
            self.prepared = Some(proposal);
        }
    }

    /// Only the explicit Prepare action creates or replaces the authoritative
    /// proposal. This panel emits no separate snapshot for another tab to
    /// retain after invalidation, and it has no artwork or transport owner.
    pub(crate) fn show(&mut self, ui: &mut Ui) {
        #[cfg(test)]
        {
            self.copy_rect = None;
            self.clear_rect = None;
        }
        ui.heading(tr("Oil Curing Studio"));
        ui.small(tr("Two independent depth-resolved virtual oil films. Oxidative network formation, dissolved oxygen, volatile loss and workability are separate. No measured chemical constants, real drying advice or automatic time advancement."));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Advance target"));
            for target in [Target::Both, Target::A, Target::B] {
                let response = ui.selectable_value(&mut self.target, target, target.label());
                #[cfg(test)]
                {
                    self.target_rects[match target {
                        Target::Both => 0,
                        Target::A => 1,
                        Target::B => 2,
                    }] = Some(response.rect);
                }
                #[cfg(not(test))]
                let _ = response;
            }
        });
        ui.horizontal_wrapped(|ui| {
            if ui
                .button(format!(
                    "{} ({:.1} {})",
                    tr("Advance 1 model tick"),
                    60. / f64::from(TICKS_PER_MODEL_HOUR),
                    tr("model minutes")
                ))
                .clicked()
            {
                self.advance(1);
            }
            if ui.button(tr("Advance 1 model hour")).clicked() {
                self.advance(TICKS_PER_MODEL_HOUR);
            }
            let day = ui.button(tr("Advance 1 model day"));
            #[cfg(test)]
            {
                self.day_rect = Some(day.rect);
            }
            if day.clicked() {
                self.advance(24 * TICKS_PER_MODEL_HOUR);
            }
            if ui.button(tr("Advance 7 model days")).clicked() {
                self.advance(7 * 24 * TICKS_PER_MODEL_HOUR);
            }
        });
        if let Some(s) = &self.status {
            ui.small(s);
        }
        ui.small(tr("Time is explicitly simulated, not the time spent in the app or away from it. Setup drafts require Reset film. Next-advance conditions act only when you advance. Samples are local to this open study."));
        let mut cards = [CardAction::default(); 2];
        if ui.available_width() >= 800.0 {
            ui.columns(2, |cols| {
                let [left, right] = cols else { return };
                let [a, b] = &mut self.samples;
                let [ra, rb] = &mut cards;
                *ra = a.card(left, Sample::A);
                *rb = b.card(right, Sample::B);
            });
        } else {
            let [a, b] = &mut self.samples;
            let [ra, rb] = &mut cards;
            *ra = a.card(ui, Sample::A);
            ui.separator();
            *rb = b.card(ui, Sample::B);
        }
        for (sample, action) in [Sample::A, Sample::B].into_iter().zip(cards) {
            self.accept_card_action(sample, action);
        }
        ui.separator();
        ui.label(tr("Optional artistic setting proposal (not an application)"));
        if let Some(proposal) = self.prepared {
            ui.monospace(proposal.receipt());
            let copy = ui.button(tr("Copy setting proposal"));
            #[cfg(test)]
            {
                self.copy_rect = Some(copy.rect);
            }
            if copy.clicked() {
                ui.ctx().copy_text(proposal.receipt());
            }
            let clear = ui.button(tr("Clear prepared proposal"));
            #[cfg(test)]
            {
                self.clear_rect = Some(clear.rect);
            }
            if clear.clicked() {
                self.prepared = None;
            }
        } else {
            ui.small(tr("Prepare a sample target explicitly. No chemical timeline is assigned to existing Live Oil or ordinary paint layers."));
        }
        ui.small(tr("Depth and inventories are virtual units; oxygen activity is not the literal percentage in air. Every modeled network reaction is conserved separately from tracer evaporation. Humidity changes a reversible conditioning hint, not a calibrated hydrolysis or curing rate. No chemical identity, pigment spectrum or real safe handling time is predicted."));
    }
}

fn stage(s: WorkingStage) -> &'static str {
    match s {
        WorkingStage::Open => tr("Open · model working state"),
        WorkingStage::Tacky => tr("Tacky · model working state"),
        WorkingStage::SurfaceSet => tr("Surface set · deeper film not through-set"),
        WorkingStage::ThroughSet => tr("Through-set · model endpoint"),
    }
}

fn endpoints(ui: &mut Ui, s: Summary) {
    fn line(ui: &mut Ui, label: &str, r: Rheology) {
        ui.monospace(format!(
            "{}: {} {:.3}  ·  {} {:.3}  ·  {} {:.3}",
            label,
            tr("workability"),
            r.workability,
            tr("yield hint"),
            r.yield_resistance,
            tr("tack"),
            r.tack
        ));
    }
    line(ui, tr("Surface"), s.surface);
    line(ui, tr("Backing side"), s.deepest);
    ui.monospace(format!(
        "{} {:.3}  ·  {} {:.3}  ·  {} {:.3}",
        tr("Mean network"),
        s.average_network,
        tr("Deep network"),
        s.deepest_network,
        tr("Conditioning proxy"),
        s.conditioning
    ));
}
fn inventory(ui: &mut Ui, i: Inventory) {
    ui.collapsing(tr("Conservation ledger"), |ui| {
        ui.monospace(format!("{} {:.7}", tr("Binder-site inventory"), i.binder_sites));
        ui.monospace(format!(
            "{}: {:.7} + {:.7} − {:.7} − {:.7} = {:.7}",
            tr("Oxygen start + supplied − released − consumed = dissolved"),
            i.initial_oxygen,
            i.oxygen_in,
            i.oxygen_out,
            i.oxygen_consumed,
            i.oxygen_remaining
        ));
        ui.monospace(format!(
            "{}: {:.7} − {:.7} = {:.7}",
            tr("Volatile start − emitted = retained"),
            i.initial_volatile,
            i.volatile_emitted,
            i.volatile_remaining
        ));
        ui.monospace(format!(
            "{} {:+.3e} / {:+.3e}",
            tr("Balance residuals (oxygen / volatile)"),
            i.oxygen_balance_error(),
            i.volatile_balance_error()
        ));
    });
}

/// Actual eight depth bins and exact material fraction bars plus oxygen and
/// workability curves. Numeric tooltips and different curve glyphs avoid
/// requiring color discrimination. Colors are chart keys, never paint colors.
fn depth_plot(ui: &mut Ui, film: &Film) {
    ui.small(tr("Surface ↓ backing · binder sites (left) / oxygen & workability (right)"));
    let dark = ui.visuals().dark_mode;
    let binder = [
        Color32::from_rgb(194, 166, 105),
        Color32::from_rgb(176, 114, 92),
        Color32::from_rgb(82, 144, 138),
        Color32::from_gray(137),
    ];
    ui.horizontal_wrapped(|ui| {
        for (color, label) in
            binder.into_iter().zip([tr("U mobile"), tr("P intermediate"), tr("N network"), tr("X other")])
        {
            let (r, _) = ui.allocate_exact_size(vec2(11., 11.), Sense::hover());
            ui.painter().rect_filled(r, 1, color);
            ui.small(label);
        }
    });
    let oxygen = if dark { Color32::from_rgb(126, 197, 232) } else { Color32::from_rgb(36, 100, 146) };
    let work = ui.visuals().text_color();
    let tracer = if dark { Color32::from_rgb(222, 163, 105) } else { Color32::from_rgb(142, 87, 30) };
    let has_volatile = film.inventory().initial_volatile > 0.0;
    ui.horizontal_wrapped(|ui| {
        ui.colored_label(oxygen, tr("○ Oxygen"));
        ui.colored_label(work, tr("□ Workability"));
        if has_volatile {
            ui.colored_label(tracer, tr("+ Volatile tracer (raw)"));
        }
    });
    let width = ui.available_width().min(520.0);
    if width < 90.0 {
        for (i, c) in film.cells().iter().enumerate() {
            ui.monospace(format!("{} N {:.3} O₂ {:.3}", i + 1, c.network, c.oxygen));
        }
        return;
    }
    let (rect, response) = ui.allocate_exact_size(vec2(width, 196.0), Sense::hover());
    let p = ui.painter_at(rect);
    let inner = rect.shrink2(vec2(6.0, 8.0));
    let middle = inner.left() + inner.width() * 0.48;
    let left = Rect::from_min_max(inner.min, pos2(middle - 5.0, inner.bottom()));
    let right = Rect::from_min_max(pos2(middle + 5.0, inner.top()), inner.max);
    let bg = ui.visuals().faint_bg_color;
    let border = ui.visuals().weak_text_color();
    for frame in [left, right] {
        p.rect_filled(frame, 1, bg);
        p.rect_stroke(frame, 1, Stroke::new(0.6, border), StrokeKind::Inside);
    }
    for fraction in [0.25_f32, 0.5, 0.75] {
        let x = right.left() + right.width() * fraction;
        p.line_segment([pos2(x, right.top()), pos2(x, right.bottom())], Stroke::new(0.5, border));
    }
    let height = inner.height() / DEPTH_CELLS as f32;
    let mut previous: Option<[egui::Pos2; 3]> = None;
    for (i, c) in film.cells().iter().enumerate() {
        let y = inner.top() + (i as f32 + 0.5) * height;
        let mut x = left.left();
        for (val, color) in [c.unreacted, c.intermediate, c.network, c.non_network].into_iter().zip(binder) {
            let end = (x + left.width() * val as f32).min(left.right());
            if end > x {
                p.rect_filled(Rect::from_min_max(pos2(x, y - height * 0.39), pos2(end, y + height * 0.39)), 0, color);
                x = end;
            }
        }
        let Some(r) = film.rheology_at(i) else { return };
        let pt = |v: f64| pos2(right.left() + right.width() * (v as f32).clamp(0.0, 1.0), y);
        let points = [pt(c.oxygen), pt(r.workability), pt(c.volatile)];
        if let Some(before) = previous {
            let [ao, aw, av] = before;
            let [bo, bw, bv] = points;
            p.line_segment([ao, bo], Stroke::new(1.6, oxygen));
            p.line_segment([aw, bw], Stroke::new(1.4, work));
            if has_volatile {
                p.line_segment([av, bv], Stroke::new(1.3, tracer));
            }
        }
        let [op, wp, vp] = points;
        p.circle_stroke(op, 3.0, Stroke::new(1.5, oxygen));
        p.rect_stroke(Rect::from_center_size(wp, vec2(5.0, 5.0)), 0, Stroke::new(1.5, work), StrokeKind::Inside);
        if has_volatile {
            p.line_segment([vp - vec2(3.0, 0.0), vp + vec2(3.0, 0.0)], Stroke::new(1.5, tracer));
            p.line_segment([vp - vec2(0.0, 3.0), vp + vec2(0.0, 3.0)], Stroke::new(1.5, tracer));
        }
        previous = Some(points);
    }
    let font = FontId::proportional(11.0);
    p.text(pos2(right.left(), rect.bottom()), Align2::LEFT_BOTTOM, "0", font.clone(), work);
    p.text(pos2(right.right(), rect.bottom()), Align2::RIGHT_BOTTOM, "1", font, work);
    if let Some(at) = response.hover_pos() {
        let i = ((at.y - inner.top()) / height).floor().clamp(0.0, (DEPTH_CELLS - 1) as f32) as usize;
        if let (Some(c), Some(r)) = (film.cells().get(i), film.rheology_at(i)) {
            let _ = response.on_hover_text(format!(
                "{} {} / {}\nU {:.6}  P {:.6}  N {:.6}  X {:.6}\n{} {:.6}  {} {:.6}  {} {:.6}", // i18n: literal
                tr("Depth bin"),
                i + 1,
                DEPTH_CELLS,
                c.unreacted,
                c.intermediate,
                c.network,
                c.non_network,
                tr("Oxygen"),
                c.oxygen,
                tr("Workability"),
                r.workability,
                tr("Volatile"),
                c.volatile
            ));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput};
    #[test]
    fn native_curing_explicit_paired_time_plot_proposal_reset_and_no_auto() {
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut panel = CuringPanel::default();
        let mut time = 0.0;
        let mut frame = |p: &mut CuringPanel, events: Vec<Event>| {
            time += 1.0 / 60.0;
            let mut out = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1600., 1200.))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| p.show(ui),
            );
            out.textures_delta.clear();
            (p.prepared_proposal(), out.shapes)
        };
        for _ in 0..4 {
            assert!(frame(&mut panel, Vec::new()).0.is_none());
        }
        let [a, b] = &panel.samples;
        assert_eq!(a.film.unwrap().ticks(), 0);
        assert_eq!(b.film.unwrap().ticks(), 0);
        let press = |at, pressed| {
            vec![
                Event::PointerMoved(at),
                Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ]
        };
        for _ in 0..3 {
            let at = panel.day_rect.unwrap().center();
            assert!(frame(&mut panel, press(at, true)).0.is_none());
            assert!(frame(&mut panel, press(at, false)).0.is_none());
            frame(&mut panel, Vec::new());
        }
        let [a, b] = &panel.samples;
        let mut expected_a = Setup::fresh(0.5).film().unwrap();
        let mut expected_b = Setup::fresh(4.0).film().unwrap();
        expected_a.advance(Environment::default(), 3 * 24 * TICKS_PER_MODEL_HOUR).unwrap();
        expected_b.advance(Environment::default(), 3 * 24 * TICKS_PER_MODEL_HOUR).unwrap();
        assert_eq!(a.film.unwrap().encode(), expected_a.encode());
        assert_eq!(b.film.unwrap().encode(), expected_b.encode());
        assert_eq!(b.film.unwrap().summary().stage, WorkingStage::SurfaceSet);
        assert!(a.film.unwrap().summary().deepest_network > b.film.unwrap().summary().deepest_network + 0.25);
        let (no, shapes) = frame(&mut panel, Vec::new());
        assert!(no.is_none());
        fn lines(s: &egui::Shape) -> usize {
            match s {
                egui::Shape::Vec(v) => v.iter().map(lines).sum(),
                egui::Shape::LineSegment { .. } => 1,
                _ => 0,
            }
        }
        assert!(
            shapes.iter().map(|s| lines(&s.shape)).sum::<usize>() >= 28,
            "actual two depth curves drawn for both samples"
        );
        let [a, _] = &panel.samples;
        let at = a.proposal_rect.unwrap().center();
        assert!(frame(&mut panel, press(at, true)).0.is_none());
        let p = frame(&mut panel, press(at, false)).0.expect("actual Prepare button returns typed study target");
        assert_eq!(p.sample, Sample::A);
        assert_eq!(p.model_ticks(), expected_a.ticks());
        assert_eq!(p.target_fixed_q16(), (expected_a.summary().average_network * 65535.0).floor() as u16);
        assert_eq!(p.surface_workability(), expected_a.summary().surface.workability);
        assert_eq!(p.pickup_hint(), expected_a.summary().surface.pickup_hint);
        assert_eq!(frame(&mut panel, Vec::new()).0, Some(p), "one authoritative proposal persists until invalidated");
        assert_eq!(
            p.material_target_label(),
            format!(
                "{} A · {} {} ({:.3} {}) · {}/65535 ({:.2}% {})",
                tr("Prepared sample"),
                p.model_ticks(),
                tr("model ticks"),
                expected_a.model_hours(),
                tr("model hours"),
                p.target_fixed_q16(),
                100. * f64::from(p.target_fixed_q16()) / 65535.,
                tr("absolute fixed fraction")
            )
        );
        for total in [0_u16, 1, 10, 117, 1000, 65535] {
            for fixed in [0, total / 2, total] {
                let mobile = total - fixed;
                let moved = p.mobile_to_fixed(mobile, fixed).unwrap();
                assert!(moved <= mobile);
                assert_eq!(
                    p.mobile_to_fixed(mobile - moved, fixed + moved),
                    Some(0),
                    "absolute target, not repeat fraction"
                );
            }
        }
        assert_eq!(p.mobile_to_fixed(65535, 1), None);
        // Draft and climate changes alone cannot reroll or advance either film.
        let [a, _] = &mut panel.samples;
        a.setup.depth = 1.0;
        a.climate.rh = 0.8;
        frame(&mut panel, Vec::new());
        let [a, b] = &panel.samples;
        assert_eq!(a.film.unwrap().encode(), expected_a.encode());
        assert_eq!(b.film.unwrap().encode(), expected_b.encode());
        let at = a.reset_rect.unwrap().center();
        frame(&mut panel, press(at, true));
        frame(&mut panel, press(at, false));
        frame(&mut panel, Vec::new());
        let [a, b] = &panel.samples;
        assert_eq!(a.film.unwrap().depth(), 1.0);
        assert_eq!(a.film.unwrap().ticks(), 0);
        assert_eq!(b.film.unwrap().encode(), expected_b.encode());
        assert!(panel.prepared_proposal().is_none(), "reset invalidates only that sample's prepared proposal");
    }

    #[test]
    fn loaded_setup_is_admitted_only_with_film_and_tracks_all_initial_fields() {
        let mut blank = Study::new(f64::NAN);
        assert!(blank.film.is_none() && blank.loaded_setup.is_none());
        assert!(!blank.has_setup_draft(), "there is no admitted film to compare");
        assert!(!blank.reset());
        assert!(blank.loaded_setup.is_none());
        blank.setup = Setup::fresh(0.75);
        blank.setup.oxygen = 0.25;
        blank.setup.conditioning = 0.625;
        assert!(blank.reset());
        let loaded = blank.setup;
        assert_eq!(blank.loaded_setup, Some(loaded));
        let film = blank.film.unwrap();
        assert_eq!(film.encode(), loaded.film().unwrap().encode());
        assert!(!blank.has_setup_draft());
        for draft in [
            Setup { formulation: Formulation { medium: Medium::VolatileBearing, ..loaded.formulation }, ..loaded },
            Setup { depth: 1.25, ..loaded },
            Setup { oxygen: 0.625, ..loaded },
            Setup { conditioning: 0.25, ..loaded },
        ] {
            blank.setup = draft;
            assert!(blank.has_setup_draft());
            assert_eq!(blank.loaded_setup, Some(loaded));
            assert_eq!(blank.film.unwrap().encode(), film.encode());
            blank.setup = loaded;
            assert!(!blank.has_setup_draft());
        }
        blank.climate.rh = 0.75;
        let next = blank.advanced(TICKS_PER_MODEL_HOUR).unwrap();
        blank.install(next);
        assert_ne!(blank.film.unwrap().encode(), film.encode());
        assert_eq!(blank.loaded_setup, Some(loaded));
        assert!(
            !blank.has_setup_draft(),
            "changed current chemistry and future climate are not changed starting values"
        );
    }

    #[test]
    fn native_curing_oxygen_conditioning_drafts_warn_and_reset_admits_only_actual_success() {
        let mut panel = CuringPanel::default();
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1600., 1800.));
        let mut time = 0.;
        let mut frame = |p: &mut CuringPanel, events: Vec<Event>| {
            time += 1. / 60.;
            let mut out = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                    p.show(ui)
                });
            out.textures_delta.clear();
            out
        };
        let pointer = |at, pressed| {
            vec![
                Event::PointerMoved(at),
                Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ]
        };
        let click = |p: &mut CuringPanel,
                     action: FixtureAction,
                     frame: &mut dyn FnMut(&mut CuringPanel, Vec<Event>) -> egui::FullOutput| {
            frame(p, vec![]);
            let at = p.fixture_action_rect(action).expect("actual native curing widget").center();
            assert!(screen.contains(at));
            frame(p, pointer(at, true));
            frame(p, pointer(at, false));
            frame(p, vec![])
        };
        // Exercise the actual starting-oxygen and conditioning numeric
        // controls, not the future climate control that happens to use a
        // similar label. The DragValue rounds artist input; test the
        // actual admitted result instead of assuming a particular delta.
        let drag = |p: &mut CuringPanel,
                    control: usize,
                    dx: f32,
                    frame: &mut dyn FnMut(&mut CuringPanel, Vec<Event>) -> egui::FullOutput| {
            frame(p, vec![]);
            let at = p.samples[0].setup_rects.expect("actual starting controls")[control].center();
            assert!(screen.contains(at));
            let dx = (at.x + dx).clamp(screen.left() + 1., screen.right() - 1.) - at.x;
            assert!(dx.abs() > 20., "actual drag has usable screen extent");
            frame(p, pointer(at, true));
            for fraction in [0.33, 0.66, 1.] {
                frame(p, vec![Event::PointerMoved(at + vec2(dx * fraction, 0.))]);
            }
            frame(p, pointer(at + vec2(dx, 0.), false));
            frame(p, vec![])
        };
        fn occurrences(s: &egui::Shape, words: &str, clip: Rect) -> usize {
            match s {
                egui::Shape::Text(t) if t.galley.text() == words && clip.contains(t.pos + t.galley.size() / 2.) => 1,
                egui::Shape::Vec(v) => v.iter().map(|s| occurrences(s, words, clip)).sum(),
                _ => 0,
            }
        }
        let count = |out: &egui::FullOutput, words: &str| {
            out.shapes.iter().map(|s| occurrences(&s.shape, words, s.clip_rect)).sum::<usize>()
        };
        let warning = tr("New setup is a draft; Reset film is required to replace this sample.");
        let label = |setup: Setup| {
            format!(
                "{} {:.3} · {} {:.3}",
                tr("Loaded starting oxygen activity"),
                setup.oxygen,
                tr("Loaded starting conditioning proxy"),
                setup.conditioning
            )
        };
        let default_a = panel.samples[0].loaded_setup.unwrap();
        let default_b = panel.samples[1].loaded_setup.unwrap();
        let a0 = panel.samples[0].film.unwrap();
        let b0 = panel.samples[1].film.unwrap();
        let out = frame(&mut panel, vec![]);
        assert_eq!(count(&out, warning), 0);
        assert_eq!(count(&out, &label(default_a)), 2);
        click(&mut panel, FixtureAction::Prepare(Sample::A), &mut frame);
        let proposal = panel.prepared_proposal().unwrap();
        assert_eq!(proposal.sample, Sample::A);

        // Only the starting oxygen control changes. It must be marked
        // as pending without changing either admitted film or A proposal.
        let out = drag(&mut panel, 0, 36., &mut frame);
        let oxygen = panel.samples[0].setup.oxygen;
        assert!(oxygen > default_a.oxygen);
        assert_eq!(panel.samples[0].setup, Setup { oxygen, ..default_a });
        assert_eq!(panel.samples[0].loaded_setup, Some(default_a));
        assert!(panel.samples[0].has_setup_draft());
        assert_eq!(count(&out, warning), 1, "oxygen-only draft is visibly pending");
        assert_eq!(count(&out, &label(default_a)), 2, "actual initial values remain distinct from the draft");
        assert_eq!(panel.samples[0].film.unwrap().encode(), a0.encode());
        assert_eq!(panel.samples[1].film.unwrap().encode(), b0.encode());
        assert_eq!(panel.prepared_proposal(), Some(proposal));

        // Drag back to the native lower endpoint: the exact original
        // setting is restored through the real widget, not a sticky dirty flag.
        let out = drag(&mut panel, 0, -150., &mut frame);
        assert_eq!(panel.samples[0].setup, default_a);
        assert!(!panel.samples[0].has_setup_draft());
        assert_eq!(count(&out, warning), 0);
        assert_eq!(panel.prepared_proposal(), Some(proposal));
        assert_eq!(panel.samples[0].film.unwrap().encode(), a0.encode());

        let out = drag(&mut panel, 1, 30., &mut frame);
        let conditioning = panel.samples[0].setup.conditioning;
        assert!(conditioning > default_a.conditioning);
        assert_eq!(panel.samples[0].setup, Setup { conditioning, ..default_a });
        assert_eq!(count(&out, warning), 1, "conditioning-only draft is visibly pending");
        assert_eq!(panel.samples[0].loaded_setup, Some(default_a));
        assert_eq!(panel.samples[0].film.unwrap().encode(), a0.encode());
        assert_eq!(panel.prepared_proposal(), Some(proposal));

        // Advance B first, then A. Actual time changes only the selected
        // admitted film; its evolving oxygen/conditioning cannot adopt or
        // clear the pending setup. Existing authoritative proposal behavior stays exact.
        click(&mut panel, FixtureAction::Target(Some(Sample::B)), &mut frame);
        let out = click(&mut panel, FixtureAction::Day, &mut frame);
        let mut expected_b = b0;
        expected_b.advance(panel.samples[1].climate.environment().unwrap(), 24 * TICKS_PER_MODEL_HOUR).unwrap();
        assert_eq!(panel.samples[1].film.unwrap().encode(), expected_b.encode());
        assert_eq!(panel.samples[1].loaded_setup, Some(default_b));
        assert_eq!(panel.samples[0].film.unwrap().encode(), a0.encode());
        assert_eq!(panel.prepared_proposal(), Some(proposal));
        assert_eq!(count(&out, warning), 1);
        click(&mut panel, FixtureAction::Target(Some(Sample::A)), &mut frame);
        let out = click(&mut panel, FixtureAction::Day, &mut frame);
        let mut expected_a = a0;
        expected_a.advance(panel.samples[0].climate.environment().unwrap(), 24 * TICKS_PER_MODEL_HOUR).unwrap();
        assert_eq!(panel.samples[0].film.unwrap().encode(), expected_a.encode());
        assert_eq!(panel.samples[0].loaded_setup, Some(default_a));
        assert_eq!(panel.samples[0].setup, Setup { conditioning, ..default_a });
        assert_eq!(count(&out, warning), 1, "advance cannot clear the pending starting conditions");
        assert!(panel.prepared_proposal().is_none());
        click(&mut panel, FixtureAction::Prepare(Sample::A), &mut frame);
        let prepared = panel.prepared_proposal().unwrap();
        assert!(prepared.model_ticks() > proposal.model_ticks());

        // Construct an invalid draft directly because the native numeric
        // controls are bounded. Call the exact reset/action methods used
        // by the Reset film button. Failed admission must preserve every
        // previous part of the film, its initial identity and proposal.
        let out = drag(&mut panel, 0, 36., &mut frame);
        assert_eq!(count(&out, warning), 1);
        assert_eq!(panel.prepared_proposal(), Some(prepared));
        let pending = panel.samples[0].setup;
        assert!(pending.oxygen > default_a.oxygen && pending.conditioning > default_a.conditioning);
        let last = panel.samples[0].last;
        panel.samples[0].setup.oxygen = f64::NAN;
        let reset = panel.samples[0].reset();
        assert!(!reset);
        panel.accept_card_action(Sample::A, CardAction { reset, ..Default::default() });
        assert_eq!(panel.samples[0].film.unwrap().encode(), expected_a.encode());
        assert_eq!(panel.samples[0].loaded_setup, Some(default_a));
        assert_eq!(panel.samples[0].last, last);
        assert_eq!(panel.prepared_proposal(), Some(prepared));
        assert!(panel.samples[0].error.is_some());
        panel.samples[0].setup = pending;
        let out = frame(&mut panel, vec![]);
        assert_eq!(count(&out, warning), 1);
        assert_eq!(count(&out, &label(default_a)), 2);
        assert_eq!(panel.samples[1].film.unwrap().encode(), expected_b.encode());

        // A successful actual reset installs precisely that draft, not the
        // last evolved current conditioning or the displayed rounded value.
        let out = click(&mut panel, FixtureAction::Reset(Sample::A), &mut frame);
        assert_eq!(panel.samples[0].film.unwrap().encode(), pending.film().unwrap().encode());
        assert_eq!(panel.samples[0].loaded_setup, Some(pending));
        assert_eq!(panel.samples[0].last, None);
        assert!(panel.samples[0].error.is_none());
        assert_eq!(count(&out, warning), 0);
        assert_eq!(count(&out, &label(pending)), 1);
        assert_eq!(count(&out, &label(default_b)), 1);
        assert!(panel.prepared_proposal().is_none());
        assert_eq!(panel.samples[1].film.unwrap().encode(), expected_b.encode());
        assert_eq!(panel.samples[1].loaded_setup, Some(default_b));
    }

    #[test]
    fn native_curing_prepared_copy_uses_loaded_starting_values_not_draft_or_evolved_conditioning() {
        let mut panel = CuringPanel::default();
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1800., 2600.));
        let mut time = 0.;
        let mut frame = |p: &mut CuringPanel, events: Vec<Event>| {
            time += 1. / 60.;
            let mut out = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                    p.show(ui)
                });
            out.textures_delta.clear();
            out
        };
        let pointer = |at, pressed| {
            vec![
                Event::PointerMoved(at),
                Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ]
        };
        let click = |p: &mut CuringPanel,
                     action: FixtureAction,
                     frame: &mut dyn FnMut(&mut CuringPanel, Vec<Event>) -> egui::FullOutput| {
            frame(p, vec![]);
            let at = p.fixture_action_rect(action).expect("actual curing widget").center();
            assert!(screen.contains(at));
            frame(p, pointer(at, true));
            frame(p, pointer(at, false))
        };
        let copy = |p: &mut CuringPanel, frame: &mut dyn FnMut(&mut CuringPanel, Vec<Event>) -> egui::FullOutput| {
            let out = click(p, FixtureAction::Copy, frame);
            let copied: Vec<_> = out
                .platform_output
                .commands
                .into_iter()
                .filter_map(|c| match c {
                    egui::OutputCommand::CopyText(text) => Some(text),
                    _ => None,
                })
                .collect();
            assert_eq!(copied.len(), 1, "actual Copy emits one text receipt");
            assert_eq!(copied[0], p.prepared_proposal().unwrap().receipt());
            copied.into_iter().next().unwrap()
        };
        let verify_start = |receipt: &str, expected: Setup| {
            for (label, value) in [
                (tr("Virtual film depth"), expected.depth),
                (tr("Loaded starting oxygen activity"), expected.oxygen),
                (tr("Loaded starting conditioning proxy"), expected.conditioning),
            ] {
                let prefix = format!("{label}: ");
                let actual = receipt.lines().find_map(|line| line.strip_prefix(prefix.as_str())).unwrap();
                assert_eq!(actual.parse::<f64>().unwrap().to_bits(), value.to_bits(), "{label} round-trip");
            }
        };

        // Set deliberately precise authored setup values before using the actual
        // Reset/Prepare/Copy widgets. The bounded numeric UI is not a text parser.
        let first_setup = Setup {
            formulation: Formulation { oil: OilFamily::LinseedLike, medium: Medium::VolatileBearing },
            depth: 1.25,
            oxygen: 0.,
            conditioning: 0.1234567891,
        };
        let next_setup = Setup { oxygen: 0.3125001, conditioning: 0.6250001, ..first_setup };
        panel.samples[0].setup = first_setup;
        click(&mut panel, FixtureAction::Reset(Sample::A), &mut frame);
        assert_eq!(panel.samples[0].loaded_setup, Some(first_setup));
        let first_film = panel.samples[0].film.unwrap();
        assert_eq!(first_film.encode(), first_setup.film().unwrap().encode());
        assert_eq!(first_film.inventory().initial_volatile, 0.375);
        assert_eq!(first_film.inventory().initial_oxygen, 0.);
        click(&mut panel, FixtureAction::Prepare(Sample::A), &mut frame);
        let first = panel.prepared_proposal().unwrap();
        assert_eq!(first.target_fixed_q16(), 0);
        let first_text = copy(&mut panel, &mut frame);
        verify_start(&first_text, first_setup);

        // Draft-only changes, including another explicit Prepare click, must
        // still identify the actual film. Refusing Reset cannot replace it.
        panel.samples[0].setup = next_setup;
        panel.samples[0].climate.oxygen = 0.;
        panel.samples[0].climate.rh = 0.875;
        click(&mut panel, FixtureAction::Prepare(Sample::A), &mut frame);
        assert_eq!(panel.prepared_proposal(), Some(first));
        assert_eq!(copy(&mut panel, &mut frame), first_text);
        panel.samples[0].setup.oxygen = f64::NAN;
        let reset = panel.samples[0].reset();
        assert!(!reset);
        panel.accept_card_action(Sample::A, CardAction { reset, ..Default::default() });
        panel.samples[0].setup = next_setup;
        assert_eq!(panel.samples[0].loaded_setup, Some(first_setup));
        assert_eq!(panel.samples[0].film.unwrap().encode(), first_film.encode());
        assert!(panel.samples[0].error.is_some());
        assert_eq!(panel.prepared_proposal(), Some(first));
        assert_eq!(copy(&mut panel, &mut frame), first_text);

        // A different sample may advance without invalidating this source.
        click(&mut panel, FixtureAction::Target(Some(Sample::B)), &mut frame);
        click(&mut panel, FixtureAction::Day, &mut frame);
        assert_eq!(panel.prepared_proposal(), Some(first));
        assert_eq!(copy(&mut panel, &mut frame), first_text);

        // Actual volatile-bearing film loses tracer with no oxygen or network.
        // The separate conditioning proxy changes under the explicit climate.
        click(&mut panel, FixtureAction::Target(Some(Sample::A)), &mut frame);
        click(&mut panel, FixtureAction::Day, &mut frame);
        frame(&mut panel, vec![]);
        assert!(panel.prepared_proposal().is_none());
        assert!(panel.fixture_action_rect(FixtureAction::Copy).is_none());
        let evolved = panel.samples[0].film.unwrap();
        let summary = evolved.summary();
        assert_eq!(summary.ticks, 192);
        assert_eq!(summary.average_network, 0.);
        assert_eq!(summary.inventory.initial_volatile, 0.375);
        assert!(summary.inventory.volatile_emitted > 0.);
        assert!(summary.inventory.volatile_remaining < 0.375);
        // Independent high-precision eight-cell tridiagonal matrix oracle:
        // face weight 0.0256, exposed escape weight 0.048, 192 powers.
        assert!((summary.inventory.volatile_remaining - 0.2607261778848630).abs() < 2e-13);
        assert!((summary.inventory.volatile_emitted - 0.1142738221151370).abs() < 2e-13);
        assert!((summary.surface.workability - 0.8447062570897384).abs() < 2e-13);
        assert_eq!(summary.inventory.oxygen_consumed, 0.);
        assert!(summary.surface.workability < first.surface_workability());
        // Independent closed-form reversible conditioning: h + (c0-h)*(1-0.05/8)^192.
        let expected_conditioning = 0.875 + (first_setup.conditioning - 0.875) * 0.99375_f64.powi(192);
        assert!((summary.conditioning - expected_conditioning).abs() < 2e-14);
        assert_ne!(summary.conditioning, first_setup.conditioning);
        assert_ne!(summary.conditioning, next_setup.conditioning);
        click(&mut panel, FixtureAction::Prepare(Sample::A), &mut frame);
        let evolved_proposal = panel.prepared_proposal().unwrap();
        assert_eq!(evolved_proposal.film.encode(), evolved.encode());
        assert_eq!(evolved_proposal.target_fixed_q16(), 0, "volatile loss is not chemical network");
        let evolved_text = copy(&mut panel, &mut frame);
        verify_start(&evolved_text, first_setup);
        assert_ne!(evolved_text, first_text);

        // A successful Reset finally admits the different start. The two
        // tick-zero films have identical old proposal outputs/target, despite
        // different virtual starting state. Their copied starting fields differ.
        click(&mut panel, FixtureAction::Reset(Sample::A), &mut frame);
        frame(&mut panel, vec![]);
        assert_eq!(panel.samples[0].loaded_setup, Some(next_setup));
        assert_eq!(panel.samples[0].film.unwrap().encode(), next_setup.film().unwrap().encode());
        assert!(panel.prepared_proposal().is_none());
        assert!(panel.fixture_action_rect(FixtureAction::Copy).is_none());
        click(&mut panel, FixtureAction::Prepare(Sample::A), &mut frame);
        let second = panel.prepared_proposal().unwrap();
        assert_eq!(second.model_ticks(), first.model_ticks());
        assert_eq!(second.formulation(), first.formulation());
        assert_eq!(second.depth(), first.depth());
        assert_eq!(second.target_fixed_q16(), first.target_fixed_q16());
        assert_eq!(second.surface_workability(), first.surface_workability());
        assert_eq!(second.pickup_hint(), first.pickup_hint());
        assert_eq!(second.material_target_label(), first.material_target_label());
        assert_ne!(second.film.encode(), first.film.encode());
        let second_text = copy(&mut panel, &mut frame);
        verify_start(&second_text, next_setup);
        assert_ne!(second_text, first_text);
    }

    #[test]
    fn native_independent_boundary_widget_starts_linked_and_edits_only_future_environment() {
        let ctx = Context::default();
        let mut draft = BoundaryExchangeDraft { exposure: 0.375, ..BoundaryExchangeDraft::default() };
        let mut time = 0.0;
        let mut frame = |d: &mut BoundaryExchangeDraft, events: Vec<Event>| {
            time += 1. / 60.;
            let mut output = ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(800., 600.))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    d.show(ui, |ui, label, value| number(ui, label, value, 0.0..=1.0, 0.01));
                },
            );
            // This test inspects the actual widgets without installing a painter.
            output.textures_delta.clear();
        };
        let click = |at, pressed| {
            vec![
                Event::PointerMoved(at),
                Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ]
        };
        for _ in 0..3 {
            let _ = frame(&mut draft, Vec::new());
        }
        let linked = draft.environment(20., 0.75, 1.).unwrap();
        let at = draft.independence_rect.unwrap().center();
        let _ = frame(&mut draft, click(at, true));
        let _ = frame(&mut draft, click(at, false));
        assert!(draft.independent);
        assert_eq!(draft.environment(20., 0.75, 1.).unwrap(), linked);
        draft.exposure = 0.;
        draft.volatile = 1.;
        draft.conditioning = 0.;
        let _ = frame(&mut draft, Vec::new());
        let opened = draft.environment(20., 0.75, 1.).unwrap();
        assert_eq!(
            (opened.oxygen_exchange(), opened.volatile_exchange(), opened.conditioning_exchange()),
            (0., 1., 0.)
        );
        let mut panel = CuringPanel::default();
        let before = panel.samples[0].film.unwrap();
        panel.samples[0].setup.formulation.medium = Medium::VolatileBearing;
        assert!(panel.samples[0].reset());
        let fresh = panel.samples[0].film.unwrap();
        assert_ne!(before, fresh);
        panel.samples[0].climate.rh = 0.75;
        panel.samples[0].climate.boundary = draft;
        let second = panel.samples[1].film;
        let cg = panel.samples[0].climate.environment().unwrap();
        assert_eq!(cg, opened);
        assert_eq!(panel.samples[0].film, Some(fresh));
        panel.target = Target::A;
        panel.advance(8 * 72);
        let f = panel.samples[0].film.unwrap();
        assert!(f.inventory().volatile_emitted > 0.0);
        assert_eq!(f.summary().average_network, 0.0);
        assert_eq!(f.summary().conditioning, 0.5);
        assert_eq!(panel.samples[1].film, second);

        let at = draft.independence_rect.unwrap().center();
        let _ = frame(&mut draft, click(at, true));
        let _ = frame(&mut draft, click(at, false));
        assert!(!draft.independent);
        let closed = draft.environment(20., 0.75, 1.).unwrap();
        assert_eq!(
            (closed.oxygen_exchange(), closed.volatile_exchange(), closed.conditioning_exchange()),
            (0., 0., 0.)
        );
    }

    #[test]
    fn curing_pair_refusal_is_atomic_and_proposal_depends_on_network_not_volatile() {
        let mut p = CuringPanel::default();
        p.advance(8);
        let a = p.samples[0].film.unwrap();
        let b = p.samples[1].film.unwrap();
        let prepared = SettingProposal::new(Sample::A, a, p.samples[0].loaded_setup.unwrap());
        p.prepared = Some(prepared);
        p.samples[1].climate.temperature_c = f64::NAN;
        p.advance(8);
        assert_eq!(p.samples[0].film, Some(a));
        assert_eq!(p.samples[1].film, Some(b));
        assert_eq!(p.prepared_proposal(), Some(prepared), "paired refusal preserves the admitted source");
        p.samples[1].climate.temperature_c = 20.;
        p.target = Target::B;
        p.advance(8);
        assert_eq!(p.samples[0].film, Some(a));
        assert_eq!(p.prepared_proposal(), Some(prepared), "advancing B cannot invalidate A");
        p.samples[0].setup.depth = f64::NAN;
        let reset = p.samples[0].reset();
        assert!(!reset);
        p.accept_card_action(Sample::A, CardAction { reset, ..CardAction::default() });
        assert_eq!(p.samples[0].film, Some(a));
        assert_eq!(p.prepared_proposal(), Some(prepared), "refused reset preserves the admitted source");
        p.target = Target::A;
        p.advance(8);
        assert!(p.prepared_proposal().is_none(), "successful advance of A invalidates its proposal");
        let setup = Setup {
            formulation: Formulation { oil: OilFamily::LinseedLike, medium: Medium::VolatileBearing },
            ..Setup::fresh(0.5)
        };
        let mut film = setup.film().unwrap();
        film.advance(Environment::new(20.0, 0.5, 0.0, 1.0).unwrap(), 24 * 8).unwrap();
        assert!(film.summary().surface.workability < 1.0);
        assert!(film.inventory().volatile_emitted > 0.0);
        let proposal = SettingProposal::new(Sample::B, film, setup);
        assert_eq!(proposal.target_fixed_q16(), 0, "volatile setting alone is not network");
    }
}
