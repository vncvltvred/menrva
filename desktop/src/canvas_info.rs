//! Canvas information, as the Android app's (ui/CanvasInfoUi.kt), over the whole window: the
//! pages (about the artwork, its dimensions, layers, colour profile, video and statistics) on a
//! card at the left (a rail of icons on an upright window), the artwork's name to edit as the
//! title, Cancel and Done. About keeps the author's photo and signature in the artwork's folder.

mod normal_map;

use menrva_core::tr;

use crate::scroll::ScrollArea;
use std::path::Path;

use egui::{Align2, Color32, Id, Order, Pos2, Rect, Sense, Stroke, TextureHandle, Ui, UiBuilder, pos2, vec2};
use menrva_core::{
    ArtworkInfo, CanvasSession, cmyk_profiles, color_profiles, convert_color, is_cmyk_profile, read_signature,
    write_photo, write_signature,
};

use crate::icons::{self, Icon};
use crate::look::{Look, Themed, Weight, argb, pc, text};

fn profile_capability_rows(ui: &mut Ui, title: &str, p: &menrva_core::IccCapability) {
    ui.separator();
    ui.label(format!("{title}: {} ({:?}, {})", p.name, p.device, p.pcs));
    let header = match p.header_intent {
        Some(0) => "0 perceptual",
        Some(1) => "1 media-relative colorimetric",
        Some(2) => "2 saturation",
        Some(3) => "3 ICC-absolute colorimetric",
        _ => "unknown",
    };
    ui.label(format!("{}: {header} ({})", tr("Header intent"), tr("informational, not selected")));
    ui.label(format!("{}: {}; {}: {}", tr("Device to PCS"), p.to_pcs.label(), tr("PCS to device"), p.from_pcs.label()));
    ui.label(format!("A2B0/1/2: {} / {} / {}", p.a2b[0].label(), p.a2b[1].label(), p.a2b[2].label()));
    ui.label(format!("B2A0/1/2: {} / {} / {}", p.b2a[0].label(), p.b2a[1].label(), p.b2a[2].label()));
    ui.label(format!(
        "{} XYZ: {:.5}, {:.5}, {:.5}",
        tr("PCS white (D50, Y=1)"),
        p.pcs_white[0],
        p.pcs_white[1],
        p.pcs_white[2]
    ));
    if let Some(w) = p.media_white {
        ui.label(format!(
            "{} XYZ: {:.5}, {:.5}, {:.5}",
            tr("Declared media white tag (not measured here)"),
            w[0],
            w[1],
            w[2]
        ));
    } else {
        ui.label(tr("Media white tag unavailable"));
    }
    if p.modern_tags > 0 || p.gamut_tag {
        ui.label(format!(
            "{}: {}; gamut tag {}",
            tr("Unsupported modern transform tag declarations"),
            p.modern_tags,
            if p.gamut_tag { "declared, not evaluated" } else { "absent" }
        ));
    }
    if p.directory_limited {
        ui.label(tr("Profile directory inspection capped at 200 entries"));
    }
    if p.generated_fallback {
        ui.label(tr("Generated fallback: original built-in ICC bytes unavailable"));
    }
    if !p.legacy_can_receive {
        ui.label(tr("No usable PCS-to-device transform"));
    }
}

const SCREEN: Themed = Themed(0xFF1F1F1F, 0xFFF3F3F3);
const RAIL: Themed = Themed(0xFF272727, 0xFFEBEBEB);
const CARD: Themed = Themed(0xFF252525, 0xFFEBEBEB);
const INK: Themed = Themed(0xFFC1C1C1, 0xFF3B3B3B);
const RAIL_IDLE: Themed = Themed(0xFFAAAAAA, 0xFF3D3D3D);
const PHOTO: Themed = Themed(0xFF303030, 0xFFB3B3B3);
const PHOTO_GLYPH: Themed = Themed(0xFF4E4E4E, 0xFFF5F5F5);
const PLACEHOLDER: Themed = Themed(0xFF605F63, 0xFFB8B8BC);
const SIGN_LINE: Themed = Themed(0xFF494949, 0xFF9A9A9A);
const DONE: u32 = 0xFF0190FF;
const CARD_EDGE: Themed = Themed(0xFF373737, 0xFFDADADA);
/// "Sign here" and its clear button: the photo's glyph while dark, darker greys while light; the
/// header's words.
const SIGN_INK: Themed = Themed(0xFF4E4E4E, 0xFF666666);
const SIGN_CLEAR: Themed = Themed(0xFF4E4E4E, 0xFF393939);
const CAPSULE_INK: Themed = Themed(0xFFA5A5A5, 0xFF585858);
const PAGE_INK: Themed = Themed(0xFF797979, 0xFF3E3E3E);
const CARD_CORNER: f32 = 25.0;
/// Where a wide window's page starts and ends, beside the pages' card.
const WIDE_START: f32 = 358.0;
const WIDE_END: f32 = 28.0;

const PAGES: [(&str, &Icon, f32); 6] = [
    (menrva_core::message!("About this artwork"), &icons::INFO_ABOUT, 39.0),
    (menrva_core::message!("Dimensions"), &icons::INFO_DIMENSIONS, 51.0),
    (menrva_core::message!("Layers"), &icons::INFO_LAYERS, 35.0),
    (menrva_core::message!("Color profile"), &icons::INFO_PROFILE, 33.0),
    (menrva_core::message!("Video settings"), &icons::INFO_VIDEO, 55.0),
    (menrva_core::message!("Statistics"), &icons::INFO_STATISTICS, 35.0),
];

/// How Canvas information ended.
pub enum Ended {
    Cancel,
    /// Done; the colour profile to change the canvas to, if another was picked.
    Done(Option<String>),
}

pub struct CanvasInfo {
    page: usize,
    name: String,
    initial_display_name: String,
    author: String,
    /// The artwork's folder in the gallery, where About keeps its photo and signature.
    dir: Option<String>,
    info: ArtworkInfo,
    /// The author's photo as shown, and a new one picked (kept on Done).
    photo: Option<TextureHandle>,
    photo_read: bool,
    new_photo: Option<image::RgbaImage>,
    /// The profile picked to change to.
    profile: String,
    /// Independent preview target, never assigned to the artwork.
    proof_target: String,
    uv_report:
        Option<(u32, Result<menrva_engine::mesh::uv_diagnostic::Report, menrva_engine::mesh::uv_diagnostic::Error>)>,
    normal_map: normal_map::NormalMapPanel,
    /// The signature's strokes, x, y of each point across its box (0..1).
    signature: Vec<Vec<f32>>,
    /// A missing/unreadable signature is not an instruction to overwrite it. Only actual edits commit.
    signature_dirty: bool,
    /// The time-lapse recorded so far: its frames and what they take on disk (bytes), and its
    /// settings' names (quality, resolution, codec).
    lapse: (u32, u64),
    video: Vec<String>,
    /// Done with another profile picked asks first.
    asking: crate::alert::Alert,
    /// The exact source and proposed artwork profile named in the open
    /// confirmation. Never substitute the independent preview target.
    pending_assignment: Option<(String, String)>,
    /// What couldn't be kept on Done, for the window to tell.
    failure: Option<&'static str>,
}

