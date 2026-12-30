//! Optional smooth lossless angular dielectric boundary. The independent
//! depolarized-return budget is not the adjacent normal-interface stack.
use egui::{Color32, Sense, Stroke, Ui, pos2, vec2};
use menrva_core::{
    munsell::spectral::sampled_metric_text,
    paint_film_lab::fresnel_polarization::{
        self as lab, Angles, Incident, Input, MAX_INCIDENCE, Observation, PROFILE_SAMPLES,
    },
    tr,
};

const S: Color32 = Color32::from_rgb(91, 169, 212);
const P: Color32 = Color32::from_rgb(222, 174, 91);

#[derive(Default)]
pub(super) struct AngularInterfacePanel {
    enabled: bool,
    input: Input,
    // The curve depends only on both existing declared indices, not
    // the incident polarization, angle, return budget or analyzer.
    curve: Option<([u64; 2], [[f64; 2]; PROFILE_SAMPLES])>,
    #[cfg(test)]
    rebuilds: usize,
    #[cfg(test)]
    buttons: [Option<egui::Rect>; 10],
    #[cfg(test)]
    analyzer_id: Option<egui::Id>,
    #[cfg(test)]
    copy_rect: Option<egui::Rect>,
}
impl AngularInterfacePanel {
    #[cfg(test)]
    pub(super) fn evidence(&self, indices: [f64; 2]) -> (Input, Option<Observation>, usize) {
        (self.input, self.enabled.then(|| lab::observe(indices, self.input)).and_then(Result::ok), self.rebuilds)
    }
    #[cfg(test)]
    pub(super) fn button_rect(&self, i: usize) -> Option<egui::Rect> {
        self.buttons.get(i).copied().flatten()
    }
    fn refresh_curve(&mut self, indices: [f64; 2]) -> Result<(), lab::Error> {
        let key = indices.map(f64::to_bits);
        if self.curve.as_ref().is_none_or(|(old, _)| *old != key) {
            self.curve = Some((key, lab::profile(indices)?));
            #[cfg(test)]
            {
                self.rebuilds += 1;
            }
        }
        Ok(())
    }

