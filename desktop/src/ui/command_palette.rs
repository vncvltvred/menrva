//! Native, bounded command search. Real application actions only; the current
//! canvas owner is checked at opening and again before dispatch.
use super::*;
use egui::{Id, Order, Sense};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Target {
    Act(Act),
    Key(KeyShortcut),
    File(Action),
    Brushes,
    Munsell,
    Palette,
}
#[derive(Clone, Debug)]
struct Command {
    group: String,
    name: String,
    shortcut: &'static str,
    target: Target,
}
impl Command {
    fn new(group: &str, name: &str, shortcut: &'static str, target: Target) -> Self {
        Self { group: group.into(), name: name.into(), shortcut, target }
    }
}
#[derive(Default)]
pub(super) struct State {
    query: String,
    selected: usize,
    focused: bool,
    reveal: bool,
}
fn rank(c: &Command, query: &str) -> Option<u8> {
    let name = c.name.to_lowercase();
    let group = c.group.to_lowercase();
    let words = query.to_lowercase();
    let aliases =
        if c.target == Target::Act(Act::Workspaces) { " switch layout workspace picker change layout " } else { "" };
    let hay = format!("{name} {group} {} {aliases}", c.shortcut.to_lowercase());
    if !words.split_whitespace().all(|w| hay.contains(w)) {
        return None;
    }
    if words.is_empty() {
        return Some(0);
    }
    Some(if name == words {
        0
    } else if name.starts_with(&words) {
        1
    } else if name.contains(&words) {
        2
    } else {
        3
    })
}
fn results<'a>(list: &'a [Command], query: &str) -> Vec<&'a Command> {
    let q = query.trim();
    let mut out: Vec<_> = list.iter().enumerate().filter_map(|(i, c)| Some((rank(c, q)?, i, c))).collect();
    out.sort_by_key(|&(r, i, _)| (r, i));
    out.into_iter().map(|(_, _, c)| c).collect()
}
impl State {
    fn show(&mut self, ctx: &egui::Context, list: &[Command]) -> Option<Option<Target>> {
        let screen = ctx.content_rect();
        let width = (screen.width() - 24.).clamp(160., 560.);
        let height = (screen.height() - 24.).clamp(160., 500.);
        let body = Rect::from_center_size(screen.center(), vec2(width, height));
        let id = Id::unique("native command palette");
        let mut response = None;
        // Modal shield: current canvas rect is separately disabled by Interface.
        egui::Area::new(id.with("shield")).fixed_pos(screen.min).order(Order::Foreground).show(ctx, |ui| {
            let (r, _) = ui.allocate_exact_size(screen.size(), Sense::click());
            ui.painter().rect_filled(r, 0, Color32::from_black_alpha(120));
        });
        egui::Area::new(id).fixed_pos(body.min).order(Order::Tooltip).show(ctx,|ui|{
            egui::Frame::window(ui.style()).show(ui,|ui|{
                ui.set_min_size(body.size()-vec2(24.,24.));
                ui.set_max_width(body.width()-24.);
                ui.horizontal(|ui|{
                    ui.heading(tr("Commands"));
                    if ui.button(tr("Close")).clicked(){response=Some(None);}
                });
                ui.small("Ctrl / ⌘ + Shift + P · ↑ ↓ Enter · Esc");
                let down=ctx.input_mut(|i|i.consume_key(Modifiers::NONE,Key::ArrowDown));
                let up=ctx.input_mut(|i|i.consume_key(Modifiers::NONE,Key::ArrowUp));
                let enter=ctx.input(|i|i.events.iter().any(|e|matches!(e,egui::Event::Key{key:Key::Enter,pressed:true,repeat:false,modifiers,..} if *modifiers==Modifiers::NONE)));
                let esc=super::escape(ctx);
                // The palette handles Enter. An empty result must leave the query editable.
                let edit = ui.add(
                    egui::TextEdit::singleline(&mut self.query)
                        .id(id.with("search"))
                        .hint_text(tr("Find a command"))
                        .char_limit(100)
                        .return_key(None)
                        .desired_width(f32::INFINITY),
                );
                if !self.focused {edit.request_focus();self.focused=true;}
                if edit.changed(){self.selected=0;self.reveal=true;}
                let rows=results(list,&self.query);
                self.selected=self.selected.min(rows.len().saturating_sub(1));
                // Key events are captured here, never forwarded to canvas shortcuts.
                if down {
                    self.selected=(self.selected+1).min(rows.len().saturating_sub(1));self.reveal=true;
                }
                if up{
                    self.selected=self.selected.saturating_sub(1);self.reveal=true;
                }
                // Enter on a focused button belongs to that button, including Close.
                if enter && response.is_none() && (edit.has_focus() || ctx.memory(|m| m.focused().is_none()))
                    && let Some(c) = rows.get(self.selected)
                {
                    response = Some(Some(c.target));
                }
                if esc{response=Some(None);}
                ui.small(format!("{} commands available · default shortcut labels",rows.len()));
                let scroll=(body.height()-125.).max(40.);
                egui::ScrollArea::vertical().id_salt(id.with("results")).max_height(scroll).auto_shrink([false,false]).show(ui,|ui|{
                    for (i,c) in rows.iter().enumerate(){
                        let selected=self.selected==i;
                        let caption=if c.shortcut.is_empty(){format!("{}  ·  {}",c.name,c.group)}
                            else{format!("{}  ·  {}    {}",c.name,c.group,c.shortcut)};
                        let r=ui.add_sized([ui.available_width(),30.],egui::Button::new(caption).selected(selected));
                        if selected&&self.reveal {r.scroll_to_me(Some(egui::Align::Center));}
                        if r.clicked(){response=Some(Some(c.target));}
                    }
                    if rows.is_empty(){ui.label(tr("No available commands match."));}
                });
                self.reveal=false;
            });
        });
        if response.is_some() {
            ctx.memory_mut(|m| m.surrender_focus(id.with("search")));
        }
        response
    }
}
impl Interface {
    pub(crate) fn request_command_palette(&mut self) {
        self.commands_requested = true;
    }
    pub(super) fn command_ready(&self, ctx: &egui::Context, session: &CanvasSession, input: &Input) -> bool {
        input.idle()
            && input.commands.is_empty()
            && !ctx.egui_wants_keyboard_input()
            && !self.typing
            && self.canvas_shown()
            && !self.workspace_requested
            && !self.keys_taken()
            && self.open_modes(session) == Modes::default()
            && !self.editing_layout
            && !self.licences
            && !self.shortcut_list.open
            && !self.copy_paste
            && self.layer_choice.is_none()
            && !self.quick_menu.command_palette_blocked()
            && !self.blocked_alert.is_open()
            && !self.pdf_alert.is_open()
            && !self.plugin_alert.is_open()
            && !self.model_warning_alert.is_open()
            && !self.safe_alert.is_open()
            && self.floating.layout.holding().is_none()
            && self.bars.holding().is_none()
            && self.held.is_none()
            && !self.pen_picking
            && !self.pen_held.iter().any(|&p| p)
            && !self.open.is_some_and(|p| self.modal(p))
            && !self.prefs.plugins.panel_asks_key()
    }
    pub(super) fn admit_command_palette(&mut self, ctx: &egui::Context, session: &CanvasSession, input: &Input) {
        if !std::mem::take(&mut self.commands_requested) {
            return;
        }
        if self.command_palette.is_none() && self.command_ready(ctx, session, input) {
            self.open = None;
            self.actions_panel.closed();
            self.command_palette = Some(State::default());
            ctx.request_repaint();
        }
    }
    fn command_list(&self, session: &CanvasSession) -> Vec<Command> {
        let mut list = vec![];
        let mut add = |g, n, k, t| list.push(Command::new(g, n, k, t));
        use KeyShortcut as K;
        for (name, k, t) in [
            ("Undo", "Ctrl/⌘ Z", K::Undo),
            ("Redo", "Ctrl/⌘ Shift Z", K::Redo),
            ("Fit canvas", "Ctrl/⌘ 0", K::FitView),
            ("Paint tool", "B", K::Paint),
            ("Erase tool", "E", K::Erase),
            ("Color panel", "C", K::Colours),
            ("Layers panel", "L", K::Layers),
            ("Selection", "S", K::Selection),
            ("Transform", "V", K::Transform),
            ("Hue saturation brightness", "U", K::HueSaturationBrightness),
            ("Color balance", "Ctrl/⌘ B", K::ColourBalance),
            ("Swap colors", "X", K::SwapColours),
            ("Actions panel", "K", K::Actions),
        ] {
            add("Tools and panels", name, k, Target::Key(t));
        }
        add("Color", "Munsell atlas and color solid", "", Target::Munsell);
        add("Color", "Palette library", "", Target::Palette);
        add("Brush", "Brush library", "", Target::Brushes);
        for (name, k, t) in [
            ("Save artwork", "Ctrl/⌘ S", Action::Save),
            ("Save artwork as", "Ctrl/⌘ Shift S", Action::SaveAs),
            ("New artwork", "Ctrl/⌘ N", Action::New),
            ("Open artwork", "Ctrl/⌘ O", Action::Open),
            ("Gallery", "", Action::Gallery),
        ] {
            add("Files", name, k, Target::File(t))
        }
        let mut showing = self.action_showing(session, false);
        // No index-based plugin controls, exports, or plugins' transient actions.
        showing.plugin_actions.clear();
        showing.plugin_controls.clear();
        showing.plugin_exports.clear();
        for (group, name, act) in crate::actions::command_rows(&showing, &self.prefs) {
            let shortcut = match act {
                Act::RotateView { clockwise: true } => "R",
                Act::RotateView { clockwise: false } => "Shift R",
                Act::ResetViewRotation => "Ctrl/⌘ Shift 0",
                _ => "",
            };
            list.push(Command::new(&group, &name, shortcut, Target::Act(act)));
        }
        list.push(Command::new("Scientific color", "Scientific Atelier", "", Target::Act(Act::ScientificAtelier)));
        for m in menrva_core::ViewStudy::ALL {
            if m == menrva_core::ViewStudy::Off || showing.study_available {
                list.push(Command::new("View study", m.label(), "", Target::Act(Act::Study(m))));
            }
        }
        list
    }
    pub(super) fn show_command_palette(
        &mut self,
        ctx: &egui::Context,
        session: &Arc<CanvasSession>,
        input: &mut Input,
    ) {
        // Always block the entire opening/closing frame, including held tools.
        self.canvas_rect = Rect::NOTHING;
        input.covered = true;
        input.hover_shown = false;
        self.popover_open = true;
        self.panel_lets_through = false;
        session.set_backdrops(Vec::new());
        let list = self.command_list(session);
        let result = self.command_palette.as_mut().and_then(|p| p.show(ctx, &list));
        if let Some(target) = result {
            self.command_palette = None;
            if let Some(t) = target.filter(|t| list.iter().any(|c| c.target == *t)) {
                match t {
                    Target::Act(Act::Page(page)) => {
                        if self.bars_hidden {
                            self.toggle_bars(session);
                        }
                        self.toggle(session, Popover::Actions);
                        self.actions_panel.command_page(page);
                    }
                    Target::Act(a) => self.run_action(ctx, session, Some(a)),
                    Target::File(a) => self.actions.push(a),
                    Target::Key(shortcut) => {
                        if self.bars_hidden
                            && matches!(shortcut, KeyShortcut::Actions | KeyShortcut::Colours | KeyShortcut::Layers)
                        {
                            self.toggle_bars(session);
                        }
                        let command = menrva_core::AppCommand::Key { shortcut };
                        if self.prefs.plugins.dispatch(command.clone()) {
                            self.key_shortcut(ctx, session, &session.info(), shortcut);
                            self.prefs.plugins.command_done(command);
                        }
                    }
                    Target::Brushes => {
                        if self.bars_hidden {
                            self.toggle_bars(session);
                        }
                        self.toggle(session, Popover::Brushes);
                    }
                    Target::Munsell | Target::Palette => {
                        if self.bars_hidden {
                            self.toggle_bars(session);
                        }
                        self.toggle(session, Popover::Colour);
                        self.colours.mode = if t == Target::Munsell {
                            crate::colours::Mode::Munsell
                        } else {
                            crate::colours::Mode::Palettes
                        };
                    }
                }
            }
            ctx.request_repaint();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn native_command_search_rank_exact_tokens_and_stable_ties() {
        let rows = vec![
            Command::new("Color", "Color balance", "", Target::Munsell),
            Command::new("Color", "Balance", "", Target::Palette),
            Command::new("Tools", "Color balance", "", Target::Brushes),
        ];
        let r = results(&rows, "balance");
        assert_eq!(
            r.iter().map(|c| c.target).collect::<Vec<_>>(),
            vec![Target::Palette, Target::Munsell, Target::Brushes]
        );
        assert_eq!(results(&rows, "tools color")[0].target, Target::Brushes);
        assert!(results(&rows, "imaginary").is_empty());
        let rows = vec![
            Command::new("Canvas", "Edit Layout", "", Target::Act(Act::EditLayout)),
            Command::new("Canvas", "Workspace layouts", "", Target::Act(Act::Workspaces)),
        ];
        assert_eq!(results(&rows, "workspace layouts").len(), 1);
        assert_eq!(results(&rows, "switch layout").first().unwrap().target, Target::Act(Act::Workspaces));
        assert_eq!(results(&rows, "edit layout").first().unwrap().target, Target::Act(Act::EditLayout));
    }

    fn palette_frame(ctx: &egui::Context, palette: &mut State, events: Vec<egui::Event>) -> Option<Option<Target>> {
        let list = [Command::new("Tools", "Undo", "", Target::Brushes)];
        let mut result = None;
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(800., 600.))),
            events,
            ..Default::default()
        };
        let mut output = ctx.run_ui(raw, |ui| result = palette.show(ui.ctx(), &list));
        output.textures_delta.clear();
        result
    }

    fn tap(key: Key, modifiers: Modifiers) -> Vec<egui::Event> {
        let mut events = vec![egui::Event::ModifiersChanged(modifiers)];
        for pressed in [true, false] {
            events.push(egui::Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers });
        }
        events
    }

    #[test]
    fn enter_on_close_does_not_run_the_selected_command() {
        let ctx = egui::Context::default();
        let mut palette = State::default();
        for _ in 0..3 {
            palette_frame(&ctx, &mut palette, vec![]);
        }
        let search = Id::unique("native command palette").with("search");
        assert_eq!(ctx.memory(|m| m.focused()), Some(search));
        palette_frame(&ctx, &mut palette, tap(Key::Tab, Modifiers::SHIFT));
        palette_frame(&ctx, &mut palette, vec![]);
        assert!(ctx.memory(|m| m.focused()).is_some_and(|id| id != search));
        assert_eq!(palette_frame(&ctx, &mut palette, tap(Key::Enter, Modifiers::NONE)), Some(None));
    }

    #[test]
    fn enter_without_results_keeps_search_editable() {
        let ctx = egui::Context::default();
        let mut palette = State::default();
        for _ in 0..3 {
            palette_frame(&ctx, &mut palette, vec![]);
        }
        palette_frame(&ctx, &mut palette, vec![egui::Event::Text("x".into())]);
        assert_eq!(palette.query, "x");
        assert_eq!(palette_frame(&ctx, &mut palette, tap(Key::Enter, Modifiers::NONE)), None);
        palette_frame(&ctx, &mut palette, tap(Key::Backspace, Modifiers::NONE));
        assert_eq!(palette.query, "");
        assert_eq!(palette_frame(&ctx, &mut palette, tap(Key::Enter, Modifiers::NONE)), Some(Some(Target::Brushes)));
    }

    #[test]
    fn escape_cancels_even_when_a_focused_result_receives_enter() {
        let ctx = egui::Context::default();
        let mut palette = State::default();
        for _ in 0..3 {
            palette_frame(&ctx, &mut palette, vec![]);
        }
        palette_frame(&ctx, &mut palette, tap(Key::Tab, Modifiers::NONE));
        palette_frame(&ctx, &mut palette, vec![]);
        let mut events = tap(Key::Enter, Modifiers::NONE);
        events.extend(tap(Key::Escape, Modifiers::NONE));
        assert_eq!(palette_frame(&ctx, &mut palette, events), Some(None));
    }
}
