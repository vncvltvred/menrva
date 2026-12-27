//! Detached explicit two-layer optical comparison in Spectral Pigment Lab.
//! Exact sources and backing identity frozen in local report; never an
//! artwork layer, material palette, brush color, or ordinary mix operation.
use super::*;
use menrva_core::pigment_mixture::backing_layers::{self as layers, BandStudy, Shares, Study};
use std::fmt::Write as _;

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Ground {
    Ideal(f64),
    Imported(Box<Reflectance>),
}
impl Ground {
    pub(super) fn current(mode: GroundMode, ideal: f64, imported: Option<&Reflectance>) -> Option<Self> {
        match mode {
            GroundMode::Ideal => Some(Self::Ideal(ideal)),
            GroundMode::Imported => imported.map(|r| Self::Imported(Box::new(r.clone()))),
        }
    }
    fn values(&self) -> Spectrum {
        match self {
            Self::Ideal(v) => [*v; mix::N],
            Self::Imported(r) => *r.values(),
        }
    }
    fn label(&self) -> String {
        match self {
            Self::Ideal(v) => format!("Ideal uniform opaque support fraction {v:.17e}"),
            Self::Imported(r) => r.description(),
        }
    }
}

struct Report {
    top_index: usize,
    lower_index: usize,
    top: Slot,
    lower: Slot,
    ground: Ground,
    result: Study,
}
impl Report {
    fn current(&self, admitted: bool, slots: &[Option<Slot>; SLOTS], ground: Option<&Ground>) -> bool {
        admitted
            && slots.get(self.top_index).and_then(Option::as_ref) == Some(&self.top)
            && slots.get(self.lower_index).and_then(Option::as_ref) == Some(&self.lower)
            && ground == Some(&self.ground)
    }
    fn source(s: &Slot) -> String {
        let p = s.protocol();
        let route = match s.source() {
            palette::SlotSource::Csv(bytes) => format!(
                "Exact admitted coefficient CSV ({} bytes retained, SHA-256 {})",
                bytes.len(),
                layers::csv_source_sha256(s).unwrap_or_else(|| "unavailable".into())
            ),
            palette::SlotSource::VirtualSnapshotV1 { profile } => {
                format!("Original virtual snapshot V1, profile {profile}")
            }
        };
        format!(
            "{} · {} · {}\n{} · {}\n{}",
            s.name(),
            p.origin().label(),
            p.units().label(),
            p.medium_state(),
            p.method_id(),
            route
        )
    }
    fn numbers(f: Shares) -> String {
        format!("{:.17e}\t{:.17e}\t{:.17e}\t{:.17e}", f.reflected, f.upper_loss, f.lower_loss, f.support_loss)
    }
    fn text(&self) -> String {
        let mut text = format!(
            "Finite spectral backing comparison — detached diffuse model\nUpper slot {}: {}\nUpper thickness {:.17e}\nLower slot {}: {}\nLower thickness {:.17e}\nSelected opaque support: {}\nAll shares are per-band unit incident energy; not a colorimetric result. No pigment inference or artwork action.\nMaximum balance residual {:.17e}\n",
            self.top_index + 1,
            Self::source(&self.top),
            self.result.upper_thickness,
            self.lower_index + 1,
            Self::source(&self.lower),
            self.result.lower_thickness,
            self.ground.label(),
            self.result.max_balance_error
        );
        text.push_str("nm\tupper K\tupper S\tlower K\tlower S\tsupport rho\tupper R\tupper T\tlower R\tlower T\tlower on support\tlower on white\tlower R infinity\tfinite returned\tfinite upper loss\tfinite lower loss\tfinite support loss\twhite returned\twhite upper loss\twhite lower loss\twhite support loss\tupper-alone returned\tupper-alone upper loss\tupper-alone lower loss\tupper-alone support loss\tlimit returned\tlimit upper loss\tlimit lower loss\tlimit support loss\n");
        let upper = self.top.coefficients();
        let lower = self.lower.coefficients();
        for ((((b, ku), su), kl), sl) in self
            .result
            .bands
            .iter()
            .zip(upper.absorption())
            .zip(upper.scattering())
            .zip(lower.absorption())
            .zip(lower.scattering())
        {
            let limit = b.lower_infinite.map(|x| format!("{x:.17e}")).unwrap_or_else(|| "undefined: K=S=0".into());
            let inf =
                b.infinite.map(Self::numbers).unwrap_or_else(|| "undefined\tundefined\tundefined\tundefined".into());
            let _ = writeln!(
                text,
                "{}\t{ku:.17e}\t{su:.17e}\t{kl:.17e}\t{sl:.17e}\t{:.17e}\t{:.17e}\t{:.17e}\t{:.17e}\t{:.17e}\t{:.17e}\t{:.17e}\t{limit}\t{}\t{}\t{}\t{inf}",
                b.nm,
                b.support,
                b.upper.reflectance,
                b.upper.transmittance,
                b.lower.reflectance,
                b.lower.transmittance,
                b.lower_return,
                b.lower_on_white,
                Self::numbers(b.finite),
                Self::numbers(b.white),
                Self::numbers(b.upper_only)
            );
        }
        text
    }
}