impl CanvasInfo {
    pub fn new(
        session: &CanvasSession,
        dir: Option<String>,
        lapse: (u32, u64),
        video: menrva_core::TimeLapseSettings,
    ) -> CanvasInfo {
        let info = session.artwork_info();
        let initial_display_name = session.display_name();
        CanvasInfo {
            page: 0,
            name: initial_display_name.clone(),
            initial_display_name,
            author: info.author.clone(),
            signature: dir.clone().map(read_signature).unwrap_or_default(),
            signature_dirty: false,
            dir,
            info,
            photo: None,
            photo_read: false,
            new_photo: None,
            profile: session.profile(),
            proof_target: session.profile(),
            uv_report: None,
            normal_map: normal_map::NormalMapPanel::default(),
            lapse,
            video: menrva_core::time_lapse_setting_names(video),
            asking: crate::alert::Alert::default(),
            pending_assignment: None,
            failure: None,
        }
    }

    /// What couldn't be kept on Done (the photo or the signature), once.
    pub fn take_failure(&mut self) -> Option<&'static str> {
        self.failure.take()
    }

    /// Keeps what was changed: the name and author, and in the artwork's folder the photo and
    /// signature (each in the old one's place only once written whole).
    fn keep(&mut self, session: &CanvasSession) {
        // Commit only explicit edits. In particular, an imported author may
        // exceed today's scalar budget; an unrelated Done must preserve it.
        let name = (self.name != self.initial_display_name).then(|| self.name.clone());
        let author = (self.author != self.info.author).then(|| self.author.clone());
        session.set_canvas_info_text_edits(name, author);
        let Some(dir) = &self.dir else { return };
        if let Some(photo) = &self.new_photo {
            let rgb = image::DynamicImage::ImageRgba8(photo.clone()).to_rgb8();
            let mut jpeg = Vec::new();
            let written = rgb
                .write_to(&mut std::io::Cursor::new(&mut jpeg), image::ImageFormat::Jpeg)
                .map_err(|e| e.to_string())
                .and_then(|()| write_photo(dir.clone(), jpeg).map_err(|e| e.to_string()));
            if let Err(e) = written {
                log::warn!("keeping the author's photo: {e}");
                self.failure = Some(tr("The photo couldn't be kept."));
            }
        }
        if self.signature_dirty {
            match write_signature(dir.clone(), self.signature.clone()) {
                Ok(()) => self.signature_dirty = false,
                Err(e) => {
                    log::warn!("keeping the signature: {e}");
                    self.failure = self.failure.or(Some(tr("The signature couldn't be kept.")));
                }
            }
        }
    }

    fn start_signature_stroke(&mut self, stroke: Vec<f32>) {
        self.signature.push(stroke);
        self.signature_dirty = true;
    }

    fn extend_signature_stroke(&mut self, point: [f32; 2]) -> bool {
        let Some(stroke) = self.signature.last_mut() else {
            return false;
        };
        stroke.extend(point);
        self.signature_dirty = true;
        true
    }

    fn clear_signature(&mut self) {
        self.signature.clear();
        self.signature_dirty = true;
    }

    /// Done retains the existing About edits, then asks before changing the
    /// artwork's profile. The proof target has no effect on that choice.
    fn done(&mut self, session: &CanvasSession) -> Option<Ended> {
        self.keep(session);
        let current = session.profile();
        if self.profile == current {
            return Some(Ended::Done(None));
        }
        let proposed = self.profile.clone();
        self.asking.ask(crate::alert::Asking {
            title: tr("Assign color profile?").into(),
            message: format!(
                "{}: {}\n{}: {}\n\n{}\n{}: {}", // i18n: literal (joins localized labels and profile names)
                tr("Current color profile"),
                current,
                tr("Proposed artwork profile"),
                proposed,
                tr("Assigning keeps artwork color numbers and changes their interpretation, including the time-lapse. It does not convert artwork pixels."),
                tr("Proof target (independent sample)"),
                self.proof_target,
            ),
            action: tr("Assign").into(),
            icon: None,
            destructive: false,
            extra: None,
            first: Some(tr("Don't change").into()),
            alone: false,
        });
        self.pending_assignment = Some((current, proposed));
        None
    }

    fn assignment_answer(&mut self, session: &CanvasSession, answer: crate::alert::Answer) -> Ended {
        let pending = self.pending_assignment.take();
        if answer == crate::alert::Answer::Action
            && let Some((current, proposed)) = pending
        {
            // A different current profile would require a new, informed
            // confirmation, not assignment from a stale modal.
            if session.profile() == current {
                return Ended::Done(Some(proposed));
            }
            self.failure = self
                .failure
                .or(Some(tr("The artwork profile changed while confirmation was open. No profile was assigned.")));
        }
        // Don't change or dismiss: the About edits were already retained.
        Ended::Done(None)
    }

    /// Shows it over the whole window; returns how it ended, once it has.
    pub fn show(&mut self, ctx: &egui::Context, look: &mut Look, session: &CanvasSession) -> Option<Ended> {
        if !self.photo_read {
            self.photo_read = true;
            let file = self.dir.as_ref().map(|d| Path::new(d).join("about").join("photo.jpg"));
            if let Some(picture) = file.and_then(|f| menrva_core::open_upright(&f).ok()) {
                self.photo = Some(photo_texture(ctx, &picture.to_rgba8()));
            }
        }
        let screen = ctx.content_rect();
        let wide = screen.width() > screen.height();
        let mut ended = None;
        let confirming = self.asking.is_open();
        let escape = !confirming && crate::ui::escape(ctx) && ctx.memory(|m| m.focused().is_none());
        egui::Area::new(Id::unique("canvas info")).fixed_pos(screen.min).order(Order::Foreground).show(ctx, |ui| {
            if confirming {
                // The confirmation owns input, including keyboard focus;
                // underlying draft controls cannot replace its choice.
                ui.disable();
            }
            ui.allocate_rect(screen, Sense::click());
            let painter = ui.painter().clone();
            painter.rect_filled(screen, 0, argb(SCREEN));
            let ink = argb(INK);
            if wide {
                // the pages by icon and name on a card headed "Canvas Info"
                let card = Rect::from_min_max(
                    screen.min + vec2(10.0, 10.0),
                    pos2(screen.left() + 330.0, screen.bottom() - 10.0),
                );
                painter.rect_filled(card, 20.0, argb(RAIL));
                painter.rect_stroke(card, 20.0, Stroke::new(1.0, argb(CARD_EDGE)), egui::StrokeKind::Inside);
                text(
                    &painter,
                    card.min + vec2(24.0, 19.0),
                    Align2::LEFT_TOP,
                    tr("Canvas Info"),
                    24.0,
                    Weight::Bold,
                    ink,
                );
                for (i, (label, icon, size)) in PAGES.into_iter().enumerate() {
                    let label = tr(label);
                    let row = Rect::from_min_size(
                        pos2(card.left() + 8.0, card.top() + 65.0 + 56.0 * i as f32),
                        vec2(304.0, 53.0),
                    );
                    let chosen = i == self.page;
                    if chosen {
                        painter.rect_filled(row, 26.5, argb(pc::ACCENT));
                    }
                    let tint = if chosen { Color32::WHITE } else { argb(RAIL_IDLE) };
                    look.icon(ui, icon, pos2(row.left() + 30.0, row.center().y), size, tint);
                    let label_ink = if chosen { Color32::WHITE } else { argb(PAGE_INK) };
                    text(
                        &painter,
                        pos2(row.left() + 60.0, row.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        17.0,
                        Weight::Regular,
                        label_ink,
                    );
                    if ui.interact(row, ui.scope_id().with(("page", i)), Sense::click()).clicked() {
                        self.page = i;
                    }
                }
            } else {
                // the rail of pages
                let rail = Rect::from_min_max(screen.min, pos2(screen.left() + 81.0, screen.bottom()));
                painter.rect_filled(rail, 0, argb(RAIL));
                for (i, (_, icon, size)) in PAGES.into_iter().enumerate() {
                    let tab = Rect::from_min_size(
                        pos2(rail.left() + 8.0, rail.top() + 46.0 + 56.0 * i as f32),
                        vec2(65.0, 53.0),
                    );
                    let chosen = i == self.page;
                    if chosen {
                        painter.rect_filled(tab, 26.5, argb(pc::ACCENT));
                    }
                    look.icon(ui, icon, tab.center(), size, if chosen { Color32::WHITE } else { argb(RAIL_IDLE) });
                    if ui.interact(tab, ui.scope_id().with(("page", i)), Sense::click()).clicked() {
                        self.page = i;
                    }
                }
            }
            // the name (centred over the page when wide)
            let field = if wide {
                Rect::from_min_max(
                    pos2(screen.left() + WIDE_START, screen.top() + 30.0),
                    pos2(screen.right() - WIDE_END, screen.top() + 54.0),
                )
            } else {
                Rect::from_min_size(pos2(screen.left() + 101.0, screen.top() + 30.0), vec2(400.0, 24.0))
            };
            egui::TextEdit::singleline(&mut self.name)
                .font(Weight::Bold.font(18.0))
                .text_color(ink)
                .frame(egui::Frame::NONE)
                .margin(vec2(0.0, 0.0))
                .align(if wide { Align2::CENTER_CENTER } else { Align2::LEFT_CENTER })
                .desired_width(field.width())
                .show(&mut ui.new_child(UiBuilder::new().max_rect(field)));
            // Cancel, Import before it on the colour profile page, and Done
            let done = Rect::from_min_size(pos2(screen.right() - 20.0 - 44.0, screen.top() + 20.0), vec2(44.0, 45.0));
            let words: &[&str] = if self.page == 3 {
                &[menrva_core::message!("Import"), menrva_core::message!("Cancel")]
            } else {
                &[menrva_core::message!("Cancel")]
            };
            match crate::custom_canvas::capsule_words(ui, done.left() - 13.0, screen.top() + 21.0, words, CAPSULE_INK) {
                Some("Cancel") => ended = Some(Ended::Cancel),
                // a profile of the canvas's kind is picked to change to
                Some(_) => {
                    if let Some(name) =
                        crate::files::import_profile().filter(|n| is_cmyk_profile(n.clone()) == session.is_cmyk())
                    {
                        self.profile = name;
                    }
                }
                None => {}
            }
            painter.rect_filled(done, 22.0, argb(DONE));
            look.icon(ui, &icons::DONE_TICK, done.center(), 40.0, Color32::WHITE);
            if ui.interact(done, ui.scope_id().with("done"), Sense::click()).clicked() {
                ended = self.done(session);
            }
            let (start, end) = if wide { (WIDE_START, WIDE_END) } else { (105.0, 24.0) };
            let page = Rect::from_min_max(
                pos2(screen.left() + start, screen.top() + 100.0),
                pos2(screen.right() - end, screen.bottom()),
            );
            ui.scope_builder(UiBuilder::new().max_rect(page), |ui| {
                ScrollArea::vertical().id_salt(("info page", self.page)).show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                    self.page(ui, look, session, page.width());
                    ui.add_space(40.0);
                });
            });
        });
        if let Some(answer) = self.asking.show(ctx, look) {
            ended = Some(self.assignment_answer(session, answer));
        }
        if escape && !self.asking.is_open() {
            ended = Some(Ended::Cancel);
        }
        ended
    }

    fn page(&mut self, ui: &mut Ui, look: &mut Look, session: &CanvasSession, width: f32) {
        match self.page {
            0 => {
                self.about_card(ui, look, width);
                ui.add_space(21.0);
                let artwork_file = self.dir.as_ref().map(|d| Path::new(d).join("artwork.json"));
                let changed = artwork_file.and_then(|f| f.metadata().ok()).and_then(|m| m.modified().ok());
                let changed_ms =
                    changed.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_millis() as i64);
                let created = Some(self.info.created_ms as i64).filter(|&ms| ms > 0).or(changed_ms);
                let modified = changed_ms.or(created);
                let shown = |ms: Option<i64>| ms.map_or_else(|| "\u{2014}".to_owned(), date_text);
                rows(ui, width, &[(tr("Date created"), shown(created)), (tr("Date modified"), shown(modified))], 50.0);
            }
            1 => {
                let c = session.info();
                let dpi = c.dpi.max(1.0);
                let mm = |px: u32| format!("{}mm", (px as f32 / dpi * 25.4).round() as i64);
                rows(
                    ui,
                    width,
                    &[(tr("Pixel width"), format!("{}px", c.width)), (tr("Pixel height"), format!("{}px", c.height))],
                    50.0,
                );
                ui.add_space(21.0);
                rows(ui, width, &[(tr("Physical width"), mm(c.width)), (tr("Physical height"), mm(c.height))], 50.0);
                ui.add_space(21.0);
                let shown = if dpi.fract() == 0.0 { format!("{}", dpi as i64) } else { format!("{dpi:.1}") };
                rows(ui, width, &[("DPI", shown)], 50.0);
            }
            2 => {
                let l = session.layer_stats();
                rows(ui, width, &[(tr("Maximum layers"), l.maximum.to_string())], 50.0);
                ui.add_space(21.0);
                let available = l.maximum.saturating_sub(l.used);
                let sets = session.texture_set_stats();
                if sets.is_empty() {
                    rows(
                        ui,
                        width,
                        &[(tr("Layers used"), l.used.to_string()), (tr("Layers available"), available.to_string())],
                        50.0,
                    );
                } else {
                    // a model's layers are held by its texture sets, each up to the maximum
                    let each: Vec<_> =
                        sets.iter().map(|s| (s.name.as_str(), format!("{} of {}", s.used, s.maximum))).collect();
                    rows(ui, width, &each, 50.0);
                    let _ = self.normal_map.show(ui, session);
                    egui::CollapsingHeader::new(tr("Selected texture UV diagnostic")).show(ui,|ui|{
                        use menrva_engine::mesh::uv_diagnostic::{Coverage,SIDE};
                        let set=session.texture_set();
                        if self.uv_report.as_ref().is_some_and(|(old,_)|*old!=set){self.uv_report=None;}
                        ui.small(tr("Read-only sampled UV atlas occupancy, not exact continuous intersection or physical measurement. Includes all geometry sharing this texture set."));
                        if ui.button(tr("Analyze selected texture set")).clicked(){
                            self.uv_report=session.model_uv_diagnostic().map(|r|(set,r));
                        }
                        if let Some((_,result))=&self.uv_report{
                            match result{
                                Err(e)=>{ui.label(tr(e.label()));}
                                Ok(r)=>{
                                    ui.label(format!("{} {} · {} triangles · {}px",tr("Texture set"),r.set+1,r.triangles,r.texture_side));
                                    ui.label(format!("{}: {} / {}",tr("Degenerate UV / geometry"),r.uv_degenerate,r.surface_degenerate));
                                    ui.label(format!("{}: {}",tr("Triangles outside unit UV"),r.outside_unit));
                                    if let Some(d)=r.aggregate_texels_per_source_unit{
                                        ui.label(format!("{}: {d:.3}",tr("Aggregate texels per source coordinate unit (not unique area)")));
                                    }
                                    match r.coverage{
                                        Coverage::Sampled{unused,unique,shared,..}=>{
                                            ui.label(format!("{SIDE}×{SIDE} · {} {unused} · {} {unique} · {} {shared}",
                                                tr("Unused"),tr("Unique"),tr("Shared")));
                                        }
                                        Coverage::OutsideUnitDomain=>{ui.label(tr("Coverage unavailable: UV outside the unit tile; current model repeats instead of assigning independent UDIM tiles."));}
                                        Coverage::Budget=>{ui.label(tr("Coverage unavailable: bounded sample work exceeded; no partial count."));}
                                    }
                                }
                            }
                        }
                    });
                }
                ui.add_space(21.0);
                let kinds = [
                    (tr("Assisted layers"), l.assisted.to_string()),
                    (tr("Clipping layers"), l.clipping.to_string()),
                    (tr("Layer masks"), l.masks.to_string()),
                    (tr("Layer groups"), l.groups.to_string()),
                ];
                // a model has no drawing guide to assist with
                let shown = usize::from(session.model_info().is_some());
                rows(ui, width, kinds.get(shown..).unwrap_or(&kinds), 50.0);
            }
            3 => {
                let current = session.profile();
                ui.label(format!("{}: {}", tr("Current color profile"), current));
                ui.label(format!("{}: {}", tr("Proposed artwork profile"), self.profile));
                ui.label(tr("Done assigns only the proposed artwork profile. Proofing is independent."));
                ui.add_space(18.0);
                egui::CollapsingHeader::new(tr("Color-proof inspector (sample only)")).show(ui, |ui| {
                    self.proof_inspector(ui, session);
                });
                ui.add_space(32.0);
                let (heading, _) = ui.allocate_exact_size(vec2(width, 22.0), Sense::hover());
                text(
                    ui.painter(),
                    heading.left_center() + vec2(16.0, 0.0),
                    Align2::LEFT_CENTER,
                    tr("Available color profiles"),
                    17.0,
                    Weight::Regular,
                    argb(INK),
                );
                ui.add_space(11.0);
                // the profiles of the canvas's kind; the one picked to change to fills its row blue
                let names = if session.is_cmyk() { cmyk_profiles() } else { color_profiles() };
                let height = 47.0 * names.len() as f32 + 2.0 * names.len().saturating_sub(1) as f32;
                let (card, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
                ui.painter().rect_filled(card, CARD_CORNER, argb(CARD));
                for (i, name) in names.iter().enumerate() {
                    let row = Rect::from_min_size(pos2(card.left(), card.top() + 49.0 * i as f32), vec2(width, 47.0));
                    if i > 0 {
                        ui.painter().rect_filled(
                            Rect::from_min_size(row.left_top() - vec2(0.0, 2.0), vec2(width, 2.0)),
                            0,
                            argb(SCREEN),
                        );
                    }
                    let on = *name == self.profile && *name != current;
                    if on {
                        let corners = egui::CornerRadius {
                            nw: if i == 0 { 25 } else { 0 },
                            ne: if i == 0 { 25 } else { 0 },
                            sw: if i + 1 == names.len() { 25 } else { 0 },
                            se: if i + 1 == names.len() { 25 } else { 0 },
                        };
                        ui.painter().rect_filled(row, corners, argb(pc::ACCENT));
                    }
                    let ink = if on { Color32::WHITE } else { argb(INK) };
                    text(
                        ui.painter(),
                        row.left_center() + vec2(13.0, 0.0),
                        Align2::LEFT_CENTER,
                        name,
                        14.0,
                        Weight::Regular,
                        ink,
                    );
                    if ui.interact(row, ui.scope_id().with(("profile", i)), Sense::click()).clicked() {
                        self.profile = name.clone();
                    }
                }
            }
            4 => {
                // the time-lapse recorded so far, as its video would be
                let (frames, bytes) = self.lapse;
                let seconds = frames / menrva_core::TIME_LAPSE_FPS;
                let video = [
                    (tr("Video length"), format!("{:02}:{:02}:{:02}", seconds / 3600, seconds / 60 % 60, seconds % 60)),
                    (tr("Video quality"), self.video.first().cloned().unwrap_or_default()),
                    (tr("Video resolution"), self.video.get(1).cloned().unwrap_or_default()),
                    (tr("Video file size"), megabytes(bytes)),
                    (tr("Video codec"), self.video.get(2).cloned().unwrap_or_default()),
                ];
                rows(ui, width, &video, 50.0);
            }
            _ => {
                let minutes = self.info.tracked_ms / 60_000;
                let size = self.dir.as_ref().map_or(0, |d| folder_size(Path::new(d)));
                let stats = [
                    (tr("Total strokes made"), self.info.strokes.to_string()),
                    (tr("Tracked time"), format!("{}h {}m", minutes / 60, minutes % 60)),
                    (tr("Total file size"), megabytes(size)),
                ];
                rows(ui, width, &stats, 50.0);
            }
        }
    }

    /// Single actual brush color, with independently selected target. No
    /// profile assignment, conversion of artwork, paint or history changes.
    fn proof_inspector(&mut self, ui: &mut Ui, session: &CanvasSession) {
        ui.label(tr("Inspect current brush bytes through the native profile transforms. Assigning an artwork profile preserves its color numbers; conversion changes the sample numbers to approximate the same color."));
        ui.label(tr("Changing this proof target does not select an artwork profile."));
        let current = session.profile();
        ui.label(format!("{}: {}", tr("Current color profile"), current));
        ui.label(format!("{}: {}", tr("Proposed artwork profile"), self.profile));
        ui.label(tr("Proof target (independent sample)"));
        let mut targets = color_profiles();
        targets.extend(cmyk_profiles());
        if !targets.contains(&current) {
            targets.push(current);
        }
        egui::ComboBox::from_id_salt("proof target profile").selected_text(&self.proof_target).show_ui(ui, |ui| {
            for name in targets {
                ui.selectable_value(&mut self.proof_target, name.clone(), name);
            }
        });
        let color = session.color();
        let [r, g, b] = color.as_slice() else {
            ui.label(tr("Sample unavailable"));
            return;
        };
        let byte = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u32;
        let rgb = (byte(*r) << 16) | (byte(*g) << 8) | byte(*b);
        ui.collapsing(tr("Matrix gamut and ICC capability (diagnostic)"),|ui|{
            if let Some(proof)=session.profile_capability_proof(rgb,&self.proof_target){
                ui.label(proof.route);
                ui.label(format!("{}: {} → {}",tr("Actual sample encodings"),proof.source_encoding,proof.target_encoding));
                if let Some(matrix)=proof.matrix{
                    ui.label(tr("Known built-in linear RGB cube, common D65 white. Raw channels before clipping:"));
                    let values=matrix.target_linear.into_iter().zip(matrix.margin);
                    let flags=matrix.below.into_iter().zip(matrix.above);
                    for ((ch,(value,margin)),(below,above)) in ["R","G","B"].into_iter().zip(values).zip(flags){
                        let state=if below{"below zero"}else if above{"above one"}else{"inside tolerance"};
                        ui.label(format!("{ch} {:+.7}  {} {:+.7} ({state})",
                            value,tr("signed margin"),margin));
                    }
                    ui.label(format!("{}: {}",tr("Known encoding boundary"),if matrix.outside(){"outside"}else{"inside tolerance"}));
                    ui.label(format!("{}: {:.1e}",tr("Float round-off tolerance"),matrix.epsilon));
                }else{
                    ui.label(tr("No known built-in RGB matrix boundary for this pair. A clipped ICC/press result is not a gamut test."));
                }
                profile_capability_rows(ui,tr("RGB source profile"),&proof.source_rgb);
                if let Some(press)=&proof.source_press{
                    profile_capability_rows(ui,tr("Current canvas press"),press);
                }
                profile_capability_rows(ui,tr("Selected target profile"),&proof.target);
                ui.label(tr("ICC file metadata is informational. The current engine picks its first usable A2B/B2A table; header intent, other declared intent tables, modern D2B/B2D and gamut tags do not select a transform here. No black-point compensation, calibrated device or exact press gamut claim."));
            }else{ui.label(tr("Profile capability unavailable"));}
        });
        let Some(report) = session.profile_proof(rgb, &self.proof_target) else {
            ui.label(tr("Profile transform unavailable"));
            return;
        };
        ui.label(format!("{}: {}", tr("Source canvas"), report.source_profile));
        ui.label(format!("{}: #{:06X} ({})", tr("Input encoded RGB"), report.input_rgb, report.source_encoding));
        ui.label(format!("{}: {}", tr("Proof target"), report.target_profile));
        if let Some(encoded) = report.converted_rgb {
            ui.label(format!("{}: #{encoded:06X}", tr("Converted target RGB")));
        }
        if let Some([c, m, y, k]) = report.inks {
            ui.label(format!(
                "{}: C {:.1}%  M {:.1}%  Y {:.1}%  K {:.1}%",
                tr("Native proof device values"),
                100.0 * c,
                100.0 * m,
                100.0 * y,
                100.0 * k
            ));
        }
        if let Some(encoded) = report.returned_rgb {
            ui.label(format!("{}: #{encoded:06X}", tr("Press round-trip in source RGB")));
        }
        let patch = |ui: &mut Ui, label: &str, rgb: u32| {
            let (rect, _) = ui.allocate_exact_size(vec2(48.0, 25.0), Sense::hover());
            ui.painter().rect_filled(rect, 3.0, Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8));
            ui.label(format!("{label}: #{rgb:06X}"));
        };
        ui.horizontal_wrapped(|ui| patch(ui, tr("Before (sRGB preview)"), report.before_srgb));
        ui.horizontal_wrapped(|ui| patch(ui, tr("After (sRGB preview)"), report.after_srgb));
        if let Some(assigned) = report.assigned_srgb {
            ui.horizontal_wrapped(|ui| {
                patch(ui, tr("Hypothetical assignment to proof target (same RGB numbers; sRGB preview)"), assigned)
            });
        }
        ui.label(format!("{}: {:.2}", tr("Display ΔE00 (round-trip proxy, not gamut test)"), report.display_delta_e00));
        ui.label(tr("Common 8-bit sRGB previews may clip. The profile engine chooses its available transform; these are not calibrated monitor or printer measurements, paper simulation, or an exact gamut boundary."));
    }

    /// The author: a photo (a tap picks another), "Made by" and the name, and a signature drawn
    /// over a dashed line.
    fn about_card(&mut self, ui: &mut Ui, look: &mut Look, width: f32) {
        let (card, _) = ui.allocate_exact_size(vec2(width, 300.0), Sense::hover());
        let painter = ui.painter().clone();
        painter.rect_filled(card, CARD_CORNER, argb(CARD));
        let photo = Rect::from_center_size(pos2(card.center().x, card.top() + 30.0 + 48.5), vec2(97.0, 97.0));
        painter.circle_filled(photo.center(), 48.5, argb(PHOTO));
        match &self.photo {
            Some(t) => {
                painter.add(
                    egui::epaint::RectShape::filled(photo, 48.5, Color32::WHITE)
                        .with_texture(t.id(), crop_uv(t.size())),
                );
            }
            None => look.icon(ui, &icons::PERSON, photo.center(), 48.0, argb(PHOTO_GLYPH)),
        }
        if ui.interact(photo, ui.scope_id().with("photo"), Sense::click()).clicked()
            && let Some(path) = crate::files::dialog()
                .set_title(tr("Photo"))
                .add_filter(tr("Pictures"), &["png", "jpg", "jpeg", "webp", "gif", "bmp"])
                .pick_file()
            && let Ok(picture) = menrva_core::open_upright(&path)
        {
            let rgba = picture.to_rgba8();
            self.photo = Some(photo_texture(ui.ctx(), &rgba));
            self.new_photo = Some(rgba);
        }
        // "Made by" and the name, centred together
        let field_width =
            if self.author.is_empty() { 60.0 } else { (self.author.chars().count() as f32 * 12.0 + 16.0).min(260.0) };
        let made_by =
            crate::look::layout_no_wrap(ui.painter(), tr("Made by ").into(), Weight::Regular.font(21.0), argb(INK));
        let left = card.center().x - (made_by.size().x + field_width) / 2.0;
        let line_top = card.top() + 146.0;
        crate::look::draw_layout(&painter, pos2(left, line_top), made_by.clone(), argb(INK));
        let field = Rect::from_min_size(pos2(left + made_by.size().x, line_top), vec2(field_width, made_by.size().y));
        if self.author.is_empty() {
            text(&painter, field.left_top(), Align2::LEFT_TOP, tr("Name"), 21.0, Weight::Regular, argb(PLACEHOLDER));
        }
        egui::TextEdit::singleline(&mut self.author)
            .font(Weight::Regular.font(21.0))
            .text_color(argb(INK))
            .frame(egui::Frame::NONE)
            .margin(vec2(0.0, 0.0))
            .desired_width(field.width())
            .show(&mut ui.new_child(UiBuilder::new().max_rect(field)));
        // the signature, drawn over the dashed line
        let sign = Rect::from_min_size(pos2(card.center().x - 200.5, card.top() + 180.0), vec2(401.0, 121.0));
        let line_y = sign.top() + 82.0;
        let from = sign.left() + (401.0 - 305.0) / 2.0;
        let mut x = from;
        while x < from + 305.0 {
            painter.line_segment(
                [pos2(x, line_y), pos2((x + 3.0).min(from + 305.0), line_y)],
                Stroke::new(1.5, argb(SIGN_LINE)),
            );
            x += 7.0;
        }
        let response = ui.interact(sign, ui.scope_id().with("signature"), Sense::click_and_drag());
        // a drag draws a stroke from where it was pressed; a tap, a dot
        let across = |p: Pos2| [(p.x - sign.left()) / sign.width(), (p.y - sign.top()) / sign.height()];
        if let Some(p) = response.interact_pointer_pos() {
            if response.drag_started() {
                let from = ui.input(|i| i.pointer.press_origin()).unwrap_or(p);
                self.start_signature_stroke(across(from).into_iter().chain(across(p)).collect());
            } else if response.dragged() {
                if !self.extend_signature_stroke(across(p)) && response.clicked() {
                    self.start_signature_stroke(across(p).to_vec());
                }
            } else if response.clicked() {
                self.start_signature_stroke(across(p).to_vec());
            }
        }
        for stroke in &self.signature {
            let points: Vec<Pos2> = stroke
                .as_chunks::<2>()
                .0
                .iter()
                .map(|&[px, py]| pos2(sign.left() + px * sign.width(), sign.top() + py * sign.height()))
                .collect();
            if let [only] = points.as_slice() {
                painter.circle_filled(*only, 1.0, argb(INK));
            } else {
                painter.add(egui::Shape::line(points, Stroke::new(2.0, argb(INK))));
            }
        }
        text(
            &painter,
            sign.min + vec2(50.0, 90.0),
            Align2::LEFT_TOP,
            tr("Sign here"),
            11.0,
            Weight::Regular,
            argb(SIGN_INK),
        );
        // always there, at the line's end
        let clear = Rect::from_min_size(sign.min + vec2(330.0, 58.0), vec2(22.0, 22.0));
        painter.circle_filled(clear.center(), 11.0, argb(SIGN_CLEAR));
        look.icon(ui, &icons::CROSS, clear.center(), 14.0, argb(CARD));
        if ui.interact(clear, ui.scope_id().with("clear signature"), Sense::click()).clicked() {
            self.clear_signature();
        }
    }
}

