//! Explicit material-painting controls. No document mutation from selecting a
//! draft or opening this panel; native session admission and commit own it.
use crate::oil_curing_panel::{BoundaryExchangeDraft, CuringPanel};
use egui::{ComboBox, Ui};
use menrva_core::{
    CanvasSession,
    oil_curing::{self as chemistry, Medium, OilFamily},
    spectral_palette::Palette,
    tr,
    wet_material::{CureSettings, WetBristle, WetPigment, WetReceipt, WetSettings},
};
use std::sync::Arc;

#[cfg(test)]
mod draft_mode_tests;
#[cfg(test)]
mod receipt_tests;
mod strata_study;

pub(crate) struct WetMaterialPanel {
    draft: WetSettings,
    notice: Option<(String, bool)>,
    bound: bool,
    chronological: bool,
    cure: CureSettings,
    initialized: bool,
    temperature: f64,
    humidity: f64,
    oxygen: f64,
    boundary: BoundaryExchangeDraft,
    ticks: u32,
    #[cfg(test)]
    climate_rects: [Option<egui::Rect>; 3],
    study_id: u16,
    strata: strata_study::Panel,
}
impl Default for WetMaterialPanel {
    fn default() -> Self {
        Self {
            draft: WetSettings::default(),
            notice: None,
            bound: false,
            chronological: false,
            cure: CureSettings::default(),
            initialized: false,
            temperature: 20.,
            humidity: 0.5,
            oxygen: 1.,
            boundary: BoundaryExchangeDraft::default(),
            ticks: 8,
            #[cfg(test)]
            climate_rects: [None; 3],
            study_id: 1,
            strata: Default::default(),
        }
    }
}
impl WetMaterialPanel {
    fn effective_age_draft(&self) -> bool {
        self.bound && self.chronological
    }
    fn clear_age_flow_draft(&mut self) {
        self.draft.drag = 0;
        self.draft.leveling = 0;
        self.draft.pressure_squeeze = 0;
        self.draft.volatile_gradient_drag = 0;
    }
    fn activation_draft(&self) -> WetSettings {
        if self.effective_age_draft() {
            self.draft
        } else {
            // A hidden chronological choice is not admitted into a legacy
            // or palette-only owner. Keep the editable draft independent.
            WetSettings { volatile_gradient_drag: 0, ..self.draft }
        }
    }
    /// Both mode bits matter. The hidden chronological choice is retained
    /// while full spectral material is disabled, but does not make legacy
    /// transport chronological. Initialize each effective entry just once,
    /// not each redraw or each individual checkbox change.
    fn select_draft_mode(&mut self, bound: bool, chronological: bool) {
        let was_age = self.effective_age_draft();
        self.bound = bound;
        self.chronological = chronological;
        if !was_age && self.effective_age_draft() {
            self.clear_age_flow_draft();
        }
    }
    fn initialize_draft(&mut self, bound: bool, active: Option<WetSettings>, cure: Option<CureSettings>) {
        if self.initialized {
            return;
        }
        self.initialized = true;
        self.select_draft_mode(bound, cure.is_some());
        // Explicitly adopted active native settings are already admitted
        // and may have deliberately enabled age-preserving flow. The
        // entry defaults must never replace this actual active recipe.
        if let Some(s) = active {
            self.draft = s;
        }
        if let Some(c) = cure {
            self.cure = c;
        }
    }
    fn oil_study(&mut self, ui: &mut Ui) {
        use menrva_core::oil_studio::{self, FAMILIES, PRESETS};
        ui.collapsing(tr("Oil Studio material studies"),|ui|{
            ui.small(tr("Choose an original catalogue study, independent of the current editable RGB brush. This only sets draft virtual transport controls."));
            let mut family=oil_studio::preset(self.study_id).map_or(0,|p|p.family);
            let prior=family;
            ComboBox::from_id_salt("wet oil study family")
                .selected_text(FAMILIES.get(family).map_or("",|f|f.name)).show_ui(ui,|ui|{
                    for (i,f) in FAMILIES.iter().enumerate(){ui.selectable_value(&mut family,i,f.name);}
                });
            if family!=prior && let Some(first)=PRESETS.iter().find(|p|p.family==family){self.study_id=first.id;}
            let label=|p:&oil_studio::OilPreset|format!("{} · {}",p.key(),p.name);
            ComboBox::from_id_salt("wet oil study id")
                .selected_text(oil_studio::preset(self.study_id).map_or_else(String::new,label))
                .show_ui(ui,|ui|{
                    for p in PRESETS.iter().filter(|p|p.family==family){
                        ui.selectable_value(&mut self.study_id,p.id,label(p));
                    }
                });
            let chronological=self.effective_age_draft();
            let mapped=if chronological{self.draft.with_oil_study_aged_flow(self.study_id)}
                else{self.draft.with_oil_study(self.study_id,false)};
            if let Some(mapped)=mapped{
                ui.label(format!("{} {} · {} {} · {} {}",
                    tr("Load"),mapped.stroke_load,tr("Deposit"),mapped.deposit,tr("Pickup"),mapped.pickup));
                ui.label(format!("{} {} · {} {}",
                    tr("Viscosity"),mapped.viscosity,tr("Leveling"),mapped.leveling));
                if chronological{
                    ui.small(tr("This native age-preserving flow route also applies the mapped leveling control. Existing directional drag remains separately editable."));
                }
                ui.small(tr("Adhesion, setting mobility and transmission hints are not applied. The selected pigment, binder, bristle and optical sources are preserved."));
                if ui.button(tr("Use material study as draft")).clicked(){
                    self.draft=mapped;
                    self.notice=Some((tr("Material study copied to editable draft. Activate to use it; no painting or brush change yet.").to_owned(),false));
                }
            }
        });
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut Ui,
        session: &CanvasSession,
        curing: &CuringPanel,
        prepared: Option<Arc<Palette>>,
    ) {
        let current = session.bound_wet_material_info();
        let active_palette = session.wet_prepared_palette();
        if !self.initialized {
            self.initialize_draft(
                active_palette.is_some(),
                session.wet_material_settings(),
                session.wet_cure_settings(),
            );
        }
        // The retained layer, not the current Pigment Lab draft, owns identity.
        if let Some(info) = &current {
            self.select_draft_mode(true, info.aged);
        }
        let palette = current.as_ref().map(|i| i.palette.clone()).or(prepared).or_else(|| active_palette.clone());
        ui.heading(tr("Wet Material"));
        ui.label(tr("Paint on a blank built-in sRGB layer with explicit finite pigment and binder stock. Separate native owners provide illustrative three-band or 81-band spectral projection. Contact and mobile/fixed quantities are retained."));
        ui.small(tr("Bounded first native edition: up to 1024 × 1024 pixels, compact strokes with a maximum 48-pixel nominal brush diameter, committed on pen lift. No selection or symmetry. Existing RGB layers are never retroactively reclassified."));
        self.strata.show(ui, session);
        if let Some(active) = session.wet_material_settings() {
            ui.strong(format!(
                "{} · {} / {}",
                tr("Active"),
                slot_label(active.material, active_palette.as_deref()),
                active.bristle.label()
            ));
            ui.label(if active.continuous_contact {
                tr("Continuous contact active")
            } else {
                tr("Cached contact active")
            });
            if active.ribbon_strain > 0 {
                ui.small(format!("{}: {}", tr("Compliant ribbon strain active"), active.ribbon_strain));
            }
            if active.bundle_cohesion > 0 {
                ui.small(format!("{}: {}", tr("Paired bristle cohesion (virtual)"), active.bundle_cohesion));
            }
            if active.bristle_drag_guidance > 0 {
                ui.small(format!("{}: {}", tr("Bristle-guided drag (virtual)"), active.bristle_drag_guidance));
                if active.drag == 0 {
                    ui.small(tr("Bristle guidance is inactive while directional drag is zero."));
                }
            }
            if active.native_paper_contact {
                ui.small(tr("Native paper contact active"));
            }
            if active.pressure_paper_reach {
                ui.small(tr("Pressure-sensitive paper reach active"));
            }
            if active.relief_contact > 0 {
                ui.small(format!("{}: {}", tr("Relief-skimming contact active"), active.relief_contact));
            }
            if active.pigment_crowding > 0 {
                ui.small(format!("{}: {}", tr("Pigment crowding (virtual)"), active.pigment_crowding));
            }
            if active.film_depth_flow > 0 {
                ui.small(format!("{}: {}", tr("Mobile-film depth response (virtual)"), active.film_depth_flow));
            }
            if active.pressure_squeeze > 0 {
                ui.small(format!("{}: {}", tr("Pressure squeeze (virtual)"), active.pressure_squeeze));
            }
            if active.volatile_gradient_drag != 0 {
                ui.small(format!("{}: {}", tr("Volatile-gradient flow (virtual)"), active.volatile_gradient_drag));
            }
            if ui.button(tr("Use active settings as draft")).clicked() {
                self.draft = active;
                if let Some(cure) = session.wet_cure_settings() {
                    self.cure = cure;
                }
            }
        } else {
            ui.weak(tr("Currently inactive"));
        }
        ui.separator();
        let mut bound = self.bound;
        let mut chronological = self.chronological;
        ui.horizontal_wrapped(|ui| {
            ui.add_enabled_ui(current.is_none(), |ui| {
                ui.checkbox(&mut bound, tr("Full spectral material"));
                ui.add_enabled_ui(bound, |ui| {
                    ui.checkbox(&mut chronological, tr("Track chronological curing"));
                });
            });
            if current.is_some() {
                ui.weak(tr("Retained layer identity and age mode are locked"));
            }
        });
        // Apply the final effective checkbox state before catalogue mapping
        // or transport controls can be edited during this same frame.
        self.select_draft_mode(bound, chronological);
        if self.bound {
            if let Some(p) = &palette {
                ui.small(format!("{}: {}…", tr("Exact palette"), &p.id().hex()[..16]));
                ui.small(tr("The four exact source spectra and reference tables live in the saved material. Applying a new Pigment Lab draft never rebinds existing paint."));
            } else {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    tr("Prepare an immutable four-slot palette in Pigment Lab first."),
                );
            }
        } else {
            ui.small(tr("Legacy material uses three illustrative optical bands."));
        }
        let display_palette = if self.bound { palette.as_deref() } else { None };
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Pigment"));
            ComboBox::from_id_salt("wet pigment")
                .selected_text(slot_label(self.draft.material, display_palette))
                .show_ui(ui, |ui| {
                    for p in WetPigment::ALL {
                        ui.selectable_value(&mut self.draft.material, p, slot_label(p, display_palette));
                    }
                });
            ui.label(tr("Bristle"));
            ComboBox::from_id_salt("wet bristle").selected_text(self.draft.bristle.label()).show_ui(ui, |ui| {
                for b in WetBristle::ALL {
                    ui.selectable_value(&mut self.draft.bristle, b, b.label());
                }
            });
        });
        self.oil_study(ui);
        ui.strong(tr("Finite brush charge"));
        ui.horizontal_wrapped(|ui| {
            for (name, load) in
                [(tr("Start empty"), 0), (tr("Light"), 100_000), (tr("Body"), 350_000), (tr("Impasto"), 850_000)]
            {
                if ui.button(name).clicked() {
                    self.draft.stroke_load = load;
                }
            }
        });
        ui.add(
            egui::Slider::new(&mut self.draft.stroke_load, 0..=8_388_608)
                .logarithmic(true)
                .text(tr("Load (virtual units)")),
        );
        ui.small(tr("Each stroke introduces only its chosen finite charge. Start empty adds no fresh stock; it does not disable Deposit. A later dab can redeposit mobile paint picked up earlier in the stroke. Remaining stock is returned on lift."));
        control(ui, &mut self.draft.binder_share, tr("Binder share"));
        ui.strong(tr("Transport and contact"));
        ui.checkbox(&mut self.draft.continuous_contact, tr("Continuous bristle contact"));
        if !self.draft.continuous_contact {
            self.draft.ribbon_strain = 0;
            self.draft.bundle_cohesion = 0;
            self.draft.bristle_drag_guidance = 0;
            self.draft.pressure_squeeze = 0;
            self.draft.relief_contact = 0;
        }
        ui.add_enabled_ui(self.draft.continuous_contact, |ui| {
            control(ui, &mut self.draft.ribbon_strain, tr("Compliant ribbon strain"));
            control(ui, &mut self.draft.bundle_cohesion, tr("Paired bristle cohesion (virtual)"));
        });
        if self.draft.ribbon_strain > 0 {
            ui.small(tr("Bristle contact stretches along real motion, narrows across it, remembers turns and relaxes if motion settles. Zero keeps the original analytic footprint. This virtual geometry is not measured bristle mechanics or extra opacity."));
        }
        if self.draft.bundle_cohesion > 0 {
            ui.small(tr("Draws active paired contact centers closer together, even at rest. This reduces their separation before the existing footprint limit; no extra lobes, opacity or stock are added. The virtual setting does not infer liquid volume, capillary forces or measured clumping from your paint."));
        }
        ui.checkbox(&mut self.draft.native_paper_contact, tr("Use active paper tooth for material contact"));
        let reach_available = self.draft.continuous_contact && self.draft.native_paper_contact;
        if !reach_available {
            self.draft.pressure_paper_reach = false;
        }
        ui.add_enabled(
            reach_available,
            egui::Checkbox::new(&mut self.draft.pressure_paper_reach, tr("Pressure-sensitive paper reach")),
        );
        ui.small(tr("Uses the current native paper grain with its real scale, strength and tooth on pen down. This gates contact; it is not absorption. Leveling remains a separate material process."));
        if !reach_available {
            ui.small(tr(
                "Pressure-sensitive paper reach requires both continuous bristle contact and active paper tooth.",
            ));
        } else if self.draft.pressure_paper_reach {
            ui.small(tr("The settled bristle load reaches deeper into the paper tooth as it increases. This is virtual contact geometry, not calibrated force, paper absorption or additional opacity."));
        }
        if self.draft.native_paper_contact && !session.wet_native_paper_available() {
            ui.colored_label(
                ui.visuals().warn_fg_color,
                tr("Choose a valid native Paper plugin source before applying this draft."),
            );
        }
        ui.add_enabled_ui(self.draft.continuous_contact, |ui| {
            control(ui, &mut self.draft.relief_contact, tr("Relief-skimming contact (virtual)"));
        });
        ui.small(tr("At low settled load, stronger skimming preferentially contacts higher existing material in the actual pre-stroke relief. It requires continuous bristles, includes mobile and fixed height, and is independent of paper tooth. Full load or zero strength retains prior contact; the relief is frozen within a stroke. No measured penetration or extra paint is inferred."));
        ui.small(tr("Optional 24-bundle analytic footprint: fixed ferrule orientation with causal tilt and drag, instead of the cached tip bank. Actual pressure and finite stock are applied once."));
        control(ui, &mut self.draft.mobility, tr("Mobility"));
        control(ui, &mut self.draft.viscosity, tr("Viscosity"));
        control(ui, &mut self.draft.pigment_crowding, tr("Pigment crowding (virtual)"));
        ui.small(tr("Optional local flow and pickup resistance from the actual stored mobile pigment-to-binder proportion. Stronger crowding retains pigment-rich material while binder-rich material responds more readily. Fixed paint, fresh deposition, and chemical age remain independent. Zero retains the original response. This is not a measured viscosity or pigment volume concentration."));
        control(ui, &mut self.draft.drag, tr("Directional drag"));
        ui.add_enabled_ui(self.draft.continuous_contact, |ui| {
            control(ui, &mut self.draft.bristle_drag_guidance, tr("Bristle-guided drag (virtual)"));
        });
        if self.draft.bristle_drag_guidance > 0 {
            ui.small(tr("Guides existing directional drag toward the final deformed contact ellipses, not a fixed brush angle. The same signed cardinal budget is shared; no directional motion from stationary touch, no rerouting from blocked faces, and no extra paint. Zero keeps the original direction. This is a virtual geometric preference, not measured fluid mobility."));
            if self.draft.drag == 0 {
                ui.small(tr("Bristle guidance is inactive while directional drag is zero."));
            }
        }
        control(ui, &mut self.draft.leveling, tr("Leveling"));
        control(ui, &mut self.draft.film_depth_flow, tr("Mobile-film depth response (virtual)"));
        ui.small(tr("Stronger depth response resists leveling and outward pressure squeeze in thin mobile paint, relative to a virtual reference of 4096 stock units per cell. Thick mobile paint at or above the reference is unchanged; fixed relief does not count as mobile depth. Directional drag, pickup, deposition, and curing remain independent. Zero preserves the original response. This is not measured thickness or a calibrated fluid solver."));
        ui.add_enabled_ui(self.draft.continuous_contact, |ui| {
            control(ui, &mut self.draft.pressure_squeeze, tr("Pressure squeeze (virtual)"));
        });
        ui.small(tr("Optional outward movement of existing mobile material from differences in actual settled bristle load and support contact. Continuous bristles are required. Zero retains the previous flow; the virtual force is not calibrated."));
        control(ui, &mut self.draft.yield_threshold, tr("Yield threshold (virtual)"));
        ui.small(tr("Optional local resistance to face flow: weak drag or shallow height-driven leveling can stop while stronger admitted drives can still move mobile material. Zero retains the original flow; pickup and deposit are independent. This is not measured yield stress."));
        if self.effective_age_draft() {
            ui.add(
                egui::Slider::new(&mut self.draft.volatile_gradient_drag, -1024..=1024)
                    .text(tr("Volatile-gradient flow (virtual)")),
            );
            ui.small(tr("Uses differences in the retained surface tracer of neighboring mobile binder during actual brush contact. Negative moves toward lower tracer, positive toward higher tracer, and zero disables this flow. The direction is explicitly chosen, not inferred from real surface tension. Empty or fixed-only surfaces have no tracer comparison; age, pigment and binder custody are preserved. No solvent exchange, elapsed time or calibrated fluid prediction is added."));
            ui.small(tr("Age-tracked motion transfers only mobile material between adjacent cells, preserving its recorded age. Directional drag follows settled brush contact; leveling uses local film-height differences inside the stroke. Fixed material stays in place. These are bounded virtual controls, not calibrated fluid dynamics."));
            ui.collapsing(tr("Fresh supply chemistry"),|ui|{
                ui.horizontal_wrapped(|ui|{
                    ComboBox::from_id_salt("wet cure oil").selected_text(self.cure.formulation.oil.label()).show_ui(ui,|ui|{
                        for v in OilFamily::ALL{ui.selectable_value(&mut self.cure.formulation.oil,v,v.label());}
                    });
                    ComboBox::from_id_salt("wet cure medium").selected_text(self.cure.formulation.medium.label()).show_ui(ui,|ui|{
                        for v in Medium::ALL{ui.selectable_value(&mut self.cure.formulation.medium,v,v.label());}
                    });
                });
                ui.add(egui::Slider::new(&mut self.cure.depth,chemistry::MIN_DEPTH..=chemistry::MAX_DEPTH).text(tr("Virtual depth")));
                ui.add(egui::Slider::new(&mut self.cure.initial_oxygen,0.0..=1.0).text(tr("Initial oxygen")));
                ui.add(egui::Slider::new(&mut self.cure.conditioning,0.0..=1.0).text(tr("Conditioning")));
                ui.small(tr("These choices apply only to newly introduced binder-bearing stock. Earlier deposits keep their own history."));
            });
        } else if self.draft.volatile_gradient_drag != 0 {
            ui.small(tr("The draft's volatile-gradient flow is inactive outside chronological material."));
        }
        control(ui, &mut self.draft.pickup, tr("Pickup"));
        control(ui, &mut self.draft.deposit, tr("Deposit"));
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("Activate / apply draft")).clicked() {
                let draft = self.activation_draft();
                let ok = if self.bound {
                    let requested = if current.is_some() { None } else { palette.clone() };
                    session.set_bound_wet_material_settings(draft, requested, self.chronological.then_some(self.cure))
                } else {
                    session.set_wet_material_settings(Some(draft))
                };
                self.notice = session
                    .take_wet_material_notice()
                    .or_else(|| Some((if ok { "Wet Material enabled" } else { "Material refused" }.into(), !ok)));
            }
            if ui
                .add_enabled(session.wet_material_settings().is_some(), egui::Button::new(tr("Exit Wet Material")))
                .clicked()
            {
                session.set_wet_material_settings(None);
                self.notice = session.take_wet_material_notice();
            }
            if ui.button(tr("Reset draft")).clicked() {
                self.draft = WetSettings::default();
                self.cure = CureSettings::default();
                if current.is_none() {
                    self.select_draft_mode(false, false);
                }
                if self.effective_age_draft() {
                    self.clear_age_flow_draft();
                }
            }
        });
        if let Some(r) = session.wet_material_receipt() {
            ui.separator();
            show_material_receipt(ui, r);
        }
        ui.separator();
        let input_refusal = session.wet_material_edit_input_refusal();
        if let Some(info) = &current {
            ui.strong(tr("Retained spectral material"));
            ui.label(format!(
                "{} {} · {}",
                tr("Revision"),
                info.revision,
                if info.aged { tr("Chronological") } else { tr("Palette only") }
            ));
            if info.aged {
                ui.label(format!(
                    "{} {:.3} · {} {} · {} {}",
                    tr("Model hours"),
                    info.clock as f64 / f64::from(chemistry::TICKS_PER_MODEL_HOUR),
                    info.cohorts,
                    tr("cohorts"),
                    info.fragments,
                    tr("fragments")
                ));
                ui.small(tr("Time advances only on the explicit action below. Volatile loss can change age without fixing stock; real wall time does not apply."));
                let _temperature = ui.add(
                    egui::Slider::new(
                        &mut self.temperature,
                        chemistry::MIN_TEMPERATURE_C..=chemistry::MAX_TEMPERATURE_C,
                    )
                    .text(tr("Hypothetical temperature °C")),
                );
                let _humidity = ui.add(egui::Slider::new(&mut self.humidity, 0.0..=1.0).text(tr("Relative humidity")));
                let _oxygen =
                    ui.add(egui::Slider::new(&mut self.oxygen, 0.0..=1.0).text(tr("Boundary oxygen activity")));
                #[cfg(test)]
                {
                    self.climate_rects = [Some(_temperature.rect), Some(_humidity.rect), Some(_oxygen.rect)];
                }
                self.boundary.show(ui, |ui, label, value| {
                    ui.add(egui::Slider::new(value, 0.0..=1.0).text(label));
                });
                let limit = info.max_advance_ticks;
                self.ticks = self.ticks.clamp(1, limit.max(1));
                ui.add_enabled(
                    limit > 0,
                    egui::Slider::new(&mut self.ticks, 1..=limit.max(1)).logarithmic(true).text(tr("Model ticks")),
                );
                if limit > 0 {
                    ui.small(format!(
                        "{}: {} {} ({:.3} {})",
                        tr("Next explicit advance"),
                        self.ticks,
                        tr("model ticks"),
                        f64::from(self.ticks) / f64::from(chemistry::TICKS_PER_MODEL_HOUR),
                        tr("model hours")
                    ));
                }
                // Retained metadata and its time budget remain valid when
                // the owner is hidden. Match the core's effective visibility
                // predicate, not just the selected layer's own checkbox.
                let hidden = session.hidden_by();
                if let Some(by) = hidden {
                    use menrva_core::HiddenBy;
                    ui.weak(match by {
                        HiddenBy::Group => tr("Show the parent group before advancing retained material time."),
                        HiddenBy::Solo => tr("Exit solo visibility before advancing retained material time."),
                        _ => tr("Show the selected material layer before advancing retained material time."),
                    });
                }
                if ui
                    .add_enabled(
                        limit > 0 && hidden.is_none() && input_refusal.is_none(),
                        egui::Button::new(tr("Advance retained material time")),
                    )
                    .clicked()
                {
                    match self.boundary.environment(self.temperature, self.humidity, self.oxygen) {
                        Ok(env) => {
                            let _ = session.advance_bound_wet_material(env, self.ticks);
                            self.notice = session.take_wet_material_notice();
                        }
                        Err(e) => {
                            self.notice = Some((e.to_string(), true));
                        }
                    }
                }
                if let Some(reason) = input_refusal {
                    ui.weak(reason);
                }
                if let Some(r) = session.wet_cohort_receipt() {
                    if let Some(a) = r.advance {
                        ui.label(format!(
                            "{} {} · {} {:?}",
                            tr("Advanced ticks"),
                            a.ticks,
                            tr("Fixed gains"),
                            a.fixed_gain
                        ));
                    }
                    if let Some(a) = r.stroke {
                        ui.small(format!(
                            "{}: {:?} · {}: {:?}",
                            tr("Returned fresh"),
                            a.returned_fresh,
                            tr("Returned older"),
                            a.returned_existing
                        ));
                    }
                    if let Some(f) = r.flow {
                        ui.small(format!(
                            "{}: {} · {}: {} · {}: {}",
                            tr("Mobile face transfers"),
                            f.moved,
                            tr("Accepted faces"),
                            f.edges,
                            tr("Transported cohorts"),
                            f.cohorts.len()
                        ));
                        ui.monospace(format!(
                            "{}: {:?}\n{}: [{}, {}]",
                            tr("North / East / South / West"),
                            f.directions.map(|a| a.iter().sum::<u64>()),
                            tr("Signed net cell movement"),
                            f.signed[0],
                            f.signed[1]
                        ));
                    }
                }
            }
        }
        ui.strong(tr("Model-derived setting target"));
        if current.as_ref().is_some_and(|i| i.aged) {
            ui.weak(tr("Absolute sample setting is unavailable for chronological material; advance its own retained chemistry instead."));
        } else if let Some(proposal) = curing.prepared_proposal() {
            // Read the current source owner, not a cached Prepare event from
            // a former sample/revision. No stale target survives invalidation.
            let target = proposal.target_fixed_q16();
            ui.label(proposal.material_target_label());
            let formulation = proposal.formulation();
            ui.small(format!(
                "{}: {} / {} · {} {:.3}",
                tr("Formulation"),
                tr(formulation.oil.label()),
                tr(formulation.medium.label()),
                tr("Virtual film depth"),
                proposal.depth(),
            ));
            ui.small(tr("Applies this sample's proposed absolute target to existing material as one undoable edit, conserving pigment and binder. It cannot rewet already fixed material. This is not a chemical history of your painting."));
            if ui
                .add_enabled(
                    input_refusal.is_none(),
                    egui::Button::new(tr("Apply model setting target to current material layer")),
                )
                .clicked()
            {
                let _ = session.apply_wet_setting_target(target);
                self.notice = session.take_wet_material_notice();
            }
            if let Some(reason) = input_refusal {
                ui.weak(reason);
            }
        } else {
            ui.weak(tr(
                "Open Oil Curing, explicitly prepare a sample target, then return here. No automatic time progression.",
            ));
        }
        if let Some((said, warning)) = &self.notice {
            if *warning {
                ui.colored_label(ui.visuals().warn_fg_color, said);
            } else {
                ui.label(said);
            }
        }
    }
}
// Transfer amounts in a receipt are gross: already picked-up stock can
// be redeposited by a later dab. Use a signed wide delta without saturation,
// and never treat zero net exchange as no history or spatial/setting change.
fn net_canvas_exchange(r: WetReceipt) -> i128 {
    i128::from(r.deposited) - i128::from(r.picked)
}

