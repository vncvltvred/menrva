use super::*;
use crate::colour_panel::{AtlasChoice, Channel, Selection};
use menrva_core::{
    NativeAtlasStudyReference, NativeAtlasStudyRoute, munsell,
    viewing_conditions::{Appearance, Surround, ViewingConditions, compact_correlate},
};

fn correlates(a: Option<Appearance>) -> String {
    let Some(a) = a else { return "Unavailable".into() };
    let [j, c, q, m, s] = [a.j, a.c, a.q, a.m, a.s].map(compact_correlate);
    let h = crate::colour_panel::hue_label(a.h);
    format!("J {j}   C {c}   h {h}\nQ {q}   M {m}   s {s}")
}

fn paint_space(route: NativeAtlasStudyRoute, profile: &str) -> String {
    match route {
        NativeAtlasStudyRoute::PressIcc => format!("Paint RGB · Display P3\nPress ICC · {profile}"),
        _ => format!("Paint RGB · {profile}"),
    }
}

fn atlas_source(clipped: bool) -> &'static str {
    if clipped { "Atlas source · clipped sRGB" } else { "Atlas source · sRGB" }
}

fn source_detail(a: &AtlasChoice) -> String {
    let s = &a.source;
    let provenance = if a.chip.hue.is_some() { "Renotation" } else { "Ideal neutral · hue undefined" };
    let chromaticity = match s.illuminant_c_sample_xy() {
        Some([x, y]) => format!("Illuminant C · x {x:.5}   y {y:.5}"),
        None => {
            let [x, y] = s.illuminant_c_xy;
            format!("Sample xy undefined\nIlluminant C white · x {x:.5}   y {y:.5}")
        }
    };
    let raw = s.raw_y_percent_mgo.map_or_else(|| "n/a".to_owned(), |y| format!("{y:.4}%"));
    let [x, y, z] = s.d65_xyz;
    let [l, a, b] = s.d65_lab;
    format!(
        "{provenance}\n{chromaticity}\nRaw Y (MgO) {raw}\nNormalized Y {:.4} · Yw 100\nBradford D65 · Yw 100\nXYZ {x:.4}  {y:.4}  {z:.4}\nLab {l:.4}  {a:.4}  {b:.4}",
        s.normalized_y_percent
    )
}

fn lower_alternative(a: &AtlasChoice) -> Option<(usize, String)> {
    let id = a.lower_chroma?;
    let c = munsell::chips().get(id)?;
    if !c.in_gamut
        || c.hue.is_none()
        || c.hue != a.chip.hue
        || c.value_tenths != a.chip.value_tenths
        || c.chroma >= a.chip.chroma
    {
        return None;
    }
    let reduction = a.chip.chroma - c.chroma;
    Some((id, format!("{} · #{:06X}\nSame H/V · ΔC −{reduction}", munsell::notation(c), c.rgb)))
}

fn source_alternative(a: &AtlasChoice) -> Option<(usize, String)> {
    let (id, d) = a.nearest_reference?;
    let c = munsell::chips().get(id)?;
    if !c.in_gamut || !d.is_finite() || d < 0.0 {
        return None;
    }
    Some((id, format!("{} · #{:06X}\nNearest source · ΔE₀₀ {d:.4}", munsell::notation(c), c.rgb)))
}

fn paint_preview_label(title: &str, reference: &NativeAtlasStudyReference) -> String {
    let route = match reference.route {
        NativeAtlasStudyRoute::BuiltinRgb { outside_srgb: false } => "built-in RGB",
        NativeAtlasStudyRoute::BuiltinRgb { outside_srgb: true } => "clipped to sRGB",
        NativeAtlasStudyRoute::OwnedRgbIcc => "owned RGB ICC · gamut unknown",
        NativeAtlasStudyRoute::PressIcc => "press ICC · gamut unknown",
    };
    let white = if reference.uses_white_override() { "\nNominal display white override" } else { "" };
    format!("{title} · sRGB #{:06X}\n{route}{white}", reference.srgb)
}

impl Inspector {
    fn paint_preview(&self, id: &'static str, title: &str, reference: &NativeAtlasStudyReference) -> Div {
        let label = paint_preview_label(title, reference);
        row().child(chip(reference.srgb)).child(self.note(label.clone()).id(id).role(Role::Label).aria_label(label))
    }

