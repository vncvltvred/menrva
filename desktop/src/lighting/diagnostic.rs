//! A small read-only environment study inside the Lighting Studio's existing
//! scroll owner. No panorama loading, new render or artwork/brush changes.

use egui::{Color32, Response, Sense, Ui, vec2};
use menrva_core::{CanvasSession, ModelEnvironmentCompass, ModelEnvironmentCompassUnavailable, tr};

fn number(value: f64) -> String {
    if value == 0.0 || (0.001..100.0).contains(&value) { format!("{value:.3}") } else { format!("{value:.3e}") }
}

fn contrast(value: Option<f64>) -> String {
    value.map_or_else(|| tr("undefined (dark)").to_owned(), |v| format!("{:+.1}%", 100.0 * v))
}

/// One common scale for the illustrative sRGB swatches, so a normal facing a
/// dimmer or more tinted part of the environment is not normalized on its own.
fn swatch(rgb: [f32; 3], white: f32) -> Color32 {
    let rgb = if white > 0.0 {
        rgb.map(|c| (255.0 * menrva_engine::profile::encode((c / white).clamp(0.0, 1.0))).round() as u8)
    } else {
        [0; 3]
    };
    Color32::from_rgb(rgb[0], rgb[1], rgb[2])
}

fn report(ui: &mut Ui, report: &ModelEnvironmentCompass) {
    ui.strong(report.environment_name.as_deref().unwrap_or(tr("Neutral preview environment")));
    ui.small(if report.studio_axes { tr("Current studio camera axes") } else { tr("Current model camera axes") });
    ui.small(tr("Six virtual white matte planes, lit by the applied environment's diffuse approximation only."));
    ui.small(tr(
        "Relative linear RGB and sRGB-weighted Y before exposure, not measured lux, global extrema or model pixels.",
    ));
    ui.small(tr("Point lights, gloss, geometry, occlusion and pigment are excluded."));
    let white = report.linear_rgb.iter().flatten().copied().fold(0.0f32, f32::max);
    let peak = report.relative_y.iter().copied().fold(0.0f64, f64::max);
    ui.small(tr(
        "Illustrative sRGB swatches use one common maximum channel. Value bars share the six-plane maximum Y.",
    ));
    for (i, label) in
        [tr("Right (+X)"), tr("Left (-X)"), tr("Up (+Y)"), tr("Down (-Y)"), tr("Toward viewer (+Z)"), tr("Away (-Z)")]
            .into_iter()
            .enumerate()
    {
        let rgb = report.linear_rgb[i];
        let y = report.relative_y[i];
        ui.label(label);
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(vec2(24.0, 15.0), Sense::hover());
            ui.painter().rect_filled(rect, 2.0, swatch(rgb, white));
            let (bar, _) = ui.allocate_exact_size(vec2(54.0, 8.0), Sense::hover());
            ui.painter().rect_filled(bar, 1.0, Color32::from_gray(55));
            let fill = if peak > 0.0 { (y / peak) as f32 } else { 0.0 };
            ui.painter().rect_filled(
                egui::Rect::from_min_size(bar.min, vec2(bar.width() * fill, bar.height())),
                1.0,
                Color32::from_gray(205),
            );
            ui.monospace(format!("Y {}", number(y)));
        });
        ui.small(format!(
            "RGB {}  {}  {}",
            number(f64::from(rgb[0])),
            number(f64::from(rgb[1])),
            number(f64::from(rgb[2]))
        ));
        ui.add_space(5.0);
    }
    ui.label(format!("{} {}", tr("Current exposure setting"), number(f64::from(report.exposure))));
    ui.small(tr("Exposure-scaled Y (same six-plane order):"));
    ui.small(report.relative_y.map(|y| number(y * f64::from(report.exposure))).join(" · "));
    ui.label(format!(
        "{} {}",
        tr("Six-plane minimum / maximum Y"),
        report
            .six_plane_fill_ratio
            .map_or_else(|| tr("undefined (dark)").to_owned(), |ratio| format!("{:.1}%", ratio * 100.0)),
    ));
    ui.small(tr("Signed opposite-plane contrast (first normal minus opposite, divided by their sum):"));
    for (label, value) in [
        ("+X / -X", report.opposite_contrast[0]),
        ("+Y / -Y", report.opposite_contrast[1]),
        ("+Z / -Z", report.opposite_contrast[2]),
    ] {
        ui.small(format!("{label}  {}", contrast(value)));
    }
}

