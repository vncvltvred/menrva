//! Gradient Map's panel, as the Android app's (ui/AdjustmentsUi.kt): the gradient library (a tap
//! chooses one, a tap on the chosen one edits it, a hold offers Delete and Duplicate, "+" makes a
//! new one), or the gradient being edited: its name, over its bar with a disc for each stop (a tap
//! on the bar adds a stop, a stop drags along it, a tap on one opens the compact colour picker
//! over it, a hold offers Delete). The library is the core's (gradients.rs), kept between runs.

use menrva_core::tr;

use crate::scroll::ScrollArea;
use std::time::{Duration, Instant};

use egui::{Align2, Color32, Id, Order, Pos2, Rect, Sense, Stroke, Ui, UiBuilder, pos2, vec2};
use menrva_core::{
    AdjustShown, CanvasSession, GradientEditSnapshot, GradientInfo, GradientSampler, GradientStopColourEdit, Gradients,
};
use menrva_engine::profile::Profile;

use crate::compact_colours::{CompactColours, Picked};
use crate::icons;
use crate::look::{Look, Themed, Weight, argb, text};
use crate::menu::{self, Entry};

const PANEL_FILL: Themed = Themed(0xF71E1E1E, 0xF7F1F1F1);
const PANEL_RISE: f32 = 25.0;
const MENU_TEXT: Themed = Themed(0xFFC5C5C5, 0xFF393939);
const BAND: Themed = Themed(0xFF535353, 0xFFFFFFFF);
const DONE: u32 = 0xFF0190FF;
const PLUS_DISC: Themed = Themed(0xFF1B1B1B, 0xFFFBFBFB);
const PLUS_RIM: Themed = Themed(0xFF373737, 0xFFE1E1E1);
const PLUS_GLYPH: Themed = Themed(0xFFAAAAAA, 0xFF595959);
const EDITOR_CARD: Themed = Themed(0xFF383838, 0xFFEEEEEE);
const EDITOR_NAME: Themed = Themed(0xFFC5C5C5, 0xFF3A3A3A);
const CARD: Themed = Themed(0xFF282828, 0xFFEEEEEE);
const CARD_NAME: Themed = Themed(0xFFC1C1C1, 0xFF5D5D5D);
const STOP: f32 = 42.0;
const HOLD: Duration = Duration::from_millis(400);

/// What a press is on: a card of the library, or a stop of the gradient edited.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Pressed {
    Card(u32),
    Stop(u32),
}

#[derive(Default)]
pub struct GradientMap {
    /// The gradient being edited, and its name as typed.
    editing: Option<u32>,
    name: String,
    /// What is pressed, since when, and whether the hold has opened its menu.
    press: Option<(Pressed, Instant, bool)>,
    /// A stop being dragged.
    dragging: Option<u32>,
    /// The hold menu, and what it is for (and where that is).
    menu: menu::Menu,
    menu_for: Option<(Pressed, Rect)>,
    /// A live stop-colour ticket, its picker, and the arrow's point.
    colouring: Option<(GradientStopColourEdit, CompactColours, Pos2)>,
}