    pub(super) fn colour(&self, v: &ColourView, cx: &Buttons<'_, '_, Self>) -> (Div, Div) {
        let mut body = stack().child(format!("Paint code #{:06X}", v.paint.code()));
        if let Some(current) = &v.current {
            body = body.child(self.note(paint_space(current.route, &current.profile))).child(self.paint_preview(
                "colour-current-preview",
                "Study",
                current,
            ));
        } else {
            body = body
                .child(self.note(format!("Document profile · {}", v.profile)))
                .child(self.note("Managed preview unavailable for this profile."));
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
            footer = match choice {
                Selection::Atlas(a) => {
                    let title = atlas_source(choice.is_clipped());
                    let source = row()
                        .child(chip(a.chip.rgb))
                        .child(self.note(format!("{} · {title} #{:06X}", a.notation, a.chip.rgb)));
                    footer.child(source).child(match &v.atlas_destination {
                        Some(reference) => self.paint_preview("colour-atlas-preview", "Same code as paint", reference),
                        None => self.note("Same code as paint · preview unsupported for this profile."),
                    })
                }
                Selection::Channels(paint) | Selection::Swatch { paint, .. } => {
                    let detail = match choice {
                        Selection::Swatch { slot, .. } => format!("Swatch {}", slot + 1),
                        _ => "RGB edit".into(),
                    };
                    let code = paint.code();
                    footer.child(self.note(format!("{detail} · paint code #{code:06X}"))).child(match &v.staged_paint {
                        Some(reference) => self.paint_preview("colour-draft-preview", "Staged paint", reference),
                        None => self.note("Managed preview unavailable for this profile."),
                    })
                }
            };
            footer = footer.child(
                row()
                    .child(self.button("discard", "Discard", ColourIntent::Discard, cx))
                    .child(self.commit_button(label, label, apply, cx)),
            );
        } else {
            footer = footer.child(self.note("Select a swatch or edit RGB to stage a colour."));
        }
        (body, footer)
    }

