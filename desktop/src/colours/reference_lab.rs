//! Opt-in, non-destructive native alternative to the geometric Harmony
//! wheel. No CanvasSession writes, document alpha, RGB or palette
//! commands. The same read-only view works in docked, floating and
//! compact pickers. Geometry, sRGB reference and layer study remain
//! explicitly different models.
use super::{HarmonyKind, MODEL_BUTTON, of_hex, srgb};
use crate::look::{Weight, argb, pc, text_in};
use crate::panel::PANEL_TITLE;
use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, Ui, UiBuilder, Vec2, vec2};
use menrva_core::{
    colour_education::{HarmonyPattern, HarmonyTarget, compare_over, harmony_targets},
    munsell::{chips, nearest, notation},
    tr,
};

mod optical;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
enum View {
    #[default]
    Harmony,
    Layer,
    Optics,
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Backing {
    #[default]
    Canvas,
    Second,
    Black,
    White,
}
#[derive(Clone)]
struct Anchor {
    index: usize,
    difference: f64,
    targets: Option<Vec<HarmonyTarget>>,
}
#[derive(Clone, Debug, PartialEq, Eq)]
#[cfg(test)]
enum Report {
    Harmony { anchor: Option<usize>, targets: Option<Vec<HarmonyTarget>> },
    Layer(menrva_core::colour_education::LayerComparison),
}
pub(crate) struct ReferenceLab {
    pub(crate) open: bool,
    view: View,
    backing: Backing,
    opacity: u8,
    optical: optical::OpticalState,
    cache: Option<(u32, HarmonyKind, Option<Anchor>)>,
    #[cfg(test)]
    nearest_searches: usize,
    #[cfg(test)]
    toggle_rect: Option<Rect>,
    #[cfg(test)]
    harmony_rect: Option<Rect>,
    #[cfg(test)]
    layer_rect: Option<Rect>,
    #[cfg(test)]
    optics_rect: Option<Rect>,
    #[cfg(test)]
    black_rect: Option<Rect>,
    #[cfg(test)]
    quarter_rect: Option<Rect>,
    #[cfg(test)]
    last: Option<Report>,
}
impl Default for ReferenceLab {
    fn default() -> Self {
        Self {
            open: false,
            view: View::Harmony,
            backing: Backing::Canvas,
            opacity: 50,
            optical: optical::OpticalState::default(),
            cache: None,
            #[cfg(test)]
            nearest_searches: 0,
            #[cfg(test)]
            toggle_rect: None,
            #[cfg(test)]
            harmony_rect: None,
            #[cfg(test)]
            layer_rect: None,
            #[cfg(test)]
            optics_rect: None,
            #[cfg(test)]
            black_rect: None,
            #[cfg(test)]
            quarter_rect: None,
            #[cfg(test)]
            last: None,
        }
    }
}
fn pattern(kind: HarmonyKind) -> HarmonyPattern {
    match kind {
        HarmonyKind::Complementary => HarmonyPattern::Complementary,
        HarmonyKind::SplitComplementary => HarmonyPattern::SplitComplementary,
        HarmonyKind::Analogous => HarmonyPattern::Analogous,
        HarmonyKind::Triadic => HarmonyPattern::Triadic,
        HarmonyKind::Tetradic => HarmonyPattern::Tetradic,
    }
}
fn label(ui: &mut Ui, message: impl Into<String>) {
    ui.label(egui::RichText::new(message.into()).color(argb(PANEL_TITLE)).size(12.0));
}
fn tile(ui: &mut Ui, size: Vec2, rgb: Option<u32>, outside: bool) -> Rect {
    let (r, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.painter().rect_filled(r, 4, rgb.map_or(argb(MODEL_BUTTON), |c| srgb(of_hex(c))));
    ui.painter().rect_stroke(r, 4, Stroke::new(1., argb(PANEL_TITLE)), StrokeKind::Inside);
    if outside {
        for (a, b) in [(r.left_top(), r.right_bottom()), (r.right_top(), r.left_bottom())] {
            ui.painter().line_segment([a, b], Stroke::new(3., Color32::BLACK));
            ui.painter().line_segment([a, b], Stroke::new(1., Color32::WHITE));
        }
    }
    r
}
impl ReferenceLab {
    /// The callers reserve a real header/margin rectangle which does not
    /// cover any of the legacy hue or brightness control's hit region.
    pub(crate) fn toggle(&mut self, ui: &Ui, rect: Rect, compact: bool) {
        let message = match (self.open, compact) {
            (true, true) => tr("W"),
            (true, false) => tr("Wheel"),
            (false, true) => tr("Lab"),
            (false, false) => tr("Color lab"),
        };
        let response = ui.interact(rect, ui.scope_id().with("reference harmony toggle"), Sense::click());
        let fill = if self.open { argb(pc::ACCENT) } else { argb(MODEL_BUTTON) };
        ui.painter().rect_filled(rect, 4, fill);
        let ink = if self.open { Color32::WHITE } else { argb(PANEL_TITLE) };
        text_in(
            ui.painter(),
            rect.center(),
            Align2::CENTER_CENTER,
            message,
            11.0,
            Weight::Medium,
            ink,
            rect.width() - 2.,
        );
        if response.has_focus() {
            ui.painter().rect_stroke(rect, 4, Stroke::new(2., argb(PANEL_TITLE)), StrokeKind::Inside);
        }
        let description = if self.open {
            tr("Return to the geometric harmony wheel")
        } else {
            tr("Open the Munsell harmony, opacity and optical studies lab")
        };
        response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, self.open, description));
        let response = response.on_hover_text(description);
        if response.clicked() {
            self.open = !self.open;
        }
        #[cfg(test)]
        {
            self.toggle_rect = Some(rect);
        }
    }
    fn sync(&mut self, rgb: u32, kind: HarmonyKind) {
        // The nearest display anchor and its exact ΔE depend only on the
        // exact RGB code and immutable atlas. A new harmony pattern changes
        // only its discrete page targets, not this nearest-color search.
        if let Some((cached_rgb, cached_kind, anchor)) = self.cache.as_mut()
            && *cached_rgb == rgb
        {
            if *cached_kind != kind {
                *cached_kind = kind;
                if let Some(a) = anchor {
                    a.targets = harmony_targets(a.index, pattern(kind));
                }
            }
            return;
        }
        #[cfg(test)]
        {
            self.nearest_searches += 1;
        }
        let anchor = nearest(rgb).map(|(index, difference)| Anchor {
            index,
            difference,
            targets: harmony_targets(index, pattern(kind)),
        });
        self.cache = Some((rgb, kind, anchor));
    }
    /// Background is (actual stored sRGB color, document visibility).
    /// Compact edits which are not attached to a canvas can use fixed
    /// backgrounds, without suggesting hidden access to one.
    pub(crate) fn show(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        rgb: u32,
        kind: HarmonyKind,
        canvas: Option<(u32, bool)>,
        secondary: Option<u32>,
    ) {
        if !rect.is_positive() {
            return;
        }
        ui.scope_builder(UiBuilder::new().max_rect(rect), |ui| {
            ui.set_clip_rect(ui.clip_rect().intersect(rect));
            ui.set_max_width(rect.width());
            ui.set_min_width(rect.width());
            ui.horizontal_wrapped(|ui| {
                let harmony = ui.selectable_label(self.view == View::Harmony, tr("Munsell"));
                #[cfg(test)]
                {
                    self.harmony_rect = Some(harmony.rect);
                }
                if harmony.clicked() {
                    self.view = View::Harmony;
                }
                let layer = ui.selectable_label(self.view == View::Layer, tr("Layer study"));
                #[cfg(test)]
                {
                    self.layer_rect = Some(layer.rect);
                }
                if layer.clicked() {
                    self.view = View::Layer;
                }
                let optics = ui.selectable_label(self.view == View::Optics, tr("Optics"));
                #[cfg(test)]
                {
                    self.optics_rect = Some(optics.rect);
                }
                if optics.clicked() {
                    self.view = View::Optics;
                }
            });
            let remaining = (rect.bottom() - ui.cursor().top()).max(10.);
            egui::ScrollArea::vertical()
                .id_salt(("native reference lab", self.view))
                .max_height(remaining)
                .auto_shrink([false, false])
                .show(ui, |ui| match self.view {
                    View::Harmony => self.harmony(ui, rgb, kind),
                    View::Layer => self.layer(ui, rgb, canvas, secondary),
                    View::Optics => {
                        #[cfg(test)]
                        {
                            self.last = None;
                        }
                        self.optical.show(ui, rgb, canvas, secondary);
                    }
                });
        });
    }
    fn harmony(&mut self, ui: &mut Ui, rgb: u32, kind: HarmonyKind) {
        self.sync(rgb, kind);
        let anchor = self.cache.as_ref().and_then(|(_, _, a)| a.as_ref());
        #[cfg(test)]
        {
            self.last = Some(Report::Harmony {
                anchor: anchor.map(|a| a.index),
                targets: anchor.and_then(|a| a.targets.clone()),
            });
        }
        label(ui, tr("Munsell hue pages · fixed V/C"));
        label(ui, tr("Real atlas samples only; no interpolation or automatic recoloring."));
        ui.horizontal(|ui| {
            tile(ui, vec2(36., 26.), Some(rgb), false);
            label(ui, format!("{} #{rgb:06X}", tr("Current display color")));
        });
        let Some(a) = anchor else {
            label(ui, tr("Atlas unavailable"));
            return;
        };
        let Some(c) = chips().get(a.index) else {
            return;
        };
        ui.horizontal(|ui| {
            tile(ui, vec2(36., 26.), Some(c.rgb), !c.in_gamut);
            ui.vertical(|ui| {
                label(ui, tr("Nearest sRGB display anchor"));
                label(ui, format!("{} · ΔE₀₀ {:.2}", notation(c), a.difference));
            });
        });
        label(ui, kind.label());
        let Some(targets) = &a.targets else {
            label(ui, tr("Neutral has no hue-page harmony. Select a chromatic color to compare."));
            return;
        };
        label(ui, tr("Nominal turns are rounded to discrete pages, not HSB angles."));
        for target in targets {
            let sample = target.sample.and_then(|i| chips().get(i));
            ui.horizontal(|ui| {
                tile(ui, vec2(40., 30.), sample.map(|v| v.rgb), sample.is_some_and(|v| !v.in_gamut));
                ui.vertical(|ui| {
                    label(ui, format!("{} · {:+} {}", target.target_notation(), target.page_offset, tr("pages")));
                    match sample {
                        None => label(ui, tr("Missing atlas coordinate")),
                        Some(c) if !c.in_gamut => {
                            label(ui, format!("#{:06X} · {}", c.rgb, tr("Outside sRGB; clipped preview")))
                        }
                        Some(c) => label(ui, format!("#{:06X} · {}", c.rgb, tr("Actual atlas sample"))),
                    }
                });
            });
        }
    }
    fn layer(&mut self, ui: &mut Ui, rgb: u32, canvas: Option<(u32, bool)>, secondary: Option<u32>) {
        // A missing canvas or second color is never assigned an invented
        // app-owned color; choose the explicit white study background.
        if self.backing == Backing::Canvas && canvas.is_none() || self.backing == Backing::Second && secondary.is_none()
        {
            self.backing = Backing::White;
        }
        label(ui, tr("Opaque sRGB background · one uniform layer"));
        ui.horizontal_wrapped(|ui| {
            for (b, name, enabled) in [
                (Backing::Canvas, tr("Canvas"), canvas.is_some()),
                (Backing::Second, tr("Second color"), secondary.is_some()),
                (Backing::Black, tr("Black"), true),
                (Backing::White, tr("White"), true),
            ] {
                let r = ui.add_enabled_ui(enabled, |ui| ui.selectable_label(self.backing == b, name)).inner;
                #[cfg(test)]
                if b == Backing::Black {
                    self.black_rect = Some(r.rect);
                }
                if r.clicked() {
                    self.backing = b;
                }
            }
        });
        let back = match self.backing {
            Backing::Canvas => canvas.map_or(0xffffff, |(c, _)| c),
            Backing::Second => secondary.unwrap_or(0xffffff),
            Backing::Black => 0,
            Backing::White => 0xffffff,
        };
        if self.backing == Backing::Canvas && canvas.is_some_and(|(_, visible)| !visible) {
            label(ui, tr("Stored canvas background is hidden; only shown in this study."));
        }
        ui.horizontal_wrapped(|ui| {
            tile(ui, vec2(32., 22.), Some(rgb), false);
            label(ui, format!("{} #{rgb:06X}", tr("Foreground")));
            tile(ui, vec2(32., 22.), Some(back), false);
            label(ui, format!("{} #{back:06X}", tr("Backing")));
        });
        label(ui, format!("{} {}%", tr("Study opacity"), self.opacity));
        ui.horizontal_wrapped(|ui| {
            for n in [0_u8, 25, 50, 75, 100] {
                let r = ui.selectable_label(self.opacity == n, format!("{n}%"));
                #[cfg(test)]
                if n == 25 {
                    self.quarter_rect = Some(r.rect);
                }
                if r.clicked() {
                    self.opacity = n;
                }
            }
        });
        ui.add(egui::Slider::new(&mut self.opacity, 0..=100).show_value(false));
        let Some(r) = compare_over(rgb, back, self.opacity) else {
            return;
        };
        #[cfg(test)]
        {
            self.last = Some(Report::Layer(r));
        }
        let w = (ui.available_width() / 2. - 5.).max(36.);
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                label(ui, tr("Encoded RGB"));
                tile(ui, vec2(w, 40.), Some(r.encoded), false);
                label(ui, format!("#{:06X}", r.encoded));
            });
            ui.vertical(|ui| {
                label(ui, tr("Linear light"));
                tile(ui, vec2(w, 40.), Some(r.linear), false);
                label(ui, format!("#{:06X}", r.linear));
            });
        });
        label(
            ui,
            tr("Both output alpha 100% over this opaque backing. Study opacity is independent of the brush and layer."),
        );
        label(
            ui,
            tr(
                "Display compositing exercise only; not actual document blend modes, pigments or physical paint recipes.",
            ),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::colours::{Colours, Mode, to_hex};
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput, pos2};
    use menrva_core::CanvasSession;
    fn pointer(at: Pos2, pressed: bool) -> Vec<Event> {
        vec![
            Event::PointerMoved(at),
            Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
        ]
    }
    #[test]
    fn native_harmony_pattern_reuses_exact_rgb_anchor_without_crossing_optical_context() {
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut lab = ReferenceLab { open: true, ..ReferenceLab::default() };
        let rect = Rect::from_min_size(pos2(16., 16.), vec2(490., 654.));
        let mut step = 0;
        let mut run = |lab: &mut ReferenceLab, rgb, kind, canvas, secondary, events: Vec<Event>| {
            step += 1;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(540., 700.))),
                time: Some(f64::from(step) / 60.),
                events,
                ..Default::default()
            };
            let mut out = ctx.clone().run_ui(raw, |ui| lab.show(ui, rect, rgb, kind, canvas, secondary));
            out.textures_delta.clear();
        };
        let rgb = 0x35547b;
        let (id, difference) = nearest(rgb).expect("embedded atlas required");
        assert!(chips()[id].hue.is_some());
        let exact = |lab: &ReferenceLab, rgb: u32, kind: HarmonyKind, expected_searches: usize| {
            let expected = nearest(rgb).expect("actual direct atlas lookup");
            let (current, selected, anchor) = lab.cache.as_ref().unwrap();
            let anchor = anchor.as_ref().expect("real anchor");
            assert_eq!((*current, *selected), (rgb, kind));
            assert_eq!(anchor.index, expected.0);
            assert_eq!(anchor.difference.to_bits(), expected.1.to_bits());
            assert_eq!(anchor.targets, harmony_targets(expected.0, pattern(kind)));
            assert_eq!(lab.last, Some(Report::Harmony { anchor: Some(expected.0), targets: anchor.targets.clone() }));
            assert_eq!(lab.nearest_searches, expected_searches);
        };
        // The same actual shown RGB through all five distinct harmony selections,
        // plus independently changing canvas/backing/secondary context inputs.
        for (i, kind) in HarmonyKind::ALL.into_iter().enumerate() {
            run(&mut lab, rgb, kind, Some((0x111111 * i as u32, i % 2 == 0)), Some(0x880000 + i as u32), vec![]);
            exact(&lab, rgb, kind, 1);
        }
        run(&mut lab, rgb, HarmonyKind::Complementary, None, None, vec![]);
        exact(&lab, rgb, HarmonyKind::Complementary, 1);
        let candidates = chips().iter().filter(|c| c.in_gamut).count();
        assert!(candidates > 1000);

        // Actual native tab clicks. Layer and optical context own their own
        // displayed colors, opacity and pinning; they must not call or overwrite
        // the harmony cache when their inputs change.
        let other = 0xa94317;
        let layer = lab.layer_rect.unwrap().center();
        for events in [pointer(layer, true), pointer(layer, false), vec![]] {
            run(&mut lab, rgb, HarmonyKind::Complementary, Some((0xabcdef, true)), None, events);
        }
        assert_eq!(lab.view, View::Layer);
        run(&mut lab, other, HarmonyKind::Triadic, Some((0x123456, false)), Some(0x987654), vec![]);
        assert_eq!(lab.last, compare_over(other, 0x123456, 50).map(Report::Layer));
        assert_eq!(lab.nearest_searches, 1);
        assert_eq!(lab.cache.as_ref().unwrap().0, rgb);
        let optics = lab.optics_rect.unwrap().center();
        for events in [pointer(optics, true), pointer(optics, false), vec![]] {
            run(&mut lab, other, HarmonyKind::Triadic, Some((0xcc4411, true)), Some(0x1100ff), events);
        }
        assert_eq!(lab.view, View::Optics);
        assert!(matches!(lab.optical.last.as_ref(), Some(optical::Report::Context { target, .. }) if *target == other));
        run(&mut lab, 0x224466, HarmonyKind::Tetradic, Some((0x556677, false)), None, vec![]);
        assert!(matches!(lab.optical.last.as_ref(), Some(optical::Report::Context { target, .. }) if *target == other));
        assert_eq!(lab.nearest_searches, 1);
        assert_eq!(lab.cache.as_ref().unwrap().0, rgb);
        let harmony = lab.harmony_rect.unwrap().center();
        for events in [pointer(harmony, true), pointer(harmony, false), vec![]] {
            run(&mut lab, rgb, HarmonyKind::Tetradic, None, None, events);
        }
        assert_eq!(lab.view, View::Harmony);
        exact(&lab, rgb, HarmonyKind::Tetradic, 1);
        let anchor = lab.cache.as_ref().unwrap().2.as_ref().unwrap();
        assert_eq!(anchor.difference.to_bits(), difference.to_bits());

        // A genuinely different RGB can map to the same atlas chip. Its ΔE
        // still must be recomputed from that exact RGB, not cached by chip ID.
        let adjacent = (0..24)
            .map(|bit| rgb ^ (1u32 << bit))
            .find(|&c| nearest(c).is_some_and(|(i, d)| i == id && d.to_bits() != difference.to_bits()))
            .expect("actual different RGB sharing the same atlas anchor");
        run(&mut lab, adjacent, HarmonyKind::Analogous, None, None, vec![]);
        exact(&lab, adjacent, HarmonyKind::Analogous, 2);
        run(&mut lab, adjacent, HarmonyKind::Triadic, None, None, vec![]);
        exact(&lab, adjacent, HarmonyKind::Triadic, 2);

        // Neutral None targets are a valid cached result, not a cue to repeat
        // a nearest-color scan for each alternative pattern.
        run(&mut lab, 0, HarmonyKind::Complementary, None, None, vec![]);
        exact(&lab, 0, HarmonyKind::Complementary, 3);
        assert!(lab.cache.as_ref().unwrap().2.as_ref().unwrap().targets.is_none());
        run(&mut lab, 0, HarmonyKind::SplitComplementary, None, None, vec![]);
        exact(&lab, 0, HarmonyKind::SplitComplementary, 3);
        // Bounded single RGB ownership: genuinely change back, scan once.
        run(&mut lab, rgb, HarmonyKind::SplitComplementary, None, None, vec![]);
        exact(&lab, rgb, HarmonyKind::SplitComplementary, 4);
        eprintln!(
            "NATIVE HARMONY RGB/cache owner: {candidates} in-gamut candidates per actual nearest search; four distinct-source admissions, no extra pattern/context scans"
        );
    }

    #[test]
    fn colour_education_native_harmony_and_layer_lab_leave_actual_document_unchanged() {
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let (mut look, mut drop) = (crate::look::Look::default(), crate::colour_drop::ColourDrop::default());
        let session = CanvasSession::new(64, 64);
        let mut colours = Colours { mode: Mode::Harmony, harmony: HarmonyKind::Triadic, ..Colours::default() };
        let rgb = 0x35547b;
        colours.set_rgb(&session, rgb);
        session.set_brush_opacity(0.37);
        let backing = 0xcc4099;
        let [r, g, b] = of_hex(backing);
        assert!(session.set_background_color(r, g, b, true));
        session.set_background_visible(false);
        colours.panel_shown(true);
        let info = session.info();
        let background = session.background();
        let layers = session.layers();
        let paint = session.color();
        let secondary = colours.secondary;
        let history = colours.history.colours();
        let palettes = colours.palettes.list();
        let default_palette = colours.palettes.default_palette();
        let button = Rect::from_min_size(pos2(1000., 10.), vec2(40., 40.));
        let mut history_shown = true;
        let mut step = 0;
        let mut run = |colours: &mut Colours, events: Vec<Event>| {
            step += 1;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200., 900.))),
                time: Some(f64::from(step) / 60.),
                events,
                ..Default::default()
            };
            let mut out = ctx.clone().run_ui(raw, |ui| {
                colours.show(ui.ctx(), &mut look, &session, &mut drop, button, &mut history_shown, &mut Vec::new());
            });
            out.textures_delta.clear();
        };
        fn click(run: &mut impl FnMut(&mut Colours, Vec<Event>), c: &mut Colours, at: Pos2) {
            run(c, vec![Event::PointerMoved(at)]);
            run(c, pointer(at, true));
            run(c, pointer(at, false));
            run(c, vec![]);
        }
        run(&mut colours, vec![]);
        run(&mut colours, vec![]);
        assert!(!colours.pickers.reference_lab.open);
        assert!(colours.pickers.reference_lab.last.is_none());
        assert!(!colours.takes_keys());
        let at = colours.pickers.reference_lab.toggle_rect.unwrap().center();
        click(&mut run, &mut colours, at);
        assert!(colours.pickers.reference_lab.open && colours.takes_keys());
        assert!(!colours.modal());
        let anchor = nearest(rgb).unwrap().0;
        assert_eq!(
            colours.pickers.reference_lab.last,
            Some(Report::Harmony { anchor: Some(anchor), targets: harmony_targets(anchor, HarmonyPattern::Triadic) })
        );
        assert_eq!(to_hex(colours.rgb()), rgb);
        let at = colours.pickers.reference_lab.layer_rect.unwrap().center();
        click(&mut run, &mut colours, at);
        assert_eq!(colours.pickers.reference_lab.last, compare_over(rgb, backing, 50).map(Report::Layer));
        let at = colours.pickers.reference_lab.black_rect.unwrap().center();
        click(&mut run, &mut colours, at);
        let at = colours.pickers.reference_lab.quarter_rect.unwrap().center();
        click(&mut run, &mut colours, at);
        assert_eq!(colours.pickers.reference_lab.last, compare_over(rgb, 0, 25).map(Report::Layer));
        let at = colours.pickers.reference_lab.toggle_rect.unwrap().center();
        click(&mut run, &mut colours, at);
        assert!(!colours.pickers.reference_lab.open && !colours.takes_keys());
        let after = session.info();
        assert_eq!(
            (after.revision, after.opacity, after.can_undo, after.can_redo),
            (info.revision, info.opacity, info.can_undo, info.can_redo)
        );
        assert_eq!(session.layers(), layers);
        assert_eq!(session.background(), background);
        assert_eq!(session.color(), paint);
        assert_eq!(to_hex(colours.rgb()), rgb);
        assert_eq!(colours.secondary, secondary);
        assert_eq!(colours.history.colours(), history);
        assert_eq!(colours.palettes.list(), palettes);
        assert_eq!(colours.palettes.default_palette(), default_palette);
    }
    #[test]
    fn colour_education_native_narrow_study_neutral_and_no_canvas_background() {
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut lab = ReferenceLab { open: true, ..ReferenceLab::default() };
        let rect = Rect::from_min_size(pos2(16., 16.), vec2(224., 246.));
        let mut n = 0;
        let mut run = |lab: &mut ReferenceLab, events: Vec<Event>| {
            n += 1;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(280., 300.))),
                time: Some(f64::from(n) / 60.),
                events,
                ..Default::default()
            };
            let mut out = ctx.clone().run_ui(raw, |ui| lab.show(ui, rect, 0, HarmonyKind::Complementary, None, None));
            out.textures_delta.clear();
        };
        run(&mut lab, vec![]);
        run(&mut lab, vec![]);
        let anchor = nearest(0).unwrap().0;
        assert!(chips()[anchor].hue.is_none());
        assert_eq!(lab.last, Some(Report::Harmony { anchor: Some(anchor), targets: None }));
        let at = lab.layer_rect.unwrap().center();
        run(&mut lab, pointer(at, true));
        run(&mut lab, pointer(at, false));
        run(&mut lab, vec![]);
        assert_eq!(lab.last, compare_over(0, 0xffffff, 50).map(Report::Layer));
        assert_eq!(lab.backing, Backing::White);
    }

    #[test]
    fn colour_education_native_optics_docked_tab_and_pin_leave_the_actual_document_unchanged() {
        use crate::colours::{Colours, Mode, to_hex};
        use menrva_core::optical_study::{self as optics, Fraction, Pattern};
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let (mut look, mut drop) = (crate::look::Look::default(), crate::colour_drop::ColourDrop::default());
        let session = CanvasSession::new(64, 64);
        let mut colours = Colours { mode: Mode::Harmony, ..Colours::default() };
        let original = 0x35547b;
        colours.set_rgb(&session, original);
        session.set_brush_opacity(0.37);
        let [r, g, b] = of_hex(0xcc4099);
        assert!(session.set_background_color(r, g, b, true));
        session.set_background_visible(false);
        colours.panel_shown(true);
        let initial = session.info();
        let layers = session.layers();
        let background = session.background();
        let paint = session.color();
        let secondary = colours.secondary;
        let history = colours.history.colours();
        let palettes = colours.palettes.list();
        let default = colours.palettes.default_palette();
        let button = Rect::from_min_size(pos2(1000., 10.), vec2(40., 40.));
        let mut history_shown = true;
        let mut step = 0;
        let mut run = |colours: &mut Colours, events: Vec<Event>| {
            step += 1;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1200., 900.))),
                time: Some(f64::from(step) / 60.),
                events,
                ..Default::default()
            };
            let mut out = ctx.clone().run_ui(raw, |ui| {
                colours.show(ui.ctx(), &mut look, &session, &mut drop, button, &mut history_shown, &mut Vec::new());
            });
            out.textures_delta.clear();
        };
        fn press(run: &mut impl FnMut(&mut Colours, Vec<Event>), c: &mut Colours, at: Pos2) {
            run(c, vec![Event::PointerMoved(at)]);
            run(c, pointer(at, true));
            run(c, pointer(at, false));
            run(c, vec![]);
        }
        run(&mut colours, vec![]);
        run(&mut colours, vec![]);
        assert!(!colours.pickers.reference_lab.open && !colours.takes_keys());
        let at = colours.pickers.reference_lab.toggle_rect.unwrap().center();
        press(&mut run, &mut colours, at);
        let at = colours.pickers.reference_lab.optics_rect.unwrap().center();
        press(&mut run, &mut colours, at);
        assert_eq!(colours.pickers.reference_lab.view, View::Optics);
        assert!(colours.takes_keys() && !colours.modal());
        let l = optics::counts(&optics::context_cells(Pattern::Checker, Fraction::Half, false));
        let r = optics::counts(&optics::context_cells(Pattern::Checker, Fraction::Half, true));
        assert_eq!(
            colours.pickers.reference_lab.optical.last,
            Some(optical::Report::Context {
                target: original,
                a: 0,
                b: 0xffffff,
                pattern: Pattern::Checker,
                fraction: Fraction::Half,
                comparison: optical::Comparison::Distance,
                left: l,
                right: r
            })
        );
        // Opening and drawing the laboratory does not reach any
        // paint/undo/history/palette owner.
        let now = session.info();
        assert_eq!(
            (now.revision, now.opacity, now.can_undo, now.can_redo),
            (initial.revision, initial.opacity, initial.can_undo, initial.can_redo)
        );
        assert_eq!(session.layers(), layers);
        assert_eq!(session.background(), background);
        assert_eq!(session.color(), paint);
        assert_eq!(to_hex(colours.rgb()), original);
        assert_eq!(colours.secondary, secondary);
        assert_eq!(colours.history.colours(), history);
        assert_eq!(colours.palettes.list(), palettes);
        assert_eq!(colours.palettes.default_palette(), default);

        // Independent ordinary brush change may happen while the lab
        // is open. The target stays pinned until an actual explicit UI
        // click. Pinning itself changes no document color or history.
        let explicit = 0xa94317;
        colours.set_rgb(&session, explicit);
        run(&mut colours, vec![]);
        assert!(
            matches!(colours.pickers.reference_lab.optical.last.as_ref(),Some(optical::Report::Context{target,..}) if *target==original)
        );
        let after_brush = session.info();
        let brush = session.color();
        let history = colours.history.colours();
        let at = colours.pickers.reference_lab.optical.hits.pin.unwrap().center();
        press(&mut run, &mut colours, at);
        assert!(
            matches!(colours.pickers.reference_lab.optical.last.as_ref(),Some(optical::Report::Context{target,..}) if *target==explicit)
        );
        let at = colours.pickers.reference_lab.toggle_rect.unwrap().center();
        press(&mut run, &mut colours, at);
        assert!(!colours.pickers.reference_lab.open && !colours.takes_keys());
        let final_info = session.info();
        assert_eq!(
            (final_info.revision, final_info.opacity, final_info.can_undo, final_info.can_redo),
            (after_brush.revision, after_brush.opacity, after_brush.can_undo, after_brush.can_redo)
        );
        assert_eq!(session.color(), brush);
        assert_eq!(to_hex(colours.rgb()), explicit);
        assert_eq!(session.layers(), layers);
        assert_eq!(session.background(), background);
        assert_eq!(colours.history.colours(), history);
        assert_eq!(colours.secondary, secondary);
        assert_eq!(colours.palettes.list(), palettes);
        assert_eq!(colours.palettes.default_palette(), default);
    }

    #[test]
    fn colour_education_native_optics_real_cells_pattern_fraction_planes_and_missing_inputs() {
        use egui::epaint::ClippedShape;
        use menrva_core::optical_study::{self as optics, Fraction, Pattern, Scale};
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut lab = ReferenceLab { open: true, ..ReferenceLab::default() };
        // Same native ReferenceLab used by all picker placements. A
        // tall viewport gives all controls and plates a visible clip
        // without a test-only way to mutate local study state.
        let rect = Rect::from_min_size(pos2(18., 18.), vec2(340., 800.));
        let current = 0x35547b;
        let secondary = 0x2da231;
        let canvas = 0xcc4099;
        let mut step = 0;
        let mut frame = |lab: &mut ReferenceLab, events: Vec<Event>, available: bool| -> Vec<ClippedShape> {
            step += 1;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 850.))),
                time: Some(f64::from(step) / 60.),
                events,
                ..Default::default()
            };
            let mut out = ctx.clone().run_ui(raw, |ui| {
                lab.show(
                    ui,
                    rect,
                    current,
                    HarmonyKind::Complementary,
                    available.then_some((canvas, false)),
                    available.then_some(secondary),
                );
            });
            out.textures_delta.clear();
            out.shapes
        };
        fn click(
            frame: &mut impl FnMut(&mut ReferenceLab, Vec<Event>, bool) -> Vec<ClippedShape>,
            lab: &mut ReferenceLab,
            at: Pos2,
            available: bool,
        ) -> Vec<ClippedShape> {
            frame(lab, vec![Event::PointerMoved(at)], available);
            frame(lab, pointer(at, true), available);
            frame(lab, pointer(at, false), available);
            frame(lab, vec![], available)
        }
        frame(&mut lab, vec![], true);
        frame(&mut lab, vec![], true);
        let at = lab.optics_rect.unwrap().center();
        let shapes = click(&mut frame, &mut lab, at, true);
        let plates = lab.optical.hits.plates.unwrap();
        // Read the actual emitted native egui rectangles, not just the
        // mathematical report. Each same-color center occupies 4 x 4
        // cells of both complete 16 x 16 plates, with the same exact
        // RGB code and size. Distinct black/white grounds disambiguate
        // the target from all surrounding cells.
        let target = srgb(of_hex(current));
        for plate in plates {
            let inner =
                Rect::from_min_max(plate.min + plate.size() * (6. / 16.), plate.min + plate.size() * (10. / 16.));
            let mut area = 0.;
            let mut count = 0;
            for c in &shapes {
                if let egui::Shape::Rect(r) = &c.shape
                    && r.fill == target
                    && plate.contains(r.rect.center())
                    && c.clip_rect.intersects(r.rect)
                {
                    assert!(inner.expand(0.05).contains_rect(r.rect));
                    area += r.rect.width() * r.rect.height();
                    count += 1;
                }
            }
            assert_eq!(count, 4, "four exact equal-area target row runs in actual native painter");
            assert!((area - inner.width() * inner.height()).abs() < 0.1);
        }
        let at = lab.optical.hits.quarter.unwrap().center();
        click(&mut frame, &mut lab, at, true);
        let at = lab.optical.hits.dots.unwrap().center();
        click(&mut frame, &mut lab, at, true);
        let at = lab.optical.hits.arrangement.unwrap().center();
        click(&mut frame, &mut lab, at, true);
        let a = optics::counts(&optics::context_cells(Pattern::Dots, Fraction::Quarter, false));
        let b = optics::counts(&optics::context_cells(Pattern::Dots.next(), Fraction::Quarter, false));
        assert_eq!(
            lab.optical.last,
            Some(optical::Report::Context {
                target: current,
                a: 0,
                b: 0xffffff,
                pattern: Pattern::Dots,
                fraction: Fraction::Quarter,
                comparison: optical::Comparison::Arrangement,
                left: a,
                right: b
            })
        );
        let at = lab.optical.hits.brush_pair.unwrap().center();
        click(&mut frame, &mut lab, at, true);
        let at = lab.optical.hits.spatial.unwrap().center();
        click(&mut frame, &mut lab, at, true);
        let at = lab.optical.hits.coarse.unwrap().center();
        click(&mut frame, &mut lab, at, true);
        let average = optics::area_average(current, secondary, Fraction::Quarter).unwrap();
        assert_eq!(
            lab.optical.last,
            Some(optical::Report::Spatial { target: current, pattern: Pattern::Dots, scale: Scale::Coarse, average })
        );
        let at = lab.optical.hits.canvas_pair.unwrap().center();
        click(&mut frame, &mut lab, at, true);
        let average = optics::area_average(current, canvas, Fraction::Quarter).unwrap();
        assert_eq!(
            lab.optical.last,
            Some(optical::Report::Spatial { target: current, pattern: Pattern::Dots, scale: Scale::Coarse, average })
        );
        // The separate missing-context view cannot silently invent a
        // prior canvas source. It shows no numerical result until the
        // user chooses an explicit available study pair.
        frame(&mut lab, vec![], false);
        assert!(lab.optical.last.is_none());
        let at = lab.optical.hits.neutral_pair.unwrap().center();
        click(&mut frame, &mut lab, at, false);
        let average = optics::area_average(0, 0xffffff, Fraction::Quarter).unwrap();
        assert_eq!(
            lab.optical.last,
            Some(optical::Report::Spatial { target: current, pattern: Pattern::Dots, scale: Scale::Coarse, average })
        );
        let at = lab.optical.hits.planes.unwrap().center();
        click(&mut frame, &mut lab, at, true);
        let at = lab.optical.hits.brush_pair.unwrap().center();
        click(&mut frame, &mut lab, at, true);
        let at = lab.optical.hits.alpha_a_quarter.unwrap().center();
        click(&mut frame, &mut lab, at, true);
        let result = optics::plane_order(current, secondary, 0xffffff, 25, 50).unwrap();
        assert_eq!(lab.optical.last, Some(optical::Report::Planes { target: current, result }));
        assert_ne!(result.a_over_b, result.b_over_a);
    }
}
