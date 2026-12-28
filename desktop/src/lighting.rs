//! The Lighting Studio over a model, as the Android app's (ui/LightingStudioUi.kt): its bar
//! (Cancel, Add Light, Environment and Done), the model on its floor among its lights, seen through
//! the studio's camera, which a drag takes round the model and the wheel nearer; a light's cube is
//! dragged across the view, and clicked, its settings show. The Environment popover: whether the
//! environment shows, the exposure, and which environment lights the model. Also the environments
//! themselves (our own panoramas, bundled with the Android app) a model is lit by.

mod diagnostic;

use menrva_core::tr;

use crate::scroll::ScrollArea;
use egui::{Align2, Color32, Id, Order, Pos2, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use menrva_core::{CanvasSession, DesktopModelLightOwner, ModelLight};

use crate::icons::{self, Icon};
use crate::look::{Look, Weight, argb, dragged_by, pc, text};
use crate::panel::{self, PANEL_TITLE};

const STUDIO_BAR: u32 = 0xFF26292A;
const STUDIO_TITLE: u32 = 0xFFD8D8D8;
const PILL_FILL: u32 = 0xFF1D2021;
const PILL_EDGE: u32 = 0xFF3B3E3F;
const PILL_LIT: u32 = 0xFF474747;
const PILL_INK: u32 = 0xFFC1C1C1;
const DONE_BLUE: u32 = 0xFF0190FF;
const POPOVER_FILL: u32 = 0xFF282A2D;
const GROUP_FILL: u32 = 0xFF232528;
const ROW_LINE: u32 = 0xFF2C2E31;
const LABEL_INK: u32 = 0xFFB7B7B7;
const DIM_INK: u32 = 0xFF8A8D8E;
const SETTINGS_FILL: u32 = 0xFF29292B;
const SETTINGS_GROUP: u32 = 0xFF222427;
const SATURATION_START: u32 = 0xFF808080;
/// The hue bar's colours, evenly spaced along it (as the lights take them).
const HUE_STOPS: [u32; 8] =
    [0xFFFF0000, 0xFFFF6E00, 0xFFFFDC00, 0xFF35FF00, 0xFF00FFEC, 0xFF0034FF, 0xFFAA00FF, 0xFFFF0000];
const BAR_HEIGHT: f32 = 85.0;
/// How bright the light can be taken: Min to Max on the exposure slider.
const MOST_EXPOSURE: f32 = 5.0;
/// Light Settings' size, its arrow included.
const SETTINGS_SIZE: (f32, f32) = (280.0, 347.0);
const SETTINGS_BODY_HEIGHT: f32 = SETTINGS_SIZE.1 - panel::ARROW_HEIGHT;

/// The actual panel, body and arrow share a bounded position. Prefer the
/// original whole-above placement, then whole-below, otherwise use the side
/// with more room. On a very short view, a bounded overlap with its light is
/// better than a scroll viewport too short for an action.
#[derive(Clone, Copy, Debug)]
struct LightSettingsPlace {
    rect: Rect,
    above: bool,
    arrow_x: f32,
}

fn light_settings_place(screen: Rect, [x, y, reach]: [f32; 3]) -> Option<LightSettingsPlace> {
    if !x.is_finite() || !y.is_finite() || !reach.is_finite() {
        return None;
    }
    let room = Rect::from_min_max(
        pos2(screen.left() + 12.0, screen.top() + BAR_HEIGHT + 8.0),
        pos2(screen.right() - 12.0, screen.bottom() - 12.0),
    );
    // Below this width even the two slider ends and their knob would not fit.
    if room.width() < 80.0 || room.height() <= panel::ARROW_HEIGHT {
        return None;
    }
    let above_tip = (y - reach.max(0.0)).clamp(room.top(), room.bottom());
    let below_tip = (y + reach.max(0.0)).clamp(room.top(), room.bottom());
    let above_room = above_tip - room.top();
    let below_room = room.bottom() - below_tip;
    let above = above_room >= SETTINGS_SIZE.1 || (below_room < SETTINGS_SIZE.1 && above_room > below_room);
    let available = if above { above_room } else { below_room };
    let minimum = (120.0 + panel::ARROW_HEIGHT).min(room.height());
    let h = available.max(minimum).min(SETTINGS_SIZE.1);
    let w = room.width().min(SETTINGS_SIZE.0);
    let left = (x - w / 2.0).clamp(room.left(), room.right() - w);
    let top = (if above { above_tip - h } else { below_tip }).clamp(room.top(), room.bottom() - h);
    let rect = Rect::from_min_size(pos2(left, top), vec2(w, h));
    let margin = 28.0_f32.min(w / 2.0);
    Some(LightSettingsPlace { rect, above, arrow_x: (x - left).clamp(margin, w - margin) })
}

#[cfg(test)]
#[derive(Clone, Copy)]
struct LightSettingsGeometry {
    rect: Rect,
    viewport: Rect,
    offset: f32,
    rows: [Rect; 2],
    hits: [Option<Rect>; 2],
}
/// How far a press moves before it is a drag rather than a click (points).
const SLOP: f32 = 8.0;

/// The environment a model is lit by unless another was chosen.
pub const DEFAULT_ENVIRONMENT: &str = "mountain";

macro_rules! environment {
    ($label:expr, $asset:literal, $icon:path) => {
        (
            $label,
            $asset,
            &$icon,
            include_bytes!(concat!("../../android/app/src/main/assets/environments/", $asset, ".hdr")) as &[u8],
        )
    };
}

/// The environments as the studio lists them: their names, assets, pictures and panoramas.
const ENVIRONMENTS: [(&str, &str, &Icon, &[u8]); 11] = [
    environment!(menrva_core::message!("Studio"), "studio", icons::ENV_STUDIO),
    environment!(menrva_core::message!("Coast"), "coast", icons::ENV_COAST),
    environment!(menrva_core::message!("Auditorium"), "auditorium", icons::ENV_AUDITORIUM),
    environment!(menrva_core::message!("City"), "city", icons::ENV_CITY),
    environment!(menrva_core::message!("Nightlife"), "nightlife", icons::ENV_NIGHTLIFE),
    environment!(menrva_core::message!("Portside"), "portside", icons::ENV_PORTSIDE),
    environment!(menrva_core::message!("Industrial"), "industrial", icons::ENV_INDUSTRIAL),
    environment!(menrva_core::message!("Sunrise"), "sunrise", icons::ENV_SUNRISE),
    environment!(menrva_core::message!("Beach"), "beach", icons::ENV_BEACH),
    environment!(menrva_core::message!("Mountain"), "mountain", icons::ENV_MOUNTAIN),
    environment!(menrva_core::message!("Daytime"), "daytime", icons::ENV_DAYTIME),
];

/// Lights the model by environment `name`; false if there's no such one.
pub fn choose_environment(session: &CanvasSession, name: &str) -> bool {
    let Some((_, asset, _, hdr)) = ENVIRONMENTS.iter().find(|e| e.1 == name) else { return false };
    session.set_model_environment((*asset).to_owned(), hdr.to_vec())
}

/// A model just opened: lit by the environment it was last lit by, else the default.
pub fn light_model(session: &CanvasSession) {
    let name = session.model_environment().filter(|n| ENVIRONMENTS.iter().any(|e| e.1 == n));
    choose_environment(session, name.as_deref().unwrap_or(DEFAULT_ENVIRONMENT));
}

/// The lighting as the studio found it, put back by Cancel.
struct Kept {
    environment: String,
    exposure: f32,
    shown: bool,
    lights: Vec<ModelLight>,
}

/// A press in the view: the light it grabbed (none: the camera turns), where it last was and how
/// far it has gone.
struct Press {
    grabbed: Option<DesktopModelLightOwner>,
    start: Pos2,
    last: Pos2,
    travelled: f32,
}

impl Press {
    fn new(grabbed: Option<DesktopModelLightOwner>, start: Pos2) -> Self {
        Self { grabbed, start, last: start, travelled: 0.0 }
    }

    /// Nothing moves while this is still a click. Crossing the threshold owes
    /// the complete displacement since the press, not only this input event.
    /// Later events carry only their increment. Travel remains path length:
    /// moving away and back can still turn a click into a drag.
    fn advance(&mut self, at: Pos2) -> Option<egui::Vec2> {
        let d = at - self.last;
        self.last = at;
        let before = self.travelled;
        self.travelled += d.x.abs() + d.y.abs();
        if self.travelled <= SLOP {
            return None;
        }
        let moved = if before <= SLOP { at - self.start } else { d };
        (moved != egui::Vec2::ZERO).then_some(moved)
    }

    fn move_to(&mut self, session: &CanvasSession, at: Pos2, ppp: f32) -> bool {
        let movement = self.advance(at);
        if let Some(owner) = self.grabbed.as_mut() {
            // Even a below-slop click/release must retain the original
            // list owner; do not retarget it to the occupant of that index.
            if let Some(d) = movement {
                session.desktop_move_model_light(owner, d.x * ppp, d.y * ppp)
            } else {
                session.desktop_model_light_owner_is_current(owner)
            }
        } else {
            if let Some(d) = movement {
                session.studio_turn(d.x * ppp, d.y * ppp);
            }
            true
        }
    }
}

/// Ordered positions, including a release's own endpoint. Do not collapse
/// several input events into the final position of a repaint.
enum StudioPointer {
    Start(Pos2),
    Move(Pos2),
    End(Pos2),
    Cancel,
}

impl StudioPointer {
    fn event(event: &egui::Event) -> Option<Self> {
        match *event {
            egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, .. } => {
                Some(if pressed { Self::Start(pos) } else { Self::End(pos) })
            }
            egui::Event::PointerMoved(pos) => Some(Self::Move(pos)),
            egui::Event::PointerGone | egui::Event::WindowFocused(false) => Some(Self::Cancel),
            _ => None,
        }
    }
}

