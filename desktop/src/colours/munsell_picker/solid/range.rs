//! Unwrapped source range chart, exact ray inspector, and explicit limited
//! working-color key. Inspired by Munsell's single-attribute studies and
//! Long/Luke's color-control discussion, not copied charts or prescriptions
//! of harmony. Constraints guide selection; they never lock the brush.
mod substitute;
use super::{Action, FOOTER, control, describe, of_hex, srgb};
use crate::look::{Weight, argb, text_in};
use crate::panel::PANEL_TITLE;
use egui::{Align2, Color32, Id, Key as Keyboard, Modifiers, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use menrva_core::{
    Palettes,
    munsell::{
        chips, hue_label, notation,
        range::{self, Entry, Key, PIN_LIMIT, Ray},
        solid::{Filter, MAX_CHROMA},
    },
    tr,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Pane {
    #[default]
    Map,
    Key,
    Pins,
    Match,
}
pub(super) struct RangeState {
    pane: Pane,
    filter: Filter,
    hue: u8,
    value: u8,
    accepted: Key,
    draft: Key,
    cache: Option<(Key, Vec<Ray>)>,
    pins: Vec<usize>,
    cursor: Option<usize>,
    status: Option<String>,
    substitute: substitute::SubstituteState,
    #[cfg(test)]
    chart: Rect,
    #[cfg(test)]
    strip: Rect,
    #[cfg(test)]
    apply_rect: Rect,
    #[cfg(test)]
    pin_rect: Rect,
    #[cfg(test)]
    save_rect: Rect,
}
impl Default for RangeState {
    fn default() -> Self {
        Self {
            pane: Pane::Map,
            filter: Filter::All,
            hue: 1,
            value: 50,
            accepted: Key::default(),
            draft: Key::default(),
            cache: None,
            pins: Vec::new(),
            cursor: None,
            status: None,
            substitute: Default::default(),
            #[cfg(test)]
            chart: Rect::NOTHING,
            #[cfg(test)]
            strip: Rect::NOTHING,
            #[cfg(test)]
            apply_rect: Rect::NOTHING,
            #[cfg(test)]
            pin_rect: Rect::NOTHING,
            #[cfg(test)]
            save_rect: Rect::NOTHING,
        }
    }
}
impl RangeState {
    pub(super) fn location(&mut self, candidate: Option<usize>) {
        if let Some(c) = candidate.and_then(|i| chips().get(i)) {
            self.value = c.value_tenths;
            if let Some(h) = c.hue {
                self.hue = h;
            }
        }
    }
    pub(super) fn show(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        base: Id,
        candidate: Option<usize>,
        palettes: &Palettes,
    ) -> Action {
        let row = rect.width() / 6.;
        let button = |i: usize| {
            Rect::from_min_size(pos2(rect.left() + i as f32 * row, rect.top() + 27.), vec2((row - 1.).max(1.), 25.))
        };
        for (i, filter, label) in
            [(0, Filter::All, tr("Max C")), (1, Filter::Displayable, tr("sRGB")), (2, Filter::Outside, tr("Outside"))]
        {
            let hint = match filter {
                Filter::All => tr("Source key-qualified maximum chroma; not display brightness."),
                Filter::Displayable => {
                    tr("Actual key-qualified in-sRGB sample count; not a continuous gamut boundary.")
                }
                Filter::Outside => tr("Actual key-qualified outside-sRGB sample count."),
            };
            if control(
                ui,
                button(i),
                base.with(("range metric", i)),
                label,
                self.pane == Pane::Map && self.filter == filter,
                true,
            )
            .on_hover_text(hint)
            .clicked()
            {
                self.filter = filter;
                self.pane = Pane::Map;
                self.status = None;
            }
        }
        if control(ui, button(3), base.with("key edit"), tr("Key"), self.pane == Pane::Key, true).clicked() {
            if self.pane != Pane::Key {
                self.draft = self.accepted;
            }
            self.pane = Pane::Key;
            self.status = None;
        }
        if control(
            ui,
            button(4),
            base.with("pins"),
            &format!("{} {}", tr("Pins"), self.pins.len()),
            self.pane == Pane::Pins,
            true,
        )
        .clicked()
        {
            self.pane = Pane::Pins;
            self.status = None;
        }
        if control(ui, button(5), base.with("match source"), tr("Match"), self.pane == Pane::Match, true)
            .on_hover_text(tr("Find distinct displayable alternatives inside your current key with exact H/V/C locks."))
            .clicked()
        {
            self.pane = Pane::Match;
            self.status = None;
            self.substitute.begin(candidate);
        }
        let body = Rect::from_min_max(
            pos2(rect.left() + 2., rect.top() + 54.),
            pos2(rect.right() - 2., (rect.bottom() - FOOTER - 3.).max(rect.top() + 55.)),
        );
        match self.pane {
            Pane::Map => self.map(ui, body, base, candidate),
            Pane::Key => {
                self.edit_key(ui, body, base);
                Action::None
            }
            Pane::Pins => self.pins_page(ui, body, base, candidate, palettes),
            Pane::Match => self.substitute.show(ui, body, base.with("source substitution"), candidate, self.accepted),
        }
    }
    fn map(&mut self, ui: &mut Ui, body: Rect, base: Id, candidate: Option<usize>) -> Action {
        if self.cache.as_ref().is_none_or(|(k, _)| *k != self.accepted) {
            self.cache = range::landscape(self.accepted).map(|r| (self.accepted, r));
        }
        let Some((_, landscape)) = &self.cache else {
            label(ui, body, tr("Range unavailable"), Weight::Medium);
            return Action::None;
        };
        // Every hue remains individually addressable; small screens keep
        // all forty columns. The separate exact ray strip has larger C cells.
        let chart = Rect::from_min_max(
            pos2(body.left() + 21., body.top() + 12.),
            pos2(body.right() - 1., (body.bottom() - 51.).max(body.top() + 13.)),
        );
        #[cfg(test)]
        {
            self.chart = chart;
        }
        let p = ui.painter().with_clip_rect(body.intersect(ui.clip_rect()));
        let ink = argb(PANEL_TITLE);
        let response = ui.interact(chart, base.with("range coordinates"), Sense::click());
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::Button,
                true,
                false,
                tr("Hue by value range map. Arrow keys select an actual ray; then select a chip in the strip."),
            )
        });
        if response.clicked() {
            response.request_focus();
            if let Some(at) = response.interact_pointer_pos() {
                let (h, v) = ray_at(chart, at);
                self.hue = h;
                self.value = v;
            }
        }
        if response.has_focus() {
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Keyboard::ArrowLeft)) {
                self.hue = (self.hue + 39) % 40;
            }
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Keyboard::ArrowRight)) {
                self.hue = (self.hue + 1) % 40;
            }
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Keyboard::ArrowUp)) {
                self.value = self.value.saturating_add(10).min(100);
            }
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Keyboard::ArrowDown)) {
                self.value = self.value.saturating_sub(10);
            }
        }
        p.rect_filled(chart, 2., ui.visuals().extreme_bg_color);
        for ray in landscape {
            let cell = ray_rect(chart, ray.hue, ray.value_tenths).shrink(0.45);
            if ray.source.source_count == 0 {
                p.rect_stroke(cell, 0., Stroke::new(0.5, ink.gamma_multiply(0.17)), StrokeKind::Inside);
                continue;
            }
            // Key-qualified data, with an independent outline identifying a
            // real source ray even if no entry survives this key or metric.
            let (measure, max) = metric(*ray, self.filter);
            let brightness =
                if measure == 0 { 27 } else { (42. + 174. * f32::from(measure) / f32::from(max)).round() as u8 };
            p.rect_filled(cell, 0., Color32::from_gray(brightness));
            if ray.key.count == 0 {
                p.rect_stroke(cell, 0., Stroke::new(0.6, ink.gamma_multiply(0.38)), StrokeKind::Inside);
            }
            if ray.key.display_reentry && self.filter != Filter::All && cell.width().min(cell.height()) > 3. {
                p.circle_filled(cell.center(), 0.8, Color32::from_rgb(239, 184, 105));
            }
        }
        for h in (1..40).step_by(4) {
            let at = ray_rect(chart, h, 100).center();
            text_in(
                &p,
                pos2(at.x, body.top() + 5.),
                Align2::CENTER_CENTER,
                hue_label(h),
                8.6,
                Weight::Medium,
                ink,
                24.,
            );
        }
        for v in (0..=100).step_by(10) {
            if chart.height() >= 120. || v % 20 == 0 {
                let y = ray_rect(chart, 0, v).center().y;
                text_in(
                    &p,
                    pos2(body.left() + 10., y),
                    Align2::CENTER_CENTER,
                    &(v / 10).to_string(),
                    9.,
                    Weight::Regular,
                    ink,
                    18.,
                );
            }
        }
        let chosen = ray_rect(chart, self.hue, self.value);
        p.rect_stroke(chosen, 0., Stroke::new(2.2, Color32::BLACK), StrokeKind::Inside);
        p.rect_stroke(chosen.shrink(0.8), 0., Stroke::new(1.0, Color32::WHITE), StrokeKind::Inside);
        if response.has_focus() {
            p.rect_stroke(chart, 0., Stroke::new(0.8, ink), StrokeKind::Inside);
        }
        if let Some(pt) = ui.input(|i| i.pointer.hover_pos()).filter(|_| response.hovered()) {
            let (h, v) = ray_at(chart, pt);
            if let Some(ray) = find_ray(landscape, h, v) {
                response.on_hover_text(ray_description(*ray));
            }
        } else {
            response.on_hover_text(tr("Sampled hue × value range. 40 hue positions, 11 value tiers. Key filters actual entries only; it does not establish a physical gamut."));
        }
        let Some(ray) = find_ray(landscape, self.hue, self.value).copied() else {
            return Action::None;
        };
        let copy = Rect::from_min_size(pos2(body.right() - 43., chart.bottom() + 2.), vec2(43., 16.));
        let title = format!(
            "{} V{} · C max {}/{}",
            hue_label(self.hue),
            self.value / 10,
            ray.source.source_max.map_or("—".into(), |x| x.to_string()),
            ray.key.max_chroma.map_or("—".into(), |x| x.to_string())
        );
        label(
            ui,
            Rect::from_min_max(
                pos2(body.left() + 1., chart.bottom() + 1.),
                pos2(copy.left() - 2., chart.bottom() + 16.),
            ),
            &title,
            Weight::Medium,
        );
        if control(ui, copy, base.with("copy ray"), tr("Copy"), false, true)
            .on_hover_text(tr("Copy actual discrete ray, with source and key/gamut status."))
            .clicked()
        {
            if let Some(text) = ray_tsv(self.hue, self.value, self.accepted) {
                ui.ctx().copy_text(text);
            }
        }
        let summary = if ray.source.source_count == 0 {
            tr("Neutral tier only; no chromatic source samples.").to_owned()
        } else {
            let metric_label = match self.filter {
                Filter::All => tr("Max C (0–38)"),
                Filter::Displayable => tr("sRGB count (0–19)"),
                Filter::Outside => tr("Outside count (0–19)"),
            };
            format!(
                "{metric_label} · {} / {} · {} {}",
                ray.key.count,
                ray.source.source_count,
                tr("key sRGB"),
                ray.key.display_count
            )
        };
        label(
            ui,
            Rect::from_min_size(pos2(body.left() + 1., chart.bottom() + 17.), vec2(body.width() - 2., 12.)),
            &summary,
            Weight::Regular,
        );
        let strip = Rect::from_min_max(
            pos2(body.left() + 1., chart.bottom() + 29.),
            pos2(body.right() - 1., body.bottom() - 9.),
        );
        #[cfg(test)]
        {
            self.strip = strip;
        }
        self.strip(ui, strip, base, candidate)
    }
    fn strip(&self, ui: &mut Ui, rect: Rect, base: Id, candidate: Option<usize>) -> Action {
        let Some(entries) = range::entries(self.hue, self.value, self.accepted) else {
            return Action::None;
        };
        let ink = argb(PANEL_TITLE);
        let mut action = Action::None;
        let mut focus = None;
        for e in &entries {
            let cell = strip_rect(rect, e.chroma).shrink(0.6);
            let id = e.cell.index();
            let enabled = e.selectable(self.filter).is_some();
            let title = id.and_then(|i| chips().get(i)).map_or_else(
                || format!("{} V{} /{} · {}", hue_label(self.hue), self.value / 10, e.chroma, tr("No source chip")),
                |c| {
                    format!(
                        "{} · {}",
                        describe(c, &notation(c)),
                        if e.admitted { tr("Inside key") } else { tr("Outside key") }
                    )
                },
            );
            let response = ui.interact(
                cell,
                base.with(("range strip", e.chroma)),
                if enabled { Sense::click() } else { Sense::hover() },
            );
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Button, enabled, id == candidate && id.is_some(), &title)
            });
            if response.clicked()
                && let Some(id) = e.selectable(self.filter)
            {
                action = Action::Pick(id);
                response.request_focus();
            }
            if response.has_focus() && enabled {
                focus = Some(e.chroma);
            }
            if let Some(c) = id.and_then(|i| chips().get(i)) {
                if enabled && c.in_gamut {
                    ui.painter().rect_filled(cell, 1., srgb(of_hex(c.rgb)));
                } else if enabled {
                    ui.painter().rect_stroke(cell, 1., Stroke::new(0.9, srgb(of_hex(c.rgb))), StrokeKind::Inside);
                    ui.painter().line_segment([cell.left_bottom(), cell.right_top()], Stroke::new(0.7, Color32::WHITE));
                } else {
                    ui.painter().rect_stroke(cell, 1., Stroke::new(0.6, ink.gamma_multiply(0.35)), StrokeKind::Inside);
                }
            } else {
                ui.painter().rect_stroke(cell, 0., Stroke::new(0.5, ink.gamma_multiply(0.17)), StrokeKind::Inside);
            }
            if id.is_some() && id == candidate {
                ui.painter().rect_stroke(cell, 1., Stroke::new(2., Color32::BLACK), StrokeKind::Inside);
                ui.painter().rect_stroke(cell.shrink(0.8), 1., Stroke::new(0.9, Color32::WHITE), StrokeKind::Inside);
            }
            if e.chroma % 8 == 0 || e.chroma == MAX_CHROMA {
                text_in(
                    ui.painter(),
                    pos2(cell.center().x, rect.bottom() + 4.),
                    Align2::CENTER_CENTER,
                    &e.chroma.to_string(),
                    8.5,
                    Weight::Regular,
                    ink,
                    14.,
                );
            }
            response.on_hover_text(title);
        }
        if let Some(old) = focus {
            let dir = ui.input_mut(|i| {
                if i.consume_key(Modifiers::NONE, Keyboard::ArrowLeft) {
                    Some(false)
                } else if i.consume_key(Modifiers::NONE, Keyboard::ArrowRight) {
                    Some(true)
                } else {
                    None
                }
            });
            if let Some(up) = dir {
                if let Some(next) = entries
                    .iter()
                    .filter(|e| if up { e.chroma > old } else { e.chroma < old })
                    .filter_map(|e| e.selectable(self.filter).map(|id| (e.chroma.abs_diff(old), e.chroma, id)))
                    .min()
                {
                    ui.memory_mut(|m| m.request_focus(base.with(("range strip", next.1))));
                    action = Action::Pick(next.2);
                }
            }
            if matches!(action, Action::None)
                && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Keyboard::Enter))
                && entries
                    .iter()
                    .any(|e| e.chroma == old && e.selectable(self.filter) == candidate && candidate.is_some())
            {
                action = Action::UseExact;
            }
        }
        action
    }
    fn edit_key(&mut self, ui: &mut Ui, body: Rect, base: Id) {
        label(
            ui,
            Rect::from_min_size(body.min, vec2(body.width(), 15.)),
            tr("Working key · explicit selection limits"),
            Weight::Medium,
        );
        let row = |i: usize| {
            Rect::from_min_size(pos2(body.left(), body.top() + 16. + i as f32 * 24.), vec2(body.width(), 23.))
        };
        let bounds = |r: Rect| {
            let w = (r.width() - 70.).max(1.) / 2.;
            (
                Rect::from_min_size(pos2(r.right() - 2. * w, r.top()), vec2(w - 2., r.height())),
                Rect::from_min_size(pos2(r.right() - w, r.top()), vec2(w, r.height())),
            )
        };
        let r = row(0);
        let (a, b) = bounds(r);
        label(ui, Rect::from_min_max(r.min, pos2(a.left() - 2., r.bottom())), tr("V interval"), Weight::Regular);
        let mut lo = self.draft.min_value / 10;
        let mut hi = self.draft.max_value / 10;
        ui.put(a, egui::DragValue::new(&mut lo).range(0..=10).prefix("≥ "));
        ui.put(b, egui::DragValue::new(&mut hi).range(0..=10).prefix("≤ "));
        self.draft.min_value = lo * 10;
        self.draft.max_value = hi * 10;
        let r = row(1);
        let (a, b) = bounds(r);
        label(ui, Rect::from_min_max(r.min, pos2(a.left() - 2., r.bottom())), tr("C even steps"), Weight::Regular);
        ui.put(a, egui::DragValue::new(&mut self.draft.min_chroma).range(0..=MAX_CHROMA).speed(2.).prefix("≥ "));
        ui.put(b, egui::DragValue::new(&mut self.draft.max_chroma).range(0..=MAX_CHROMA).speed(2.).prefix("≤ "));
        let r = row(2);
        let w = (r.width() / 3.).max(1.);
        let all = Rect::from_min_size(r.min, vec2(w - 2., r.height()));
        let center = Rect::from_min_size(pos2(r.left() + w, r.top()), vec2(w - 2., r.height()));
        let radius = Rect::from_min_size(pos2(r.left() + 2. * w, r.top()), vec2(w, r.height()));
        if control(ui, all, base.with("key all H"), tr("All H"), self.draft.hue_center.is_none(), true).clicked() {
            self.draft.hue_center = None;
            self.draft.hue_radius = 20;
        }
        let name = self.draft.hue_center.map_or_else(
            || format!("{} {}", tr("Arc"), hue_label(self.hue)),
            |h| format!("{} {}", tr("Arc"), hue_label(h)),
        );
        if control(ui, center, base.with("key arc"), &name, self.draft.hue_center.is_some(), true)
            .on_hover_text(tr("Center arc at the currently selected ray hue."))
            .clicked()
        {
            if self.draft.hue_center.is_none() {
                self.draft.hue_radius = 4;
            }
            self.draft.hue_center = Some(self.hue);
        }
        if self.draft.hue_center.is_some() {
            ui.put(radius, egui::DragValue::new(&mut self.draft.hue_radius).range(0..=20).prefix("± ").suffix(" H"))
                .on_hover_text(tr("Radius in actual 2.5-H steps; 20 includes all forty hues."));
        } else {
            label(ui, radius, tr("All hues"), Weight::Regular);
        }
        let r = row(3);
        let neutral = Rect::from_min_size(r.min, vec2(r.width() * 0.52 - 2., r.height()));
        let reset = Rect::from_min_max(pos2(neutral.right() + 2., r.top()), r.max);
        if control(
            ui,
            neutral,
            base.with("key neutrals"),
            if self.draft.include_neutral { tr("Neutrals on") } else { tr("Neutrals off") },
            self.draft.include_neutral,
            true,
        )
        .on_hover_text(tr("Neutral inclusion still respects the V/C interval."))
        .clicked()
        {
            self.draft.include_neutral = !self.draft.include_neutral;
        }
        if control(ui, reset, base.with("key reset draft"), tr("Reset draft"), false, true).clicked() {
            self.draft = Key::default();
        }
        let r = row(4);
        let valid = self.draft.valid();
        let apply = Rect::from_min_size(pos2(r.right() - 84., r.top()), vec2(84., r.height()));
        #[cfg(test)]
        {
            self.apply_rect = apply;
        }
        label(
            ui,
            Rect::from_min_max(r.min, pos2(apply.left() - 2., r.bottom())),
            if valid { tr("Preview limits only") } else { tr("Invalid intervals") },
            Weight::Regular,
        );
        if control(ui, apply, base.with("key apply"), tr("Apply key"), true, valid).clicked() {
            self.accepted = self.draft;
            self.cache = None;
            self.pane = Pane::Map;
            // Existing pins survive a changed key. Save checks all of them.
            self.status = None;
        }
    }
    fn pins_page(
        &mut self,
        ui: &mut Ui,
        body: Rect,
        base: Id,
        candidate: Option<usize>,
        palettes: &Palettes,
    ) -> Action {
        let mut action = Action::None;
        let eligible = candidate.is_some_and(|i| self.pin_eligible(i));
        let top = Rect::from_min_size(body.min, vec2(body.width(), 24.));
        let pin = Rect::from_min_size(pos2(top.right() - 88., top.top()), vec2(88., 24.));
        #[cfg(test)]
        {
            self.pin_rect = pin;
        }
        let name =
            candidate.and_then(|i| chips().get(i)).map_or_else(|| tr("No staged sample").to_owned(), |c| notation(c));
        label(ui, Rect::from_min_max(top.min, pos2(pin.left() - 2., top.bottom())), &name, Weight::Medium);
        if control(ui, pin, base.with("pin sample"), tr("Pin staged"), false, eligible).clicked()
            && let Some(i) = candidate
        {
            if self.pin_sample(i) {
                self.status = Some(tr("Pinned actual reference").into());
            }
        }
        let grid = Rect::from_min_size(pos2(body.left(), top.bottom() + 2.), vec2(body.width(), 62.));
        let tile_w = grid.width() / 6.;
        let ink = argb(PANEL_TITLE);
        for (n, &id) in self.pins.iter().enumerate() {
            let Some(c) = chips().get(id) else {
                continue;
            };
            let r = Rect::from_min_size(
                pos2(grid.left() + (n % 6) as f32 * tile_w, grid.top() + (n / 6) as f32 * 31.),
                vec2(tile_w - 2., 29.),
            );
            let color = Rect::from_min_size(r.min, vec2(r.width(), 19.));
            ui.painter().rect_filled(color, 2., srgb(of_hex(c.rgb)));
            if !self.accepted.admits(c) {
                ui.painter().line_segment([color.left_bottom(), color.right_top()], Stroke::new(1.5, Color32::WHITE));
            }
            if self.cursor == Some(n) || candidate == Some(id) {
                ui.painter().rect_stroke(color, 2., Stroke::new(2., Color32::WHITE), StrokeKind::Inside);
            }
            text_in(
                ui.painter(),
                pos2(r.center().x, r.bottom() - 4.),
                Align2::CENTER_CENTER,
                &notation(c),
                8.6,
                Weight::Regular,
                ink,
                r.width(),
            );
            let response = ui.interact(r, base.with(("pinned", n)), Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Button, true, self.cursor == Some(n), &notation(c))
            });
            if response.clicked() {
                self.cursor = Some(n);
                action = Action::Pick(id);
            }
            response.on_hover_text(format!(
                "{} · {}",
                describe(c, &notation(c)),
                if self.accepted.admits(c) { tr("Inside key") } else { tr("Outside current key") }
            ));
        }
        let row = Rect::from_min_size(pos2(body.left(), grid.bottom() + 1.), vec2(body.width(), 24.));
        let w = row.width() / 3.;
        let button = |i: usize| {
            Rect::from_min_size(pos2(row.left() + i as f32 * w, row.top()), vec2((w - 1.).max(1.), row.height()))
        };
        if control(
            ui,
            button(0),
            base.with("remove pin"),
            tr("Remove"),
            false,
            self.cursor.is_some_and(|n| self.pins.get(n).is_some()),
        )
        .clicked()
        {
            if let Some(n) = self.cursor.filter(|&n| self.pins.get(n).is_some()) {
                self.pins.remove(n);
                self.cursor = None;
                self.status = None;
            }
        }
        if control(ui, button(1), base.with("clear pins"), tr("Clear pins"), false, !self.pins.is_empty()).clicked() {
            self.pins.clear();
            self.cursor = None;
            self.status = None;
        }
        let note = range::selection_receipt(self.accepted, &self.pins);
        if control(ui, button(2), base.with("copy key"), tr("Copy key"), false, note.is_some()).clicked()
            && let Some(note) = &note
        {
            ui.ctx().copy_text(note.clone());
            self.status = Some(tr("Copied exact key receipt").into());
        }
        let foot = Rect::from_min_size(pos2(body.left(), row.bottom() + 1.), vec2(body.width(), 24.));
        let save = Rect::from_min_size(pos2(foot.right() - 91., foot.top()), vec2(91., 24.));
        #[cfg(test)]
        {
            self.save_rect = save;
        }
        let unfit = self
            .pins
            .iter()
            .filter(|&&i| !chips().get(i).is_some_and(|c| c.in_gamut && self.accepted.admits(c)))
            .count();
        let status = if unfit > 0 {
            format!("{unfit} {}", tr("outside key; resolve before Save"))
        } else {
            self.status
                .clone()
                .unwrap_or_else(|| format!("{}/{} {}", self.pins.len(), PIN_LIMIT, tr("displayable pins")))
        };
        label(ui, Rect::from_min_max(foot.min, pos2(save.left() - 2., foot.bottom())), &status, Weight::Regular);
        if control(ui, save, base.with("save key palette"), tr("Save palette"), true, note.is_some()).clicked() {
            self.status = Some(match palettes.add_munsell_key_selection(self.accepted, &self.pins) {
                Some(r) => r
                    .persistence_notice()
                    .unwrap_or_else(|| if r.added { tr("Added to Palettes") } else { tr("Already in Palettes") })
                    .to_owned(),
                None => tr("Key palette refused").to_owned(),
            });
        }
        action
    }
    fn pin_eligible(&self, id: usize) -> bool {
        self.pins.len() < PIN_LIMIT
            && !self.pins.contains(&id)
            && chips().get(id).is_some_and(|c| c.in_gamut && self.accepted.admits(c))
    }
    fn pin_sample(&mut self, id: usize) -> bool {
        if !self.pin_eligible(id) {
            return false;
        }
        self.pins.push(id);
        self.cursor = Some(self.pins.len() - 1);
        true
    }
}
fn label(ui: &Ui, r: Rect, msg: &str, weight: Weight) {
    text_in(
        ui.painter(),
        r.left_center() + vec2(1., 0.),
        Align2::LEFT_CENTER,
        msg,
        10.,
        weight,
        argb(PANEL_TITLE),
        r.width().max(1.),
    );
}
fn metric(r: Ray, filter: Filter) -> (u8, u8) {
    match filter {
        Filter::All => (r.key.max_chroma.unwrap_or(0), MAX_CHROMA),
        Filter::Displayable => (r.key.display_count, MAX_CHROMA / 2),
        Filter::Outside => (r.key.outside_count(), MAX_CHROMA / 2),
    }
}
fn find_ray(landscape: &[Ray], h: u8, v: u8) -> Option<&Ray> {
    let r = landscape.get(usize::from(h) * 11 + usize::from(v / 10))?;
    (r.hue == h && r.value_tenths == v).then_some(r)
}
fn ray_rect(chart: Rect, h: u8, v: u8) -> Rect {
    let step = vec2(chart.width() / 40., chart.height() / 11.);
    Rect::from_min_size(
        pos2(chart.left() + f32::from(h) * step.x, chart.top() + f32::from(100 - v) / 10. * step.y),
        step,
    )
}
fn ray_at(chart: Rect, p: egui::Pos2) -> (u8, u8) {
    let h = (((p.x - chart.left()) / chart.width().max(1e-6)) * 40.).floor().clamp(0., 39.) as u8;
    let row = (((p.y - chart.top()) / chart.height().max(1e-6)) * 11.).floor().clamp(0., 10.) as u8;
    (h, 100 - row * 10)
}
fn strip_rect(chart: Rect, c: u8) -> Rect {
    let w = chart.width() / 20.;
    Rect::from_min_size(pos2(chart.left() + f32::from(c / 2) * w, chart.top()), vec2(w, chart.height()))
}
fn ray_description(r: Ray) -> String {
    let n = |x: Option<u8>| x.map_or_else(|| "—".to_owned(), |x| x.to_string());
    format!(
        "{} V{} · source C max {}, {} samples · source sRGB {} max C {} · key C max {}, {} samples · key sRGB {} max C {} · outside {} · source re-entry {} / key re-entry {}",
        hue_label(r.hue),
        r.value_tenths / 10,
        n(r.source.source_max),
        r.source.source_count,
        r.source.display_count,
        n(r.source.display_max),
        n(r.key.max_chroma),
        r.key.count,
        r.key.display_count,
        n(r.key.display_max),
        r.key.outside_count(),
        r.source.display_reentry,
        r.key.display_reentry
    )
}
fn ray_tsv(h: u8, v: u8, key: Key) -> Option<String> {
    let ray = range::ray(h, v, key)?;
    let mut text =
        format!("{}\n{}\nC\tMunsell reference\tDisplay HEX\tStatus\tIn key\n", ray_description(ray), key.describe());
    for Entry { chroma, cell, admitted } in range::entries(h, v, key)? {
        if let Some(c) = cell.index().and_then(|i| chips().get(i)) {
            text.push_str(&format!(
                "{chroma}\t{}\t#{:06X}\t{}\t{}\n",
                notation(c),
                c.rgb,
                if c.in_gamut { "sRGB approximation" } else { "outside sRGB / clipped preview" },
                admitted
            ));
        } else {
            text.push_str(&format!("{chroma}\t—\t—\tMissing source record\tfalse\n"));
        }
    }
    Some(text)
}

