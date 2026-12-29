//! Native numeric structure maps from the exact typed Scientific snapshot.
//! A controlled ROI, alpha rule and existing linear-Y interval list are
//! retained with each result. No invented semantics/attention or document edits.
use egui::{Color32, ColorImage, Context, Pos2, Rect, Sense, TextureHandle, TextureOptions, Ui, pos2, vec2};
use menrva_core::{
    ScientificSnapshot, ScientificStamp,
    scientific_analysis::{
        AnalysisOptions, Region,
        structure::{self, Adjacency, Axis, Category, Mass, MassMap, Options, StructureReport},
    },
    tr,
};
use std::{
    sync::{Arc, mpsc},
    time::Duration,
};

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Target {
    #[default]
    Whole,
    A,
    B,
}
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
enum Map {
    #[default]
    Value,
    Chroma,
    Near,
}
#[derive(Clone, Debug, PartialEq)]
struct Key {
    stamp: ScientificStamp,
    analysis: AnalysisOptions,
    options: Options,
}
struct Work {
    report: StructureReport,
    value_top: Vec<u32>,
    chroma_top: Vec<u32>,
}
struct Reading {
    key: Key,
    recv: mpsc::Receiver<Result<Work, String>>,
    retired: bool,
}
struct Ready {
    key: Key,
    work: Work,
    value: TextureHandle,
    chroma: TextureHandle,
    near: TextureHandle,
}
pub(crate) struct StructurePanel {
    target: Target,
    kind: Map,
    options: Options,
    reading: Option<Reading>,
    ready: Option<Ready>,
    error: Option<(Key, String)>,
    selected: Option<u32>,
}
impl Default for StructurePanel {
    fn default() -> Self {
        Self {
            target: Target::Whole,
            kind: Map::Value,
            options: Options::default(),
            reading: None,
            ready: None,
            error: None,
            selected: None,
        }
    }
}
impl StructurePanel {
    pub(crate) fn retire_source(&mut self) {
        self.ready = None;
        self.error = None;
        self.selected = None;
        if let Some(read) = &mut self.reading {
            read.retired = true;
        }
        self.reap_retired();
    }
    /// Keep the admission slot while the revoked worker is actually running.
    pub(crate) fn reap_retired(&mut self) -> bool {
        if self
            .reading
            .as_ref()
            .is_some_and(|read| read.retired && !matches!(read.recv.try_recv(), Err(mpsc::TryRecvError::Empty)))
        {
            self.reading = None;
        }
        self.reading.as_ref().is_some_and(|read| read.retired)
    }
    #[cfg(test)]
    pub(crate) fn fixture_texture_ids(&self) -> Vec<egui::TextureId> {
        self.ready.as_ref().map_or_else(Vec::new, |r| vec![r.value.id(), r.chroma.id(), r.near.id()])
    }
    #[cfg(test)]
    pub(crate) fn fixture_worker_state(&self) -> (bool, bool, bool) {
        (self.reading.is_some(), self.reading.as_ref().is_some_and(|r| r.retired), self.error.is_some())
    }
    #[cfg(test)]
    pub(crate) fn fixture_hold_native_answer(
        &mut self,
        snapshot: &Arc<ScientificSnapshot>,
    ) -> impl FnOnce(bool) + use<> {
        assert!(self.reading.is_none());
        let key = self.ready.take().unwrap().key;
        self.error = None;
        self.selected = None;
        let result = compute(snapshot, &key);
        assert!(result.is_ok());
        let (send, recv) = mpsc::channel();
        self.reading = Some(Reading { key, recv, retired: false });
        move |deliver| {
            if deliver {
                assert!(send.send(result).is_ok());
            }
        }
    }

