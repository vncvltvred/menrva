//! Help's Advanced settings: the app's own settings, apart from the canvas, on a page of their own
//! over everything, as the Android app's (SettingsActivity.kt): the app's language, an artwork
//! opening as it was left, fitting the canvas inside the interface, no time-lapse for new artworks,
//! simplified undos, paint moved off the canvas kept, the maximum speed distance, what an artwork
//! dragged out becomes, the touch companion, colour names, feedback sounds and tap assistance; and,
//! on a computer of several GPUs, which to draw with. Kept with the Prefs tab's.

use menrva_core::tr;

use crate::scroll::ScrollArea;
use egui::{Align2, Color32, Id, Order, Rect, Sense, Stroke, UiBuilder, Vec2, pos2, vec2};

use crate::look::{Weight, argb, text};
use crate::prefs::{DRAG_FORMATS, DRAG_IMAGE_FORMATS, Prefs};

const BACK: u32 = 0xFF000000;
const GROUP: u32 = 0xFF1C1C1E;
const INK: u32 = 0xFFFFFFFF;
const DIM: u32 = 0xFF8E8E93;
const LINE: u32 = 0xFF38383A;
const BLUE: u32 = 0xFF0A84FF;
/// The page's column at most this wide, its contents this far in.
const WIDTH: f32 = 640.0;
const MARGIN: f32 = 24.0;

/// A switch the page sets.
#[derive(Clone, Copy)]
enum Setting {
    OrientationMemory,
    FitInside,
    NoTimeLapse,
    SimplifiedUndos,
    KeepOffCanvas,
    TouchCompanion,
    ColourNames,
    FeedbackSounds,
    TapAssistance,
}

impl Setting {
    fn of(self, p: &mut Prefs) -> &mut bool {
        match self {
            Setting::OrientationMemory => &mut p.orientation_memory,
            Setting::FitInside => &mut p.fit_inside,
            Setting::NoTimeLapse => &mut p.no_time_lapse,
            Setting::SimplifiedUndos => &mut p.simplified_undos,
            Setting::KeepOffCanvas => &mut p.keep_off_canvas,
            Setting::TouchCompanion => &mut p.touch_companion,
            Setting::ColourNames => &mut p.colour_names,
            Setting::FeedbackSounds => &mut p.feedback_sounds,
            Setting::TapAssistance => &mut p.tap_assistance,
        }
    }
}

/// A choice the page sets, one of its options.
#[derive(Clone, Copy)]
enum Pick {
    DragFormat,
    DragImageFormat,
}

impl Pick {
    fn of(self, p: &mut Prefs) -> &mut usize {
        match self {
            Pick::DragFormat => &mut p.drag_format,
            Pick::DragImageFormat => &mut p.drag_image_format,
        }
    }

    fn options(self) -> &'static [&'static str] {
        match self {
            Pick::DragFormat => &DRAG_FORMATS,
            Pick::DragImageFormat => &DRAG_IMAGE_FORMATS,
        }
    }
}

