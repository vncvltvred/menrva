//! Optional selected normal-map study. Only explicit Analyze performs a
//! bounded scan; an open report's owner check never hashes/render/reads back.

use egui::{Color32, Response, Sense, Ui, vec2};
use menrva_core::{CanvasSession, ModelNormalMapStudy, ModelNormalMapStudyError, tr};
use menrva_engine::mesh::normal_diagnostic;

#[derive(Default)]
pub(super) struct NormalMapPanel {
    study: Option<ModelNormalMapStudy>,
    notice: Option<ModelNormalMapStudyError>,
    #[cfg(test)]
    analyze_rect: Option<egui::Rect>,
}

fn error_text(error: ModelNormalMapStudyError) -> &'static str {
    match error {
        ModelNormalMapStudyError::NoModel => tr("Open a 3D model first."),
        ModelNormalMapStudyError::NoMap => tr("The selected texture set has no retained normal map."),
        ModelNormalMapStudyError::InvalidMap(normal_diagnostic::Error::Dimensions) => {
            tr("Normal map dimensions exceed the supported diagnostic range.")
        }
        ModelNormalMapStudyError::InvalidMap(normal_diagnostic::Error::ByteLength) => {
            tr("The retained normal map's byte length does not match its dimensions.")
        }
        ModelNormalMapStudyError::Changed => tr("The selected normal-map owner changed. Analyze the current map."),
    }
}

fn bars<const N: usize>(ui: &mut Ui, labels: [&str; N], counts: [u32; N]) {
    let largest = counts.into_iter().max().unwrap_or(0);
    for (label, count) in labels.into_iter().zip(counts) {
        ui.horizontal(|ui| {
            ui.add_sized([70.0, 18.0], egui::Label::new(tr(label)));
            let (r, _) = ui.allocate_exact_size(vec2(76.0, 9.0), Sense::hover());
            let fill = if largest > 0 { count as f32 / largest as f32 } else { 0.0 };
            ui.painter().rect_filled(r, 1.0, Color32::from_gray(60));
            ui.painter().rect_filled(
                egui::Rect::from_min_size(r.min, vec2(r.width() * fill, r.height())),
                1.0,
                Color32::from_gray(200),
            );
            ui.monospace(count.to_string());
        });
    }
}

fn show_study(ui: &mut Ui, study: &ModelNormalMapStudy) {
    let r = &study.report;
    ui.strong(format!("{} {} · {}×{}", tr("Texture set"), study.texture_set + 1, r.side, r.side));
    ui.small(tr("All integrity counts are exact retained RGBA8 data, before filtering."));
    ui.label(format!("{}: {}", tr("Texels"), r.texels));
    ui.label(format!("{}: {}", tr("Zero-direction RGB (shader centre refusal)"), r.zero_direction_texels));
    ui.label(format!("{}: {}", tr("Valid directions with negative encoded Z"), r.negative_z_texels));
    ui.label(format!("{}: {} / {}", tr("Nonopaque alpha / zero alpha"), r.nonopaque_alpha_texels, r.zero_alpha_texels));
    ui.small(tr("Alpha is ignored by the normal shader. These counts do not describe coverage."));
    let digest = r.raw_sha256_hex();
    ui.small(tr("Raw retained RGBA8 SHA-256"));
    ui.monospace(&digest[..32]);
    ui.monospace(&digest[32..]);
    if ui.button(tr("Copy normal-map digest")).clicked() {
        ui.ctx().copy_text(digest);
    }
    ui.separator();
    let samples = r.angular_side * r.angular_side;
    ui.strong(format!("{} {}×{} ({samples})", tr("Angular sample grid"), r.angular_side, r.angular_side));
    ui.small(if r.angular_side == r.side {
        tr("Every texel contributes to the sample grid.")
    } else {
        tr("Deterministic stratified sample; angular statistics can miss isolated texels.")
    });
    ui.small(tr("Zero directions are excluded. The sampled vector is decoded linearly and normalized in its encoded tangent basis, not transformed onto the model."));
    ui.label(format!("{}: {}", tr("Sampled zero directions"), r.angular_zero_samples));
    let Some(a) = &r.angles else {
        ui.label(tr("No valid sampled direction."));
        return;
    };
    ui.label(format!("{}: {}", tr("Valid sampled directions"), a.valid_samples));
    ui.label(format!(
        "{} (min / mean / max): {:.2}° / {:.2}° / {:.2}°",
        tr("Tilt from +Z"),
        a.minimum_tilt,
        a.mean_tilt,
        a.maximum_tilt
    ));
    ui.label(format!(
        "{} (min / mean / max): {:.4} / {:.4} / {:.4}",
        tr("Decoded length (dimensionless)"),
        a.minimum_length,
        a.mean_length,
        a.maximum_length
    ));
    let [x, y, z] = a.mean_unit_vector;
    ui.label(format!("{} [{x:+.4}, {y:+.4}, {z:+.4}]", tr("Mean unit vector")));
    ui.label(format!("{}: {:.4}", tr("Directional agreement (0–1)"), a.resultant_length));
    ui.small(tr("A small resultant means the sample directions tend to cancel; it is not geometric roughness or a height measurement."));
    ui.strong(tr("Tilt histogram (degrees)"));
    bars(
        ui,
        [
            "0–15",
            "15–30",
            "30–45",
            "45–60",
            "60–75",
            "75–90",
            "90–105",
            "105–120",
            "120–135",
            "135–150",
            "150–165",
            "165–180",
        ],
        a.tilt_histogram,
    );
    ui.strong(tr("Azimuth sectors (encoded +U / +V)"));
    ui.small(tr("45° sectors; directions within 5° of either pole are not assigned an azimuth."));
    bars(ui, ["+U", "+U / +V", "+V", "-U / +V", "-U", "-U / -V", "-V", "+U / -V"], a.azimuth_histogram);
    ui.label(format!("{}: {}", tr("Near-pole azimuth omitted"), a.azimuth_indeterminate));
}

