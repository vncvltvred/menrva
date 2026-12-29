use super::*;
use crate::colour_panel::{Channel, Selection};
use menrva_core::{
    NativeAtlasStudyRoute,
    viewing_conditions::{Appearance, Surround, ViewingConditions, compact_correlate},
};

fn correlates(a: Option<Appearance>) -> String {
    let Some(a) = a else { return "Unavailable".into() };
    let [j, c, q, m, s] = [a.j, a.c, a.q, a.m, a.s].map(compact_correlate);
    let h = crate::colour_panel::hue_label(a.h);
    format!("J {j}   C {c}   h {h}\nQ {q}   M {m}   s {s}")
}

impl Inspector {
    pub(super) fn colour(&self, v: &ColourView, cx: &Context<Self>) -> (Div, Div) {
        let mut body = stack()
            .child(row().children(v.current.as_ref().map(|s| chip(s.srgb))).child(format!("#{:06X}", v.paint.code())))
            .child(note(format!("Canvas RGB · {}", v.profile)));
        if let Some(current) = &v.current {
            let route = match current.route {
                NativeAtlasStudyRoute::BuiltinRgb { outside_srgb: false } => "built-in RGB",
                NativeAtlasStudyRoute::BuiltinRgb { outside_srgb: true } => "clipped to sRGB",
                NativeAtlasStudyRoute::OwnedRgbIcc => "owned RGB ICC · gamut unknown",
                NativeAtlasStudyRoute::PressIcc => "press ICC · gamut unknown",
            };
            body = body.child(note(format!("Study sRGB #{:06X} · {route}", current.srgb)));
            if current.uses_white_override() {
                body = body.child(note("Nominal display white override"));
            }
        } else {
            body = body.child(note("Managed preview unavailable for this profile."));
        }
        body = body.child(self.palette(v, cx));
        for group in [Group::Channels, Group::Atlas, Group::Appearance] {
            body = body.child(self.fold(group, cx));
            if self.group == Some(group) {
                body = body.child(match group {
                    Group::Channels => self.channels(v, cx),
                    Group::Atlas => self.atlas(v, cx),
                    _ => self.appearance(v, cx),
                });
            }
        }
        let mut footer = stack().pt_2().border_t_1().border_color(rgb(EDGE));
        if let Some(choice) = &v.staged {
            let (label, apply) = if choice.is_clipped() {
                ("Use clipped code", ColourIntent::ApplyClipped)
            } else {
                ("Use code", ColourIntent::Apply)
            };
            let detail = match choice {
                Selection::Channels(p) => format!("RGB edit · #{:06X}", p.code()),
                Selection::Swatch { slot, paint } => format!("Swatch {} · #{:06X}", slot + 1, paint.code()),
                Selection::Atlas(a) => format!("{} · #{:06X}", a.notation, a.chip.rgb),
            };
            footer = footer
                .child(row().children(v.preview_srgb.map(chip)).child(note(detail)))
                .child(note("Apply the code in the canvas profile."))
                .child(
                    row()
                        .child(self.button("discard", "Discard", ColourIntent::Discard, cx))
                        .child(self.button(label, label, apply, cx).bg(rgb(CRIMSON))),
                );
        } else {
            footer = footer.child(note("Select a swatch or edit RGB to stage a colour."));
        }
        (body, footer)
    }

    fn palette(&self, v: &ColourView, cx: &Context<Self>) -> Div {
        let Some(page) = &v.palette else { return note("No palette available.") };
        let mut pages = row();
        if let Some(i) = page.index.checked_sub(1) {
            pages = pages
                .child(self.button("prev-palette", "‹", ColourIntent::Browse(i), cx).aria_label("Previous palette"));
        }
        pages = pages.child(note(format!("{} / {}", u64::from(page.index) + 1, page.count)));
        if let Some(i) = page.index.checked_add(1).filter(|i| (*i as usize) < page.count) {
            pages =
                pages.child(self.button("next-palette", "›", ColourIntent::Browse(i), cx).aria_label("Next palette"));
        }
        let mut slots = row();
        for (slot, (&code, &display)) in page.row.colors.iter().zip(&page.display).enumerate() {
            let Some(code) = code else {
                slots = slots.child(div().w(px(32.)).h(px(32.)).border_1().border_color(rgb(EDGE)).bg(rgb(WELL)));
                continue;
            };
            let selected = matches!(v.staged.as_ref(),Some(Selection::Swatch{slot:s,..}) if *s==slot);
            let mut swatch = self
                .button(format!("swatch-{}-{slot}-{code}", page.index), "", ColourIntent::Swatch(slot), cx)
                .p_1()
                .aria_label(format!("{} swatch {} · RGB #{code:06X}", page.row.name, slot + 1))
                .aria_selected(selected);
            if selected {
                swatch = swatch.bg(rgb(TEAL));
            }
            slots = slots.child(if let Some(srgb) = display {
                swatch.child(chip(srgb))
            } else {
                swatch.child(format!("#{code:06X}"))
            });
        }
        stack().child(page.row.name.clone()).child(pages).child(slots)
    }