pub(super) struct LayerPanel {
    top: usize,
    lower: usize,
    top_d: f64,
    lower_d: f64,
    band: usize,
    report: Option<Report>,
    status: Option<String>,
    #[cfg(test)]
    pub(super) evaluate_rect: Option<Rect>,
    #[cfg(test)]
    swap_rect: Option<Rect>,
    #[cfg(test)]
    copy_rect: Option<Rect>,
}
impl Default for LayerPanel {
    fn default() -> Self {
        Self {
            top: 0,
            lower: 1,
            top_d: 0.25,
            lower_d: 0.6,
            band: 0,
            report: None,
            status: None,
            #[cfg(test)]
            evaluate_rect: None,
            #[cfg(test)]
            swap_rect: None,
            #[cfg(test)]
            copy_rect: None,
        }
    }
}
impl LayerPanel {
    fn changed(&mut self) {
        self.report = None;
        self.status = None;
    }
    fn select(ui: &mut Ui, which: &str, slots: &[Option<Slot>; SLOTS], index: &mut usize) -> bool {
        let before = *index;
        let label = |i: usize| {
            format!(
                "{} · {}",
                i + 1,
                slots.get(i).and_then(Option::as_ref).map(Slot::name).unwrap_or(tr("No admitted source"))
            )
        };
        ui.label(which);
        ComboBox::from_id_salt(which).selected_text(label(*index)).show_ui(ui, |ui| {
            for (i, slot) in slots.iter().enumerate() {
                ui.add_enabled_ui(slot.is_some(), |ui| {
                    ui.selectable_value(index, i, label(i));
                });
            }
        });
        before != *index
    }
    fn admitted<'a>(&self, current: bool, slots: &'a [Option<Slot>; SLOTS]) -> Option<(&'a Slot, &'a Slot)> {
        if !current {
            return None;
        }
        Some((slots.get(self.top)?.as_ref()?, slots.get(self.lower)?.as_ref()?))
    }
    fn evaluate(&mut self, current: bool, slots: &[Option<Slot>; SLOTS], ground: Option<&Ground>) {
        self.report = None;
        let outcome = (|| -> Result<Report, String> {
            let (top, lower) = self
                .admitted(current, slots)
                .ok_or_else(|| tr("Choose two admitted source slots under the applied protocol").to_owned())?;
            let ground = ground.ok_or_else(|| tr("No admitted opaque support").to_owned())?;
            let result = layers::compare(top.pigment(), self.top_d, lower.pigment(), self.lower_d, &ground.values())
                .map_err(|e| e.to_string())?;
            Ok(Report {
                top_index: self.top,
                lower_index: self.lower,
                top: top.clone(),
                lower: lower.clone(),
                ground: ground.clone(),
                result,
            })
        })();
        match outcome {
            Ok(r) => {
                self.report = Some(r);
                self.status = None;
            }
            Err(e) => self.status = Some(e),
        }
    }
    #[cfg(test)]
    pub(super) fn fixture_study(&self) -> Option<&Study> {
        self.report.as_ref().map(|r| &r.result)
    }
    #[cfg(test)]
    pub(super) fn fixture_current(
        &self,
        current: bool,
        slots: &[Option<Slot>; SLOTS],
        ground: Option<&Ground>,
    ) -> bool {
        self.report.as_ref().is_some_and(|r| r.current(current, slots, ground))
    }

    pub(super) fn show(&mut self, ui: &mut Ui, current: bool, slots: &[Option<Slot>; SLOTS], ground: Option<Ground>) {
        #[cfg(test)]
        {
            self.evaluate_rect = None;
            self.swap_rect = None;
            self.copy_rect = None;
        }
        ui.label(tr("Glaze or upper coat over a separate finite lower film and an opaque support. Compare to the upper coat on support alone, the same two films on ideal white, and the analytical infinitely thick lower film. Separate source spectra; never volume-mixed."));
        ui.small(tr("Select two independently admitted K/S slots above (the same slot is also valid for a split-layer comparison). Both are homogeneous passive diffuse films under common length units and declared origin. Select or import the opaque support in the backing controls above."));
        let mut dirty = false;
        ui.horizontal_wrapped(|ui| {
            dirty |= Self::select(ui, tr("Upper source"), slots, &mut self.top);
            dirty |= ui
                .add(
                    egui::DragValue::new(&mut self.top_d)
                        .range(0.0..=mix::MAX_THICKNESS)
                        .speed(0.001)
                        .prefix(tr("Upper thickness ")),
                )
                .changed();
        });
        ui.horizontal_wrapped(|ui| {
            dirty |= Self::select(ui, tr("Lower source"), slots, &mut self.lower);
            dirty |= ui
                .add(
                    egui::DragValue::new(&mut self.lower_d)
                        .range(0.0..=mix::MAX_THICKNESS)
                        .speed(0.001)
                        .prefix(tr("Lower thickness ")),
                )
                .changed();
        });
        let swap = ui.button(tr("Reverse layer order (including thicknesses)"));
        #[cfg(test)]
        {
            self.swap_rect = Some(swap.rect);
        }
        if swap.clicked() {
            std::mem::swap(&mut self.top, &mut self.lower);
            std::mem::swap(&mut self.top_d, &mut self.lower_d);
            dirty = true;
        }
        if dirty {
            self.changed();
        }
        if let Some((top, lower)) = self.admitted(current, slots) {
            ui.small(format!(
                "{} {} / {}",
                tr("Thickness units:"),
                top.protocol().units().label(),
                lower.protocol().units().label()
            ));
        }
        if let Some(g) = &ground {
            ui.small(g.label());
        } else {
            ui.small(tr("No admitted opaque support."));
        }
        let evaluate = ui.add_enabled(
            self.admitted(current, slots).is_some() && ground.is_some(),
            egui::Button::new(tr("Compare finite backing layers")),
        );
        #[cfg(test)]
        {
            self.evaluate_rect = Some(evaluate.rect);
        }
        if evaluate.clicked() {
            self.evaluate(current, slots, ground.as_ref());
        }
        if let Some(error) = &self.status {
            ui.label(error);
        }
        let Some(r) = self.report.as_ref() else {
            return;
        };
        if !r.current(current, slots, ground.as_ref()) {
            ui.colored_label(ui.visuals().warn_fg_color,tr("Frozen prior result: current selected sources, applied protocol or support changed. Recalculate explicitly for the new inputs."));
        } else {
            ui.small(tr("Result matches current admitted source/support identities; still a detached study."));
        }
        ui.small(format!("{} {}    {} {}", tr("Upper:"), r.top.name(), tr("Lower:"), r.lower.name()));
        let limit_difference =
            r.result.max_limit_difference().map(|x| format!("{x:.6e}")).unwrap_or_else(|| tr("Undefined").to_owned());
        ui.small(format!(
            "{} {:.6e}; {} {}; {} {}/{}",
            tr("Max |white − selected support|"),
            r.result.max_support_difference(),
            tr("Max |finite − infinite lower| on defined bands"),
            limit_difference,
            tr("Undefined infinite bands"),
            r.result.missing_limit_bands(),
            mix::N
        ));
        self::plot(ui, &r.result);
        ui.add(egui::Slider::new(&mut self.band, 0..=mix::N - 1).text(tr("5 nm band index (0 = 380 nm)")));
        if let Some(b) = r.result.bands.get(self.band) {
            band_ui(ui, b);
        }
        ui.small(format!(
            "{} {:.3e}",
            tr("Maximum unit incident energy closure residual:"),
            r.result.max_balance_error
        ));
        let copy = ui.button(tr("Copy exact finite-backing report"));
        #[cfg(test)]
        {
            self.copy_rect = Some(copy.rect);
        }
        if copy.clicked() {
            ui.ctx().copy_text(r.text());
        }
        ui.small(tr("Analytical infinite lower reflectance is undefined for K=S=0; zero thickness, actual finite thickness and infinite optical thickness are separate concepts. No spectral inference from RGB, interface Fresnel/gloss, wet/dry conversion, calibration, CIE swatch or painting action."));
    }
}