/// A row of the page: a switch with its name and what it does, the speed distance's slider with
/// what it does, or a choice with its name (its value beside it opening a menu of the options).
enum Row {
    Toggle(Setting, &'static str, &'static str),
    SpeedDistance(&'static str),
    Choice(Pick, &'static str),
}

/// The groups of rows, each under its heading (none for "").
const GROUPS: [(&str, &[Row]); 5] = [
    (
        "",
        &[
            Row::Toggle(
                Setting::OrientationMemory,
                menrva_core::message!("Canvas Orientation Memory"),
                menrva_core::message!("An artwork opens zoomed and turned as it was left."),
            ),
            Row::Toggle(
                Setting::FitInside,
                menrva_core::message!("Fit Canvas Inside Interface"),
                menrva_core::message!("A fitted canvas keeps clear of the top bar and the sidebar."),
            ),
        ],
    ),
    (
        "",
        &[
            Row::Toggle(
                Setting::NoTimeLapse,
                menrva_core::message!("Disable Time-lapse"),
                menrva_core::message!("New artworks don't record their time-lapse."),
            ),
            Row::Toggle(
                Setting::SimplifiedUndos,
                menrva_core::message!("Simplified Undos"),
                menrva_core::message!("Strokes made in an adjustment undo together once it is left."),
            ),
            Row::Toggle(
                Setting::KeepOffCanvas,
                menrva_core::message!("Keep Paint Moved Off Canvas"),
                menrva_core::message!(
                    "Paint moved past the canvas's edge stays with its layer, to bring back later. Off, it is cut off."
                ),
            ),
        ],
    ),
    (
        menrva_core::message!("Maximum Speed Distance"),
        &[Row::SpeedDistance(menrva_core::message!(
            "How far the pen moves before a brush's speed dynamics count it as fast."
        ))],
    ),
    (
        menrva_core::message!("Drag and Drop export"),
        &[
            Row::Choice(Pick::DragFormat, menrva_core::message!("Preferred file format")),
            Row::Choice(Pick::DragImageFormat, menrva_core::message!("Preferred image format")),
        ],
    ),
    (
        menrva_core::message!("Accessibility"),
        &[
            Row::Toggle(
                Setting::TouchCompanion,
                menrva_core::message!("Single Touch Gestures Companion"),
                menrva_core::message!("A floating bar of undo, redo, zoom, move and fit for one finger."),
            ),
            Row::Toggle(
                Setting::ColourNames,
                menrva_core::message!("Color Description Notifications"),
                menrva_core::message!("A message names the colour once it stops changing."),
            ),
            Row::Toggle(
                Setting::FeedbackSounds,
                menrva_core::message!("Feedback Sounds"),
                menrva_core::message!("Undo, redo, tools and panels click as they are used."),
            ),
            Row::Toggle(
                Setting::TapAssistance,
                menrva_core::message!("Tap Assistance - Initial Touch Location Support"),
                menrva_core::message!("A tap lands where the finger first touched, even if it drifts before lifting."),
            ),
        ],
    ),
];

/// The speed distance's range.
const SPEED_MIN: f32 = 0.25;
const SPEED_MAX: f32 = 1.0;

/// What the page did.
pub enum Said {
    /// A setting changed (kept already).
    Changed,
    Licences,
    Done,
}

/// The page over the window; what was done on it.
pub fn show(ctx: &egui::Context, prefs: &mut Prefs) -> Option<Said> {
    let screen = ctx.content_rect();
    let mut said = None;
    egui::Area::new(Id::unique("advanced settings"))
        .fixed_pos(screen.min)
        .order(Order::Foreground)
        .fade_in(false)
        .show(ctx, |ui| {
            ui.allocate_rect(screen, Sense::click());
            ui.painter().rect_filled(screen, 0, argb(BACK));
            let width = screen.width().min(WIDTH);
            let column =
                Rect::from_min_size(pos2(screen.center().x - width / 2.0, screen.top()), vec2(width, screen.height()));
            let mut page = ui.new_child(UiBuilder::new().max_rect(column));
            ScrollArea::vertical().id_salt("advanced settings").show(&mut page, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                ui.add_space(MARGIN);
                let (title, _) = ui.allocate_exact_size(vec2(width, 36.0), Sense::hover());
                let inner = title.shrink2(vec2(MARGIN, 0.0));
                text(
                    ui.painter(),
                    inner.left_center(),
                    Align2::LEFT_CENTER,
                    tr("Menrva"),
                    30.0,
                    Weight::Bold,
                    argb(INK),
                );
                let done = text(
                    ui.painter(),
                    inner.right_center() - vec2(8.0, 0.0),
                    Align2::RIGHT_CENTER,
                    tr("Done"),
                    17.0,
                    Weight::Regular,
                    argb(BLUE),
                );
                if ui.interact(done.expand(8.0), ui.scope_id().with("done"), Sense::click()).clicked() {
                    said = Some(Said::Done);
                }
                // the app's language, first, as a system's own page for an app puts it
                if language_group(ui, width, prefs) {
                    said = Some(Said::Changed);
                }
                for (k, (heading, rows)) in GROUPS.iter().enumerate() {
                    ui.add_space(24.0);
                    let (h, _) = ui.allocate_exact_size(vec2(width, 16.0), Sense::hover());
                    let words = tr(heading).to_uppercase();
                    text(
                        ui.painter(),
                        h.left_center() + vec2(MARGIN + 16.0, 0.0),
                        Align2::LEFT_CENTER,
                        &words,
                        13.0,
                        Weight::Regular,
                        argb(DIM),
                    );
                    ui.add_space(6.0);
                    let inside = width - 2.0 * MARGIN;
                    let tall: Vec<f32> = rows.iter().map(|r| row_height(ui, r, inside)).collect();
                    let total = tall.iter().sum::<f32>() + (tall.len().saturating_sub(1)) as f32;
                    let (group, _) = ui.allocate_exact_size(vec2(width, total), Sense::hover());
                    let group = group.shrink2(vec2(MARGIN, 0.0));
                    ui.painter().rect_filled(group, 12, argb(GROUP));
                    let mut y = group.top();
                    for (i, (row, h)) in rows.iter().zip(&tall).enumerate() {
                        if i > 0 {
                            let line = Rect::from_min_max(pos2(group.left() + 16.0, y), pos2(group.right(), y + 1.0));
                            ui.painter().rect_filled(line, 0, argb(LINE));
                            y += 1.0;
                        }
                        let at = Rect::from_min_size(pos2(group.left(), y), vec2(group.width(), *h));
                        if draw_row(ui, row, at, prefs, (k, i)) {
                            said = Some(Said::Changed);
                        }
                        y += h;
                    }
                }
                // the GPU to draw with, on a computer of several (see `menrva_gpu::choose_gpu`)
                let gpus = menrva_gpu::gpus_to_choose();
                if gpus.len() > 1 && gpu_group(ui, width, prefs, &gpus) {
                    said = Some(Said::Changed);
                }
                // the licences of what the app is made with
                ui.add_space(24.0);
                let (row, response) = ui.allocate_exact_size(vec2(width, 49.0), Sense::click());
                let row = row.shrink2(vec2(MARGIN, 0.0));
                ui.painter().rect_filled(row, 12, argb(GROUP));
                let cy = row.center().y;
                text(
                    ui.painter(),
                    pos2(row.left() + 16.0, cy),
                    Align2::LEFT_CENTER,
                    tr("Licenses"),
                    17.0,
                    Weight::Regular,
                    argb(INK),
                );
                text(
                    ui.painter(),
                    pos2(row.right() - 16.0, cy),
                    Align2::RIGHT_CENTER,
                    "›",
                    20.0,
                    Weight::Regular,
                    argb(DIM),
                );
                if response.clicked() {
                    said = Some(Said::Licences);
                }
                ui.add_space(MARGIN);
            });
        });
    if crate::ui::escape(ctx) {
        said = Some(Said::Done);
    }
    said
}

/// What a row says under its name or slider, wrapped `width` wide.
fn detail(ui: &egui::Ui, words: &str, width: f32) -> crate::look::TextLayout {
    crate::look::wrapped(ui.painter(), tr(words), 13.0, Weight::Regular, argb(DIM), width)
}

/// How tall `row` is, `width` wide.
fn row_height(ui: &egui::Ui, row: &Row, width: f32) -> f32 {
    match row {
        // a line of the name over what it does, 10 above and below; the switch beside them
        Row::Toggle(_, _, what) => 10.0 + 21.0 + detail(ui, what, width - 32.0 - 63.0 - 12.0).size().y + 10.0,
        // the slider 44 tall over what it does, 6 above and below and 4 under the words
        Row::SpeedDistance(what) => 6.0 + 44.0 + detail(ui, what, width - 32.0).size().y + 4.0 + 6.0,
        // a line of the name, 14 above and below
        Row::Choice(..) => 14.0 + 21.0 + 14.0,
    }
}

/// How far a choice's menu keeps from the window's foot; and the fewest options it shows at once,
/// scrolling through the rest, where the window has less room than its options take.
const MENU_FOOT: f32 = 16.0;
const MENU_FEWEST: f32 = 4.0;

/// How tall a choice's menu of `options` options is, its top at `top` in a window whose foot is at
/// `bottom`: all its options, or as many as there is room for (at least [`MENU_FEWEST`]), the
/// rest scrolled to.
fn menu_height(options: usize, top: f32, bottom: f32) -> f32 {
    let all = 8.0 + 48.0 * options as f32 + 8.0;
    let fewest = 8.0 + 48.0 * MENU_FEWEST + 8.0;
    all.min((bottom - MENU_FOOT - top).max(fewest))
}

/// An option of a choice's menu at `item`, blue if it is the one `chosen`; whether it was tapped.
fn menu_option(ui: &egui::Ui, item: Rect, option: &str, chosen: bool, i: usize) -> bool {
    let ink = if chosen { argb(BLUE) } else { argb(INK) };
    text(
        ui.painter(),
        pos2(item.left() + 12.0, item.center().y),
        Align2::LEFT_CENTER,
        option,
        17.0,
        Weight::Regular,
        ink,
    );
    ui.interact(item, ui.scope_id().with(("choice", i)), Sense::click()).clicked()
}

/// A choice's menu, under its value: the options 48 tall, 12 in, 8 above and below them, the
/// chosen one blue; more than the window has room for scroll. Returns the one tapped; a tap
/// elsewhere closes it (`close`).
fn choice_menu(ui: &egui::Ui, value: Rect, options: &[&str], chosen: usize, close: &mut bool) -> Option<usize> {
    let widest = options
        .iter()
        .map(|o| crate::look::layout_no_wrap(ui.painter(), (*o).into(), Weight::Regular.font(17.0), argb(INK)).size().x)
        .fold(0.0, f32::max);
    let tall = menu_height(options.len(), value.bottom(), ui.ctx().content_rect().bottom());
    let size = vec2((widest + 24.0).max(112.0), tall);
    let menu = Rect::from_min_size(value.left_bottom(), size);
    let scrolls = tall < 8.0 + 48.0 * options.len() as f32 + 8.0;
    let mut tapped = None;
    egui::Area::new(Id::unique("settings choice menu")).fixed_pos(menu.min).order(Order::Tooltip).show(
        ui.ctx(),
        |ui| {
            let shadow =
                egui::epaint::Shadow { offset: [0, 3], blur: 12, spread: 0, color: Color32::from_black_alpha(0x60) };
            ui.painter().add(shadow.as_shape(menu, 4));
            ui.painter().rect_filled(menu, 4, argb(GROUP));
            if !scrolls {
                for (i, option) in options.iter().enumerate() {
                    let item = Rect::from_min_size(
                        pos2(menu.left(), menu.top() + 8.0 + 48.0 * i as f32),
                        vec2(menu.width(), 48.0),
                    );
                    if menu_option(ui, item, option, i == chosen, i) {
                        tapped = Some(i);
                    }
                }
                return;
            }
            // more than there is room for: the options scroll inside the menu, the chosen one in sight
            let inside = menu.shrink2(vec2(0.0, 8.0));
            let mut list = ui.new_child(UiBuilder::new().max_rect(inside));
            list.set_clip_rect(inside);
            let opened = Id::unique("settings-choice-menu-opened");
            let first = list.ctx().data_mut(|d| !std::mem::replace(d.get_temp_mut_or_default::<bool>(opened), true));
            let mut area = ScrollArea::vertical().id_salt("settings-choice-menu-list");
            if first {
                let middle = 48.0 * chosen as f32 + 24.0 - inside.height() / 2.0;
                area = area.vertical_scroll_offset(
                    middle.clamp(0.0, (48.0 * options.len() as f32 - inside.height()).max(0.0)),
                );
            }
            area.show(&mut list, |ui| {
                ui.spacing_mut().item_spacing = Vec2::ZERO;
                for (i, option) in options.iter().enumerate() {
                    let (item, _) = ui.allocate_exact_size(vec2(inside.width(), 48.0), Sense::hover());
                    if menu_option(ui, item, option, i == chosen, i) {
                        tapped = Some(i);
                    }
                }
            });
        },
    );
    let elsewhere =
        ui.ctx().input(|i| i.pointer.any_click() && i.pointer.interact_pos().is_some_and(|p| !menu.contains(p)));
    *close = tapped.is_some() || elsewhere;
    if *close {
        // the next menu opened scrolls to its chosen option again
        ui.ctx().data_mut(|d| d.remove::<bool>(Id::unique("settings-choice-menu-opened")));
    }
    tapped
}

/// Row `row` at `at`; whether its setting changed (and was kept).
fn draw_row(ui: &egui::Ui, row: &Row, at: Rect, prefs: &mut Prefs, id: (usize, usize)) -> bool {
    match row {
        Row::Toggle(setting, name, what) => {
            let words =
                Rect::from_min_max(at.min + vec2(16.0, 10.0), pos2(at.right() - 16.0 - 63.0 - 12.0, at.bottom()));
            let (ink, room) = (argb(INK), words.width());
            crate::look::text_in(ui.painter(), words.min, Align2::LEFT_TOP, tr(name), 17.0, Weight::Regular, ink, room);
            let galley = detail(ui, what, words.width());
            crate::look::draw_layout(ui.painter(), words.min + vec2(0.0, 21.0), galley, argb(DIM));
            let on = *setting.of(prefs);
            crate::transform::switch(ui, pos2(at.right() - 16.0 - 63.0, at.center().y - 14.0), on, ("settings", id));
            if ui.interact(at, ui.scope_id().with(("settings row", id)), Sense::click()).clicked() {
                *setting.of(prefs) = !on;
                prefs.keep();
                return true;
            }
            false
        }
        Row::SpeedDistance(what) => {
            // a thin track and a round knob; pressed or dragged anywhere along it
            let slider = Rect::from_min_max(at.min + vec2(16.0, 6.0), pos2(at.right() - 16.0, at.top() + 6.0 + 44.0));
            let r = 14.0;
            let (x0, x1, y) = (slider.left() + r, slider.right() - r, slider.center().y);
            let response = ui.interact(slider, ui.scope_id().with(("speed distance", id)), Sense::click_and_drag());
            let mut changed = false;
            if response.is_pointer_button_down_on()
                && let Some(p) = response.interact_pointer_pos()
            {
                let part = ((p.x - x0) / (x1 - x0)).clamp(0.0, 1.0);
                prefs.speed_distance = SPEED_MIN + part * (SPEED_MAX - SPEED_MIN);
                changed = true;
            }
            if response.drag_stopped() || response.clicked() {
                prefs.keep();
            }
            let part = ((prefs.speed_distance - SPEED_MIN) / (SPEED_MAX - SPEED_MIN)).clamp(0.0, 1.0);
            let x = x0 + (x1 - x0) * part;
            let painter = ui.painter();
            painter.line_segment([pos2(x0, y), pos2(x1, y)], Stroke::new(4.0, argb(LINE)));
            painter.circle_filled(pos2(x0, y), 2.0, argb(BLUE));
            painter.circle_filled(pos2(x1, y), 2.0, argb(LINE));
            painter.line_segment([pos2(x0, y), pos2(x, y)], Stroke::new(4.0, argb(BLUE)));
            painter.circle_filled(pos2(x, y), r, Color32::WHITE);
            let galley = detail(ui, what, slider.width());
            crate::look::draw_layout(painter, pos2(slider.left(), slider.bottom()), galley, argb(DIM));
            changed
        }
        Row::Choice(pick, name) => {
            let chosen = (*pick.of(prefs)).min(pick.options().len().saturating_sub(1));
            let Some(i) = choice(ui, at, name, pick.options(), chosen, id) else { return false };
            *pick.of(prefs) = i;
            prefs.keep();
            true
        }
    }
}

/// A choice's row at `at`: its `name`, and the option `chosen` of `options` beside it, which opens
/// a menu of them. Returns the option tapped in the menu.
fn choice(ui: &egui::Ui, at: Rect, name: &str, options: &[&str], chosen: usize, id: (usize, usize)) -> Option<usize> {
    let cy = at.center().y;
    let shown = options.get(chosen).copied().unwrap_or_default();
    let value =
        text(ui.painter(), pos2(at.right() - 16.0, cy), Align2::RIGHT_CENTER, shown, 17.0, Weight::Regular, argb(DIM));
    let (name_at, room) = (pos2(at.left() + 16.0, cy), value.left() - 12.0 - (at.left() + 16.0));
    crate::look::text_in(ui.painter(), name_at, Align2::LEFT_CENTER, name, 17.0, Weight::Regular, argb(INK), room);
    // which choice's menu is open (one at a time)
    let key = Id::unique("settings choice open");
    let open = ui.ctx().data(|d| d.get_temp::<Option<(usize, usize)>>(key)).flatten();
    if open == Some(id) {
        let mut close = false;
        let tapped = choice_menu(ui, value, options, chosen, &mut close);
        if close {
            ui.ctx().data_mut(|d| d.insert_temp(key, None::<(usize, usize)>));
        }
        return tapped;
    }
    if ui.interact(at, ui.scope_id().with(("settings row", id)), Sense::click()).clicked() {
        ui.ctx().data_mut(|d| d.insert_temp(key, Some(id)));
    }
    None
}

/// The Language row's options: freshly translated System, then the immutable native autonyms.
/// All the labels are borrowed; the fixed-size reference array needs no per-frame allocation.
const LANGUAGE_OPTIONS: usize = menrva_core::LANGUAGE_CHOICE_COUNT + 1;

fn language_options(system: &str) -> [&str; LANGUAGE_OPTIONS] {
    let mut options = [system; LANGUAGE_OPTIONS];
    for (slot, &(_, name)) in options.iter_mut().skip(1).zip(menrva_core::LANGUAGE_CHOICE_TABLE) {
        *slot = name;
    }
    options
}

/// Which of [`language_options`] the language `picked` (none: System) is.
fn language_shown(picked: Option<&str>) -> usize {
    picked.and_then(menrva_core::language_chosen_tag).map_or(0, |i| i as usize + 1)
}

/// The language option `option` of [`language_options`] picks (none: System).
fn language_picked(option: usize) -> Option<String> {
    option.checked_sub(1).and_then(|i| menrva_core::LANGUAGE_CHOICE_TABLE.get(i)).map(|&(tag, _)| tag.to_owned())
}

/// The Language group, `width` wide: System or a language picked, which the app shows at once and
/// starts in from then on. Whether the pick changed (and was kept).
fn language_group(ui: &mut egui::Ui, width: f32, prefs: &mut Prefs) -> bool {
    // as each group of rows is placed, under a heading of none
    ui.add_space(24.0 + 16.0 + 6.0);
    let (group, _) = ui.allocate_exact_size(vec2(width, 14.0 + 21.0 + 14.0), Sense::hover());
    let group = group.shrink2(vec2(MARGIN, 0.0));
    ui.painter().rect_filled(group, 12, argb(GROUP));
    let options = language_options(tr("System"));
    let shown = language_shown(prefs.language.as_deref());
    let Some(option) = choice(ui, group, tr("Language"), &options, shown, (GROUPS.len() + 1, 0)) else { return false };
    let picked = language_picked(option);
    if picked == prefs.language {
        return false;
    }
    prefs.language = picked;
    prefs.keep();
    // the words follow from the next frame, the system fonts for the language's script leading
    let was = menrva_core::app_language();
    crate::locale::follow(prefs.language.as_deref());
    if crate::look::fonts_follow_language(was, menrva_core::app_language()) {
        crate::look::install_fonts(ui.ctx());
    }
    true
}

/// What the Graphics group says under its row.
const GPU_NOTE: &str = menrva_core::message!(
    "Menrva draws with it from its next start. Automatic takes the graphics card, unless it is \
                        an old or entry-level one and the computer's own graphics are recent."
);

/// The GPU choice's options for `gpus`: Automatic (naming the GPU it takes), then each by name.
fn gpu_options(gpus: &[menrva_gpu::wgpu::AdapterInfo]) -> Vec<String> {
    let best = menrva_gpu::best_gpu(gpus).and_then(|i| gpus.get(i));
    let automatic =
        best.map_or_else(|| tr("Automatic").to_owned(), |g| menrva_core::trf("Automatic ({0})", &[("0", &g.name)]));
    std::iter::once(automatic).chain(gpus.iter().map(|g| g.name.clone())).collect()
}

/// Which of [`gpu_options`] is chosen: the GPU `picked` (vendor, device) where it is one of
/// `gpus`, else Automatic.
fn gpu_chosen(gpus: &[menrva_gpu::wgpu::AdapterInfo], picked: Option<(u32, u32)>) -> usize {
    picked.and_then(|p| gpus.iter().position(|g| (g.vendor, g.device) == p)).map_or(0, |i| i + 1)
}

/// The GPU option `option` of [`gpu_options`] picks (none: Automatic).
fn gpu_picked(gpus: &[menrva_gpu::wgpu::AdapterInfo], option: usize) -> Option<(u32, u32)> {
    option.checked_sub(1).and_then(|i| gpus.get(i)).map(|g| (g.vendor, g.device))
}

/// The Graphics group, `width` wide: the GPU to draw with, of `gpus`, from the next start, and a
/// note saying so. Whether the pick changed (and was kept).
fn gpu_group(ui: &mut egui::Ui, width: f32, prefs: &mut Prefs, gpus: &[menrva_gpu::wgpu::AdapterInfo]) -> bool {
    ui.add_space(24.0);
    let (h, _) = ui.allocate_exact_size(vec2(width, 16.0), Sense::hover());
    let heading = h.left_center() + vec2(MARGIN + 16.0, 0.0);
    text(ui.painter(), heading, Align2::LEFT_CENTER, tr("GRAPHICS"), 13.0, Weight::Regular, argb(DIM));
    ui.add_space(6.0);
    let (group, _) = ui.allocate_exact_size(vec2(width, 14.0 + 21.0 + 14.0), Sense::hover());
    let group = group.shrink2(vec2(MARGIN, 0.0));
    ui.painter().rect_filled(group, 12, argb(GROUP));
    let options = gpu_options(gpus);
    let names: Vec<&str> = options.iter().map(String::as_str).collect();
    let tapped = choice(ui, group, tr("Draw With"), &names, gpu_chosen(gpus, prefs.gpu), (GROUPS.len(), 0));
    ui.add_space(6.0);
    let note = detail(ui, tr(GPU_NOTE), width - 2.0 * MARGIN - 32.0);
    let (under, _) = ui.allocate_exact_size(vec2(width, note.size().y), Sense::hover());
    crate::look::draw_layout(ui.painter(), under.min + vec2(MARGIN + 16.0, 0.0), note, argb(DIM));
    let Some(option) = tapped else { return false };
    let picked = gpu_picked(gpus, option);
    if picked == prefs.gpu {
        return false;
    }
    prefs.gpu = picked;
    prefs.keep();
    // the next start asks again which to draw with, the backend kept for the one before counting
    // for nothing there
    crate::startup::gpu_choice_changed();
    menrva_gpu::prefer_gpu(picked);
    true
}

#[cfg(test)]
mod tests {
    use menrva_gpu::wgpu;