    fn channels(&self, v: &ColourView, cx: &Context<Self>) -> Div {
        let [_, r, g, b] = v.channels().code().to_be_bytes();
        let mut panel = stack().child(note("Edit the current canvas code. Other channels keep their precision."));
        for (channel, name, value) in
            [(Channel::Red, "Red", r), (Channel::Green, "Green", g), (Channel::Blue, "Blue", b)]
        {
            let mut steps = row();
            for step in [-16i16, -1, 1, 16] {
                let next = i16::from(value) + step;
                if let Ok(next) = u8::try_from(next) {
                    steps = steps.child(
                        self.button(
                            format!("{name}-{step}"),
                            format!("{step:+}"),
                            ColourIntent::Channel(channel, next),
                            cx,
                        )
                        .aria_label(format!("{name} {value}, change to {next}")),
                    );
                }
            }
            panel = panel.child(note(format!("{name}  {value}"))).child(steps);
        }
        panel
    }

    fn atlas(&self, v: &ColourView, cx: &Context<Self>) -> Div {
        let mut panel = stack().child(self.button("paste-atlas", "Paste notation", Action::PasteNotation, cx));
        if let Some((index, delta)) = v.closest_display {
            panel = panel.child(self.button(
                "nearest-display",
                format!("Match preview · ΔE₀₀ {delta:.2}"),
                ColourIntent::Atlas(index),
                cx,
            ));
        }
        let Some(Selection::Atlas(a)) = &v.staged else {
            return panel.child(note("Paste an atlas notation such as 5R 5/4 or N 5/."));
        };
        let mut nav = row();
        if let Some(index) = a.index.checked_sub(1) {
            nav = nav
                .child(self.button("prev-chip", "‹", ColourIntent::Atlas(index), cx).aria_label("Previous reference"));
        }
        nav = nav.child(a.notation.clone());
        if let Some(index) = a.next {
            nav = nav.child(self.button("next-chip", "›", ColourIntent::Atlas(index), cx).aria_label("Next reference"));
        }
        panel =
            panel.child(nav).child(self.button("copy-notation", "Copy notation", Action::Copy(a.notation.clone()), cx));
        let provenance =
            if a.chip.hue.is_some() { "Renotation · Illuminant C" } else { "Ideal neutral · hue undefined" };
        panel = panel.child(note(format!("{provenance}\nRelative Y {:.4} · Yw 100", a.source.normalized_y_percent)));
        if let Some([x, y]) = a.source.illuminant_c_sample_xy() {
            panel = panel.child(note(format!("x {x:.5}   y {y:.5}")));
        } else {
            panel = panel.child(note("Chromaticity undefined"));
        }
        if !a.chip.in_gamut {
            panel = panel.child(note("Outside sRGB. Preview and apply use a clipped approximation."));
            if let Some(i) = a.lower_chroma {
                panel = panel.child(self.button("less-chroma", "Lower chroma · same H/V", ColourIntent::Atlas(i), cx));
            }
            if let Some((i, d)) = a.nearest_reference {
                panel = panel
                    .child(self.button("near-reference", format!("In gamut · ΔE₀₀ {d:.2}"), ColourIntent::Atlas(i), cx))
                    .child(note("Nearest source in D65 Lab. Hue or value may differ."));
            }
        }
        panel
    }

    fn appearance(&self, v: &ColourView, cx: &Context<Self>) -> Div {
        let c = v.conditions;
        let mut panel = stack()
            .child(note("Hypothetical sRGB D65 study. No display calibration."))
            .child(note(format!("Current preview\n{}", correlates(v.current_cam))));
        if v.staged.is_some() {
            panel = panel.child(note(format!("Staged preview\n{}", correlates(v.staged_cam))));
        }
        let mut surround = row();
        for (mode, name) in [(Surround::Average, "Average"), (Surround::Dim, "Dim"), (Surround::Dark, "Dark")] {
            let selected = c.surround == mode;
            surround = surround.child(
                self.button(name, name, ColourIntent::Conditions(ViewingConditions { surround: mode, ..c }), cx)
                    .aria_selected(selected)
                    .bg(rgb(if selected { CRIMSON } else { PANEL })),
            );
        }
        panel = panel.child(surround);
        for (is_adapting, field, value, step) in
            [(true, "LA · cd/m²", c.adapting_luminance, 10.), (false, "Yb · Yw 100", c.background_luminance, 5.)]
        {
            let mut actions = row();
            for change in [-step, -1., 1., step] {
                let mut next = c;
                if is_adapting {
                    next.adapting_luminance += change;
                } else {
                    next.background_luminance += change;
                }
                if next.valid() {
                    actions = actions.child(
                        self.button(
                            format!("{field}-{change}"),
                            format!("{change:+}"),
                            ColourIntent::Conditions(next),
                            cx,
                        )
                        .aria_label(format!("{field} {value}, change by {change:+}")),
                    );
                }
            }
            panel = panel.child(note(format!("{field}   {value}"))).child(actions);
        }
        panel
            .child(self.button(
                "adapt",
                if c.discount_illuminant { "Full adaptation · on" } else { "Full adaptation · off" },
                ColourIntent::Conditions(ViewingConditions { discount_illuminant: !c.discount_illuminant, ..c }),
                cx,
            ))
            .child(self.button(
                "cam-reset",
                "Reset viewing conditions",
                ColourIntent::Conditions(ViewingConditions::default()),
                cx,
            ))
    }
}
