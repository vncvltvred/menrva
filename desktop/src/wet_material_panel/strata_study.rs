//! Native desktop read-only study; controls are detached and never change
//! the current material, brush, layer, profile or existing artwork.

use egui::{Color32, Ui};
use menrva_core::{
    CanvasSession,
    munsell::spectral::sampled_metric_text,
    pigment_mixture as mix, spectral_palette, tr,
    wet_optics::{CapturedCell, StackView, Study, TransmissionStackView, TransmissionStudy, TransmissiveBacking},
};

pub(super) struct Panel {
    at: [u32; 2],
    positioned: bool,
    capture: Option<CapturedCell>,
    stock: [u32; 5],
    backing: f64,
    transmissive: bool,
    backing_transmission: f64,
    result: Option<Study>,
    transmission_result: Option<Box<TransmissionStudy>>,
    notice: Option<String>,
    #[cfg(test)]
    header_rect: Option<egui::Rect>,
    #[cfg(test)]
    capture_rect: Option<egui::Rect>,
    #[cfg(test)]
    compare_rect: Option<egui::Rect>,
    #[cfg(test)]
    transmission_rect: Option<egui::Rect>,
    #[cfg(test)]
    passive_max_rect: Option<egui::Rect>,
}
impl Default for Panel {
    fn default() -> Self {
        Self {
            at: [0, 0],
            positioned: false,
            capture: None,
            stock: [0, 0, 1024, 0, 1024],
            backing: 0.75,
            transmissive: false,
            backing_transmission: 0.,
            result: None,
            transmission_result: None,
            notice: None,
            #[cfg(test)]
            header_rect: None,
            #[cfg(test)]
            capture_rect: None,
            #[cfg(test)]
            compare_rect: None,
            #[cfg(test)]
            transmission_rect: None,
            #[cfg(test)]
            passive_max_rect: None,
        }
    }
}
impl Panel {
    pub(super) fn show(&mut self, ui: &mut Ui, session: &CanvasSession) {
        let header = ui.collapsing(tr("Spectral Strata Study"), |ui| self.content(ui, session));
        #[cfg(test)]
        {
            self.header_rect = Some(header.header_response.rect);
        }
        #[cfg(not(test))]
        {
            let _ = header;
        }
    }