    fn palette(&self, v: &ColourView, cx: &Buttons<'_, '_, Self>) -> Div {
        let Some(page) = &v.palette else { return self.note("No palette available.") };
        let mut pages = row();
        if let Some(i) = page.index.checked_sub(1) {
            pages =
                pages.child(self.named_button("prev-palette", "‹", "Previous palette", ColourIntent::Browse(i), cx));
        }
        pages = pages.child(self.note(format!("{} / {}", u64::from(page.index) + 1, page.count)));
        if let Some(i) = page.index.checked_add(1).filter(|i| (*i as usize) < page.count) {
            pages = pages.child(self.named_button("next-palette", "›", "Next palette", ColourIntent::Browse(i), cx));
        }
        let mut slots = row();
        for (slot, (&code, &display)) in page.row.colors.iter().zip(&page.display).enumerate() {
            let Some(code) = code else {
                slots = slots.child(div().w(px(32.)).h(px(32.)).border_1().border_color(rgb(EDGE)).bg(rgb(WELL)));
                continue;
            };
            let selected = matches!(v.staged.as_ref(),Some(Selection::Swatch{slot:s,..}) if *s==slot);
            let mut swatch = self
                .named_button(
                    format!("swatch-{}-{slot}-{code}", page.index),
                    "",
                    format!("{} swatch {} · RGB #{code:06X}", page.row.name, slot + 1),
                    ColourIntent::Swatch(slot),
                    cx,
                )
                .p_1()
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

    fn channels(&self, v: &ColourView, cx: &Buttons<'_, '_, Self>) -> Div {
        let [_, r, g, b] = v.channels().code().to_be_bytes();
        let mut panel = stack().child(self.note("Edit the current canvas code. Other channels keep their precision."));
        for (channel, name, value) in
            [(Channel::Red, "Red", r), (Channel::Green, "Green", g), (Channel::Blue, "Blue", b)]
        {
            let mut steps = row();
            for step in [-16i16, -1, 1, 16] {
                let next = i16::from(value) + step;
                if let Ok(next) = u8::try_from(next) {
                    steps = steps.child(self.named_button(
                        format!("{name}-{step}"),
                        format!("{step:+}"),
                        format!("{name} {value}, change to {next}"),
                        ColourIntent::Channel(channel, next),
                        cx,
                    ));
                }
            }
            panel = panel.child(self.note(format!("{name}  {value}"))).child(steps);
        }
        panel
    }

    fn atlas(&self, v: &ColourView, cx: &Buttons<'_, '_, Self>) -> Div {
        let mut panel = stack().child(self.button("paste-atlas", "Paste notation", Action::PasteNotation, cx));
        if let Some((index, delta)) = v.closest_display {
            panel = panel.child(self.button(
                "nearest-display",
                format!("Current paint · display ΔE₀₀ {delta:.2}"),
                ColourIntent::Atlas(index),
                cx,
            ));
        }
        let Some(Selection::Atlas(a)) = &v.staged else {
            return panel.child(self.note("Paste an atlas notation such as 5R 5/4 or N 5/."));
        };
        let mut nav = row();
        if let Some(index) = a.index.checked_sub(1) {
            nav = nav.child(self.named_button("prev-chip", "‹", "Previous reference", ColourIntent::Atlas(index), cx));
        }
        nav = nav.child(a.notation.clone());
        if let Some(index) = a.next {
            nav = nav.child(self.named_button("next-chip", "›", "Next reference", ColourIntent::Atlas(index), cx));
        }
        panel =
            panel.child(nav).child(self.button("copy-notation", "Copy notation", Action::Copy(a.notation.clone()), cx));
        panel = panel.child(self.note(source_detail(a)));
        if !a.chip.in_gamut {
            panel = panel.child(self.note(
                "Outside sRGB · clipped preview. Select an in-gamut reference to stage it. HEX shows nominal sRGB.",
            ));
            let lower = lower_alternative(a);
            panel = panel.child(match &lower {
                Some((id, label)) => {
                    row().child(self.button("less-chroma", label.clone(), ColourIntent::Atlas(*id), cx))
                }
                None if a.lower_chroma.is_none() => self.note("No lower chroma in sRGB at this exact hue and value."),
                None => self.note("Lower chroma reference unavailable."),
            });
            panel = panel
                .child(self.note("Nearest source uses unquantized Bradford D65 Lab. Hue, value or chroma may change."));
            panel = panel.child(match source_alternative(a) {
                Some((id, label)) if lower.is_some_and(|(i, _)| i == id) => {
                    self.note(format!("Same alternative · {label}"))
                }
                Some((id, label)) => row().child(self.button("near-reference", label, ColourIntent::Atlas(id), cx)),
                None => self.note("Nearest in-gamut source unavailable."),
            });
        }
        panel
    }

    fn appearance(&self, v: &ColourView, cx: &Buttons<'_, '_, Self>) -> Div {
        let c = v.conditions;
        let mut panel = stack()
            .child(self.note("Hypothetical sRGB D65 study. No display calibration."))
            .child(self.note(format!("Current preview\n{}", correlates(v.current_cam))));
        if let Some(draft) = &v.staged {
            if matches!(draft, Selection::Atlas(_)) {
                let source = atlas_source(draft.is_clipped());
                panel = panel.child(self.note(format!("{source}\n{}", correlates(v.staged_cam))));
                panel = panel.child(if v.atlas_destination.is_some() {
                    self.note(format!("Same code as paint\n{}", correlates(v.atlas_destination_cam)))
                } else {
                    self.note("Same code as paint · CAM16 unavailable for this profile.")
                });
            } else {
                panel = panel.child(self.note(format!("Staged paint\n{}", correlates(v.staged_cam))));
            }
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
                    actions = actions.child(self.named_button(
                        format!("{field}-{change}"),
                        format!("{change:+}"),
                        format!("{field} {value}, change by {change:+}"),
                        ColourIntent::Conditions(next),
                        cx,
                    ));
                }
            }
            panel = panel.child(self.note(format!("{field}   {value}"))).child(actions);
        }
        panel
            .child(self.button(
                "adapt",
                if c.discount_illuminant {
                    "Adaptation · full D=1 (discount illuminant)"
                } else {
                    "Adaptation · model-calculated"
                },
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

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn equal_rgb_codes_keep_their_staged_paint_route() -> Result<(), crate::colour_panel::ColourError> {
        use crate::colour_panel::{ColourError, ColourPanel};
        let session = menrva_core::CanvasSession::new(8, 8);
        for (profile, raw, route) in [
            ("sRGB IEC61966-2.1", 0xff0000, "built-in RGB"),
            ("Display P3", 0xff0000, "clipped to sRGB"),
            ("Generic CMYK", 0xffffff, "press ICC · gamut unknown\nNominal display white override"),
        ] {
            assert!(session.set_new_profile(profile.to_owned()));
            let gb = if raw == 0xffffff { 1.0 } else { 0.0 };
            session.set_color(0.0, gb, gb);
            let before = (session.color(), session.edits(), session.profile());
            let expected = session.native_atlas_target().study_reference(raw).ok_or(ColourError::InvalidReference)?;
            let mut panel = ColourPanel::read(&session, None)?;
            panel.apply(&session, ColourIntent::Channel(Channel::Red, 255))?;
            let conditions = ViewingConditions { adapting_luminance: 12., ..ViewingConditions::default() };
            panel.apply(&session, ColourIntent::Conditions(conditions))?;
            let view = panel.view();
            let sample = view.staged_paint.as_ref().ok_or(ColourError::InvalidReference)?;
            assert_eq!(sample, &expected);
            assert_eq!(view.preview_srgb, Some(raw));
            assert_eq!(view.staged_cam, menrva_core::viewing_conditions::appearance(expected.srgb, conditions));
            assert_eq!(paint_preview_label("Staged paint", sample), format!("Staged paint · sRGB #{raw:06X}\n{route}"));
            panel.apply(&session, ColourIntent::Discard)?;
            assert!(panel.view().staged_paint.is_none() && panel.view().preview_srgb.is_none());
            assert_eq!((session.color(), session.edits(), session.profile()), before);
        }
        Ok(())
    }

    #[test]
    fn press_name_is_separate_from_rgb_encoding() {
        assert_eq!(
            paint_space(NativeAtlasStudyRoute::PressIcc, "Generic CMYK"),
            "Paint RGB · Display P3\nPress ICC · Generic CMYK"
        );
        assert_eq!(paint_space(NativeAtlasStudyRoute::OwnedRgbIcc, "Artist RGB"), "Paint RGB · Artist RGB");
        assert_ne!(atlas_source(true), atlas_source(false));
    }
}

#[cfg(test)]
mod atlas_card_tests {
    use super::{AtlasChoice, lower_alternative, source_alternative, source_detail};
    use crate::colour_panel::ColourError;

    #[test]
    fn clipped_source_keeps_two_distinct_alternatives() -> Result<(), ColourError> {
        let a = AtlasChoice::lookup("10RP 1/12")?;
        let (lower, label) = lower_alternative(&a).ok_or(ColourError::InvalidReference)?;
        let (near, nearest) = source_alternative(&a).ok_or(ColourError::InvalidReference)?;
        assert_eq!((a.index, lower, near), (2684, 2681, 2455));
        assert!(label.contains("10RP 1/6 · #") && label.contains("ΔC −6"));
        assert!(nearest.contains("2.5RP 2/10 · #") && nearest.contains("ΔE₀₀ 8.0974"));
        assert!(!a.chip.in_gamut);
        Ok(())
    }

    #[test]
    fn same_source_id_keeps_source_distance_and_rejects_bad_ids() -> Result<(), ColourError> {
        let mut a = AtlasChoice::lookup("10P 4/18")?;
        let (lower, _) = lower_alternative(&a).ok_or(ColourError::InvalidReference)?;
        let (near, label) = source_alternative(&a).ok_or(ColourError::InvalidReference)?;
        assert_eq!((lower, near), (2386, 2386));
        assert!(label.contains("ΔE₀₀ 2.2201"));
        a.lower_chroma = None;
        a.nearest_reference = None;
        assert!(lower_alternative(&a).is_none() && source_alternative(&a).is_none());
        a.lower_chroma = Some(usize::MAX);
        a.nearest_reference = Some((near, f64::NAN));
        assert!(lower_alternative(&a).is_none() && source_alternative(&a).is_none());
        a.lower_chroma = Some(2455);
        a.nearest_reference = Some((a.index, 1.));
        assert!(lower_alternative(&a).is_none() && source_alternative(&a).is_none());
        Ok(())
    }

    #[test]
    fn black_keeps_white_separate_from_missing_sample_xy() -> Result<(), ColourError> {
        let black = source_detail(&AtlasChoice::lookup("N 0/")?);
        assert!(black.contains("Sample xy undefined"));
        assert!(black.contains("Illuminant C white · x 0.31006   y 0.31616"));
        assert!(black.contains("Raw Y (MgO) n/a") && black.contains("Normalized Y 0.0000"));
        let red = source_detail(&AtlasChoice::lookup("5R 5/4")?);
        assert!(!red.contains("n/a") && !red.contains("Illuminant C white"));
        Ok(())
    }
}
