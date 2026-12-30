//! Session-only original reference study, reached from Scientific Atelier.
//! No CanvasSession, brush, legacy reference or board mutation. An explicit
//! independent Study Capsule is the only file output; not artwork or source bytes.
use std::path::PathBuf;
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    mpsc::{self, Receiver, TryRecvError},
};
use std::time::Duration;

use egui::{Align2, Color32, FontId, Pos2, Rect, Sense, Stroke, TextureHandle, TextureOptions, Ui, vec2};
use menrva_core::{reference_picture_size, scientific_reference as sr, tr};
use sr::capsule::{ReferenceStudyCapsule, StudyLandmark};

mod construction;

/// At most one bounded decoder across the desktop panels, including when a
/// panel was closed during decode. The finished worker never touches UI state.
static CAPTURING: AtomicBool = AtomicBool::new(false);
// Process-local editor identities are deliberately absent from Study
// Capsules and never reset when a draft/panel is cleared or replayed.
// A retired row can never reclaim another landmark's text history.
static NEXT_LANDMARK_EDIT: AtomicU64 = AtomicU64::new(1);
struct CapturePermit;
impl Drop for CapturePermit {
    fn drop(&mut self) {
        CAPTURING.store(false, Ordering::Release);
    }
}

struct Preview {
    receipt: sr::CaptureReceipt,
    map: sr::PixelMap,
    rgba: Vec<u8>,
    // Session-only. Never included in a capsule or artwork.
    origin: Option<PathBuf>,
    replayed: Option<Draft>,
}
impl Preview {
    fn from_capture(receipt: sr::CaptureReceipt, picture: image::DynamicImage) -> Result<Self, sr::ReferenceError> {
        let size = receipt.upright_dimensions();
        if (picture.width(), picture.height()) != (size.width, size.height) {
            return Err(sr::ReferenceError::Header);
        }
        let kept = reference_picture_size(size.width, size.height);
        let map = receipt.proxy(kept.width, kept.height)?;
        let picture = if (kept.width, kept.height) == (size.width, size.height) {
            picture
        } else {
            picture.thumbnail_exact(kept.width, kept.height)
        };
        let rgba = picture.into_rgba8().into_raw();
        if rgba.len() as u64 != u64::from(kept.width) * u64::from(kept.height) * 4 {
            return Err(sr::ReferenceError::Proxy);
        }
        Ok(Self { receipt, map, rgba, origin: None, replayed: None })
    }
    fn open(path: &std::path::Path) -> Result<Self, sr::ReferenceError> {
        let (receipt, picture) = sr::capture(path)?;
        let mut preview = Self::from_capture(receipt, picture)?;
        preview.origin = Some(path.to_path_buf());
        Ok(preview)
    }
    fn reopen(capsule_path: &std::path::Path, original: &std::path::Path) -> Result<Self, String> {
        let capsule = ReferenceStudyCapsule::open(capsule_path).map_err(|e| e.to_string())?;
        let mut preview = Self::open(original).map_err(|e| e.to_string())?;
        let actual = capsule.replay(preview.receipt).map_err(|e| e.to_string())?;
        let marks = actual
            .landmarks
            .into_iter()
            .map(|p| {
                Mark::new(p.normalized, format!("{:e}", p.target.x), format!("{:e}", p.target.y))
                    .ok_or_else(|| tr("Landmark editor identity unavailable").to_owned())
            })
            .collect::<Result<Vec<_>, String>>()?;
        preview.replayed = Some(Draft { marks, kind: actual.kind });
        Ok(preview)
    }
}
struct DisplayRef {
    receipt: sr::CaptureReceipt,
    map: sr::PixelMap,
    texture: TextureHandle,
    origin: Option<PathBuf>,
}
struct Mark {
    edit_id: u64,
    unit: Option<sr::Point>,
    target_x: String,
    target_y: String,
}
impl Mark {
    fn new(unit: sr::Point, target_x: String, target_y: String) -> Option<Self> {
        let edit_id = NEXT_LANDMARK_EDIT.try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1)).ok()?;
        Some(Self { edit_id, unit: Some(unit), target_x, target_y })
    }
    fn field_id(&self, axis: usize) -> egui::Id {
        egui::Id::unique(("scientific-reference-landmark-coordinate", self.edit_id, axis))
    }
    fn retire_editor(&self, ctx: &egui::Context) {
        for axis in 0..2 {
            let id = self.field_id(axis);
            // Retire only this landmark's real TextEdit state and focus;
            // surviving marks retain their ordinary per-field undo histories.
            ctx.memory_mut(|m| m.surrender_focus(id));
            ctx.data_mut(|d| d.remove::<egui::text_edit::TextEditState>(id));
        }
    }
    fn source(&self, map: sr::PixelMap) -> Option<sr::Point> {
        map.proxy_to_upright(map.normalized_to_proxy(self.unit?)?)
    }
    fn target(&self) -> Option<sr::Point> {
        let x = self.target_x.trim().parse::<f64>().ok()?;
        let y = self.target_y.trim().parse::<f64>().ok()?;
        (x.is_finite() && y.is_finite()).then_some(sr::Point { x, y })
    }
}
struct Draft {
    marks: Vec<Mark>,
    kind: sr::TransformKind,
}
impl Default for Draft {
    fn default() -> Self {
        Self { marks: Vec::new(), kind: sr::TransformKind::Similarity }
    }
}
impl Draft {
    fn add(&mut self, p: sr::Point, map: sr::PixelMap) -> bool {
        if self.marks.len() >= sr::MAX_LANDMARKS || map.normalized_to_proxy(p).is_none() {
            return false;
        }
        let Some(mark) = Mark::new(p, String::new(), String::new()) else {
            return false;
        };
        self.marks.push(mark);
        true
    }
    fn retire_editors(&self, ctx: &egui::Context) {
        for mark in &self.marks {
            mark.retire_editor(ctx);
        }
    }
    fn points(&self, map: sr::PixelMap) -> Vec<sr::Point> {
        self.marks.iter().filter_map(|m| m.source(map)).collect()
    }
    fn registration(&self, map: sr::PixelMap) -> Result<sr::Registration, String> {
        let mut pairs = Vec::with_capacity(self.marks.len());
        for mark in &self.marks {
            let source = mark.source(map).ok_or_else(|| tr("Source point unavailable").to_owned())?;
            let target = mark.target().ok_or_else(|| tr("Enter every target X and Y").to_owned())?;
            pairs.push(sr::Landmark { source, target });
        }
        sr::fit(self.kind, &pairs).map_err(|e| e.to_string())
    }
}
enum ReferenceJob {
    Preview(Box<Preview>),
    Saved,
}
type PreviewResult = Result<ReferenceJob, String>;