impl NormalMapPanel {
    pub(super) fn show(&mut self, ui: &mut Ui, session: &CanvasSession) -> Response {
        egui::CollapsingHeader::new(tr("Selected normal-map orientation"))
            .id_salt("selected normal map study") // i18n: literal — stable widget ID
            .default_open(false)
            .show(ui, |ui| {
                if self.study.as_ref().is_some_and(|study| !session.model_normal_map_study_is_current(study)) {
                    self.study = None;
                    self.notice = Some(ModelNormalMapStudyError::Changed);
                }
                ui.small(tr("Read-only retained normal texture data. Includes unused UV texels; no mesh area weighting, tangent-frame or filtered-pixel prediction."));
                let response = ui.button(tr("Analyze selected normal map"));
                #[cfg(test)]
                {
                    self.analyze_rect = Some(response.rect);
                }
                if response.clicked() {
                    match session.model_normal_map_study() {
                        Ok(study) => {
                            self.study = Some(study);
                            self.notice = None;
                        }
                        Err(error) => {
                            self.study = None;
                            self.notice = Some(error);
                        }
                    }
                }
                if let Some(error) = self.notice {
                    ui.label(error_text(error));
                }
                if let Some(study) = &self.study {
                    show_study(ui, study);
                }
            })
            .header_response
    }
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
    fn native_normal_map_study_is_explicit_and_drops_a_replaced_source() {
        let obj = b"v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nf 1/1 2/2 3/3 4/4\n";
        let s = CanvasSession::open_model(obj.to_vec(), "plane.obj".into(), Vec::new(), "Normals".into(), 64).unwrap();
        let mut raw = [128u8, 128, 255, 255].repeat(64 * 64);
        assert!(s.set_model_texture(0, 3, raw.clone()));
        let exact = normal_diagnostic::analyze(64, &raw).unwrap();
        let before = (s.info().revision, s.texture_set(), s.model_channel());
        let ctx = egui::Context::default();
        crate::look::install_fonts_now(&ctx);
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(440.0, 1100.0));
        let mut tick = 0;
        let mut frame = |panel: &mut NormalMapPanel, events| {
            tick += 1;
            let mut header = Rect::NOTHING;
            let mut output = ctx.run_ui(
                RawInput { screen_rect: Some(screen), time: Some(tick as f64 / 60.0), events, ..Default::default() },
                |ui| {
                    header = panel.show(ui, &s).rect;
                },
            );
            output.textures_delta.clear();
            (header, output)
        };
        let mut panel = NormalMapPanel::default();
        frame(&mut panel, Vec::new());
        let (header, closed) = frame(&mut panel, Vec::new());
        assert!(contains_text(&closed, tr("Selected normal-map orientation")));
        assert!(!contains_text(&closed, tr("Analyze selected normal map")));
        assert!(panel.study.is_none() && panel.analyze_rect.is_none());
        let button = |at, pressed| Event::PointerButton {
            pos: at,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let at = header.center();
        frame(&mut panel, vec![Event::PointerMoved(at), button(at, true)]);
        frame(&mut panel, vec![button(at, false)]);
        for _ in 0..20 {
            frame(&mut panel, Vec::new());
        }
        assert!(panel.study.is_none(), "expanding does not scan");
        let at = panel.analyze_rect.unwrap().center();
        frame(&mut panel, vec![Event::PointerMoved(at), button(at, true)]);
        frame(&mut panel, vec![button(at, false)]);
        let (_, analyzed) = frame(&mut panel, Vec::new());
        assert_eq!(panel.study.as_ref().unwrap().report, exact);
        assert!(contains_text(&analyzed, &exact.raw_sha256_hex()[..32]));
        assert_eq!((s.info().revision, s.texture_set(), s.model_channel()), before);

        raw[3] = 0;
        assert!(s.set_model_texture(0, 3, raw));
        let (_, stale) = frame(&mut panel, Vec::new());
        assert!(panel.study.is_none());
        assert!(contains_text(&stale, error_text(ModelNormalMapStudyError::Changed)));
        assert!(!contains_text(&stale, &exact.raw_sha256_hex()[..32]));
    }
}