#[cfg(test)]
mod tests {
    use super::super::View;
    use super::*;
    use crate::colours::munsell_picker::MunsellPicker;
    use egui::{Context, Event, PointerButton, Pos2, RawInput};
    #[test]
    fn munsell_range_native_ray_map_key_pins_explicit_palette() {
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let path = std::env::temp_dir().join(format!("procraft-munsell-range-{}.json", std::process::id()));
        let palettes = Palettes::open(path.to_string_lossy().into_owned());
        let before = palettes.list();
        let original = palettes.default_palette();
        let rgb = 0x35547B;
        let rect = Rect::from_min_size(pos2(16., 16.), vec2(350., 440.));
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(500., 550.));
        let mut picker = MunsellPicker::default();
        picker.sync(rgb);
        picker.open_solid();
        let mut time = 0.;
        let mut run = |p: &mut MunsellPicker, events: Vec<Event>| {
            time += 1. / 60.;
            let mut selected = None;
            let mut output = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                    selected = p.show(ui, rect, rgb, palettes.as_ref())
                });
            let shapes_present = !output.shapes.is_empty();
            output.textures_delta.clear();
            assert!(shapes_present);
            selected
        };
        let click =
            |p: &mut MunsellPicker, at: Pos2, run: &mut dyn FnMut(&mut MunsellPicker, Vec<Event>) -> Option<u32>| {
                let ptr = |pressed| {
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
                assert_eq!(run(p, ptr(true)), None);
                assert_eq!(run(p, ptr(false)), None);
                assert_eq!(run(p, vec![]), None);
            };
        let top = |i: usize| pos2(rect.left() + (i as f32 + 0.5) * rect.width() / 6., rect.top() + 12.5);
        let lower = |i: usize| pos2(rect.left() + (i as f32 + 0.5) * rect.width() / 6., rect.top() + 39.5);
        for _ in 0..3 {
            assert_eq!(run(&mut picker, vec![]), None);
        }
        click(&mut picker, top(4), &mut run);
        assert_eq!(picker.solid.view, View::Range);
        let staged_before = picker.candidate;
        let at = ray_rect(picker.solid.range.chart, 1, 50).center();
        click(&mut picker, at, &mut run);
        assert_eq!((picker.solid.range.hue, picker.solid.range.value), (1, 50));
        assert_eq!(picker.candidate, staged_before, "selecting a numeric ray does not stage or apply a color");
        let c2 = menrva_core::munsell::lookup_notation("5R 5/2").unwrap();
        let c4 = menrva_core::munsell::lookup_notation("5R 5/4").unwrap();
        let at = strip_rect(picker.solid.range.strip, 2).center();
        click(&mut picker, at, &mut run);
        assert_eq!(picker.candidate, Some(c2));
        assert_eq!(picker.current, Some(rgb));
        click(&mut picker, lower(4), &mut run);
        let at = picker.solid.range.pin_rect.center();
        click(&mut picker, at, &mut run);
        assert_eq!(picker.solid.range.pins, [c2]);
        assert_eq!(palettes.list(), before);
        click(&mut picker, lower(0), &mut run);
        let at = strip_rect(picker.solid.range.strip, 4).center();
        click(&mut picker, at, &mut run);
        assert_eq!(picker.candidate, Some(c4));
        click(&mut picker, lower(4), &mut run);
        let at = picker.solid.range.pin_rect.center();
        click(&mut picker, at, &mut run);
        assert_eq!(picker.solid.range.pins, [c2, c4]);
        assert_eq!(palettes.list(), before);
        click(&mut picker, lower(3), &mut run);
        // Actual apply button with a deliberately narrower reviewed key.
        picker.solid.range.draft = Key {
            min_value: 50,
            max_value: 50,
            min_chroma: 2,
            max_chroma: 2,
            hue_center: Some(1),
            hue_radius: 0,
            include_neutral: false,
        };
        assert_eq!(run(&mut picker, vec![]), None);
        let at = picker.solid.range.apply_rect.center();
        click(&mut picker, at, &mut run);
        assert_eq!(picker.solid.range.accepted.max_chroma, 2);
        let r = range::ray(1, 50, picker.solid.range.accepted).unwrap();
        assert_eq!(r.key.count, 1);
        assert!(r.source.source_count > 1);
        click(&mut picker, lower(4), &mut run);
        let at = picker.solid.range.save_rect.center();
        click(&mut picker, at, &mut run);
        assert_eq!(picker.solid.range.pins, [c2, c4], "a key change never silently discards existing pins");
        assert_eq!(palettes.list(), before, "incompatible key palette cannot save");
        click(&mut picker, lower(3), &mut run);
        picker.solid.range.draft.max_chroma = 4;
        assert_eq!(run(&mut picker, vec![]), None);
        let at = picker.solid.range.apply_rect.center();
        click(&mut picker, at, &mut run);
        click(&mut picker, lower(4), &mut run);
        let at = picker.solid.range.save_rect.center();
        click(&mut picker, at, &mut run);
        let after = palettes.list();
        assert_eq!(after.len(), before.len() + 1);
        assert_eq!(
            after.last().unwrap().colors.iter().flatten().copied().collect::<Vec<_>>(),
            [chips()[c2].rgb, chips()[c4].rgb]
        );
        assert_eq!(palettes.default_palette(), original);
        assert_eq!(picker.current, Some(rgb), "pinning/export never changes the brush color");
        assert_eq!(
            palettes.note_draft(before.len() as u32).unwrap().note(),
            range::selection_receipt(picker.solid.range.accepted, &[c2, c4]).unwrap()
        );
        click(&mut picker, at, &mut run);
        assert_eq!(palettes.list(), after);
        let oog = menrva_core::munsell::lookup_notation("7.5PB 1/38").unwrap();
        assert!(!picker.solid.range.pin_sample(oog));
        let _ = std::fs::remove_file(path);
    }
    #[test]
    fn munsell_range_compact_chart_hit_and_real_ray_tsv() {
        let chart = Rect::from_min_size(pos2(24., 60.), vec2(220., 94.));
        for h in 0..40 {
            for v in (0..=100).step_by(10) {
                assert_eq!(ray_at(chart, ray_rect(chart, h, v).center()), (h, v));
            }
        }
        let text = ray_tsv(30, 10, Key::default()).unwrap();
        assert!(text.contains("7.5PB 1/38") && text.contains("outside sRGB / clipped preview"));
        let text = ray_tsv(30, 0, Key::default()).unwrap();
        assert!(text.contains("N 0/") && text.contains("Missing source record"));
        let q = range::ray(30, 10, Key::default()).unwrap();
        assert_eq!(metric(q, Filter::All).0, 38);
        assert_eq!(metric(q, Filter::Outside).0, q.key.count - q.key.display_count);
    }
}