struct PreparedCapsule {
    origin: PathBuf,
    receipt: sr::CaptureReceipt,
    capsule: ReferenceStudyCapsule,
}
// Called after explicit destination selection, on the same bounded worker as
// captures. The current original must still match the admitted receipt; fresh
// output contains the frozen exact study facts, not a later replacement image.
fn save_capsule(path: PathBuf, prepared: PreparedCapsule) -> Result<ReferenceJob, String> {
    if !prepared.receipt.matches_original(&prepared.origin).map_err(|e| e.to_string())? {
        return Err(tr("The original reference changed; reopen it before saving a study.").into());
    }
    let bytes = prepared.capsule.to_bytes().map_err(|e| e.to_string())?;
    crate::files::write_reference_study_capsule(path, &bytes).map_err(|e| e.to_string())?;
    Ok(ReferenceJob::Saved)
}
#[cfg(test)]
#[derive(Default)]
struct LandmarkHits {
    fields: Vec<[(egui::Id, Rect); 2]>,
    registration: Option<Rect>,
    remove: Option<Rect>,
    clear: Option<Rect>,
}
#[derive(Default)]
pub(crate) struct ReferencePanel {
    displayed: Option<DisplayRef>,
    pending: Option<Receiver<PreviewResult>>,
    message: Option<String>,
    draft: Draft,
    construction: construction::Construction,
    #[cfg(test)]
    preview_at: Option<Rect>,
    #[cfg(test)]
    landmark_hits: LandmarkHits,
}
impl ReferencePanel {
    fn start(&mut self, path: PathBuf) {
        self.start_job("original reference", move || {
            Preview::open(&path).map(Box::new).map(ReferenceJob::Preview).map_err(|e| e.to_string())
        });
    }
    fn start_job(&mut self, label: &str, task: impl FnOnce() -> PreviewResult + Send + 'static) {
        if self.pending.is_some() {
            return;
        }
        if CAPTURING.compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire).is_err() {
            self.message = Some(tr("Another original reference is still being read.").to_owned());
            return;
        }
        let (tx, rx) = mpsc::sync_channel(1);
        match std::thread::Builder::new().name(label.into()).spawn(move || {
            let _permit = CapturePermit;
            let _ = tx.send(task());
        }) {
            Ok(_) => {
                self.pending = Some(rx);
                self.message = None;
            }
            Err(e) => {
                CAPTURING.store(false, Ordering::Release);
                self.message = Some(e.to_string());
            }
        }
    }
    fn accept(&mut self, ctx: &egui::Context, preview: Preview) {
        let Preview { receipt, map, rgba, origin, replayed } = preview;
        let d = map.dimensions();
        let image = egui::ColorImage::from_rgba_unmultiplied([d.width as usize, d.height as usize], &rgba);
        let texture = ctx.load_texture("scientific original reference", image, TextureOptions::LINEAR);
        self.displayed = Some(DisplayRef { receipt, map, texture, origin });
        self.draft.retire_editors(ctx);
        self.draft = replayed.unwrap_or_default();
        self.construction = construction::Construction::default();
        self.message = None;
    }
    fn poll(&mut self, ctx: &egui::Context) {
        let ready = self.pending.as_ref().map(Receiver::try_recv);
        match ready {
            Some(Ok(Ok(ReferenceJob::Preview(preview)))) => {
                self.pending = None;
                self.accept(ctx, *preview);
            }
            Some(Ok(Ok(ReferenceJob::Saved))) => {
                self.pending = None;
                self.message = Some(tr("Study Capsule saved as a new independent file.").into());
            }
            Some(Ok(Err(error))) => {
                self.pending = None;
                self.message = Some(error);
            }
            Some(Err(TryRecvError::Disconnected)) => {
                self.pending = None;
                self.message = Some(tr("Original reference reader stopped before finishing.").to_owned());
            }
            Some(Err(TryRecvError::Empty)) => ctx.request_repaint_after(Duration::from_millis(50)),
            None => {}
        }
    }
    fn clear(&mut self, ctx: &egui::Context) {
        if self.pending.is_some() {
            return;
        }
        self.displayed = None;
        self.message = None;
        self.draft.retire_editors(ctx);
        self.draft = Draft::default();
        self.construction = construction::Construction::default();
        #[cfg(test)]
        {
            self.preview_at = None;
        }
    }
    fn prepare_capsule(&self) -> Result<PreparedCapsule, String> {
        let display = self.displayed.as_ref().ok_or_else(|| tr("Open an original reference first.").to_owned())?;
        let origin =
            display.origin.clone().ok_or_else(|| tr("The original reference path is unavailable.").to_owned())?;
        let points = self
            .draft
            .marks
            .iter()
            .map(|mark| {
                Ok(StudyLandmark {
                    normalized: mark.unit.ok_or_else(|| tr("Source point unavailable").to_owned())?,
                    target: mark.target().ok_or_else(|| {
                        tr("Enter every target X and Y, or clear the landmarks for a receipt-only capsule.").to_owned()
                    })?,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let capsule =
            ReferenceStudyCapsule::new(display.receipt, self.draft.kind, &points).map_err(|e| e.to_string())?;
        Ok(PreparedCapsule { origin, receipt: display.receipt, capsule })
    }
    pub(crate) fn show(&mut self, ui: &mut Ui) {
        self.poll(ui.ctx());
        #[cfg(test)]
        {
            self.landmark_hits = LandmarkHits::default();
        }
        ui.heading(tr("Original reference study"));
        ui.label(tr("Open a separate still PNG or JPEG. Existing document references stay proxy-only; no source path, receipt, measurement or geometry is saved with the artwork."));
        ui.horizontal_wrapped(|ui| {
            if ui.add_enabled(self.pending.is_none(), egui::Button::new(tr("Open original…"))).clicked()
                && let Some(path) = crate::files::dialog()
                    .set_title(tr("Open original reference"))
                    .add_filter(tr("PNG or JPEG"), &["png", "jpg", "jpeg"])
                    .pick_file()
            {
                self.start(path);
            }
            if ui
                .add_enabled(
                    self.pending.is_none() && self.displayed.is_some(),
                    egui::Button::new(tr("Clear original")),
                )
                .clicked()
            {
                self.clear(ui.ctx());
            }
            let ready = self.pending.is_none();
            if ui
                .add_enabled(
                    ready && self.displayed.as_ref().is_some_and(|d| d.origin.is_some()),
                    egui::Button::new(tr("Save new Study Capsule…")),
                )
                .clicked()
            {
                match self.prepare_capsule() {
                    Ok(prepared) => {
                        if let Some(path) = crate::files::dialog()
                            .set_title(tr("Save new reference Study Capsule"))
                            .add_filter(tr("Reference Study Capsule JSON"), &["json"])
                            .set_file_name("reference.menrva-study.json")
                            .save_file()
                        {
                            self.start_job("save reference study", move || save_capsule(path, prepared));
                        }
                    }
                    Err(error) => self.message = Some(error),
                }
            }
            if ui.add_enabled(ready, egui::Button::new(tr("Open Study Capsule…"))).clicked()
                && let Some(capsule_path) = crate::files::dialog()
                    .set_title(tr("Open reference Study Capsule"))
                    .add_filter(tr("Reference Study Capsule JSON"), &["json"])
                    .pick_file()
                && let Some(original) = crate::files::dialog()
                    .set_title(tr("Choose the exact original for replay"))
                    .add_filter(tr("PNG or JPEG"), &["png", "jpg", "jpeg"])
                    .pick_file()
            {
                self.start_job("replay reference study", move || {
                    Preview::reopen(&capsule_path, &original).map(Box::new).map(ReferenceJob::Preview)
                });
            }
        });
        ui.small(tr("A Study Capsule records source fingerprints and optional complete registration only. No image, source path or raw metadata is included. Replay requires choosing the exact original again; the current study remains on refusal."));
        if self.pending.is_some() {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(tr("Working on a bounded reference study…"));
            });
            if self.displayed.is_some() {
                ui.label(tr("The previous reference remains until the new source is accepted."));
            }
            return;
        }
        if let Some(error) = &self.message {
            ui.label(error);
        }
        let Some(display) = &self.displayed else { return };
        receipt_rows(ui, display.receipt, display.map);
        ui.separator();
        ui.label(tr("Unmanaged, upright, resized preview for landmark placement only. Not an ICC proof or calibrated color reading."));
        ui.label(tr("Click to add numbered landmarks. Measurements are in upright original-image pixels, never millimeters or inferred 3D lengths."));
        let d = display.map.dimensions();
        let fit = (ui.available_width().clamp(1.0, 600.0) / d.width as f32).min(310.0 / d.height as f32);
        let image = egui::Image::new((display.texture.id(), vec2(d.width as f32 * fit, d.height as f32 * fit)))
            .sense(Sense::click());
        let response = ui.add(image);
        #[cfg(test)]
        {
            self.preview_at = Some(response.rect);
        }
        let map = display.map;
        if response.clicked()
            && let Some(at) = response.interact_pointer_pos()
            && let Some(unit) = point_in_rect(response.rect, at)
        {
            let _ = self.draft.add(unit, map);
        }
        self.construction.overlay(ui, response.rect, &self.draft, map, display.receipt.upright_dimensions());
        draw_marks(ui, response.rect, &self.draft);
        ui.horizontal_wrapped(|ui| {
            ui.label(format!("{}: {}/{}", tr("Landmarks"), self.draft.marks.len(), sr::MAX_LANDMARKS));
            let remove = ui.add_enabled(!self.draft.marks.is_empty(), egui::Button::new(tr("Remove last")));
            #[cfg(test)]
            {
                self.landmark_hits.remove = Some(remove.rect);
            }
            if remove.clicked()
                && let Some(mark) = self.draft.marks.pop()
            {
                mark.retire_editor(ui.ctx());
            }
            let clear = ui.add_enabled(!self.draft.marks.is_empty(), egui::Button::new(tr("Clear landmarks")));
            #[cfg(test)]
            {
                self.landmark_hits.clear = Some(clear.rect);
            }
            if clear.clicked() {
                self.draft.retire_editors(ui.ctx());
                self.draft.marks.clear();
            }
        });
        measurements(ui, &self.draft, map);
        ui.collapsing(tr("Perspective construction"), |ui| {
            self.construction.controls(ui, &self.draft, map);
        });
        let _registration = ui.collapsing(tr("Manual planar registration"), |ui| {
            self.registration(ui, map);
        });
        #[cfg(test)]
        {
            self.landmark_hits.registration = Some(_registration.header_response.rect);
        }
    }
    fn registration(&mut self, ui: &mut Ui, map: sr::PixelMap) {
        ui.label(tr("Enter matching target X/Y pixel coordinates manually. Fit is analytical only: no canvas alignment, warp, camera calibration or paint changes."));
        ui.horizontal_wrapped(|ui| {
            ui.selectable_value(&mut self.draft.kind, sr::TransformKind::Similarity, tr("Similarity"));
            ui.selectable_value(&mut self.draft.kind, sr::TransformKind::Affine, tr("Affine"));
        });
        #[cfg(test)]
        let hits = &mut self.landmark_hits.fields;
        for (i, mark) in self.draft.marks.iter_mut().enumerate() {
            let x_id = mark.field_id(0);
            let y_id = mark.field_id(1);
            ui.push_id(("reference correspondence", mark.edit_id), |ui| {
                if let Some(source) = mark.source(map) {
                    ui.label(format!("#{}  {} {:.2}, {:.2}", i + 1, tr("Source"), source.x, source.y));
                }
                ui.horizontal_wrapped(|ui| {
                    ui.label(tr("Target X"));
                    let _x = ui.add(
                        egui::TextEdit::singleline(&mut mark.target_x).id(x_id).desired_width(72.0).char_limit(24),
                    );
                    ui.label(tr("Y"));
                    let _y = ui.add(
                        egui::TextEdit::singleline(&mut mark.target_y).id(y_id).desired_width(72.0).char_limit(24),
                    );
                    #[cfg(test)]
                    hits.push([(_x.id, _x.rect), (_y.id, _y.rect)]);
                });
            });
        }
        match self.draft.registration(map) {
            Ok(fit) => {
                ui.label(format!(
                    "{}: {}   {}: {:.4} px   {}: {:.4} px",
                    tr("Pairs"),
                    fit.point_count(),
                    tr("RMS residual"),
                    fit.rms(),
                    tr("Max residual"),
                    fit.max_error()
                ));
                if let Some(last) = self.draft.marks.last().and_then(|m| m.source(map))
                    && let Some(at) = fit.apply(last)
                {
                    ui.label(format!("{}: {:.3}, {:.3}", tr("Last source mapped to target"), at.x, at.y));
                }
                ui.label(tr(
                    "Residual is error against the entered targets, not calibration confidence or a judgment of art.",
                ));
            }
            Err(e) => {
                ui.label(e);
            }
        }
    }
}
fn receipt_rows(ui: &mut Ui, receipt: sr::CaptureReceipt, map: sr::PixelMap) {
    let raw = receipt.file_dimensions();
    let upright = receipt.upright_dimensions();
    let proxy = map.dimensions();
    let file = receipt.fingerprint();
    let format = match receipt.format() {
        sr::CaptureFormat::Png => "PNG",
        sr::CaptureFormat::Jpeg => "JPEG",
    };
    ui.label(format!(
        "{format} · {} × {} {} · {} {}",
        raw.width,
        raw.height,
        tr("encoded pixels"),
        file.bytes,
        tr("source bytes")
    ));
    ui.label(format!(
        "{} {} × {} · {} {} × {}",
        tr("Upright"),
        upright.width,
        upright.height,
        tr("Preview"),
        proxy.width,
        proxy.height
    ));
    ui.label(format!(
        "{}: {} · {}: {} · {}: {}",
        tr("Encoded bits per sample/index"),
        receipt.encoded_bits_per_component(),
        tr("Encoded components"),
        receipt.encoded_components(),
        tr("Decoded bits per pixel"),
        receipt.decoded_bits_per_pixel()
    ));
    let metadata = receipt.orientation().map_or_else(|| tr("not reported").to_owned(), |o| o.to_string());
    ui.label(format!(
        "{}: {} · {}: {}",
        tr("EXIF orientation"),
        metadata,
        tr("Applied orientation"),
        receipt.applied_orientation()
    ));
    ui.label(format!(
        "{}: {}",
        tr("ICC bytes"),
        receipt.icc().map_or_else(
            || tr("not reported / unknown").to_owned(),
            |f| format!("{} {}", f.bytes, tr("bytes (not interpreted)"))
        )
    ));
    ui.collapsing(tr("Source fingerprints"), |ui| {
        ui.label(format!("{}: {}", tr("Original SHA-256"), file.hex()));
        for (name, stamp) in [(tr("ICC SHA-256"), receipt.icc()), (tr("EXIF SHA-256"), receipt.exif())] {
            ui.label(format!(
                "{name}: {}",
                stamp.map_or_else(
                    || tr("not reported").to_owned(),
                    |f| format!("{} · {} {}", f.hex(), f.bytes, tr("bytes"))
                )
            ));
        }
        ui.label(tr(
            "These identify the read bytes; they do not validate a camera, profile or later replacement file.",
        ));
    });
}
fn point_in_rect(rect: Rect, at: Pos2) -> Option<sr::Point> {
    if !rect.contains(at) || rect.width() <= 0.0 || rect.height() <= 0.0 {
        return None;
    }
    let x = f64::from((at.x - rect.left()) / rect.width());
    let y = f64::from((at.y - rect.top()) / rect.height());
    (x.is_finite() && y.is_finite()).then_some(sr::Point { x: x.clamp(0.0, 1.0), y: y.clamp(0.0, 1.0) })
}
fn draw_marks(ui: &Ui, rect: Rect, draft: &Draft) {
    let painter = ui.painter().with_clip_rect(rect);
    let mut previous = None;
    for (i, mark) in draft.marks.iter().enumerate() {
        let Some(p) = mark.unit else { continue };
        let at = Pos2::new(rect.left() + p.x as f32 * rect.width(), rect.top() + p.y as f32 * rect.height());
        if let Some(last) = previous {
            painter.line_segment([last, at], Stroke::new(2.5, Color32::BLACK));
            painter.line_segment([last, at], Stroke::new(1.0, Color32::WHITE));
        }
        painter.circle_filled(at, 5.0, Color32::BLACK);
        painter.circle_stroke(at, 4.0, Stroke::new(1.5, Color32::WHITE));
        painter.text(
            at + vec2(7.0, 4.0),
            Align2::LEFT_TOP,
            (i + 1).to_string(),
            FontId::proportional(12.0),
            Color32::WHITE,
        );
        previous = Some(at);
    }
}
fn measurements(ui: &mut Ui, draft: &Draft, map: sr::PixelMap) {
    let points = draft.points(map);
    if let [a, b, ..] = points.as_slice()
        && let Some(length) = sr::distance(*a, *b)
    {
        ui.label(format!("{}: {:.3} px", tr("Length #1–2"), length));
    }
    if let [a, b, c, ..] = points.as_slice() {
        ui.label(format!(
            "{}: {}",
            tr("Angle #1–2–3"),
            sr::angle_degrees(*b, *a, *c).map_or_else(|| tr("undefined").to_owned(), |v| format!("{v:.3}°"))
        ));
    }
    if let [a, b, c, d, ..] = points.as_slice() {
        ui.label(format!(
            "{}: {}",
            tr("Length ratio #1–2 / #3–4"),
            sr::length_ratio(*a, *b, *c, *d).map_or_else(|| tr("undefined").to_owned(), |v| format!("{v:.4}"))
        ));
    }
    if points.len() >= 3 {
        ui.label(format!(
            "{}: {}",
            tr("Polygon area (all marks, closed)"),
            sr::polygon_area(&points)
                .map_or_else(|| tr("intersecting or degenerate").to_owned(), |v| format!("{v:.3} px²"))
        ));
    }
    if let Some(last) = points.last() {
        ui.label(format!("{}: {:.3}, {:.3} px", tr("Last original upright point"), last.x, last.y));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::ImageEncoder as _;
    fn preview(width: u32, height: u32) -> Preview {
        let rgba = image::RgbaImage::from_pixel(width, height, image::Rgba([20, 110, 200, 255]));
        let mut bytes = Vec::new();
        image::codecs::png::PngEncoder::new(&mut bytes)
            .write_image(rgba.as_raw(), width, height, image::ColorType::Rgba8.into())
            .unwrap();
        let (receipt, picture) = sr::capture_bytes(&bytes).unwrap();
        assert!(receipt.matches_bytes(&bytes));
        Preview::from_capture(receipt, picture).unwrap()
    }
    fn p(x: f64, y: f64) -> sr::Point {
        sr::Point { x, y }
    }
    #[test]
    fn original_preview_geometry_and_manual_correspondence() {
        let preview = preview(3001, 5);
        assert_eq!(preview.map.dimensions(), sr::Dimensions { width: 2048, height: 3 });
        assert_eq!(preview.rgba.len(), 2048 * 3 * 4);
        assert!(!preview.map.is_proxy_only());
        let mut draft = Draft::default();
        for (x, y) in [(0., 0.), (1., 0.), (1., 1.), (0., 1.)] {
            assert!(draft.add(p(x, y), preview.map));
        }
        assert_eq!(draft.points(preview.map), vec![p(0., 0.), p(3001., 0.), p(3001., 5.), p(0., 5.)]);
        assert_eq!(sr::polygon_area(&draft.points(preview.map)), Some(15005.));
        assert!(draft.registration(preview.map).is_err());
        for mark in &mut draft.marks {
            let s = mark.source(preview.map).unwrap();
            mark.target_x = (2. * s.x + 3.).to_string();
            mark.target_y = (2. * s.y - 7.).to_string();
        }
        let fit = draft.registration(preview.map).unwrap();
        assert!(fit.rms() < 1e-8);
        let q = fit.apply(p(10., 4.)).unwrap();
        assert!((q.x - 23.).abs() < 1e-8 && (q.y - 1.).abs() < 1e-8);
        draft.marks[0].target_x = "NaN".to_owned();
        assert!(draft.registration(preview.map).is_err());
    }
    #[test]
    fn native_reference_capsule_save_and_exact_replay_refuse_changed_source_and_existing_target() {
        use std::fs;
        let nonce = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = std::env::temp_dir().join(format!("menrva-reference-capsule-{}-{nonce}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        let original = dir.join("private-oil-swatch.png");
        let image = |red| {
            let picture = image::RgbImage::from_pixel(11, 7, image::Rgb([red, 42, 99]));
            let mut bytes = Vec::new();
            image::codecs::png::PngEncoder::new(&mut bytes)
                .write_image(picture.as_raw(), 11, 7, image::ColorType::Rgb8.into())
                .unwrap();
            bytes
        };
        let source = image(16);
        fs::write(&original, &source).unwrap();
        let ctx = egui::Context::default();
        let mut panel = ReferencePanel::default();
        panel.accept(&ctx, Preview::open(&original).unwrap());
        let map = panel.displayed.as_ref().unwrap().map;
        for at in [p(0., 0.), p(1., 0.), p(0., 1.)] {
            assert!(panel.draft.add(at, map));
        }
        assert!(panel.prepare_capsule().is_err(), "incomplete registration");
        panel.draft.kind = sr::TransformKind::Affine;
        for mark in &mut panel.draft.marks {
            let at = mark.source(map).unwrap();
            mark.target_x = (2. * at.x + 3.).to_string();
            mark.target_y = (2. * at.y - 4.).to_string();
        }
        let dest = dir.join("study.json");
        let partial = dir.join("study.json.part");
        fs::write(&partial, b"foreign part").unwrap();
        assert!(matches!(save_capsule(dest.clone(), panel.prepare_capsule().unwrap()).unwrap(), ReferenceJob::Saved));
        let saved = fs::read(&dest).unwrap();
        let text = std::str::from_utf8(&saved).unwrap();
        assert!(!text.contains("private-oil-swatch"));
        assert!(!text.contains(dir.to_string_lossy().as_ref()));
        assert_eq!(fs::read(&partial).unwrap(), b"foreign part");
        assert_eq!(fs::read(&original).unwrap(), source);
        let old_editor_ids = panel.draft.marks.iter().map(|m| m.field_id(0)).collect::<Vec<_>>();
        let replay = Preview::reopen(&dest, &original).unwrap();
        panel.accept(&ctx, replay);
        assert!(panel.draft.marks.iter().all(|m| !old_editor_ids.contains(&m.field_id(0))));
        let fit = panel.draft.registration(panel.displayed.as_ref().unwrap().map).unwrap();
        assert!(fit.rms() < 1e-8 && fit.point_count() == 3);
        assert!(save_capsule(dest.clone(), panel.prepare_capsule().unwrap()).is_err());
        assert_eq!(fs::read(&dest).unwrap(), saved);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 3, "no owned staging remains");
        fs::write(&original, image(17)).unwrap();
        let stale = dir.join("stale.json");
        assert!(save_capsule(stale.clone(), panel.prepare_capsule().unwrap()).is_err());
        assert!(!stale.exists());
        assert!(Preview::reopen(&dest, &original).is_err());
        assert_eq!(panel.draft.marks.len(), 3, "refusal does not install a replacement");
        assert_eq!(fs::read(&dest).unwrap(), saved);
        fs::write(&original, &source).unwrap();
        assert!(matches!(save_capsule(stale.clone(), panel.prepare_capsule().unwrap()).unwrap(), ReferenceJob::Saved));
        assert_eq!(fs::read(&stale).unwrap(), saved, "portable result after exact relink");
        assert_eq!(fs::read(&partial).unwrap(), b"foreign part");
        fs::remove_dir_all(&dir).unwrap();
    }
    #[test]
    fn native_preview_click_maps_real_original_and_replacement_clears() {
        use egui::{Event, Modifiers, PointerButton, RawInput};
        let ctx = egui::Context::default();
        let mut panel = ReferencePanel::default();
        panel.accept(&ctx, preview(3001, 1001));
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1000., 1200.));
        let mut at = Pos2::ZERO;
        for step in 0..6 {
            let press = |pressed| Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            let events = match step {
                2 => vec![Event::PointerMoved(at)],
                3 => vec![press(true)],
                4 => vec![press(false)],
                _ => Vec::new(),
            };
            let raw =
                RawInput { screen_rect: Some(screen), time: Some(f64::from(step) / 60.), events, ..Default::default() };
            let mut output = ctx.clone().run_ui(raw, |ui| panel.show(ui));
            output.textures_delta.clear();
            at = panel.preview_at.unwrap().center();
        }
        assert_eq!(panel.draft.marks.len(), 1);
        let map = panel.displayed.as_ref().unwrap().map;
        let point = panel.draft.marks[0].source(map).unwrap();
        assert!((point.x - 1500.5).abs() < 0.01 && (point.y - 500.5).abs() < 0.01, "{point:?}");
        let last = panel.displayed.as_ref().unwrap().receipt.fingerprint();
        panel.accept(&ctx, preview(11, 7));
        assert_ne!(last, panel.displayed.as_ref().unwrap().receipt.fingerprint());
        assert!(panel.draft.marks.is_empty());
        assert_eq!(panel.displayed.as_ref().unwrap().map.dimensions(), sr::Dimensions { width: 11, height: 7 });
        panel.clear(&ctx);
        assert!(panel.displayed.is_none());
    }

    #[test]
    fn native_reference_landmark_edit_ids_preserve_undo_only_for_same_mark() {
        use egui::{Event, FullOutput, Key, Modifiers, PointerButton, RawInput, TextEdit};
        let ctx = egui::Context::default();
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1000., 1600.));
        let mut panel = ReferencePanel::default();
        panel.accept(&ctx, preview(240, 160));
        let mut time = 0.;
        let mut frame = |p: &mut ReferencePanel, events: Vec<Event>, advance: f64| {
            time += advance;
            let mut out = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                    p.show(ui)
                });
            out.textures_delta.clear();
            out
        };
        let click = |p: &mut ReferencePanel,
                     at: Pos2,
                     frame: &mut dyn FnMut(&mut ReferencePanel, Vec<Event>, f64) -> FullOutput| {
            assert!(screen.contains(at));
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
            let _ = frame(p, pointer(true), 1. / 60.);
            let _ = frame(p, pointer(false), 1. / 60.);
            let _ = frame(p, vec![], 1. / 60.);
        };
        let settle = |p: &mut ReferencePanel,
                      frame: &mut dyn FnMut(&mut ReferencePanel, Vec<Event>, f64) -> FullOutput| {
            for _ in 0..16 {
                let _ = frame(p, vec![], 1. / 60.);
            }
        };
        let point = |p: &ReferencePanel, x: f32, y: f32| {
            let r = p.preview_at.unwrap();
            Pos2::new(r.left() + r.width() * x, r.top() + r.height() * y)
        };
        let key = |key, pressed| Event::Key {
            key,
            physical_key: Some(key),
            pressed,
            repeat: false,
            modifiers: Modifiers { ctrl: true, command: true, ..Modifiers::NONE },
        };
        let _ = frame(&mut panel, vec![], 1. / 60.);
        let at = panel.landmark_hits.registration.unwrap().center();
        click(&mut panel, at, &mut frame);
        settle(&mut panel, &mut frame);
        let at = point(&panel, 0.2, 0.3);
        click(&mut panel, at, &mut frame);
        settle(&mut panel, &mut frame);
        assert_eq!(panel.draft.marks.len(), 1);
        let old = panel.landmark_hits.fields[0];
        let at = old[0].1.center();
        click(&mut panel, at, &mut frame);
        let _ = frame(&mut panel, vec![Event::Text("417".into())], 1. / 60.);
        let _ = frame(&mut panel, vec![], 1.3); // actual egui stable-time undo checkpoint
        assert_eq!(panel.draft.marks[0].target_x, "417");
        let _ = frame(&mut panel, vec![Event::Text("2".into())], 1. / 60.);
        let _ = frame(&mut panel, vec![], 1.3);
        assert_eq!(panel.draft.marks[0].target_x, "4172");
        let _ = frame(&mut panel, vec![key(Key::Z, true), key(Key::Z, false)], 1. / 60.);
        assert_eq!(panel.draft.marks[0].target_x, "417", "ordinary native Undo within the same landmark");
        let _ = frame(&mut panel, vec![], 1.3);
        let at = old[1].1.center();
        click(&mut panel, at, &mut frame);
        let _ = frame(&mut panel, vec![Event::Text("624".into())], 1. / 60.);
        let _ = frame(&mut panel, vec![], 1.3);
        assert_eq!(panel.draft.marks[0].target_y, "624");
        // Prove the original native field really had a nonempty undo
        // checkpoint that would be harmful if inherited by a blank field.
        let original_y = TextEdit::load_state(&ctx, old[1].0).unwrap();
        let range = original_y.cursor.char_range().unwrap();
        let mut old_undo = original_y.undoer();
        assert!(old_undo.undo(&(range, String::new())).is_some_and(|(_, text)| !text.is_empty()));
        let at = panel.landmark_hits.remove.unwrap().center();
        click(&mut panel, at, &mut frame);
        assert!(panel.draft.marks.is_empty());
        assert!(TextEdit::load_state(&ctx, old[0].0).is_none() && TextEdit::load_state(&ctx, old[1].0).is_none());
        let at = point(&panel, 0.8, 0.7);
        click(&mut panel, at, &mut frame);
        settle(&mut panel, &mut frame);
        let new = panel.landmark_hits.fields[0];
        assert_ne!(old[0].0, new[0].0);
        assert_ne!(old[1].0, new[1].0);
        assert_ne!(new[0].0, new[1].0);
        for (_, r) in new {
            click(&mut panel, r.center(), &mut frame);
            let _ = frame(&mut panel, vec![key(Key::Z, true), key(Key::Z, false)], 1. / 60.);
            let _ = frame(&mut panel, vec![key(Key::Y, true), key(Key::Y, false)], 1. / 60.);
        }
        assert!(
            panel.draft.marks[0].target_x.is_empty() && panel.draft.marks[0].target_y.is_empty(),
            "new mark cannot inherit removed mark's coordinates"
        );
        let at = new[1].1.center();
        click(&mut panel, at, &mut frame);
        let _ = frame(&mut panel, vec![Event::Text("98".into())], 1. / 60.);
        let _ = frame(&mut panel, vec![], 1.3);
        let at = panel.landmark_hits.clear.unwrap().center();
        click(&mut panel, at, &mut frame);
        assert!(panel.draft.marks.is_empty());
        assert!(TextEdit::load_state(&ctx, new[1].0).is_none());
        let at = point(&panel, 0.4, 0.5);
        click(&mut panel, at, &mut frame);
        settle(&mut panel, &mut frame);
        let before_source = panel.landmark_hits.fields[0];
        assert_ne!(before_source[0].0, new[0].0);
        // Accepting different original also creates a fresh draft; it
        // must not recreate ids of any earlier correspondence rows.
        panel.accept(&ctx, preview(120, 80));
        let _ = frame(&mut panel, vec![], 1. / 60.);
        let at = point(&panel, 0.6, 0.5);
        click(&mut panel, at, &mut frame);
        settle(&mut panel, &mut frame);
        let after_source = panel.landmark_hits.fields[0];
        assert_ne!(after_source[0].0, before_source[0].0);
        click(&mut panel, after_source[0].1.center(), &mut frame);
        let _ = frame(&mut panel, vec![key(Key::Z, true), key(Key::Z, false)], 1. / 60.);
        assert!(panel.draft.marks[0].target_x.is_empty());
    }
}