    use super::{gpu_chosen, gpu_options, gpu_picked, language_options, language_picked, language_shown, menu_height};

    /// The Language row: System first, then English and each language named in itself; the one
    /// kept shows as chosen (a kept language of a region as its own), and each option picks its
    /// language back (System none).
    #[test]
    fn the_language_choice_offers_system_then_each_language() {
        let choices = menrva_core::language_choices();
        let options = language_options(super::tr("System"));
        assert_eq!(options.len(), choices.len() + 1);
        assert_eq!(options[0], super::tr("System"));
        assert_eq!(options.get(1..4), Some(&["English", "العربية", "বাংলা"][..]));
        assert!(options.contains(&"Français") && options.contains(&"日本語") && options.contains(&"Deutsch"));
        assert_eq!(language_shown(None), 0);
        assert_eq!(language_picked(0), None);
        for (i, choice) in choices.iter().enumerate() {
            assert_eq!(language_shown(Some(&choice.tag)), i + 1);
            assert_eq!(language_picked(i + 1).as_deref(), Some(choice.tag.as_str()));
        }
        assert_eq!(options.get(language_shown(Some("fr-CA"))), Some(&"Français"));
        assert_eq!(language_picked(choices.len() + 1), None);
    }

    fn former_language_options<'a>(choices: &'a [menrva_core::LanguageChoice], system: &'a str) -> Vec<&'a str> {
        std::iter::once(system).chain(choices.iter().map(|c| c.name.as_str())).collect()
    }