    fn content(&mut self, ui: &mut Ui, session: &CanvasSession) {
        ui.small(tr("Capture one settled actual spectral material pixel. Compare a detached same-palette stratum above or below it over a declared neutral backing, opaque by default. Neither the extra film nor the backing is taken from ordinary RGB artwork."));
        let extent = session.wet_optical_extent();
        if let Some([w, h]) = extent {
            if !self.positioned {
                self.at = [w / 2, h / 2];
                self.positioned = true;
            }
            self.at[0] = self.at[0].min(w - 1);
            self.at[1] = self.at[1].min(h - 1);
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Actual material pixel"));
                ui.add(egui::DragValue::new(&mut self.at[0]).range(0..=w - 1).prefix("x "));
                ui.add(egui::DragValue::new(&mut self.at[1]).range(0..=h - 1).prefix("y "));
            });
        } else {
            ui.weak(tr("Capture is available only for a settled, selected, retained spectral Wet Material owner. An ordinary RGB layer, prepared palette or older illustrative store is not a spectral source."));
        }
        let clicked = ui.add_enabled(extent.is_some(), egui::Button::new(tr("Capture exact material cell")));
        #[cfg(test)]
        {
            self.capture_rect = Some(clicked.rect);
        }
        if clicked.clicked() {
            match session.capture_wet_optical_cell(self.at) {
                Ok(c) => {
                    self.capture = Some(c);
                    self.result = None;
                    self.transmission_result = None;
                    self.notice = None;
                }
                Err(e) => {
                    self.notice = Some(e);
                }
            }
        }
        if let Some(captured) = &self.capture {
            let [x, y] = captured.at();
            ui.label(format!(
                "{} {} · {} {} · ({x}, {y})",
                tr("Captured layer"),
                captured.layer(),
                tr("Revision"),
                captured.revision()
            ));
            if let Some(clock) = captured.age_clock() {
                ui.label(format!("{} {clock}", tr("Retained model time (ticks)")));
                ui.small(tr("The chronological book agrees with this sampled raw cell; this is not a complete new book audit or cure-dependent optical model."));
            } else {
                ui.small(tr("Palette-only material: chronological age is unknown."));
            }
            if !session.wet_optical_capture_current(captured) {
                ui.colored_label(ui.visuals().warn_fg_color,tr("Detached prior capture: the selected actual owner is changed or busy. Recapture for a current comparison."));
            } else {
                ui.weak(tr("Current selected source; still a detached numerical study."));
            }
            if self.at != captured.at() {
                ui.weak(tr(
                    "Coordinate controls point elsewhere. The comparison still uses the labeled captured pixel.",
                ));
            }
            let p = captured.palette();
            let cell = captured.cell();
            ui.small(p.protocol().origin().label());
            ui.small(p.protocol().units().label());
            ui.monospace(format!("{} {}", tr("Palette SHA-256"), p.id().hex()));
            ui.label(format!("{} {:.6}", tr("Assumed depth scale"), p.depth_scale()));
            let amounts = cell.mobile().units().into_iter().zip(cell.fixed().units());
            for (i, (slot, (mobile, fixed))) in p.slots().iter().zip(amounts).enumerate() {
                ui.label(format!("{} · {}  M {} / F {}", i + 1, slot.name(), mobile, fixed));
            }
            ui.label(format!(
                "{}  M {} / F {} · {} {}",
                tr("Transparent model binder"),
                cell.mobile().binder(),
                cell.fixed().binder(),
                tr("Total stock"),
                cell.height()
            ));
            ui.separator();
            ui.strong(tr("Declare separate hypothetical stratum"));
            ui.small(tr("Exact conserved-quantity scale, same immutable palette; no layer creation, stock debit or material change. Total hypothetical stock must not exceed 65,535. No inferred wet/dry coefficients."));
            let mut changed = false;
            let names = p.slots().iter().map(|slot| slot.name()).chain([tr("Transparent model binder")]);
            for (q, name) in self.stock.iter_mut().zip(names) {
                ui.horizontal_wrapped(|ui| {
                    ui.label(name);
                    changed |= ui.add(egui::DragValue::new(q).range(0..=spectral_palette::CELL_VOLUME_CAP)).changed();
                });
            }
            let total: u64 = self.stock.iter().map(|&q| u64::from(q)).sum();
            let valid = total <= u64::from(spectral_palette::CELL_VOLUME_CAP);
            if !valid {
                ui.colored_label(
                    ui.visuals().warn_fg_color,
                    tr("Hypothetical stock exceeds the actual cell quantity bound; reduce it."),
                );
            }
            changed |= ui
                .add(egui::Slider::new(&mut self.backing, 0. ..=1.).text(tr("Neutral backing reflectance")))
                .changed();
            ui.small(tr("Neutral backing is a flat wavelength-independent diffuse reflectance, not an actual ground measurement, display RGB or print proof."));
            let mode = ui.checkbox(&mut self.transmissive, tr("Allow rear transmission (virtual backing)"));
            #[cfg(test)]
            {
                self.transmission_rect = Some(mode.rect);
            }
            changed |= mode.changed();
            let terminal = if self.transmissive {
                changed |= ui
                    .add(
                        egui::Slider::new(&mut self.backing_transmission, 0. ..=1.)
                            .text(tr("Neutral backing transmission")),
                    )
                    .changed();
                let maximum = ui.button(tr("Use maximum passive transmission"));
                #[cfg(test)]
                {
                    self.passive_max_rect = Some(maximum.rect);
                }
                if maximum.clicked()
                    && let Ok(terminal) = TransmissiveBacking::maximum_transmission(self.backing)
                {
                    self.backing_transmission = terminal.transmission();
                    changed = true;
                }
                let terminal = TransmissiveBacking::new(self.backing, self.backing_transmission).ok();
                if let Some(t) = terminal {
                    ui.small(format!(
                        "{} {}",
                        tr("Declared backing absorption"),
                        terminal_share_text(t.absorption(), 3)
                    ));
                } else {
                    ui.colored_label(ui.visuals().warn_fg_color,tr("Backing reflectance plus transmission must not exceed one. Reduce one of the declared fractions."));
                }
                ui.small(tr("Maximum passive transmission is the greatest representable value that does not exceed the remaining share; a small numerical absorption can remain."));
                ui.small(tr("Front illumination only; light that exits behind this virtual backing does not return. These declared diffuse fractions are not a measured transparent substrate or a change to canvas compositing."));
                terminal
            } else {
                None
            };
            if changed || !valid || (self.transmissive && terminal.is_none()) {
                self.result = None;
                self.transmission_result = None;
                self.notice = None;
            }
            let compare = ui.add_enabled(
                valid && (!self.transmissive || terminal.is_some()),
                egui::Button::new(tr("Compare both stratum orders")),
            );
            #[cfg(test)]
            {
                self.compare_rect = Some(compare.rect);
            }
            if compare.clicked() {
                self.result = None;
                self.transmission_result = None;
                self.notice = None;
                if self.transmissive {
                    if let Some(terminal) = terminal {
                        match captured.study_transmission(self.stock, terminal) {
                            Ok(r) => self.transmission_result = Some(Box::new(r)),
                            Err(e) => self.notice = Some(e.to_string()),
                        }
                    }
                } else {
                    match captured.study(self.stock, self.backing) {
                        Ok(r) => self.result = Some(r),
                        Err(e) => self.notice = Some(e.to_string()),
                    }
                }
            }
        }
        if let Some(r) = &self.result {
            ui.separator();
            ui.label(format!(
                "{} {:.6} · {} {:.6}",
                tr("Captured model thickness"),
                r.actual.thickness,
                tr("Declared stratum thickness"),
                r.added.thickness
            ));
            stack_ui(ui, tr("Captured film only"), &r.only);
            stack_ui(ui, tr("Hypothetical stratum above capture"), &r.above);
            stack_ui(ui, tr("Hypothetical stratum below capture"), &r.below);
            ui.small(tr("Exact 81-band reciprocal diffuse two-flux model with repeated optical returns between slabs and backing. Relative Y shares are D65 / CIE 1931 luminance-weighted diagnostics, not measured incident energy. Each band independently closes incident power. No specular interface, relief, wet/dry optical change, real thickness calibration or actual layer ordering is inferred."));
            ui.collapsing(tr("81 exact model wavelength rows"), |ui| {
                egui::ScrollArea::vertical().id_salt("strata spectral rows").max_height(220.).show(ui, |ui| {
                    egui::Grid::new("strata band table").striped(true).show(ui, |ui| {
                        for name in ["nm", "Captured R/T", "Declared R/T", "Only R", "Above R", "Below R"] {
                            ui.strong(tr(name));
                        }
                        ui.end_row();
                        let captured = r.actual.reflection.iter().zip(&r.actual.transmission);
                        let declared = r.added.reflection.iter().zip(&r.added.transmission);
                        let orders = r.above.reflectance.iter().zip(&r.below.reflectance);
                        let stacks = r.only.reflectance.iter().zip(orders);
                        let bands = captured.zip(declared).zip(stacks);
                        for (nm, ((actual, added), (only, (above, below)))) in mix::wavelengths().into_iter().zip(bands)
                        {
                            ui.monospace(nm.to_string());
                            for (reflection, transmission) in [actual, added] {
                                ui.monospace(format!("{reflection:.4}/{transmission:.4}"));
                            }
                            for value in [only, above, below] {
                                ui.monospace(format!("{value:.4}"));
                            }
                            ui.end_row();
                        }
                    });
                });
            });
        }
        if let Some(r) = &self.transmission_result {
            ui.separator();
            ui.label(format!(
                "{} {:.6} · {} {:.6}",
                tr("Captured model thickness"),
                r.actual.thickness,
                tr("Declared stratum thickness"),
                r.added.thickness
            ));
            ui.small(format!(
                "{} {} · {} {} · {} {}",
                tr("Neutral backing reflectance"),
                terminal_share_text(r.backing.reflectance(), 4),
                tr("Neutral backing transmission"),
                terminal_share_text(r.backing.transmission(), 4),
                tr("Declared backing absorption"),
                terminal_share_text(r.backing.absorption(), 4)
            ));
            transmission_stack_ui(ui, tr("Captured film only"), &r.only);
            transmission_stack_ui(ui, tr("Hypothetical stratum above capture"), &r.above);
            transmission_stack_ui(ui, tr("Hypothetical stratum below capture"), &r.below);
            ui.small(tr("Front and rear previews are separate D65 / CIE 1931 numerical stimuli under the declared front illumination. Returned light, captured loss, declared loss, backing loss and rear exit close each band independently. Relative Y shares are luminance-weighted diagnostics, not radiant energy measurements or a calibrated screen."));
            ui.collapsing(tr("81 model wavelength budgets"), |ui| {
                for (index, (title, row)) in [
                    (tr("Captured film only"), &r.only),
                    (tr("Hypothetical stratum above capture"), &r.above),
                    (tr("Hypothetical stratum below capture"), &r.below),
                ]
                .into_iter()
                .enumerate()
                {
                    let scope_id = "transmission band budget"; // i18n: literal
                    ui.push_id((scope_id, index), |ui| {
                        ui.collapsing(title, |ui| {
                            egui::ScrollArea::vertical()
                                .id_salt("transmission spectral rows") // i18n: literal
                                .max_height(220.)
                                .show(ui, |ui| {
                                    egui::Grid::new("transmission band table") // i18n: literal
                                        .striped(true)
                                        .show(ui, |ui| {
                                            for name in [
                                                tr("nm"),
                                                tr("Front return"),
                                                tr("Captured loss"),
                                                tr("Declared loss"),
                                                tr("Backing loss"),
                                                tr("Rear exit"),
                                            ] {
                                                ui.strong(name);
                                            }
                                            ui.end_row();
                                            let films = row.captured_absorption.iter().zip(&row.added_absorption);
                                            let rear = row.backing_absorption.iter().zip(&row.transmission);
                                            let bands = row.reflectance.iter().zip(films).zip(rear);
                                            for (nm, ((front, (captured, added)), (backing, exit))) in
                                                mix::wavelengths().into_iter().zip(bands)
                                            {
                                                ui.monospace(nm.to_string());
                                                for v in [front, captured, added, backing, exit] {
                                                    ui.monospace(format!("{v:.8e}"));
                                                }
                                                ui.end_row();
                                            }
                                        });
                                });
                        });
                    });
                }
            });
        }
        if let Some(e) = &self.notice {
            ui.colored_label(ui.visuals().warn_fg_color, e);
        }
    }
}
// Keep the ordinary and tiny-positive scientific readout, but do
// not label a distinct represented near-unit declaration as exact one.
fn terminal_share_text(value: f64, places: u8) -> String {
    let rounded = sampled_metric_text(value, places);
    if value < 1. && rounded == sampled_metric_text(1., places) { value.to_string() } else { rounded }
}