fn shares_ui(ui: &mut Ui, label: &str, v: Shares) {
    ui.label(label);
    ui.monospace(format!("{:.7}", v.reflected));
    ui.monospace(format!("{:.7}", v.upper_loss));
    ui.monospace(format!("{:.7}", v.lower_loss));
    ui.monospace(format!("{:.7}", v.support_loss));
    ui.end_row();
}
fn band_ui(ui: &mut Ui, b: &BandStudy) {
    ui.strong(format!("{} nm", b.nm));
    ui.small(format!(
        "{} {:.7} / {:.7}    {} {:.7} / {:.7}",
        tr("Upper R/T"),
        b.upper.reflectance,
        b.upper.transmittance,
        tr("Lower R/T"),
        b.lower.reflectance,
        b.lower.transmittance
    ));
    let inf = b.lower_infinite.map(|x| format!("{x:.7}")).unwrap_or_else(|| tr("Undefined (K=S=0)").to_owned());
    ui.small(format!(
        "{} {:.7}    {} {:.7}    {} {}",
        tr("Lower-layer return on selected support"),
        b.lower_return,
        tr("on ideal white"),
        b.lower_on_white,
        tr("infinite"),
        inf
    ));
    egui::Grid::new("finite backing band shares").striped(true).show(ui, |ui| {
        for heading in [tr("Comparison"), tr("Returned"), tr("Upper loss"), tr("Lower loss"), tr("Support loss")] {
            ui.strong(heading);
        }
        ui.end_row();
        shares_ui(ui, tr("Finite pair · support"), b.finite);
        shares_ui(ui, tr("Finite pair · white"), b.white);
        shares_ui(ui, tr("Upper alone · support"), b.upper_only);
        if let Some(inf) = b.infinite {
            shares_ui(ui, tr("Infinite lower"), inf);
        } else {
            ui.label(tr("Infinite lower: undefined"));
            ui.end_row();
        }
    });
}
fn plot(ui: &mut Ui, study: &Study) {
    let (frame, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(40., 780.), 156.), Sense::hover());
    let r = Rect::from_min_max(frame.min + vec2(24., 10.), frame.max - vec2(8., 24.));
    let painter = ui.painter().with_clip_rect(frame.intersect(ui.clip_rect()));
    let ink = ui.visuals().text_color();
    for v in [0., 0.5, 1.] {
        let y = r.bottom() - v * r.height();
        painter.line_segment([pos2(r.left(), y), pos2(r.right(), y)], Stroke::new(0.8, ink.gamma_multiply(0.3)));
        painter.text(
            pos2(r.left() - 3., y),
            egui::Align2::RIGHT_CENTER,
            format!("{v:.1}"),
            egui::FontId::proportional(9.),
            ink,
        );
    }
    let x = |i: usize| r.left() + r.width() * i as f32 / (mix::N - 1) as f32;
    for (i, label) in [(0, "380"), (40, "580"), (80, "780 nm")] {
        painter.text(
            pos2(x(i), r.bottom() + 4.),
            egui::Align2::CENTER_TOP,
            label,
            egui::FontId::proportional(10.),
            ink,
        );
    }
    let finite = Color32::from_rgb(76, 159, 224);
    let white = ink.gamma_multiply(0.65);
    let alone = Color32::from_rgb(201, 142, 73);
    let limit = Color32::from_rgb(164, 120, 213);
    let draw = |get: fn(&BandStudy) -> Option<f64>, colour: Color32, kind: u8| {
        for (i, (a, b)) in study.bands.iter().zip(study.bands.iter().skip(1)).enumerate() {
            if kind == 1 && i % 2 == 1 || kind == 2 && i % 3 == 2 {
                continue;
            }
            if let (Some(a), Some(b)) = (get(a), get(b)) {
                let a = pos2(x(i), r.bottom() - r.height() * a as f32);
                let b = pos2(x(i + 1), r.bottom() - r.height() * b as f32);
                painter.line_segment([a, b], Stroke::new(if kind == 0 { 2. } else { 1.5 }, colour));
            }
        }
    };
    draw(|b| Some(b.white.reflected), white, 1);
    draw(|b| Some(b.upper_only.reflected), alone, 2);
    draw(|b| b.infinite.map(|f| f.reflected), limit, 1);
    draw(|b| Some(b.finite.reflected), finite, 0);
    ui.horizontal_wrapped(|ui| {
        for (colour, label) in [
            (finite, tr("Solid · finite pair")),
            (white, tr("Dashed · ideal white")),
            (alone, tr("Dashed · upper alone")),
            (limit, tr("Dashed · infinite lower")),
        ] {
            ui.colored_label(colour, label);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, OutputCommand, PointerButton, Pos2, RawInput};
    use std::fmt::Write as _;
    fn frame(
        ctx: &Context,
        p: &mut LayerPanel,
        slots: &[Option<Slot>; SLOTS],
        g: Ground,
        events: Vec<Event>,
    ) -> Vec<OutputCommand> {
        let mut out = ctx.run_ui(
            RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 1600.))),
                events,
                ..Default::default()
            },
            |ui| p.show(ui, true, slots, Some(g.clone())),
        );
        let drew = !out.shapes.is_empty();
        out.textures_delta.clear();
        assert!(drew);
        out.platform_output.commands
    }
    fn click(
        ctx: &Context,
        p: &mut LayerPanel,
        slots: &[Option<Slot>; SLOTS],
        g: Ground,
        r: Rect,
    ) -> Vec<OutputCommand> {
        let at = r.center();
        let events = |pressed| {
            vec![
                Event::PointerMoved(at),
                Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ]
        };
        frame(ctx, p, slots, g.clone(), events(true));
        let out = frame(ctx, p, slots, g.clone(), events(false));
        frame(ctx, p, slots, g, vec![]);
        out
    }
    #[test]
    fn native_finite_backing_layer_controls_exact_slots_order_stale_and_copy() {
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut p = LayerPanel::default();
        let parent = PigmentPanel::default();
        let slots = parent.pigments.clone();
        let original = slots.clone();
        let g = Ground::Ideal(0.22);
        for _ in 0..3 {
            frame(&ctx, &mut p, &slots, g.clone(), vec![]);
        }
        let r = p.evaluate_rect.unwrap();
        click(&ctx, &mut p, &slots, g.clone(), r);
        let report = p.report.as_ref().unwrap();
        let prior = report.result.clone();
        let text = report.text();
        assert_eq!(report.top, slots[0].clone().unwrap());
        assert_eq!(report.lower, slots[1].clone().unwrap());
        assert_eq!(slots, original);
        assert!(report.current(true, &slots, Some(&g)));
        let different_g = Ground::Ideal(0.6);
        frame(&ctx, &mut p, &slots, different_g.clone(), vec![]);
        assert!(!p.report.as_ref().unwrap().current(true, &slots, Some(&different_g)));
        let r = p.copy_rect.unwrap();
        assert!(
            click(&ctx, &mut p, &slots, different_g.clone(), r)
                .iter()
                .any(|c| matches!(c,OutputCommand::CopyText(s) if s==&text))
        );
        assert_eq!(p.report.as_ref().unwrap().result, prior);
        frame(&ctx, &mut p, &slots, g.clone(), vec![]);
        let r = p.swap_rect.unwrap();
        click(&ctx, &mut p, &slots, g.clone(), r);
        assert_eq!((p.top, p.lower, p.top_d, p.lower_d), (1, 0, 0.6, 0.25));
        assert!(p.report.is_none());
        let r = p.evaluate_rect.unwrap();
        click(&ctx, &mut p, &slots, g.clone(), r);
        let reversed = p.report.as_ref().unwrap();
        assert!(
            reversed
                .result
                .bands
                .iter()
                .zip(&prior.bands)
                .any(|(a, b)| (a.finite.reflected - b.finite.reflected).abs() > 1e-5)
        );
        let mut removed = slots.clone();
        removed[1] = None;
        frame(&ctx, &mut p, &removed, g.clone(), vec![]);
        assert!(!p.report.as_ref().unwrap().current(true, &removed, Some(&g)));
        let r = p.evaluate_rect.unwrap();
        click(&ctx, &mut p, &removed, g, r);
        assert_eq!(
            p.report.as_ref().unwrap().top,
            slots[1].clone().unwrap(),
            "disabled stale source cannot recalculate or replace frozen report"
        );
    }

    #[test]
    fn native_finite_backing_admitted_csv_and_spectral_support_exact_custody() {
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let protocol = Protocol::new(
            Units::PerMillimeter,
            Origin::DeclaredMeasured,
            "Fixture medium",
            "Fixture shared diffuse measurements",
        )
        .unwrap();
        let csv = |k: &str, s: &str| {
            let mut text = format!("{}\n", Units::PerMillimeter.csv_header());
            for nm in mix::wavelengths() {
                let _ = writeln!(text, "{nm},{k},{s}");
            }
            text.into_bytes()
        };
        // Original synthetic fixture rows test only the declared-data route;
        // they are not actual measured paint samples.
        let a = csv("0.2", "0.9");
        let b = csv("0.8", "1.7");
        let top = Slot::csv("Upper fixture", protocol.clone(), &a).unwrap();
        let lower = Slot::csv("Lower fixture", protocol.clone(), &b).unwrap();
        let slots = [Some(top.clone()), Some(lower.clone()), None, None];
        let mut support = String::from("wavelength_nm,reflectance_fraction\n");
        for (i, nm) in mix::wavelengths().into_iter().enumerate() {
            let _ = writeln!(support, "{nm},{}", 0.1 + 0.8 * i as f64 / (mix::N - 1) as f64);
        }
        let method =
            Method::new(Geometry::FortyFive0, MeasuredBacking::Opaque, Uv::Controlled, "Fixture backing setup")
                .unwrap();
        let actual = Reflectance::from_csv(
            "Original synthetic support fixture",
            support.as_bytes(),
            method,
            MeasureOrigin::Synthetic,
            true,
        )
        .unwrap();
        let g = Ground::Imported(Box::new(actual.clone()));
        let mut p = LayerPanel::default();
        for _ in 0..3 {
            frame(&ctx, &mut p, &slots, g.clone(), vec![]);
        }
        let r = p.evaluate_rect.unwrap();
        click(&ctx, &mut p, &slots, g.clone(), r);
        let report = p.report.as_ref().unwrap();
        assert_eq!((report.top.clone(), report.lower.clone()), (top, lower));
        assert_eq!(report.ground, g);
        assert_eq!(report.result.bands.iter().map(|b| b.support).collect::<Vec<_>>(), actual.values().to_vec());
        assert!(report.current(true, &slots, Some(&g)));
        assert!(report.text().contains(&layers::csv_source_sha256(&report.top).unwrap()));
        // Same name and coefficients, different original CSV bytes: not
        // interchangeable with the frozen exact source identity.
        let new = Slot::csv("Upper fixture", protocol, &csv(".2", "0.9")).unwrap();
        let old = report.top.coefficients().clone();
        assert_eq!(new.coefficients(), &old);
        let replaced = [Some(new), slots[1].clone(), None, None];
        assert!(!report.current(true, &replaced, Some(&g)));
        assert!(!report.current(false, &slots, Some(&g)));
    }
}