    fn former_language_shown(picked: Option<&str>) -> usize {
        picked.and_then(|tag| menrva_core::language_chosen(vec![tag.to_owned()])).map_or(0, |i| i as usize + 1)
    }

    #[test]
    fn native_settings_language_labels_borrow_one_table_and_follow_current_system_label() {
        use std::{collections::HashSet, hint::black_box, time::Instant};

        const FRAMES: usize = 128;
        let system = String::from("Système");
        // Keep all former allocations alive simultaneously, so allocator reuse cannot mask the
        // old per-frame ownership. The outer test collections are not part of either UI path.
        let old: Vec<_> = (0..FRAMES).map(|_| menrva_core::language_choices()).collect();
        let old_options: Vec<_> = old.iter().map(|choices| former_language_options(choices, &system)).collect();
        let new: Vec<_> = (0..FRAMES).map(|_| language_options(&system)).collect();
        let count = menrva_core::LANGUAGE_CHOICE_COUNT;
        assert_eq!(count, menrva_core::LANGUAGE_CHOICE_TABLE.len());
        assert_eq!(new[0].len(), count + 1);
        let distinct_strings: HashSet<_> =
            old.iter().flat_map(|choices| choices.iter().flat_map(|c| [c.tag.as_ptr(), c.name.as_ptr()])).collect();
        assert_eq!(distinct_strings.len(), FRAMES * count * 2);
        let choice_vectors: HashSet<_> = old.iter().map(|choices| choices.as_ptr()).collect();
        let name_vectors: HashSet<_> = old_options.iter().map(|options| options.as_ptr()).collect();
        assert_eq!(choice_vectors.len(), FRAMES);
        assert_eq!(name_vectors.len(), FRAMES);
        let copied_text: usize = old[0].iter().map(|c| c.tag.len() + c.name.len()).sum();
        let old_payload = old[0].capacity() * std::mem::size_of::<menrva_core::LanguageChoice>()
            + old_options[0].capacity() * std::mem::size_of::<&str>()
            + copied_text;
        for (before, after) in old_options.iter().zip(&new) {
            assert_eq!(before.as_slice(), after.as_slice());
            assert_eq!(after[0].as_ptr(), system.as_ptr());
            for (caption, &(_, canonical_name)) in after[1..].iter().zip(menrva_core::LANGUAGE_CHOICE_TABLE) {
                assert_eq!(caption.as_ptr(), canonical_name.as_ptr(), "the literal, not a heap copy");
            }
        }
        // Not even the System label is cached; swapping its borrowed current translation
        // changes only index zero, with the same exact autonyms and current preference.
        let english = language_options("System");
        let japanese = language_options("システム");
        assert_eq!((english[0], japanese[0], new[0][0]), ("System", "システム", "Système"));
        assert_eq!(&english[1..], &japanese[1..]);
        assert_eq!(&english[1..], &new[0][1..]);
        for tagged in [None, Some(""), Some("fr-CA"), Some("zh-Hant"), Some("es-MX"), Some("EN"), Some("xx")] {
            assert_eq!(language_shown(tagged), former_language_shown(tagged), "{tagged:?}");
        }

        // A bounded same-artifact paired workload. Actual ownership/count assertions above,
        // not elapsed time on a shared machine, establish the removed allocations.
        let iterations = 4096;
        let timed = |former| {
            let start = Instant::now();
            for i in 0..iterations {
                let (tag, _) = menrva_core::LANGUAGE_CHOICE_TABLE[i % count];
                let tag = (i % 3 != 0).then_some(black_box(tag));
                if former {
                    let choices = menrva_core::language_choices();
                    let options = former_language_options(&choices, black_box(&system));
                    black_box(options[former_language_shown(tag)]);
                } else {
                    let options = language_options(black_box(&system));
                    black_box(options[language_shown(tag)]);
                }
            }
            start.elapsed()
        };
        let (former, borrowed) = (timed(true), timed(false));
        println!(
            "NATIVE LANGUAGE OPTIONS: {count} choices; {copied_text} UTF-8 bytes copied per former frame; former Vec capacities and string payload {old_payload} bytes; new fixed references {} bytes; paired {iterations} calls {former:?}/{borrowed:?}",
            std::mem::size_of_val(&new[0])
        );
    }