fn show_material_receipt(ui: &mut Ui, r: WetReceipt) {
    ui.strong(tr("Last committed material operation"));
    ui.label(format!("{}: {} | {}: {}", tr("Introduced"), r.introduced, tr("Returned"), r.returned));
    ui.label(format!("{}: {} | {}: {}", tr("Gross deposited"), r.deposited, tr("Gross picked up"), r.picked));
    let net = net_canvas_exchange(r);
    let signed = if net > 0 { format!("+{net}") } else { net.to_string() };
    ui.label(format!("{}: {}", tr("Net canvas stock exchange"), signed));
    ui.label(format!("{}: {} | {}: {}", tr("Moved within canvas"), r.moved, tr("Fixed"), r.fixed));
    ui.small(tr("Net is deposited minus picked up, in virtual stock units. Gross counts can include the same material more than once. Zero net does not mean unchanged pixels, position, or curing state."));
    ui.monospace(format!("{}: {:?}\n{}: {:?}", tr("Source"), r.source, tr("Returned"), r.returned_stock));
    if r.continuous_dabs > 0 {
        ui.label(format!("{}: {}", tr("Continuous settled dabs"), r.continuous_dabs));
    }
    if r.full_spectral {
        ui.label(tr("81-band spectral projection"));
    }
}

fn control(ui: &mut Ui, n: &mut u16, label: &str) {
    ui.add(egui::Slider::new(n, 0..=1024).text(label));
}

fn slot_label(p: WetPigment, palette: Option<&Palette>) -> String {
    let slot = WetPigment::ALL.iter().position(|&v| v == p).unwrap_or(0);
    palette
        .and_then(|v| v.slots().get(slot))
        .map(|s| format!("{} · {}", slot + 1, s.name()))
        .unwrap_or_else(|| p.label().into())
}
