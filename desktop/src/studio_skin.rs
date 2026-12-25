//! Quiet opt-in modern workspace chrome; never a painting or proof transform.
//! Scoped to one native egui context. Legacy has no skin and follows its old
//! code paths, including previous custom/plugin styling.
use crate::look::{Weight, text_in};
use crate::workspace_geometry::{Accent, Mood, tokens};
use egui::emath::TSTransform;
use egui::{Align2, Color32, Context, Id, Pos2, Rect, Sense, Stroke, Ui, vec2};
use procraft_core::tr;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Skin {
    pub bar: Color32,
    pub panel: Color32,
    pub group: Color32,
    pub line: Color32,
    pub text: Color32,
    pub muted: Color32,
    pub focus: Color32,
    pub accent: Color32,
    pub header_reflow: bool,
    pub quiet_layers: bool,
    pub compact_names: bool,
}
fn rgba(v: u32) -> Color32 {
    let [a, r, g, b] = v.to_be_bytes();
    Color32::from_rgba_unmultiplied(r, g, b, a)
}
fn id() -> Id {
    Id::unique("native workspace quiet skin")
}
fn name_id() -> Id {
    Id::unique("native workspace title")
}

/// Active only for a selected real nonlegacy workspace. The neutral shell is
/// default; a supplied existing plugin accent is decorative on this shell,
/// while neutral outlined state and readable text remain independent.
#[cfg(test)]
pub(crate) fn configure(
    ctx: &Context,
    enabled: bool,
    light: bool,
    label: &str,
    given: Option<u32>,
    header_reflow: bool,
) {
    configure_appearance(ctx, enabled, light, label, given, header_reflow, AppearancePrefs::default());
}
pub(crate) fn configure_appearance(
    ctx: &Context,
    enabled: bool,
    light: bool,
    label: &str,
    given: Option<u32>,
    header_reflow: bool,
    appearance: AppearancePrefs,
) {
    let chosen = enabled.then(|| {
        let t = tokens(light, appearance.mood, appearance.token_accent());
        let plugin = if appearance.accent == AccentChoice::FollowPlugin { given } else { None };
        Skin {
            bar: rgba(t.chrome),
            panel: rgba(t.panel),
            group: rgba(t.recessed),
            line: rgba(t.line),
            text: rgba(t.text),
            muted: rgba(t.secondary),
            focus: rgba(t.focus),
            accent: rgba(plugin.map_or(t.accent, |v| 0xff00_0000 | (v & 0x00ff_ffff))),
            header_reflow,
            quiet_layers: appearance.quiet_layers,
            compact_names: appearance.compact_names,
        }
    });
    ctx.data_mut(|d| {
        d.insert_temp(id(), chosen);
        d.insert_temp(name_id(), if enabled { label.to_owned() } else { String::new() });
        #[cfg(test)]
        d.insert_temp(access_id(), None::<[Rect; 2]>);
    });
}
pub(crate) fn current(ctx: &Context) -> Option<Skin> {
    ctx.data(|d| d.get_temp::<Option<Skin>>(id())).flatten()
}
pub(crate) const PANEL_CORNER: f32 = 8.0;
pub(crate) const GROUP_CORNER: u8 = 6;
pub(crate) const SHADOW_BLUR: u8 = 14;
pub(crate) fn panel_shadow() -> Color32 {
    Color32::from_black_alpha(30)
}

/// A selected control has a neutral body/outline and an optional decorative
/// accent line. Inactive controls have no dark circular disc. Painted samples
/// and the color button do not pass through this function.
pub(crate) fn control(ui: &Ui, rect: Rect, selected: bool) -> Option<Color32> {
    let s = current(ui.ctx())?;
    if selected {
        let inner = rect.shrink(3.0);
        ui.painter().rect_filled(inner, GROUP_CORNER, s.group);
        ui.painter().rect_stroke(inner, GROUP_CORNER, Stroke::new(1.0, s.focus), egui::StrokeKind::Inside);
        let marker = Rect::from_center_size(Pos2::new(inner.center().x, inner.bottom() - 2.0), vec2(15.0, 1.5));
        ui.painter().rect_filled(marker, 0, s.accent);
    }
    Some(if selected { s.text } else { s.muted })
}

