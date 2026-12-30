//! Hypothetical virtual-film experiments. No CanvasSession, layer, brush,
//! pigment identity, document or file owner is reachable from this panel.
use egui::{Color32, Rect, Sense, Ui, pos2, vec2};
use menrva_core::{
    paint_film_lab::{self as lab, Film, LabError, MediumState},
    tr,
};
mod capillary_hysteresis;
use capillary_hysteresis::CapillaryHysteresisPanel;
mod channel_energy;
use channel_energy::ChannelEnergyPanel;
mod contact_line;
use contact_line::ContactLinePanel;
mod counterflow;
use counterflow::CounterflowPanel;
mod curvature;
use curvature::CurvaturePanel;
mod cyanotype_curve;
use cyanotype_curve::CyanotypeCurvePanel;
mod directional_gloss;
use directional_gloss::DirectionalGlossPanel;
mod flocculation;
use flocculation::FlocculationPanel;
mod fresnel_polarization;
use fresnel_polarization::AngularInterfacePanel;
mod drying_skin;
use drying_skin::DryingSkinPanel;
mod harmonic_leveling;
use harmonic_leveling::HarmonicLevelingPanel;
mod hygroelastic;
use hygroelastic::HygroelasticPanel;
mod kendall_peel;
use kendall_peel::KendallPeelPanel;
mod lateral_paper;
use lateral_paper::LateralPaperPanel;
mod marangoni;
use marangoni::MarangoniPanel;
mod moisture_curl;
use moisture_curl::MoistureCurlPanel;
mod paper_strain;
use paper_strain::PaperStrainPanel;
mod rayleigh_particles;
use rayleigh_particles::RayleighParticlesPanel;
mod relaxation;
use relaxation::RelaxationPanel;
mod rim_deposit;
use rim_deposit::RimDepositPanel;
mod sag;
use sag::SagPanel;
mod sediment_equilibrium;
use sediment_equilibrium::SedimentEquilibriumPanel;
mod settling;
use settling::SettlingPanel;
mod shrinkage;
use shrinkage::ShrinkagePanel;
mod specimen_bending;
use specimen_bending::SpecimenBendingPanel;
mod uptake;
use uptake::UptakePanel;
mod thixotropy;
use thixotropy::RheologyPanel;
mod wrinkling;
use wrinkling::WrinklingPanel;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Hash)]
enum Page {
    #[default]
    Hiding,
    Interface,
    Order,
    Rewet,
    Sag,
    Uptake,
    Thixotropy,
    Curvature,
    Marangoni,
    Shrinkage,
    SpecimenBending,
    DirectionalGloss,
    Settling,
    DryingSkin,
    RimDeposit,
    KendallPeel,
    CyanotypeCurve,
    LateralPaper,
    PaperStrain,
    Flocculation,
    ChannelEnergy,
    Counterflow,
    ContactLine,
    Hygroelastic,
    MoistureCurl,
    Relaxation,
    Wrinkling,
    CapillaryHysteresis,
    SedimentEquilibrium,
    RayleighParticles,
    HarmonicLeveling,
}
impl Page {
    const ALL: [Self; 31] = [
        Self::Hiding,
        Self::Interface,
        Self::Order,
        Self::Rewet,
        Self::Sag,
        Self::Uptake,
        Self::Thixotropy,
        Self::Curvature,
        Self::Marangoni,
        Self::Shrinkage,
        Self::SpecimenBending,
        Self::DirectionalGloss,
        Self::Settling,
        Self::DryingSkin,
        Self::RimDeposit,
        Self::KendallPeel,
        Self::CyanotypeCurve,
        Self::LateralPaper,
        Self::PaperStrain,
        Self::Flocculation,
        Self::ChannelEnergy,
        Self::Counterflow,
        Self::ContactLine,
        Self::Hygroelastic,
        Self::MoistureCurl,
        Self::Relaxation,
        Self::Wrinkling,
        Self::CapillaryHysteresis,
        Self::SedimentEquilibrium,
        Self::RayleighParticles,
        Self::HarmonicLeveling,
    ];
    fn name(self) -> &'static str {
        match self {
            Self::Hiding => tr("Hiding & coverage"),
            Self::Interface => tr("Clear interface"),
            Self::Order => tr("Layer order"),
            Self::Rewet => tr("Rewet & lock"),
            Self::Sag => tr("Oil sag · incline"),
            Self::Uptake => tr("Ground uptake"),
            Self::Thixotropy => tr("Thixotropy"),
            Self::Curvature => tr("Curvature"),
            Self::Marangoni => tr("Marangoni"),
            Self::Shrinkage => tr("Shrinkage / restraint"),
            Self::SpecimenBending => tr("Specimen bending"),
            Self::DirectionalGloss => tr("Directional gloss"),
            Self::Settling => tr("Pigment settling"),
            Self::DryingSkin => tr("Drying skin"),
            Self::RimDeposit => tr("Evaporative rim"),
            Self::KendallPeel => tr("Flexible strip adhesion"),
            Self::CyanotypeCurve => tr("Cyanotype tonal response"),
            Self::LateralPaper => tr("Watercolor paper transport"),
            Self::PaperStrain => tr("Paper dimensional strain"),
            Self::ChannelEnergy => tr("Channel crack energy"),
            Self::Flocculation => tr("Pigment clusters"),
            Self::Counterflow => tr("Evaporation counterflow"),
            Self::ContactLine => tr("Contact-line geometry"),
            Self::MoistureCurl => tr("Through-thickness curl"),
            Self::Relaxation => tr("Stress relaxation"),
            Self::Wrinkling => tr("Wrinkle onset"),
            Self::CapillaryHysteresis => tr("Pore entry & history"),
            Self::SedimentEquilibrium => tr("Sediment equilibrium"),
            Self::RayleighParticles => tr("Rayleigh particle scattering"),
            Self::HarmonicLeveling => tr("Harmonic leveling"),
            Self::Hygroelastic => tr("Anisotropic moisture restraint"),
        }
    }
}
pub(crate) struct FilmPanel {
    page: Page,
    film: Film,
    indices: [f64; 2],
    one_way: [f64; 3],
    backing: [f64; 3],
    a: Film,
    b: Film,
    ground: [f64; 3],
    amount: [f64; 3],
    mosaic: f64,
    lift: f64,
    sag: SagPanel,
    uptake: UptakePanel,
    thixotropy: RheologyPanel,
    curvature: CurvaturePanel,
    marangoni: MarangoniPanel,
    shrinkage: ShrinkagePanel,
    specimen_bending: SpecimenBendingPanel,
    directional_gloss: DirectionalGlossPanel,
    angular_interface: AngularInterfacePanel,
    settling: SettlingPanel,
    drying_skin: DryingSkinPanel,
    rim_deposit: RimDepositPanel,
    kendall_peel: KendallPeelPanel,
    cyanotype_curve: CyanotypeCurvePanel,
    lateral_paper: LateralPaperPanel,
    paper_strain: PaperStrainPanel,
    channel_energy: ChannelEnergyPanel,
    flocculation: FlocculationPanel,
    counterflow: CounterflowPanel,
    contact_line: ContactLinePanel,
    moisture_curl: MoistureCurlPanel,
    relaxation: RelaxationPanel,
    wrinkling: WrinklingPanel,
    capillary_hysteresis: CapillaryHysteresisPanel,
    sediment_equilibrium: SedimentEquilibriumPanel,
    rayleigh_particles: RayleighParticlesPanel,
    harmonic_leveling: HarmonicLevelingPanel,
    hygroelastic: HygroelasticPanel,
    #[cfg(test)]
    targets: Vec<(Page, Rect)>,
    #[cfg(test)]
    virtual_reset_rect: Option<Rect>,
}
impl Default for FilmPanel {
    fn default() -> Self {
        Self {
            page: Page::Hiding,
            film: Film { coverage: 0.72, ..Default::default() },
            indices: [1., 1.5],
            one_way: [0.8, 0.4, 0.7],
            backing: [0.65, 0.20, 0.45],
            a: Film { absorption: [0.2, 1.8, 2.5], scattering: [0.8, 0.8, 0.8], thickness: 0.8, coverage: 1. },
            b: Film { absorption: [2., 0.45, 0.2], scattering: [0.4, 1.2, 1.4], thickness: 0.6, coverage: 1. },
            ground: [0.85; 3],
            amount: [4., 8., 5.],
            mosaic: 0.5,
            lift: 0.55,
            sag: SagPanel::default(),
            uptake: UptakePanel::default(),
            thixotropy: RheologyPanel::default(),
            curvature: CurvaturePanel::default(),
            marangoni: MarangoniPanel::default(),
            shrinkage: ShrinkagePanel::default(),
            specimen_bending: SpecimenBendingPanel::default(),
            directional_gloss: DirectionalGlossPanel::default(),
            angular_interface: AngularInterfacePanel::default(),
            settling: SettlingPanel::default(),
            drying_skin: DryingSkinPanel::default(),
            rim_deposit: RimDepositPanel::default(),
            kendall_peel: KendallPeelPanel::default(),
            cyanotype_curve: CyanotypeCurvePanel::default(),
            lateral_paper: LateralPaperPanel::default(),
            paper_strain: PaperStrainPanel::default(),
            channel_energy: ChannelEnergyPanel::default(),
            flocculation: FlocculationPanel::default(),
            counterflow: CounterflowPanel::default(),
            contact_line: ContactLinePanel::default(),
            moisture_curl: MoistureCurlPanel::default(),
            relaxation: RelaxationPanel::default(),
            wrinkling: WrinklingPanel::default(),
            capillary_hysteresis: CapillaryHysteresisPanel::default(),
            sediment_equilibrium: SedimentEquilibriumPanel::default(),
            rayleigh_particles: RayleighParticlesPanel::default(),
            harmonic_leveling: HarmonicLevelingPanel::default(),
            hygroelastic: HygroelasticPanel::default(),
            #[cfg(test)]
            targets: Vec::new(),
            #[cfg(test)]
            virtual_reset_rect: None,
        }
    }
}
impl FilmPanel {
    #[cfg(test)]
    pub(crate) fn fixture_shrinkage_evidence(
        &self,
    ) -> (lab::shrinkage::ComparisonInput, Result<lab::shrinkage::Comparison, lab::shrinkage::Error>) {
        self.shrinkage.evidence()
    }
    pub(crate) fn show(&mut self, ui: &mut Ui) {
        ui.heading(tr("Paint Film Lab"));
        ui.label(tr("Controlled hypothetical optical and virtual material studies, not measured artist pigments, actual film chemistry or a calibrated display. No changes to the painting."));
        #[cfg(test)]
        self.targets.clear();
        ui.horizontal_wrapped(|ui| {
            for page in Page::ALL {
                let response = ui.selectable_label(self.page == page, page.name());
                #[cfg(test)]
                self.targets.push((page, response.rect));
                if response.clicked() {
                    self.page = page;
                }
            }
            let reset = ui.button(tr("Reset virtual examples"));
            #[cfg(test)]
            {
                self.virtual_reset_rect = Some(reset.rect);
            }
            if reset.clicked() {
                let page = self.page;
                // The explicitly entered dimensional specimen is not a
                // virtual example. Only its own clear action removes it.
                let specimen = std::mem::take(&mut self.specimen_bending);
                let peel = std::mem::take(&mut self.kendall_peel);
                let tonal = std::mem::take(&mut self.cyanotype_curve);
                let paper_strain = std::mem::take(&mut self.paper_strain);
                *self = Self::default();
                self.page = page;
                self.specimen_bending = specimen;
                self.kendall_peel = peel;
                self.cyanotype_curve = tonal;
                self.paper_strain = paper_strain;
            }
        });
        ui.separator();
        match self.page {
            Page::Hiding => self.hiding(ui),
            Page::Interface => self.interface(ui),
            Page::Order => self.order(ui),
            Page::Rewet => self.rewet(ui),
            Page::Sag => self.sag.show(ui),
            Page::Uptake => self.uptake.show(ui),
            Page::Thixotropy => self.thixotropy.show(ui),
            Page::Curvature => self.curvature.show(ui),
            Page::Marangoni => self.marangoni.show(ui),
            Page::Shrinkage => self.shrinkage.show(ui),
            Page::SpecimenBending => self.specimen_bending.show(ui),
            Page::DirectionalGloss => self.directional_gloss.show(ui),
            Page::Settling => self.settling.show(ui),
            Page::DryingSkin => self.drying_skin.show(ui),
            Page::RimDeposit => self.rim_deposit.show(ui),
            Page::KendallPeel => self.kendall_peel.show(ui),
            Page::CyanotypeCurve => self.cyanotype_curve.show(ui),
            Page::LateralPaper => self.lateral_paper.show(ui),
            Page::PaperStrain => self.paper_strain.show(ui),
            Page::ChannelEnergy => self.channel_energy.show(ui),
            Page::Flocculation => self.flocculation.show(ui),
            Page::Counterflow => self.counterflow.show(ui),
            Page::ContactLine => self.contact_line.show(ui),
            Page::MoistureCurl => self.moisture_curl.show(ui),
            Page::Relaxation => self.relaxation.show(ui),
            Page::Wrinkling => self.wrinkling.show(ui),
            Page::CapillaryHysteresis => self.capillary_hysteresis.show(ui),
            Page::SedimentEquilibrium => self.sediment_equilibrium.show(ui),
            Page::RayleighParticles => self.rayleigh_particles.show(ui),
            Page::HarmonicLeveling => self.harmonic_leveling.show(ui),
            Page::Hygroelastic => self.hygroelastic.show(ui),
        }
    }
    fn hiding(&mut self, ui: &mut Ui) {
        ui.small(tr("A finite diffuse two-flux film on black/white backings. Optical transmission and geometric area coverage are separate variables."));
        film_knobs(ui, tr("Film"), &mut self.film, true);
        ui.separator();
        match lab::hiding_study(self.film) {
            Err(e) => error(ui, e),
            Ok(s) => {
                ui.horizontal_wrapped(|ui| {
                    swatch(ui, tr("Full film on black"), s.dark_full);
                    swatch(ui, tr("Full film on white"), s.light_full);
                    swatch(ui, tr("Area coverage / black"), s.dark_covered);
                    swatch(ui, tr("Area coverage / white"), s.light_covered);
                });
                ui.label(format!("{} {:.1}%", tr("Geometric coverage"), s.coverage * 100.));
                ratio_line(ui, tr("Full-film hiding ratio"), s.hiding_ratio_full, s.delta_y_full);
                ratio_line(ui, tr("With area coverage"), s.hiding_ratio_covered, s.delta_y_covered);
                ui.small(tr("Ratio = relative Y on black / Y on white; undefined if white-backed Y is zero. It is not universal opacity."));
                ui.separator();
                ui.label(tr("Isolated film energy split (per virtual band)"));
                for (name, band) in ["R", "G", "B"].into_iter().zip(s.bands) {
                    energy(ui, name, [band.reflectance, band.transmittance, band.absorption]);
                }
            }
        }
    }
    fn interface(&mut self, ui: &mut Ui) {
        ui.small(tr("A deliberately limited normal-incidence dielectric boundary with separate internal attenuation. No angular gloss, roughness, BRDF or real varnish prediction."));
        let [n1, n2] = &mut self.indices;
        ui.horizontal_wrapped(|ui| {
            scalar(ui, tr("Incident index"), n1, 1.0..=4., 0.01);
            scalar(ui, tr("Second index"), n2, 1.0..=4., 0.01);
        });
        triple(ui, tr("One-way internal transmission"), &mut self.one_way, 1., 0.01);
        triple(ui, tr("Opaque backing · linear terms"), &mut self.backing, 1., 0.01);
        match lab::interface_study(*n1, *n2, self.one_way, self.backing) {
            Err(e) => error(ui, e),
            Ok(s) => {
                ui.separator();
                ui.label(format!("{} {:.3}%", tr("Boundary reflectance at normal incidence"), 100. * s.f0));
                ui.horizontal_wrapped(|ui| {
                    swatch(ui, tr("Virtual backing"), self.backing);
                    swatch(ui, tr("Total reflected terms"), s.total);
                });
                numbers(ui, tr("Interface contribution"), s.surface);
                numbers(ui, tr("Body return contribution"), s.body);
                numbers(ui, tr("Unreturned terms"), s.loss);
                ui.small(tr("Contribution vectors are linear terms; the total swatch is their encoded display preview, not a surface measurement."));
            }
        }
        ui.separator();
        self.angular_interface.show(ui, self.indices);
    }
    fn order(&mut self, ui: &mut Ui) {
        ui.small(tr("Two full-coverage diffuse films on one identical opaque ground. Reverse layer order, then compare with an independent spatial patch average."));
        ui.collapsing(tr("Film A coefficients"), |ui| film_knobs(ui, "A", &mut self.a, false));
        ui.collapsing(tr("Film B coefficients"), |ui| film_knobs(ui, "B", &mut self.b, false));
        triple(ui, tr("Shared opaque ground · linear terms"), &mut self.ground, 1., 0.01);
        scalar(ui, tr("Separate patch area A"), &mut self.mosaic, 0.0..=1., 0.01);
        match lab::order_study(self.a, self.b, self.ground, self.mosaic) {
            Err(e) => error(ui, e),
            Ok(s) => {
                ui.separator();
                ui.horizontal_wrapped(|ui| {
                    swatch(ui, tr("A alone on ground"), s.a_over_ground);
                    swatch(ui, tr("B alone on ground"), s.b_over_ground);
                });
                ui.horizontal_wrapped(|ui| {
                    swatch(ui, tr("A above B"), s.a_over_b);
                    swatch(ui, tr("B above A"), s.b_over_a);
                    swatch(ui, tr("Separate-patch area average"), s.spatial_mix);
                });
                ui.label(format!("{} {:+.5}", tr("Y(A above B) − Y(B above A)"), s.delta_y_order));
                ui.label(format!(
                    "{} {:.1}% / {:.1}%",
                    tr("Area average A/B"),
                    100. * s.mosaic_fraction,
                    100. * (1. - s.mosaic_fraction)
                ));
                ui.small(tr("Patch averaging is an electronic linear-light area calculation, not intimate pigment mixing or a third layer order."));
            }
        }
    }
    fn rewet(&mut self, ui: &mut Ui) {
        ui.small(tr("A conserved virtual event ledger: dry into a re-dispersible deposit or a locked film; add water, then move a chosen fraction of the re-dispersible deposit into suspension. Not a real medium recipe or predicted drying time."));
        let [p, w, add] = &mut self.amount;
        scalar(ui, tr("Initial pigment amount"), p, 0.0..=lab::MAX_VIRTUAL_AMOUNT, 0.25);
        scalar(ui, tr("Initial water amount (>0)"), w, 0.01..=lab::MAX_VIRTUAL_AMOUNT, 0.25);
        scalar(ui, tr("Water added after drying"), add, 0.0..=lab::MAX_VIRTUAL_AMOUNT, 0.25);
        scalar(ui, tr("Fraction re-dispersed from available deposit"), &mut self.lift, 0.0..=1., 0.01);
        match lab::rewet_study(*p, *w, *add, self.lift) {
            Err(e) => error(ui, e),
            Ok(s) => {
                ui.separator();
                let max = (*p + (*w).max(*add)).max(1.);
                ui.small(tr("Bars share a single virtual amount scale; colors are category keys only."));
                medium_bar(ui, tr("Initial"), s.initial, max);
                ui.separator();
                medium_bar(ui, tr("Re-dispersible / dry"), s.rewettable_dry, max);
                medium_bar(ui, tr("Re-dispersible / water returned"), s.rewettable_after, max);
                ui.separator();
                medium_bar(ui, tr("Locked / dry"), s.locked_dry, max);
                medium_bar(ui, tr("Locked / water returned"), s.locked_after, max);
                ui.label(format!(
                    "{} {:.3} · {} {:.3}",
                    tr("Water evaporated"),
                    s.evaporated_water,
                    tr("Water supplied"),
                    s.supplied_water
                ));
                ui.label(format!("{} {:.1}%", tr("Requested re-dispersible fraction"), s.lift_fraction * 100.));
            }
        }
    }
}
fn error(ui: &mut Ui, e: LabError) {
    ui.label(e.to_string());
}
fn scalar(ui: &mut Ui, label: &str, v: &mut f64, range: std::ops::RangeInclusive<f64>, speed: f64) {
    ui.horizontal_wrapped(|ui| {
        ui.label(label);
        ui.add(egui::DragValue::new(v).range(range).speed(speed).max_decimals(4));
    });
}
fn triple(ui: &mut Ui, label: &str, v: &mut [f64; 3], maximum: f64, speed: f64) {
    ui.label(label);
    ui.horizontal_wrapped(|ui| {
        for (ch, x) in ["R", "G", "B"].into_iter().zip(v.iter_mut()) {
            ui.add(egui::DragValue::new(x).range(0.0..=maximum).speed(speed).prefix(format!("{ch} ")).max_decimals(4));
        }
    });
}
fn film_knobs(ui: &mut Ui, label: &str, film: &mut Film, coverage: bool) {
    ui.strong(label);
    triple(ui, tr("Illustrative absorption K"), &mut film.absorption, lab::MAX_COEFFICIENT, 0.05);
    triple(ui, tr("Illustrative scattering S"), &mut film.scattering, lab::MAX_COEFFICIENT, 0.05);
    scalar(ui, tr("Virtual thickness"), &mut film.thickness, 0.0..=lab::MAX_THICKNESS, 0.05);
    if coverage {
        scalar(ui, tr("Geometric coverage"), &mut film.coverage, 0.0..=1., 0.01);
    } else {
        ui.small(tr("Full coverage fixed for this ordered-film study."));
    }
}
fn swatch(ui: &mut Ui, label: &str, linear: [f64; 3]) {
    ui.vertical(|ui| {
        ui.label(label);
        match lab::srgb_hex(linear) {
            Ok(rgb) => {
                let [_, r, g, b] = rgb.to_be_bytes();
                let [lr, lg, lb] = linear;
                let (rect, _) =
                    ui.allocate_exact_size(vec2(ui.available_width().clamp(30., 112.), 54.), Sense::hover());
                ui.painter().rect_filled(rect, 3., Color32::from_rgb(r, g, b));
                ui.monospace(format!("#{rgb:06X}"));
                ui.small(format!("{lr:.3}, {lg:.3}, {lb:.3}"));
            }
            Err(e) => error(ui, e),
        }
    });
}
fn numbers(ui: &mut Ui, label: &str, [r, g, b]: [f64; 3]) {
    ui.label(format!("{label}: {r:.4}, {g:.4}, {b:.4}"));
}
fn ratio_line(ui: &mut Ui, label: &str, ratio: Option<f64>, delta: f64) {
    let ratio = ratio.map_or_else(|| tr("undefined").to_owned(), |x| format!("{x:.4}"));
    ui.label(format!("{label}: {ratio} · ΔY {delta:.4}"));
}
fn stacked(ui: &mut Ui, parts: &[(f64, Color32)], max: f64) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(1., 480.), 13.), Sense::hover());
    ui.painter().rect_filled(r, 2., ui.visuals().extreme_bg_color);
    let mut x = r.left();
    for &(f, c) in parts {
        let end = (x + r.width() * (f / max.max(1e-9)).clamp(0., 1.) as f32).min(r.right());
        ui.painter().rect_filled(Rect::from_min_max(pos2(x, r.top()), pos2(end, r.bottom())), 0., c);
        x = end;
    }
}
fn energy(ui: &mut Ui, name: &str, [r, t, a]: [f64; 3]) {
    ui.label(format!(
        "{name}: {} {:.3} · {} {:.3} · {} {:.3}",
        tr("Reflection"),
        r,
        tr("Transmission"),
        t,
        tr("Absorption"),
        a
    ));
    stacked(
        ui,
        &[
            (r, Color32::from_rgb(118, 187, 154)),
            (t, Color32::from_rgb(112, 160, 221)),
            (a, Color32::from_rgb(213, 139, 92)),
        ],
        1.,
    );
}
fn medium_bar(ui: &mut Ui, label: &str, m: MediumState, max: f64) {
    ui.strong(label);
    ui.label(format!(
        "{} {:.3} · {} {:.3} · {} {:.3} · {} {:.3} · {} {:.3}",
        tr("Water"),
        m.water,
        tr("Suspended"),
        m.suspended,
        tr("Deposited"),
        m.deposited,
        tr("Locked"),
        m.locked,
        tr("Total pigment"),
        m.pigment()
    ));
    stacked(
        ui,
        &[
            (m.water, Color32::from_rgb(112, 160, 221)),
            (m.suspended, Color32::from_rgb(118, 187, 154)),
            (m.deposited, Color32::from_rgb(213, 165, 94)),
            (m.locked, Color32::from_rgb(143, 120, 185)),
        ],
        max,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn scientific_film_panel_native_selection_and_distinct_studies() {
        let mut panel = FilmPanel::default();
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(egui::Pos2::ZERO, vec2(820., 1100.));
        let mut time = 0.;
        let mut run = |panel: &mut FilmPanel, events: Vec<egui::Event>| {
            time += 1. / 60.;
            let mut output = ctx.run_ui(
                egui::RawInput { screen_rect: Some(rect), time: Some(time), events, ..Default::default() },
                |ui| panel.show(ui),
            );
            output.textures_delta.clear();
            output
        };
        let before = panel.film;
        let uptake_before = panel.uptake.evidence();
        let rheology_before = panel.thixotropy.evidence();
        let channel_before = panel.channel_energy.evidence();
        assert!(channel_before.is_some());
        let population_before = panel.flocculation.evidence().clone();
        let counterflow_before = panel.counterflow.evidence();
        let contact_line_before = panel.contact_line.evidence();
        let moisture_curl_before = panel.moisture_curl.evidence();
        let relaxation_before = panel.relaxation.evidence();
        let wrinkling_before = panel.wrinkling.evidence();
        let capillary_hysteresis_before = panel.capillary_hysteresis.evidence();
        let sediment_equilibrium_before = panel.sediment_equilibrium.evidence();
        let rayleigh_particles_before = panel.rayleigh_particles.evidence();
        let harmonic_leveling_before = panel.harmonic_leveling.evidence();
        let hygroelastic_before = panel.hygroelastic.evidence();
        let curvature_before = panel.curvature.evidence();
        assert!(curvature_before.is_some());
        let marangoni_before = panel.marangoni.evidence();
        let shrinkage_before = panel.shrinkage.evidence();
        let specimen_before = panel.specimen_bending.evidence();
        let gloss_before = panel.directional_gloss.evidence();
        let _ = run(&mut panel, vec![]);
        let output = run(&mut panel, vec![]);
        assert!(!output.shapes.is_empty());
        let hiding = lab::hiding_study(panel.film).unwrap();
        assert_ne!(hiding.dark_full, hiding.dark_covered);
        for target in [
            Page::Order,
            Page::Interface,
            Page::Rewet,
            Page::Sag,
            Page::Uptake,
            Page::Thixotropy,
            Page::Curvature,
            Page::Marangoni,
            Page::Shrinkage,
            Page::SpecimenBending,
            Page::DirectionalGloss,
            Page::Flocculation,
            Page::ChannelEnergy,
            Page::Counterflow,
            Page::ContactLine,
            Page::Hygroelastic,
            Page::MoistureCurl,
            Page::Relaxation,
            Page::Wrinkling,
            Page::CapillaryHysteresis,
            Page::SedimentEquilibrium,
            Page::RayleighParticles,
            Page::HarmonicLeveling,
            Page::Hiding,
        ] {
            let p = panel.targets.iter().find(|(page, _)| *page == target).unwrap().1.center();
            let pointer = |pressed| egui::Event::PointerButton {
                pos: p,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            let _ = run(&mut panel, vec![egui::Event::PointerMoved(p)]);
            let _ = run(&mut panel, vec![pointer(true)]);
            let output = run(&mut panel, vec![pointer(false)]);
            assert!(!output.shapes.is_empty());
            assert_eq!(panel.page, target);
            assert_eq!(panel.film, before, "navigation does not rewrite virtual sample");
            assert_eq!(
                panel.moisture_curl.evidence(),
                moisture_curl_before,
                "navigation does not evaluate curl geometry"
            );
            assert_eq!(panel.relaxation.evidence(), relaxation_before, "navigation does not evaluate stress histories");
            assert_eq!(panel.wrinkling.evidence(), wrinkling_before, "navigation does not evaluate wrinkle onset");
            assert_eq!(
                panel.capillary_hysteresis.evidence(),
                capillary_hysteresis_before,
                "navigation does not evaluate pore histories"
            );
            assert_eq!(
                panel.sediment_equilibrium.evidence(),
                sediment_equilibrium_before,
                "navigation does not evaluate sediment equilibrium"
            );
            assert_eq!(
                panel.rayleigh_particles.evidence(),
                rayleigh_particles_before,
                "navigation does not evaluate Rayleigh particles"
            );
            assert_eq!(
                panel.harmonic_leveling.evidence(),
                harmonic_leveling_before,
                "navigation does not evaluate harmonic leveling"
            );
            assert_eq!(
                panel.hygroelastic.evidence(),
                hygroelastic_before,
                "navigation does not evaluate anisotropic restraint"
            );
            assert_eq!(panel.contact_line.evidence(), contact_line_before, "navigation does not evaluate cap geometry");
            assert_eq!(
                panel.counterflow.evidence(),
                counterflow_before,
                "navigation does not evaluate the counterflow ledger"
            );
            assert_eq!(
                panel.channel_energy.evidence(),
                channel_before,
                "navigation does not evaluate channel fracture energy"
            );
            assert_eq!(panel.flocculation.evidence(), &population_before, "navigation does not advance cluster events");
            assert_eq!(
                panel.uptake.evidence(),
                uptake_before,
                "navigation does not advance or reset the virtual uptake trials"
            );
            assert_eq!(
                panel.thixotropy.evidence(),
                rheology_before,
                "navigation does not shear or age the virtual rheology sample"
            );
            assert_eq!(
                panel.curvature.evidence(),
                curvature_before,
                "navigation does not advance or reconfigure the detached curvature sample"
            );
            assert_eq!(
                panel.marangoni.evidence(),
                marangoni_before,
                "navigation does not advance or reconfigure the detached surface tracer study"
            );
            assert_eq!(
                panel.shrinkage.evidence(),
                shrinkage_before,
                "navigation does not reconfigure the detached elastic film"
            );
            assert_eq!(
                panel.specimen_bending.evidence(),
                specimen_before,
                "navigation does not fill or calculate a specimen"
            );
            assert_eq!(
                panel.directional_gloss.evidence(),
                gloss_before,
                "navigation does not edit a directional gloss study"
            );
        }
        let s = lab::order_study(panel.a, panel.b, panel.ground, panel.mosaic).unwrap();
        assert_ne!(s.a_over_b, s.b_over_a);
        assert_ne!(s.spatial_mix, s.a_over_b);
        let r = lab::rewet_study(4., 8., 5., 0.55).unwrap();
        assert_eq!(r.rewettable_after.pigment(), r.locked_after.pigment());
        assert!(r.rewettable_after.suspended > r.locked_after.suspended);
    }

    #[test]
    fn native_film_angular_polarization_opt_in_brewster_critical_and_independent_body_budget() {
        use lab::fresnel_polarization::{self as polar, Incident, Input};
        let mut panel = FilmPanel::default();
        let ctx = egui::Context::default();
        crate::look::install_fonts(&ctx);
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(1200., 2000.));
        let mut time = 0.;
        let mut frame = |p: &mut FilmPanel, events: Vec<egui::Event>| {
            time += 1. / 60.;
            let mut out = ctx.run_ui(
                egui::RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() },
                |ui| p.show(ui),
            );
            out.textures_delta.clear();
        };
        let click = |p: &mut FilmPanel, at: egui::Pos2, frame: &mut dyn FnMut(&mut FilmPanel, Vec<egui::Event>)| {
            assert!(screen.contains(at));
            frame(p, vec![egui::Event::PointerMoved(at)]);
            for pressed in [true, false] {
                frame(
                    p,
                    vec![
                        egui::Event::PointerMoved(at),
                        egui::Event::PointerButton {
                            pos: at,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: Default::default(),
                        },
                    ],
                );
            }
            frame(p, vec![]);
        };
        let page = |p: &mut FilmPanel, target: Page, frame: &mut dyn FnMut(&mut FilmPanel, Vec<egui::Event>)| {
            frame(p, vec![]);
            let at = p.targets.iter().find(|(page, _)| *page == target).unwrap().1.center();
            click(p, at, frame);
            assert_eq!(p.page, target);
        };
        let button = |p: &mut FilmPanel, i: usize, frame: &mut dyn FnMut(&mut FilmPanel, Vec<egui::Event>)| {
            let at = p.angular_interface.button_rect(i).unwrap().center();
            click(p, at, frame);
        };
        frame(&mut panel, vec![]);
        let before = (panel.film, panel.one_way, panel.backing, panel.a, panel.b, panel.ground);
        let normal = lab::interface_study(1., 1.5, panel.one_way, panel.backing).unwrap();
        page(&mut panel, Page::Interface, &mut frame);
        assert_eq!(panel.angular_interface.evidence(panel.indices), (Input::default(), None, 0));
        button(&mut panel, 0, &mut frame);
        button(&mut panel, 1, &mut frame);
        button(&mut panel, 4, &mut frame);
        button(&mut panel, 8, &mut frame);
        let (input, observed, count) = panel.angular_interface.evidence(panel.indices);
        assert_eq!((input.incidence, input.incident, input.analyzer), (0., Incident::S, 90.));
        assert_eq!(count, 1);
        let observed = observed.unwrap();
        assert_eq!(observed.boundary.reflected, [normal.f0; 2]);
        assert!((observed.analyzer_pair[0] - 0.24).abs() < 2e-12);
        assert!((observed.analyzer_pair[1] - 0.28).abs() < 2e-12);
        assert_eq!(lab::interface_study(1., 1.5, panel.one_way, panel.backing).unwrap(), normal);
        // Use the same parent-owned indices in the opposite direction.
        panel.indices = [1.5, 1.];
        frame(&mut panel, vec![]);
        button(&mut panel, 2, &mut frame);
        button(&mut panel, 5, &mut frame);
        let (input, observed, count) = panel.angular_interface.evidence(panel.indices);
        assert_eq!(input.incidence, polar::angles(panel.indices).unwrap().brewster.unwrap());
        assert_eq!(input.incident, Incident::P);
        assert_eq!(observed.unwrap().specular, [0., 0.]);
        assert_eq!(count, 2);
        button(&mut panel, 3, &mut frame);
        let (input, observed, count) = panel.angular_interface.evidence(panel.indices);
        assert_eq!(input.incidence, polar::angles(panel.indices).unwrap().critical.unwrap());
        let observed = observed.unwrap();
        assert!(observed.boundary.critical_or_beyond);
        assert_eq!(observed.analyzer_pair, [1., 0.]);
        assert_eq!(observed.escaped_return, 0.);
        assert_eq!(count, 2);
        let selected = panel.angular_interface.evidence(panel.indices);
        page(&mut panel, Page::Hiding, &mut frame);
        page(&mut panel, Page::Interface, &mut frame);
        assert_eq!(panel.angular_interface.evidence(panel.indices), selected);
        assert_eq!((panel.film, panel.one_way, panel.backing, panel.a, panel.b, panel.ground), before);
        button(&mut panel, 0, &mut frame);
        assert!(panel.angular_interface.evidence(panel.indices).1.is_none());
        let reset = panel.virtual_reset_rect.unwrap().center();
        click(&mut panel, reset, &mut frame);
        assert_eq!(panel.angular_interface.evidence(panel.indices), (Input::default(), None, 0));
        assert_eq!(panel.indices, [1., 1.5]);
    }

    #[test]
    fn native_film_panel_specimen_receipt_survives_navigation_and_virtual_examples_reset() {
        let mut panel = FilmPanel::default();
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(egui::Pos2::ZERO, vec2(1100., 1700.));
        let mut time = 0.;
        let mut frame = |p: &mut FilmPanel, events: Vec<egui::Event>| {
            time += 1. / 60.;
            let mut out = ctx.run_ui(
                egui::RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() },
                |ui| p.show(ui),
            );
            out.textures_delta.clear();
            assert!(!out.shapes.is_empty());
        };
        let click = |p: &mut FilmPanel, at: egui::Pos2, frame: &mut dyn FnMut(&mut FilmPanel, Vec<egui::Event>)| {
            assert!(screen.contains(at));
            let pointer = |pressed| {
                vec![
                    egui::Event::PointerMoved(at),
                    egui::Event::PointerButton {
                        pos: at,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: Default::default(),
                    },
                ]
            };
            frame(p, pointer(true));
            frame(p, pointer(false));
            frame(p, vec![]);
        };
        let page = |p: &mut FilmPanel, target: Page, frame: &mut dyn FnMut(&mut FilmPanel, Vec<egui::Event>)| {
            frame(p, vec![]);
            let at = p.targets.iter().find(|(page, _)| *page == target).unwrap().1.center();
            click(p, at, frame);
            assert_eq!(p.page, target);
        };
        frame(&mut panel, vec![]);
        let blank = panel.specimen_bending.evidence();
        page(&mut panel, Page::SpecimenBending, &mut frame);
        assert_eq!(panel.specimen_bending.evidence(), blank);
        let at = panel.specimen_bending.button_rect(0).unwrap().center();
        click(&mut panel, at, &mut frame);
        let at = panel.specimen_bending.button_rect(2).unwrap().center();
        click(&mut panel, at, &mut frame);
        let calculated = panel.specimen_bending.evidence();
        assert!(calculated.1.is_some());
        assert_ne!(calculated, blank);
        let initial_gloss = panel.directional_gloss.evidence();
        page(&mut panel, Page::DirectionalGloss, &mut frame);
        let at = panel.directional_gloss.button_rect(0).unwrap().center();
        click(&mut panel, at, &mut frame);
        assert_ne!(panel.directional_gloss.evidence(), initial_gloss);
        assert_eq!(panel.specimen_bending.evidence(), calculated);
        let initial_settling = panel.settling.evidence();
        page(&mut panel, Page::Settling, &mut frame);
        let at = panel.settling.button_rect(1).unwrap().center();
        click(&mut panel, at, &mut frame);
        let settled = panel.settling.evidence();
        assert_ne!(settled, initial_settling);
        assert_eq!(panel.specimen_bending.evidence(), calculated);
        let drying_before = panel.drying_skin.evidence();
        page(&mut panel, Page::DryingSkin, &mut frame);
        let at = panel.drying_skin.button_rect(1).unwrap().center();
        click(&mut panel, at, &mut frame);
        let drying_after = panel.drying_skin.evidence();
        assert_ne!(drying_after, drying_before);
        assert_eq!(panel.settling.evidence(), settled);
        let rim_before = panel.rim_deposit.evidence();
        page(&mut panel, Page::RimDeposit, &mut frame);
        let at = panel.rim_deposit.button_rect(1).unwrap().center();
        click(&mut panel, at, &mut frame);
        let rim_after = panel.rim_deposit.evidence();
        assert_ne!(rim_after, rim_before);
        assert_eq!(panel.drying_skin.evidence(), drying_after);
        let peel_before = panel.kendall_peel.evidence();
        page(&mut panel, Page::KendallPeel, &mut frame);
        let at = panel.kendall_peel.button_rect(0).unwrap().center();
        click(&mut panel, at, &mut frame);
        let at = panel.kendall_peel.button_rect(2).unwrap().center();
        click(&mut panel, at, &mut frame);
        let peel_after = panel.kendall_peel.evidence();
        assert_ne!(peel_after, peel_before);
        assert!(peel_after.1.is_some());
        let tonal_before = panel.cyanotype_curve.evidence();
        page(&mut panel, Page::CyanotypeCurve, &mut frame);
        let at = panel.cyanotype_curve.button_rect(0).unwrap().center();
        click(&mut panel, at, &mut frame);
        let at = panel.cyanotype_curve.button_rect(2).unwrap().center();
        click(&mut panel, at, &mut frame);
        let tonal_after = panel.cyanotype_curve.evidence();
        assert_ne!(tonal_after, tonal_before);
        assert!(tonal_after.1.is_some());
        let paper_before = panel.lateral_paper.evidence();
        page(&mut panel, Page::LateralPaper, &mut frame);
        let at = panel.lateral_paper.button_rect(1).unwrap().center();
        click(&mut panel, at, &mut frame);
        let paper_after = panel.lateral_paper.evidence();
        assert_ne!(paper_after, paper_before);
        assert_eq!(paper_after.pulses(), 1);
        assert_eq!(panel.cyanotype_curve.evidence(), tonal_after);
        let strain_before = panel.paper_strain.evidence();
        page(&mut panel, Page::PaperStrain, &mut frame);
        let at = panel.paper_strain.button_rect(0).unwrap().center();
        click(&mut panel, at, &mut frame);
        let at = panel.paper_strain.button_rect(2).unwrap().center();
        click(&mut panel, at, &mut frame);
        let strain_after = panel.paper_strain.evidence();
        assert_ne!(strain_after, strain_before);
        assert!(strain_after.1.is_some());
        assert_eq!(panel.lateral_paper.evidence(), paper_after);
        page(&mut panel, Page::Hiding, &mut frame);
        assert_eq!(panel.paper_strain.evidence(), strain_after);
        assert_eq!(panel.lateral_paper.evidence(), paper_after);
        assert_eq!(panel.cyanotype_curve.evidence(), tonal_after);
        assert_eq!(panel.kendall_peel.evidence(), peel_after);
        assert_eq!(panel.rim_deposit.evidence(), rim_after);
        assert_eq!(panel.drying_skin.evidence(), drying_after);
        assert_eq!(panel.settling.evidence(), settled);
        assert_eq!(panel.specimen_bending.evidence(), calculated);
        panel.film.coverage = 0.31;
        frame(&mut panel, vec![]);
        let at = panel.virtual_reset_rect.unwrap().center();
        click(&mut panel, at, &mut frame);
        assert_eq!(panel.film, FilmPanel::default().film);
        assert_eq!(
            panel.directional_gloss.evidence(),
            initial_gloss,
            "virtual directional study resets with other virtual examples"
        );
        assert_eq!(panel.settling.evidence(), initial_settling, "virtual storage study resets with other examples");
        assert_eq!(panel.drying_skin.evidence(), drying_before, "detached drying resets with other examples");
        assert_eq!(panel.rim_deposit.evidence(), rim_before, "detached rim study resets with other examples");
        assert_eq!(panel.lateral_paper.evidence(), paper_before, "detached paper resets with other virtual examples");
        assert_eq!(
            panel.paper_strain.evidence(),
            strain_after,
            "virtual-example reset is not dimensional paper input clear"
        );
        assert_eq!(panel.kendall_peel.evidence(), peel_after, "virtual-example reset is not dimensional peel clear");
        assert_eq!(
            panel.cyanotype_curve.evidence(),
            tonal_after,
            "virtual-example reset is not local tonal study clear"
        );
        assert_eq!(panel.specimen_bending.evidence(), calculated, "virtual-example reset is not specimen clear");
        page(&mut panel, Page::SpecimenBending, &mut frame);
        assert_eq!(panel.specimen_bending.evidence(), calculated);
        let at = panel.specimen_bending.button_rect(1).unwrap().center();
        click(&mut panel, at, &mut frame);
        assert_eq!(panel.specimen_bending.evidence(), blank);
    }
}