/// Encoded stop/sample coordinates as display sRGB for the desktop's egui surface.
/// Only OKLab Display P3 declares P3 stop coordinates; other modes keep their
/// original display semantics. Clipping here does not change any stored colour.
fn display_colour(rgb: u32, interpolation: u32) -> Color32 {
    let rgb = if interpolation == 3 { Profile::DisplayP3.convert_rgb(rgb, Profile::Srgb) } else { rgb };
    Color32::from_rgb((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

/// Former scalar route, retained as the exact native comparison oracle.
#[cfg(test)]
fn colour_at(g: &GradientInfo, t: f32) -> Color32 {
    display_colour(menrva_core::gradient_colour_at(g, t), g.interpolation)
}
fn interpolation_label(mode: u32) -> &'static str {
    match mode {
        1 => "Linear light",
        2 => "OKLab (sRGB)",
        3 => "OKLab (P3)",
        _ => "Encoded RGB",
    }
}
/// Only this control changes the interpolation, not a stop location or
/// colour. The actual panel uses the same click to persist and redraw.
fn interpolation_button(ui: &mut Ui, rect: Rect, current: u32) -> Option<u32> {
    let response=ui.put(rect,egui::Button::new(format!("{}: {}",tr("Interpolation"),tr(interpolation_label(current)))))
        .on_hover_text(tr("Click to cycle: encoded RGB (legacy), linear light (sRGB/P3 transfer), OKLab sRGB, OKLab Display P3. OKLab clips only final output; pick the basis of your RGB stop numbers, not a custom ICC conversion."));
    response.clicked().then_some((current.min(3) + 1) % 4)
}

/// The gradient across `rect`, from `from` to `to` of its width, its bottom corners rounded by
/// `corner`.
fn strip(ui: &Ui, rect: Rect, g: &GradientInfo, from: f32, to: f32, corner: f32) {
    let columns = rect.width().ceil() as usize;
    // Prepare only for a painted column, and retain that exact stop order for the whole strip.
    let mut sampler = None;
    for k in 0..columns {
        let x = rect.left() + k as f32 + 0.5;
        let t = (((x - rect.left()) / rect.width() - from) / (to - from).max(1e-6)).clamp(0.0, 1.0);
        // inside the rounded corners only
        let edge = (x - rect.left()).min(rect.right() - x);
        let cut =
            if edge < corner { corner - (corner * corner - (corner - edge).powi(2)).max(0.0).sqrt() } else { 0.0 };
        let bottom = rect.bottom() - cut;
        if bottom > rect.top() {
            let sampler = sampler.get_or_insert_with(|| GradientSampler::new(g));
            let fill = display_colour(sampler.colour_at(t), g.interpolation);
            ui.painter().line_segment([pos2(x, rect.top()), pos2(x, bottom)], Stroke::new(1.0, fill));
        }
    }
}

/// A library write failure is separate from the live canvas preview.
fn gradient_save_retry(ui: &mut Ui, row: Rect, notice: &str, gradients: &Gradients) {
    let button_width = 86.0_f32.min(row.width() * 0.4);
    let action = Rect::from_min_size(pos2(row.right() - button_width, row.center().y - 15.0), vec2(button_width, 30.0));
    let label = Rect::from_min_max(row.min + vec2(2.0, 0.0), pos2(action.left() - 6.0, row.bottom()));
    ui.put(label, egui::Label::new(egui::RichText::new(notice).size(12.0).color(argb(MENU_TEXT))).wrap())
        .on_hover_text(notice);
    if ui.put(action, egui::Button::new(tr("Save"))).clicked() {
        let _ = gradients.retry_save();
        ui.ctx().request_repaint();
    }
}

impl GradientMap {
    pub(crate) fn takes_keys(&self) -> bool {
        self.colouring.as_ref().is_some_and(|(_, picker, _)| picker.takes_keys())
    }
    /// The panel, while Gradient Map is open.
    #[allow(clippy::too_many_arguments)]
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        look: &mut Look,
        session: &CanvasSession,
        shown: &AdjustShown,
        gradients: &Gradients,
        colours: &crate::colours::Colours,
        backdrops: &mut Vec<f32>,
    ) {
        let screen = ctx.content_rect();
        let desired: f32 = if screen.width() > screen.height() { 835.0 } else { 544.0 };
        let width = desired.min((screen.width() - 16.0).max(240.0));
        let save_notice = gradients.save_notice();
        let status_height = if save_notice.is_some() { 48.0 } else { 0.0 };
        let height = 159.0 + status_height;
        let rect = Rect::from_min_size(
            pos2(screen.center().x - width / 2.0, screen.bottom() - PANEL_RISE - height),
            vec2(width, height),
        );
        let snapshot = gradients.edit_snapshot();
        let list = snapshot.entries();
        if shown.gradient == u32::MAX || self.editing.is_some_and(|i| i as usize >= list.len()) {
            self.editing = None;
        }
        egui::Area::new(Id::unique("gradient map")).fixed_pos(rect.min).order(Order::Foreground).show(ctx, |ui| {
            ui.allocate_rect(rect, Sense::click());
            ui.painter().rect_filled(rect, 33, argb(PANEL_FILL));
            let inner = Rect::from_min_max(rect.min + vec2(14.0, 12.0), rect.max - vec2(14.0, 12.0));
            let header = Rect::from_min_size(inner.min, vec2(inner.width(), 40.0));
            let title = if shown.gradient == u32::MAX {
                tr("Document gradient (choose a preset to change)")
            } else if self.editing.is_some() {
                tr("Gradient Map")
            } else {
                tr("Gradient Library")
            };
            let at = pos2(header.left() + 14.0, header.center().y);
            crate::look::text_in(
                ui.painter(),
                at,
                Align2::LEFT_CENTER,
                title,
                20.0,
                Weight::Bold,
                argb(MENU_TEXT),
                (header.width() - 60.0).max(0.0),
            );
            let button = Rect::from_min_size(pos2(header.right() - 40.0, header.top()), vec2(40.0, 40.0));
            if self.editing.is_some() {
                ui.painter().rect_filled(button, 20, argb(DONE));
                look.icon(ui, &icons::DONE_TICK, button.center(), 36.0, Color32::WHITE);
                if ui.interact(button, ui.scope_id().with("gradient done"), Sense::click()).clicked() {
                    self.editing = None;
                }
            } else {
                ui.painter().rect_filled(button, 20, argb(PLUS_DISC));
                ui.painter().rect_stroke(button, 20, Stroke::new(1.0, argb(PLUS_RIM)), egui::StrokeKind::Inside);
                look.icon(ui, &icons::ADD, button.center(), 34.0, argb(PLUS_GLYPH));
                if ui.interact(button, ui.scope_id().with("new gradient"), Sense::click()).clicked() {
                    // a new gradient, black to white, just after the chosen one: chosen and opened
                    let at = gradients.add_after(if shown.gradient == u32::MAX {
                        list.len().saturating_sub(1) as u32
                    } else {
                        shown.gradient
                    });
                    session.adjustment_gradient(at);
                    self.edit(at, gradients);
                }
            }
            if let Some(notice) = &save_notice {
                let row = Rect::from_min_size(pos2(inner.left(), header.bottom()), vec2(inner.width(), status_height));
                gradient_save_retry(ui, row, notice, gradients);
            }
            let body = Rect::from_min_size(
                pos2(inner.left(), header.bottom() + status_height + 11.0),
                vec2(inner.width(), 81.0),
            );
            match self.editing.filter(|i| (*i as usize) < list.len()) {
                Some(i) => self.editor(ui, session, gradients, body, i, &snapshot),
                None => self.cards(ui, session, gradients, body, list, shown.gradient),
            }
        });
        self.hold_menu(ctx, look, session, gradients, shown, backdrops);
        if self.editing.is_none() {
            self.colouring = None;
        }
        // a stop's colour, over it and kept inside the window
        if let Some((edit, pick, tip)) = &mut self.colouring {
            // Never repaint an old picker using a newly reinterpreted stop.
            if self.editing != Some(edit.index()) || !gradients.stop_colour_edit_current(edit) {
                self.colouring = None;
                ctx.request_repaint();
                return;
            }
            let size = pick.size();
            let left = (tip.x - size.x / 2.0).clamp(screen.left(), (screen.right() - size.x).max(screen.left()));
            let top = (tip.y - size.y).clamp(screen.top(), (screen.bottom() - size.y).max(screen.top()));
            let rect = Rect::from_min_size(pos2(left, top), size);
            // The explicit nonlinear interpolation modes own the encoding
            // of their stops, independently of the document's colour space.
            // The legacy encoded/linear modes keep their previous canvas policy.
            let p3 = match edit.interpolation() {
                2 => false,
                3 => true,
                _ => menrva_core::colours_in_p3(session.profile()),
            };
            match pick.show(ctx, look, rect, tip.x, &colours.palettes, colours.harmony, p3) {
                Some(Picked::Colour(rgb)) => {
                    // The library can change after this frame's precheck
                    // and before a real pointer callback; compare and set
                    // the exact owner under the native list lock.
                    if gradients.set_stop_colour_checked(edit, rgb) {
                        session.adjustment_gradient(edit.index());
                    } else {
                        self.colouring = None;
                        ctx.request_repaint();
                    }
                }
                Some(Picked::Closed) => self.colouring = None,
                None => {}
            }
        }
        // Only follow actual background stop-drag writes, and repaint once
        // if the notice changed synchronously during this frame's input.
        if gradients.save_in_progress() {
            ctx.request_repaint_after(Duration::from_millis(120));
        } else if gradients.save_notice() != save_notice {
            ctx.request_repaint();
        }
    }

    /// The adjustment has closed: a stop's colour being picked closes with it.
    pub fn shut(&mut self) {
        self.colouring = None;
    }

    fn edit(&mut self, index: u32, gradients: &Gradients) {
        self.editing = Some(index);
        self.name = gradients.list().get(index as usize).map(|g| g.name.clone()).unwrap_or_default();
    }

    /// Tracks a press on `what` (its `response`): returns true once it is held long enough.
    fn held(&mut self, ui: &Ui, what: Pressed, response: &egui::Response) -> bool {
        if response.is_pointer_button_down_on() {
            let (p, since, done) = self.press.get_or_insert((what, Instant::now(), false));
            if *p == what && !*done {
                if since.elapsed() >= HOLD {
                    *done = true;
                    return true;
                }
                ui.ctx().request_repaint_after(HOLD.saturating_sub(since.elapsed()));
            }
        } else if self.press.is_some_and(|(p, _, _)| p == what) {
            self.press = None;
        }
        false
    }

    fn was_held(&self, what: Pressed) -> bool {
        self.press.is_some_and(|(p, _, done)| p == what && done)
    }

    /// The library's cards on a grey band: each dark, its name over a strip of it; the chosen one
    /// stands taller.
    fn cards(
        &mut self,
        ui: &mut Ui,
        session: &CanvasSession,
        gradients: &Gradients,
        band: Rect,
        list: &[GradientInfo],
        chosen: u32,
    ) {
        ui.painter().rect_filled(band, 12, argb(BAND));
        ui.scope_builder(UiBuilder::new().max_rect(band.shrink2(vec2(6.0, 0.0))), |ui| {
            ScrollArea::horizontal()
                .id_salt("gradient cards")
                .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 0.0);
                    ui.horizontal(|ui| {
                        for (i, g) in list.iter().enumerate() {
                            let i = i as u32;
                            let on = i == chosen;
                            let (slot, response) = ui.allocate_exact_size(vec2(108.0, 81.0), Sense::click());
                            let height = if on { 69.0 } else { 65.0 };
                            let card = Rect::from_min_max(
                                pos2(slot.left(), slot.bottom() - 5.5 - height),
                                pos2(slot.right(), slot.bottom() - 5.5),
                            );
                            ui.painter().rect_filled(card, 9, argb(CARD));
                            let strip_rect = Rect::from_min_max(pos2(card.left(), card.bottom() - 13.0), card.max);
                            strip(ui, strip_rect, g, 0.0, 1.0, 9.0);
                            let ink = if on { Color32::WHITE } else { argb(CARD_NAME) };
                            let at = pos2(card.left() + 11.0, strip_rect.top() - 10.0);
                            text(ui.painter(), at, Align2::LEFT_BOTTOM, &g.name, 12.0, Weight::Regular, ink);
                            if self.held(ui, Pressed::Card(i), &response) {
                                self.menu_for = Some((Pressed::Card(i), card));
                                self.menu.open();
                            }
                            if response.clicked() && !self.was_held(Pressed::Card(i)) {
                                if on {
                                    self.edit(i, gradients);
                                } else {
                                    session.adjustment_gradient(i);
                                }
                            }
                        }
                    });
                });
        });
    }

    /// The gradient being edited: its name to rename, over its bar with a disc for each stop.
    fn editor(
        &mut self,
        ui: &mut Ui,
        session: &CanvasSession,
        gradients: &Gradients,
        body: Rect,
        index: u32,
        snapshot: &GradientEditSnapshot,
    ) {
        let Some(g) = snapshot.entries().get(index as usize) else { return };
        ui.painter().rect_filled(body, 12, argb(EDITOR_CARD));
        let mode_width = 205.;
        let name_rect = Rect::from_min_size(body.min + vec2(14.0, 8.0), vec2(body.width() - 36.0 - mode_width, 28.0));
        let mode_rect =
            Rect::from_min_size(pos2(body.right() - 14. - mode_width, name_rect.top()), vec2(mode_width, 28.));
        if let Some(mode) = interpolation_button(ui, mode_rect, g.interpolation) {
            // The interpolation button explicitly reinterprets the same raw
            // stops. End any open picker before its old-basis frame can edit.
            self.colouring = None;
            gradients.set_interpolation(index, mode);
            session.adjustment_gradient(index);
            ui.ctx().request_repaint();
        }
        let mut name = self.name.clone();
        let edit = egui::TextEdit::singleline(&mut name)
            .frame(egui::Frame::NONE)
            .text_color(argb(EDITOR_NAME))
            .font(Weight::Regular.font(14.0))
            .char_limit(64);
        if ui.put(name_rect, edit).changed() {
            self.name = name;
            gradients.rename(index, self.name.clone());
            session.adjustment_gradient(index);
        }
        let bar = Rect::from_min_max(pos2(body.left(), body.bottom() - 44.0), body.max);
        let r = STOP / 2.0;
        let x_of = |p: f32| bar.left() + r + p * (bar.width() - 2.0 * r);
        let position_at = |x: f32| ((x - bar.left() - r) / (bar.width() - 2.0 * r).max(1.0)).clamp(0.0, 1.0);
        let stop_at = |x: f32| {
            g.stops
                .iter()
                .enumerate()
                .map(|(i, s)| (i, (x_of(s.position) - x).abs()))
                .filter(|(_, d)| *d <= r)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(i, _)| i as u32)
        };
        strip(ui, bar, g, r / bar.width(), 1.0 - r / bar.width(), 12.0);
        for s in &g.stops {
            let centre = pos2(x_of(s.position), bar.center().y);
            let fill = display_colour(s.rgb, g.interpolation);
            // the ring stands out from what it rings: white round a dark colour, black round a light one
            let light =
                0.299 * f32::from(fill.r()) + 0.587 * f32::from(fill.g()) + 0.114 * f32::from(fill.b()) > 0.45 * 255.0;
            ui.painter().circle_filled(centre, r, if light { Color32::BLACK } else { Color32::WHITE });
            ui.painter().circle_filled(centre, r - 2.0, fill);
        }
        let response = ui.interact(bar, ui.scope_id().with(("gradient bar", index)), Sense::click_and_drag());
        let pointer = response.interact_pointer_pos();
        // a stop drags along the bar
        if response.drag_started() {
            self.dragging = pointer.and_then(|p| stop_at(p.x));
        }
        if let (Some(i), Some(p)) = (self.dragging, pointer)
            && response.dragged()
        {
            gradients.move_stop(index, i, position_at(p.x));
            session.adjustment_gradient(index);
        }
        if response.drag_stopped() {
            self.dragging = None;
        }
        // held, a stop offers Delete
        if let Some(i) = pointer.and_then(|p| stop_at(p.x))
            && self.dragging.is_none()
            && self.held(ui, Pressed::Stop(i), &response)
        {
            let at = pos2(x_of(g.stops.get(i as usize).map_or(0.0, |s| s.position)), bar.center().y);
            self.menu_for = Some((Pressed::Stop(i), Rect::from_center_size(at, vec2(STOP, STOP))));
            self.menu.open();
        }
        // a hold's letting go is not a tap
        let after_hold = self.press.is_some_and(|(_, _, done)| done);
        if !response.is_pointer_button_down_on() {
            self.press = None;
        }
        // a tap on a stop opens its colour over it; on the bar, off the stops, adds one
        if response.clicked()
            && !after_hold
            && let Some(p) = pointer
        {
            match stop_at(p.x) {
                Some(i) => {
                    // The ticket belongs to the actual rendered revision and
                    // raw stop, not the clipped display pixel or its position
                    // in a later, possibly reordered library.
                    self.colouring = snapshot
                        .stop_colour_edit(index, i)
                        .filter(|edit| gradients.stop_colour_edit_current(edit))
                        .map(|edit| {
                            let s = edit.expected();
                            let tip = pos2(x_of(s.position), bar.center().y - r);
                            (edit, CompactColours::new(s.rgb, 0.5), tip)
                        });
                }
                None => {
                    gradients.add_stop(index, position_at(p.x));
                    session.adjustment_gradient(index);
                }
            }
        }
    }

    /// What a hold opened, over what was held: a card's Delete and Duplicate, a stop's Delete.
    fn hold_menu(
        &mut self,
        ctx: &egui::Context,
        look: &mut Look,
        session: &CanvasSession,
        gradients: &Gradients,
        shown: &AdjustShown,
        backdrops: &mut Vec<f32>,
    ) {
        let Some((what, over)) = self.menu_for else { return };
        let entries: Vec<Entry> = match what {
            Pressed::Card(_) => vec![
                Entry::Item(&icons::MENU_TRASH, menrva_core::message!("Delete"), menu::DANGER),
                Entry::Item(&icons::MENU_DUPLICATE, menrva_core::message!("Duplicate"), menu::INK),
            ],
            Pressed::Stop(_) => vec![Entry::Item(&icons::MENU_TRASH, menrva_core::message!("Delete"), menu::DANGER)],
        };
        let size = vec2(menu::LIBRARY_WIDTH, menu::entries_height(&entries));
        let rect = Rect::from_min_size(pos2(over.center().x - size.x / 2.0, over.top() - size.y), size);
        let mut tapped = None;
        self.menu.show(ctx, "gradient menu", rect, rect.center_bottom(), menu::OVER_A_PANEL, backdrops, |ui| {
            tapped = menu::entries(ui, look, rect, &entries);
        });
        if let Some(k) = tapped {
            self.menu.close();
            match (what, k) {
                (Pressed::Card(i), 0) => {
                    gradients.delete(i);
                    let count = gradients.list().len() as u32;
                    let chosen = if shown.gradient > i || shown.gradient >= count {
                        shown.gradient.saturating_sub(1)
                    } else {
                        shown.gradient
                    };
                    if shown.gradient != u32::MAX {
                        session.adjustment_gradient(chosen);
                    }
                }
                (Pressed::Card(i), _) => session.adjustment_gradient(gradients.duplicate(i)),
                (Pressed::Stop(s), _) => {
                    if let Some(i) = self.editing {
                        gradients.delete_stop(i, s);
                        session.adjustment_gradient(i);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod interpolation_tests {
    use super::*;
    #[test]
    fn native_gradient_strip_sampler_matches_former_real_draw_commands_and_meshes() {
        fn former_strip(ui: &Ui, rect: Rect, g: &GradientInfo, from: f32, to: f32, corner: f32) {
            let columns = rect.width().ceil() as usize;
            for k in 0..columns {
                let x = rect.left() + k as f32 + 0.5;
                let t = (((x - rect.left()) / rect.width() - from) / (to - from).max(1e-6)).clamp(0.0, 1.0);
                let edge = (x - rect.left()).min(rect.right() - x);
                let cut = if edge < corner {
                    corner - (corner * corner - (corner - edge).powi(2)).max(0.0).sqrt()
                } else {
                    0.0
                };
                let bottom = rect.bottom() - cut;
                if bottom > rect.top() {
                    ui.painter()
                        .line_segment([pos2(x, rect.top()), pos2(x, bottom)], Stroke::new(1.0, colour_at(g, t)));
                }
            }
        }
        let former = egui::Context::default();
        let current = egui::Context::default();
        let mut g = GradientInfo {
            name: String::new(),
            interpolation: 0,
            stops: [
                (0.5, 0xFF8000),
                (1., 0x3599AA),
                (-0., 0x337799),
                (0.25, 0x80A050),
                (0.5, 0x1020FF),
                (0., 0x010203),
            ]
            .into_iter()
            .map(|(position, rgb)| menrva_core::GradientStop { position, rgb })
            .collect(),
        };
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1024., 480.));
        let clip = Rect::from_min_max(pos2(20., 20.), pos2(900., 400.));
        let width = 807.0;
        let geometries = [
            (Rect::from_min_size(pos2(30., 35.), vec2(108., 13.)), 0., 1., 9.),
            (Rect::from_min_size(pos2(20., 70.), vec2(width, 44.)), 21. / width, 1. - 21. / width, 12.),
            (Rect::from_min_size(pos2(-15.25, 130.5), vec2(107.25, 13.)), 0., 1., 9.),
            (Rect::from_min_size(pos2(100., 170.), vec2(0., 44.)), 0., 1., 12.),
        ];
        let draw = |ctx: &egui::Context, old: bool, time: f64, g: &GradientInfo| {
            ctx.clone().run_ui(
                egui::RawInput { screen_rect: Some(screen), time: Some(time), ..Default::default() },
                |ui| {
                    ui.set_clip_rect(clip);
                    for (rect, from, to, corner) in geometries {
                        if old {
                            former_strip(ui, rect, g, from, to, corner);
                        } else {
                            strip(ui, rect, g, from, to, corner);
                        }
                    }
                },
            )
        };
        let mut time = 0.0;
        for sorted in [false, true] {
            if sorted {
                g.stops.sort_by(|a, b| a.position.total_cmp(&b.position));
            }
            for scale in [1., 1.5, 2.] {
                former.set_pixels_per_point(scale);
                current.set_pixels_per_point(scale);
                for mode in [0, 1, 2, 3, 99] {
                    g.interpolation = mode;
                    time += 1. / 60.;
                    let mut a = draw(&former, true, time, &g);
                    let uploads_a = std::mem::take(&mut a.textures_delta.set);
                    let frees_a = std::mem::take(&mut a.textures_delta.free);
                    assert!(a.textures_delta.is_empty());
                    let mut b = draw(&current, false, time, &g);
                    let uploads_b = std::mem::take(&mut b.textures_delta.set);
                    let frees_b = std::mem::take(&mut b.textures_delta.free);
                    assert!(b.textures_delta.is_empty());
                    // This is the real frame's texture protocol, without a screen painter.
                    assert!(uploads_a == uploads_b, "actual gradient strip texture uploads");
                    assert_eq!(frees_a, frees_b, "actual gradient strip texture retirements");
                    assert_eq!(a.pixels_per_point, scale);
                    assert_eq!(a.pixels_per_point, b.pixels_per_point);
                    assert_eq!(a.shapes, b.shapes, "actual native strip geometry, clipping and colours");
                    assert_eq!(
                        a.shapes.iter().filter(|s| matches!(&s.shape, egui::Shape::LineSegment { .. })).count(),
                        108 + 807 + 108,
                        "actual sampled columns, including clipped card"
                    );
                    // This is a true rendering witness rather than a scalar-only comparison.
                    let former_jobs = former.tessellate(a.shapes, a.pixels_per_point);
                    let current_jobs = current.tessellate(b.shapes, b.pixels_per_point);
                    assert!(!former_jobs.is_empty());
                    assert_eq!(former_jobs.len(), current_jobs.len());
                    for (a, b) in former_jobs.iter().zip(&current_jobs) {
                        assert_eq!(a.clip_rect, b.clip_rect);
                        let (egui::epaint::Primitive::Mesh(a), egui::epaint::Primitive::Mesh(b)) =
                            (&a.primitive, &b.primitive)
                        else {
                            panic!("gradient strip uses ordinary line meshes");
                        };
                        assert_eq!(a.texture_id, b.texture_id);
                        assert_eq!(a.indices, b.indices);
                        assert_eq!(a.vertices, b.vertices);
                    }
                }
            }
        }
    }

    #[test]
    fn gradient_interpolation_desktop_actual_button_clicks_change_owned_preview() {
        let ctx = egui::Context::default();
        let rect = Rect::from_min_size(pos2(30., 30.), vec2(205., 28.));
        let mut g = GradientInfo {
            name: "Graphite".into(),
            interpolation: 0,
            stops: vec![
                menrva_core::GradientStop { position: 0., rgb: 0 },
                menrva_core::GradientStop { position: 1., rgb: 0xFFFFFF },
            ],
        };
        let button = |pressed| egui::Event::PointerButton {
            pos: rect.center(),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let frame = |events, time, g: &mut GradientInfo| {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(360., 160.))),
                time: Some(time),
                events,
                ..Default::default()
            };
            let mut output = ctx.clone().run_ui(raw, |ui| {
                if let Some(mode) = interpolation_button(ui, rect, g.interpolation) {
                    g.interpolation = mode;
                }
            });
            output.textures_delta.clear();
        };
        frame(vec![], 0., &mut g);
        assert_eq!(colour_at(&g, 0.5), Color32::from_gray(127));
        for (i, expected) in [188, 99, 99, 127].into_iter().enumerate() {
            let t = 1. + i as f64;
            frame(vec![egui::Event::PointerMoved(rect.center())], t, &mut g);
            frame(vec![button(true)], t + 0.01, &mut g);
            frame(vec![button(false)], t + 0.02, &mut g);
            assert_eq!(g.interpolation, (i as u32 + 1) % 4);
            assert_eq!(colour_at(&g, 0.5), Color32::from_gray(expected));
        }
    }

    #[test]
    fn gradient_native_retry_button_preserves_live_ticket_and_publishes_pending_edit() {
        struct Scratch(std::path::PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let tick = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = Scratch(std::env::temp_dir().join(format!("menrva-gradient-retry-ui-{}-{tick}", std::process::id())));
        std::fs::create_dir(&dir.0).unwrap();
        let file = dir.0.join("gradients.json");
        let path = file.to_string_lossy().into_owned();
        let library = Gradients::open(path.clone());
        library.rename(0, "Initial gradient".into()); // i18n: literal — native fixture title
        assert_eq!(library.save_notice(), None);
        let before = std::fs::read(&file).unwrap();
        let lock = dir.0.join("gradients.json.lock");
        // A real native nonempty lock refusal, independent of user permissions
        // or the core's test-only simulated storage. This is our fixture file.
        std::fs::write(&lock, b"busy fixture").unwrap();
        let snapshot = library.edit_snapshot();
        let mut ticket = snapshot.stop_colour_edit(0, 0).unwrap();
        assert!(library.set_stop_colour_checked(&mut ticket, 0x31547B));
        assert!(library.stop_colour_edit_current(&ticket));
        let local = library.list();
        assert_eq!(local[0].stops[0].rgb, 0x31547B);
        assert_eq!(std::fs::read(&file).unwrap(), before);
        assert_eq!(library.save_notice().as_deref(), Some(tr("Gradient changes are not saved.")));
        // Resolve the actual fixture obstruction; only the explicit
        // production retry button is allowed to publish the pending edit.
        std::fs::write(&lock, b"").unwrap();
        let ctx = egui::Context::default();
        let row = Rect::from_min_size(pos2(20., 20.), vec2(300., 48.));
        let point = pos2(row.right() - 43., row.center().y);
        let button = |pressed| egui::Event::PointerButton {
            pos: point,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let frame = |events, time| {
            let raw = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(360., 180.))),
                time: Some(time),
                events,
                ..Default::default()
            };
            let mut output = ctx.clone().run_ui(raw, |ui| {
                if let Some(notice) = library.save_notice() {
                    gradient_save_retry(ui, row, &notice, &library);
                }
            });
            output.textures_delta.clear();
        };
        frame(vec![], 0.);
        frame(vec![egui::Event::PointerMoved(point)], 1.);
        frame(vec![button(true)], 1.01);
        assert_eq!(std::fs::read(&file).unwrap(), before);
        frame(vec![button(false)], 1.02);
        assert_eq!(library.save_notice(), None);
        assert_eq!(library.list(), local);
        assert!(library.stop_colour_edit_current(&ticket));
        assert_eq!(Gradients::open(path).list(), local);
    }

    #[test]
    fn gradient_display_p3_native_cards_stops_and_raw_edit_custody() {
        struct Scratch(std::path::PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        // Observe the actual native draw commands, including nested shapes and
        // clipping, rather than counting calls to the color conversion helper.
        fn has_shape(out: &egui::FullOutput, matches: impl Fn(&egui::Shape, Rect) -> bool) -> bool {
            fn visit(shape: &egui::Shape, clip: Rect, matches: &impl Fn(&egui::Shape, Rect) -> bool) -> bool {
                matches(shape, clip)
                    || match shape {
                        egui::Shape::Vec(children) => children.iter().any(|s| visit(s, clip, matches)),
                        _ => false,
                    }
            }
            out.shapes.iter().any(|s| visit(&s.shape, s.clip_rect, &matches))
        }
        let tick = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = Scratch(std::env::temp_dir().join(format!("menrva-gradient-p3-{}-{tick}", std::process::id())));
        std::fs::create_dir(&dir.0).unwrap();
        let path = dir.0.join("gradients.json").to_string_lossy().into_owned();
        let grades = Gradients::open(path.clone());
        let index = grades.add_first();
        let raw_a = 0x80A050;
        let raw_b = 0xFF8000;
        let raw_middle = 0xC49539;
        // Independent D65-primary matrix + transfer-curve oracle. B is outside
        // sRGB; its clipped presentation must never replace the stored P3 number.
        let display_a = Color32::from_rgb(0x77, 0xA1, 0x43);
        let display_b = Color32::from_rgb(0xFF, 0x77, 0x00);
        let display_middle = Color32::from_rgb(0xCD, 0x93, 0x1A);
        grades.set_stop_colour(index, 0, raw_a);
        grades.set_stop_colour(index, 1, raw_b);
        grades.set_interpolation(index, 3);
        let session = CanvasSession::new(8, 8);
        let brush_before = session.color();
        session.use_gradients(grades.clone());
        let original = grades.list()[index as usize].clone();
        let row = menrva_core::gradient_preview_row(original.clone()).unwrap();
        assert_eq!([row[0], row[128], row[256]], [raw_a, raw_middle, raw_b]);

        // The real library card's strip uses the same display conversion.
        // A constant gradient makes every visible strip column an exact oracle.
        let card_index = grades.add_after(index);
        grades.set_stop_colour(card_index, 0, raw_a);
        grades.set_stop_colour(card_index, 1, raw_a);
        let body = Rect::from_min_size(pos2(30., 40.), vec2(401., 81.));
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(500., 210.));
        let cards_ctx = egui::Context::default();
        crate::look::install_fonts(&cards_ctx);
        let mut cards = GradientMap::default();
        for mode in 0..4 {
            grades.set_interpolation(card_index, mode);
            let list = grades.list();
            let mut output = cards_ctx.run_ui(
                egui::RawInput { screen_rect: Some(screen), time: Some(f64::from(mode) + 1.), ..Default::default() },
                |ui| cards.cards(ui, &session, &grades, body, &list, card_index),
            );
            output.textures_delta.clear();
            let expected = if mode == 3 { display_a } else { Color32::from_rgb(0x80, 0xA0, 0x50) };
            let contrary = if mode == 3 { Color32::from_rgb(0x80, 0xA0, 0x50) } else { display_a };
            let selected_card = std::cell::Cell::new(Rect::NOTHING);
            assert!(
                has_shape(&output, |s, clip| {
                    if let egui::Shape::Rect(r) = s
                        && r.rect.width() == 108.
                        && r.rect.height() == 69.
                        && r.fill == argb(CARD)
                        && clip.contains(r.rect.center())
                    {
                        selected_card.set(r.rect);
                        true
                    } else {
                        false
                    }
                }),
                "actual selected library card"
            );
            let visible_line = |s: &egui::Shape, clip: Rect, colour: Color32| match s {
                egui::Shape::LineSegment { points, stroke } => {
                    points[0].x == points[1].x
                        && points[1].y - points[0].y > 5.
                        && clip.contains(points[0])
                        && selected_card.get().contains(points[0])
                        && stroke.color == colour
                }
                _ => false,
            };
            assert!(has_shape(&output, |s, clip| visible_line(s, clip, expected)), "library mode {mode}");
            assert!(
                !has_shape(&output, |s, clip| visible_line(s, clip, contrary)),
                "wrong library encoding mode {mode}"
            );
        }
        assert_eq!(grades.list()[index as usize], original);

        // Actual editor, actual painted discs and actual interpolated middle
        // column. The width is odd so the middle sample is exactly t=0.5.
        let ctx = egui::Context::default();
        crate::look::install_fonts(&ctx);
        let mut editor = GradientMap::default();
        editor.edit(index, &grades);
        let bar = Rect::from_min_max(pos2(body.left(), body.bottom() - 44.), body.max);
        let a = pos2(bar.left() + STOP / 2., bar.center().y);
        let b = pos2(bar.right() - STOP / 2., bar.center().y);
        let middle = bar.center();
        let mut time = 0.;
        let mut frame = |editor: &mut GradientMap, events| {
            time += 1. / 60.;
            let current = grades.edit_snapshot();
            let mut output = ctx.run_ui(
                egui::RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() },
                |ui| editor.editor(ui, &session, &grades, body, index, &current),
            );
            output.textures_delta.clear();
            output
        };
        let pointer = |pos, pressed| {
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                },
            ]
        };
        let output = frame(&mut editor, vec![]);
        for (at, expected) in [(a, display_a), (b, display_b)] {
            assert!(
                has_shape(&output, |s, clip| {
                    matches!(s, egui::Shape::Circle(c) if clip.contains(c.center) && c.center == at && c.radius == STOP / 2. - 2. && c.fill == expected)
                }),
                "actual stop {at:?}"
            );
        }
        assert!(
            has_shape(&output, |s, clip| {
                matches!(s, egui::Shape::LineSegment {points,stroke} if clip.contains(points[0]) && points[0] == pos2(middle.x,bar.top()) && stroke.color == display_middle)
            }),
            "actual interpolated P3 strip middle"
        );
        assert_eq!(grades.list()[index as usize], original);
        assert_eq!(menrva_core::gradient_preview_row(original.clone()).unwrap(), row);

        // A real stop tap opens the picker with its original encoded P3
        // coordinate even though the displayed disc is clipped to sRGB.
        frame(&mut editor, pointer(b, true));
        frame(&mut editor, pointer(b, false));
        let (edit, picker, _) = editor.colouring.as_ref().expect("actual stop tap opens picker");
        assert_eq!((edit.index(), edit.stop(), picker.rgb()), (index, 1, raw_b));
        assert_eq!(grades.list()[index as usize], original);
        editor.shut();

        // A real bar tap adds an exact native interpolation coordinate, not
        // the converted display pixel or an sRGB roundtrip of that pixel.
        frame(&mut editor, pointer(middle, true));
        frame(&mut editor, pointer(middle, false));
        let edited = grades.list()[index as usize].clone();
        assert_eq!(edited.interpolation, 3);
        assert_eq!(edited.stops.len(), 3);
        assert_eq!(&edited.stops[..2], &original.stops);
        assert_eq!(edited.stops[2], menrva_core::GradientStop { position: 0.5, rgb: raw_middle });
        assert_eq!(Gradients::open(path).list()[index as usize], edited);
        assert_eq!(session.color(), brush_before);
    }

    #[test]
    fn gradient_native_harmony_uses_declared_basis_not_artwork_profile() {
        use crate::colours::{Colours, MODE_TABS, Mode};
        use crate::compact_colours::{TABS, TITLE};
        use egui::{Context, Event, FullOutput, Modifiers, PointerButton, RawInput};
        use menrva_core::Palettes;

        struct Scratch(std::path::PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        fn stop_point(shape: &egui::Shape, clip: Rect, fill: Color32) -> Option<Pos2> {
            match shape {
                egui::Shape::Circle(c) if c.radius == STOP / 2. - 2. && c.fill == fill && clip.contains(c.center) => {
                    Some(c.center)
                }
                egui::Shape::Vec(children) => children.iter().find_map(|s| stop_point(s, clip, fill)),
                _ => None,
            }
        }
        fn click(run: &mut impl FnMut(&mut GradientMap, Vec<Event>) -> FullOutput, map: &mut GradientMap, at: Pos2) {
            for pressed in [true, false] {
                run(
                    map,
                    vec![
                        Event::PointerMoved(at),
                        Event::PointerButton {
                            pos: at,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                );
            }
            run(map, vec![]);
        }
        fn popup(map: &GradientMap, screen: Rect) -> Rect {
            let (_, picker, tip) = map.colouring.as_ref().expect("actual stop popover");
            let size = picker.size();
            Rect::from_min_size(
                pos2(
                    (tip.x - size.x / 2.).clamp(screen.left(), (screen.right() - size.x).max(screen.left())),
                    (tip.y - size.y).clamp(screen.top(), (screen.bottom() - size.y).max(screen.top())),
                ),
                size,
            )
        }
        fn harmony_tab(map: &GradientMap, screen: Rect) -> Pos2 {
            let rect = popup(map, screen);
            let index = MODE_TABS.iter().position(|(_, _, mode)| *mode == Mode::Harmony).unwrap();
            let width = rect.width() / MODE_TABS.len() as f32;
            pos2(rect.left() + (index as f32 + 0.5) * width, rect.bottom() - crate::panel::ARROW_HEIGHT - TABS / 2.)
        }
        let tick = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos();
        let dir = Scratch(std::env::temp_dir().join(format!("menrva-gradient-harmony-{}-{tick}", std::process::id())));
        std::fs::create_dir(&dir.0).unwrap();
        let seed = 0x80A050;
        let other = 0x2040AE;
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1000., 760.));
        let mut colours = Colours::default();
        colours.palettes = Palettes::open(dir.0.join("palettes.json").to_string_lossy().into_owned());
        let paint_hsv = colours.hsv;
        for profile in [Profile::Srgb, Profile::DisplayP3] {
            for mode in 0..4 {
                let file = dir.0.join(format!("{}-{mode}.json", u8::from(profile.is_p3())));
                let path = file.to_string_lossy().into_owned();
                let library = Gradients::open(path.clone());
                let index = library.add_first();
                library.set_stop_colour(index, 0, seed);
                library.set_stop_colour(index, 1, other);
                library.set_interpolation(index, mode);
                let original = library.list();
                let session = CanvasSession::new(8, 8);
                assert!(session.set_new_profile(profile.name().to_owned()));
                assert_eq!(session.profile(), profile.name());
                let paint_before = session.color();
                session.use_gradients(library.clone());
                let mut shown = session.adjustment_shown();
                shown.gradient = index;
                let ctx = Context::default();
                crate::look::install_fonts(&ctx);
                let mut look = Look::default();
                let mut backdrop = Vec::new();
                let mut time = 0.;
                let mut map = GradientMap::default();
                map.edit(index, &library);
                let warm_frames = (ctx.global_style().animation_time * 60.0).ceil() as usize + 4;
                let mut texture_frames = Vec::new();
                let mut frame = |map: &mut GradientMap, events: Vec<Event>| {
                    time += 1. / 60.;
                    backdrop.clear();
                    let mut out = ctx.run_ui(
                        RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() },
                        |ui| map.show(ui.ctx(), &mut look, &session, &shown, &library, &colours, &mut backdrop),
                    );
                    // This fixture keeps every actual texture publication and retirement
                    // alongside the shape/input observations, without a screen painter.
                    texture_frames.push((
                        std::mem::take(&mut out.textures_delta.set),
                        std::mem::take(&mut out.textures_delta.free),
                    ));
                    assert!(out.textures_delta.is_empty());
                    out
                };
                // Area's sizing frame is invisible; its subsequent fade premultiplies
                // painted stop colors. Let the real panel reach full opacity before
                // sampling its exact RGB and sending the actual pointer input.
                for _ in 0..warm_frames {
                    frame(&mut map, vec![]);
                }
                let out = frame(&mut map, vec![]);
                assert_eq!(map.editing, Some(index));
                assert_eq!(library.list(), original);
                let fill = display_colour(seed, mode);
                let stop =
                    out.shapes.iter().find_map(|s| stop_point(&s.shape, s.clip_rect, fill)).expect("real editor stop");
                click(&mut frame, &mut map, stop);
                let (edit, picker, _) = map.colouring.as_ref().expect("opened actual seed");
                assert_eq!((edit.index(), edit.stop(), picker.rgb(), edit.interpolation()), (index, 0, seed, mode));
                let tab = harmony_tab(&map, screen);
                click(&mut frame, &mut map, tab);
                assert_eq!(
                    popup(&map, screen).height(),
                    TITLE + 10. + 200. + 8. + 36. + TABS + crate::panel::ARROW_HEIGHT,
                    "actual Harmony tab opened"
                );
                // Merely opening and dismissing the Harmony picker cannot
                // rewrite encoded coordinates or choose a different preset.
                click(&mut frame, &mut map, pos2(8., 8.));
                assert!(map.colouring.is_none());
                assert_eq!(library.list(), original);
                assert_eq!(map.editing, Some(index));

                click(&mut frame, &mut map, stop);
                let tab = harmony_tab(&map, screen);
                click(&mut frame, &mut map, tab);
                let rect = popup(&map, screen);
                assert_eq!(rect.height(), TITLE + 10. + 200. + 8. + 36. + TABS + crate::panel::ARROW_HEIGHT);
                // The real 200-point Harmony wheel: hue 0, saturation 0.6,
                // using initial P3 brightness. Then set its brightness to 0.8.
                let wheel_top = rect.top() + TITLE + 10.;
                let at = pos2(rect.left() + 30. + 100. + 60., wheel_top + 100.);
                click(&mut frame, &mut map, at);
                // Independent D65-primary + sRGB transfer oracle, confirmed
                // by the exact pinned Harmony's rounded f32 matrices.
                let p3 = match mode {
                    2 => false,
                    3 => true,
                    _ => profile.is_p3(),
                };
                let (wheel_rgb, brightness_rgb) = if p3 { (0xA04040, 0xCC5252) } else { (0xAC373C, 0xDD464D) };
                assert_eq!(library.list()[index as usize].stops[0].rgb, wheel_rgb, "mode {mode}, {profile:?}");
                let at = pos2(rect.left() + 10. + 240. * 0.8, wheel_top + 200. + 8. + 18.);
                click(&mut frame, &mut map, at);
                assert_eq!(library.list()[index as usize].stops[0].rgb, brightness_rgb, "mode {mode}, {profile:?}");
                let mut expected = original.clone();
                expected[index as usize].stops[0].rgb = brightness_rgb;
                if mode == 3 && profile == Profile::Srgb {
                    // A separate native caller switches the same preset's
                    // basis while two live P3 edits remain in its popup.
                    library.set_interpolation(index, 2);
                    expected[index as usize].interpolation = 2;
                    let bytes = std::fs::read(&file).unwrap();
                    click(&mut frame, &mut map, at);
                    assert!(map.colouring.is_none(), "the old-basis edit was dismissed");
                    assert_eq!(library.list(), expected);
                    assert_eq!(std::fs::read(&file).unwrap(), bytes);
                    // Reopen the actual stop in its new sRGB basis and
                    // exercise two more ordinary live edits successfully.
                    click(&mut frame, &mut map, stop);
                    let (ticket, picker, _) = map.colouring.as_ref().expect("reopened current stop");
                    assert_eq!((ticket.interpolation(), picker.rgb()), (2, 0xCC5252));
                    let tab = harmony_tab(&map, screen);
                    click(&mut frame, &mut map, tab);
                    let rect = popup(&map, screen);
                    let top = rect.top() + TITLE + 10.;
                    click(&mut frame, &mut map, pos2(rect.left() + 190., top + 100.));
                    assert_eq!(library.list()[index as usize].stops[0].rgb, 0xCD4147);
                    click(&mut frame, &mut map, pos2(rect.left() + 10. + 240. * 0.8, top + 226.));
                    expected[index as usize].stops[0].rgb = 0xDD464D;
                }
                click(&mut frame, &mut map, pos2(8., 8.));
                assert!(map.colouring.is_none());
                assert_eq!(map.editing, Some(index));
                assert_eq!(library.list(), expected);
                assert_eq!(Gradients::open(path).list(), expected);
                assert_eq!(session.profile(), profile.name());
                assert_eq!(session.color(), paint_before);
                assert_eq!(colours.hsv, paint_hsv);
                // A real font atlas was published for the shape renderer; inspect
                // the original payloads without replacing or clearing their deltas.
                assert!(texture_frames.iter().any(|(uploads, _)| {
                    uploads.get(&egui::TextureId::default()).is_some_and(|deltas| {
                        deltas.iter().any(|delta| {
                            let egui::ImageData::Color(image) = &delta.image;
                            delta.is_whole() && image.pixels.first() == Some(&Color32::WHITE)
                        })
                    })
                }));
                for (uploads, _frees) in &texture_frames {
                    for delta in uploads.values().flatten() {
                        let egui::ImageData::Color(image) = &delta.image;
                        assert_eq!(image.pixels.len(), image.size[0] * image.size[1]);
                    }
                }
            }
        }
    }
}