/// Header access is routed by Interface through the exact existing actions,
/// not a second command palette or workspace handler.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Access {
    Commands,
    Workspaces,
}
#[derive(Clone, Copy)]
struct Slots {
    commands: Rect,
    workspace: Rect,
    compact: bool,
}
fn access_slots(room: Rect) -> Option<Slots> {
    let w = room.width();
    let (commands, workspace, gap, compact) = if w >= 244.0 {
        (96.0, 140.0, 8.0, false)
    } else if w >= 158.0 {
        (84.0, 68.0, 6.0, false)
    } else if w >= 100.0 {
        (48.0, 48.0, 4.0, true)
    } else {
        return None;
    };
    if room.height() < 36.0 {
        return None;
    }
    let left = room.center().x - (commands + workspace + gap) / 2.0;
    let top = room.center().y - 18.0;
    Some(Slots {
        commands: Rect::from_min_size(Pos2::new(left, top), vec2(commands, 36.0)),
        workspace: Rect::from_min_size(Pos2::new(left + commands + gap, top), vec2(workspace, 36.0)),
        compact,
    })
}
#[cfg(test)]
fn access_id() -> Id {
    Id::unique("last native workspace access cells")
}
#[cfg(test)]
pub(crate) fn last_access(ctx: &Context) -> Option<[Rect; 2]> {
    ctx.data(|d| d.get_temp::<Option<[Rect; 2]>>(access_id())).flatten()
}
pub(crate) fn access(ui: &Ui, to_window: TSTransform, room: Rect) -> Option<Access> {
    let s = current(ui.ctx())?;
    let slots = access_slots(room)?;
    let name = ui.ctx().data(|d| d.get_temp::<String>(name_id())).unwrap_or_default();
    let cmd = if slots.compact { tr("Find") } else { tr("Commands") };
    let desk = if slots.compact {
        tr("Desk")
    } else if slots.workspace.width() < 100.0 {
        tr("Workspace")
    } else {
        &name
    };
    #[cfg(test)]
    {
        let cells = [to_window.mul_rect(slots.commands), to_window.mul_rect(slots.workspace)];
        ui.ctx().data_mut(|d| d.insert_temp(access_id(), Some(cells)));
    }
    let mut pressed = None;
    for (which, rect, label, tip) in [
        (Access::Commands, slots.commands, cmd, tr("Commands")),
        (Access::Workspaces, slots.workspace, desk, tr("Workspaces")),
    ] {
        let response = ui.interact(
            to_window.mul_rect(rect),
            ui.scope_id().with(("workspace header", which as u8)),
            Sense::click(),
        );
        let hovered = response.hovered() || response.has_focus();
        let clicked = response.clicked();
        if hovered {
            ui.painter().rect_filled(rect, GROUP_CORNER, s.group);
            ui.painter().rect_stroke(rect, GROUP_CORNER, Stroke::new(1.0, s.focus), egui::StrokeKind::Inside);
        } else {
            ui.painter().rect_stroke(rect, GROUP_CORNER, Stroke::new(1.0, s.line), egui::StrokeKind::Inside);
        }
        text_in(
            ui.painter(),
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            13.0,
            Weight::Medium,
            s.text,
            (rect.width() - 8.0).max(1.0),
        );
        let _ = response.on_hover_text(tip);
        if clicked {
            pressed = Some(which);
        }
    }
    pressed
}