/// Rows of a name and its value in a rounded card, a line between.
fn rows(ui: &mut Ui, width: f32, rows: &[(&str, String)], tall: f32) {
    let height = tall * rows.len() as f32 + rows.len().saturating_sub(1) as f32;
    let (card, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    ui.painter().rect_filled(card, CARD_CORNER, argb(CARD));
    let ink = argb(INK);
    for (i, (label, value)) in rows.iter().enumerate() {
        let row = Rect::from_min_size(pos2(card.left(), card.top() + (tall + 1.0) * i as f32), vec2(width, tall));
        if i > 0 {
            ui.painter().rect_filled(
                Rect::from_min_size(row.left_top() - vec2(0.0, 1.0), vec2(width, 1.0)),
                0,
                argb(SCREEN),
            );
        }
        text(ui.painter(), row.left_center() + vec2(16.0, 0.0), Align2::LEFT_CENTER, label, 17.0, Weight::Regular, ink);
        text(
            ui.painter(),
            row.right_center() - vec2(16.0, 0.0),
            Align2::RIGHT_CENTER,
            value,
            17.0,
            Weight::Regular,
            ink,
        );
    }
}

fn photo_texture(ctx: &egui::Context, rgba: &image::RgbaImage) -> TextureHandle {
    let size = [rgba.width() as usize, rgba.height() as usize];
    ctx.load_texture(
        "author photo",
        egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw()),
        egui::TextureOptions::LINEAR,
    )
}