#[derive(Default)]
pub struct LightingStudio {
    pub open: bool,
    environment_open: bool,
    /// The exact light visit whose settings are showing.
    light_open: Option<DesktopModelLightOwner>,
    /// Only the same open light keeps a scroll position; a new visit starts at the title.
    settings_owner: Option<u32>,
    #[cfg(test)]
    settings_geometry: Option<LightSettingsGeometry>,
    kept: Option<Kept>,
    press: Option<Press>,
    /// A slider held: which, and where the pointer was across it last frame (points).
    held: Option<(Id, f32)>,
}

/// The hue bar's colour at `t` along it (0 to 1).
fn hue_colour(t: f32) -> Color32 {
    let at = t.clamp(0.0, 1.0) * (HUE_STOPS.len() - 1) as f32;
    let i = (at as usize).min(HUE_STOPS.len() - 2);
    let (a, b) = (HUE_STOPS.get(i).copied().unwrap_or(0xFFFFFFFF), HUE_STOPS.get(i + 1).copied().unwrap_or(0xFFFFFFFF));
    crate::look::mix(argb(a), argb(b), at - i as f32)
}

/// A share as a light's sliders show it: None, a percentage, or Max.
fn level(v: f32) -> String {
    if v <= 0.0 {
        tr("None").into()
    } else if v >= 1.0 {
        tr("Max").into()
    } else {
        format!("{}%", (v * 100.0).round())
    }
}

impl LightingStudio {
    /// Opens the studio over the model (not while its 2D texture shows).
    pub fn begin(&mut self, session: &CanvasSession) {
        if session.model_info().is_none() || session.model_flat() {
            return;
        }
        self.kept = Some(Kept {
            environment: session.model_environment().unwrap_or_else(|| DEFAULT_ENVIRONMENT.to_owned()),
            exposure: session.model_exposure(),
            shown: session.model_environment_shown(),
            lights: session.model_lights(),
        });
        session.set_lighting_studio(true);
        self.open = true;
        self.environment_open = false;
        self.light_open = None;
        self.settings_owner = None;
        self.press = None;
        self.held = None;
    }

    /// Leaves the studio, keeping what was changed or (`keep` false) putting the lighting back.
    fn close(&mut self, session: &CanvasSession, keep: bool) {
        if let (false, Some(kept)) = (keep, self.kept.take()) {
            if session.model_environment().as_deref() != Some(kept.environment.as_str()) {
                choose_environment(session, &kept.environment);
            }
            session.set_model_exposure(kept.exposure);
            session.set_model_environment_shown(kept.shown);
            session.set_model_lights(kept.lights);
            session.put_back_light_turn();
        }
        session.set_lighting_studio(false);
        self.kept = None;
        self.open = false;
    }

    /// Another artwork is shown.
    pub fn forget(&mut self) {
        *self = LightingStudio::default();
    }

