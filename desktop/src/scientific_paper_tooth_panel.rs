//! Session-only Paper / Tooth Studio child. It reads explicit snapshots
//! of real paper and paint-stamp owners, or independent synthetic and
//! user-declared numerical fields. No writes to CanvasSession, brush
//! settings, artwork, existing paper plugin, palette or history.
mod surface_partition;

use egui::{Color32, ColorImage, Rect, Stroke, TextureHandle, TextureOptions, Ui, pos2, vec2};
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
fn origin_receipt(m: &Map, scalar_hex: &str) -> String {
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
    format!("{}\n{}: {}", source, tr("Study scalar sample SHA-256"), scalar_hex)
}
fn short_hash(h: Fingerprint) -> String {
    h.hex().chars().take(12).collect()
}
fn gray_image(mask: &[u8]) -> ColorImage {
    ColorImage::new([tooth::SIDE, tooth::SIDE], mask.iter().copied().map(Color32::from_gray).collect())
}
#[cfg(test)]
std::thread_local! {
    static PLATE_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
fn plate_image(plate: Plate, r: &Response, paint: u32, ground: u32) -> Result<ColorImage, Error> {
    #[cfg(test)]
    PLATE_BUILDS.with(|n| n.set(n.get() + 1));
    if plate == Plate::Surface {
        let rgba = tooth::swatch_rgba(&r.surface, paint, ground)?;
        Ok(ColorImage::from_rgba_unmultiplied([tooth::SIDE, tooth::SIDE], &rgba))
    } else {
        Ok(gray_image(plate.mask(r)))
    }
}
#[cfg(test)]
std::thread_local! {
    static SCALAR_HEX_FORMATS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
fn map_scalar_hex(key: Fingerprint) -> String {
    #[cfg(test)]
    SCALAR_HEX_FORMATS.with(|work| work.set(work.get() + 1));
    key.hex()
}
struct MapTexture {
    key: Fingerprint,
    // Exactly 64 lowercase ASCII hex digits of the admitted scalar key.
    // Source attribution remains separate: different encoded files,
    // presets or native captures can supply the same scalar pixels.
    scalar_hex: String,
    texture: TextureHandle,
}
fn update_map(ctx: &egui::Context, slot: &mut Option<MapTexture>, map: &Map) {
    if slot.as_ref().is_some_and(|t| t.key == map.fingerprint()) {
        return;
    }
    let img = gray_image(map.pixels());
    let key = map.fingerprint();
    let scalar_hex = map_scalar_hex(key);
    if let Some(old) = slot.as_mut() {
        old.texture.set(img, TextureOptions::NEAREST);
        old.key = key;
        old.scalar_hex = scalar_hex;
    } else {
        *slot = Some(MapTexture {
            key,
            scalar_hex,
            texture: ctx.load_texture("paper numeric scalar field", img, TextureOptions::NEAREST),
        });
    }
}
// Fixed sparse sample centres, expressed in the scalar map's own
// coordinates. Store only unit directions; native layout and width are
// deliberately not part of this bounded source owner.
const FIBER_FIRST: usize = 8;
const FIBER_STEP: usize = 16;
const FIBER_GRID: usize = (tooth::SIDE - FIBER_FIRST).div_ceil(FIBER_STEP);
const FIBER_COUNT: usize = FIBER_GRID * FIBER_GRID;
struct FiberDirections {
    source: Fingerprint,
    units: [egui::Vec2; FIBER_COUNT],
}
fn fiber_xy(i: usize) -> (usize, usize) {
    (FIBER_FIRST + FIBER_STEP * (i % FIBER_GRID), FIBER_FIRST + FIBER_STEP * (i / FIBER_GRID))
}
#[cfg(test)]
std::thread_local! {
    static FIBER_DIRECTION_BUILDS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}
fn fiber_unit(code: u8) -> egui::Vec2 {
    #[cfg(test)]
    FIBER_DIRECTION_BUILDS.with(|n| n.set(n.get() + 1));
    let axis = tooth::axis_degrees(code).to_radians();
    vec2(axis.cos() as f32, axis.sin() as f32)
}
fn fiber_vectors<'a>(slot: &'a mut Option<FiberDirections>, map: &Map) -> Option<&'a [egui::Vec2; FIBER_COUNT]> {
    if map.field() != Field::Fiber || map.pixels().len() != tooth::CELLS {
        return None;
    }
    let source = map.fingerprint();
    if slot.as_ref().is_none_or(|owner| owner.source != source) {
        let mut units = [egui::Vec2::ZERO; FIBER_COUNT];
        for (i, unit) in units.iter_mut().enumerate() {
            let (x, y) = fiber_xy(i);
            *unit = fiber_unit(*map.pixels().get(y * tooth::SIDE + x)?);
        }
        *slot = Some(FiberDirections { source, units });
    }
    slot.as_ref().map(|owner| &owner.units)
}
fn paint_fiber(ui: &Ui, r: Rect, width: f32, x: usize, y: usize, unit: egui::Vec2) {
    let center = pos2(
        r.left() + r.width() * (x as f32 + 0.5) / tooth::SIDE as f32,
        r.top() + r.height() * (y as f32 + 0.5) / tooth::SIDE as f32,
    );
    let d = unit * width * 0.019;
    ui.painter().line_segment([center - d, center + d], Stroke::new(2., Color32::BLACK));
    ui.painter().line_segment([center - d, center + d], Stroke::new(1., Color32::WHITE));
}
fn draw_cached_fibers(ui: &Ui, r: Rect, width: f32, map: &Map, owner: &mut Option<FiberDirections>) {
    let Some(units) = fiber_vectors(owner, map) else {
        return;
    };
    for (i, &unit) in units.iter().enumerate() {
        let (x, y) = fiber_xy(i);
        paint_fiber(ui, r, width, x, y, unit);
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
#[derive(Clone, Copy, PartialEq, Eq)]
struct ResponseKey {
    maps: [Fingerprint; 3],
    stamp: Fingerprint,
    settings: Settings,
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct PlateKey {
    response: ResponseKey,
    plate: Plate,
    rgb: Option<[u32; 2]>,
}
impl Key {
    fn response(self, pressure: u8) -> ResponseKey {
        ResponseKey { maps: self.maps, stamp: self.stamp, settings: Settings { pressure, ..self.settings } }
    }
    fn plate_key(self, pressure: u8, plate: Plate) -> PlateKey {
        PlateKey {
            response: self.response(pressure),
            plate,
            rgb: (plate == Plate::Surface).then_some([self.paint, self.ground]),
        }
    }
}
#[cfg(test)]
std::thread_local! {
    // Attempts, and exact cell count of completed numerical responses.
    static RESPONSE_WORK: std::cell::Cell<[usize; 2]> = const { std::cell::Cell::new([0, 0]) };
}
fn study_response(maps: &Maps, stamp: &BrushStamp, settings: Settings) -> Result<Response, Error> {
    let result = tooth::response(maps, stamp, settings);
    #[cfg(test)]
    RESPONSE_WORK.with(|work| {
        let [calls, cells] = work.get();
        work.set([calls + 1, cells + result.as_ref().map_or(0, |r| r.surface.len())]);
    });
    result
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
    import: Option<Rect>,
    reset: Option<Rect>,
    absorption: Option<Rect>,
    uniform: Option<Rect>,
    pressure_zero: Option<Rect>,
    warm_backing: Option<Rect>,
    absorbed: Option<Rect>,
    surface_plate: Option<Rect>,
    map_hash: [Option<egui::Id>; 3],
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
    fiber_directions: Option<FiberDirections>,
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
            fiber_directions: None,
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
        let old = self.ready.as_ref();
        if old.is_some_and(|r| r.key == key && r.plate == self.plate) {
            return Ok(());
        }
        // The admitted numerical response does not consume the paint or
        // backing RGB, the displayed plate or any source metadata.
        let response_a = key.response(key.settings.pressure);
        let response_b = key.response(key.pressure_b);
        let a = if old.is_none_or(|r| r.key.response(r.key.settings.pressure) != response_a) {
            Some(study_response(&self.maps, &self.stamp, response_a.settings)?)
        } else {
            None
        };
        let b = if old.is_none_or(|r| r.key.response(r.key.pressure_b) != response_b) {
            Some(study_response(&self.maps, &self.stamp, response_b.settings)?)
        } else {
            None
        };
        let next_a = a.as_ref().or_else(|| old.map(|r| &r.a)).ok_or(Error::Controls)?;
        let next_b = b.as_ref().or_else(|| old.map(|r| &r.b)).ok_or(Error::Controls)?;
        // Each installed texture has its own response identity, plate and
        // only the RGB inputs that its plate actually uses. Prepare all
        // changed images before touching either installed owner.
        let plate_a = key.plate_key(key.settings.pressure, self.plate);
        let plate_b = key.plate_key(key.pressure_b, self.plate);
        let ia = if old.is_none_or(|r| r.key.plate_key(r.key.settings.pressure, r.plate) != plate_a) {
            Some(plate_image(self.plate, next_a, key.paint, key.ground)?)
        } else {
            None
        };
        let ib = if old.is_none_or(|r| r.key.plate_key(r.key.pressure_b, r.plate) != plate_b) {
            Some(plate_image(self.plate, next_b, key.paint, key.ground)?)
        } else {
            None
        };
        if let Some(r) = self.ready.as_mut() {
            if let Some(ia) = ia {
                r.left.set(ia, TextureOptions::NEAREST);
            }
            if let Some(ib) = ib {
                r.right.set(ib, TextureOptions::NEAREST);
            }
            if let Some(a) = a {
                r.a = a;
            }
            if let Some(b) = b {
                r.b = b;
            }
            r.key = key;
            r.plate = self.plate;
        } else {
            let (Some(a), Some(b), Some(ia), Some(ib)) = (a, b, ia, ib) else {
                return Err(Error::Controls);
            };
            let left = ctx.load_texture("paper tooth pressure A", ia, TextureOptions::NEAREST);
            let right = ctx.load_texture("paper tooth pressure B", ib, TextureOptions::NEAREST);
            self.ready = Some(Ready { key, plate: self.plate, a, b, left, right });
        }
        Ok(())
    }
    fn map_fields(&mut self, ui: &mut Ui) {
        self.map_fields_with_text(ui, |map, texture| {
            (format!("SHA-256 {}…", &texture.scalar_hex[..12]), origin_receipt(map, &texture.scalar_hex))
        });
    }
    fn map_fields_with_text(&mut self, ui: &mut Ui, card_text: impl Fn(&Map, &MapTexture) -> (String, String)) {
        self.map_fields_with_fibers(ui, card_text, draw_cached_fibers);
    }
    fn map_fields_with_fibers(
        &mut self,
        ui: &mut Ui,
        card_text: impl Fn(&Map, &MapTexture) -> (String, String),
        draw_fibers: impl Fn(&Ui, Rect, f32, &Map, &mut Option<FiberDirections>),
    ) {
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
                        draw_fibers(ui, r, width, map, &mut self.fiber_directions);
                    }
                    ui.small(origin_label(map));
                    // The immutable scalar display follows the texture;
                    // the current map's provenance and localized description
                    // must still follow the admitted source, not the pixels.
                    let (label, receipt) = card_text(map, texture);
                    let _hash = ui.small(label).on_hover_text(receipt);
                    #[cfg(test)]
                    {
                        self.hits.map_hash[field_index(f)] = Some(_hash.id);
                    }
                });
            }
        });
        ui.small(tr("0–255 numerical codes: low/high support, low/high absorption. Fiber code 0 = horizontal, 128 = vertical, 255 approaches horizontal again. Lines show the declared axial field."));
    }
    pub(crate) fn show(&mut self, ui: &mut Ui, session: &CanvasSession) {
        self.show_with_refresh(ui, session, Self::refresh);
    }
    fn show_with_refresh(
        &mut self,
        ui: &mut Ui,
        session: &CanvasSession,
        refresh: impl FnOnce(&mut Self, &egui::Context) -> Result<(), Error>,
    ) {
        self.show_with_sources(ui, session, refresh, || {
            crate::files::dialog()
                .set_title(tr("Open declared 128 × 128 numeric field"))
                .add_filter(tr("PNG"), &["png"])
                .pick_file()
        });
    }
    fn show_with_sources(
        &mut self,
        ui: &mut Ui,
        session: &CanvasSession,
        refresh: impl FnOnce(&mut Self, &egui::Context) -> Result<(), Error>,
        choose_png: impl FnOnce() -> Option<std::path::PathBuf>,
    ) {
        #[cfg(test)]
        {
            self.hits = Hits::default();
        }
        ui.heading(tr("Paper / Tooth Studio"));
        ui.label(tr("Separate artistic support height, hypothetical sizing/absorption, fiber axis, backing and paint. Dimensionless controlled swatches only; existing paper and brush are untouched."));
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
            let import = ui.button(tr("Import numeric PNG…"));
            #[cfg(test)]
            {
                self.hits.import = Some(import.rect);
            }
            if import.clicked()
                && let Some(path) = choose_png()
            {
                let f = self.selected;
                self.notice = Some(match self.import(f, &path) {
                    Ok(()) => tr("Only the selected numerical field was replaced.").into(),
                    Err(e) => e.to_string(),
                });
            }
            let reset = ui.button(tr("Reset this field"));
            #[cfg(test)]
            {
                self.hits.reset = Some(reset.rect);
            }
            if reset.clicked() {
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
        // All controls which can replace a scalar source are settled before
        // drawing any card. Its texture and live provenance now describe
        // the same map the response and optional partition consume below.
        self.map_fields(ui);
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
        // The shared notice follows its last possible writer this frame.
        if let Some(message) = &self.notice {
            ui.label(message);
        }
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
            let warm = ui.button(tr("Warm backing"));
            #[cfg(test)]
            {
                self.hits.warm_backing = Some(warm.rect);
            }
            if warm.clicked() {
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
                match plane {
                    Plate::Absorbed => self.hits.absorbed = Some(r.rect),
                    Plate::Surface => self.hits.surface_plate = Some(r.rect),
                    _ => {}
                }
                if r.clicked() {
                    self.plate = plane;
                }
            }
        });
        match refresh(self, ui.ctx()) {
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
mod texture_receipts {
    // A painter-free fixture owns the actual upload/free commands alongside the
    // shapes. Retain each ordered update, including the atlas and non-study textures.
    #[derive(PartialEq)]
    pub(super) struct TextureReceipt {
        pub(super) set: std::collections::HashMap<egui::TextureId, Vec<egui::epaint::ImageDelta>>,
        pub(super) free: std::collections::HashSet<egui::TextureId>,
    }

    impl std::fmt::Debug for TextureReceipt {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.debug_struct("TextureReceipt").field("uploads", &self.set.len()).field("free", &self.free).finish()
        }
    }

    pub(super) struct ObservedFrame {
        output: egui::FullOutput,
        pub(super) textures_delta: TextureReceipt,
    }

    impl std::ops::Deref for ObservedFrame {
        type Target = egui::FullOutput;

        fn deref(&self) -> &Self::Target {
            &self.output
        }
    }

    impl ObservedFrame {
        pub(super) fn take(mut output: egui::FullOutput) -> Self {
            let set = std::mem::take(&mut output.textures_delta.set)
                .into_iter()
                .map(|(id, updates)| (id, updates.into_iter().collect()))
                .collect();
            let free = std::mem::take(&mut output.textures_delta.free).into_iter().collect();
            assert!(output.textures_delta.is_empty());
            let textures_delta = TextureReceipt { set, free };
            assert!(textures_delta.set.values().all(|updates| !updates.is_empty()));
            assert!(!textures_delta.free.contains(&egui::TextureId::default()));
            Self { output, textures_delta }
        }

        pub(super) fn initial_atlas(&self) {
            let updates = &self.textures_delta.set[&egui::TextureId::default()];
            let first = &updates[0];
            assert!(first.is_whole());
            let egui::ImageData::Color(image) = &first.image;
            assert_eq!(image.pixels.first(), Some(&egui::Color32::WHITE));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::texture_receipts::ObservedFrame;
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput};
    fn pointer(at: Pos2, pressed: bool) -> Vec<Event> {
        vec![
            Event::PointerMoved(at),
            Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
        ]
    }
    fn former_refresh(panel: &mut PaperToothStudio, ctx: &egui::Context) -> Result<(), Error> {
        let key = Key {
            maps: Field::ALL.map(|f| panel.maps.get(f).fingerprint()),
            stamp: panel.stamp.fingerprint(),
            paint: panel.stamp.paint_rgb(),
            ground: panel.ground,
            settings: panel.settings,
            pressure_b: panel.pressure_b,
        };
        if panel.ready.as_ref().is_none_or(|r| r.key != key) {
            let a = study_response(&panel.maps, &panel.stamp, panel.settings)?;
            let b =
                study_response(&panel.maps, &panel.stamp, Settings { pressure: panel.pressure_b, ..panel.settings })?;
            let ia = plate_image(panel.plate, &a, key.paint, key.ground)?;
            let ib = plate_image(panel.plate, &b, key.paint, key.ground)?;
            let (left, right) = if let Some(mut old) = panel.ready.take() {
                old.left.set(ia, TextureOptions::NEAREST);
                old.right.set(ib, TextureOptions::NEAREST);
                (old.left, old.right)
            } else {
                (
                    ctx.load_texture("paper tooth pressure A", ia, TextureOptions::NEAREST),
                    ctx.load_texture("paper tooth pressure B", ib, TextureOptions::NEAREST),
                )
            };
            panel.ready = Some(Ready { key, plate: panel.plate, a, b, left, right });
        } else if let Some(r) = panel.ready.as_mut().filter(|r| r.plate != panel.plate) {
            r.left.set(plate_image(panel.plate, &r.a, key.paint, key.ground)?, TextureOptions::NEAREST);
            r.right.set(plate_image(panel.plate, &r.b, key.paint, key.ground)?, TextureOptions::NEAREST);
            r.plate = panel.plate;
        }
        Ok(())
    }

    fn former_texture_refresh(panel: &mut PaperToothStudio, ctx: &egui::Context) -> Result<(), Error> {
        let key = Key {
            maps: Field::ALL.map(|f| panel.maps.get(f).fingerprint()),
            stamp: panel.stamp.fingerprint(),
            paint: panel.stamp.paint_rgb(),
            ground: panel.ground,
            settings: panel.settings,
            pressure_b: panel.pressure_b,
        };
        let old = panel.ready.as_ref();
        if old.is_some_and(|r| r.key == key && r.plate == panel.plate) {
            return Ok(());
        }
        // The admitted numerical response does not consume the paint or
        // backing RGB, the displayed plate or any source metadata.
        let response_a = key.response(key.settings.pressure);
        let response_b = key.response(key.pressure_b);
        let a = if old.is_none_or(|r| r.key.response(r.key.settings.pressure) != response_a) {
            Some(study_response(&panel.maps, &panel.stamp, response_a.settings)?)
        } else {
            None
        };
        let b = if old.is_none_or(|r| r.key.response(r.key.pressure_b) != response_b) {
            Some(study_response(&panel.maps, &panel.stamp, response_b.settings)?)
        } else {
            None
        };
        let next_a = a.as_ref().or_else(|| old.map(|r| &r.a)).ok_or(Error::Controls)?;
        let next_b = b.as_ref().or_else(|| old.map(|r| &r.b)).ok_or(Error::Controls)?;
        // Prepare both plates before touching either installed texture or
        // numerical owner. Refusal cannot install half the new comparison.
        let ia = plate_image(panel.plate, next_a, key.paint, key.ground)?;
        let ib = plate_image(panel.plate, next_b, key.paint, key.ground)?;
        if let Some(r) = panel.ready.as_mut() {
            r.left.set(ia, TextureOptions::NEAREST);
            r.right.set(ib, TextureOptions::NEAREST);
            if let Some(a) = a {
                r.a = a;
            }
            if let Some(b) = b {
                r.b = b;
            }
            r.key = key;
            r.plate = panel.plate;
        } else {
            let (Some(a), Some(b)) = (a, b) else {
                return Err(Error::Controls);
            };
            let left = ctx.load_texture("paper tooth pressure A", ia, TextureOptions::NEAREST);
            let right = ctx.load_texture("paper tooth pressure B", ib, TextureOptions::NEAREST);
            panel.ready = Some(Ready { key, plate: panel.plate, a, b, left, right });
        }
        Ok(())
    }

    #[derive(Default)]
    struct PlateEvidence {
        latest: [[Option<std::sync::Arc<ColorImage>>; 2]; 2],
    }
    impl PlateEvidence {
        // Compare real installed texture contents, not the frequency of
        // uploads. Reconstruct retained images independently from each
        // context's actual native TextureDelta and maintain exact owners.
        fn observe(&mut self, mut outputs: [&mut ObservedFrame; 2], ready: &Ready) -> [[bool; 2]; 2] {
            let mut uploads = [[false; 2]; 2];
            let ids = texture_ids(ready);
            let responses = [&ready.a, &ready.b];
            for (i, (id, r)) in ids.into_iter().zip(responses).enumerate() {
                let expected = plate_image(ready.plate, r, ready.key.paint, ready.key.ground).unwrap();
                for (ctx, out) in outputs.iter_mut().enumerate() {
                    assert!(!out.textures_delta.free.contains(&id));
                    if let Some(delta) = out.textures_delta.set.remove(&id) {
                        assert_eq!(delta.len(), 1);
                        assert!(delta[0].is_whole());
                        assert_eq!(delta[0].options, TextureOptions::NEAREST);
                        let egui::ImageData::Color(image) = &delta[0].image;
                        self.latest[ctx][i] = Some(std::sync::Arc::clone(image));
                        uploads[ctx][i] = true;
                    }
                    assert_eq!(self.latest[ctx][i].as_deref(), Some(&expected));
                }
            }
            uploads
        }
    }
    fn plate_builds() -> usize {
        PLATE_BUILDS.with(std::cell::Cell::get)
    }
    fn reset_plate_builds() {
        PLATE_BUILDS.with(|n| n.set(0));
    }

    fn response_work() -> [usize; 2] {
        RESPONSE_WORK.with(std::cell::Cell::get)
    }
    fn reset_response_work() {
        RESPONSE_WORK.with(|work| work.set([0, 0]));
    }
    fn response_pointers(r: &Ready) -> [[*const u8; 4]; 2] {
        [&r.a, &r.b].map(|r| [r.contact.as_ptr(), r.delivered.as_ptr(), r.absorbed.as_ptr(), r.surface.as_ptr()])
    }
    fn texture_ids(r: &Ready) -> [egui::TextureId; 2] {
        [r.left.id(), r.right.id()]
    }

    #[test]
    fn native_paper_tooth_reuses_exact_independent_responses_across_real_pair_frames() {
        let session = CanvasSession::new(64, 64);
        let before = session.info();
        let brush = session.current_brush();
        let layers = session.layers();
        let color = session.color();
        let background = session.background();
        let contexts = [Context::default(), Context::default()];
        for ctx in &contexts {
            crate::look::install_fonts_now(ctx);
            ctx.options_mut(|o| o.max_passes = std::num::NonZeroUsize::new(1).unwrap());
        }
        let mut panels = [PaperToothStudio::default(), PaperToothStudio::default()];
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1200., 1800.));
        let time = std::cell::Cell::new(0.);
        let retained = std::cell::RefCell::new(PlateEvidence::default());
        let last_uploads = std::cell::Cell::new([[false; 2]; 2]);
        let draw = |panel: &mut PaperToothStudio, former: bool, events: Vec<Event>| {
            if former {
                time.set(time.get() + 1. / 60.);
            }
            let ctx = &contexts[usize::from(!former)];
            reset_response_work();
            reset_plate_builds();
            let out = ObservedFrame::take(ctx.run_ui(
                RawInput { screen_rect: Some(screen), time: Some(time.get()), events, ..Default::default() },
                |ui| {
                    if former {
                        panel.show_with_refresh(ui, &session, former_refresh);
                    } else {
                        panel.show(ui, &session);
                    }
                },
            ));
            if time.get() == 1. / 60. {
                out.initial_atlas();
            }
            (out, response_work(), plate_builds())
        };
        let pair = |panels: &mut [PaperToothStudio; 2], events: Vec<Event>| {
            let (mut old, old_work, old_builds) = draw(&mut panels[0], true, events.clone());
            let (mut current, current_work, current_builds) = draw(&mut panels[1], false, events);
            assert_eq!(old.shapes, current.shapes);
            let [a, b] = panels.each_ref().map(|p| p.ready.as_ref().unwrap());
            assert!(a.key == b.key);
            assert_eq!(a.plate, b.plate);
            assert_eq!(a.a, b.a);
            assert_eq!(a.b, b.b);
            assert_eq!(texture_ids(a), texture_ids(b));
            let uploads = retained.borrow_mut().observe([&mut old, &mut current], b);
            last_uploads.set(uploads);
            assert_eq!(old.textures_delta, current.textures_delta);
            assert_eq!([old_builds, current_builds], uploads.map(|s| s.into_iter().filter(|v| *v).count()));
            (old_work, current_work)
        };
        assert_eq!(pair(&mut panels, vec![]), ([2, 2 * tooth::CELLS], [2, 2 * tooth::CELLS]));
        assert_eq!(pair(&mut panels, vec![]), ([0, 0], [0, 0]));
        let ids = texture_ids(panels[1].ready.as_ref().unwrap());
        let b_ptr = response_pointers(panels[1].ready.as_ref().unwrap())[1];
        let mut visits = [0, 0];
        let mut calls = [0, 0];
        let mut uploads = [0, 0];
        // 120 consecutive actual draft changes; 101 distinct admissible
        // pressure codes, so the cycle also exercises returning to a prior
        // code without accidentally retaining stale historical owners.
        for i in 1..=120 {
            let pressure = ((40 + i) % 101) as u8;
            for p in &mut panels {
                p.settings.pressure = pressure;
            }
            let (old, now) = pair(&mut panels, vec![]);
            assert_eq!((old, now), ([2, 2 * tooth::CELLS], [1, tooth::CELLS]));
            assert_eq!(last_uploads.get(), [[true, true], [true, false]]);
            for (i, sides) in last_uploads.get().into_iter().enumerate() {
                uploads[i] += sides.into_iter().filter(|v| *v).count();
            }
            assert_eq!(texture_ids(panels[1].ready.as_ref().unwrap()), ids);
            assert_eq!(response_pointers(panels[1].ready.as_ref().unwrap())[1], b_ptr);
            calls[0] += old[0];
            calls[1] += now[0];
            visits[0] += old[1];
            visits[1] += now[1];
        }
        assert_eq!(calls, [240, 120]);
        assert_eq!(visits, [3_932_160, 1_966_080]);
        assert_eq!(uploads, [240, 120]);
        assert_eq!(uploads.map(|n| n * tooth::CELLS * 4), [15_728_640, 7_864_320]);

        // Actual native A=0 control: the same real response owner follows
        // the release; B's allocation and all values remain untouched.
        let at = panels[1].hits.pressure_zero.unwrap().center();
        pair(&mut panels, pointer(at, true));
        assert_eq!(pair(&mut panels, pointer(at, false)), ([2, 2 * tooth::CELLS], [1, tooth::CELLS]));
        assert_eq!(panels[1].ready.as_ref().unwrap().a.totals, Totals::default());
        assert_eq!(response_pointers(panels[1].ready.as_ref().unwrap())[1], b_ptr);
        // B-only and shared inputs are deliberately separate.
        let a_ptr = response_pointers(panels[1].ready.as_ref().unwrap())[0];
        for p in &mut panels {
            p.pressure_b = 61;
        }
        assert_eq!(pair(&mut panels, vec![Event::PointerGone]), ([2, 2 * tooth::CELLS], [1, tooth::CELLS]));
        assert_eq!(response_pointers(panels[1].ready.as_ref().unwrap())[0], a_ptr);
        let both = response_pointers(panels[1].ready.as_ref().unwrap());
        for ground in [0xf4ecd8, 0x1821a7, 0xffffff] {
            for p in &mut panels {
                p.ground = ground;
            }
            assert_eq!(pair(&mut panels, vec![]), ([2, 2 * tooth::CELLS], [0, 0]));
            assert_eq!(response_pointers(panels[1].ready.as_ref().unwrap()), both);
            assert_eq!(texture_ids(panels[1].ready.as_ref().unwrap()), ids);
        }
        // The native backing button follows the same color-only path.
        let at = panels[1].hits.warm_backing.unwrap().center();
        pair(&mut panels, pointer(at, true));
        assert_eq!(pair(&mut panels, pointer(at, false)), ([2, 2 * tooth::CELLS], [0, 0]));
        assert!(panels.iter().all(|p| p.ground == 0xf4ecd8));
        assert_eq!(response_pointers(panels[1].ready.as_ref().unwrap()), both);
        pair(&mut panels, vec![Event::PointerGone]);
        // All four actual plate selectors share those numerical responses.
        for plate in [Plate::Contact, Plate::Delivery, Plate::Absorbed, Plate::Surface] {
            for p in &mut panels {
                p.plate = plate;
            }
            assert_eq!(pair(&mut panels, vec![]), ([0, 0], [0, 0]));
            assert_eq!(response_pointers(panels[1].ready.as_ref().unwrap()), both);
        }
        for p in &mut panels {
            p.settings.coverage = 63;
        }
        assert_eq!(pair(&mut panels, vec![]), ([2, 2 * tooth::CELLS], [2, 2 * tooth::CELLS]));
        for p in &mut panels {
            p.maps.replace(Field::Height, Map::synthetic(Preset::Uniform, Field::Height)).unwrap();
        }
        assert_eq!(pair(&mut panels, vec![]), ([2, 2 * tooth::CELLS], [2, 2 * tooth::CELLS]));

        // Actual independent native stamp capture with an unchanged mask
        // despite different source RGB/name/pressure receipt. These controls
        // are captured metadata unless explicitly copied into Settings.
        let captured = CanvasSession::new(64, 64);
        captured.set_color(0.2, 0.4, 0.6);
        captured.set_brush_pressure(0.62);
        let former_stamp = panels[1].stamp.fingerprint();
        for p in &mut panels {
            p.capture_brush(&captured).unwrap();
        }
        assert_ne!(panels[1].stamp.fingerprint(), former_stamp);
        assert_eq!(pair(&mut panels, vec![]), ([2, 2 * tooth::CELLS], [2, 2 * tooth::CELLS]));
        let old_stamp = panels[1].stamp.clone();
        let old_owners = response_pointers(panels[1].ready.as_ref().unwrap());
        captured.set_color(0.7, 0.1, 0.3);
        captured.set_brush_pressure(0.23);
        assert!(captured.rename_brush_by_id(captured.current_brush().id, "Native fixture receipt changed".into()));
        for p in &mut panels {
            p.capture_brush(&captured).unwrap();
            assert_eq!(p.stamp.mask(), old_stamp.mask());
            assert_eq!(p.stamp.fingerprint(), old_stamp.fingerprint());
            assert_ne!(p.stamp.paint_rgb(), old_stamp.paint_rgb());
            assert_ne!(p.stamp.receipt().unwrap().name, old_stamp.receipt().unwrap().name);
            assert_ne!(p.stamp.receipt().unwrap().pressure_slider, old_stamp.receipt().unwrap().pressure_slider);
        }
        assert_eq!(pair(&mut panels, vec![]), ([2, 2 * tooth::CELLS], [0, 0]));
        assert_eq!(texture_ids(panels[1].ready.as_ref().unwrap()), ids);
        assert_eq!(response_pointers(panels[1].ready.as_ref().unwrap()), old_owners);
        let after = session.info();
        assert_eq!(
            (after.revision, after.can_undo, after.can_redo, after.opacity),
            (before.revision, before.can_undo, before.can_redo, before.opacity)
        );
        assert_eq!(session.current_brush(), brush);
        assert_eq!(session.layers(), layers);
        assert_eq!(session.color(), color);
        assert_eq!(session.background(), background);
        eprintln!(
            "NATIVE PAPER TOOTH 120 A-ONLY CHANGES EXACT PAIRED PLANES, TOTALS, TEXTURE DELTAS AND RESPONSE OWNERS EXECUTED"
        );
    }

    #[test]
    fn native_paper_tooth_plate_upload_owners_keep_exact_retained_images_and_latest_surface_rgb() {
        let session = CanvasSession::new(64, 64);
        let before = session.info();
        let layers = session.layers();
        let color = session.color();
        let brush = session.current_brush();
        let background = session.background();
        let contexts = [Context::default(), Context::default()];
        for ctx in &contexts {
            crate::look::install_fonts_now(ctx);
            ctx.options_mut(|o| o.max_passes = std::num::NonZeroUsize::new(1).unwrap());
        }
        let mut panels = [PaperToothStudio::default(), PaperToothStudio::default()];
        let time = std::cell::Cell::new(0.);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1200., 1900.));
        let retained = std::cell::RefCell::new(PlateEvidence::default());
        let pair = |panels: &mut [PaperToothStudio; 2], events: Vec<Event>| {
            time.set(time.get() + 1. / 60.);
            let output: [(ObservedFrame, [usize; 2], usize); 2] = std::array::from_fn(|i| {
                reset_response_work();
                reset_plate_builds();
                let out = ObservedFrame::take(contexts[i].run_ui(
                    RawInput {
                        screen_rect: Some(screen),
                        time: Some(time.get()),
                        events: events.clone(),
                        ..Default::default()
                    },
                    |ui| {
                        if i == 0 {
                            panels[i].show_with_refresh(ui, &session, former_texture_refresh);
                        } else {
                            panels[i].show(ui, &session);
                        }
                    },
                ));
                if time.get() == 1. / 60. {
                    out.initial_atlas();
                }
                (out, response_work(), plate_builds())
            });
            let [(mut old, old_response, old_builds), (mut now, new_response, new_builds)] = output;
            assert_eq!(old.shapes, now.shapes);
            assert_eq!(old_response, new_response);
            let [a, b] = panels.each_ref().map(|p| p.ready.as_ref().unwrap());
            assert!(a.key == b.key);
            assert_eq!((a.plate, &a.a, &a.b), (b.plate, &b.a, &b.b));
            assert_eq!(texture_ids(a), texture_ids(b));
            let uploads = retained.borrow_mut().observe([&mut old, &mut now], b);
            assert_eq!(old.textures_delta, now.textures_delta);
            assert_eq!([old_builds, new_builds], uploads.map(|s| s.into_iter().filter(|v| *v).count()));
            (new_response, uploads)
        };
        let click = |panels: &mut [PaperToothStudio; 2], at: Pos2| {
            pair(panels, vec![Event::PointerMoved(at)]);
            pair(panels, pointer(at, true));
            pair(panels, pointer(at, false))
        };
        let both = [[true, true]; 2];
        let none = [[false, false]; 2];
        let color_only_gray = [[true, true], [false, false]];
        assert_eq!(pair(&mut panels, vec![]), ([2, 2 * tooth::CELLS], both));
        assert_eq!(pair(&mut panels, vec![]), ([0, 0], none));
        let ids = texture_ids(panels[1].ready.as_ref().unwrap());
        let initial = response_pointers(panels[1].ready.as_ref().unwrap());
        // 40/80 -> 80/80 -> 80/40: equal effective pressure still
        // represents two independently owned numerical responses.
        for p in &mut panels {
            p.settings.pressure = 80;
        }
        assert_eq!(pair(&mut panels, vec![]), ([1, tooth::CELLS], [[true, true], [true, false]]));
        let r = panels[1].ready.as_ref().unwrap();
        assert_eq!(r.a, r.b);
        assert_eq!(response_pointers(r)[1], initial[1]);
        let left = response_pointers(r)[0];
        for p in &mut panels {
            p.pressure_b = 40;
        }
        assert_eq!(pair(&mut panels, vec![]), ([1, tooth::CELLS], [[true, true], [false, true]]));
        assert_eq!(response_pointers(panels[1].ready.as_ref().unwrap())[0], left);

        // Actual native plate and backing controls, then record an actual
        // same-mask stamp with a changed RGB source on that grayscale plate.
        let at = panels[1].hits.absorbed.unwrap().center();
        assert_eq!(click(&mut panels, at), ([0, 0], both));
        assert_eq!(panels[1].plate, Plate::Absorbed);
        let old_images = retained.borrow().latest[1].clone();
        let owners = response_pointers(panels[1].ready.as_ref().unwrap());
        let at = panels[1].hits.warm_backing.unwrap().center();
        assert_eq!(click(&mut panels, at), ([0, 0], color_only_gray));
        assert_eq!(panels[1].ready.as_ref().unwrap().key.ground, 0xf4ecd8);
        assert_eq!(response_pointers(panels[1].ready.as_ref().unwrap()), owners);
        for (i, old_image) in old_images.iter().enumerate() {
            assert!(std::sync::Arc::ptr_eq(
                retained.borrow().latest[1][i].as_ref().unwrap(),
                old_image.as_ref().unwrap()
            ));
        }
        pair(&mut panels, vec![Event::PointerGone]);
        let captured = CanvasSession::new(64, 64);
        captured.set_color(0.2, 0.4, 0.6);
        let old_stamp = panels[1].stamp.fingerprint();
        for p in &mut panels {
            p.capture_brush(&captured).unwrap();
        }
        assert_ne!(panels[1].stamp.fingerprint(), old_stamp);
        assert_eq!(pair(&mut panels, vec![]), ([2, 2 * tooth::CELLS], both));
        let owners = response_pointers(panels[1].ready.as_ref().unwrap());
        let stamp = panels[1].stamp.clone();
        captured.set_color(0.8, 0.15, 0.25);
        for p in &mut panels {
            p.capture_brush(&captured).unwrap();
            assert_eq!(p.stamp.mask(), stamp.mask());
            assert_eq!(p.stamp.fingerprint(), stamp.fingerprint());
            assert_ne!(p.stamp.paint_rgb(), stamp.paint_rgb());
        }
        assert_eq!(pair(&mut panels, vec![]), ([0, 0], color_only_gray));
        assert_eq!(response_pointers(panels[1].ready.as_ref().unwrap()), owners);
        // Same receipt-only change does not even generate an old image.
        assert!(captured.rename_brush_by_id(captured.current_brush().id, "plate source name only".into()));
        for p in &mut panels {
            p.capture_brush(&captured).unwrap();
        }
        assert_eq!(pair(&mut panels, vec![]), ([0, 0], none));
        for (plate, ground) in [(Plate::Contact, 0x182136), (Plate::Delivery, 0xcabc23), (Plate::Absorbed, 0x182136)] {
            for p in &mut panels {
                p.plate = plate;
            }
            assert_eq!(pair(&mut panels, vec![]), ([0, 0], both));
            for p in &mut panels {
                p.ground = ground;
            }
            assert_eq!(pair(&mut panels, vec![]), ([0, 0], color_only_gray));
            assert_eq!(response_pointers(panels[1].ready.as_ref().unwrap()), owners);
        }
        // Returning to Surface must use the latest paint and backing from
        // the READY key despite the intentionally skipped grayscale uploads.
        let at = panels[1].hits.surface_plate.unwrap().center();
        assert_eq!(click(&mut panels, at), ([0, 0], both));
        let r = panels[1].ready.as_ref().unwrap();
        assert_eq!(r.plate, Plate::Surface);
        assert_eq!(r.key.ground, 0x182136);
        assert_eq!(r.key.paint, panels[1].stamp.paint_rgb());
        for (i, response) in [&r.a, &r.b].into_iter().enumerate() {
            let expected = ColorImage::from_rgba_unmultiplied(
                [tooth::SIDE, tooth::SIDE],
                &tooth::swatch_rgba(&response.surface, r.key.paint, r.key.ground).unwrap(),
            );
            assert_eq!(retained.borrow().latest[1][i].as_deref(), Some(&expected));
        }
        assert_eq!(response_pointers(r), owners);
        assert_eq!(texture_ids(r), ids);
        let after = session.info();
        assert_eq!(
            (after.revision, after.can_undo, after.can_redo, after.opacity),
            (before.revision, before.can_undo, before.can_redo, before.opacity)
        );
        assert_eq!(session.layers(), layers);
        assert_eq!(session.color(), color);
        assert_eq!(session.current_brush(), brush);
        assert_eq!(session.background(), background);
        eprintln!(
            "NATIVE PAPER TOOTH EXACT INDEPENDENT TEXTURE UPLOAD OWNERS, GRAYSCALE RGB EXCLUSION AND LATEST SURFACE EXECUTED"
        );
    }

    #[test]
    fn native_paper_tooth_second_changed_plate_refusal_preserves_installed_pair_before_retry() {
        let ctx = Context::default();
        let mut p = PaperToothStudio::default();
        p.refresh(&ctx).unwrap();
        ctx.run_ui(RawInput::default(), |_| {}).textures_delta.clear();
        // Inject an invalid private payload solely to exercise the genuine
        // second fallible Surface image conversion after a successful first
        // candidate. Actual admitted core responses always have CELLS bytes.
        let r = p.ready.as_mut().unwrap();
        let ids = texture_ids(r);
        let key = r.key;
        let a = r.a.clone();
        let last = r.b.surface.pop().unwrap();
        let broken = r.b.clone();
        let pointers = response_pointers(r);
        p.ground = 0x182136;
        reset_plate_builds();
        reset_response_work();
        assert!(matches!(p.refresh(&ctx), Err(Error::Dimensions)));
        assert_eq!(plate_builds(), 2);
        assert_eq!(response_work(), [0, 0]);
        let r = p.ready.as_ref().unwrap();
        assert!(r.key == key);
        assert_eq!(r.plate, Plate::Surface);
        assert_eq!(texture_ids(r), ids);
        assert_eq!(response_pointers(r), pointers);
        assert_eq!((&r.a, &r.b), (&a, &broken));
        let mut out = ctx.run_ui(RawInput::default(), |_| {});
        assert!(ids.into_iter().all(|id| !out.textures_delta.set.contains_key(&id)));
        out.textures_delta.clear();
        p.ready.as_mut().unwrap().b.surface.push(last);
        reset_plate_builds();
        p.refresh(&ctx).unwrap();
        assert_eq!(plate_builds(), 2);
        assert_eq!(response_work(), [0, 0]);
        let r = p.ready.as_ref().unwrap();
        assert_eq!(r.key.ground, 0x182136);
        assert_eq!(texture_ids(r), ids);
        let mut out = ctx.run_ui(RawInput::default(), |_| {});
        for (i, id) in ids.into_iter().enumerate() {
            let delta = &out.textures_delta.set[&id];
            assert_eq!(delta.len(), 1);
            let egui::ImageData::Color(image) = &delta[0].image;
            assert_eq!(
                image.as_ref(),
                &plate_image(Plate::Surface, [&r.a, &r.b][i], r.key.paint, r.key.ground).unwrap()
            );
        }

        out.textures_delta.clear();

        // A grayscale RGB-only change keeps its prior admitted texture,
        // including legacy acceptance of out-of-range RGB on grayscale.
        p.plate = Plate::Contact;
        p.refresh(&ctx).unwrap();
        ctx.run_ui(RawInput::default(), |_| {}).textures_delta.clear();
        p.ground = 0x1000000;
        reset_plate_builds();
        p.refresh(&ctx).unwrap();
        assert_eq!(plate_builds(), 0);
        assert_eq!(p.ready.as_ref().unwrap().key.ground, 0x1000000);
        p.plate = Plate::Surface;
        assert!(matches!(p.refresh(&ctx), Err(Error::Controls)));
        let r = p.ready.as_ref().unwrap();
        assert_eq!(r.plate, Plate::Contact);
        assert_eq!(r.key.ground, 0x1000000);
        assert_eq!(texture_ids(r), ids);
        let mut out = ctx.run_ui(RawInput::default(), |_| {});
        assert!(ids.into_iter().all(|id| !out.textures_delta.set.contains_key(&id)));
        out.textures_delta.clear();
    }

    #[test]
    fn native_paper_tooth_independent_response_or_plate_refusal_cannot_publish_half_pair() {
        let ctx = Context::default();
        let mut p = PaperToothStudio::default();
        p.refresh(&ctx).unwrap();
        ctx.run_ui(RawInput::default(), |_| {}).textures_delta.clear();
        let r = p.ready.as_ref().unwrap();
        let key = r.key;
        let ids = texture_ids(r);
        let pointers = response_pointers(r);
        let [old_a, old_b] = [r.a.clone(), r.b.clone()];
        let check = |p: &PaperToothStudio, key: Key, plate: Plate, pointers, a: &Response, b: &Response| {
            let r = p.ready.as_ref().unwrap();
            assert!(r.key == key);
            assert_eq!(r.plate, plate);
            assert_eq!(texture_ids(r), ids);
            assert_eq!(response_pointers(r), pointers);
            assert_eq!((&r.a, &r.b), (a, b));
            let mut out = ctx.run_ui(RawInput::default(), |_| {});
            assert!(ids.into_iter().all(|id| !out.textures_delta.set.contains_key(&id)));
            out.textures_delta.clear();
        };

        // A candidate may complete before B is refused. Neither the
        // installed numerical owner nor either plate may be changed.
        p.settings.pressure = 77;
        p.pressure_b = 101;
        reset_response_work();
        assert!(matches!(p.refresh(&ctx), Err(Error::Controls)));
        assert_eq!(response_work(), [2, tooth::CELLS]);
        check(&p, key, Plate::Surface, pointers, &old_a, &old_b);
        p.settings.pressure = key.settings.pressure;
        p.pressure_b = key.pressure_b;
        p.settings.axis_degrees = 180;
        reset_response_work();
        assert!(matches!(p.refresh(&ctx), Err(Error::Controls)));
        assert_eq!(response_work(), [1, 0]);
        check(&p, key, Plate::Surface, pointers, &old_a, &old_b);
        p.settings.axis_degrees = key.settings.axis_degrees;
        p.ground = 0x1000000;
        reset_response_work();
        assert!(matches!(p.refresh(&ctx), Err(Error::Controls)));
        assert_eq!(response_work(), [0, 0]);
        check(&p, key, Plate::Surface, pointers, &old_a, &old_b);

        // Non-surface plates intentionally ignore RGB validity, just as
        // the original did. An attempted Surface switch must not advance
        // either texture or the installed plate key, and can be retried.
        p.plate = Plate::Contact;
        p.refresh(&ctx).unwrap();
        ctx.run_ui(RawInput::default(), |_| {}).textures_delta.clear();
        let contact_key = p.ready.as_ref().unwrap().key;
        p.plate = Plate::Surface;
        reset_response_work();
        assert!(matches!(p.refresh(&ctx), Err(Error::Controls)));
        assert_eq!(response_work(), [0, 0]);
        check(&p, contact_key, Plate::Contact, pointers, &old_a, &old_b);
        p.ground = 0xffffff;
        p.refresh(&ctx).unwrap();
        let r = p.ready.as_ref().unwrap();
        assert_eq!(r.plate, Plate::Surface);
        assert_eq!(texture_ids(r), ids);
        assert_eq!(response_pointers(r), pointers);
        assert_eq!((&r.a, &r.b), (&old_a, &old_b));
        assert_eq!(response_work(), [0, 0]);
        let mut out = ctx.run_ui(RawInput::default(), |_| {});
        assert!(ids.into_iter().all(|id| out.textures_delta.set.contains_key(&id)));
        out.textures_delta.clear();
    }

    #[test]
    fn native_paper_map_capture_import_reset_release_frames_show_one_admitted_source_and_current_notice() {
        use egui::{FullOutput, ImageData, Shape, TextureId};
        use menrva_core::{Plugins, paper_tooth::surface_partition as geometry};
        const PAPER: &str = "io.github.artcraftandroid.infinite-plugins";
        struct FixtureDir(std::path::PathBuf);
        impl Drop for FixtureDir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let path = std::env::temp_dir().join(format!(
            "menrva-paper-map-live-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir(&path).unwrap();
        let dir = FixtureDir(path);
        let plugins = Plugins::with_bundled(dir.0.join("plugins").to_string_lossy().into_owned());
        assert!(plugins.set_switch(format!("{PAPER}.paper"), true));
        let session = CanvasSession::new(64, 48);
        session.use_plugins(std::sync::Arc::clone(&plugins));
        assert!(matches!(session.capture_tooth_paper(), Err(Error::NoPaper)));
        assert!(plugins.set_on(PAPER.to_owned(), true));
        assert!(plugins.set_slider(format!("{PAPER}.kind"), 7.).is_some());
        assert_eq!(plugins.set_texture(format!("{PAPER}.texture"), 19), Some(19));
        assert!(plugins.set_slider(format!("{PAPER}.tooth"), 0.5).is_some());
        session.use_plugins(std::sync::Arc::clone(&plugins));
        let shot = session.capture_tooth_paper().unwrap();
        assert!(matches!(shot.height.origin(), Origin::NativeHeight { source_side: 256, picture_derived: false, .. }));
        let solid = |value: u8| {
            let mut bytes = vec![];
            {
                let mut enc = png::Encoder::new(&mut bytes, tooth::SIDE as u32, tooth::SIDE as u32);
                enc.set_color(png::ColorType::Grayscale);
                enc.set_depth(png::BitDepth::Eight);
                let mut writer = enc.write_header().unwrap();
                writer.write_image_data(&vec![value; tooth::CELLS]).unwrap();
                writer.finish().unwrap();
            }
            bytes
        };
        let good = dir.0.join("height.png");
        let bad = dir.0.join("bad.png");
        let bytes = solid(61);
        std::fs::write(&good, &bytes).unwrap();
        std::fs::write(&bad, b"not a scalar PNG").unwrap();
        let imported = Map::declared_png(Field::Height, &bytes).unwrap();

        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        ctx.enable_accesskit();
        // Certainly exercise the first release pass. Incidental egui
        // discard/reflow passes cannot conceal the former late mutation.
        ctx.options_mut(|o| o.max_passes = std::num::NonZeroUsize::new(1).unwrap());
        let mut panel = PaperToothStudio::default();
        let origin = panel.maps.clone();
        assert_ne!(origin.get(Field::Height).fingerprint(), shot.height.fingerprint());
        assert_ne!(shot.height.fingerprint(), imported.fingerprint());
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1200., 2200.));
        let time = std::cell::Cell::new(0.);
        let frame = |p: &mut PaperToothStudio, events: Vec<Event>, pick: Option<&std::path::Path>| {
            time.set(time.get() + 1. / 60.);
            let calls = std::cell::Cell::new(0);
            let out = ctx.run_ui(
                RawInput { screen_rect: Some(screen), events, time: Some(time.get()), ..Default::default() },
                |ui| {
                    p.show_with_sources(ui, &session, PaperToothStudio::refresh, || {
                        calls.set(calls.get() + 1);
                        pick.map(std::path::Path::to_path_buf)
                    })
                },
            );
            (out, calls.get())
        };
        let click = |p: &mut PaperToothStudio, at: Pos2, pick: Option<&std::path::Path>, expects_picker: bool| {
            let (mut moved, n) = frame(p, vec![Event::PointerMoved(at)], pick);
            assert_eq!(n, 0);
            moved.textures_delta.clear();
            let (mut pressed, n) = frame(p, pointer(at, true), pick);
            assert_eq!(n, 0);
            pressed.textures_delta.clear();
            let (released, n) = frame(p, pointer(at, false), pick);
            assert_eq!(n, usize::from(expects_picker));
            // Do not wait another frame: the release itself must be truthful.
            released
        };
        fn draws(shape: &Shape, id: TextureId) -> bool {
            match shape {
                Shape::Mesh(mesh) => mesh.texture_id == id,
                Shape::Rect(rect) => rect.fill_texture_id() == id,
                Shape::Vec(children) => children.iter().any(|s| draws(s, id)),
                _ => false,
            }
        }
        fn text(shape: &Shape, label: &str) -> bool {
            match shape {
                Shape::Text(t) => t.galley.text().contains(label),
                Shape::Vec(children) => children.iter().any(|s| text(s, label)),
                _ => false,
            }
        }
        let shows = |out: &FullOutput, id| out.shapes.iter().any(|s| draws(&s.shape, id));
        let has_label = |out: &FullOutput, label: &str| out.shapes.iter().any(|s| text(&s.shape, label));
        let exact_upload = |out: &FullOutput, id, expected: &ColorImage| {
            let delta = &out.textures_delta.set[&id];
            assert_eq!(delta.len(), 1);
            assert!(delta[0].is_whole());
            assert_eq!(delta[0].options, TextureOptions::NEAREST);
            let ImageData::Color(image) = &delta[0].image;
            assert_eq!(image.as_ref(), expected);
        };
        let map_ids = |p: &PaperToothStudio| p.textures.each_ref().map(|t| t.as_ref().unwrap().texture.id());
        let pair_ids = |p: &PaperToothStudio| {
            let r = p.ready.as_ref().unwrap();
            [r.left.id(), r.right.id()]
        };
        let check = |p: &PaperToothStudio, out: &FullOutput| {
            let access = out.platform_output.accesskit_update.as_ref().unwrap();
            for field in Field::ALL {
                let map = p.maps.get(field);
                let i = field_index(field);
                let slot = p.textures[i].as_ref().unwrap();
                assert_eq!(slot.key, map.fingerprint());
                assert_eq!(slot.scalar_hex, map.fingerprint().hex());
                let label = format!("SHA-256 {}…", &slot.scalar_hex[..12]);
                let receipt = origin_receipt(map, &slot.scalar_hex);
                let id = p.hits.map_hash[i].unwrap().accesskit_id();
                let (_, node) = access.nodes.iter().find(|(node, _)| *node == id).unwrap();
                assert_eq!(node.value(), Some(label.as_str()));
                assert_eq!(node.description(), Some(receipt.as_str()));
                assert!(has_label(out, &label));
                assert!(has_label(out, &origin_label(map)));
                assert!(shows(out, slot.texture.id()));
                if out.textures_delta.set.contains_key(&slot.texture.id()) {
                    exact_upload(out, slot.texture.id(), &gray_image(map.pixels()));
                }
            }
            let ready = p.ready.as_ref().unwrap();
            assert_eq!(ready.key.maps, Field::ALL.map(|f| p.maps.get(f).fingerprint()));
            assert_eq!(ready.a, tooth::response(&p.maps, &p.stamp, p.settings).unwrap());
            assert_eq!(
                ready.b,
                tooth::response(&p.maps, &p.stamp, Settings { pressure: p.pressure_b, ..p.settings }).unwrap()
            );
            for (texture, response) in [(&ready.left, &ready.a), (&ready.right, &ready.b)] {
                assert!(shows(out, texture.id()));
                if out.textures_delta.set.contains_key(&texture.id()) {
                    exact_upload(
                        out,
                        texture.id(),
                        &plate_image(p.plate, response, ready.key.paint, ready.key.ground).unwrap(),
                    );
                }
            }
            let height = p.maps.get(Field::Height);
            let (curve, comparison, ids, cut) = p.partition.fixture_owner().unwrap();
            assert_eq!(curve.source, height.fingerprint());
            assert_eq!(curve, &geometry::curve(height).unwrap());
            assert_eq!(comparison, &geometry::compare(height, cut).unwrap());
            assert!(has_label(
                out,
                &format!("{} · SHA-256 {}…", tr("Study height source"), short_hash(height.fingerprint()))
            ));
            for (id, mask) in ids.into_iter().zip([&comparison.actual.mask, &comparison.rank_bands.mask]) {
                assert!(shows(out, id));
                if out.textures_delta.set.contains_key(&id) {
                    exact_upload(out, id, &gray_image(mask));
                }
            }
            if let Some(native) = &p.native {
                assert!(has_label(
                    out,
                    &format!(
                        "{} · {}² → {}² · {}…",
                        tr("Native artistic source"),
                        native.source_side,
                        tooth::SIDE,
                        short_hash(native.original_tile)
                    )
                ));
            } else {
                assert!(!has_label(out, tr("Native artistic source")));
            }
            if let Some(notice) = &p.notice {
                assert!(has_label(out, notice));
            }
        };
        let all_ids = |p: &PaperToothStudio| {
            let [a, b, c] = map_ids(p);
            let [d, e] = pair_ids(p);
            let [f, g] = p.partition.fixture_owner().unwrap().2;
            [a, b, c, d, e, f, g]
        };
        let snapshot = || {
            let i = session.info();
            (
                (i.revision, i.opacity, i.can_undo, i.can_redo),
                session.current_brush(),
                session.layers(),
                session.color(),
                session.background(),
                session.profile(),
                session.edits(),
            )
        };
        let initial_canvas = snapshot();
        frame(&mut panel, vec![], None).0.textures_delta.clear();
        frame(&mut panel, vec![], None).0.textures_delta.clear();
        let at = panel.partition.fixture_toggle().unwrap().center();
        let mut enabled = click(&mut panel, at, None, false);
        check(&panel, &enabled);
        enabled.textures_delta.clear();
        let initial_ids = all_ids(&panel);

        // Successful actual native stock-paper capture release. The old
        // traversal displayed stale synthetic map texture/receipt until the
        // next frame while these response and partition results were new.
        let at = panel.hits.paper.unwrap().center();
        let mut captured = click(&mut panel, at, None, false);
        assert_eq!(panel.maps.get(Field::Height), &shot.height);
        assert_eq!(panel.native.as_ref(), Some(&shot.receipt));
        assert_eq!(panel.maps.get(Field::Absorption), origin.get(Field::Absorption));
        assert_eq!(panel.maps.get(Field::Fiber), origin.get(Field::Fiber));
        assert_eq!(all_ids(&panel), initial_ids);
        check(&panel, &captured);
        assert!(captured.textures_delta.set.contains_key(&initial_ids[0]));
        assert!(captured.textures_delta.set.contains_key(&initial_ids[3]));
        assert!(captured.textures_delta.set.contains_key(&initial_ids[5]));
        assert!(!captured.textures_delta.set.contains_key(&initial_ids[1]));
        assert!(!captured.textures_delta.set.contains_key(&initial_ids[2]));
        assert_eq!(snapshot(), initial_canvas);
        captured.textures_delta.clear();

        // Losing the live source later does not revoke a previously
        // admitted read-only snapshot. The current failed capture notice
        // appears on the release that refused, not on a subsequent pass.
        assert!(plugins.set_on(PAPER.to_owned(), false));
        session.use_plugins(std::sync::Arc::clone(&plugins));
        assert!(matches!(session.capture_tooth_paper(), Err(Error::NoPaper)));
        let disabled_canvas = snapshot();
        let prior = panel.maps.clone();
        let at = panel.hits.paper.unwrap().center();
        let mut refused = click(&mut panel, at, None, false);
        assert_eq!(panel.maps, prior);
        assert_eq!(panel.native.as_ref(), Some(&shot.receipt));
        assert_eq!(panel.notice.as_deref(), Some(Error::NoPaper.to_string().as_str()));
        assert!(!has_label(&refused, tr("Native artistic height captured; absorption and fibers unchanged.")));
        check(&panel, &refused);
        assert_eq!(all_ids(&panel), initial_ids);
        assert!(initial_ids.into_iter().all(|id| !refused.textures_delta.set.contains_key(&id)));
        assert_eq!(snapshot(), disabled_canvas);
        refused.textures_delta.clear();

        // The exact selected path is the only injected part of this native
        // Import button test. Actual bounded import/receipt and publication
        // run on the release, including cancellation and malformed refusal.
        let at = panel.hits.import.unwrap().center();
        let mut admitted = click(&mut panel, at, Some(&good), true);
        assert_eq!(panel.maps.get(Field::Height), &imported);
        assert!(panel.native.is_none());
        assert_eq!(panel.maps.get(Field::Absorption), origin.get(Field::Absorption));
        assert_eq!(panel.maps.get(Field::Fiber), origin.get(Field::Fiber));
        check(&panel, &admitted);
        assert_eq!(all_ids(&panel), initial_ids);
        assert!(admitted.textures_delta.set.contains_key(&initial_ids[0]));
        assert!(admitted.textures_delta.set.contains_key(&initial_ids[3]));
        assert!(admitted.textures_delta.set.contains_key(&initial_ids[5]));
        assert!(!has_label(&admitted, &Error::NoPaper.to_string()));
        admitted.textures_delta.clear();
        let exact = panel.maps.clone();
        let at = panel.hits.import.unwrap().center();
        let mut rejected = click(&mut panel, at, Some(&bad), true);
        assert_eq!(panel.maps, exact);
        assert!(panel.native.is_none());
        assert_eq!(panel.notice.as_deref(), Some(Error::Encoding.to_string().as_str()));
        check(&panel, &rejected);
        assert_eq!(all_ids(&panel), initial_ids);
        assert!(initial_ids.into_iter().all(|id| !rejected.textures_delta.set.contains_key(&id)));
        rejected.textures_delta.clear();

        let at = panel.hits.import.unwrap().center();
        let mut cancelled = click(&mut panel, at, None, true);
        assert_eq!(panel.maps, exact);
        check(&panel, &cancelled);
        assert_eq!(all_ids(&panel), initial_ids);
        assert!(initial_ids.into_iter().all(|id| !cancelled.textures_delta.set.contains_key(&id)));
        cancelled.textures_delta.clear();

        let at = panel.hits.reset.unwrap().center();
        let mut reset = click(&mut panel, at, None, false);
        assert_eq!(panel.maps, origin);
        assert!(panel.native.is_none());
        check(&panel, &reset);
        assert_eq!(all_ids(&panel), initial_ids);
        assert!(reset.textures_delta.set.contains_key(&initial_ids[0]));
        assert!(reset.textures_delta.set.contains_key(&initial_ids[3]));
        assert!(reset.textures_delta.set.contains_key(&initial_ids[5]));
        assert!(!has_label(&reset, &Error::Encoding.to_string()));
        reset.textures_delta.clear();
        let at = panel.hits.uniform.unwrap().center();
        let mut preset = click(&mut panel, at, None, false);
        assert_eq!(panel.maps, Maps::synthetic(Preset::Uniform));
        check(&panel, &preset);
        assert_eq!(all_ids(&panel), initial_ids);
        assert_eq!(snapshot(), disabled_canvas);
        preset.textures_delta.clear();
        // The final notice writer is also a real native control; its new
        // status must replace the earlier map notice on the same release.
        let at = panel.hits.brush.unwrap().center();
        let mut stamp = click(&mut panel, at, None, false);
        assert!(panel.stamp.receipt().is_some());
        assert_eq!(panel.notice.as_deref(), Some(tr("Actual current Paint stamp and settings captured read-only.")));
        assert!(!has_label(&stamp, tr("All three fields set to independent synthetic examples.")));
        check(&panel, &stamp);
        assert_eq!(all_ids(&panel), initial_ids);
        assert_eq!(snapshot(), disabled_canvas);
        stamp.textures_delta.clear();
        eprintln!(
            "NATIVE PAPER MAP ACTUAL CAPTURE/REFUSAL/IMPORT/CANCEL/RESET RELEASES KEEP CARDS, SOURCES, ACCESSIBILITY, BOTH RESPONSES AND PARTITION COHERENT"
        );
    }

    #[test]
    fn native_paper_fiber_directions_follow_exact_scalar_owner_and_current_width() {
        use egui::{FullOutput, Shape};
        // Exact previous evaluation order: compute each axial direction
        // during each native card render, then form the same local stroke.
        fn former_fibers(ui: &Ui, r: Rect, width: f32, map: &Map, _: &mut Option<FiberDirections>) {
            for y in (8..tooth::SIDE).step_by(16) {
                for x in (8..tooth::SIDE).step_by(16) {
                    let Some(&v) = map.pixels().get(y * tooth::SIDE + x) else {
                        continue;
                    };
                    paint_fiber(ui, r, width, x, y, fiber_unit(v));
                }
            }
        }
        fn line_bits(shape: &Shape, lines: &mut Vec<([u32; 4], u32, Color32)>) {
            match shape {
                Shape::LineSegment { points, stroke }
                    if *stroke == Stroke::new(2., Color32::BLACK) || *stroke == Stroke::new(1., Color32::WHITE) =>
                {
                    lines.push((
                        [points[0].x.to_bits(), points[0].y.to_bits(), points[1].x.to_bits(), points[1].y.to_bits()],
                        stroke.width.to_bits(),
                        stroke.color,
                    ));
                }
                Shape::Vec(children) => children.iter().for_each(|s| line_bits(s, lines)),
                _ => {}
            }
        }
        fn lines(out: &FullOutput) -> Vec<([u32; 4], u32, Color32)> {
            let mut result = Vec::new();
            for s in &out.shapes {
                line_bits(&s.shape, &mut result);
            }
            result
        }
        let contexts = [Context::default(), Context::default()];
        for ctx in &contexts {
            crate::look::install_fonts_now(ctx);
            ctx.enable_accesskit();
            ctx.options_mut(|o| o.max_passes = std::num::NonZeroUsize::new(1).unwrap());
        }
        let mut panels = [PaperToothStudio::default(), PaperToothStudio::default()];
        let time = std::cell::Cell::new(0.);
        let pair = |panels: &mut [PaperToothStudio; 2], width: f32| {
            time.set(time.get() + 1. / 60.);
            let output: [(ObservedFrame, usize); 2] = std::array::from_fn(|i| {
                FIBER_DIRECTION_BUILDS.with(|n| n.set(0));
                let out = ObservedFrame::take(contexts[i].run_ui(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 1800.))),
                        time: Some(time.get()),
                        ..Default::default()
                    },
                    |ui| {
                        if i == 0 {
                            panels[i].map_fields_with_fibers(
                                ui,
                                |map, texture| {
                                    (
                                        format!("SHA-256 {}…", &texture.scalar_hex[..12]),
                                        origin_receipt(map, &texture.scalar_hex),
                                    )
                                },
                                former_fibers,
                            );
                        } else {
                            panels[i].map_fields(ui);
                        }
                    },
                ));
                if time.get() == 1. / 60. {
                    out.initial_atlas();
                }
                (out, FIBER_DIRECTION_BUILDS.with(std::cell::Cell::get))
            });
            let [(old, a), (now, b)] = output;
            assert_eq!(old.shapes, now.shapes);
            assert_eq!(old.textures_delta, now.textures_delta);
            let old_lines = lines(&old);
            let now_lines = lines(&now);
            assert_eq!(old_lines, now_lines);
            assert_eq!(now_lines.len(), 128);
            let f = field_index(Field::Fiber);
            let map = panels[1].maps.get(Field::Fiber);
            let owner = panels[1].fiber_directions.as_ref().unwrap();
            assert_eq!(owner.source, map.fingerprint());
            for (i, unit) in owner.units.iter().enumerate() {
                // Independent direct former formula, not the cached
                // producer or a comparison of approximate coordinates.
                let x = 8 + 16 * (i % 8);
                let y = 8 + 16 * (i / 8);
                let axis = tooth::axis_degrees(map.pixels()[y * tooth::SIDE + x]).to_radians();
                assert_eq!(
                    [unit.x.to_bits(), unit.y.to_bits()],
                    [(axis.cos() as f32).to_bits(), (axis.sin() as f32).to_bits()]
                );
            }
            let slot = panels[1].textures[f].as_ref().unwrap();
            let receipt = origin_receipt(map, &slot.scalar_hex);
            let acc = [&old, &now].map(|out| out.platform_output.accesskit_update.as_ref().unwrap());
            let [old_id, new_id] = panels.each_ref().map(|p| p.hits.map_hash[f].unwrap().accesskit_id());
            let old_node = &acc[0].nodes.iter().find(|(node, _)| *node == old_id).unwrap().1;
            let new_node = &acc[1].nodes.iter().find(|(node, _)| *node == new_id).unwrap().1;
            assert_eq!(old_node, new_node);
            assert_eq!(new_node.description(), Some(receipt.as_str()));
            let uploaded = now.textures_delta.set.contains_key(&slot.texture.id());
            ([a, b], now_lines, slot.texture.id(), uploaded)
        };
        assert_eq!(FIBER_COUNT, 64);
        let (work, initial, id, uploaded) = pair(&mut panels, 1200.);
        assert_eq!(work, [64, 64]);
        assert!(uploaded);
        let (work, _, _, _) = pair(&mut panels, 1200.);
        assert_eq!(work, [64, 0]);
        let mut total = [0, 0];
        for _ in 0..120 {
            let (work, glyphs, owner, uploaded) = pair(&mut panels, 1200.);
            assert_eq!(work, [64, 0]);
            assert_eq!(glyphs, initial);
            assert_eq!(owner, id);
            assert!(!uploaded);
            total[0] += work[0];
            total[1] += work[1];
        }
        assert_eq!(total, [7680, 0]);
        // Real different card widths leave the exact source vectors
        // reusable while changing actual native stroke positions/scales.
        let mut previous = initial;
        for w in [380., 220., 1200.] {
            let (work, glyphs, owner, uploaded) = pair(&mut panels, w);
            assert_eq!(work, [64, 0]);
            assert_ne!(glyphs, previous);
            assert_eq!(owner, id);
            assert!(!uploaded);
            previous = glyphs;
        }

        let encode = |pixels: &[u8], alternative: bool| {
            let mut bytes = vec![];
            {
                let mut enc = png::Encoder::new(&mut bytes, tooth::SIDE as u32, tooth::SIDE as u32);
                enc.set_color(png::ColorType::Grayscale);
                enc.set_depth(png::BitDepth::Eight);
                enc.set_compression(if alternative {
                    png::Compression::Balanced
                } else {
                    png::Compression::NoCompression
                });
                if alternative {
                    enc.add_text_chunk("Comment".into(), "Exact same scalar field, separate source receipt".into())
                        .unwrap();
                }
                let mut writer = enc.write_header().unwrap();
                writer.write_image_data(pixels).unwrap();
                writer.finish().unwrap();
            }
            bytes
        };
        let f = Field::Fiber;
        let old_map = panels[1].maps.get(f).clone();
        let old_source = panels[1].fiber_directions.as_ref().unwrap().source;
        let units_before = panels[1].fiber_directions.as_ref().unwrap().units.map(|v| [v.x.to_bits(), v.y.to_bits()]);
        let a = encode(old_map.pixels(), false);
        let b = encode(old_map.pixels(), true);
        let a_map = Map::declared_png(f, &a).unwrap();
        let b_map = Map::declared_png(f, &b).unwrap();
        assert_ne!(a_map.origin(), b_map.origin());
        assert_eq!(a_map.fingerprint(), old_source);
        assert_eq!(b_map.fingerprint(), old_source);
        for map in [a_map, b_map] {
            for p in &mut panels {
                p.maps.replace(f, map.clone()).unwrap();
            }
            let (work, glyphs, owner, uploaded) = pair(&mut panels, 1200.);
            assert_eq!(work, [64, 0]);
            // Metadata can legitimately affect label layout; instead of
            // constraining absolute placement across different receipts,
            // prove exact vectors and same-source native former parity.
            assert_eq!(
                panels[1].fiber_directions.as_ref().unwrap().units.map(|v| [v.x.to_bits(), v.y.to_bits()]),
                units_before
            );
            previous = glyphs;
            assert_eq!(owner, id);
            assert!(!uploaded);
        }

        // One real changed sample invalidates the one admitted bounded
        // source owner, updating exactly the original glyph geometry.
        let mut modified = old_map.pixels().to_vec();
        modified[8 * tooth::SIDE + 8] = modified[8 * tooth::SIDE + 8].wrapping_add(65);
        let target = Map::declared_png(f, &encode(&modified, true)).unwrap();
        assert_ne!(target.fingerprint(), old_source);
        for p in &mut panels {
            p.maps.replace(f, target.clone()).unwrap();
        }
        let (work, new_lines, owner, uploaded) = pair(&mut panels, 1200.);
        assert_eq!(work, [64, 64]);
        assert_ne!(new_lines[..2], previous[..2]);
        let changed_units = panels[1].fiber_directions.as_ref().unwrap().units.map(|v| [v.x.to_bits(), v.y.to_bits()]);
        assert_ne!(changed_units[0], units_before[0]);
        assert_eq!(changed_units[1..], units_before[1..]);
        assert_eq!(owner, id);
        assert!(uploaded);
        let wrong = Map::declared_png(Field::Height, &encode(&modified, true)).unwrap();
        assert_eq!(wrong.fingerprint(), target.fingerprint());
        FIBER_DIRECTION_BUILDS.with(|n| n.set(0));
        assert!(fiber_vectors(&mut panels[1].fiber_directions, &wrong).is_none());
        assert_eq!(FIBER_DIRECTION_BUILDS.with(std::cell::Cell::get), 0);
        assert_eq!(panels[1].fiber_directions.as_ref().unwrap().source, target.fingerprint());
        assert!(panels[1].maps.replace(f, wrong).is_err());
        assert!(Map::declared_png(f, b"not a scalar PNG").is_err());
        let (work, glyphs, owner, uploaded) = pair(&mut panels, 1200.);
        assert_eq!(work, [64, 0]);
        assert_eq!(glyphs, new_lines);
        assert_eq!(owner, id);
        assert!(!uploaded);
        eprintln!(
            "NATIVE PAPER FIBER EXACT WARM SOURCE DIRECTIONS, CURRENT WIDTH, PROVENANCE AND CHANGED-ONLY GLYPHS EXECUTED"
        );
    }

    #[test]
    fn native_paper_map_scalar_hex_owner_preserves_current_source_tooltip_and_exact_warm_cards() {
        struct Frame {
            out: ObservedFrame,
            formats: usize,
            passes: usize,
        }
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1200., 1800.));
        let contexts = [Context::default(), Context::default()];
        for ctx in &contexts {
            crate::look::install_fonts_now(ctx);
            ctx.enable_accesskit();
            ctx.all_styles_mut(|s| {
                s.interaction.tooltip_delay = 0.;
                s.interaction.show_tooltips_only_when_still = false;
            });
        }
        let mut panels = [PaperToothStudio::default(), PaperToothStudio::default()];
        let time = std::cell::Cell::new(0.);
        let draw = |panel: &mut PaperToothStudio, former: bool, events: Vec<Event>| {
            if former {
                time.set(time.get() + 1. / 60.);
            }
            let ctx = &contexts[usize::from(!former)];
            let mut passes = 0;
            SCALAR_HEX_FORMATS.with(|work| work.set(0));
            let out = ObservedFrame::take(ctx.run_ui(
                RawInput { screen_rect: Some(screen), time: Some(time.get()), events, ..Default::default() },
                |ui| {
                    passes += 1;
                    if former {
                        panel.map_fields_with_text(ui, |map, _| {
                            // Literal former double full-format and short
                            // prefix construction. Provenance remains live.
                            let short: String = map_scalar_hex(map.fingerprint()).chars().take(12).collect();
                            let full = map_scalar_hex(map.fingerprint());
                            (format!("SHA-256 {short}…"), origin_receipt(map, &full))
                        });
                    } else {
                        panel.map_fields(ui);
                    }
                },
            ));
            if time.get() == 1. / 60. {
                out.initial_atlas();
            }
            Frame { out, formats: SCALAR_HEX_FORMATS.with(std::cell::Cell::get), passes }
        };
        let pair = |panels: &mut [PaperToothStudio; 2], events: Vec<Event>| {
            let old = draw(&mut panels[0], true, events.clone());
            let current = draw(&mut panels[1], false, events);
            assert_eq!(old.out.shapes, current.out.shapes);
            assert_eq!(old.out.textures_delta, current.out.textures_delta);
            let old_access = old.out.platform_output.accesskit_update.as_ref().unwrap();
            let current_access = current.out.platform_output.accesskit_update.as_ref().unwrap();
            assert_eq!(
                (&old_access.tree, old_access.tree_id, old_access.focus),
                (&current_access.tree, current_access.tree_id, current_access.focus)
            );
            assert_eq!(old_access.nodes.len(), current_access.nodes.len());
            for (id, node) in &old_access.nodes {
                assert_eq!(current_access.nodes.iter().find(|(other, _)| other == id).map(|(_, n)| n), Some(node));
            }
            for field in Field::ALL {
                let i = field_index(field);
                let a = panels[0].textures[i].as_ref().unwrap();
                let b = panels[1].textures[i].as_ref().unwrap();
                assert_eq!((a.texture.id(), a.key, &a.scalar_hex), (b.texture.id(), b.key, &b.scalar_hex));
            }
            (old, current)
        };
        let (_, cold) = pair(&mut panels, vec![]);
        assert_eq!(cold.formats, 3);
        let ids = |p: &PaperToothStudio| p.textures.each_ref().map(|v| v.as_ref().unwrap().texture.id());
        let initial_ids = ids(&panels[1]);
        let pointers = |p: &PaperToothStudio| p.textures.each_ref().map(|v| v.as_ref().unwrap().scalar_hex.as_ptr());
        let original_hex = pointers(&panels[1]);
        let mut former_formats = 0;
        let mut old_passes = 0;
        for _ in 0..120 {
            let (former, current) = pair(&mut panels, vec![]);
            assert_eq!(current.formats, 0);
            assert_eq!(ids(&panels[1]), initial_ids);
            assert_eq!(pointers(&panels[1]), original_hex);
            former_formats += former.formats;
            old_passes += former.passes;
        }
        assert!(old_passes >= 120);
        assert_eq!(former_formats, old_passes * 6);

        struct FixtureDir(std::path::PathBuf);
        impl Drop for FixtureDir {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let path = std::env::temp_dir().join(format!(
            "menrva-paper-scalar-{}-{}",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        std::fs::create_dir(&path).unwrap();
        let dir = FixtureDir(path);
        let encode = |value, alternate| {
            let mut bytes = vec![];
            {
                let mut enc = png::Encoder::new(&mut bytes, tooth::SIDE as u32, tooth::SIDE as u32);
                enc.set_color(png::ColorType::Grayscale);
                enc.set_depth(png::BitDepth::Eight);
                enc.set_compression(if alternate {
                    png::Compression::Balanced
                } else {
                    png::Compression::NoCompression
                });
                if alternate {
                    enc.add_text_chunk("Comment".into(), "Different exact PNG source; same raw numeric codes".into())
                        .unwrap();
                }
                let mut writer = enc.write_header().unwrap();
                writer.write_image_data(&vec![value; tooth::CELLS]).unwrap();
                writer.finish().unwrap();
            }
            bytes
        };
        let a = encode(61, false);
        let b = encode(61, true);
        let c = encode(62, true);
        assert_ne!(a.len(), b.len());
        assert_ne!(Fingerprint::of(&a), Fingerprint::of(&b));
        let [a_path, b_path, c_path, bad_path] = ["a.png", "b.png", "c.png", "bad.png"].map(|name| dir.0.join(name));
        for (path, bytes) in [
            (&a_path, a.as_slice()),
            (&b_path, b.as_slice()),
            (&c_path, c.as_slice()),
            (&bad_path, b"not a declared PNG".as_slice()),
        ] {
            std::fs::write(path, bytes).unwrap();
        }
        let field = Field::Absorption;
        let i = field_index(field);
        let check_receipt = |p: &PaperToothStudio, output: &ObservedFrame, bytes: &[u8], value: u8| {
            let map = p.maps.get(field);
            let slot = p.textures[i].as_ref().unwrap();
            assert!(map.pixels().iter().all(|&v| v == value));
            assert_eq!(slot.key, Fingerprint::of(&vec![value; tooth::CELLS]));
            assert_eq!(slot.scalar_hex, slot.key.hex());
            let source_sha = Fingerprint::of(bytes).hex();
            let receipt = format!(
                "{}: {} ({} {})\n{}: {}",
                tr("Original PNG SHA-256"),
                source_sha,
                bytes.len(),
                tr("bytes"),
                tr("Study scalar sample SHA-256"),
                slot.scalar_hex
            );
            assert_eq!(origin_receipt(map, &slot.scalar_hex), receipt);
            let id = p.hits.map_hash[i].unwrap().accesskit_id();
            let access = output.platform_output.accesskit_update.as_ref().unwrap();
            let (_, node) = access.nodes.iter().find(|(node, _)| *node == id).unwrap();
            assert_eq!(node.value(), Some(format!("SHA-256 {}…", &slot.scalar_hex[..12]).as_str()));
            assert_eq!(node.description(), Some(receipt.as_str()));
            receipt
        };
        fn text_in_shape(shape: &egui::Shape, expected: &str) -> bool {
            match shape {
                egui::Shape::Text(t) => t.galley.text() == expected,
                egui::Shape::Vec(s) => s.iter().any(|s| text_in_shape(s, expected)),
                _ => false,
            }
        }
        let hover = |panels: &mut [PaperToothStudio; 2], receipt: &str| {
            let id = panels[1].hits.map_hash[i].unwrap();
            let at = contexts[1].read_response(id).unwrap().rect.center();
            pair(panels, vec![Event::PointerMoved(at)]);
            let (_, hovered) = pair(panels, vec![]);
            assert!(hovered.out.shapes.iter().any(|s| text_in_shape(&s.shape, receipt)));
            hovered
        };
        for p in &mut panels {
            p.import(field, &a_path).unwrap();
        }
        let (_, first) = pair(&mut panels, vec![]);
        assert_eq!(first.formats, 1);
        assert_eq!(ids(&panels[1]), initial_ids);
        let map_texture = initial_ids[i];
        assert!(first.out.textures_delta.set.contains_key(&map_texture));
        let receipt_a = check_receipt(&panels[1], &first.out, &a, 61);
        hover(&mut panels, &receipt_a);
        let same_hex = pointers(&panels[1]);
        for p in &mut panels {
            p.import(field, &b_path).unwrap();
        }
        let (_, second) = pair(&mut panels, vec![Event::PointerGone]);
        assert_eq!(second.formats, 0);
        assert_eq!(ids(&panels[1]), initial_ids);
        assert_eq!(pointers(&panels[1]), same_hex);
        assert!(!second.out.textures_delta.set.contains_key(&map_texture));
        let receipt_b = check_receipt(&panels[1], &second.out, &b, 61);
        assert_ne!(receipt_a, receipt_b);
        let hovered = hover(&mut panels, &receipt_b);
        assert!(!hovered.out.shapes.iter().any(|s| text_in_shape(&s.shape, &receipt_a)));

        let admitted = panels[1].maps.clone();
        for p in &mut panels {
            assert!(matches!(p.import(field, &bad_path), Err(Error::Encoding)));
            assert_eq!(p.maps, admitted);
        }
        let (_, refused) = pair(&mut panels, vec![Event::PointerGone]);
        assert_eq!(refused.formats, 0);
        assert_eq!(ids(&panels[1]), initial_ids);
        assert_eq!(pointers(&panels[1]), same_hex);
        assert_eq!(check_receipt(&panels[1], &refused.out, &b, 61), receipt_b);

        // Actual complete panel retains its response and scalar texture
        // owners when only the originating PNG receipt is replaced.
        let session = CanvasSession::new(64, 64);
        let info = session.info();
        let brush = session.current_brush();
        let layers = session.layers();
        let color = session.color();
        let background = session.background();
        let mut new = PaperToothStudio::default();
        new.import(field, &a_path).unwrap();
        let ctx = Context::default();
        let full = |p: &mut PaperToothStudio| {
            let mut out =
                ctx.run_ui(RawInput { screen_rect: Some(screen), ..Default::default() }, |ui| p.show(ui, &session));
            out.textures_delta.clear();
        };
        full(&mut new);
        let ready = new.ready.as_ref().unwrap();
        let original = (ready.key, ready.left.id(), ready.right.id(), ready.a.totals, ready.b.totals);
        let texture_ids = ids(&new);
        new.import(field, &b_path).unwrap();
        full(&mut new);
        let ready = new.ready.as_ref().unwrap();
        assert!(ready.key == original.0);
        assert_eq!(
            (ready.left.id(), ready.right.id(), ready.a.totals, ready.b.totals),
            (original.1, original.2, original.3, original.4)
        );
        assert_eq!(ids(&new), texture_ids);
        assert_eq!(origin_receipt(new.maps.get(field), &new.textures[i].as_ref().unwrap().scalar_hex), receipt_b);
        let after = session.info();
        assert_eq!(
            (after.revision, after.opacity, after.can_undo, after.can_redo),
            (info.revision, info.opacity, info.can_undo, info.can_redo)
        );
        assert_eq!(session.current_brush(), brush);
        assert_eq!(session.layers(), layers);
        assert_eq!(session.color(), color);
        assert_eq!(session.background(), background);

        for p in &mut panels {
            p.import(field, &c_path).unwrap();
        }
        let (_, changed) = pair(&mut panels, vec![Event::PointerGone]);
        assert_eq!(changed.formats, 1);
        assert_eq!(ids(&panels[1]), initial_ids);
        let delta = &changed.out.textures_delta.set[&map_texture];
        assert_eq!(delta.len(), 1);
        assert!(delta[0].is_whole());
        assert_eq!(delta[0].options, TextureOptions::NEAREST);
        let egui::ImageData::Color(image) = &delta[0].image;
        assert_eq!(image.as_ref(), &gray_image(panels[1].maps.get(field).pixels()));
        assert_ne!(check_receipt(&panels[1], &changed.out, &c, 62), receipt_b);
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