    pub(crate) fn show(
        &mut self,
        ui: &mut Ui,
        snapshot: &Arc<ScientificSnapshot>,
        original: &AnalysisOptions,
        regions: [Region; 2],
    ) {
        ui.heading(tr("Numeric structure & boundary study"));
        ui.small(tr("Exact bounded pixels and selected alpha/value intervals. Connected numeric masses and near-Y boundaries are not semantic regions, gaze, a judgment of composition, or individual equiluminance."));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Region"));
            for (target, label) in [(Target::Whole, tr("Whole snapshot")), (Target::A, "A"), (Target::B, "B")] {
                if ui.selectable_label(self.target == target, label).clicked() {
                    self.target = target;
                }
            }
        });
        let [a, b] = regions;
        let mut analysis = original.clone();
        analysis.roi = match self.target {
            Target::Whole => original.roi,
            Target::A => a,
            Target::B => b,
        };
        let r = analysis.roi;
        ui.label(format!("{} x={} y={} · {}×{}", tr("Snapshot pixels"), r.x, r.y, r.width, r.height));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Mass connectivity"));
            if ui.selectable_label(self.options.adjacency == Adjacency::Four, "4").clicked() {
                self.options.adjacency = Adjacency::Four;
            }
            if ui.selectable_label(self.options.adjacency == Adjacency::Eight, "8").clicked() {
                self.options.adjacency = Adjacency::Eight;
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("OKLab rectangular a,b cell width"));
            ui.add(egui::DragValue::new(&mut self.options.chroma_step).range(0.01..=0.5).speed(0.005).max_decimals(4));
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Near-Y tolerance"));
            ui.add(egui::DragValue::new(&mut self.options.near_y).range(0.0..=1.).speed(0.0025).max_decimals(4));
            ui.label(tr("Min a,b distance"));
            ui.add(egui::DragValue::new(&mut self.options.min_chroma).range(0.0001..=1.).speed(0.005).max_decimals(4));
        });
        let key = Key { stamp: snapshot.stamp.clone(), analysis, options: self.options };
        if let Some(read) = &mut self.reading {
            if read.key.stamp != key.stamp {
                read.retired = true;
            }
        }
        // Never display an old report under changed source identity, ROI,
        // alpha/band input or threshold controls.
        if self.ready.as_ref().is_some_and(|r| r.key != key) {
            self.ready = None;
            self.selected = None;
        }
        if self.error.as_ref().is_some_and(|(k, _)| *k != key) {
            self.error = None;
        }
        if let Some(read) = &self.reading {
            match read.recv.try_recv() {
                Ok(answer) => {
                    let current = !read.retired && read.key == key;
                    self.reading = None;
                    if current {
                        match answer {
                            Ok(work) => {
                                let (value, chroma, near) = textures(ui.ctx(), &work.report);
                                self.ready = Some(Ready { key: key.clone(), work, value, chroma, near });
                                self.selected = None;
                            }
                            Err(e) => self.error = Some((key.clone(), e)),
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    let current = !read.retired && read.key == key;
                    self.reading = None;
                    if current {
                        self.error = Some((key.clone(), tr("The structure worker stopped.").into()));
                    }
                }
                Err(mpsc::TryRecvError::Empty) => {
                    ui.ctx().request_repaint_after(Duration::from_millis(50));
                }
            }
        }
        if self.reading.is_some() {
            ui.label(tr("Calculating exact numeric masses and boundary statistics…"));
        }
        if ui.add_enabled(self.reading.is_none(), egui::Button::new(tr("Compute structure"))).clicked() {
            self.error = None;
            self.ready = None;
            self.selected = None;
            self.start(snapshot.clone(), key.clone());
        }
        if let Some((_, error)) = &self.error {
            ui.label(error);
        }
        let Some(ready) = &self.ready else {
            ui.small(tr(
                "Run the current configuration explicitly. Changing a source or parameter invalidates earlier numbers.",
            ));
            return;
        };
        ui.separator();
        ui.label(tr("Axis names describe comparison direction, not edge tangent. Energies are weighted mean squares; pair coverage is not confidence."));
        for level in &ready.work.report.levels {
            ui.strong(format!("{} px  ·  {}×{}", level.cell_side, level.width, level.height));
            axis(ui, "X →", level.x);
            axis(ui, "Y ↓", level.y);
        }
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            for (kind, label) in [
                (Map::Value, tr("Value masses")),
                (Map::Chroma, tr("Chroma masses")),
                (Map::Near, tr("Near-Y boundary pairs")),
            ] {
                if ui.selectable_label(self.kind == kind, label).clicked() {
                    self.kind = kind;
                    self.selected = None;
                }
            }
        });
        match self.kind {
            Map::Value | Map::Chroma => {
                let (tex, map, top) = if self.kind == Map::Value {
                    (&ready.value, &ready.work.report.value, &ready.work.value_top)
                } else {
                    (&ready.chroma, &ready.work.report.chroma, &ready.work.chroma_top)
                };
                ui.small(tr("False colors identify connected component IDs only; category is the value interval or quantized a,b bin. Transparent samples are absent. Click a region in the map to inspect its exact ID."));
                let (rect, response) = picture(ui, tex, Sense::click());
                if response.clicked() {
                    if let Some(p) = response.interact_pointer_pos() {
                        self.selected = at(map, r, rect, p);
                    }
                }
                if let Some(m) = self.selected.and_then(|id| mass(map, id)) {
                    ui.strong(tr("Selected component"));
                    detail(ui, r, m);
                    let [x0, y0, x1, y1] = m.bounds;
                    let at = |x: u32, y: u32| {
                        pos2(
                            rect.left() + x as f32 / r.width as f32 * rect.width(),
                            rect.top() + y as f32 / r.height as f32 * rect.height(),
                        )
                    };
                    ui.painter().rect_stroke(
                        Rect::from_min_max(at(x0, y0), at(x1, y1)),
                        0.,
                        egui::Stroke::new(2., Color32::WHITE),
                        egui::StrokeKind::Inside,
                    );
                }
                ui.label(format!("{} {}", map.masses.len(), tr("connected components")));
                ui.small(tr(
                    "Largest 16 by alpha-byte weight; click any actual map component, including smaller ones.",
                ));
                for id in top {
                    if let Some(m) = mass(map, *id) {
                        ui.horizontal_wrapped(|ui| {
                            let (swatch, _) = ui.allocate_exact_size(vec2(16., 12.), Sense::hover());
                            ui.painter().rect_filled(swatch, 0., id_ink(m.id));
                            if ui
                                .selectable_label(
                                    self.selected == Some(m.id),
                                    format!("#{} · {} · {}", m.id, m.count, cat(m.category)),
                                )
                                .clicked()
                            {
                                self.selected = Some(m.id);
                            }
                        });
                    }
                }
            }
            Map::Near => {
                let n = &ready.work.report.near;
                ui.label(format!(
                    "{} {} · {} {} · {} {}",
                    tr("Right pairs"),
                    n.x_count,
                    tr("Down pairs"),
                    n.y_count,
                    tr("Lesser alpha-byte weight"),
                    n.weight
                ));
                ui.small(tr("A marked pixel starts an admitted pair with |ΔY| within tolerance and sufficient rectangular OKLab a,b difference. Red = right, blue = down, cream = both; dark = admitted without flag; transparency = absent. Not a threshold of visibility or individual equiluminance."));
                picture(ui, &ready.near, Sense::hover());
            }
        }
    }
    fn start(&mut self, snapshot: Arc<ScientificSnapshot>, key: Key) {
        let copy = key.clone();
        let (send, recv) = mpsc::channel();
        let worker = std::thread::Builder::new().name("procraft-structure-study".into()).spawn(move || {
            let answer = compute(&snapshot, &copy);
            let _ = send.send(answer);
        });
        if worker.is_ok() {
            self.reading = Some(Reading { key, recv, retired: false });
        } else {
            self.error = Some((key, tr("The structure worker could not start.").into()));
        }
    }
}
fn compute(snapshot: &ScientificSnapshot, key: &Key) -> Result<Work, String> {
    if snapshot.stamp != key.stamp {
        return Err(tr("Foreign structure source identity.").into());
    }
    let report = structure::analyze(
        snapshot.pixels.width,
        snapshot.pixels.height,
        &snapshot.pixels.rgba,
        snapshot.encoding,
        &key.analysis,
        &key.options,
    )
    .map_err(|e| e.to_string())?;
    let value_top = largest(&report.value);
    let chroma_top = largest(&report.chroma);
    Ok(Work { report, value_top, chroma_top })
}
fn largest(map: &MassMap) -> Vec<u32> {
    // Bound ranking work by 16 retained IDs even for a noisy 512² map.
    let mut best: Vec<(u64, u32)> = Vec::with_capacity(16);
    for m in &map.masses {
        let at = best.partition_point(|&(weight, id)| weight > m.weight || weight == m.weight && id < m.id);
        if at < 16 {
            if best.len() == 16 {
                let _ = best.pop();
            }
            best.insert(at, (m.weight, m.id));
        }
    }
    best.into_iter().map(|(_, id)| id).collect()
}
fn id_ink(id: u32) -> Color32 {
    if id == 0 {
        return Color32::TRANSPARENT;
    }
    // Stable ID-only pseudocolor. Collision is possible in the display,
    // selection is exact from the actual label array, not from color.
    let p = id.wrapping_mul(0x9E3779B1).rotate_left(13);
    let [_, r, g, b] = p.to_be_bytes();
    let lift = |v: u8| 52 + v / 2 + v / 5;
    Color32::from_rgb(lift(r), lift(g), lift(b))
}
fn textures(ctx: &Context, report: &StructureReport) -> (TextureHandle, TextureHandle, TextureHandle) {
    let dims = [report.roi.width as usize, report.roi.height as usize];
    let map = |name: &str, m: &MassMap| {
        ctx.load_texture(
            name,
            ColorImage::new(dims, m.labels.iter().copied().map(id_ink).collect()),
            TextureOptions::NEAREST,
        )
    };
    let value = map("scientific value component IDs", &report.value);
    let chroma = map("scientific chroma component IDs", &report.chroma);
    let pixels = report
        .value
        .labels
        .iter()
        .zip(&report.near.flags)
        .map(|(&id, &flags)| {
            if id == 0 {
                return Color32::TRANSPARENT;
            }
            match flags & 3 {
                1 => Color32::from_rgb(234, 88, 92),
                2 => Color32::from_rgb(85, 160, 248),
                3 => Color32::from_rgb(245, 224, 151),
                _ => Color32::from_gray(45),
            }
        })
        .collect();
    let near = ctx.load_texture("scientific near-y edge flags", ColorImage::new(dims, pixels), TextureOptions::NEAREST);
    (value, chroma, near)
}
fn picture(ui: &mut Ui, t: &TextureHandle, sense: Sense) -> (Rect, egui::Response) {
    let [w, h] = t.size();
    let scale = (ui.available_width().min(760.).max(1.) / w.max(1) as f32).min(330. / h.max(1) as f32);
    let (rect, response) = ui.allocate_exact_size(vec2(w as f32 * scale, h as f32 * scale), sense);
    ui.painter().rect_filled(rect, 0., ui.visuals().extreme_bg_color);
    ui.painter().image(t.id(), rect, Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)), Color32::WHITE);
    (rect, response)
}
fn mass(map: &MassMap, id: u32) -> Option<&Mass> {
    let m = map.masses.get(id.checked_sub(1)? as usize)?;
    (m.id == id).then_some(m)
}
fn at(map: &MassMap, r: Region, rect: Rect, p: Pos2) -> Option<u32> {
    if !rect.contains(p) || r.width == 0 || r.height == 0 {
        return None;
    }
    let x = (((p.x - rect.left()) / rect.width().max(1e-9)) * r.width as f32).floor() as u32;
    let y = (((p.y - rect.top()) / rect.height().max(1e-9)) * r.height as f32).floor() as u32;
    let index = y.min(r.height - 1) as usize * r.width as usize + x.min(r.width - 1) as usize;
    let id = *map.labels.get(index)?;
    mass(map, id).map(|m| m.id)
}
fn cat(c: Category) -> String {
    match c {
        Category::Value(i) => format!("{} {}", tr("Y interval"), u16::from(i) + 1),
        Category::Chroma(a, b) => format!("a,b ({a},{b})"),
    }
}
fn detail(ui: &mut Ui, r: Region, m: &Mass) {
    let [x0, y0, x1, y1] = m.bounds;
    ui.label(format!(
        "#{} · {} · {} {} · {} {} · {} {}",
        m.id,
        cat(m.category),
        m.count,
        tr("samples"),
        m.weight,
        tr("alpha-byte weight"),
        m.perimeter,
        tr("four-sided boundary length / px")
    ));
    ui.label(format!("{} [{},{}) × [{},{})", tr("Half-open snapshot bounds"), r.x + x0, r.x + x1, r.y + y0, r.y + y1));
}
fn number(v: Option<f64>) -> String {
    v.map_or_else(|| "—".into(), |x| format!("{x:.5}"))
}
fn axis(ui: &mut Ui, label: &str, a: Axis) {
    ui.horizontal_wrapped(|ui| {
        ui.monospace(label);
        ui.label(format!(
            "{} {}/{} · {} {:.1}% · +{} / −{} / ={}",
            tr("Pairs"),
            a.admitted,
            a.possible,
            tr("Support"),
            a.support * 100.,
            a.positive,
            a.negative,
            a.equal
        ));
        ui.label(format!(
            "{} {} · {} {} · {} {}",
            tr("Signed ΔY"),
            number(a.signed_mean),
            tr("Mean ΔY²"),
            number(a.y_energy),
            tr("Mean Δab²"),
            number(a.chroma_energy)
        ));
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use menrva_core::scientific_analysis::Encoding;
    #[test]
    fn scientific_structure_panel_real_reference_worker_rejects_changed_source() {
        use menrva_core::{CanvasSession, ScientificSource};
        use std::io::Cursor;
        let session = CanvasSession::new(4, 1);
        let put = |rgba: Vec<u8>| {
            let image = image::RgbaImage::from_raw(4, 1, rgba).unwrap();
            let mut bytes = Cursor::new(Vec::new());
            image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
            session.set_reference_picture(bytes.into_inner());
        };
        put(vec![0, 0, 0, 255, 255, 255, 255, 255, 255, 0, 255, 0, 255, 255, 255, 255]);
        let before = (session.edits(), session.reference_picture());
        let origin = ScientificSource::Reference(0);
        let snapshot = Arc::new(session.scientific_snapshot(origin).unwrap());
        let region = Region { x: 0, y: 0, width: 4, height: 1 };
        let opts = AnalysisOptions::new(region);
        let mut panel = StructurePanel::default();
        let ctx = Context::default();
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(920., 1300.));
        let mut time = 0.;
        let mut frame = |panel: &mut StructurePanel, source: &Arc<ScientificSnapshot>, events: Vec<egui::Event>| {
            time += 1. / 60.;
            let mut output = ctx.run_ui(
                egui::RawInput { screen_rect: Some(rect), time: Some(time), events, ..Default::default() },
                |ui| panel.show(ui, source, &opts, [region; 2]),
            );
            output.textures_delta.clear();
            output
        };
        fn find(shape: &egui::Shape, words: &str) -> Option<Pos2> {
            match shape {
                egui::Shape::Text(t) if t.galley.text() == words => Some(t.pos + t.galley.size() / 2.),
                egui::Shape::Vec(all) => all.iter().find_map(|s| find(s, words)),
                _ => None,
            }
        }
        let _ = frame(&mut panel, &snapshot, vec![]);
        let output = frame(&mut panel, &snapshot, vec![]);
        let button = output
            .shapes
            .iter()
            .find_map(|c| find(&c.shape, tr("Compute structure")))
            .expect("actual native structure button");
        let pointer = |pressed| egui::Event::PointerButton {
            pos: button,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Default::default(),
        };
        let _ = frame(&mut panel, &snapshot, vec![egui::Event::PointerMoved(button)]);
        let _ = frame(&mut panel, &snapshot, vec![pointer(true)]);
        let _ = frame(&mut panel, &snapshot, vec![pointer(false)]);
        for _ in 0..200 {
            let _ = frame(&mut panel, &snapshot, vec![]);
            if panel.ready.is_some() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        let ready = panel.ready.as_ref().expect("actual reference analytics worker result");
        assert_eq!(ready.work.report.value.masses.len(), 3);
        assert_eq!(ready.work.report.value.labels, [1, 2, 0, 3]);
        assert_eq!(ready.key.stamp, snapshot.stamp);
        assert_eq!((session.edits(), session.reference_picture()), before);
        put(vec![255, 255, 255, 255].repeat(4));
        let changed = Arc::new(session.scientific_snapshot(origin).unwrap());
        assert_ne!(changed.stamp, snapshot.stamp);
        let _ = frame(&mut panel, &changed, vec![]);
        assert!(
            panel.ready.is_none() && panel.reading.is_none(),
            "changed source cannot inherit labels, and requires explicit new analysis"
        );
    }
    #[test]
    fn scientific_structure_panel_actual_labels_and_texture_projection() {
        let rgba = [0, 0, 0, 255, 255, 255, 255, 255, 255, 0, 255, 0, 255, 255, 255, 255];
        let opt = AnalysisOptions::new(Region { x: 0, y: 0, width: 4, height: 1 });
        let r = structure::analyze(4, 1, &rgba, Encoding::SrgbStraightRgba8, &opt, &Options::default()).unwrap();
        assert_eq!(r.value.masses.len(), 3, "separated same-category patches stay distinct");
        let rect = Rect::from_min_size(Pos2::ZERO, vec2(400., 100.));
        assert_eq!(at(&r.value, r.roi, rect, pos2(50., 50.)), Some(1));
        assert_eq!(at(&r.value, r.roi, rect, pos2(250., 50.)), None);
        assert_eq!(at(&r.value, r.roi, rect, pos2(350., 50.)), Some(3));
        assert_eq!(largest(&r.value), vec![1, 2, 3]);
        assert_eq!(id_ink(0), Color32::TRANSPARENT);
        assert_ne!(id_ink(1), id_ink(2));
        let ctx = Context::default();
        let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(rect), ..Default::default() }, |ui| {
            let (v, c, n) = textures(ui.ctx(), &r);
            assert_eq!(v.size(), [4, 1]);
            assert_eq!(c.size(), [4, 1]);
            assert_eq!(n.size(), [4, 1]);
            picture(ui, &v, Sense::hover());
        });
        let uploads = out.textures_delta.set.len();
        out.textures_delta.clear();
        assert!(!out.shapes.is_empty());
        assert!(uploads >= 3);
    }
}