    /// The studio, while open; a notice to show, if any.
    pub fn show(&mut self, ctx: &egui::Context, look: &mut Look, session: &CanvasSession) -> Option<&'static str> {
        if !self.open {
            return None;
        }
        let screen = ctx.content_rect();
        let ppp = ctx.pixels_per_point();
        #[cfg(test)]
        {
            self.settings_geometry = None;
        }
        let mut said = None;
        // the view: a press with a popover open only closes it
        egui::Area::new(Id::unique("lighting studio view"))
            .fixed_pos(screen.min)
            .order(Order::Middle)
            .fade_in(false)
            .show(ctx, |ui| {
                let response = ui.allocate_rect(screen, Sense::click_and_drag());
                let ours = |p: Pos2| ui.ctx().layer_id_at(p) == Some(ui.layer_id());
                if ctx.current_pass_index() == 0 {
                    let held = self.press.is_some();
                    let (events, down, focused) = ui.input(|i| {
                        let starts = i.events.iter().any(|e| {
                            matches!(
                                e,
                                egui::Event::PointerButton { button: egui::PointerButton::Primary, pressed: true, .. }
                            )
                        });
                        let events = if held || starts {
                            i.events.iter().filter_map(StudioPointer::event).collect::<Vec<_>>()
                        } else {
                            Vec::new()
                        };
                        (events, i.pointer.primary_down(), i.focused)
                    });
                    if focused {
                        for event in events {
                            match event {
                                StudioPointer::Start(p) => {
                                    self.press = None;
                                    if ours(p) {
                                        if self.environment_open || self.light_open.is_some() {
                                            self.environment_open = false;
                                            self.light_open = None;
                                        } else {
                                            let grabbed = session.desktop_model_light_grab_at(p.x * ppp, p.y * ppp);
                                            self.press = Some(Press::new(grabbed, p));
                                        }
                                    }
                                }
                                StudioPointer::Move(p) => {
                                    if self.press.as_mut().is_some_and(|press| !press.move_to(session, p, ppp)) {
                                        self.press = None;
                                    }
                                }
                                StudioPointer::End(p) => {
                                    if let Some(mut press) = self.press.take() {
                                        // The last coordinate may have arrived only on release.
                                        if press.move_to(session, p, ppp) && press.travelled <= SLOP {
                                            // A new visit can reuse the very same index and widget IDs.
                                            self.settings_owner = None;
                                            self.held = None;
                                            self.light_open = press.grabbed;
                                        }
                                    }
                                }
                                StudioPointer::Cancel => self.press = None,
                            }
                        }
                    }
                    if !down || !focused {
                        self.press = None;
                    }
                }
                // the wheel takes the camera nearer or farther
                let (scroll, at) = ui.input(|i| (i.smooth_scroll_delta.y, i.pointer.hover_pos()));
                if scroll != 0.0 && response.contains_pointer() && at.is_some_and(ours) {
                    session.studio_zoom((scroll * 0.003).exp());
                }
            });
        egui::Area::new(Id::unique("lighting studio bar"))
            .fixed_pos(screen.min)
            .order(Order::Foreground)
            .fade_in(false)
            .show(ctx, |ui| {
                let bar = Rect::from_min_size(screen.min, vec2(screen.width(), BAR_HEIGHT));
                if ui.allocate_rect(bar, Sense::click()).clicked() {
                    self.environment_open = false;
                }
                ui.painter().rect_filled(bar, 0, argb(STUDIO_BAR));
                text(
                    ui.painter(),
                    bar.min + vec2(32.0, 27.0),
                    Align2::LEFT_TOP,
                    tr("Lighting Studio"),
                    20.0,
                    Weight::Bold,
                    argb(STUDIO_TITLE),
                );
                let done = Rect::from_min_size(pos2(bar.right() - 20.0 - 44.0, bar.top() + 21.0), vec2(44.0, 45.0));
                ui.painter().rect_filled(done, 22, argb(DONE_BLUE));
                look.icon(ui, &icons::DONE_TICK, done.center(), 40.0, Color32::WHITE);
                let pill = Rect::from_min_size(pos2(done.left() - 13.0 - 278.0, bar.top() + 21.0), vec2(278.0, 43.0));
                ui.painter().rect_filled(pill, 21.5, argb(PILL_FILL));
                ui.painter().rect_stroke(pill, 21.5, Stroke::new(1.0, argb(PILL_EDGE)), egui::StrokeKind::Inside);
                let mut x = pill.left();
                use menrva_core::message;
                for (label, width) in
                    [(message!("Cancel"), 73.0), (message!("Add Light"), 92.0), (message!("Environment"), 113.0)]
                {
                    let cell = Rect::from_min_size(pos2(x, pill.top()), vec2(width, 43.0));
                    x += width;
                    if label == "Environment" && self.environment_open {
                        ui.painter().rect_filled(cell.shrink(2.0), 19.5, argb(PILL_LIT));
                    }
                    text(
                        ui.painter(),
                        cell.center(),
                        Align2::CENTER_CENTER,
                        tr(label),
                        17.0,
                        Weight::Regular,
                        argb(PILL_INK),
                    );
                    if ui.interact(cell, ui.scope_id().with(("studio pill", label)), Sense::click()).clicked() {
                        match label {
                            "Cancel" => self.close(session, false),
                            "Add Light" => {
                                self.environment_open = false;
                                self.light_open = None;
                                if !session.add_model_light() {
                                    said = Some(tr("A model can have four lights at most."));
                                }
                            }
                            _ => self.environment_open = !self.environment_open,
                        }
                    }
                }
                if ui.interact(done, ui.scope_id().with("studio done"), Sense::click()).clicked() {
                    self.close(session, true);
                }
            });
        if !self.open {
            return said;
        }
        if self.environment_open {
            self.environment_popover(ctx, look, session, screen);
        }
        if let Some(mut owner) = self.light_open.take() {
            if let Some((light, at)) = session.desktop_model_light_settings(&owner) {
                let at = at.map(|v| v / ppp);
                let (notice, keep) = self.light_settings(ctx, look, session, &mut owner, light, at, screen);
                if let Some(s) = notice {
                    said = Some(s);
                }
                if keep {
                    self.light_open = Some(owner);
                }
            }
        }
        if crate::ui::escape(ctx) {
            if self.light_open.is_some() {
                self.light_open = None;
            } else if self.environment_open {
                self.environment_open = false;
            } else {
                self.close(session, false);
            }
        }
        if self.light_open.is_none() && self.settings_owner.take().is_some() {
            // A stale settings visit cannot pass a held slider into another
            // light's newly opened settings (the widget IDs are reused).
            self.held = None;
        }
        said
    }

    /// The Environment popover: Show Environment, Exposure, and the environments, the one lighting
    /// the model blue.
    fn environment_popover(&mut self, ctx: &egui::Context, look: &mut Look, session: &CanvasSession, screen: Rect) {
        let width = 350.0;
        let tall =
            (8.0_f32 + 40.0 + 13.0 + 44.0 + 10.0 + 84.0 + 12.0 + 44.0 * 11.0 + 10.0 + 12.0).min(screen.height() - 97.0);
        let rect =
            Rect::from_min_size(pos2(screen.right() - 12.0 - width, screen.top() + BAR_HEIGHT), vec2(width, tall));
        egui::Area::new(Id::unique("studio environment"))
            .fixed_pos(rect.min)
            .order(Order::Foreground)
            .fade_in(false)
            .show(ctx, |ui| {
                ui.allocate_rect(rect, Sense::click());
                let shadow = egui::epaint::Shadow {
                    offset: [0, 0],
                    blur: panel::POPOVER_SHADOW_RADIUS as u8,
                    spread: 0,
                    color: argb(panel::POPOVER_SHADOW),
                };
                ui.painter().add(shadow.as_shape(rect, panel::POPOVER_CORNER));
                ui.painter().rect_filled(rect, panel::POPOVER_CORNER, argb(POPOVER_FILL));
                text(
                    ui.painter(),
                    rect.min + vec2(26.0, 8.0 + 20.0),
                    Align2::LEFT_CENTER,
                    tr("Environment"),
                    24.0,
                    Weight::Bold,
                    argb(PANEL_TITLE),
                );
                let (x0, x1) = (rect.left() + 10.0, rect.right() - 10.0);
                let mut y = rect.top() + 8.0 + 40.0 + 13.0;
                // Show Environment
                let row = Rect::from_min_max(pos2(x0, y), pos2(x1, y + 44.0));
                ui.painter().rect_filled(row, 14, argb(GROUP_FILL));
                text(
                    ui.painter(),
                    pos2(row.left() + 16.0, row.center().y),
                    Align2::LEFT_CENTER,
                    tr("Show Environment"),
                    17.0,
                    Weight::Regular,
                    argb(LABEL_INK),
                );
                let shown = session.model_environment_shown();
                crate::transform::switch(
                    ui,
                    pos2(row.right() - 8.0 - 63.0, row.center().y - 14.0),
                    shown,
                    "show environment",
                );
                if ui.interact(row, ui.scope_id().with("show environment"), Sense::click()).clicked() {
                    session.set_model_environment_shown(!shown);
                }
                y += 44.0 + 10.0;
                // Exposure
                let exposure = Rect::from_min_max(pos2(x0, y), pos2(x1, y + 84.0));
                exposure_slider(ui, session, exposure, &mut self.held);
                y += 84.0 + 12.0;
                // the environments
                let list = Rect::from_min_max(pos2(x0, y), pos2(x1, rect.bottom() - 12.0));
                let mut child = ui.new_child(UiBuilder::new().max_rect(list));
                ScrollArea::vertical().id_salt("environments").show(&mut child, |ui| {
                    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                    let _ = diagnostic::show(ui, session);
                    let chosen = session.model_environment();
                    let n = ENVIRONMENTS.len();
                    let (whole, _) =
                        ui.allocate_exact_size(vec2(list.width(), 44.0 * n as f32 + (n - 1) as f32), Sense::hover());
                    ui.painter().rect_filled(whole, 14, argb(GROUP_FILL));
                    for (i, (label, asset, icon, _)) in ENVIRONMENTS.iter().enumerate() {
                        let cell = Rect::from_min_size(
                            pos2(whole.left(), whole.top() + 45.0 * i as f32),
                            vec2(whole.width(), 44.0),
                        );
                        if i > 0 {
                            let line =
                                Rect::from_min_size(pos2(cell.left(), cell.top() - 1.0), vec2(cell.width(), 1.0));
                            ui.painter().rect_filled(line, 0, argb(ROW_LINE));
                        }
                        let on = chosen.as_deref() == Some(*asset);
                        if on {
                            let corners = egui::CornerRadius {
                                nw: if i == 0 { 14 } else { 0 },
                                ne: if i == 0 { 14 } else { 0 },
                                sw: if i == n - 1 { 14 } else { 0 },
                                se: if i == n - 1 { 14 } else { 0 },
                            };
                            ui.painter().rect_filled(cell, corners, argb(pc::ACCENT));
                        }
                        let ink = if on { Color32::WHITE } else { argb(LABEL_INK) };
                        text(
                            ui.painter(),
                            pos2(cell.left() + 11.0, cell.center().y),
                            Align2::LEFT_CENTER,
                            tr(label),
                            16.0,
                            Weight::Regular,
                            ink,
                        );
                        look.icon(ui, icon, pos2(cell.right() - 16.0 - 10.0, cell.center().y), 20.0, Color32::WHITE);
                        if !on && ui.interact(cell, ui.scope_id().with(("environment", i)), Sense::click()).clicked() {
                            choose_environment(session, asset);
                        }
                    }
                });
            });
    }

    /// Light Settings, pointing at light `index` (its middle and how far its cube reaches, `at`)
    /// from above it (below it when there's no room): its hue, how much of that colour it has,
    /// how strong it is; Delete and Duplicate. A notice to show, if any.
    #[allow(clippy::too_many_arguments)]
    fn light_settings(
        &mut self,
        ctx: &egui::Context,
        look: &mut Look,
        session: &CanvasSession,
        owner: &mut DesktopModelLightOwner,
        light: ModelLight,
        at: [f32; 3],
        screen: Rect,
    ) -> (Option<&'static str>, bool) {
        let Some(LightSettingsPlace { rect, above, arrow_x }) = light_settings_place(screen, at) else {
            return (None, true);
        };
        let index = owner.index();
        let reset = self.settings_owner != Some(index);
        self.settings_owner = Some(index);
        let mut said = None;
        let mut keep = true;
        #[cfg(test)]
        let (mut action_rows, mut action_hits) = ([Rect::NOTHING; 2], [None; 2]);
        egui::Area::new(Id::unique("light settings"))
            .fixed_pos(rect.min)
            // Placement and clipping below are already exact. The Area must not
            // independently move the old-sized panel on a resize or scale change.
            .constrain(false)
            .order(Order::Foreground)
            .fade_in(false)
            .show(ctx, |ui| {
                ui.allocate_rect(rect, Sense::click());
                let corner =
                    panel::POPOVER_CORNER.min(rect.width() / 2.0).min((rect.height() - panel::ARROW_HEIGHT) / 2.0);
                let body = panel::solid_frame(ui, look, "light settings", rect, arrow_x, above, corner, SETTINGS_FILL);
                let mut child = ui.new_child(UiBuilder::new().max_rect(body));
                child.set_clip_rect(child.clip_rect().intersect(body));
                let mut paint_rows = |ui: &mut Ui, body: Rect| {
                    text(
                        ui.painter(),
                        body.min + vec2(16.0, 5.0 + 20.0),
                        Align2::LEFT_CENTER,
                        tr("Light Settings"),
                        24.0,
                        Weight::Bold,
                        argb(PANEL_TITLE),
                    );
                    let (x0, x1) = (body.left() + 10.0, body.right() - 10.0);
                    let group = Rect::from_min_max(
                        pos2(x0, body.top() + 5.0 + 40.0 + 10.0),
                        pos2(x1, body.top() + 5.0 + 40.0 + 10.0 + 5.0 + 56.0 * 3.0 + 5.0),
                    );
                    ui.painter().rect_filled(group, 14, argb(SETTINGS_GROUP));
                    let hue = hue_colour(light.hue);
                    let degrees = if light.hue >= 1.0 { 360.0 } else { egui::ecolor::Hsva::from(hue).h * 360.0 };
                    let rows: [(&str, String, f32, [Color32; 2], Color32); 3] = [
                        (
                            tr("Hue"),
                            if light.saturation <= 0.0 { tr("None").into() } else { format!("{}°", degrees.round()) },
                            light.hue,
                            [Color32::TRANSPARENT; 2],
                            hue,
                        ),
                        (
                            tr("Saturation"),
                            level(light.saturation),
                            light.saturation,
                            [argb(SATURATION_START), hue],
                            crate::look::mix(argb(SATURATION_START), hue, light.saturation),
                        ),
                        (
                            tr("Intensity"),
                            level(light.intensity),
                            light.intensity,
                            [Color32::BLACK, Color32::WHITE],
                            Color32::from_gray((light.intensity.clamp(0.0, 1.0) * 255.0) as u8),
                        ),
                    ];
                    for (k, (label, shown, value, ends, knob)) in rows.into_iter().enumerate() {
                        let row = Rect::from_min_size(
                            pos2(group.left(), group.top() + 5.0 + 56.0 * k as f32),
                            vec2(group.width(), 56.0),
                        );
                        text(
                            ui.painter(),
                            row.min + vec2(16.0, 6.0),
                            Align2::LEFT_TOP,
                            label,
                            17.0,
                            Weight::Regular,
                            argb(DIM_INK),
                        );
                        text(
                            ui.painter(),
                            pos2(row.right() - 16.0, row.top() + 6.0),
                            Align2::RIGHT_TOP,
                            &shown,
                            17.0,
                            Weight::Regular,
                            Color32::WHITE,
                        );
                        let slider = Rect::from_min_max(pos2(row.left(), row.bottom() - 24.0), row.max);
                        let track_end = 14.0_f32.min(slider.width() / 3.0);
                        let track = Rect::from_min_max(
                            pos2(slider.left() + track_end, slider.center().y - 1.5),
                            pos2(slider.right() - track_end, slider.center().y + 1.5),
                        );
                        if k == 0 {
                            // the hue bar, its colours in turn
                            let n = HUE_STOPS.len() - 1;
                            for s in 0..n {
                                let a = track.left() + track.width() * s as f32 / n as f32;
                                let b = track.left() + track.width() * (s + 1) as f32 / n as f32;
                                let part = Rect::from_min_max(pos2(a, track.top()), pos2(b, track.bottom()));
                                let (ca, cb) = (
                                    argb(HUE_STOPS.get(s).copied().unwrap_or(0)),
                                    argb(HUE_STOPS.get(s + 1).copied().unwrap_or(0)),
                                );
                                gradient(ui, part, ca, cb);
                            }
                        } else {
                            gradient(ui, track, ends[0], ends[1]);
                        }
                        let ends_in = 18.5_f32.min(slider.width() / 3.0);
                        let kx = slider.left() + ends_in + (slider.width() - 2.0 * ends_in) * value.clamp(0.0, 1.0);
                        ui.painter().rect_filled(
                            Rect::from_center_size(pos2(kx, slider.center().y), vec2(16.0, 10.0)),
                            5.0,
                            knob,
                        );
                        let hit = slider.intersect(ui.clip_rect());
                        let slider_id = ui.scope_id().with(("light slider", label));
                        let by = if hit.is_positive() {
                            let response = ui.interact(hit, slider_id, Sense::click_and_drag());
                            dragged_by(&mut self.held, &response)
                        } else {
                            if self.held.is_some_and(|(id, _)| id == slider_id) {
                                self.held = None;
                            }
                            0.0
                        };
                        if by != 0.0 && keep {
                            let moved = by / (slider.width() - 2.0 * ends_in).max(1.0);
                            let v = (value + moved).clamp(0.0, 1.0);
                            let changed = match k {
                                0 => ModelLight { hue: v, ..light },
                                1 => ModelLight { saturation: v, ..light },
                                _ => ModelLight { intensity: v, ..light },
                            };
                            if !session.desktop_set_model_light(owner, changed) {
                                keep = false;
                                self.held = None;
                            }
                        }
                    }
                    let actions =
                        Rect::from_min_max(pos2(x0, group.bottom() + 10.0), pos2(x1, group.bottom() + 10.0 + 89.0));
                    ui.painter().rect_filled(actions, 14, argb(SETTINGS_GROUP));
                    let line =
                        Rect::from_min_size(pos2(actions.left(), actions.top() + 44.0), vec2(actions.width(), 1.0));
                    ui.painter().rect_filled(line, 0, argb(ROW_LINE));
                    for (k, label) in ["Delete", "Duplicate"].into_iter().enumerate() {
                        let row = Rect::from_min_size(
                            pos2(actions.left(), actions.top() + 45.0 * k as f32),
                            vec2(actions.width(), 44.0),
                        );
                        text(
                            ui.painter(),
                            pos2(row.left() + 16.0, row.center().y),
                            Align2::LEFT_CENTER,
                            label,
                            17.0,
                            Weight::Regular,
                            argb(LABEL_INK),
                        );
                        // Painting inherits the same clip; entirely offscreen rows have no
                        // interaction rect at all, and partially scrolled rows only their visible part.
                        let hit = row.intersect(ui.clip_rect());
                        #[cfg(test)]
                        {
                            action_rows[k] = row;
                        }
                        if hit.is_positive() {
                            let response =
                                ui.interact(hit, ui.scope_id().with(("light action", label)), Sense::click());
                            #[cfg(test)]
                            {
                                action_hits[k] = Some(response.interact_rect);
                            }
                            if response.clicked() && keep {
                                if k == 0 {
                                    session.desktop_delete_model_light(owner);
                                } else if session.desktop_duplicate_model_light(owner) == Some(false) {
                                    said = Some(tr("A model can have four lights at most."));
                                }
                                keep = false;
                            }
                        }
                    }
                };
                let (_viewport, _offset) = if body.height() < SETTINGS_BODY_HEIGHT - 0.01 {
                    let mut scroll = ScrollArea::vertical()
                        .id_salt(("light settings rows", index)) // i18n: literal (internal scroll owner)
                        .auto_shrink([false, false])
                        .min_scrolled_height(0.0)
                        .scroll_child_drags(true);
                    if reset {
                        scroll = scroll.vertical_scroll_offset(0.0);
                    }
                    let result = scroll.show(&mut child, |ui| {
                        let (content, _) = ui.allocate_exact_size(
                            vec2(ui.available_width().max(1.0), SETTINGS_BODY_HEIGHT),
                            Sense::hover(),
                        );
                        paint_rows(ui, content);
                    });
                    (result.inner_rect, result.state.clamped_offset().y)
                } else {
                    // The ordinary whole-height panel keeps its original coordinates.
                    paint_rows(&mut child, body);
                    (body, 0.0)
                };
                drop(paint_rows);
                #[cfg(test)]
                {
                    self.settings_geometry = Some(LightSettingsGeometry {
                        rect,
                        viewport: _viewport,
                        offset: _offset,
                        rows: action_rows,
                        hits: action_hits,
                    });
                }
            });
        (said, keep)
    }
}