/// The middle square of a picture `size` across, as texture coordinates: what a round photo shows.
fn crop_uv([w, h]: [usize; 2]) -> Rect {
    let (w, h) = (w.max(1) as f32, h.max(1) as f32);
    if w > h {
        let k = (w - h) / 2.0 / w;
        Rect::from_min_max(pos2(k, 0.0), pos2(1.0 - k, 1.0))
    } else {
        let k = (h - w) / 2.0 / h;
        Rect::from_min_max(pos2(0.0, k), pos2(1.0, 1.0 - k))
    }
}

/// A moment as the page shows it: "October 30, 2026 at 3:15 PM", in local time.
fn date_text(ms: i64) -> String {
    use chrono::{Datelike, TimeZone, Timelike};
    use menrva_core::{message, trf};
    const MONTHS: [&str; 12] = [
        message!("January"),
        message!("February"),
        message!("March"),
        message!("April"),
        message!("May"),
        message!("June"),
        message!("July"),
        message!("August"),
        message!("September"),
        message!("October"),
        message!("November"),
        message!("December"),
    ];
    let Some(time) = chrono::Local.timestamp_millis_opt(ms).single() else { return String::new() };
    let month = MONTHS.get(time.month0() as usize).map_or("", |month| tr(month));
    let period = if time.hour() < 12 { tr("AM") } else { tr("PM") };
    trf(
        "{0} {1}, {2} at {3} {4}",
        &[("0", &month), ("1", &time.day()), ("2", &time.year()), ("3", &time.format("%-I:%M")), ("4", &period)],
    )
}