    #[test]
    fn native_settings_borrowed_language_options_keep_row_menu_glyphs_and_current_choice() {
        use super::{GROUPS, choice};
        use egui::{Pos2, RawInput};

        let fresh = || {
            let ctx = egui::Context::default();
            crate::look::install_fonts_now(&ctx);
            ctx
        };
        let former = fresh();
        let borrowed = fresh();
        let owned = menrva_core::language_choices();
        let id = (GROUPS.len() + 1, 0);
        let draw = |ctx: &egui::Context, options: &[&str], chosen: usize, menu: bool, height: f32, time: f64| {
            // Actual settings choice row and its menu, with real shaped/textured glyphs.
            // No preference write or process-global language mutation in this fixture.
            ctx.data_mut(|data| data.insert_temp(egui::Id::unique("settings choice open"), menu.then_some(id)));
            let raw = RawInput {
                screen_rect: Some(egui::Rect::from_min_size(Pos2::ZERO, egui::vec2(880.0, height))),
                time: Some(time),
                ..Default::default()
            };
            let mut output = ctx.clone().run_ui(raw, |ui| {
                let at = egui::Rect::from_min_size(egui::pos2(100.0, 100.0), egui::vec2(560.0, 49.0));
                ui.allocate_rect(at, egui::Sense::hover());
                assert!(choice(ui, at, super::tr("Language"), options, chosen, id).is_none());
            });
            // Preserve the actual painter commands before comparing this headless fixture.
            let uploads = std::mem::take(&mut output.textures_delta.set);
            let frees = std::mem::take(&mut output.textures_delta.free);
            assert!(output.textures_delta.is_empty());
            (output, uploads, frees)
        };
        for (step, (system, tag, menu, height)) in [
            ("System", None, false, 720.0),
            ("System", Some("fr-CA"), true, 1800.0),
            ("Système", None, false, 720.0),
            ("Système", Some("zh-TW"), true, 720.0),
            ("システム", None, true, 1800.0),
        ]
        .into_iter()
        .enumerate()
        {
            let old = former_language_options(&owned, system);
            let new = language_options(system);
            let old_chosen = former_language_shown(tag);
            let chosen = language_shown(tag);
            assert_eq!(old.as_slice(), new.as_slice());
            assert_eq!(old_chosen, chosen);
            assert_eq!(
                language_picked(chosen),
                chosen.checked_sub(1).and_then(|i| owned.get(i)).map(|c| c.tag.clone())
            );
            let time = (step + 1) as f64 / 60.0;
            let (a, uploads_a, frees_a) = draw(&former, &old, old_chosen, menu, height, time);
            let (b, uploads_b, frees_b) = draw(&borrowed, &new, chosen, menu, height, time);
            let jobs_a = former.tessellate(a.shapes, a.pixels_per_point);
            let jobs_b = borrowed.tessellate(b.shapes, b.pixels_per_point);
            assert!(!jobs_a.is_empty());
            assert_eq!(jobs_a.len(), jobs_b.len());
            for (a, b) in jobs_a.iter().zip(&jobs_b) {
                assert_eq!(a.clip_rect, b.clip_rect);
                let (egui::epaint::Primitive::Mesh(a), egui::epaint::Primitive::Mesh(b)) = (&a.primitive, &b.primitive)
                else {
                    panic!("native settings choice uses ordinary glyph/shape meshes");
                };
                assert_eq!(a.texture_id, b.texture_id);
                assert_eq!(a.indices, b.indices);
                assert_eq!(a.vertices, b.vertices);
            }
            assert_eq!(uploads_a.len(), uploads_b.len());
            for (id, textures) in &uploads_a {
                let new = uploads_b.get(id).expect("matching glyph texture owner");
                assert_eq!(textures.len(), new.len());
                for (a, b) in textures.iter().zip(new) {
                    assert_eq!((a.pos, a.options), (b.pos, b.options));
                    let (egui::ImageData::Color(a), egui::ImageData::Color(b)) = (&a.image, &b.image);
                    assert_eq!(a.size, b.size);
                    assert_eq!(a.pixels, b.pixels);
                }
            }
            assert_eq!(frees_a, frees_b);
        }
    }