/// An ordinary interface preference, independent of documents and the
/// workspace geometry book. Legacy always bypasses it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AccentChoice {
    FollowPlugin,
    Neutral,
    Oxblood,
    Ochre,
    Cool,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct AppearancePrefs {
    pub mood: Mood,
    pub accent: AccentChoice,
    pub quiet_layers: bool,
    pub compact_names: bool,
}
impl Default for AppearancePrefs {
    fn default() -> Self {
        Self { mood: Mood::Neutral, accent: AccentChoice::FollowPlugin, quiet_layers: true, compact_names: true }
    }
}
impl AppearancePrefs {
    pub(crate) fn encode(self) -> String {
        let mood = match self.mood {
            Mood::Neutral => "neutral",
            Mood::Weathered => "weathered",
        };
        let accent = match self.accent {
            AccentChoice::FollowPlugin => "plugin",
            AccentChoice::Neutral => "neutral",
            AccentChoice::Oxblood => "oxblood",
            AccentChoice::Ochre => "ochre",
            AccentChoice::Cool => "cool",
        };
        let rows = if self.quiet_layers { "quiet" } else { "classic" };
        let names = if self.compact_names { "compact" } else { "classic" };
        format!("1 {mood} {accent} {rows} {names}")
    }
    pub(crate) fn decode(s: &str) -> Option<Self> {
        if s.len() > 80 {
            return None;
        }
        let parts: Vec<_> = s.split_ascii_whitespace().collect();
        let ["1", mood, accent, rows, names] = parts.as_slice() else { return None };
        let mood = match *mood {
            "neutral" => Mood::Neutral,
            "weathered" => Mood::Weathered,
            _ => return None,
        };
        let accent = match *accent {
            "plugin" => AccentChoice::FollowPlugin,
            "neutral" => AccentChoice::Neutral,
            "oxblood" => AccentChoice::Oxblood,
            "ochre" => AccentChoice::Ochre,
            "cool" => AccentChoice::Cool,
            _ => return None,
        };
        let quiet_layers = match *rows {
            "quiet" => true,
            "classic" => false,
            _ => return None,
        };
        let compact_names = match *names {
            "compact" => true,
            "classic" => false,
            _ => return None,
        };
        let prefs = Self { mood, accent, quiet_layers, compact_names };
        (prefs.encode() == s).then_some(prefs)
    }
    fn token_accent(self) -> Accent {
        match self.accent {
            AccentChoice::FollowPlugin | AccentChoice::Neutral => Accent::Neutral,
            AccentChoice::Oxblood => Accent::Oxblood,
            AccentChoice::Ochre => Accent::Ochre,
            AccentChoice::Cool => Accent::Cool,
        }
    }
    pub(crate) fn controls(&mut self, ui: &mut Ui) {
        ui.label(tr("These interface-only preferences apply to native workspaces. Legacy keeps its previous appearance; no painting or proof colors change."));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Chrome"));
            ui.selectable_value(&mut self.mood, Mood::Neutral, tr("Neutral"));
            ui.selectable_value(&mut self.mood, Mood::Weathered, tr("Weathered"));
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Accent"));
            for (choice, label) in [
                (AccentChoice::FollowPlugin, "Follow plugin"),
                (AccentChoice::Neutral, "Neutral"),
                (AccentChoice::Oxblood, "Oxblood"),
                (AccentChoice::Ochre, "Ochre"),
                (AccentChoice::Cool, "Cool"),
            ] {
                ui.selectable_value(&mut self.accent, choice, tr(label));
            }
        });
        ui.checkbox(&mut self.quiet_layers, tr("Quiet layer highlights"));
        ui.checkbox(&mut self.compact_names, tr("More room for layer names"));
        if ui.button(tr("Reset workspace appearance")).clicked() {
            *self = Self::default();
        }
    }
}