    pub(super) fn show(&mut self, ui: &mut Ui, indices: [f64; 2]) {
        let _enable = ui.checkbox(&mut self.enabled, tr("Explore angular reflection and ideal polarization"));
        #[cfg(test)]
        {
            self.buttons = [None; 10];
            self.buttons[0] = Some(_enable.rect);
            self.analyzer_id = None;
            self.copy_rect = None;
        }
        if !self.enabled {
            self.curve = None;
            return;
        }
        ui.small(tr("The same two declared refractive indices above define one smooth lossless boundary. Angle is from the normal; s is perpendicular to the incidence plane, p is in that plane. This excludes pigment, roughness, wavelength dependence, phase and real varnish behavior."));
        let a = match lab::angles(indices) {
            Ok(a) => a,
            Err(e) => {
                self.curve = None;
                ui.colored_label(ui.visuals().warn_fg_color, error(e));
                return;
            }
        };
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Angle of incidence °"));
            ui.add(
                egui::DragValue::new(&mut self.input.incidence).range(0.0..=MAX_INCIDENCE).speed(0.1).max_decimals(6),
            );
            let normal = ui.button(tr("Normal"));
            #[cfg(test)]
            {
                self.buttons[1] = Some(normal.rect);
            }
            if normal.clicked() {
                self.input.incidence = 0.;
            }
            let b = ui.add_enabled(a.brewster.is_some(), egui::Button::new(tr("Brewster angle")));
            #[cfg(test)]
            {
                self.buttons[2] = Some(b.rect);
            }
            if b.clicked()
                && let Some(v) = a.brewster
            {
                self.input.incidence = v;
            }
            let c =
                ui.add_enabled(a.critical.is_some_and(|v| v <= MAX_INCIDENCE), egui::Button::new(tr("Critical angle")));
            #[cfg(test)]
            {
                self.buttons[3] = Some(c.rect);
            }
            if c.clicked()
                && let Some(v) = a.critical.filter(|v| *v <= MAX_INCIDENCE)
            {
                self.input.incidence = v;
            }
        });
        let angle_text = |name: &str, value: Option<f64>| match value {
            Some(v) => format!("{name}: {v:.6}°"),
            None => format!("{name}: {}", tr("not defined for this case")),
        };
        ui.small(angle_text(tr("Analytical Brewster angle"), a.brewster));
        ui.small(angle_text(tr("Analytical critical angle"), a.critical));
        if a.critical.is_some_and(|v| v > MAX_INCIDENCE) {
            ui.small(tr("Critical angle is beyond this study's admitted incidence range."));
        }
        ui.small(tr("The matching-index limit has no distinguished Brewster or critical angle. Exact analytical buttons do not round to the plotted angles."));

        ui.separator();
        ui.strong(tr("Independent hypothetical analyzer observations"));
        ui.small(tr("The return fraction below is an independent budget of the first-pass transmitted power assumed already escaped and fully depolarized. It is not the attenuation or backing model above; no extra Fresnel passes or scattering law are being solved."));
        ui.horizontal_wrapped(|ui| {
            for (i, (kind, name)) in [
                (Incident::S, tr("Pure incident s")),
                (Incident::P, tr("Pure incident p")),
                (Incident::Unpolarized, tr("Unpolarized incidence")),
            ]
            .into_iter()
            .enumerate()
            {
                let r = ui.selectable_label(self.input.incident == kind, name);
                #[cfg(test)]
                {
                    self.buttons[4 + i] = Some(r.rect);
                }
                #[cfg(not(test))]
                let _ = i;
                if r.clicked() {
                    self.input.incident = kind;
                }
            }
        });
        ui.add(
            egui::Slider::new(&mut self.input.escaped_share, 0.0..=1.)
                .text(tr("Hypothetical depolarized return share")),
        );
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Analyzer axis from reflected s °"));
            let former = ui.style().number_formatter.clone();
            let _axis = ui.add(
                egui::DragValue::new(&mut self.input.analyzer)
                    .range(0.0..=180.)
                    .speed(0.1)
                    .max_decimals(3)
                    .custom_formatter(move |value, decimals| {
                        analyzer_angle_text(value, former.format(value, decimals))
                    }),
            );
            #[cfg(test)]
            {
                self.analyzer_id = Some(_axis.id);
            }
            let s = ui.button(tr("Analyzer s (0°)"));
            #[cfg(test)]
            {
                self.buttons[7] = Some(s.rect);
            }
            if s.clicked() {
                self.input.analyzer = 0.;
            }
            let p = ui.button(tr("Analyzer p (90°)"));
            #[cfg(test)]
            {
                self.buttons[8] = Some(p.rect);
            }
            if p.clicked() {
                self.input.analyzer = 90.;
            }
            let no_body = ui.button(tr("No depolarized return"));
            #[cfg(test)]
            {
                self.buttons[9] = Some(no_body.rect);
            }
            if no_body.clicked() {
                self.input.escaped_share = 0.;
            }
        });
        let result = match lab::observe(indices, self.input) {
            Ok(v) => v,
            Err(e) => {
                ui.colored_label(ui.visuals().warn_fg_color, error(e));
                return;
            }
        };
        if let Err(e) = self.refresh_curve(indices) {
            self.curve = None;
            ui.colored_label(ui.visuals().warn_fg_color, error(e));
            return;
        }
        ui.separator();
        ui.strong(tr("Smooth boundary · separate pure-axis power fractions"));
        let f = result.boundary;
        egui::Grid::new("angular-interface-power").striped(true).show(ui, |ui| {
            ui.label(tr("Incident axis"));
            ui.label(tr("Reflected"));
            ui.label(tr("Transmitted"));
            ui.end_row();
            for ((name, color), (reflected, transmitted)) in
                [(tr("s axis"), S), (tr("p axis"), P)].into_iter().zip(f.reflected.into_iter().zip(f.transmitted))
            {
                ui.colored_label(color, name);
                ui.monospace(format!("{reflected:.8}"));
                ui.monospace(format!("{transmitted:.8}"));
                ui.end_row();
            }
        });
        if f.critical_or_beyond {
            ui.strong(tr("Critical limit or total internal reflection: no forward propagating normal power."));
        }
        ui.small(angle_text(tr("Refracted direction"), f.refraction));
        if let Some((_, profile)) = &self.curve {
            ui.horizontal_wrapped(|ui| {
                ui.colored_label(S, tr("s reflectance"));
                ui.colored_label(P, tr("p reflectance"));
            });
            ui.small(tr("Incidence 0° to 89.9° · reflected fraction 0 to 1. Dots are the exact current values; sampled curve is only a guide."));
            chart(ui, profile, self.input.incidence, result, a);
        }
        ui.separator();
        ui.strong(tr("Virtual return budget · normalized incident power"));
        for (caption, value) in [
            (tr("Reflected s contribution"), result.specular[0]),
            (tr("Reflected p contribution"), result.specular[1]),
            (tr("First-pass transmitted"), result.transmitted),
            (tr("Already-escaped depolarized return"), result.escaped_return),
            (tr("Unreturned"), result.unreturned),
            (tr("Total return"), result.returned),
        ] {
            metric(ui, caption, value);
        }
        ui.small(tr("Total return plus unreturned equals one. First-pass transmission is a separate intermediate amount, not a fourth final contribution."));
        ui.strong(tr("Two orthogonal ideal analyzer readings"));
        metric(ui, tr("Selected analyzer"), result.analyzer_pair[0]);
        metric(ui, tr("Orthogonal analyzer"), result.analyzer_pair[1]);
        if let Some(d) = result.linear_polarization {
            metric(ui, tr("Virtual degree of linear polarization"), d);
        } else {
            ui.small(tr("Degree of linear polarization is undefined without returned power."));
        }
        ui.small(tr("The two ideal analyzer readings sum to the modeled return. Exact crossed axes remove the corresponding specular term, while a representable small departure can yield nonzero numerical power. With unpolarized incidence either reflected component can survive. Real paint can depolarize or retain polarization differently, and rough multi-angle surfaces and nonideal cameras are not modeled."));
        let copy = ui.button(tr("Copy current ideal analyzer observation"));
        #[cfg(test)]
        {
            self.copy_rect = Some(copy.rect);
        }
        if copy.clicked() {
            ui.ctx().copy_text(observation_receipt(indices, self.input, result));
        }
        ui.hyperlink_to(
            tr("Oil-painting polarization measurements · Grillini et al. (2024)"),
            "https://doi.org/10.1371/journal.pone.0303018",
        );
        ui.hyperlink_to(
            tr("Reflection component separation · Nayar et al. (1997)"),
            "https://cave.cs.columbia.edu/old/publications/pdfs/Nayar_IJCV97.pdf",
        );
    }
}

