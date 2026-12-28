//! Session-only Paper / Tooth Studio child. It reads explicit snapshots
//! of real paper and paint-stamp owners, or independent synthetic and
//! user-declared numerical fields. No writes to CanvasSession, brush
//! settings, artwork, existing paper plugin, palette or history.
mod surface_partition;

#[cfg(test)]
use egui::Rect;
use egui::{Color32, ColorImage, Stroke, TextureHandle, TextureOptions, Ui, pos2, vec2};
use menrva_core::{
    CanvasSession,
    paper_tooth::{
        self as tooth, BrushStamp, Error, Field, Fingerprint, Map, Maps, NativePaperReceipt, Origin, Preset, Response,
        Settings, Totals,
    },
    tr,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Plate {
    #[default]
    Surface,
    Contact,
    Delivery,
    Absorbed,
}
impl Plate {
    const ALL: [Self; 4] = [Self::Surface, Self::Contact, Self::Delivery, Self::Absorbed];
    fn name(self) -> &'static str {
        match self {
            Self::Surface => tr("Surface preview"),
            Self::Contact => tr("Contact mask"),
            Self::Delivery => tr("Delivered mask"),
            Self::Absorbed => tr("Absorbed proxy"),
        }
    }
    fn mask(self, r: &Response) -> &[u8] {
        match self {
            Self::Surface => &r.surface,
            Self::Contact => &r.contact,
            Self::Delivery => &r.delivered,
            Self::Absorbed => &r.absorbed,
        }
    }
}
fn field_name(f: Field) -> &'static str {
    match f {
        Field::Height => tr("Support height"),
        Field::Absorption => tr("Absorption / sizing"),
        Field::Fiber => tr("Axial fibers"),
    }
}
fn preset_name(p: Preset) -> &'static str {
    match p {
        Preset::Uniform => tr("Uniform control"),
        Preset::Fine => tr("Fine relief"),
        Preset::Granular => tr("Granular relief"),
        Preset::Woven => tr("Crossed weave"),
    }
}
fn field_index(f: Field) -> usize {
    match f {
        Field::Height => 0,
        Field::Absorption => 1,
        Field::Fiber => 2,
    }
}
fn origin_label(m: &Map) -> String {
    match m.origin() {
        Origin::Synthetic { preset } => format!("{} · {}", tr("Synthetic"), preset_name(*preset)),
        Origin::DeclaredPng { file_bytes, .. } => format!("{} · {file_bytes} {}", tr("Declared PNG"), tr("bytes")),
        Origin::NativeHeight { source_side, picture_derived, .. } => format!(
            "{} {source_side}² · {}",
            tr("Native artistic height"),
            if *picture_derived { tr("picture-derived") } else { tr("generated/stock") }
        ),
    }
}
fn origin_receipt(m: &Map) -> String {
    let source = match m.origin() {
        Origin::Synthetic { .. } => tr("Fixed synthetic authored input.").to_owned(),
        Origin::DeclaredPng { file_sha256, file_bytes } => {
            format!("{}: {} ({file_bytes} {})", tr("Original PNG SHA-256"), file_sha256.hex(), tr("bytes"))
        }
        Origin::NativeHeight { source_sha256, source_side, picture_derived } => format!(
            "{}: {} · {source_side}² · {}",
            tr("Original native tile SHA-256"),
            source_sha256.hex(),
            if *picture_derived { tr("picture-derived") } else { tr("generated/stock") }
        ),
    };
    format!("{}\n{}: {}", source, tr("Study scalar sample SHA-256"), m.fingerprint().hex())
}
fn short_hash(h: Fingerprint) -> String {
    h.hex().chars().take(12).collect()
}
fn gray_image(mask: &[u8]) -> ColorImage {
    ColorImage::new([tooth::SIDE, tooth::SIDE], mask.iter().copied().map(Color32::from_gray).collect())
}
fn plate_image(plate: Plate, r: &Response, paint: u32, ground: u32) -> Result<ColorImage, Error> {
    if plate == Plate::Surface {
        let rgba = tooth::swatch_rgba(&r.surface, paint, ground)?;
        Ok(ColorImage::from_rgba_unmultiplied([tooth::SIDE, tooth::SIDE], &rgba))
    } else {
        Ok(gray_image(plate.mask(r)))
    }
}
struct MapTexture {
    key: Fingerprint,
    texture: TextureHandle,
}
fn update_map(ctx: &egui::Context, slot: &mut Option<MapTexture>, map: &Map) {
    if slot.as_ref().is_some_and(|t| t.key == map.fingerprint()) {
        return;
    }
    let img = gray_image(map.pixels());
    let key = map.fingerprint();
    if let Some(old) = slot.as_mut() {
        old.texture.set(img, TextureOptions::NEAREST);
        old.key = key;
    } else {
        *slot = Some(MapTexture {
            key,
            texture: ctx.load_texture("paper numeric scalar field", img, TextureOptions::NEAREST),
        });
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct Key {
    maps: [Fingerprint; 3],
    stamp: Fingerprint,
    paint: u32,
    ground: u32,
    settings: Settings,
    pressure_b: u8,
}
struct Ready {
    key: Key,
    plate: Plate,
    a: Response,
    b: Response,
    left: TextureHandle,
    right: TextureHandle,
}

#[cfg(test)]
#[derive(Default)]
struct Hits {
    brush: Option<Rect>,
    paper: Option<Rect>,
    absorption: Option<Rect>,
    uniform: Option<Rect>,
    pressure_zero: Option<Rect>,
    absorbed: Option<Rect>,
}

pub(crate) struct PaperToothStudio {
    maps: Maps,
    preset: Preset,
    selected: Field,
    native: Option<NativePaperReceipt>,
    stamp: BrushStamp,
    settings: Settings,
    pressure_b: u8,
    ground: u32,
    ground_note: String,
    plate: Plate,
    textures: [Option<MapTexture>; 3],
    ready: Option<Ready>,
    partition: surface_partition::SurfacePartitionPanel,
    notice: Option<String>,
    #[cfg(test)]
    hits: Hits,
}
impl Default for PaperToothStudio {
    fn default() -> Self {
        Self {
            maps: Maps::default(),
            preset: Preset::default(),
            selected: Field::Height,
            native: None,
            stamp: BrushStamp::synthetic(),
            settings: Settings::default(),
            pressure_b: 80,
            ground: 0xffffff,
            ground_note: tr("Explicit study white").into(),
            plate: Plate::Surface,
            textures: [None, None, None],
            ready: None,
            partition: Default::default(),
            notice: None,
            #[cfg(test)]
            hits: Hits::default(),
        }
    }
}
impl PaperToothStudio {
    // Atomic field publication after successful bounded decoding.
    fn import(&mut self, field: Field, path: &std::path::Path) -> Result<(), Error> {
        let map = Map::read_declared_png(field, path)?;
        self.maps.replace(field, map)?;
        if field == Field::Height {
            self.native = None;
        }
        Ok(())
    }
    fn capture_paper(&mut self, session: &CanvasSession) -> Result<(), Error> {
        let shot = session.capture_tooth_paper()?;
        self.maps.replace(Field::Height, shot.height)?;
        self.native = Some(shot.receipt);
        Ok(())
    }
    fn capture_brush(&mut self, session: &CanvasSession) -> Result<(), Error> {
        self.stamp = session.capture_tooth_brush()?;
        Ok(())
    }
    fn refresh(&mut self, ctx: &egui::Context) -> Result<(), Error> {
        let key = Key {
            maps: Field::ALL.map(|f| self.maps.get(f).fingerprint()),
            stamp: self.stamp.fingerprint(),
            paint: self.stamp.paint_rgb(),
            ground: self.ground,
            settings: self.settings,
            pressure_b: self.pressure_b,
        };
        if self.ready.as_ref().is_none_or(|r| r.key != key) {
            let a = tooth::response(&self.maps, &self.stamp, self.settings)?;
            let b = tooth::response(&self.maps, &self.stamp, Settings { pressure: self.pressure_b, ..self.settings })?;
            let ia = plate_image(self.plate, &a, key.paint, key.ground)?;
            let ib = plate_image(self.plate, &b, key.paint, key.ground)?;
            let (left, right) = if let Some(mut old) = self.ready.take() {
                old.left.set(ia, TextureOptions::NEAREST);
                old.right.set(ib, TextureOptions::NEAREST);
                (old.left, old.right)
            } else {
                (
                    ctx.load_texture("paper tooth pressure A", ia, TextureOptions::NEAREST),
                    ctx.load_texture("paper tooth pressure B", ib, TextureOptions::NEAREST),
                )
            };
            self.ready = Some(Ready { key, plate: self.plate, a, b, left, right });
        } else if let Some(r) = self.ready.as_mut().filter(|r| r.plate != self.plate) {
            r.left.set(plate_image(self.plate, &r.a, key.paint, key.ground)?, TextureOptions::NEAREST);
            r.right.set(plate_image(self.plate, &r.b, key.paint, key.ground)?, TextureOptions::NEAREST);
            r.plate = self.plate;
        }
        Ok(())
    }
    fn map_fields(&mut self, ui: &mut Ui) {
        let width = ((ui.available_width() - 16.) / 3.).clamp(64., 168.);
        ui.horizontal_wrapped(|ui| {
            for f in Field::ALL {
                let map = self.maps.get(f);
                let Some(slot) = self.textures.get_mut(field_index(f)) else {
                    continue;
                };
                update_map(ui.ctx(), slot, map);
                let Some(texture) = slot.as_ref() else {
                    continue;
                };
                ui.vertical(|ui| {
                    ui.strong(field_name(f));
                    let r = ui.add(egui::Image::new((texture.texture.id(), vec2(width, width)))).rect;
                    if f == Field::Fiber {
                        // Sparse real axial glyphs on the scalar code
                        // map. No intensity-derived fiber inference.
                        for y in (8..tooth::SIDE).step_by(16) {
                            for x in (8..tooth::SIDE).step_by(16) {
                                let Some(&v) = map.pixels().get(y * tooth::SIDE + x) else {
                                    continue;
                                };
                                let axis = tooth::axis_degrees(v).to_radians();
                                let center = pos2(
                                    r.left() + r.width() * (x as f32 + 0.5) / tooth::SIDE as f32,
                                    r.top() + r.height() * (y as f32 + 0.5) / tooth::SIDE as f32,
                                );
                                let d = vec2(axis.cos() as f32, axis.sin() as f32) * width * 0.019;
                                ui.painter().line_segment([center - d, center + d], Stroke::new(2., Color32::BLACK));
                                ui.painter().line_segment([center - d, center + d], Stroke::new(1., Color32::WHITE));
                            }
                        }
                    }
                    ui.small(origin_label(map));
                    ui.small(format!("SHA-256 {}…", short_hash(map.fingerprint()))).on_hover_text(origin_receipt(map));
                });
            }
        });
        ui.small(tr("0–255 numerical codes: low/high support, low/high absorption. Fiber code 0 = horizontal, 128 = vertical, 255 approaches horizontal again. Lines show the declared axial field."));
    }
    pub(crate) fn show(&mut self, ui: &mut Ui, session: &CanvasSession) {
        #[cfg(test)]
        {
            self.hits = Hits::default();
        }
        ui.heading(tr("Paper / Tooth Studio"));
        ui.label(tr("Separate artistic support height, hypothetical sizing/absorption, fiber axis, backing and paint. Dimensionless controlled swatches only; existing paper and brush are untouched."));
        if let Some(message) = &self.notice {
            ui.label(message);
        }
        ui.horizontal_wrapped(|ui| {
            for preset in Preset::ALL {
                let r = ui.selectable_label(self.preset == preset, preset_name(preset));
                #[cfg(test)]
                if preset == Preset::Uniform {
                    self.hits.uniform = Some(r.rect);
                }
                if r.clicked() {
                    self.preset = preset;
                    self.maps = Maps::synthetic(preset);
                    self.native = None;
                    self.notice = Some(tr("All three fields set to independent synthetic examples.").into());
                }
            }
        });
        ui.small(tr(
            "All presets are independently authored numerical examples, not named paper products or measured fibers.",
        ));
        self.map_fields(ui);
        ui.horizontal_wrapped(|ui| {
            for f in Field::ALL {
                let r = ui.selectable_label(self.selected == f, field_name(f));
                #[cfg(test)]
                if f == Field::Absorption {
                    self.hits.absorption = Some(r.rect);
                }
                if r.clicked() {
                    self.selected = f;
                }
            }
            if ui.button(tr("Import numeric PNG…")).clicked()
                && let Some(path) = crate::files::dialog()
                    .set_title(tr("Open declared 128 × 128 numeric field"))
                    .add_filter(tr("PNG"), &["png"])
                    .pick_file()
            {
                let f = self.selected;
                self.notice = Some(match self.import(f, &path) {
                    Ok(()) => tr("Only the selected numerical field was replaced.").into(),
                    Err(e) => e.to_string(),
                });
            }
            if ui.button(tr("Reset this field")).clicked() {
                let f = self.selected;
                if self.maps.replace(f, Map::synthetic(self.preset, f)).is_ok() {
                    if f == Field::Height {
                        self.native = None;
                    }
                    self.notice = Some(tr("Only the selected field returned to its synthetic preset.").into());
                }
            }
        });
        ui.small(tr("Imports: exact 128×128 still opaque 8-bit grayscale or equal-RGB PNG, ≤2 MiB. No alpha flattening, color-to-depth inference or resizing."));
        ui.horizontal_wrapped(|ui| {
            let r = ui.button(tr("Capture active paper height"));
            #[cfg(test)]
            {
                self.hits.paper = Some(r.rect);
            }
            if r.clicked() {
                self.notice = Some(match self.capture_paper(session) {
                    Ok(()) => tr("Native artistic height captured; absorption and fibers unchanged.").into(),
                    Err(e) => e.to_string(),
                });
            }
            if ui.add_enabled(self.native.is_some(), egui::Button::new(tr("Use captured paper ground"))).clicked()
                && let Some(p) = &self.native
            {
                self.ground = p.ground_rgb;
                self.ground_note = if p.ground_from_paper {
                    tr("Captured native paper color").into()
                } else if p.canvas_background_visible {
                    tr("Captured stored canvas background RGB").into()
                } else {
                    tr("Captured hidden stored canvas background RGB (study only)").into()
                };
            }
        });
        if let Some(p) = &self.native {
            ui.small(format!(
                "{} · {}² → {}² · {}…",
                tr("Native artistic source"),
                p.source_side,
                tooth::SIDE,
                short_hash(p.original_tile)
            ))
            .on_hover_text(format!("{} {}", tr("Original tile SHA-256"), p.original_tile.hex()));
            ui.small(format!(
                "{}: {:.2} · {}: {:.2} · {}: {:.2} · {}: {:.2}",
                tr("Native strength"),
                p.strength,
                tr("scale"),
                p.scale,
                tr("depth"),
                p.depth,
                tr("tooth"),
                p.tooth
            ));
            ui.small(format!("{} · #{:06X} · {}", tr("Native backing snapshot"), p.ground_rgb, p.profile));
            ui.small(tr("Those are existing renderer controls and source codes, not measured physical properties or this study's control curve."));
        }
        ui.separator();
        ui.heading(tr("Comparative brush swatches"));
        ui.horizontal_wrapped(|ui| {
            let r = ui.button(tr("Capture current Paint stamp"));
            #[cfg(test)]
            {
                self.hits.brush = Some(r.rect);
            }
            if r.clicked() {
                self.notice = Some(match self.capture_brush(session) {
                    Ok(()) => tr("Actual current Paint stamp and settings captured read-only.").into(),
                    Err(e) => e.to_string(),
                });
            }
            if ui.button(tr("Synthetic circular stamp")).clicked() {
                self.stamp = BrushStamp::synthetic();
            }
        });
        if let Some(receipt) = self.stamp.receipt() {
            ui.small(format!(
                "{} · {} · #{:06X} · {}…",
                receipt.name,
                receipt.profile,
                receipt.stored_rgb,
                short_hash(self.stamp.fingerprint())
            ))
            .on_hover_text(format!(
                "{} {}",
                tr("Captured exact stamp SHA-256"),
                self.stamp.fingerprint().hex()
            ));
            ui.small(format!(
                "{} {:.1} px · {} {:.0}% · {} {:.0}%",
                tr("Native brush diameter"),
                receipt.diameter,
                tr("opacity slider"),
                receipt.opacity_slider * 100.,
                tr("pressure slider"),
                receipt.pressure_slider * 100.
            ));
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr("Use native opacity for coverage")).clicked() {
                    self.settings.coverage = (receipt.opacity_slider * 100.).round() as u8;
                }
                if ui.button(tr("Use pressure slider for A")).clicked() {
                    self.settings.pressure = (receipt.pressure_slider * 100.).round() as u8;
                }
            });
        } else {
            ui.small(tr("Synthetic circular stamp; capture a real Paint tool if desired."));
        }
        ui.horizontal_wrapped(|ui| {
            if ui.button(tr("White backing")).clicked() {
                self.ground = 0xffffff;
                self.ground_note = tr("Explicit study white").into();
            }
            if ui.button(tr("Warm backing")).clicked() {
                self.ground = 0xf4ecd8;
                self.ground_note = tr("Explicit study warm RGB").into();
            }
            if ui.button(tr("Stored canvas backing")).clicked() {
                let b = session.background();
                self.ground = crate::colours::to_hex([b.r, b.g, b.b]);
                self.ground_note = if b.visible {
                    tr("Stored canvas background RGB snapshot").into()
                } else {
                    tr("Hidden stored canvas RGB snapshot (study only)").into()
                };
            }
            ui.small(format!(
                "{} #{:06X} · {} #{:06X}",
                self.ground_note,
                self.ground,
                tr("Paint code"),
                self.stamp.paint_rgb()
            ));
        });
        ui.small(tr("The captured stamp is a fixed 128² coverage footprint, not a full brush stroke, its moving grain or wet paint. The backing and RGB numbers are hypothetical sRGB for this study; ICC canvas interpretation may differ."));
        ui.label(tr("Hold every field and the brush constant while comparing nominal pressure A and B."));
        ui.horizontal_wrapped(|ui| {
            for p in [0_u8, 25, 50, 75, 100] {
                let r = ui.selectable_label(self.settings.pressure == p, format!("A {p}%"));
                #[cfg(test)]
                if p == 0 {
                    self.hits.pressure_zero = Some(r.rect);
                }
                if r.clicked() {
                    self.settings.pressure = p;
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::Slider::new(&mut self.settings.pressure, 0..=100).text(tr("Pressure A")));
            ui.add(egui::Slider::new(&mut self.pressure_b, 0..=100).text(tr("Pressure B")));
            ui.add(egui::Slider::new(&mut self.settings.coverage, 0..=100).text(tr("Coverage")));
        });
        ui.horizontal_wrapped(|ui| {
            ui.add(egui::Slider::new(&mut self.settings.tooth, 0..=100).text(tr("Height contact")));
            ui.add(egui::Slider::new(&mut self.settings.absorption, 0..=100).text(tr("Absorption influence")));
            ui.add(egui::Slider::new(&mut self.settings.fiber_strength, 0..=100).text(tr("Fiber alignment")));
            ui.add(egui::Slider::new(&mut self.settings.axis_degrees, 0..=179).text(tr("Study axis °")));
        });
        ui.horizontal_wrapped(|ui| {
            for plane in Plate::ALL {
                let r = ui.selectable_label(self.plate == plane, plane.name());
                #[cfg(test)]
                if plane == Plate::Absorbed {
                    self.hits.absorbed = Some(r.rect);
                }
                if r.clicked() {
                    self.plate = plane;
                }
            }
        });
        match self.refresh(ui.ctx()) {
            Ok(()) => {
                if let Some(r) = &self.ready {
                    let side = ((ui.available_width() - 12.) / 2.).clamp(64., 250.);
                    ui.horizontal_wrapped(|ui| {
                        ui.vertical(|ui| {
                            ui.strong(format!("A · {}%", r.key.settings.pressure));
                            ui.add(egui::Image::new((r.left.id(), vec2(side, side))));
                        });
                        ui.vertical(|ui| {
                            ui.strong(format!("B · {}%", r.key.pressure_b));
                            ui.add(egui::Image::new((r.right.id(), vec2(side, side))));
                        });
                    });
                    report(ui, r.a.totals, r.b.totals);
                }
            }
            Err(e) => {
                self.ready = None;
                ui.label(e.to_string());
            }
        }
        ui.small(tr("Every cell uses offered ≥ contact ≥ delivered, with delivered = absorbed + surface exactly in nominal byte units. Surface is an illustrative linear-light swatch, not pigment or measured deposited/absorbed mass."));
        ui.small(tr("The study has no live moisture, capillary transport, drying, topographic measurement or permanent canvas change."));
        ui.separator();
        self.partition.show(ui, self.maps.get(Field::Height));
    }
}
fn report(ui: &mut Ui, a: Totals, b: Totals) {
    ui.small(tr("Exact summed proxy byte units (A / B; 255 × 128² maximum)"));
    egui::Grid::new("paper-tooth-result-totals").striped(true).show(ui, |ui| {
        for (name, x, y) in [
            (tr("Offered"), a.offered, b.offered),
            (tr("Contact"), a.contact, b.contact),
            (tr("Delivered"), a.delivered, b.delivered),
            (tr("Absorbed"), a.absorbed, b.absorbed),
            (tr("Surface"), a.surface, b.surface),
        ] {
            ui.label(name);
            ui.monospace(x.to_string());
            ui.monospace(y.to_string());
            ui.end_row();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput};
    fn pointer(at: Pos2, pressed: bool) -> Vec<Event> {
        vec![
            Event::PointerMoved(at),
            Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
        ]
    }
    #[test]
    fn scientific_paper_tooth_native_controls_real_stamp_checked_import_and_unchanged_canvas() {
        let session = CanvasSession::new(64, 64);
        session.set_color(0.2, 0.4, 0.6);
        session.set_brush_opacity(0.37);
        session.set_brush_pressure(0.62);
        let info = session.info();
        let color = session.color();
        let layers = session.layers();
        let background = session.background();
        let brush = session.current_brush();
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut panel = PaperToothStudio::default();
        let before = panel.maps.clone();
        let mut frame = |panel: &mut PaperToothStudio, events: Vec<Event>| {
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200., 1200.))),
                events,
                ..Default::default()
            };
            let mut out = ctx.clone().run_ui(raw, |ui| panel.show(ui, &session));
            out.textures_delta.clear();
        };
        fn click(frame: &mut impl FnMut(&mut PaperToothStudio, Vec<Event>), panel: &mut PaperToothStudio, at: Pos2) {
            frame(panel, vec![Event::PointerMoved(at)]);
            frame(panel, pointer(at, true));
            frame(panel, pointer(at, false));
            frame(panel, vec![]);
        }
        frame(&mut panel, vec![]);
        frame(&mut panel, vec![]);
        assert!(panel.stamp.receipt().is_none() && panel.native.is_none());
        assert!(panel.ready.is_some());
        let at = panel.hits.paper.unwrap().center();
        click(&mut frame, &mut panel, at);
        assert_eq!(panel.maps, before);
        assert!(panel.native.is_none());
        assert!(panel.notice.as_deref().is_some_and(|s| s.contains("No active")));
        let at = panel.hits.brush.unwrap().center();
        click(&mut frame, &mut panel, at);
        assert_eq!(panel.stamp.mask(), session.brush_stamp(tooth::SIDE as u32));
        assert_eq!(panel.stamp.receipt().unwrap().id, brush.id);
        assert_eq!(panel.stamp.paint_rgb(), 0x336699);
        let at = panel.hits.uniform.unwrap().center();
        click(&mut frame, &mut panel, at);
        assert_eq!(panel.maps, Maps::synthetic(Preset::Uniform));
        let at = panel.hits.absorption.unwrap().center();
        click(&mut frame, &mut panel, at);
        assert_eq!(panel.selected, Field::Absorption);
        // The actual same bounded path-import owner backs the native
        // file chooser. Generate harmless numeric fixtures without a
        // real file-picker event in the headless test.
        let dir = std::env::temp_dir().join(format!("procraft-paper-tooth-native-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let make = |alpha: bool, valid: bool| {
            let mut png = Vec::new();
            {
                let mut enc = png::Encoder::new(&mut png, tooth::SIDE as u32, tooth::SIDE as u32);
                enc.set_color(if alpha { png::ColorType::Rgba } else { png::ColorType::Grayscale });
                enc.set_depth(png::BitDepth::Eight);
                let mut w = enc.write_header().unwrap();
                let mut data = if alpha { vec![128; tooth::CELLS * 4] } else { vec![61; tooth::CELLS] };
                if alpha {
                    for px in data.as_chunks_mut::<4>().0 {
                        px[3] = 255;
                    }
                    if !valid {
                        data[3] = 0;
                    }
                }
                w.write_image_data(&data).unwrap();
                w.finish().unwrap();
            }
            png
        };
        let good = dir.join("numeric-absorption.png");
        std::fs::write(&good, make(false, true)).unwrap();
        let bad = dir.join("numeric-transparent.png");
        std::fs::write(&bad, make(true, false)).unwrap();
        let old = panel.maps.clone();
        panel.import(Field::Absorption, &good).unwrap();
        assert_eq!(panel.maps.get(Field::Height), old.get(Field::Height));
        assert_eq!(panel.maps.get(Field::Fiber), old.get(Field::Fiber));
        assert!(panel.maps.get(Field::Absorption).pixels().iter().all(|&v| v == 61));
        let admitted = panel.maps.clone();
        assert!(matches!(panel.import(Field::Absorption, &bad), Err(Error::Alpha)));
        assert_eq!(panel.maps, admitted);
        frame(&mut panel, vec![]);
        let ready = panel.ready.as_ref().unwrap();
        assert_eq!(ready.key.maps[1], panel.maps.get(Field::Absorption).fingerprint());
        let textures = (ready.left.id(), ready.right.id());
        let old_totals = (ready.a.totals, ready.b.totals);
        let at = panel.hits.pressure_zero.unwrap().center();
        click(&mut frame, &mut panel, at);
        let ready = panel.ready.as_ref().unwrap();
        assert_eq!(ready.a.totals, Totals::default());
        assert!(ready.b.totals.delivered > 0);
        assert_eq!(ready.b.totals, old_totals.1);
        assert_eq!((ready.left.id(), ready.right.id()), textures);
        let at = panel.hits.absorbed.unwrap().center();
        click(&mut frame, &mut panel, at);
        let ready = panel.ready.as_ref().unwrap();
        assert_eq!(ready.plate, Plate::Absorbed);
        assert_eq!(ready.a.totals, Totals::default());
        assert_eq!(ready.b.totals, old_totals.1);
        assert_eq!((ready.left.id(), ready.right.id()), textures);
        let after = session.info();
        assert_eq!(
            (after.revision, after.opacity, after.can_undo, after.can_redo),
            (info.revision, info.opacity, info.can_undo, info.can_redo)
        );
        assert_eq!(session.current_brush(), brush);
        assert_eq!(session.color(), color);
        assert_eq!(session.layers(), layers);
        assert_eq!(session.background(), background);
        let _ = std::fs::remove_dir_all(dir);
    }
}