/// These are existing layer ownership states, not an inference from color or
/// thumbnail. Distinct marks make each legible without saturated fill.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum LayerMark {
    Current,
    Picked,
    Related,
}
impl LayerMark {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Current => "Current layer",
            Self::Picked => "Picked layer",
            Self::Related => "Related layer or mask",
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LayerTreatment {
    pub mark: LayerMark,
    pub fill: Color32,
    pub ink: Color32,
    pub check: Color32,
    focus: Color32,
    accent: Color32,
}
pub(crate) fn layer_mark(current: bool, picked: bool, related: bool) -> Option<LayerMark> {
    if current {
        Some(LayerMark::Current)
    } else if picked {
        Some(LayerMark::Picked)
    } else if related {
        Some(LayerMark::Related)
    } else {
        None
    }
}
pub(crate) fn layer_treatment(ctx: &Context, mark: LayerMark) -> Option<LayerTreatment> {
    let s = current(ctx).filter(|s| s.quiet_layers)?;
    let fill = match mark {
        LayerMark::Current => s.group,
        LayerMark::Picked => s.panel,
        LayerMark::Related => crate::look::mix(s.panel, s.group, 0.5),
    };
    let ink = if mark == LayerMark::Related { s.muted } else { s.text };
    Some(LayerTreatment { mark, fill, ink, check: ink, focus: s.focus, accent: s.accent })
}
impl LayerTreatment {
    pub(crate) fn marker(self, painter: &egui::Painter, rect: Rect, corner: egui::CornerRadius) {
        // Right edge is independent of the actual user/plugin label strip
        // on the left and clear of the existing visibility checkboxes.
        if rect.width() < 8.0 || rect.height() < 3.0 {
            return;
        }
        let unit = (rect.height() / 35.0).clamp(0.25, 1.0);
        let x = rect.right() - 3.0 * unit;
        let cy = rect.center().y;
        let h = 8.0 * unit;
        let line = |a: Pos2, b: Pos2, col| painter.line_segment([a, b], Stroke::new(1.5 * unit, col));
        match self.mark {
            LayerMark::Current => {
                painter.rect_stroke(
                    rect.shrink(unit),
                    corner,
                    Stroke::new(1.25 * unit, self.focus),
                    egui::StrokeKind::Inside,
                );
                line(Pos2::new(x, cy - h), Pos2::new(x, cy + h), self.accent);
            }
            LayerMark::Picked => {
                line(Pos2::new(x, cy - h), Pos2::new(x, cy - 2.0 * unit), self.focus);
                line(Pos2::new(x, cy + 2.0 * unit), Pos2::new(x, cy + h), self.focus);
            }
            LayerMark::Related => {
                line(Pos2::new(x - 6.0 * unit, cy), Pos2::new(x, cy), self.focus);
            }
        }
    }
}
pub(crate) fn compact_layer_names(ctx: &Context) -> bool {
    current(ctx).is_some_and(|s| s.compact_names)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn workspace_appearance_strict_codec_and_override_changes_only_native_skin() {
        for mood in [Mood::Neutral, Mood::Weathered] {
            for accent in [
                AccentChoice::FollowPlugin,
                AccentChoice::Neutral,
                AccentChoice::Oxblood,
                AccentChoice::Ochre,
                AccentChoice::Cool,
            ] {
                for quiet_layers in [false, true] {
                    for compact_names in [false, true] {
                        let p = AppearancePrefs { mood, accent, quiet_layers, compact_names };
                        assert_eq!(AppearancePrefs::decode(&p.encode()), Some(p));
                    }
                }
            }
        }
        for invalid in [
            "",
            "2 neutral plugin quiet compact",
            "1 unknown plugin quiet compact",
            "1 neutral arbitrary quiet compact",
            "1 neutral plugin quiet compact extra",
            "1  neutral plugin quiet compact",
        ] {
            assert!(AppearancePrefs::decode(invalid).is_none(), "{invalid}");
        }
        let p = AppearancePrefs::decode("1 weathered oxblood classic classic").unwrap();
        let ctx = Context::default();
        configure_appearance(&ctx, true, false, "Studio", Some(0x12ff34), true, p);
        let sk = current(&ctx).unwrap();
        assert_eq!(sk.panel, Color32::from_rgb(42, 40, 38));
        assert_eq!(sk.accent, Color32::from_rgb(225, 130, 140));
        assert!(!sk.quiet_layers && !sk.compact_names);
        assert!(layer_treatment(&ctx, LayerMark::Current).is_none());
        configure_appearance(&ctx, true, true, "Studio", Some(0x12ff34), true, AppearancePrefs::default());
        let mark = layer_treatment(&ctx, LayerMark::Current).unwrap();
        assert_eq!(mark.ink, Color32::from_rgb(32, 32, 32), "actual light selection text stays dark");
        assert_eq!(mark.fill, Color32::WHITE);
        configure_appearance(&ctx, false, false, "Legacy", Some(0x12ff34), true, p);
        assert!(current(&ctx).is_none());
        assert!(!compact_layer_names(&ctx));
    }

    #[test]
    fn skin_isolated_per_context_and_legacy_exact_off() {
        let a = Context::default();
        let b = Context::default();
        configure(&a, true, false, "Studio", None, true);
        let s = current(&a).unwrap();
        assert_eq!(s.bar, Color32::from_rgb(32, 32, 32));
        assert_eq!(s.panel, Color32::from_rgb(41, 41, 41));
        assert!(current(&b).is_none());
        configure(&a, true, true, "Studio", Some(0xA05862), true);
        let s = current(&a).unwrap();
        assert_eq!(s.panel, Color32::from_rgb(232, 232, 232));
        assert_eq!(s.accent, Color32::from_rgb(160, 88, 98));
        configure(&a, false, false, "Legacy", None, false);
        assert!(current(&a).is_none());
    }
    #[test]
    fn native_top_bar_compact_and_wide_keep_tools_and_actual_color_swatch() {
        let swatch = Color32::from_rgb(231, 17, 109);
        for width in [640., 1360., 1600.] {
            let ctx = Context::default();
            configure(&ctx, true, false, "Studio", None, true);
            let mut look = crate::look::Look::default();
            let mut bar = None;
            let mut out = ctx.clone().run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, 830.))),
                    ..Default::default()
                },
                |ui| {
                    bar = Some(crate::chrome::top_bar(
                        ui,
                        &mut look,
                        procraft_core::ToolKind::Paint,
                        swatch,
                        0.6,
                        &crate::chrome::Lit::default(),
                    ));
                },
            );
            out.textures_delta.clear();
            let bar = bar.unwrap();
            let [a, b] = last_access(&ctx).expect("compact or wide actual header access");
            assert_eq!(bar.rects.len(), 10);
            for (_, r) in bar.rects {
                assert!(!r.intersects(a) && !r.intersects(b), "new header overlaps existing tool");
            }
            fn swatch_draw(s: &egui::Shape, col: Color32) -> bool {
                match s {
                    egui::Shape::Circle(c) => c.fill == col,
                    egui::Shape::Vec(v) => v.iter().any(|s| swatch_draw(s, col)),
                    _ => false,
                }
            }
            assert!(out.shapes.iter().any(|s| swatch_draw(&s.shape, swatch)), "actual color swatch unchanged");
        }
    }

    #[test]
    fn actual_header_access_geometry_respects_existing_buttons() {
        for w in [99.0, 100.0, 126.0, 158.0, 350.0] {
            let gap = Rect::from_min_size(Pos2::new(200.0, 3.0), vec2(w, 38.0));
            if let Some(s) = access_slots(gap) {
                assert!(gap.contains_rect(s.commands) && gap.contains_rect(s.workspace));
                assert!(!s.commands.intersects(s.workspace));
                assert_eq!(s.commands.height(), 36.0);
            } else {
                assert!(w < 100.0);
            }
        }
    }
}