fn unavailable(ui: &mut Ui, error: ModelEnvironmentCompassUnavailable) {
    let message = match error {
        ModelEnvironmentCompassUnavailable::NoModel => tr("Open a 3D model first."),
        ModelEnvironmentCompassUnavailable::AwaitingView => tr("Waiting for the model view."),
        ModelEnvironmentCompassUnavailable::AwaitingEnvironment => tr("Waiting for the new environment to be applied."),
        ModelEnvironmentCompassUnavailable::EnvironmentNotApplied => {
            tr("The saved environment source has not been applied yet.")
        }
        ModelEnvironmentCompassUnavailable::InvalidLight => {
            tr("The applied light could not be represented by finite relative values.")
        }
    };
    ui.label(message);
}

/// The closed heading does not even ask the model owner for a report.
pub(super) fn show(ui: &mut Ui, session: &CanvasSession) -> Response {
    egui::CollapsingHeader::new(tr("Environment value compass"))
        .id_salt("environment value compass") // i18n: literal — stable widget ID
        .default_open(false)
        .show(ui, |ui| match session.model_environment_compass() {
            Ok(value) => report(ui, &value),
            Err(error) => unavailable(ui, error),
        })
        .header_response
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, RawInput, Rect, pos2};

    fn contains_text(output: &egui::FullOutput, label: &str) -> bool {
        fn seen(shape: &egui::Shape, label: &str) -> bool {
            match shape {
                egui::Shape::Text(t) => t.galley.text().contains(label),
                egui::Shape::Vec(v) => v.iter().any(|s| seen(s, label)),
                _ => false,
            }
        }
        output.shapes.iter().any(|shape| seen(&shape.shape, label))
    }

    #[test]
    fn native_environment_compass_defaults_closed_and_discloses_actual_pending_source() {
        let obj = b"v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nf 1/1 2/2 3/3 4/4\n";
        let s = CanvasSession::open_model(obj.to_vec(), "plane.obj".into(), Vec::new(), "Study".into(), 64).unwrap();
        let hdr = menrva_engine::environment::write_hdr(&menrva_engine::environment::Equirect::uniform([0.5; 3]));
        assert!(s.set_model_environment("Pending".into(), hdr));
        let before = (s.info().revision, s.model_environment(), s.model_lights(), s.model_channel());
        assert_eq!(s.model_environment_compass(), Err(ModelEnvironmentCompassUnavailable::AwaitingEnvironment));
        let ctx = egui::Context::default();
        crate::look::install_fonts_now(&ctx);
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(340.0, 500.0));
        let mut tick = 0;
        let mut frame = |events| {
            tick += 1;
            let mut rect = Rect::NOTHING;
            let mut output = ctx.run_ui(
                RawInput { screen_rect: Some(screen), time: Some(tick as f64 / 60.0), events, ..Default::default() },
                |ui| {
                    rect = show(ui, &s).rect;
                },
            );
            output.textures_delta.clear();
            (rect, output)
        };
        let message = tr("Waiting for the new environment to be applied.");
        frame(Vec::new());
        let (header, output) = frame(Vec::new());
        assert!(contains_text(&output, tr("Environment value compass")));
        assert!(!contains_text(&output, message), "closed body is not drawn");
        let at = header.center();
        let button = |pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        frame(vec![Event::PointerMoved(at), button(true)]);
        frame(vec![button(false)]);
        for _ in 0..20 {
            frame(Vec::new());
        }
        let (_, output) = frame(Vec::new());
        assert!(contains_text(&output, message), "actual current pending owner, not stale values");
        assert!(!contains_text(&output, tr("Six-plane minimum / maximum Y")));
        assert_eq!((s.info().revision, s.model_environment(), s.model_lights(), s.model_channel()), before);
    }
}