fn megabytes(bytes: u64) -> String {
    format!("{:.2} MB", bytes as f64 / 1_000_000.0)
}

/// What the files in `dir` (and its folders) take, bytes.
fn folder_size(dir: &Path) -> u64 {
    std::fs::read_dir(dir).map_or(0, |entries| {
        entries
            .filter_map(Result::ok)
            .map(|e| match e.file_type() {
                Ok(t) if t.is_dir() => folder_size(&e.path()),
                _ => e.metadata().map_or(0, |m| m.len()),
            })
            .sum()
    })
}

/// The colour the canvas's current colour becomes in profile `to` (from `from`), 0xRRGGBB.
pub fn colour_in(rgb: u32, from: &str, to: &str) -> u32 {
    convert_color(rgb, from.to_owned(), to.to_owned())
}

#[cfg(test)]
mod native_profile_proof_tests {
    use super::*;
    use egui::{Context, Pos2, RawInput, Shape};

    fn has_text(shape: &Shape, needle: &str) -> bool {
        match shape {
            Shape::Text(t) => t.galley.text().contains(needle),
            Shape::Vec(shapes) => shapes.iter().any(|shape| has_text(shape, needle)),
            _ => false,
        }
    }

    #[test]
    fn unchanged_generated_title_draft_does_not_rename_on_author_only_done() {
        let session = CanvasSession::new(8, 8);
        let raw = session.name();
        let mut info = CanvasInfo::new(&session, None, (0, 0), menrva_core::TimeLapseSettings::default());
        // An already-open editor may retain its original localized display snapshot across a
        // language switch. Merely saving the author does not turn that display into a raw name.
        info.initial_display_name = "未命名作品".to_owned();
        info.name = info.initial_display_name.clone();
        info.author = "Someone".to_owned();
        info.keep(&session);
        assert_eq!(session.name(), raw);
        assert_eq!(session.artwork_info().author, "Someone");
        info.name = "模型: {0}".to_owned();
        info.keep(&session);
        assert_eq!(session.name(), "模型: {0}");
        assert_eq!(session.display_name(), "模型: {0}");
    }