fn transmission_swatch(ui: &mut Ui, label: &str, reference: &mix::DisplayReference) {
    let rgb = reference.rgb;
    let (rect, _) = ui.allocate_exact_size(egui::vec2(58., 30.), egui::Sense::hover());
    ui.painter().rect_filled(rect, 3., Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8));
    ui.vertical(|ui| {
        ui.label(label);
        ui.monospace(format!("#{rgb:06X}"));
        if !reference.in_gamut {
            ui.colored_label(ui.visuals().warn_fg_color, tr("Clipped display preview"));
        }
    });
}
fn transmission_stack_ui(ui: &mut Ui, label: &str, row: &TransmissionStackView) {
    ui.strong(label);
    ui.horizontal_wrapped(|ui| {
        transmission_swatch(ui, tr("Front reflection"), &row.reflected_display);
        transmission_swatch(ui, tr("Rear transmission"), &row.transmitted_display);
    });
    let [returned, captured, added, ground, exit] = row.relative_y;
    ui.small(format!(
        "{} {:.3}% · {} {:.3}% · {} {:.3}% · {} {:.3}% · {} {:.3}%",
        tr("Returned Y"),
        returned,
        tr("Captured loss Y"),
        captured,
        tr("Declared loss Y"),
        added,
        tr("Backing loss Y"),
        ground,
        tr("Rear exit Y"),
        exit
    ));
    ui.monospace(format!("{} {:.2e}", tr("Max band energy residual"), row.max_balance_error));
}
fn stack_ui(ui: &mut Ui, label: &str, row: &StackView) {
    ui.horizontal_wrapped(|ui| {
        let rgb = row.display.rgb;
        let (rect, _) = ui.allocate_exact_size(egui::vec2(58., 30.), egui::Sense::hover());
        ui.painter().rect_filled(rect, 3., Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8));
        ui.vertical(|ui| {
            ui.strong(label);
            ui.monospace(format!("#{rgb:06X}"));
            if !row.display.in_gamut {
                ui.colored_label(ui.visuals().warn_fg_color, tr("Clipped display preview"));
            }
        });
    });
    let [returned, captured, added, ground] = row.relative_y;
    ui.small(format!(
        "{} {:.3}% · {} {:.3}% · {} {:.3}% · {} {:.3}%",
        tr("Returned Y"),
        returned,
        tr("Captured loss Y"),
        captured,
        tr("Declared loss Y"),
        added,
        tr("Backing loss Y"),
        ground
    ));
    ui.monospace(format!("{} {:.2e}", tr("Max band energy residual"), row.max_balance_error));
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, Rect, vec2};
    use menrva_core::{PenSample, PointerKind, wet_material::WetSettings};

    thread_local! { static FRAME_TIME:std::cell::Cell<f64>=const{std::cell::Cell::new(0.)}; }
    fn frame(ctx: &Context, p: &mut Panel, s: &CanvasSession, events: Vec<Event>) {
        let time = FRAME_TIME.with(|t| {
            let n = t.get() + 0.25;
            t.set(n);
            n
        });
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 1500.))),
                time: Some(time),
                events,
                ..Default::default()
            },
            |ui| p.show(ui, s),
        );
        // No painter is installed in this native widget fixture.
        output.textures_delta.clear();
    }
    fn click(ctx: &Context, p: &mut Panel, s: &CanvasSession, rect: Rect) {
        let pos = rect.center();
        let event =
            |pressed| Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE };
        frame(ctx, p, s, vec![Event::PointerMoved(pos), event(true)]);
        frame(ctx, p, s, vec![event(false)]);
        for _ in 0..3 {
            frame(ctx, p, s, vec![]);
        }
    }

    #[test]
    fn strata_terminal_share_display_preserves_exact_unit_and_rounded_near_unit() {
        assert_eq!(terminal_share_text(1_f64.next_down(), 3), "0.9999999999999999");
        assert_eq!(terminal_share_text(1., 3), sampled_metric_text(1., 3));
        assert_eq!(terminal_share_text(0.7, 3), sampled_metric_text(0.7, 3));
        assert_eq!(terminal_share_text(2_f64.powi(-54), 3), sampled_metric_text(2_f64.powi(-54), 3));
        assert_eq!(terminal_share_text(0., 3), sampled_metric_text(0., 3));
    }

    #[test]
    #[ignore = "requires real GPU and original CIE D65/1931 paths as existing spectral studio tests"]
    fn native_wet_strata_panel_actual_capture_and_compare_controls() {
        let gpu = menrva_gpu::Gpu::headless().expect("actual native GPU");
        let s = CanvasSession::new(96, 96);
        s.use_gpu(gpu.clone());
        s.show_in(96, 96);
        let original = |key| std::fs::read(std::env::var_os(key).expect("original local CIE fixture")).unwrap();
        let palette = std::sync::Arc::new(
            spectral_palette::Palette::authored_four(
                &original("PROCRAFT_PIGMENT_D65_CSV"),
                &original("PROCRAFT_PIGMENT_CMF_CSV"),
            )
            .unwrap(),
        );
        let settings = WetSettings {
            stroke_load: 2_000_000,
            binder_share: 256,
            drag: 0,
            leveling: 0,
            viscosity: 0,
            pickup: 0,
            deposit: 1024,
            ..WetSettings::default()
        };
        s.set_brush_size(0.19);
        s.set_brush_opacity(0.8);
        assert!(s.set_bound_wet_material_settings(settings, Some(palette), None));
        let sample = |i: u32| PenSample {
            x: 25. + 34. * i as f32 / 12.,
            y: 48.,
            pressure: 0.85,
            tilt: 0.4,
            orientation: 0.6,
            roll: 0.,
            time_ms: 100. + f64::from(i) * 4.,
        };
        s.stroke_begin(PointerKind::Stylus, vec![sample(0)]);
        s.stroke_add((1..12).map(sample).collect());
        s.stroke_end(vec![sample(12)]);
        assert!(s.wet_material_receipt().is_some_and(|r| r.deposited > 0));
        assert_eq!(s.wet_optical_extent(), Some([96, 96]));
        let before = s.info();
        let edits = s.edits();
        let colour = s.color();
        let brush = s.current_brush();
        let layers = s.layers();
        let (ctx, mut p) = (Context::default(), Panel::default());
        crate::look::install_fonts(&ctx);
        frame(&ctx, &mut p, &s, vec![]);
        let r = p.header_rect.unwrap();
        click(&ctx, &mut p, &s, r);
        assert!(p.capture.is_none() && p.result.is_none());
        let r = p.capture_rect.expect("actual expanded native capture control");
        click(&ctx, &mut p, &s, r);
        let captured = p.capture.as_ref().expect("actual native material captured by the button");
        assert!(s.wet_optical_capture_current(captured));
        assert_eq!(captured.at(), [48, 48]);
        assert!(p.result.is_none(), "capture alone is not a computed or published stratum");
        let r = p.compare_rect.expect("actual native compare control");
        click(&ctx, &mut p, &s, r);
        let proof = p.result.as_ref().expect("actual two-port study result");
        assert_eq!(p.capture.as_ref().unwrap().study(p.stock, p.backing).unwrap(), *proof);
        assert!(p.transmission_result.is_none());
        let mode = p.transmission_rect.unwrap();
        click(&ctx, &mut p, &s, mode);
        assert!(p.transmissive && p.result.is_none() && p.transmission_result.is_none());
        p.backing = 0.5;
        p.backing_transmission = 0.25;
        frame(&ctx, &mut p, &s, vec![]);
        let r = p.compare_rect.unwrap();
        click(&ctx, &mut p, &s, r);
        let terminal = TransmissiveBacking::new(0.5, 0.25).unwrap();
        let expected = p.capture.as_ref().unwrap().study_transmission(p.stock, terminal).unwrap();
        assert_eq!(p.transmission_result.as_deref(), Some(&expected));
        assert!(expected.above.transmission.iter().any(|&t| t > 0.));
        assert!(p.result.is_none());
        // Invalid passive declarations disable the real compare action
        // and remove previous published results, not silently clamp data.
        p.backing_transmission = 1.;
        frame(&ctx, &mut p, &s, vec![]);
        let r = p.compare_rect.unwrap();
        click(&ctx, &mut p, &s, r);
        assert!(p.transmission_result.is_none() && p.result.is_none());
        assert_eq!(p.backing_transmission, 1.);
        let max = p.passive_max_rect.unwrap();
        click(&ctx, &mut p, &s, max);
        assert_eq!(p.backing_transmission, 1. - p.backing);
        assert!(p.transmission_result.is_none());
        let r = p.compare_rect.unwrap();
        click(&ctx, &mut p, &s, r);
        let max_result = p.transmission_result.as_ref().unwrap();
        assert!(max_result.above.backing_absorption.iter().all(|&a| a == 0.));
        // Old asymmetric admission accepted this exact over-budget
        // declaration. The actual compare remains disabled without
        // rewriting the user's values, and explicit Maximum chooses
        // the greatest representable *valid* complement.
        let tiny = 2_f64.powi(-54);
        p.backing = tiny;
        p.backing_transmission = 1.;
        frame(&ctx, &mut p, &s, vec![]);
        let r = p.compare_rect.unwrap();
        click(&ctx, &mut p, &s, r);
        assert!(p.result.is_none() && p.transmission_result.is_none());
        assert_eq!((p.backing, p.backing_transmission), (tiny, 1.));
        let at = p.passive_max_rect.unwrap();
        click(&ctx, &mut p, &s, at);
        assert_eq!(p.backing, tiny);
        assert_eq!(p.backing_transmission, 1_f64.next_down());
        let at = p.compare_rect.unwrap();
        click(&ctx, &mut p, &s, at);
        let terminal = p.transmission_result.as_ref().unwrap().backing;
        assert_eq!(terminal.reflectance(), tiny);
        assert_eq!(terminal.transmission(), 1_f64.next_down());
        assert_eq!(terminal.absorption(), tiny);
        assert_eq!(
            p.transmission_result.as_deref(),
            Some(&p.capture.as_ref().unwrap().study_transmission(p.stock, terminal).unwrap())
        );
        // Both independently declared tiny shares are passive, but
        // their total loss is one quantum below unity, not exact one.
        p.backing = tiny;
        p.backing_transmission = tiny;
        frame(&ctx, &mut p, &s, vec![]);
        let at = p.compare_rect.unwrap();
        click(&ctx, &mut p, &s, at);
        let terminal = p.transmission_result.as_ref().unwrap().backing;
        assert_eq!((terminal.reflectance(), terminal.transmission()), (tiny, tiny));
        assert_eq!(terminal.absorption(), 1_f64.next_down());
        assert_eq!(
            p.transmission_result.as_deref(),
            Some(&p.capture.as_ref().unwrap().study_transmission(p.stock, terminal).unwrap())
        );
        fn visible(shape: &egui::Shape, wanted: &str) -> bool {
            match shape {
                egui::Shape::Text(text) => text.galley.text().contains(wanted),
                egui::Shape::Vec(shapes) => shapes.iter().any(|s| visible(s, wanted)),
                _ => false,
            }
        }
        let shown = format!("{} 0.9999999999999999", tr("Declared backing absorption"));
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 1500.))),
                ..Default::default()
            },
            |ui| p.show(ui, &s),
        );
        assert!(output.shapes.iter().any(|shape| visible(&shape.shape, &shown)));
        output.textures_delta.clear();

        let mode = p.transmission_rect.unwrap();
        click(&ctx, &mut p, &s, mode);
        assert!(!p.transmissive);
        let r = p.compare_rect.unwrap();
        click(&ctx, &mut p, &s, r);
        assert_eq!(p.result.as_ref(), Some(&p.capture.as_ref().unwrap().study(p.stock, p.backing).unwrap()));
        assert!(p.transmission_result.is_none());
        assert_eq!(s.edits(), edits);
        assert_eq!(s.color(), colour);
        assert_eq!(s.current_brush(), brush);
        assert_eq!(s.layers(), layers);
        let after = s.info();
        assert_eq!(
            (after.revision, after.can_undo, after.can_redo, after.size, after.opacity),
            (before.revision, before.can_undo, before.can_redo, before.size, before.opacity)
        );
        assert_eq!(gpu.errors(), 0);
        eprintln!("WET STRATA UI EXECUTED actual egui capture and compare buttons on real native stored material");
    }
}