    /// A choice's menu shows all its options while the window has room; past it, as many as fit
    /// (never fewer than four), the rest scrolled to.
    #[test]
    fn a_long_choice_menu_stops_at_the_window_s_foot() {
        // the drag formats' five under a row 300 down a window 900 tall: all of them
        assert_eq!(menu_height(5, 300.0, 900.0), 8.0 + 48.0 * 5.0 + 8.0);
        // thirty languages: down to 16 above the foot
        assert_eq!(menu_height(30, 300.0, 900.0), 900.0 - 16.0 - 300.0);
        // a window too short for that: four options still
        assert_eq!(menu_height(30, 800.0, 900.0), 8.0 + 48.0 * 4.0 + 8.0);
    }

    fn gpu(name: &str, vendor: u32, device: u32, device_type: wgpu::DeviceType) -> wgpu::AdapterInfo {
        wgpu::AdapterInfo {
            name: name.to_owned(),
            vendor,
            device,
            ..wgpu::AdapterInfo::new(device_type, wgpu::Backend::Dx12)
        }
    }

    /// The report's PC: Automatic names the Intel GPU it takes over the GT 710; either can be
    /// picked, and the pick shows as chosen; a pick no longer there shows Automatic.
    #[test]
    fn the_gpu_choice_offers_automatic_then_each_gpu() {
        let gpus = [
            gpu("NVIDIA GeForce GT 710", 0x10de, 0x128b, wgpu::DeviceType::DiscreteGpu),
            gpu("Intel(R) UHD Graphics 630", 0x8086, 0x3e92, wgpu::DeviceType::IntegratedGpu),
        ];
        assert_eq!(
            gpu_options(&gpus),
            ["Automatic (Intel(R) UHD Graphics 630)", "NVIDIA GeForce GT 710", "Intel(R) UHD Graphics 630"]
        );
        assert_eq!(gpu_chosen(&gpus, None), 0);
        assert_eq!(gpu_chosen(&gpus, Some((0x10de, 0x128b))), 1);
        assert_eq!(gpu_chosen(&gpus, Some((0x8086, 0x3e92))), 2);
        assert_eq!(gpu_chosen(&gpus, Some((0x1002, 0x73ff))), 0);
        assert_eq!(gpu_picked(&gpus, 0), None);
        assert_eq!(gpu_picked(&gpus, 1), Some((0x10de, 0x128b)));
        assert_eq!(gpu_picked(&gpus, 2), Some((0x8086, 0x3e92)));
        assert_eq!(gpu_picked(&gpus, 3), None);
    }
}
