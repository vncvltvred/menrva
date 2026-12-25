//! Native non-destructive projective overlay on the actual original-reference
//! preview. It consumes the same bounded clicked upright pixel coordinates.
use super::Draft;
use egui::{Color32, Pos2, Rect, Stroke, Ui};
use procraft_core::{projective_study as ps, scientific_reference as sr, tr};

pub(super) struct Construction {
    grid: bool,
    circle: bool,
    divisions: u8,
    aspect: String,
    radius: f64,
    lines_mode: ps::FitMode,
}
impl Default for Construction {
    fn default() -> Self {
        Self {
            grid: false,
            circle: false,
            divisions: 4,
            aspect: String::new(),
            radius: 0.18,
            lines_mode: ps::FitMode::Converging,
        }
    }
}
fn p(x: f64, y: f64) -> sr::Point {
    sr::Point { x, y }
}
fn plane(points: &[sr::Point]) -> Result<ps::Plane, ps::ProjectiveError> {
    let [a, b, c, d, ..] = points else { return Err(ps::ProjectiveError::Quad) };
    ps::Plane::from_quad([*a, *b, *c, *d])
}
fn grid(plan: ps::Plane, divisions: usize) -> Result<Vec<ps::Segment>, ps::ProjectiveError> {
    let mut paths = Vec::new();
    for (a, b) in plan.repeated(p(0.0, 0.0), p(1.0, 0.0), divisions)?.into_iter().zip(plan.repeated(
        p(0.0, 1.0),
        p(1.0, 1.0),
        divisions,
    )?) {
        paths.push(ps::Segment { a, b });
    }
    for (a, b) in plan.repeated(p(0.0, 0.0), p(0.0, 1.0), divisions)?.into_iter().zip(plan.repeated(
        p(1.0, 0.0),
        p(1.0, 1.0),
        divisions,
    )?) {
        paths.push(ps::Segment { a, b });
    }
    Ok(paths)
}
fn color_grid() -> Color32 {
    Color32::from_rgb(43, 220, 230)
}
fn color_circle() -> Color32 {
    Color32::from_rgb(255, 167, 53)
}
impl Construction {
    fn circle_points(&self, plan: ps::Plane) -> Result<Vec<sr::Point>, ps::ProjectiveError> {
        let aspect = self.aspect.trim().parse::<f64>().map_err(|_| ps::ProjectiveError::Circle)?;
        plan.projected_circle(p(0.5, 0.5), self.radius, aspect, 96)
    }
    pub(super) fn overlay(&self, ui: &Ui, rect: Rect, draft: &Draft, map: sr::PixelMap, original: sr::Dimensions) {
        if !self.grid && !self.circle {
            return;
        }
        let points = draft.points(map);
        let Ok(plan) = plane(&points) else { return };
        let painter = ui.painter().with_clip_rect(rect);
        let vertex = |q: sr::Point| {
            Pos2::new(
                rect.left() + (q.x / f64::from(original.width)) as f32 * rect.width(),
                rect.top() + (q.y / f64::from(original.height)) as f32 * rect.height(),
            )
        };
        if self.grid
            && let Ok(paths) = grid(plan, usize::from(self.divisions))
        {
            for path in paths {
                painter.line_segment([vertex(path.a), vertex(path.b)], Stroke::new(1.5, color_grid()));
            }
        }
        if self.circle
            && let Ok(points) = self.circle_points(plan)
        {
            for pair in points.windows(2) {
                if let [a, b] = pair {
                    painter.line_segment([vertex(*a), vertex(*b)], Stroke::new(1.5, color_circle()));
                }
            }
        }
    }
    pub(super) fn controls(&mut self, ui: &mut Ui, draft: &Draft, map: sr::PixelMap) {
        ui.label(tr("Mark four corners in perimeter order: #1–#2–#3–#4. Assume they are one actual planar parallelogram. The chart does not infer its physical dimensions or camera."));
        ui.checkbox(&mut self.grid, tr("Show projected equal-interval grid"));
        ui.add(egui::Slider::new(&mut self.divisions, 1..=12).text(tr("Divisions per direction")));
        ui.checkbox(&mut self.circle, tr("Show projected circle"));
        if self.circle {
            ui.label(tr("A circle additionally requires a declared rectangle with width / height aspect. Enter a known or explicitly assumed ratio (1 for a square); not inferred from a photograph."));
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Width/height"));
                ui.add(egui::TextEdit::singleline(&mut self.aspect).desired_width(84.0).char_limit(16));
            });
            ui.add(egui::Slider::new(&mut self.radius, 0.01..=0.45).text(tr("Radius (plane-height units)")));
        }
        let points = draft.points(map);
        match plane(&points) {
            Ok(plan) => {
                ui.label(format!("{}: {:.5}", tr("Plane horizon margin (numerical)"), plan.horizon_margin()));
                for (name, axis) in [(tr("First edge axis"), ps::Axis::U), (tr("Second edge axis"), ps::Axis::V)] {
                    ui.label(format!("{name}: {}", vanishing_text(plan.axis_vanishing(axis))));
                }
                if self.circle && self.circle_points(plan).is_err() {
                    ui.label(tr(
                        "Circle unavailable: enter a valid aspect and keep the full circle within the declared chart.",
                    ));
                }
                if let [_, _, _, _, a, b, c, d, ..] = points.as_slice() {
                    let ratio = plan.parallel_ratio(ps::Segment { a: *a, b: *b }, ps::Segment { a: *c, b: *d });
                    ui.label(format!("{}: {}", tr("Parallel length ratio #5–6 / #7–8"), ratio_text(ratio)));
                } else {
                    ui.label(tr("Optional marks #5–#8: ratio of two nonzero parallel segments within this plane."));
                }
                if let [_, _, _, _, a, b, c, d, e, f, ..] = points.as_slice() {
                    let ratio = plan.area_ratio(&[*a, *b, *c], &[*d, *e, *f]);
                    ui.label(format!("{}: {}", tr("Triangle area ratio #5–7 / #8–10"), ratio_text(ratio)));
                }
                ui.label(tr("Only relative affine measurements are supported here. Cross-direction lengths, physical dimensions and angles are not established by the uncalibrated chart."));
            }
            Err(e) => {
                ui.label(e.to_string());
            }
        }
        ui.separator();
        ui.label(tr("Independent line-direction study: treat consecutive pairs #1–2, #3–4, … as images of distinct parallel scene lines. Choose finite convergence or explicitly assume parallel image direction (at infinity)."));
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.lines_mode, ps::FitMode::Converging, tr("Converging"));
            ui.selectable_value(&mut self.lines_mode, ps::FitMode::Parallel, tr("Parallel hypothesis"));
        });
        if points.len() < 4 || points.len() % 2 != 0 {
            ui.label(tr("Use at least two complete segment pairs."));
            return;
        }
        let segments: Vec<_> = points
            .chunks_exact(2)
            .filter_map(|pair| match pair {
                [a, b] => Some(ps::Segment { a: *a, b: *b }),
                _ => None,
            })
            .collect();
        match ps::fit_vanishing(&segments, self.lines_mode) {
            Ok(fit) => {
                ui.label(vanishing_text(Ok(fit.point)));
                let units = match fit.units {
                    ps::ResidualUnits::ImagePixels => "px",
                    ps::ResidualUnits::DirectionDegrees => "°",
                };
                ui.label(format!(
                    "{}: {:.4}{units} · {}: {:.4}{units}",
                    tr("RMS residual"),
                    fit.rms,
                    tr("Max residual"),
                    fit.max_error
                ));
                ui.label(format!("{}: {:.6}", tr("Numerical conditioning / direction coherence"), fit.conditioning));
                ui.label(tr("The residual expresses agreement with these marks (two nonparallel lines alone always intersect), not camera confidence or art quality."));
            }
            Err(e) => {
                ui.label(e.to_string());
            }
        }
    }
}
fn ratio_text(result: Result<f64, ps::ProjectiveError>) -> String {
    result.map_or_else(|e| e.to_string(), |v| format!("{v:.5}"))
}
fn vanishing_text(result: Result<ps::Vanishing, ps::ProjectiveError>) -> String {
    match result {
        Ok(ps::Vanishing::Finite(q)) => format!("{}: {:.2}, {:.2} px", tr("Finite vanishing point"), q.x, q.y),
        Ok(ps::Vanishing::AtInfinity(q)) => format!("{}: ({:.5}, {:.5})", tr("At infinity / line direction"), q.x, q.y),
        Err(e) => e.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scientific_reference_panel::{Preview, ReferencePanel};
    use image::ImageEncoder as _;
    #[test]
    fn native_projective_overlay_uses_actual_captured_reference_and_respects_invalid_chart() {
        let ctx = egui::Context::default();
        let rgba = image::RgbaImage::from_pixel(200, 120, image::Rgba([60, 70, 80, 255]));
        let mut bytes = Vec::new();
        image::codecs::png::PngEncoder::new(&mut bytes)
            .write_image(rgba.as_raw(), 200, 120, image::ColorType::Rgba8.into())
            .unwrap();
        let (receipt, picture) = sr::capture_bytes(&bytes).unwrap();
        let mut panel = ReferencePanel::default();
        panel.accept(&ctx, Preview::from_capture(receipt, picture).unwrap());
        let map = panel.displayed.as_ref().unwrap().map;
        for (x, y) in [(0.1, 0.2), (0.9, 0.2), (0.7, 0.8), (0.3, 0.8)] {
            assert!(panel.draft.add(p(x, y), map));
        }
        let points = panel.draft.points(map);
        let h = plane(&points).unwrap();
        let paths = grid(h, 4).unwrap();
        assert_eq!(paths.len(), 10);
        let left = h.repeated(p(0., 0.), p(0., 1.), 4).unwrap();
        let intervals: Vec<_> = left.windows(2).map(|v| (v[1].x - v[0].x).hypot(v[1].y - v[0].y)).collect();
        assert!((intervals[0] - intervals[3]).abs() > 0.1);
        let screen = Rect::from_min_size(Pos2::ZERO, egui::vec2(1000., 1200.));
        let frame = |panel: &mut ReferencePanel| {
            let mut output = ctx
                .clone()
                .run_ui(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |ui| panel.show(ui));
            output.textures_delta.clear();
            output
        };
        fn count(output: &egui::FullOutput, color: Color32) -> usize {
            fn in_shape(s: &egui::Shape, color: Color32) -> usize {
                match s {
                    egui::Shape::LineSegment { stroke, .. } if stroke.color == color => 1,
                    egui::Shape::Vec(v) => v.iter().map(|s| in_shape(s, color)).sum(),
                    _ => 0,
                }
            }
            output.shapes.iter().map(|s| in_shape(&s.shape, color)).sum()
        }
        let off = frame(&mut panel);
        assert_eq!(count(&off, color_grid()), 0);
        assert_eq!(count(&off, color_circle()), 0);
        panel.construction.grid = true;
        panel.construction.circle = true;
        let unknown = frame(&mut panel);
        assert_eq!(count(&unknown, color_grid()), 10);
        assert_eq!(count(&unknown, color_circle()), 0);
        panel.construction.aspect = "2".to_owned();
        let on = frame(&mut panel);
        assert_eq!(count(&on, color_grid()), 10);
        assert_eq!(count(&on, color_circle()), 96);
        // Bow-tie order produces neither a grid nor conic even with toggles.
        panel.draft.marks.swap(1, 2);
        let invalid = frame(&mut panel);
        assert_eq!(count(&invalid, color_grid()), 0);
        assert_eq!(count(&invalid, color_circle()), 0);
        assert_eq!(panel.displayed.as_ref().unwrap().receipt, receipt);
    }
}