    #[test]
    fn desktop_canvas_info_preserves_imported_unicode_and_normalizes_only_explicit_edits() {
        use std::fs;

        let tick = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let path =
            std::env::temp_dir().join(format!("menrva-canvas-info-unicode-{}-{tick}.procraft", std::process::id()));
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_file(&self.0);
            }
        }
        let _cleanup = Cleanup(path.clone());
        let imported_name = format!("  {}  ", "絵".repeat(300));
        let imported_author = format!("\u{a0}{}  ", "🦉".repeat(300));
        let doc = menrva_engine::document::Document::new(8, 8);
        fs::write(
            &path,
            menrva_engine::native::write(&menrva_engine::native::Export {
                document: &doc,
                pixels: &std::collections::HashMap::new(),
                composite: &[255; 8 * 8 * 4],
                thumbnail_png: &[],
                name: &imported_name,
                author: &imported_author,
                strokes: 0,
                tracked_seconds: 0.,
                seed: 51,
                time_lapse: None,
                reference: None,
                reference_picture: None,
                turns: 0,
            }),
        )
        .unwrap();
        let s = CanvasSession::open_package(path.to_string_lossy().into_owned()).expect("actual imported metadata");
        let open = || CanvasInfo::new(&s, None, (0, 0), menrva_core::TimeLapseSettings::default());
        let before = s.edits();
        assert_eq!(s.name(), imported_name);
        assert_eq!(s.artwork_info().author, imported_author);
        open().keep(&s);
        assert_eq!(s.edits(), before);
        assert_eq!(s.name(), imported_name);
        assert_eq!(s.artwork_info().author, imported_author);

        // An explicit title edit delegates the exact trim-first scalar limit.
        let name = format!("{}🦉", "a".repeat(255));
        let mut info = open();
        info.name = format!("  {name}x  ");
        info.keep(&s);
        assert_eq!(s.name(), name);
        assert_eq!(s.artwork_info().author, imported_author);

        // An author-only edit preserves the exact title and the trailing
        // space included in the first 256 scalars after trimming.
        let author = format!("{} ", "b".repeat(255));
        let mut info = open();
        info.author = format!("  {author}x  ");
        info.keep(&s);
        assert_eq!(s.artwork_info().author, author);
        assert_eq!(s.name(), name);
        let before = s.edits();
        open().keep(&s);
        assert_eq!(s.edits(), before);
        assert_eq!(s.artwork_info().author, author);
        let mut info = open();
        info.author = String::new();
        info.keep(&s);
        assert_eq!(s.artwork_info().author, "");
        assert_eq!(s.name(), name);
    }

    #[test]
    fn desktop_author_only_done_preserves_unreadable_or_recovered_signature_bytes() {
        use std::fs;

        let dir = std::env::temp_dir().join(format!("menrva-signature-owner-{}", std::process::id()));
        fs::create_dir(&dir).expect("isolated signature test directory");
        struct Cleanup(std::path::PathBuf);
        impl Drop for Cleanup {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let _cleanup = Cleanup(dir.clone());
        let path = dir.join("about/signature.json");
        let folder = dir.to_string_lossy().into_owned();
        let session = CanvasSession::new(8, 8);
        let open =
            || CanvasInfo::new(&session, Some(folder.clone()), (0, 0), menrva_core::TimeLapseSettings::default());

        // Opening a previously unsigned document and saving the author must
        // not create a signature or its containing directory.
        let mut info = open();
        info.author = "Author".into();
        assert!(matches!(info.done(&session), Some(Ended::Done(None))));
        assert!(!path.exists());
        assert_eq!(session.artwork_info().author, "Author");

        fs::create_dir(dir.join("about")).unwrap();
        let unreadable = b"not currently decodable";
        fs::write(&path, unreadable).unwrap();
        let mut info = open();
        assert!(info.signature.is_empty() && !info.signature_dirty);
        info.author = "Another author".into();
        info.keep(&session);
        assert_eq!(fs::read(&path).unwrap(), unreadable);

        // The bytes can become available while a draft is open. Preserve the
        // exact file (including its original encoding/whitespace).
        let authored = b"[[0.10, 0.20, 0.30, 0.40]]\n";
        fs::write(&path, authored).unwrap();
        info.keep(&session);
        assert_eq!(fs::read(&path).unwrap(), authored);
        let mut info = open();
        assert!(!info.signature.is_empty() && !info.signature_dirty);
        info.keep(&session);
        assert_eq!(fs::read(&path).unwrap(), authored);

        // Explicit edits remain writable; neither a no-op Done nor a
        // cancelled draft is permitted to replace the exact recovered file.
        info.start_signature_stroke(vec![0.5, 0.6]);
        assert!(info.extend_signature_stroke([0.7, 0.8]));
        drop(info);
        assert_eq!(fs::read(&path).unwrap(), authored);
        let mut info = open();
        info.clear_signature();
        info.keep(&session);
        assert_eq!(fs::read(&path).unwrap(), b"[]");
        assert!(!info.signature_dirty);
        info.start_signature_stroke(vec![0.5, 0.6]);
        assert!(info.extend_signature_stroke([0.7, 0.8]));
        let backup = dir.join("about/prior-signature.json");
        fs::rename(&path, &backup).unwrap();
        fs::create_dir(&path).unwrap();
        info.keep(&session);
        assert!(info.signature_dirty && info.take_failure().is_some());
        assert_eq!(fs::read(&backup).unwrap(), b"[]");
        fs::remove_dir(&path).unwrap();
        fs::rename(&backup, &path).unwrap();
        info.keep(&session);
        assert_eq!(read_signature(folder), vec![vec![0.5, 0.6, 0.7, 0.8]]);
        assert!(!info.signature_dirty);
    }

    fn text_at(shape: &Shape, words: &str) -> Option<Pos2> {
        match shape {
            Shape::Text(t) if t.galley.text() == words => Some(t.pos + t.galley.size() / 2.0),
            Shape::Vec(shapes) => shapes.iter().find_map(|s| text_at(s, words)),
            _ => None,
        }
    }

    #[test]
    fn native_profile_confirmation_names_actual_source_and_proposed_target_not_proof() {
        use egui::{Event, Key, Modifiers, PointerButton};
        use menrva_engine::profile::Profile;

        fn click(
            run: &mut impl FnMut(&mut CanvasInfo, Vec<Event>) -> (Option<Ended>, egui::FullOutput),
            info: &mut CanvasInfo,
            at: Pos2,
        ) -> (Option<Ended>, egui::FullOutput) {
            let press = |pressed| Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            assert!(run(info, vec![Event::PointerMoved(at)]).0.is_none());
            assert!(run(info, vec![press(true)]).0.is_none());
            run(info, vec![press(false)])
        }
        for (current, proposed, proof, answer) in [
            (Profile::Srgb, Profile::DisplayP3, menrva_engine::cmyk::NAME, Some("Assign")),
            (Profile::DisplayP3, Profile::Srgb, Profile::SrgbV4Appearance.name(), Some("Don't change")),
            (Profile::Srgb, Profile::DisplayP3, Profile::SrgbV4Preference.name(), None),
            // Same proof/proposed name is still independent.
            (Profile::DisplayP3, Profile::Srgb, Profile::Srgb.name(), Some("stale")),
            // Only the proof target changed: Done does not ask or assign.
            (Profile::Srgb, Profile::Srgb, Profile::DisplayP3.name(), Some("proof only")),
        ] {
            let session = CanvasSession::new(8, 8);
            assert!(session.set_new_profile(current.name().to_owned()));
            session.set_color(0.71, 0.29, 0.15);
            let colour = session.color();
            let mut info = CanvasInfo::new(&session, None, (200, 400), menrva_core::TimeLapseSettings::default());
            info.page = 3;
            info.proof_target = proof.to_owned();
            info.author = "Retained author".to_owned();
            let ctx = Context::default();
            crate::look::install_fonts(&ctx);
            let mut look = Look::default();
            let screen = Rect::from_min_size(Pos2::ZERO, vec2(1360., 830.));
            let done = pos2(screen.right() - 42.0, screen.top() + 42.5);
            let mut tick = 0;
            let mut run = |info: &mut CanvasInfo, events: Vec<Event>| {
                let mut ended = None;
                let mut output = ctx.clone().run_ui(
                    RawInput { screen_rect: Some(screen), time: Some(tick as f64 / 60.), events, ..Default::default() },
                    |ui| {
                        if let Some(answer) = info.show(ui.ctx(), &mut look, &session) {
                            ended = Some(answer);
                        }
                    },
                );
                tick += 1;
                output.textures_delta.clear();
                (ended, output)
            };
            run(&mut info, vec![]);
            let (_, output) = run(&mut info, vec![]);
            if proposed != current {
                let at =
                    output.shapes.iter().find_map(|s| text_at(&s.shape, proposed.name())).expect("actual profile row");
                assert!(click(&mut run, &mut info, at).0.is_none());
            }
            let (_, output) = run(&mut info, vec![]);
            assert_eq!(info.profile, proposed.name());
            assert_eq!(info.proof_target, proof);
            assert!(
                output
                    .shapes
                    .iter()
                    .any(|s| has_text(&s.shape, &format!("{}: {}", tr("Current color profile"), current.name())))
            );
            assert!(
                output
                    .shapes
                    .iter()
                    .any(|s| has_text(&s.shape, &format!("{}: {}", tr("Proposed artwork profile"), proposed.name())))
            );
            assert_eq!(session.profile(), current.name());
            assert_eq!(session.color(), colour);
            let (ended, _) = click(&mut run, &mut info, done);
            assert_eq!(session.artwork_info().author, "Retained author");
            if proposed == current {
                assert!(matches!(ended, Some(Ended::Done(None))));
                assert!(!info.asking.is_open() && info.pending_assignment.is_none());
                assert_eq!(session.profile(), current.name());
                continue;
            }
            assert!(ended.is_none() && info.asking.is_open());
            let warning = info.asking.asking().unwrap().message.clone();
            assert!(warning.contains(&format!("{}: {}", tr("Current color profile"), current.name())));
            assert!(warning.contains(&format!("{}: {}", tr("Proposed artwork profile"), proposed.name())));
            assert!(warning.contains(&format!("{}: {}", tr("Proof target (independent sample)"), proof)));
            assert!(warning.contains(tr("Assigning keeps artwork color numbers and changes their interpretation, including the time-lapse. It does not convert artwork pixels.")));
            // Later draft/diagnostic changes cannot substitute a different
            // target for the source and target named in the confirmation.
            info.profile = Profile::SrgbV4PreferenceDisplayClass.name().to_owned();
            info.proof_target = Profile::DisplayP3.name().to_owned();
            if answer == Some("stale") {
                assert!(session.set_new_profile(Profile::SrgbV4Appearance.name().to_owned()));
            }
            info.asking.reopen(); // actual modal fully settled; no wall-clock sleep
            let (_, output) = run(&mut info, vec![]);
            let ended = if let Some(button) = answer {
                let button = if button == "stale" { "Assign" } else { button };
                let at = output.shapes.iter().find_map(|s| text_at(&s.shape, tr(button))).expect("native modal button");
                click(&mut run, &mut info, at).0
            } else {
                run(
                    &mut info,
                    vec![Event::Key {
                        key: Key::Escape,
                        physical_key: Some(Key::Escape),
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::NONE,
                    }],
                )
                .0
            };
            assert!(info.pending_assignment.is_none() && !info.asking.is_open());
            if answer == Some("Assign") {
                let Some(Ended::Done(Some(target))) = ended else {
                    panic!("actual Assign should carry the named proposed profile")
                };
                assert_eq!(target, proposed.name());
                assert_eq!(session.profile(), current.name()); // only outer owner changes artwork
                assert_eq!(session.color(), colour);
                assert!(session.change_profile(target));
                assert_eq!(session.profile(), proposed.name());
            } else {
                assert!(matches!(ended, Some(Ended::Done(None))));
                if answer == Some("stale") {
                    assert_eq!(session.profile(), Profile::SrgbV4Appearance.name());
                    assert!(info.take_failure().is_some());
                } else {
                    assert_eq!(session.profile(), current.name());
                    assert_eq!(session.color(), colour);
                    assert!(info.take_failure().is_none());
                }
            }
        }
        eprintln!("NATIVE CANVAS INFO PROOF VS EXACT PROFILE ASSIGNMENT CONFIRMATION EXECUTED");
    }

    #[test]
    fn native_profile_proof_inspector_preserves_document_and_reports_conversion() {
        let session = CanvasSession::new(8, 8);
        assert!(session.set_new_profile("sRGB IEC61966-2.1".to_owned()));
        session.set_color(0.71, 0.29, 0.15);
        let profile = session.profile();
        let color = session.color();
        let edits = session.edits();
        let mut info = CanvasInfo::new(&session, None, (0, 0), menrva_core::TimeLapseSettings::default());
        info.proof_target = "Display P3".to_owned();
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let raw =
            RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(650.0, 700.0))), ..RawInput::default() };
        let mut output = ctx.run_ui(raw, |ui| info.proof_inspector(ui, &session));
        output.textures_delta.clear();
        assert!(output.shapes.iter().any(|s| has_text(&s.shape, tr("Converted target RGB"))));
        assert!(output.shapes.iter().any(|s| has_text(&s.shape, tr("Proof target (independent sample)"))));
        assert!(output.shapes.iter().any(|s| has_text(&s.shape, tr("Proposed artwork profile"))));
        assert!(output.shapes.iter().any(|s| has_text(
            &s.shape,
            tr("Hypothetical assignment to proof target (same RGB numbers; sRGB preview)")
        )));
        assert!(
            output.shapes.iter().any(|s| has_text(&s.shape, tr("Display ΔE00 (round-trip proxy, not gamut test)")))
        );
        assert_eq!(info.profile, profile);
        assert_eq!(session.profile(), profile);
        assert_eq!(session.color(), color);
        assert_eq!(session.edits(), edits);
        // Native proof target being nonexistent is an explicit unavailable
        // diagnostic, not an accidental assignment or identity conversion.
        info.proof_target = "missing proof profile".to_owned();
        let mut output = ctx.run_ui(RawInput::default(), |ui| info.proof_inspector(ui, &session));
        output.textures_delta.clear();
        assert!(output.shapes.iter().any(|s| has_text(&s.shape, tr("Profile transform unavailable"))));
        assert_eq!(session.profile(), profile);
        assert_eq!(session.color(), color);
        assert_eq!(session.edits(), edits);
    }
}
