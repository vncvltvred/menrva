//! Exact source substitution inside the accepted artist key. Selecting an
//! alternative only stages the ordinary Munsell candidate. The anchored
//! source reference is independent and changes only by explicit retarget.
use super::super::super::outline;
use super::super::{Action, control, describe, of_hex, srgb};
use crate::look::{Weight, argb, text_in};
use crate::panel::PANEL_TITLE;
use egui::{Align2, Color32, Id, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use menrva_core::{
    munsell::{
        chips, notation,
        range::Key,
        substitute::{self, Alternative, Locks, Rank, Report, Spec},
    },
    tr,
};

pub(super) struct SubstituteState {
    anchor: Option<usize>,
    locks: Locks,
    rank: Rank,
    page: usize,
    cache: Option<(Spec, Result<Report, substitute::Error>)>,
    #[cfg(test)]
    set_rect: Rect,
    #[cfg(test)]
    lock_rects: [Rect; 3],
    #[cfg(test)]
    rank_rects: [Rect; 4],
    #[cfg(test)]
    next_rect: Rect,
    #[cfg(test)]
    visible: Vec<(usize, Rect)>,
}
impl Default for SubstituteState {
    fn default() -> Self {
        Self {
            anchor: None,
            locks: Locks { value: true, ..Default::default() },
            rank: Rank::Source,
            page: 0,
            cache: None,
            #[cfg(test)]
            set_rect: Rect::NOTHING,
            #[cfg(test)]
            lock_rects: [Rect::NOTHING; 3],
            #[cfg(test)]
            rank_rects: [Rect::NOTHING; 4],
            #[cfg(test)]
            next_rect: Rect::NOTHING,
            #[cfg(test)]
            visible: Vec::new(),
        }
    }
}
impl SubstituteState {
    pub(super) fn begin(&mut self, candidate: Option<usize>) {
        // Opening the study for the first time captures a real target.
        // Visiting it again after staging another result must not replace it.
        if self.anchor.is_none() {
            self.retarget(candidate);
        }
    }
    fn retarget(&mut self, candidate: Option<usize>) {
        if let Some((id, chip)) = candidate.and_then(|id| chips().get(id).map(|chip| (id, chip))) {
            self.anchor = Some(id);
            // Hue priority has no meaning for a neutral target. Do not keep
            // an inadmissible rank selected but disabled after explicit
            // retargeting. The artist's exact locks and other ranks survive.
            if chip.hue.is_none() && self.rank == Rank::HueFirst {
                self.rank = Rank::Source;
            }
            self.page = 0;
            self.cache = None;
        }
    }
    pub(super) fn show(&mut self, ui: &mut Ui, body: Rect, base: Id, candidate: Option<usize>, key: Key) -> Action {
        #[cfg(test)]
        {
            self.visible.clear();
            self.next_rect = Rect::NOTHING;
        }
        let row =
            |n: usize| Rect::from_min_size(pos2(body.left(), body.top() + n as f32 * 23.), vec2(body.width(), 22.));
        let ink = argb(PANEL_TITLE);
        let heading = row(0);
        let set = Rect::from_min_size(pos2(heading.right() - 85., heading.top()), vec2(85., heading.height()));
        #[cfg(test)]
        {
            self.set_rect = set;
        }
        if control(
            ui,
            set,
            base.with("substitute target"),
            tr("Set staged"),
            false,
            candidate.is_some() && candidate != self.anchor,
        )
        .on_hover_text(tr("Explicitly anchor the current staged reference as the new substitution target."))
        .clicked()
        {
            self.retarget(candidate);
        }
        let Some(id) = self.anchor else {
            label(
                ui,
                Rect::from_min_max(heading.min, pos2(set.left() - 2., heading.bottom())),
                tr("Choose an exact target"),
                Weight::Medium,
                10.5,
            );
            return Action::None;
        };
        let Some(anchor) = chips().get(id) else {
            label(ui, heading, tr("Target unavailable"), Weight::Medium, 11.);
            return Action::None;
        };
        let swatch = Rect::from_min_size(heading.min + vec2(1., 2.), vec2(18., heading.height() - 4.));
        if anchor.in_gamut {
            ui.painter().rect_filled(swatch, 2., srgb(of_hex(anchor.rgb)));
        } else {
            ui.painter().rect_stroke(swatch, 2., Stroke::new(1.3, srgb(of_hex(anchor.rgb))), StrokeKind::Inside);
            ui.painter().line_segment([swatch.left_bottom(), swatch.right_top()], Stroke::new(1., Color32::WHITE));
        }
        let name = format!("{} {}{}", tr("Target"), notation(anchor), if anchor.in_gamut { "" } else { " · OOG" });
        let title =
            Rect::from_min_max(pos2(swatch.right() + 3., heading.top()), pos2(set.left() - 2., heading.bottom()));
        label(ui, title, &name, Weight::Medium, 10.4);
        ui.interact(title, base.with("substitute target detail"), Sense::hover()).on_hover_text(format!(
            "{}\n{}", // i18n: literal (joins canonical source notation and localized explanation)
            describe(anchor, &notation(anchor)),
            tr("Ranking uses the unquantized source target, not this clipped or quantized preview.")
        ));
        let locks = row(1);
        let width = locks.width() / 3.;
        for (i, enabled, text, hint) in [
            (
                0,
                &mut self.locks.hue,
                tr("Lock H"),
                tr("Exact same canonical hue. For a neutral target this means neutral only."),
            ),
            (
                1,
                &mut self.locks.value,
                tr("Lock V"),
                tr("Exact same nominal Munsell value, not actual display luminance."),
            ),
            (2, &mut self.locks.chroma, tr("Lock C"), tr("Exact same nominal Munsell chroma.")),
        ] {
            let r = Rect::from_min_size(
                pos2(locks.left() + i as f32 * width, locks.top()),
                vec2((width - 1.).max(1.), locks.height()),
            );
            #[cfg(test)]
            if let Some(slot) = self.lock_rects.get_mut(i) {
                *slot = r;
            }
            if control(ui, r, base.with(("substitute lock", i)), text, *enabled, true).on_hover_text(hint).clicked() {
                *enabled = !*enabled;
            }
        }
        let ranks = row(2);
        let width = ranks.width() / 4.;
        for (i, rank, text, hint) in [
            (
                0,
                Rank::Source,
                tr("ΔE₀₀"),
                tr(
                    "Rank by source-reference CIEDE2000 in adapted D65 Lab. Large differences are descriptive, not guaranteed visual matches.",
                ),
            ),
            (1, Rank::ValueFirst, tr("V first"), tr("Smallest absolute nominal V change; then source ΔE₀₀.")),
            (2, Rank::ChromaFirst, tr("C first"), tr("Smallest absolute nominal C change; then source ΔE₀₀.")),
            (
                3,
                Rank::HueFirst,
                tr("H first"),
                tr(
                    "Smallest defined circular nominal H change; then source ΔE₀₀. Neutral alternatives have no hue; ranked after defined hue changes.",
                ),
            ),
        ] {
            let r = Rect::from_min_size(
                pos2(ranks.left() + i as f32 * width, ranks.top()),
                vec2((width - 1.).max(1.), ranks.height()),
            );
            #[cfg(test)]
            if let Some(slot) = self.rank_rects.get_mut(i) {
                *slot = r;
            }
            if control(
                ui,
                r,
                base.with(("substitute rank", i)),
                text,
                self.rank == rank,
                rank != Rank::HueFirst || anchor.hue.is_some(),
            )
            .on_hover_text(hint)
            .clicked()
            {
                self.rank = rank;
            }
        }
        let spec = Spec { anchor: id, key, locks: self.locks, rank: self.rank };
        if self.cache.as_ref().is_none_or(|(old, _)| *old != spec) {
            self.cache = Some((spec, substitute::find(spec)));
            self.page = 0;
        }
        let Some((_, result)) = &self.cache else {
            return Action::None;
        };
        let summary = row(3);
        let report = match result {
            Ok(r) => r,
            Err(error) => {
                label(ui, summary, &error.to_string(), Weight::Medium, 10.3);
                label(ui, row(4), tr("Select a valid target or priority."), Weight::Regular, 10.);
                return Action::None;
            }
        };
        let count = report.alternatives.len();
        if count == 0 {
            label(
                ui,
                summary,
                &format!("{} {} · {} 0", report.key_displayable, tr("in key"), tr("alternatives")),
                Weight::Medium,
                10.5,
            );
            label(
                ui,
                row(4),
                tr("No distinct displayable match. Unlock an axis or revise the key."),
                Weight::Regular,
                10.1,
            );
            return Action::None;
        }
        let results_top = summary.bottom() + 1.;
        let rows = ((body.bottom() - results_top) / 23.).floor().clamp(1., 9.) as usize;
        let pages = count.div_ceil(rows).max(1);
        self.page = self.page.min(pages - 1);
        let w = 30.;
        let next = Rect::from_min_size(pos2(summary.right() - w, summary.top()), vec2(w, summary.height()));
        let prev = Rect::from_min_size(pos2(next.left() - w - 1., summary.top()), vec2(w, summary.height()));
        #[cfg(test)]
        {
            self.next_rect = next;
        }
        if control(ui, prev, base.with("substitute prev"), "‹", false, self.page > 0).clicked() {
            self.page = self.page.saturating_sub(1);
        }
        if control(ui, next, base.with("substitute next"), "›", false, self.page + 1 < pages).clicked() {
            self.page = (self.page + 1).min(pages - 1);
        }
        let count_text =
            format!("{} {} / {} · {}/{}", count, tr("match"), report.key_displayable, self.page + 1, pages);
        let area = Rect::from_min_max(summary.min, pos2(prev.left() - 2., summary.bottom()));
        label(ui, area, &count_text, Weight::Medium, 10.5);
        ui.interact(area, base.with("substitute count detail"), Sense::hover()).on_hover_text(format!(
            "{} {}. {} {}. {}",
            report.key_displayable,
            tr("actual displayable sources in accepted key"),
            count,
            tr("distinct alternatives after exact locks"),
            tr("Click a row to stage, then use the ordinary footer. The target does not change.")
        ));
        let start = self.page * rows;
        let mut action = Action::None;
        for (i, a) in report.alternatives.iter().skip(start).take(rows).enumerate() {
            let Some(c) = chips().get(a.index) else {
                continue;
            };
            let r = Rect::from_min_size(pos2(body.left(), results_top + i as f32 * 23.), vec2(body.width(), 22.));
            #[cfg(test)]
            self.visible.push((a.index, r));
            let selected = candidate == Some(a.index);
            let identity = format!("{}   #{:06X}", notation(c), c.rgb);
            let axis = axis_line(a);
            let response = ui.interact(r, base.with(("substitute candidate", a.index)), Sense::click());
            response.widget_info(|| {
                egui::WidgetInfo::selected(
                    egui::Role::Button,
                    true,
                    selected,
                    format!(
                        "{identity}. {axis}. {}",
                        tr("Click a row to stage, then use the ordinary footer. The target does not change.")
                    ),
                )
            });
            if response.clicked() {
                action = Action::Pick(a.index);
                response.request_focus();
            }
            let fill = if selected {
                ui.visuals().selection.bg_fill.gamma_multiply(0.28)
            } else {
                ui.visuals().faint_bg_color
            };
            ui.painter().rect_filled(r, 2., fill);
            let swatch = Rect::from_min_size(r.min + vec2(1., 2.), vec2(18., 18.));
            ui.painter().rect_filled(swatch, 2., srgb(of_hex(c.rgb)));
            if selected {
                ui.painter().rect_stroke(r, 2., Stroke::new(1., ink), StrokeKind::Inside);
            }
            if response.has_focus() {
                // Same two-tone keyboard focus ring as the atlas controls;
                // focus alone never paints the staged selection fill.
                outline(ui, r);
            }
            let first = Rect::from_min_size(pos2(swatch.right() + 3., r.top()), vec2((r.width() - 24.).max(1.), 11.));
            let second = first.translate(vec2(0., 10.8));
            label(ui, first, &identity, Weight::Medium, 10.2);
            label(ui, second, &axis, Weight::Regular, 9.4);
            let display = a.display_delta.map_or_else(
                || tr("Display ΔE₀₀ omitted for OOG anchor.").to_owned(),
                |v| format!("{} {v:.5}", tr("Display preview ΔE₀₀")),
            );
            response.on_hover_text(format!(
                "{}\n{}\n{}\n{}", // i18n: literal (joins canonical source metrics and localized explanations)
                identity,
                axis,
                display,
                tr("Source-reference ΔE₀₀ is an adapted D65 Lab comparison, not a pigment or calibrated visual match.")
            ));
        }
        action
    }
}
fn label(ui: &Ui, r: Rect, msg: &str, weight: Weight, size: f32) {
    text_in(
        ui.painter(),
        r.left_center() + vec2(1., 0.),
        Align2::LEFT_CENTER,
        msg,
        size,
        weight,
        argb(PANEL_TITLE),
        r.width().max(1.),
    );
}
fn axis_line(a: &Alternative) -> String {
    let h = a.hue_steps.map_or_else(|| "—".to_owned(), |d| format!("{:+.1}", f32::from(d) * 2.5));
    format!("S ΔE₀₀ {:.3} · ΔH {} · ΔV {:+.1} · ΔC {:+}", a.source_delta, h, f32::from(a.value_tenths) / 10., a.chroma)
}

#[cfg(test)]
mod tests {
    use super::super::super::View;
    use super::super::Pane;
    use super::*;
    use crate::colours::munsell_picker::MunsellPicker;
    use egui::{Context, Event, Modifiers, PointerButton, Pos2, RawInput};
    use menrva_core::{Palettes, munsell::lookup_notation};
    #[test]
    fn munsell_native_substitute_target_lock_priorities_and_explicit_use() {
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let file = std::env::temp_dir().join(format!("procraft-substitute-{}.json", std::process::id()));
        let palettes = Palettes::open(file.to_string_lossy().into_owned());
        let before = palettes.list();
        let rgb = 0x35547B;
        let rect = Rect::from_min_size(pos2(16., 16.), vec2(350., 440.));
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(500., 550.));
        let anchor = lookup_notation("7.5PB 1/38").unwrap();
        let mut picker = MunsellPicker::default();
        picker.sync(rgb);
        picker.page(chips()[anchor].hue);
        picker.select(anchor);
        picker.open_solid();
        let mut time = 0.;
        let mut run = |p: &mut MunsellPicker, events: Vec<Event>| {
            time += 1. / 60.;
            let mut selected = None;
            let mut output = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                    selected = p.show(ui, rect, rgb, palettes.as_ref())
                });
            let shapes = !output.shapes.is_empty();
            output.textures_delta.clear();
            assert!(shapes);
            selected
        };
        let ptr = |pos: Pos2, pressed| {
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ]
        };
        let click =
            |p: &mut MunsellPicker, at: Pos2, run: &mut dyn FnMut(&mut MunsellPicker, Vec<Event>) -> Option<u32>| {
                assert_eq!(run(p, ptr(at, true)), None);
                assert_eq!(run(p, ptr(at, false)), None);
                assert_eq!(run(p, vec![]), None);
            };
        let top = |i: usize| pos2(rect.left() + (i as f32 + 0.5) * rect.width() / 6., rect.top() + 12.5);
        let lower = |i: usize| pos2(rect.left() + (i as f32 + 0.5) * rect.width() / 6., rect.top() + 39.5);
        for _ in 0..3 {
            assert_eq!(run(&mut picker, vec![]), None);
        }
        click(&mut picker, top(4), &mut run);
        assert_eq!(picker.solid.view, View::Range);
        click(&mut picker, lower(5), &mut run);
        assert_eq!(picker.solid.range.pane, Pane::Match);
        let panel = &picker.solid.range.substitute;
        assert_eq!(panel.anchor, Some(anchor));
        let report = panel.cache.as_ref().unwrap().1.as_ref().unwrap();
        assert!(report.spec.locks.value);
        assert!(report.alternatives.iter().all(|a| a.value_tenths == 0 && a.display_delta.is_none()));
        let at = panel.lock_rects[1].center();
        click(&mut picker, at, &mut run);
        let at = picker.solid.range.substitute.rank_rects[2].center();
        click(&mut picker, at, &mut run);
        let panel = &picker.solid.range.substitute;
        let report = panel.cache.as_ref().unwrap().1.as_ref().unwrap();
        assert_eq!(report.spec.rank, Rank::ChromaFirst);
        let best = report.alternatives[0].index;
        assert_eq!(chips()[best].chroma, 26);
        let at = panel.visible.iter().find(|(id, _)| *id == best).unwrap().1.center();
        click(&mut picker, at, &mut run);
        assert_eq!(picker.candidate, Some(best));
        assert_eq!(picker.solid.range.substitute.anchor, Some(anchor), "staging does not retarget");
        assert_eq!(picker.current, Some(rgb));
        assert_eq!(palettes.list(), before);
        let at = picker.solid.range.substitute.set_rect.center();
        click(&mut picker, at, &mut run);
        assert_eq!(picker.solid.range.substitute.anchor, Some(best));
        assert!(
            picker
                .solid
                .range
                .substitute
                .cache
                .as_ref()
                .unwrap()
                .1
                .as_ref()
                .unwrap()
                .alternatives
                .iter()
                .all(|a| a.display_delta.is_some() && a.index != best)
        );
        // Deliberately lock all three axes; no distinct reference exists.
        for i in 0..3 {
            let at = picker.solid.range.substitute.lock_rects[i].center();
            click(&mut picker, at, &mut run);
        }
        assert!(picker.solid.range.substitute.cache.as_ref().unwrap().1.as_ref().unwrap().alternatives.is_empty());
        assert_eq!(picker.candidate, Some(best));
        assert_eq!(picker.current, Some(rgb));
        // Narrow current actual key away from the target's V3/4. The
        // Match target stays anchored; reopening uses the new exact key.
        click(&mut picker, lower(3), &mut run);
        picker.solid.range.draft = Key { min_value: 100, max_value: 100, ..Key::default() };
        assert_eq!(run(&mut picker, vec![]), None);
        let at = picker.solid.range.apply_rect.center();
        click(&mut picker, at, &mut run);
        click(&mut picker, lower(5), &mut run);
        let report = picker.solid.range.substitute.cache.as_ref().unwrap().1.as_ref().unwrap();
        assert_eq!(report.spec.anchor, best);
        assert_eq!(report.spec.key.min_value, 100);
        assert!(!report.anchor_inside_key && report.alternatives.is_empty());
        // Restore the all-source key, relax only C. Actual displayable
        // references on the anchored H/V exist; use only the normal footer.
        click(&mut picker, lower(3), &mut run);
        picker.solid.range.draft = Key::default();
        assert_eq!(run(&mut picker, vec![]), None);
        let at = picker.solid.range.apply_rect.center();
        click(&mut picker, at, &mut run);
        click(&mut picker, lower(5), &mut run);
        let at = picker.solid.range.substitute.lock_rects[2].center();
        click(&mut picker, at, &mut run);
        let (next, r) = picker.solid.range.substitute.visible.first().copied().unwrap();
        click(&mut picker, r.center(), &mut run);
        assert_ne!(next, best);
        assert_eq!(picker.candidate, Some(next));
        assert_eq!(picker.current, Some(rgb));
        let use_at = picker.use_rect.unwrap().center();
        assert_eq!(run(&mut picker, ptr(use_at, true)), None);
        assert_eq!(run(&mut picker, ptr(use_at, false)), Some(chips()[next].rgb));
        assert_eq!(palettes.list(), before);
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn munsell_native_substitute_neutral_retarget_and_distinct_keyboard_focus() {
        use egui::{FullOutput, Key as Keyboard, Shape, output::OutputEvent};
        fn has_stroke(shape: &Shape, rect: Rect, stroke: Stroke) -> bool {
            match shape {
                Shape::Rect(r) => r.rect == rect && r.stroke == stroke,
                Shape::Vec(shapes) => shapes.iter().any(|s| has_stroke(s, rect, stroke)),
                _ => false,
            }
        }
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let file = std::env::temp_dir().join(format!(
            "menrva-substitute-neutral-{}-{}.json",
            std::process::id(),
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos()
        ));
        let palettes = Palettes::open(file.to_string_lossy().into_owned());
        let before = palettes.list();
        let rgb = 0x35547B;
        let rect = Rect::from_min_size(pos2(16., 16.), vec2(350., 440.));
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(500., 550.));
        let anchor = lookup_notation("5R 5/2").unwrap();
        let neutral = lookup_notation("N5").unwrap();
        let mut picker = MunsellPicker::default();
        picker.sync(rgb);
        picker.page(chips()[anchor].hue);
        picker.select(anchor);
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
            (selected, output)
        };
        let ptr = |pos: Pos2, pressed| {
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ]
        };
        let key = |key, pressed| {
            vec![Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: Modifiers::NONE }]
        };
        let click =
            |p: &mut MunsellPicker,
             at: Pos2,
             run: &mut dyn FnMut(&mut MunsellPicker, Vec<Event>) -> (Option<u32>, FullOutput)| {
                assert_eq!(run(p, ptr(at, true)).0, None);
                assert_eq!(run(p, ptr(at, false)).0, None);
                assert_eq!(run(p, vec![]).0, None);
                assert_eq!(p.current, Some(rgb));
            };
        let top = |i: usize| pos2(rect.left() + (i as f32 + 0.5) * rect.width() / 6., rect.top() + 12.5);
        let lower = |i: usize| pos2(rect.left() + (i as f32 + 0.5) * rect.width() / 6., rect.top() + 39.5);
        for _ in 0..3 {
            assert_eq!(run(&mut picker, vec![]).0, None);
        }
        click(&mut picker, top(4), &mut run);
        assert_eq!(picker.solid.view, View::Range);
        click(&mut picker, lower(5), &mut run);
        assert_eq!(picker.solid.range.pane, Pane::Match);
        let at = picker.solid.range.substitute.rank_rects[3].center();
        click(&mut picker, at, &mut run);
        let state = &picker.solid.range.substitute;
        let report = state.cache.as_ref().unwrap().1.as_ref().unwrap();
        assert_eq!(report.spec.anchor, anchor);
        assert_eq!(report.spec.rank, Rank::HueFirst);
        assert_eq!(report.spec.locks, Locks { value: true, ..Default::default() });
        assert_eq!(report.alternatives.len(), 236);
        assert_eq!(report.alternatives.last().unwrap().index, neutral);
        let (first, first_rect) = state.visible[0];
        let (second, second_rect) = state.visible[1];
        assert_ne!(first, second);
        click(&mut picker, first_rect.center(), &mut run);
        assert_eq!(picker.candidate, Some(first));
        // Actual Tab traverses to the next alternative without staging it.
        let (changed, focused) = run(&mut picker, key(Keyboard::Tab, true));
        assert_eq!(changed, None);
        assert_eq!(picker.candidate, Some(first));
        let (changed, settled) = run(&mut picker, key(Keyboard::Tab, false));
        assert_eq!(changed, None);
        let identity = format!("{}   #{:06X}", notation(&chips()[second]), chips()[second].rgb);
        assert!(focused.platform_output.events.iter().chain(&settled.platform_output.events).any(|e| {
            matches!(e, OutputEvent::FocusGained(info) if info.enabled && info.selected == Some(false)
                && info.label.as_deref().is_some_and(|s| s.contains(&identity) && s.contains("ΔV")))
        }));
        // The selected first row still has its stage border, while the
        // independently focused second row has the two-tone keyboard ring.
        let has = |r, stroke| settled.shapes.iter().any(|s| has_stroke(&s.shape, r, stroke));
        assert!(has(first_rect, Stroke::new(1., argb(PANEL_TITLE))));
        assert!(!has(first_rect, Stroke::new(3., Color32::BLACK)));
        assert!(has(second_rect, Stroke::new(3., Color32::BLACK)));
        assert!(has(second_rect.shrink(1.), Stroke::new(1.5, Color32::WHITE)));
        assert_eq!(run(&mut picker, key(Keyboard::Enter, true)).0, None);
        assert_eq!(run(&mut picker, key(Keyboard::Enter, false)).0, None);
        assert_eq!(picker.candidate, Some(second));
        assert_eq!(picker.solid.range.substitute.anchor, Some(anchor));
        assert_eq!(picker.current, Some(rgb));

        // Reach the real neutral at the end of Hue-first ordering through
        // actual next-page controls. Merely staging it must not retarget.
        let max_pages = picker.solid.range.substitute.cache.as_ref().unwrap().1.as_ref().unwrap().alternatives.len();
        for _ in 0..max_pages {
            let state = &picker.solid.range.substitute;
            if state.visible.iter().any(|(id, _)| *id == neutral) {
                break;
            }
            let page = state.page;
            let at = state.next_rect.center();
            click(&mut picker, at, &mut run);
            assert_eq!(picker.solid.range.substitute.page, page + 1);
        }
        let state = &picker.solid.range.substitute;
        assert!(state.page > 0);
        let neutral_rect = state.visible.iter().find(|(id, _)| *id == neutral).unwrap().1;
        click(&mut picker, neutral_rect.center(), &mut run);
        assert_eq!(picker.candidate, Some(neutral));
        let state = &picker.solid.range.substitute;
        assert_eq!(state.anchor, Some(anchor));
        assert_eq!(state.rank, Rank::HueFirst);
        assert!(state.page > 0);
        let at = state.set_rect.center();
        click(&mut picker, at, &mut run);
        let state = &picker.solid.range.substitute;
        assert_eq!(state.anchor, Some(neutral));
        assert_eq!(state.rank, Rank::Source);
        assert_eq!(state.page, 0);
        let report = state.cache.as_ref().unwrap().1.as_ref().unwrap();
        assert_eq!(report.spec.anchor, neutral);
        assert_eq!(report.spec.rank, Rank::Source);
        assert_eq!(report.spec.locks, Locks { value: true, ..Default::default() });
        assert_eq!(report.alternatives.len(), 236);
        assert!(report.alternatives.iter().all(|a| a.value_tenths == 0 && a.hue_steps.is_none()));

        // Hue-first is disabled for neutral anchors; exact Hue lock still
        // admits neutrals only. V remains locked until explicitly changed.
        let at = state.rank_rects[3].center();
        click(&mut picker, at, &mut run);
        assert_eq!(picker.solid.range.substitute.rank, Rank::Source);
        let at = picker.solid.range.substitute.lock_rects[0].center();
        click(&mut picker, at, &mut run);
        let state = &picker.solid.range.substitute;
        assert!(state.cache.as_ref().unwrap().1.as_ref().unwrap().alternatives.is_empty());
        let at = state.lock_rects[1].center();
        click(&mut picker, at, &mut run);
        let state = &picker.solid.range.substitute;
        let report = state.cache.as_ref().unwrap().1.as_ref().unwrap();
        assert_eq!(report.alternatives.len(), 10);
        assert_eq!(report.spec.locks, Locks { hue: true, ..Default::default() });
        assert!(
            report
                .alternatives
                .iter()
                .all(|a| a.index != neutral && chips()[a.index].hue.is_none() && a.hue_steps.is_none())
        );
        assert_eq!(picker.candidate, Some(neutral));
        assert_eq!(picker.current, Some(rgb));
        assert_eq!(palettes.list(), before);
        let (next, at) = state.visible[0];
        click(&mut picker, at.center(), &mut run);
        assert_eq!(picker.candidate, Some(next));
        assert_eq!(picker.solid.range.substitute.anchor, Some(neutral));
        assert_eq!(picker.current, Some(rgb));
        let use_at = picker.use_rect.unwrap().center();
        assert_eq!(run(&mut picker, ptr(use_at, true)).0, None);
        assert_eq!(run(&mut picker, ptr(use_at, false)).0, Some(chips()[next].rgb));
        assert_eq!(picker.current, Some(chips()[next].rgb));
        assert_eq!(palettes.list(), before);
        let _ = std::fs::remove_file(file);
    }

    #[test]
    fn munsell_substitute_retarget_only_resets_inadmissible_hue_priority() {
        let chromatic = lookup_notation("5R 5/2").unwrap();
        let other = lookup_notation("5R 5/4").unwrap();
        let neutral = lookup_notation("N5").unwrap();
        for rank in [Rank::Source, Rank::ValueFirst, Rank::ChromaFirst, Rank::HueFirst] {
            let mut state = SubstituteState::default();
            state.begin(Some(chromatic));
            state.rank = rank;
            state.locks = Locks { hue: true, value: false, chroma: true };
            state.page = 2;
            let locks = state.locks;
            let spec = Spec { anchor: chromatic, key: Key::default(), locks, rank };
            state.cache = Some((spec, substitute::find(spec)));
            state.retarget(Some(usize::MAX));
            state.retarget(None);
            assert_eq!(state.anchor, Some(chromatic));
            assert_eq!(state.page, 2);
            assert_eq!(state.rank, rank);
            assert_eq!(state.cache.as_ref().unwrap().0, spec);
            state.retarget(Some(other));
            assert_eq!(state.anchor, Some(other));
            assert_eq!(state.rank, rank);
            assert_eq!(state.page, 0);
            assert!(state.cache.is_none());
            state.retarget(Some(neutral));
            assert_eq!(state.anchor, Some(neutral));
            assert_eq!(state.rank, if rank == Rank::HueFirst { Rank::Source } else { rank });
            assert_eq!(state.locks, locks);
        }
    }
    #[test]
    fn munsell_native_substitute_compact_paging_and_no_target_drift() {
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let body = Rect::from_min_size(pos2(6., 60.), vec2(244., 157.));
        let target = lookup_notation("7.5PB 1/38").unwrap();
        let mut state = SubstituteState::default();
        state.begin(Some(target));
        let other = lookup_notation("5R 5/2").unwrap();
        state.begin(Some(other));
        let mut output = ctx.run_ui(
            RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(270., 320.))), ..Default::default() },
            |ui| {
                let _ = state.show(ui, body, Id::unique("compact substitute"), Some(other), Key::default());
            },
        );
        let drawn = !output.shapes.is_empty();
        output.textures_delta.clear();
        assert!(drawn);
        assert_eq!(state.anchor, Some(target));
        assert!(
            state.visible.len() >= 2 && state.visible.iter().all(|(_, r)| body.contains(r.min) && body.contains(r.max))
        );
        assert!(state.cache.as_ref().unwrap().1.as_ref().unwrap().alternatives.len() > state.visible.len());
        assert!(
            axis_line(&Alternative {
                index: other,
                hue_steps: None,
                value_tenths: 20,
                chroma: -2,
                source_delta: 3.,
                display_delta: None
            })
            .contains("ΔH —")
        );
    }
}