/// A bar across `rect` from colour `a` on its left to `b` on its right.
fn gradient(ui: &Ui, rect: Rect, a: Color32, b: Color32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), a);
    mesh.colored_vertex(rect.right_top(), b);
    mesh.colored_vertex(rect.right_bottom(), b);
    mesh.colored_vertex(rect.left_bottom(), a);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(egui::Shape::mesh(mesh));
}

/// Exposure, from Min (none) to Max (5 times), in `rect`: its value on the right and a
/// black-to-white track whose knob is filled with the grey the exposure makes (white from 100%
/// up). Dragging moves it by as far as the pointer goes.
fn exposure_slider(ui: &Ui, session: &CanvasSession, rect: Rect, held: &mut Option<(Id, f32)>) {
    let value = session.model_exposure();
    let shown = if value <= 0.0 {
        tr("Min").to_owned()
    } else if value >= MOST_EXPOSURE {
        tr("Max").to_owned()
    } else {
        format!("{}%", (value * 100.0).round())
    };
    ui.painter().rect_filled(rect, 14, argb(GROUP_FILL));
    text(
        ui.painter(),
        rect.min + vec2(16.0, 19.0),
        Align2::LEFT_TOP,
        tr("Exposure"),
        17.0,
        Weight::Regular,
        argb(DIM_INK),
    );
    text(
        ui.painter(),
        pos2(rect.right() - 16.0, rect.top() + 19.0),
        Align2::RIGHT_TOP,
        &shown,
        17.0,
        Weight::Regular,
        Color32::WHITE,
    );
    let slider =
        Rect::from_min_max(pos2(rect.left(), rect.bottom() - 13.0 - 30.0), pos2(rect.right(), rect.bottom() - 13.0));
    let y = slider.center().y;
    let track = Rect::from_min_max(pos2(slider.left() + 16.0, y - 1.0), pos2(slider.right() - 16.0, y + 1.0));
    gradient(ui, track, Color32::BLACK, Color32::WHITE);
    let ends = 18.5;
    let x = slider.left() + ends + (slider.width() - 2.0 * ends) * (value / MOST_EXPOSURE).clamp(0.0, 1.0);
    let grey = Color32::from_gray((value.clamp(0.0, 1.0) * 255.0) as u8);
    ui.painter().rect_filled(Rect::from_center_size(pos2(x, y), vec2(16.0, 9.0)), 4.5, grey);
    let response = ui.interact(slider, ui.scope_id().with("exposure"), Sense::click_and_drag());
    let by = dragged_by(held, &response);
    if by != 0.0 {
        let moved = by / (slider.width() - 2.0 * ends) * MOST_EXPOSURE;
        session.set_model_exposure((value + moved).clamp(0.0, MOST_EXPOSURE));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, PointerButton, RawInput};
    use menrva_gpu::wgpu;

    #[test]
    fn light_settings_placement_fits_the_actual_content_below_the_bar_on_both_sides() {
        let screen = Rect::from_min_size(pos2(10.0, 20.0), vec2(600.0, 800.0));
        let above = light_settings_place(screen, [300.0, 620.0, 20.0]).unwrap();
        assert!(above.above);
        assert_eq!(above.rect.height(), SETTINGS_SIZE.1);
        assert_eq!(above.rect.bottom(), 600.0);
        let below = light_settings_place(screen, [300.0, 180.0, 20.0]).unwrap();
        assert!(!below.above);
        assert_eq!(below.rect.height(), SETTINGS_SIZE.1);
        assert_eq!(below.rect.top(), 200.0);
        for size in [vec2(600.0, 600.0), vec2(400.0, 400.0), vec2(300.0, 240.0), vec2(130.0, 170.0)] {
            let screen = Rect::from_min_size(pos2(10.0, 20.0), size);
            for y in [
                screen.top() - 10.0,
                screen.top() + 95.0,
                screen.center().y,
                screen.bottom() - 20.0,
                screen.bottom() + 10.0,
            ] {
                for x in [screen.left() - 20.0, screen.center().x, screen.right() + 20.0] {
                    let p = light_settings_place(screen, [x, y, 18.0]).unwrap();
                    assert!(screen.contains_rect(p.rect), "{screen:?} {p:?}");
                    assert!(p.rect.top() >= screen.top() + BAR_HEIGHT + 8.0 - 0.01);
                    assert!(p.rect.bottom() <= screen.bottom() - 12.0 + 0.01);
                    assert!(p.rect.width() <= SETTINGS_SIZE.0 && p.rect.height() <= SETTINGS_SIZE.1);
                    assert!(p.rect.height() > panel::ARROW_HEIGHT);
                    assert!((0.0..=p.rect.width()).contains(&p.arrow_x));
                }
            }
        }
    }

    #[test]
    fn native_constrained_lighting_settings_scrolls_actual_painted_and_clickable_duplicate_delete_rows() {
        let Ok(gpu) = menrva_gpu::Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE CONSTRAINED LIGHT SETTINGS GPU");
        };
        let obj = b"v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nf 1/1 2/2 3/3 4/4\n";
        let original = ModelLight { x: 0.0, y: 0.0, z: 0.0, hue: 0.23, saturation: 0.41, intensity: 0.67 };
        let size = (600, 600);
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("native constrained light settings"),
            size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = target.create_view(&Default::default());
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        fn visible_text(output: &egui::FullOutput, label: &str, hit: Rect) -> bool {
            fn seen(shape: &egui::Shape, label: &str, clip: Rect, hit: Rect) -> bool {
                match shape {
                    egui::Shape::Text(t) if t.galley.text() == label => {
                        let at = t.pos + t.galley.size() / 2.0;
                        clip.contains(at) && hit.contains(at)
                    }
                    egui::Shape::Vec(v) => v.iter().any(|s| seen(s, label, clip, hit)),
                    _ => false,
                }
            }
            output.shapes.iter().any(|s| seen(&s.shape, label, s.clip_rect, hit))
        }
        for scale in [1.0, 1.5] {
            let session =
                CanvasSession::open_model(obj.to_vec(), "sheet.obj".into(), Vec::new(), "Sheet".into(), 64).unwrap();
            session.use_gpu(gpu.clone());
            session.show_in(size.0, size.1);
            session.set_model_lights(vec![original]);
            let mut studio = LightingStudio::default();
            studio.begin(&session);
            session.draw(&view, format, size, menrva_engine::profile::Profile::Srgb, std::time::Instant::now());
            gpu.flush();
            let (ctx, mut look) = (egui::Context::default(), Look::default());
            crate::look::install_fonts(&ctx);
            ctx.set_pixels_per_point(scale);
            let screen = Rect::from_min_size(Pos2::ZERO, vec2(size.0 as f32 / scale, size.1 as f32 / scale));
            let mut tick = 0;
            let mut frame = |studio: &mut LightingStudio, events| {
                tick += 1;
                let mut out = ctx.run_ui(
                    RawInput {
                        screen_rect: Some(screen),
                        time: Some(tick as f64 / 60.0),
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        studio.show(ui.ctx(), &mut look, &session);
                    },
                );
                out.textures_delta.clear();
                out
            };
            frame(&mut studio, Vec::new());
            frame(&mut studio, Vec::new());
            let light_at = session.model_light_on_screen(0).unwrap();
            let light = pos2(light_at[0] / scale, light_at[1] / scale);
            assert_eq!(session.model_light_at(light.x * scale, light.y * scale), Some(0));
            assert!(light.y > BAR_HEIGHT);
            frame(&mut studio, vec![Event::PointerMoved(light), button(light, true)]);
            frame(&mut studio, vec![button(light, false)]);
            frame(&mut studio, Vec::new());
            assert_eq!(studio.light_open.as_ref().map(DesktopModelLightOwner::index), Some(0));
            let layout = studio.settings_geometry.unwrap();
            assert!(screen.contains_rect(layout.rect));
            assert!(layout.rect.contains_rect(layout.viewport));
            assert!(layout.rect.height() < SETTINGS_SIZE.1);
            assert_eq!(layout.offset, 0.0);
            assert!(layout.hits[1].is_none(), "Duplicate initially off the actual scrolled viewport");

            let scroll =
                |studio: &mut LightingStudio,
                 frame: &mut dyn FnMut(&mut LightingStudio, Vec<Event>) -> egui::FullOutput| {
                    let at = studio.settings_geometry.unwrap().viewport.center();
                    frame(studio, vec![Event::PointerMoved(at)]);
                    frame(
                        studio,
                        vec![Event::MouseWheel {
                            unit: egui::MouseWheelUnit::Point,
                            delta: vec2(0.0, -600.0),
                            phase: egui::TouchPhase::Move,
                            source: egui::MouseWheelSource::Wheel,
                            modifiers: Modifiers::NONE,
                        }],
                    );
                    for _ in 0..20 {
                        frame(studio, Vec::new());
                    }
                    let out = frame(studio, Vec::new());
                    let layout = studio.settings_geometry.unwrap();
                    assert!(layout.offset > 0.0);
                    for (k, label) in ["Delete", "Duplicate"].into_iter().enumerate() {
                        let hit = layout.hits[k].expect("actual scrolled action hit");
                        assert!(layout.viewport.contains_rect(hit) && screen.contains_rect(hit));
                        assert!(hit.height() > 30.0, "{label}: {hit:?}");
                        assert_eq!(hit, layout.rows[k].intersect(layout.viewport));
                        assert!(
                            visible_text(&out, label, hit),
                            "actual painted and clipped action matches its click rect"
                        );
                    }
                    assert!(layout.hits[0].unwrap().center().y < layout.hits[1].unwrap().center().y);
                    layout.hits.map(Option::unwrap)
                };
            let hits = scroll(&mut studio, &mut frame);
            assert_eq!(
                session.model_light_on_screen(0).unwrap(),
                light_at,
                "scrolling the settings must not zoom the camera"
            );
            let duplicate = hits[1].center();
            frame(&mut studio, vec![Event::PointerMoved(duplicate), button(duplicate, true)]);
            frame(&mut studio, vec![button(duplicate, false)]);
            assert!(studio.light_open.is_none());
            let lights = session.model_lights();
            assert_eq!(lights.len(), 2);
            assert_eq!(lights[0], original);
            assert_eq!(
                (lights[1].hue, lights[1].saturation, lights[1].intensity),
                (original.hue, original.saturation, original.intensity)
            );

            // Another visit starts at the title; scroll back to the same native rows
            // and delete the original, leaving its actual duplicate.
            frame(&mut studio, Vec::new());
            frame(&mut studio, vec![Event::PointerMoved(light), button(light, true)]);
            frame(&mut studio, vec![button(light, false)]);
            frame(&mut studio, Vec::new());
            assert_eq!(studio.light_open.as_ref().map(DesktopModelLightOwner::index), Some(0));
            assert_eq!(studio.settings_geometry.unwrap().offset, 0.0);
            let hits = scroll(&mut studio, &mut frame);
            let delete = hits[0].center();
            frame(&mut studio, vec![Event::PointerMoved(delete), button(delete, true)]);
            frame(&mut studio, vec![button(delete, false)]);
            assert!(studio.light_open.is_none());
            assert_eq!(session.model_lights(), [lights[1]]);
            assert_eq!(gpu.errors(), 0);
        }
    }

    #[test]
    fn studio_drag_counts_the_whole_first_displacement_without_changing_click_path_slop() {
        let from = pos2(20.0, 30.0);
        let mut press = Press::new(None, from);
        assert_eq!(press.advance(from + vec2(3.0, 1.0)), None);
        assert_eq!(press.advance(from + vec2(6.0, 2.0)), None);
        assert_eq!(press.travelled, SLOP);
        assert_eq!(press.advance(from + vec2(9.0, 3.0)), Some(vec2(9.0, 3.0)));
        assert_eq!(press.advance(from + vec2(12.0, 4.0)), Some(vec2(3.0, 1.0)));
        assert_eq!(press.advance(from + vec2(12.0, 4.0)), None);
        assert_eq!(Press::new(None, from).advance(from + vec2(12.0, 4.0)), Some(vec2(12.0, 4.0)));

        // A bent path can exceed the click slop even if it comes back to
        // the press point. Crossing with zero net movement sends no motion.
        let mut looped = Press::new(None, from);
        assert_eq!(looped.advance(from + vec2(5.0, 0.0)), None);
        assert_eq!(looped.advance(from), None);
        assert_eq!(looped.travelled, 10.0);
        assert_eq!(looped.advance(from + vec2(1.0, 0.0)), Some(vec2(1.0, 0.0)));
    }

    #[test]
    fn native_lighting_studio_grab_and_settings_reject_a_replaced_authored_list() {
        let Ok(gpu) = menrva_gpu::Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE LIGHT EDIT OWNER GPU");
        };
        let obj = b"v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nf 1/1 2/2 3/3 4/4\n";
        let session =
            CanvasSession::open_model(obj.to_vec(), "plane.obj".into(), Vec::new(), "Plane".into(), 64).unwrap();
        session.use_gpu(gpu.clone());
        let size = (800, 900);
        session.show_in(size.0, size.1);
        let lights = [
            ModelLight { x: -3.0, y: 0.8, z: 0.5, hue: 0.1, saturation: 0.4, intensity: 0.5 },
            ModelLight { x: 0.0, y: 0.8, z: 0.5, hue: 0.4, saturation: 0.6, intensity: 0.6 },
            ModelLight { x: 3.0, y: 0.8, z: 0.5, hue: 0.8, saturation: 0.8, intensity: 0.7 },
        ];
        session.set_model_lights(lights.to_vec());
        let mut studio = LightingStudio::default();
        studio.begin(&session);
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("native light editor owner"),
            size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        session.draw(
            &target.create_view(&Default::default()),
            format,
            size,
            menrva_engine::profile::Profile::Srgb,
            std::time::Instant::now(),
        );
        gpu.flush();
        let (ctx, mut look) = (egui::Context::default(), Look::default());
        crate::look::install_fonts(&ctx);
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(size.0 as f32, size.1 as f32));
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let mut frame = |studio: &mut LightingStudio, events| {
            let mut out = ctx.run_ui(RawInput { screen_rect: Some(screen), events, ..Default::default() }, |ui| {
                studio.show(ui.ctx(), &mut look, &session);
            });
            out.textures_delta.clear();
        };
        let point = |i| {
            let p = session.model_light_on_screen(i).unwrap();
            let at = pos2(p[0], p[1]);
            assert!(screen.contains(at) && at.y > BAR_HEIGHT);
            assert_eq!(session.model_light_at(at.x, at.y), Some(i));
            at
        };
        let receipt = || {
            let lights = session.model_lights();
            let positions = (0..lights.len()).map(|i| session.model_light_on_screen(i as u32)).collect::<Vec<_>>();
            (lights, positions, session.edits())
        };
        frame(&mut studio, Vec::new());
        frame(&mut studio, Vec::new());
        for (drag, aba) in [(false, false), (true, false), (true, true)] {
            session.set_model_lights(lights.to_vec());
            let b = point(1);
            frame(&mut studio, vec![Event::PointerMoved(b), button(b, true)]);
            assert_eq!(
                studio.press.as_ref().and_then(|p| p.grabbed.as_ref()).map(DesktopModelLightOwner::index),
                Some(1)
            );
            session.delete_model_light(0); // B -> 0, C -> 1
            if aba {
                session.set_model_lights(lights.to_vec());
            }
            let current = receipt();
            let end = if drag { b + vec2(12.0, 4.0) } else { b };
            // The final displacement may arrive only on release. Neither
            // this nor a below-slop click can act on the new row occupant.
            frame(&mut studio, vec![button(end, false)]);
            assert_eq!(receipt(), current);
            assert!(studio.press.is_none() && studio.light_open.is_none());
            frame(&mut studio, Vec::new());
        }

        // A fresh, genuine drag still crosses slop and updates its own
        // receipt across multiple events rather than canceling itself.
        session.set_model_lights(lights.to_vec());
        let b = point(1);
        frame(&mut studio, vec![Event::PointerMoved(b), button(b, true)]);
        frame(&mut studio, vec![Event::PointerMoved(b + vec2(12.0, 4.0))]);
        frame(&mut studio, vec![button(b + vec2(20.0, 5.0), false)]);
        let moved = session.model_lights();
        assert_eq!((moved[0], moved[2]), (lights[0], lights[2]));
        assert_ne!(moved[1], lights[1]);
        let new_b = point(1);
        assert!((new_b.x - b.x - 20.0).abs() < 0.03 && (new_b.y - b.y - 5.0).abs() < 0.03);
        assert!(studio.light_open.is_none());
        frame(&mut studio, Vec::new());

        // A real click opens B's settings. Press its actually painted Delete
        // action, then shift the list externally before releasing the action.
        frame(&mut studio, vec![Event::PointerMoved(new_b), button(new_b, true)]);
        frame(&mut studio, vec![button(new_b, false)]);
        frame(&mut studio, Vec::new());
        assert_eq!(studio.light_open.as_ref().map(DesktopModelLightOwner::index), Some(1));
        let delete = studio.settings_geometry.unwrap().hits[0].expect("visible settings action").center();
        frame(&mut studio, vec![Event::PointerMoved(delete), button(delete, true)]);
        session.delete_model_light(0);
        let current = receipt();
        frame(&mut studio, vec![button(delete, false)]);
        assert_eq!(receipt(), current, "stale settings cannot delete C");
        assert!(studio.light_open.is_none() && studio.held.is_none());
        frame(&mut studio, Vec::new());

        // The new occupant is selectable only through a fresh visit; settings
        // geometry must be admitted against that newly captured list.
        let c = point(1);
        frame(&mut studio, vec![Event::PointerMoved(c), button(c, true)]);
        frame(&mut studio, vec![button(c, false)]);
        frame(&mut studio, Vec::new());
        assert_eq!(studio.light_open.as_ref().map(DesktopModelLightOwner::index), Some(1));
        assert_eq!(session.model_lights(), current.0);
        assert_eq!(gpu.errors(), 0);
        eprintln!(
            "NATIVE LIGHT EDIT OWNER EXECUTED: stale click, drag, ABA and settings action; fresh multi-event drag and visit"
        );
    }

    #[test]
    fn native_lighting_studio_drag_geometry_is_independent_of_event_batching_and_release_position() {
        let Ok(gpu) = menrva_gpu::Gpu::headless() else {
            return eprintln!("SKIPPED NATIVE LIGHTING STUDIO GESTURE GPU");
        };
        let obj = b"v -1 -1 0\nv 1 -1 0\nv 1 1 0\nv -1 1 0\nvt 0 0\nvt 1 0\nvt 1 1\nvt 0 1\nf 1/1 2/2 3/3 4/4\n";
        let session =
            CanvasSession::open_model(obj.to_vec(), "plane.obj".into(), Vec::new(), "Plane".into(), 64).unwrap();
        session.use_gpu(gpu.clone());
        let size = (480, 360);
        session.show_in(size.0, size.1);
        let original = ModelLight { x: 1.5, y: 0.8, z: 0.5, hue: 0.2, saturation: 0.4, intensity: 0.7 };
        session.set_model_lights(vec![original]);
        let mut first_studio = LightingStudio::default();
        first_studio.begin(&session);
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let texture = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("actual lighting drag fixture"),
            size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            view_formats: &[],
        });
        let view = texture.create_view(&Default::default());
        session.draw(&view, format, size, menrva_engine::profile::Profile::Srgb, std::time::Instant::now());
        gpu.flush();
        first_studio.close(&session, true);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let light_at = || session.model_light_on_screen(0).unwrap();
        let reset = || {
            session.put_back_light_turn();
            session.set_model_lights(vec![original]);
        };
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(size.0 as f32, size.1 as f32));
        let compare = |given: &[f32], expected: &[f32]| {
            for (a, b) in given.iter().zip(expected) {
                assert!((a - b).abs() < 0.03, "{given:?} != {expected:?}");
            }
        };
        let offsets = [vec2(3.0, 1.0), vec2(6.0, 2.0), vec2(9.0, 3.0), vec2(12.0, 4.0)];
        for (grabbed, scale) in [(true, 1.0), (true, 1.5), (false, 1.0), (false, 1.5)] {
            reset();
            let before = light_at();
            let mut direct = LightingStudio::default();
            direct.begin(&session);
            if grabbed {
                session.move_model_light(0, 12.0 * scale, 4.0 * scale);
            } else {
                session.studio_turn(12.0 * scale, 4.0 * scale);
            }
            let expected = light_at();
            assert_ne!(before, expected, "the actual geometry must discriminate both actions");
            if grabbed {
                assert!((expected[0] - before[0] - 12.0 * scale).abs() < 0.03);
                assert!((expected[1] - before[1] - 4.0 * scale).abs() < 0.03);
            }
            direct.close(&session, true);
            for schedule in 0..3 {
                reset();
                let (ctx, mut look) = (egui::Context::default(), Look::default());
                crate::look::install_fonts(&ctx);
                ctx.set_pixels_per_point(scale);
                let screen = Rect::from_min_size(Pos2::ZERO, vec2(size.0 as f32 / scale, size.1 as f32 / scale));
                let mut studio = LightingStudio::default();
                studio.begin(&session);
                let before = light_at();
                let start = if grabbed { pos2(before[0] / scale, before[1] / scale) } else { pos2(40.0, 190.0) };
                assert!(screen.contains(start) && start.y > BAR_HEIGHT);
                assert_eq!(session.model_light_at(start.x * scale, start.y * scale), grabbed.then_some(0));
                let mut frame = |events| {
                    let mut out =
                        ctx.run_ui(RawInput { screen_rect: Some(screen), events, ..Default::default() }, |ui| {
                            studio.show(ui.ctx(), &mut look, &session);
                        });
                    out.textures_delta.clear();
                };
                frame(Vec::new());
                frame(Vec::new());
                assert!((ctx.pixels_per_point() - scale).abs() < 0.001);
                let end = start + offsets[3];
                if schedule == 2 {
                    // Press, a complete path, and release delivered in one repaint.
                    frame(vec![
                        Event::PointerMoved(start),
                        button(start, true),
                        Event::PointerMoved(start + offsets[0]),
                        Event::PointerMoved(start + offsets[1]),
                        Event::PointerMoved(start + offsets[2]),
                        button(end, false),
                    ]);
                } else {
                    frame(vec![Event::PointerMoved(start), button(start, true)]);
                    if schedule == 1 {
                        for offset in &offsets[..3] {
                            frame(vec![Event::PointerMoved(start + *offset)]);
                        }
                    }
                    // For both cases the last movement arrives only on release.
                    frame(vec![button(end, false)]);
                }
                drop(frame);
                assert!(studio.press.is_none() && studio.light_open.is_none());
                compare(&light_at(), &expected);
                if !grabbed {
                    assert_eq!(
                        session.model_lights(),
                        [original],
                        "camera turning does not move the light in world space"
                    );
                }
                studio.close(&session, true);
            }
        }
        reset();
        let (ctx, mut look) = (egui::Context::default(), Look::default());
        crate::look::install_fonts(&ctx);
        let mut studio = LightingStudio::default();
        studio.begin(&session);
        let before = light_at();
        let start = pos2(before[0], before[1]);
        let mut frame = |studio: &mut LightingStudio, events| {
            let mut out = ctx.run_ui(RawInput { screen_rect: Some(screen), events, ..Default::default() }, |ui| {
                studio.show(ui.ctx(), &mut look, &session);
            });
            out.textures_delta.clear();
        };
        frame(&mut studio, Vec::new());
        frame(&mut studio, Vec::new());
        frame(&mut studio, vec![Event::PointerMoved(start), button(start, true)]);
        frame(&mut studio, vec![button(start + vec2(6.0, 2.0), false)]);
        assert_eq!(
            studio.light_open.as_ref().map(DesktopModelLightOwner::index),
            Some(0),
            "exact Manhattan threshold still clicks"
        );
        compare(&light_at(), &before);
        studio.light_open = None;
        frame(&mut studio, Vec::new());
        frame(&mut studio, Vec::new());
        frame(&mut studio, vec![Event::PointerMoved(start), button(start, true)]);
        frame(&mut studio, vec![Event::PointerMoved(start + vec2(3.0, 0.0)), Event::PointerGone]);
        assert!(studio.press.is_none() && studio.light_open.is_none(), "cancel does not click");
        compare(&light_at(), &before);
        assert_eq!(gpu.errors(), 0);
    }
}