fn error(e: lab::Error) -> &'static str {
    match e {
        lab::Error::Index => tr("Invalid virtual refractive index; use finite values from 1 to 4."),
        lab::Error::Incidence => tr("Invalid incidence; use a finite angle from 0° to 89.9°."),
        lab::Error::Analyzer => tr("Invalid analyzer; use a finite angle from 0° to 180°."),
        lab::Error::ReturnShare => tr("Invalid virtual return share; use a finite value from 0 to 1."),
        lab::Error::Numerical => tr("Angular interface calculation outside the admitted numerical bounds."),
    }
}
// Preserve the ordinary angle control's format but do not display an
// actually near-cardinal angle as an exact axis. Use the shorter
// round-trip representation, including scientific notation if needed.
fn analyzer_angle_text(value: f64, ordinary: String) -> String {
    if ordinary.parse::<f64>().ok().is_some_and(|v| v != value && [0., 45., 90., 135., 180.].contains(&v)) {
        let decimal = value.to_string();
        let exponent = format!("{value:e}");
        if exponent.len() < decimal.len() { exponent } else { decimal }
    } else {
        ordinary
    }
}
fn observation_receipt(indices: [f64; 2], input: Input, result: Observation) -> String {
    let incident = match input.incident {
        Incident::S => "s",
        Incident::P => "p",
        Incident::Unpolarized => "unpolarized",
    };
    let optional = |v: Option<f64>| v.map(|v| format!("{v:.17e}")).unwrap_or_else(|| "undefined".into());
    format!(
        "menrva_virtual_ideal_angular_analyzer_v1\nscope\tideal_smooth_lossless_boundary_independent_depolarized_budget_no_measurement_or_camera_calibration\nincident_index\t{:.17e}\ntransmitted_index\t{:.17e}\nincidence_degrees\t{:.17e}\nincident_polarization\t{incident}\nanalyzer_degrees_from_s\t{:.17e}\nescaped_share\t{:.17e}\nrefraction_degrees\t{}\ncritical_or_beyond\t{}\nboundary_s_reflectance\t{:.17e}\nboundary_p_reflectance\t{:.17e}\nboundary_s_transmittance\t{:.17e}\nboundary_p_transmittance\t{:.17e}\nweighted_specular_s\t{:.17e}\nweighted_specular_p\t{:.17e}\nfirst_pass_transmitted\t{:.17e}\nescaped_return\t{:.17e}\nunreturned\t{:.17e}\nreturned\t{:.17e}\nselected_analyzer_power\t{:.17e}\northogonal_analyzer_power\t{:.17e}\nideal_linear_polarization\t{}\n", // i18n: literal — canonical numerical clipboard receipt.
        indices[0],
        indices[1],
        input.incidence,
        input.analyzer,
        input.escaped_share,
        optional(result.boundary.refraction),
        result.boundary.critical_or_beyond,
        result.boundary.reflected[0],
        result.boundary.reflected[1],
        result.boundary.transmitted[0],
        result.boundary.transmitted[1],
        result.specular[0],
        result.specular[1],
        result.transmitted,
        result.escaped_return,
        result.unreturned,
        result.returned,
        result.analyzer_pair[0],
        result.analyzer_pair[1],
        optional(result.linear_polarization)
    )
}
fn metric(ui: &mut Ui, label: &str, value: f64) {
    ui.label(format!("{label}: {}", sampled_metric_text(value, 8)));
}
fn chart(ui: &mut Ui, profile: &[[f64; 2]; PROFILE_SAMPLES], incidence: f64, current: Observation, angles: Angles) {
    let (r, _) = ui.allocate_exact_size(vec2(ui.available_width().clamp(1., 480.), 128.), Sense::hover());
    let painter = ui.painter_at(r);
    painter.rect_filled(r, 1., ui.visuals().extreme_bg_color);
    let x = |angle: f64| r.left() + r.width() * (angle / MAX_INCIDENCE) as f32;
    let y = |v: f64| r.bottom() - r.height() * v as f32;
    let point = |i: usize, v: f64| pos2(x(i as f64 * MAX_INCIDENCE / (PROFILE_SAMPLES - 1) as f64), y(v));
    for (polarized_p, ink) in [(false, S), (true, P)] {
        for (i, [left, right]) in profile.array_windows().enumerate() {
            let power = |[s, p]: &[f64; 2]| if polarized_p { *p } else { *s };
            painter.line_segment([point(i, power(left)), point(i + 1, power(right))], Stroke::new(1.5, ink));
        }
    }
    for angle in [angles.brewster, angles.critical].into_iter().flatten().filter(|v| *v <= MAX_INCIDENCE) {
        painter.line_segment(
            [pos2(x(angle), r.top()), pos2(x(angle), r.bottom())],
            Stroke::new(1., ui.visuals().widgets.noninteractive.bg_stroke.color),
        );
    }
    let marker = x(incidence);
    painter.line_segment(
        [pos2(marker, r.top()), pos2(marker, r.bottom())],
        Stroke::new(1., ui.visuals().selection.stroke.color),
    );
    painter.circle_filled(pos2(marker, y(current.boundary.reflected[0])), 3.5, S);
    painter.circle_stroke(pos2(marker, y(current.boundary.reflected[1])), 4., Stroke::new(1.5, P));
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, Rect, Shape};

    fn former_profile(indices: [f64; 2]) -> [[f64; 2]; PROFILE_SAMPLES] {
        std::array::from_fn(|i| {
            lab::boundary(indices, i as f64 * MAX_INCIDENCE / (PROFILE_SAMPLES - 1) as f64).unwrap().reflected
        })
    }

    #[test]
    fn native_fresnel_analyzer_tiny_direct_power_visible_and_exact_current_clipboard() {
        use egui::{
            FullOutput, OutputCommand,
            accesskit::{Action, ActionData, ActionRequest, TreeId},
        };
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        let indices = [1., 1.5];
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1050., 2100.));
        let mut panel = AngularInterfacePanel { enabled: true, ..Default::default() };
        let mut time = 0.;
        let mut frame = |p: &mut AngularInterfacePanel, events| {
            time += 1. / 60.;
            let mut out = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                    p.show(ui, indices)
                });
            out.textures_delta.clear();
            out
        };
        let click = |p: &mut AngularInterfacePanel,
                     at: Pos2,
                     frame: &mut dyn FnMut(&mut AngularInterfacePanel, Vec<Event>) -> FullOutput| {
            let pointer = |pressed| {
                vec![
                    Event::PointerMoved(at),
                    Event::PointerButton {
                        pos: at,
                        button: PointerButton::Primary,
                        pressed,
                        modifiers: Modifiers::NONE,
                    },
                ]
            };
            let _ = frame(p, pointer(true));
            let out = frame(p, pointer(false));
            let _ = frame(p, vec![]);
            out
        };
        let set = |p: &mut AngularInterfacePanel,
                   value: f64,
                   frame: &mut dyn FnMut(&mut AngularInterfacePanel, Vec<Event>) -> FullOutput| {
            let id = p.analyzer_id.unwrap();
            let _ = frame(
                p,
                vec![Event::AccessKitActionRequest(ActionRequest {
                    action: Action::SetValue,
                    target_tree: TreeId::ROOT,
                    target_node: id.accesskit_id(),
                    data: Some(ActionData::NumericValue(value)),
                })],
            );
            frame(p, vec![])
        };
        let copy = |p: &mut AngularInterfacePanel,
                    frame: &mut dyn FnMut(&mut AngularInterfacePanel, Vec<Event>) -> FullOutput| {
            let at = p.copy_rect.unwrap().center();
            click(p, at, frame)
                .platform_output
                .commands
                .into_iter()
                .find_map(|cmd| match cmd {
                    OutputCommand::CopyText(t) => Some(t),
                    _ => None,
                })
                .expect("actual angular analyzer clipboard")
        };
        fn contains(s: &Shape, needle: &str, clip: Rect) -> bool {
            match s {
                Shape::Text(t) => {
                    t.galley.text().contains(needle) && clip.intersects(Rect::from_min_size(t.pos, t.galley.size()))
                }
                Shape::Vec(v) => v.iter().any(|s| contains(s, needle, clip)),
                _ => false,
            }
        }
        let field = |text: &str, key: &str| {
            text.lines()
                .filter_map(|line| line.split_once('\t'))
                .find(|(name, _)| *name == key)
                .unwrap()
                .1
                .parse::<f64>()
                .unwrap()
        };
        for _ in 0..3 {
            let _ = frame(&mut panel, vec![]);
        }
        for index in [1, 5, 9] {
            let at = panel.button_rect(index).unwrap().center();
            click(&mut panel, at, &mut frame);
        }
        assert_eq!((panel.input.incidence, panel.input.incident, panel.input.escaped_share), (0., Incident::P, 0.));
        let prior_curve = panel.curve;
        let builds = panel.rebuilds;
        for (angle, expected, label) in [
            (0.001, 1.2184696790231124e-11_f64, "Selected analyzer: 1.21846968e-11"),
            (1e-7, 1.2184696791468344e-19, "Selected analyzer: 1.21846968e-19"),
        ] {
            let out = set(&mut panel, angle, &mut frame);
            assert_eq!(panel.input.analyzer.to_bits(), angle.to_bits());
            assert!(out.shapes.iter().any(|s| contains(&s.shape, label, s.clip_rect)));
            if angle == 1e-7 {
                assert!(out.shapes.iter().any(|s| contains(&s.shape, "1e-7", s.clip_rect)));
            }
            let result = lab::observe(indices, panel.input).unwrap();
            assert!((result.analyzer_pair[0] / expected - 1.).abs() < 1e-14);
            let text = copy(&mut panel, &mut frame);
            assert_eq!(field(&text, "analyzer_degrees_from_s").to_bits(), angle.to_bits());
            assert_eq!(field(&text, "selected_analyzer_power").to_bits(), result.analyzer_pair[0].to_bits());
            assert_eq!(field(&text, "orthogonal_analyzer_power").to_bits(), result.analyzer_pair[1].to_bits());
            assert_eq!(field(&text, "returned").to_bits(), result.returned.to_bits());
            assert_eq!(panel.curve, prior_curve);
            assert_eq!(panel.rebuilds, builds);
        }
        // The actual exact-axis buttons still give true extinction
        // and the independent current report reflects that change.
        let at = panel.button_rect(7).unwrap().center();
        let out = click(&mut panel, at, &mut frame);
        assert!(out.shapes.iter().any(|s| contains(&s.shape, "Selected analyzer: 0.00000000", s.clip_rect)));
        assert_eq!(field(&copy(&mut panel, &mut frame), "selected_analyzer_power").to_bits(), 0_f64.to_bits());
        let at = panel.button_rect(8).unwrap().center();
        click(&mut panel, at, &mut frame);
        assert_eq!(field(&copy(&mut panel, &mut frame), "orthogonal_analyzer_power").to_bits(), 0_f64.to_bits());
        assert_eq!(panel.curve, prior_curve);
        assert_eq!(panel.rebuilds, builds);
        let mut out =
            ctx.run_ui(RawInput { screen_rect: Some(screen), ..Default::default() }, |ui| panel.show(ui, [0.99, 1.]));
        assert!(panel.copy_rect.is_none());
        assert!(!out.platform_output.commands.iter().any(|c| matches!(c, OutputCommand::CopyText(_))));
        out.textures_delta.clear();
        eprintln!(
            "NATIVE FRESNEL DIRECT TINY ANALYZER POWER VISIBLE EXACT CURRENT COPY AND CARDINAL CONTROLS EXECUTED"
        );
    }

    #[test]
    fn native_fresnel_profile_rebuild_and_exact_current_markers_match_former_boundary_samples() {
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        let mut panel = AngularInterfacePanel { enabled: true, ..Default::default() };
        let mut time = 0.;
        let mut frame = |panel: &mut AngularInterfacePanel, indices, events| {
            time += 1. / 60.;
            let mut output = ctx.clone().run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1050., 1900.))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| panel.show(ui, indices),
            );
            output.textures_delta.clear();
            output
        };
        let pointer = |at: Pos2, pressed| {
            vec![
                Event::PointerMoved(at),
                Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ]
        };
        let assert_profile = |panel: &AngularInterfacePanel, indices: [f64; 2]| {
            let (key, profile) = panel.curve.as_ref().unwrap();
            assert_eq!(*key, indices.map(f64::to_bits));
            let former = former_profile(indices);
            for (a, b) in former.iter().zip(profile) {
                assert_eq!((*a).map(f64::to_bits), (*b).map(f64::to_bits));
            }
        };

        let indices = [1., 1.5];
        frame(&mut panel, indices, vec![]);
        frame(&mut panel, indices, vec![]);
        assert_profile(&panel, indices);
        assert_eq!(panel.rebuilds, 1);
        let original = panel.curve.as_ref().unwrap().1;
        let brewster = panel.button_rect(2).unwrap().center();
        frame(&mut panel, indices, pointer(brewster, true));
        frame(&mut panel, indices, pointer(brewster, false));
        let pure_p = panel.button_rect(5).unwrap().center();
        frame(&mut panel, indices, pointer(pure_p, true));
        frame(&mut panel, indices, pointer(pure_p, false));
        assert_eq!(panel.input.incidence.to_bits(), lab::angles(indices).unwrap().brewster.unwrap().to_bits());
        assert_eq!(panel.input.incident, Incident::P);
        assert_eq!(lab::observe(indices, panel.input).unwrap().boundary.reflected[1].to_bits(), 0_f64.to_bits());
        assert_eq!(panel.rebuilds, 1, "angle and incident controls do not rebuild the index profile");
        assert_eq!(panel.curve.as_ref().unwrap().1, original);

        let indices = [1.5, 1.];
        frame(&mut panel, indices, vec![]);
        assert_profile(&panel, indices);
        assert_eq!(panel.rebuilds, 2);
        let critical = panel.button_rect(3).unwrap().center();
        frame(&mut panel, indices, pointer(critical, true));
        frame(&mut panel, indices, pointer(critical, false));
        assert_eq!(panel.input.incidence.to_bits(), lab::angles(indices).unwrap().critical.unwrap().to_bits());
        assert!(lab::observe(indices, panel.input).unwrap().boundary.critical_or_beyond);
        assert_eq!(panel.rebuilds, 2);

        // Actual exact angular chart and marker geometry. The former
        // per-sample public boundary loop and the current admitted panel
        // profile must draw bit-identical shapes; keep off-grid analytical
        // marker coordinates from the current exact observation.
        let (former_ctx, current_ctx) = (Context::default(), Context::default());
        crate::look::install_fonts_now(&former_ctx);
        crate::look::install_fonts_now(&current_ctx);
        let mut plot_time = 0.;
        fn collect(shape: &Shape, frame: &mut Option<Rect>, circles: &mut Vec<egui::epaint::CircleShape>) {
            match shape {
                Shape::Rect(r) if r.rect.height() == 128. => *frame = Some(r.rect),
                Shape::Circle(c) if c.radius == 3.5 || c.radius == 4. => circles.push(*c),
                Shape::Vec(children) => children.iter().for_each(|s| collect(s, frame, circles)),
                _ => {}
            }
        }
        for indices in [[1.5, 1.], [1., 1.5], [4., 1.], [1., 4.], [1.8, 1.8]] {
            frame(&mut panel, indices, vec![]);
            assert_profile(&panel, indices);
            let old_profile = former_profile(indices);
            let actual = &panel.curve.as_ref().unwrap().1;
            let angles = lab::angles(indices).unwrap();
            for incidence in [Some(0.), angles.brewster, angles.critical, Some(MAX_INCIDENCE)]
                .into_iter()
                .flatten()
                .filter(|v| *v <= MAX_INCIDENCE)
            {
                let observed = lab::observe(indices, Input { incidence, ..panel.input }).unwrap();
                for width in [319.25, 480., 760.] {
                    plot_time += 1. / 60.;
                    let raw = || RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 600.))),
                        time: Some(plot_time),
                        ..Default::default()
                    };
                    let mut a =
                        former_ctx.clone().run_ui(raw(), |ui| chart(ui, &old_profile, incidence, observed, angles));
                    let mut b = current_ctx.clone().run_ui(raw(), |ui| chart(ui, actual, incidence, observed, angles));
                    a.textures_delta.clear();
                    b.textures_delta.clear();
                    assert_eq!(a.shapes, b.shapes, "actual native curve and exact current markers");
                    let mut rect = None;
                    let mut circles = Vec::new();
                    for shape in &b.shapes {
                        collect(&shape.shape, &mut rect, &mut circles);
                    }
                    let rect = rect.expect("the actual 128-point chart background");
                    assert_eq!(circles.len(), 2);
                    let x = rect.left() + rect.width() * (incidence / MAX_INCIDENCE) as f32;
                    for (axis, c) in circles.iter().enumerate() {
                        let y = rect.bottom() - rect.height() * observed.boundary.reflected[axis] as f32;
                        assert_eq!((c.center.x.to_bits(), c.center.y.to_bits()), (x.to_bits(), y.to_bits()));
                    }
                    let a_jobs = former_ctx.tessellate(a.shapes, a.pixels_per_point);
                    let b_jobs = current_ctx.tessellate(b.shapes, b.pixels_per_point);
                    assert!(!a_jobs.is_empty());
                    assert_eq!(a_jobs.len(), b_jobs.len());
                    for (a, b) in a_jobs.iter().zip(&b_jobs) {
                        assert_eq!(a.clip_rect, b.clip_rect);
                        let (egui::epaint::Primitive::Mesh(a), egui::epaint::Primitive::Mesh(b)) =
                            (&a.primitive, &b.primitive)
                        else {
                            panic!("actual angular charts use ordinary meshes");
                        };
                        assert_eq!(a.texture_id, b.texture_id);
                        assert_eq!(a.indices, b.indices);
                        assert_eq!(a.vertices, b.vertices);
                    }
                }
            }
        }

        // Invalid index owner clears the curve; a later valid index
        // rebuilds, rather than presenting stale earlier samples.
        let count = panel.rebuilds;
        frame(&mut panel, [0.99, 1.], vec![]);
        assert!(panel.curve.is_none());
        assert_eq!(panel.rebuilds, count);
        frame(&mut panel, [1., 1.5], vec![]);
        assert_profile(&panel, [1., 1.5]);
        assert_eq!(panel.rebuilds, count + 1);
        let disable = panel.button_rect(0).unwrap().center();
        frame(&mut panel, [1., 1.5], pointer(disable, true));
        frame(&mut panel, [1., 1.5], pointer(disable, false));
        assert!(!panel.enabled && panel.curve.is_none());
    }
}
