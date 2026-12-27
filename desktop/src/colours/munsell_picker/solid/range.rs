//! Unwrapped source range chart, exact ray inspector, and explicit limited
//! working-color key. Inspired by Munsell's single-attribute studies and
//! Long/Luke's color-control discussion, not copied charts or prescriptions
//! of harmony. Constraints guide selection; they never lock the brush.
use super::super::outline;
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
mod substitute;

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
    pin_tiles: Vec<(usize, Rect)>,
    #[cfg(test)]
    remove_rect: Rect,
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
            pin_tiles: Vec::new(),
            #[cfg(test)]
            remove_rect: Rect::NOTHING,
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
        let title = menrva_core::trf(
            "{0} V{1} · C max {2}/{3}",
            &[
                ("0", &hue_label(self.hue)),
                ("1", &(self.value / 10)),
                ("2", &ray.source.source_max.map_or("—".into(), |x| x.to_string())),
                ("3", &ray.key.max_chroma.map_or("—".into(), |x| x.to_string())),
            ],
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
            self.pin_tiles.clear();
        }
        let staged = candidate.and_then(|i| chips().get(i));
        let name = staged.map_or_else(
            || tr("No staged sample").to_owned(),
            |c| {
                let name = format!("{}: {}", tr("Candidate"), notation(c));
                if c.in_gamut { name } else { format!("{name} · {}", tr("Outside sRGB")) }
            },
        );
        let staged_label = Rect::from_min_max(top.min, pos2(pin.left() - 2., top.bottom()));
        label(ui, staged_label, &name, Weight::Medium);
        if let Some(c) = staged {
            ui.interact(staged_label, base.with("pinned candidate detail"), Sense::hover())
                .on_hover_text(describe(c, &notation(c)));
        }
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
            #[cfg(test)]
            self.pin_tiles.push((id, r));
            let color = Rect::from_min_size(r.min, vec2(r.width(), 19.));
            let staged = candidate == Some(id);
            let removal = self.cursor == Some(n);
            let inside = self.accepted.admits(c);
            let name = notation(c);
            let mut detail = format!(
                "{} {} · {} · {}",
                tr("Pinned"),
                n + 1,
                describe(c, &name),
                if inside { tr("Inside key") } else { tr("Outside current key") }
            );
            if staged {
                detail.push_str(&format!(" · {}", tr("Candidate")));
            }
            if removal {
                detail.push_str(&format!(" · {} {name}", tr("Remove")));
                ui.painter().rect_filled(r, 2., ui.visuals().selection.bg_fill.gamma_multiply(0.28));
            }
            // Source identity is stable even if an earlier pin is removed.
            // The selected metadata represents the independent removal cursor.
            let response = ui.interact(r, base.with(("pinned", id)), Sense::click());
            response.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, removal, &detail));
            if response.clicked() {
                self.cursor = Some(n);
                action = Action::Pick(id);
                response.request_focus();
            }
            ui.painter().rect_filled(color, 2., srgb(of_hex(c.rgb)));
            if !inside {
                ui.painter().line_segment([color.left_bottom(), color.right_top()], Stroke::new(1.5, Color32::WHITE));
            }
            if staged {
                // Staged sample: the swatch alone has a contrast-safe ring.
                outline(ui, color);
            }
            if response.has_focus() {
                // Focus: the whole tile, including its caption, has a ring.
                outline(ui, r);
            }
            let caption = if removal { format!("› {name}") } else { name };
            text_in(
                ui.painter(),
                pos2(r.center().x, r.bottom() - 4.),
                Align2::CENTER_CENTER,
                &caption,
                8.6,
                if removal { Weight::Medium } else { Weight::Regular },
                ink,
                r.width(),
            );
            response.on_hover_text(detail);
        }
        let row = Rect::from_min_size(pos2(body.left(), grid.bottom() + 1.), vec2(body.width(), 24.));
        let w = row.width() / 3.;
        let button = |i: usize| {
            Rect::from_min_size(pos2(row.left() + i as f32 * w, row.top()), vec2((w - 1.).max(1.), row.height()))
        };
        let removal = self.cursor.and_then(|n| self.pins.get(n)).and_then(|&id| chips().get(id));
        let remove_name =
            removal.map_or_else(|| tr("Remove").to_owned(), |c| format!("{} {}", tr("Remove"), notation(c)));
        #[cfg(test)]
        {
            self.remove_rect = button(0);
        }
        let response = control(ui, button(0), base.with("remove pin"), &remove_name, false, removal.is_some());
        let response = if let Some(c) = removal { response.on_hover_text(describe(c, &notation(c))) } else { response };
        if response.clicked()
            && let Some(n) = self.cursor.filter(|&n| self.pins.get(n).is_some())
        {
            self.pins.remove(n);
            self.cursor = None;
            self.status = None;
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
    fn munsell_range_native_pin_cursor_focus_and_context_preserve_exact_owner() {
        use egui::{FullOutput, Shape, output::OutputEvent};
        use menrva_core::munsell::lookup_notation;
        fn text_at(shape: &Shape, words: &str) -> Option<Pos2> {
            match shape {
                Shape::Text(t) if t.galley.text() == words => Some(t.pos + t.galley.size() / 2.),
                Shape::Vec(children) => children.iter().find_map(|s| text_at(s, words)),
                _ => None,
            }
        }
        fn visible_text(out: &FullOutput, words: &str) -> Pos2 {
            out.shapes
                .iter()
                .find_map(|s| text_at(&s.shape, words).filter(|at| s.clip_rect.contains(*at)))
                .unwrap_or_else(|| panic!("missing actual visible label {words}"))
        }
        fn stroke_at(shape: &Shape, rect: Rect, stroke: Stroke) -> bool {
            match shape {
                Shape::Rect(r) => r.rect == rect && r.stroke == stroke,
                Shape::Vec(children) => children.iter().any(|s| stroke_at(s, rect, stroke)),
                _ => false,
            }
        }
        fn ground_pair(out: &FullOutput, a: usize, b: usize, candidate: usize) {
            for (side, id) in [(tr("A ground"), a), (tr("B ground"), b)] {
                let chip = &chips()[id];
                visible_text(out, &format!("{side}: {} · #{:06X}", notation(chip), chip.rgb));
            }
            visible_text(out, tr("Candidate center is a clipped sRGB preview."));
            fn circles(shape: &Shape, clip: Rect, values: &mut Vec<(Pos2, f32, Color32)>) {
                match shape {
                    Shape::Circle(c) if clip.contains(c.center) => values.push((c.center, c.radius, c.fill)),
                    Shape::Vec(children) => children.iter().for_each(|s| circles(s, clip, values)),
                    _ => {}
                }
            }
            let mut values = Vec::new();
            for s in &out.shapes {
                circles(&s.shape, s.clip_rect, &mut values);
            }
            let center_rgb = srgb(of_hex(chips()[candidate].rgb));
            let mut centers = Vec::new();
            for id in [a, b] {
                let outer = srgb(of_hex(chips()[id].rgb));
                let mut matching: Vec<_> = values
                    .iter()
                    .filter_map(|&(at, radius, fill)| {
                        (radius >= 26.
                            && fill == outer
                            && !centers.contains(&at)
                            && values
                                .iter()
                                .any(|&(p, r, c)| p == at && c == center_rgb && (r / radius - 0.44).abs() < 1e-5))
                        .then_some(at)
                    })
                    .collect();
                matching.sort_by(|a, b| a.x.total_cmp(&b.x));
                centers.push(*matching.first().expect("actual unchanged clipped center and chosen ground fill"));
            }
            assert!(centers[0].x < centers[1].x);
        }
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let file = std::env::temp_dir().join(format!(
            "menrva-pins-cursor-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let palettes = Palettes::open(file.to_string_lossy().into_owned());
        let before = palettes.list();
        let default = palettes.default_palette();
        let rgb = 0x35547B;
        let c2 = lookup_notation("5R 5/2").unwrap();
        let c4 = lookup_notation("5R 5/4").unwrap();
        let oog = lookup_notation("5GY 1/4").unwrap();
        let n5 = lookup_notation("N5").unwrap();
        assert!(chips()[c2].in_gamut && chips()[c4].in_gamut && !chips()[oog].in_gamut);
        assert_eq!(
            [chips()[c2].rgb, chips()[c4].rgb, chips()[oog].rgb, chips()[n5].rgb],
            [0x8A7573, 0x9B6E6C, 0x102100, 0x797979]
        );
        let rect = Rect::from_min_size(pos2(16., 16.), vec2(350., 620.));
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(500., 720.));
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
            output.textures_delta.clear();
            assert!(!output.shapes.is_empty());
            assert_eq!(selected, None, "no ordinary Use color or clipped-preview consent was activated");
            assert_eq!(p.current, Some(rgb));
            output
        };
        let ptr = |at: Pos2, pressed| {
            vec![
                Event::PointerMoved(at),
                Event::PointerButton { pos: at, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ]
        };
        let key = |key, pressed| {
            vec![Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: Modifiers::NONE }]
        };
        let click =
            |p: &mut MunsellPicker, at: Pos2, run: &mut dyn FnMut(&mut MunsellPicker, Vec<Event>) -> FullOutput| {
                run(p, ptr(at, true));
                run(p, ptr(at, false));
                run(p, vec![])
            };
        let top = |i: usize| pos2(rect.left() + (i as f32 + 0.5) * rect.width() / 6., rect.top() + 12.5);
        let lower = |i: usize| pos2(rect.left() + (i as f32 + 0.5) * rect.width() / 6., rect.top() + 39.5);
        let tile_color = |r: Rect| Rect::from_min_size(r.min, vec2(r.width(), 19.));
        for _ in 0..3 {
            run(&mut picker, vec![]);
        }
        click(&mut picker, top(4), &mut run);
        assert_eq!(picker.solid.view, View::Range);
        let at = ray_rect(picker.solid.range.chart, 1, 50).center();
        click(&mut picker, at, &mut run);
        let at = strip_rect(picker.solid.range.strip, 2).center();
        click(&mut picker, at, &mut run);
        assert_eq!(picker.candidate, Some(c2));
        click(&mut picker, lower(4), &mut run);
        let at = picker.solid.range.pin_rect.center();
        click(&mut picker, at, &mut run);
        click(&mut picker, lower(0), &mut run);
        let at = strip_rect(picker.solid.range.strip, 4).center();
        click(&mut picker, at, &mut run);
        assert_eq!(picker.candidate, Some(c4));
        click(&mut picker, lower(4), &mut run);
        let at = picker.solid.range.pin_rect.center();
        click(&mut picker, at, &mut run);
        assert_eq!(picker.solid.range.pins, [c2, c4]);
        assert_eq!(picker.solid.range.cursor, Some(1));

        let [(first, first_rect), (second, second_rect)] = picker.solid.range.pin_tiles.as_slice() else {
            panic!("two actual pinned tiles")
        };
        assert_eq!((*first, *second), (c2, c4));
        let (first_rect, second_rect) = (*first_rect, *second_rect);
        click(&mut picker, first_rect.center(), &mut run);
        assert_eq!(picker.candidate, Some(c2));
        assert_eq!(picker.solid.range.cursor, Some(0));
        let tab = run(&mut picker, key(Keyboard::Tab, true));
        let focused = run(&mut picker, key(Keyboard::Tab, false));
        assert_eq!(picker.candidate, Some(c2));
        assert_eq!(picker.solid.range.cursor, Some(0));
        assert!(tab.platform_output.events.iter().chain(&focused.platform_output.events).any(|e| {
            matches!(e, OutputEvent::FocusGained(info) if info.enabled && info.selected == Some(false)
                && info.label.as_deref().is_some_and(|s| s.contains("5R 5/4") && s.contains("#9B6E6C")))
        }));
        let has = |r, s| focused.shapes.iter().any(|x| stroke_at(&x.shape, r, s));
        assert!(has(second_rect, Stroke::new(3., Color32::BLACK)));
        assert!(has(second_rect.shrink(1.), Stroke::new(1.5, Color32::WHITE)));
        assert!(has(tile_color(first_rect), Stroke::new(3., Color32::BLACK)));
        assert!(!has(tile_color(second_rect), Stroke::new(3., Color32::BLACK)));
        visible_text(&focused, &format!("{} 5R 5/2", tr("Remove")));
        run(&mut picker, key(Keyboard::Enter, true));
        run(&mut picker, key(Keyboard::Enter, false));
        assert_eq!(picker.candidate, Some(c4));
        assert_eq!(picker.solid.range.cursor, Some(1));

        // Stage a different pin via the ray, not by selecting the removal
        // cursor. The actual Remove label and visual markers must disagree
        // with the staged candidate in this deliberately divergent case.
        click(&mut picker, lower(0), &mut run);
        let at = strip_rect(picker.solid.range.strip, 2).center();
        click(&mut picker, at, &mut run);
        let out = click(&mut picker, lower(4), &mut run);
        assert_eq!(picker.candidate, Some(c2));
        assert_eq!(picker.solid.range.cursor, Some(1));
        let has = |r, s| out.shapes.iter().any(|x| stroke_at(&x.shape, r, s));
        assert!(has(tile_color(first_rect), Stroke::new(3., Color32::BLACK)));
        assert!(!has(tile_color(second_rect), Stroke::new(3., Color32::BLACK)));
        visible_text(&out, &format!("{} 5R 5/4", tr("Remove")));
        visible_text(&out, "› 5R 5/4");

        // Real Study/Context controls use the two pinned colours as
        // independent stored grounds, then stage an actual OOG candidate
        // via the exact notation input. The pins and cursor remain separate.
        click(&mut picker, top(5), &mut run);
        assert!(picker.study.open);
        let out = click(&mut picker, pos2(rect.left() + rect.width() / 6., rect.top() + 68.), &mut run);
        let at = visible_text(&out, tr("Candidate → ground A"));
        click(&mut picker, at, &mut run);
        let find = pos2(rect.right() - 77., rect.top() + 13.);
        let query = pos2(find.x - 53., find.y);
        let find_exact =
            |p: &mut MunsellPicker, name: &str, run: &mut dyn FnMut(&mut MunsellPicker, Vec<Event>) -> FullOutput| {
                click(p, query, run);
                let ctrl = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };
                run(
                    p,
                    vec![
                        Event::Key {
                            key: Keyboard::A,
                            physical_key: Some(Keyboard::A),
                            pressed: true,
                            repeat: false,
                            modifiers: ctrl,
                        },
                        Event::Key {
                            key: Keyboard::A,
                            physical_key: Some(Keyboard::A),
                            pressed: false,
                            repeat: false,
                            modifiers: ctrl,
                        },
                        Event::Text(name.to_owned()),
                    ],
                );
                click(p, find, run)
            };
        let out = find_exact(&mut picker, "5R 5/4", &mut run);
        assert_eq!(picker.candidate, Some(c4));
        let at = visible_text(&out, tr("Candidate → ground B"));
        click(&mut picker, at, &mut run);
        let mut out = find_exact(&mut picker, "5GY 1/4", &mut run);
        assert_eq!(picker.candidate, Some(oog));
        for (control, a, b) in [
            (tr("Split grounds"), c2, c4),
            (tr("Same ground A"), c2, c2),
            (tr("Isolate N 5/"), n5, n5),
            (tr("Split grounds"), c2, c4),
        ] {
            let at = visible_text(&out, control);
            out = click(&mut picker, at, &mut run);
            ground_pair(&out, a, b, oog);
            assert_eq!(picker.candidate, Some(oog));
            assert_eq!(picker.solid.range.pins, [c2, c4]);
            assert_eq!(picker.solid.range.cursor, Some(1));
            assert_eq!(palettes.list(), before);
        }
        // OOG candidate cannot become a physical-atlas ground or pin.
        let at = visible_text(&out, tr("Candidate → ground A"));
        out = click(&mut picker, at, &mut run);
        ground_pair(&out, c2, c4, oog);
        click(&mut picker, pos2(rect.right() - 27., rect.top() + 13.), &mut run);
        assert!(!picker.study.open);
        let out = click(&mut picker, super::super::entry_rect(rect).center(), &mut run);
        assert_eq!(picker.solid.view, View::Range);
        assert_eq!(picker.solid.range.pane, Pane::Pins);
        visible_text(&out, &format!("{}: 5GY 1/4 · {}", tr("Candidate"), tr("Outside sRGB")));
        visible_text(&out, &format!("{} 5R 5/4", tr("Remove")));
        let at = picker.solid.range.pin_rect.center();
        click(&mut picker, at, &mut run);
        assert_eq!(picker.candidate, Some(oog));
        assert_eq!(picker.solid.range.pins, [c2, c4]);
        assert_eq!(picker.solid.range.cursor, Some(1));

        // Narrow the key using the genuine Apply action. The incompatible
        // pin remains in its original position, marked and refused for Save.
        click(&mut picker, lower(3), &mut run);
        picker.solid.range.draft = Key {
            min_value: 50,
            max_value: 50,
            min_chroma: 2,
            max_chroma: 2,
            hue_center: Some(1),
            hue_radius: 0,
            include_neutral: false,
        };
        run(&mut picker, vec![]);
        let at = picker.solid.range.apply_rect.center();
        click(&mut picker, at, &mut run);
        let out = click(&mut picker, lower(4), &mut run);
        visible_text(&out, &format!("1 {}", tr("outside key; resolve before Save")));
        let at = picker.solid.range.save_rect.center();
        click(&mut picker, at, &mut run);
        assert_eq!(palettes.list(), before);
        assert_eq!(picker.solid.range.pins, [c2, c4]);
        assert_eq!(picker.solid.range.cursor, Some(1));
        let at = picker.solid.range.remove_rect.center();
        click(&mut picker, at, &mut run);
        assert_eq!(picker.solid.range.pins, [c2]);
        assert_eq!(picker.solid.range.cursor, None);
        assert_eq!(picker.candidate, Some(oog));
        // No automatic reassignment to the surviving row and no second
        // removal (including a repeated activation of the now-disabled area).
        click(&mut picker, at, &mut run);
        assert_eq!(picker.solid.range.pins, [c2]);
        assert_eq!(picker.solid.range.cursor, None);
        assert_eq!(picker.candidate, Some(oog));
        assert!(range::selection_receipt(picker.solid.range.accepted, &picker.solid.range.pins).is_some());
        assert_eq!(palettes.list(), before);
        assert_eq!(palettes.default_palette(), default);
        assert_eq!(picker.current, Some(rgb));
        let _ = std::fs::remove_file(file);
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
