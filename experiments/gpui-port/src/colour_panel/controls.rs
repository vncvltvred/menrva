//! GPUI 0.3.0 inspector. Painting never acquires a canvas or storage lock.
use crate::{
    brush_panel::BrushIntent,
    colour_panel::{ColourIntent, ColourView},
    dispatch::SessionToken,
};
use gpui::{ClipboardItem, Div, Role, ScrollHandle, Stateful, Window, div, prelude::*, px, rgb};
use std::sync::mpsc::{SyncSender, TrySendError};

#[path = "../brush_panel/controls.rs"]
mod brush;
#[path = "colour_controls.rs"]
mod colour;
pub use brush::BrushReadout;

const PANEL: u32 = 0x222124;
const WELL: u32 = 0x111113;
const EDGE: u32 = 0x494549;
const INK: u32 = 0xece7e2;

const TEAL: u32 = 0x50b8aa;
const CRIMSON: u32 = 0x73313a;

/// The standalone inspector owns its own keyboard handlers. A mounted
/// widget instead receives only a builder for the shell's scoped controls.
pub(crate) enum Buttons<'a, 'cx, T> {
    Local(&'a Context<'cx, T>),
    #[cfg(feature = "native-viewport")]
    Shared(&'a study_view::focus::Builder<'a>),
}

pub enum Pane {
    Colour(Box<ColourView>),
    Brush(Box<BrushReadout>),
    Unavailable(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Intent {
    Colour(ColourIntent),
    Brush(BrushIntent),
}

#[derive(Debug)]
pub struct Request {
    token: SessionToken,
    revision: u64,
    intent: Intent,
}
impl Request {
    /// Consume on the input owner with this inspector's current generation.
    pub fn admit(self, token: SessionToken, revision: u64) -> Option<Intent> {
        (self.token == token && self.revision == revision).then_some(self.intent)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Group {
    Channels,
    Atlas,
    Appearance,
    Library,
    Dynamics,
    Shape,
    Grain,
    Oil,
    Wet,
}
impl Group {
    fn title(self) -> &'static str {
        match self {
            Self::Channels => "RGB channels",
            Self::Atlas => "Munsell atlas",
            Self::Appearance => "CAM16 appearance",
            Self::Library => "Brush library",
            Self::Dynamics => "Finger pressure",
            Self::Shape => "Shape",
            Self::Grain => "Grain",
            Self::Oil => "Live oil",
            Self::Wet => "Wet material",
        }
    }
}

#[derive(Clone)]
enum Action {
    Send(Intent),
    Toggle(Group),
    PasteNotation,
    Copy(String),
    LibraryPage(usize),
    Textures(usize),
}

impl From<ColourIntent> for Action {
    fn from(v: ColourIntent) -> Self {
        Self::Send(Intent::Colour(v))
    }
}
impl From<BrushIntent> for Action {
    fn from(v: BrushIntent) -> Self {
        Self::Send(Intent::Brush(v))
    }
}

#[cfg(feature = "native-viewport")]
#[path = "../paint_study_view.rs"]
pub mod study_view;

pub struct Inspector {
    #[cfg(feature = "native-viewport")]
    preview_only: bool,
    colors: crate::panel_chrome::PanelTokens,
    pane: Pane,
    token: SessionToken,
    revision: u64,
    submit: SyncSender<Request>,
    pending: bool,
    status: Option<String>,
    group: Option<Group>,
    // None follows the verified tool preset. Some(0) is an explicit visit to the first set.
    library_page: Option<usize>,
    texture_page: usize,
    scroll: ScrollHandle,
}

impl Inspector {
    /// One entity and bounded queue per inspector and session. Drop on detach.
    pub fn new(token: SessionToken, revision: u64, pane: Pane, submit: SyncSender<Request>) -> Self {
        Self {
            #[cfg(feature = "native-viewport")]
            preview_only: false,
            colors: crate::panel_chrome::PanelTokens::DARK,
            pane,
            token,
            revision,
            submit,
            pending: false,
            status: None,
            group: None,
            library_page: None,
            texture_page: 0,
            scroll: ScrollHandle::new(),
        }
    }

    /// The host returns the authoritative snapshot even on refusal. A stale
    /// callback cannot clear a newer pending operation or restore a closed owner.
    pub fn publish(
        &mut self,
        token: SessionToken,
        revision: u64,
        pane: Pane,
        status: Option<String>,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.token != token || revision <= self.revision {
            return false;
        }
        if std::mem::discriminant(&self.pane) != std::mem::discriminant(&pane) {
            self.group = None;
            self.library_page = None;
            self.texture_page = 0;
        }
        self.pane = pane;
        self.revision = revision;
        self.status = status;
        self.pending = false;
        cx.notify();
        true
    }

    fn send(&mut self, intent: Intent) {
        if self.pending {
            return;
        }
        let request = Request { token: self.token, revision: self.revision, intent };
        self.status = match self.submit.try_send(request) {
            Ok(()) => {
                self.pending = true;
                Some("Waiting for the canvas…".into())
            }
            Err(TrySendError::Full(_)) => Some("Canvas busy. Try again.".into()),
            Err(TrySendError::Disconnected(_)) => Some("Canvas disconnected. Reopen the inspector.".into()),
        };
    }

    fn act(&mut self, action: &Action, cx: &mut Context<Self>) {
        match action {
            Action::Toggle(group) => {
                self.group = if self.group == Some(*group) { None } else { Some(*group) };
                self.texture_page = 0;
            }
            Action::Copy(text) => cx.write_to_clipboard(ClipboardItem::new_string(text.clone())),
            Action::PasteNotation => match cx.read_from_clipboard().and_then(|item| item.text()) {
                Some(text) if text.len() <= menrva_core::munsell::NOTATION_MAX_BYTES => {
                    self.send(Intent::Colour(ColourIntent::Notation(text)))
                }
                _ => self.status = Some("Paste one short Munsell notation.".into()),
            },
            Action::LibraryPage(page) => self.library_page = Some(*page),
            Action::Textures(page) => self.texture_page = *page,
            Action::Send(intent) => self.send(intent.clone()),
        }
        cx.notify();
    }

    fn commit_button(
        &self,
        id: &str,
        label: &str,
        action: impl Into<Action>,
        cx: &Buttons<'_, '_, Self>,
    ) -> Stateful<Div> {
        let button = self.button(id, label, action, cx);
        #[cfg(feature = "native-viewport")]
        if self.preview_only {
            return button;
        }
        button.bg(rgb(CRIMSON))
    }

    fn note(&self, text: impl Into<String>) -> Div {
        let text: String = text.into();
        div().text_xs().text_color(rgb(self.colors.secondary)).flex_shrink_0().child(text)
    }

    fn button(
        &self,
        id: impl Into<String>,
        label: impl Into<String>,
        action: impl Into<Action>,
        cx: &Buttons<'_, '_, Self>,
    ) -> Stateful<Div> {
        let label = label.into();
        self.named_button(id, label.clone(), label, action, cx)
    }

    fn named_button(
        &self,
        id: impl Into<String>,
        label: impl Into<String>,
        name: impl Into<String>,
        action: impl Into<Action>,
        cx: &Buttons<'_, '_, Self>,
    ) -> Stateful<Div> {
        let label = label.into();
        let name = name.into();
        let action = action.into();
        let revision = self.revision;
        let id: String = id.into();
        #[cfg(feature = "native-viewport")]
        if self.preview_only && study_view::inactive(&action) {
            // Informational only. No activation or native focus registration.
            return div()
                .id(id)
                .role(Role::Label)
                .aria_label(name)
                .aria_description("Unavailable in this read-only study.")
                .flex_shrink_0()
                .text_sm()
                .px_2()
                .py_1()
                .rounded_sm()
                .bg(rgb(self.colors.surface))
                .text_color(rgb(self.colors.text))
                .child(label);
        }
        let base = div()
            .flex_shrink_0()
            .px_2()
            .py_1()
            .text_sm()
            .text_color(rgb(INK))
            .bg(rgb(PANEL))
            .border_1()
            .border_color(rgb(EDGE))
            .rounded_sm()
            .cursor_pointer()
            .hover(|s| s.bg(rgb(EDGE)));
        match cx {
            #[cfg(feature = "native-viewport")]
            Buttons::Shared(build) => build(base, id, name, study_view::focus::Choice::inspect(action)),
            Buttons::Local(cx) => base
                .id(id)
                .tab_index(0)
                .role(Role::Button)
                .aria_label(name)
                .focus_visible(|s| s.border_color(rgb(TEAL)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if this.revision == revision {
                        this.act(&action, cx);
                    }
                })),
        }
        .child(label)
    }

    fn fold(&self, group: Group, cx: &Buttons<'_, '_, Self>) -> Stateful<Div> {
        let open = self.group == Some(group);
        let title = group.title();
        self.named_button(title, format!("{}  {title}", if open { "−" } else { "+" }), title, Action::Toggle(group), cx)
            .aria_expanded(open)
            .w_full()
    }
}

fn stack() -> Div {
    div().flex().flex_col().min_w_0().gap_1().flex_shrink_0()
}
fn row() -> Div {
    div().flex().flex_wrap().items_center().gap_1().flex_shrink_0()
}
fn chip(code: u32) -> Div {
    div().w(px(24.)).h(px(24.)).flex_shrink_0().bg(rgb(code)).border_1().border_color(rgb(EDGE))
}

impl Render for Inspector {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let root = div().id("paint-inspector").key_context("PaintInspector").tab_group().on_key_down(cx.listener(
            |this, event: &gpui::KeyDownEvent, window, cx| {
                let key = &event.keystroke;
                let m = &key.modifiers;
                if key.key == "tab" && !(m.control || m.alt || m.platform || m.function) {
                    window.prevent_default();
                    cx.stop_propagation();
                    if m.shift { window.focus_prev(cx) } else { window.focus_next(cx) }
                } else if matches!(key.key.as_str(), "pageup" | "pagedown") && !m.modified() {
                    cx.stop_propagation();
                    window.prevent_default();
                    let mut position = this.scroll.offset();
                    let page = this.scroll.bounds().size.height * 0.8;
                    position.y += if key.key == "pageup" { page } else { -page };
                    this.scroll.set_offset(position);
                    cx.notify();
                } else if matches!(key.key.as_str(), "enter" | "space") && !m.modified() {
                    cx.stop_propagation();
                }
            },
        ));
        self.content(root, &Buttons::Local(cx))
    }
}
impl Inspector {
    pub(crate) fn content(&self, root: Stateful<Div>, cx: &Buttons<'_, '_, Self>) -> Stateful<Div> {
        let (body, footer) = match &self.pane {
            Pane::Colour(v) => self.colour(v, cx),
            Pane::Brush(b) => self.brush(b, cx),
            Pane::Unavailable(reason) => (stack().child(self.note(reason.clone())), stack()),
        };
        root.flex()
            .flex_col()
            .min_h_0()
            .min_w_0()
            .h_full()
            .gap_2()
            .text_color(rgb(self.colors.text))
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .child(
                div().id("paint-scroll").flex_1().min_h_0().overflow_y_scroll().track_scroll(&self.scroll).child(body),
            )
            .children(self.status.as_ref().map(|message| self.note(message.clone()).text_color(rgb(self.colors.text))))
            .child(footer)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::canvas_adapter::CanvasInputOwner;
    use crate::dispatch::Reject;
    use menrva_core::CanvasSession;
    use std::sync::mpsc::sync_channel;

    #[test]
    fn owner_and_publication_are_both_required() -> Result<(), Reject> {
        let (_a, first) = CanvasInputOwner::new(CanvasSession::new(8, 8), 8, 16)?;
        let (_b, other) = CanvasInputOwner::new(CanvasSession::new(8, 8), 8, 16)?;
        let make = || Request { token: first, revision: 4, intent: Intent::Colour(ColourIntent::Discard) };
        assert!(make().admit(first, 3).is_none());
        assert!(make().admit(other, 4).is_none());
        assert_eq!(make().admit(first, 4), Some(Intent::Colour(ColourIntent::Discard)));
        Ok(())
    }

    #[test]
    fn pending_request_never_counts_as_applied() -> Result<(), Reject> {
        let session = CanvasSession::new(8, 8);
        let (_owner, token) = CanvasInputOwner::new(session.clone(), 8, 16)?;
        let original = session.color();
        let (tx, rx) = sync_channel(1);
        let mut inspector = Inspector::new(token, 8, Pane::Unavailable("No study".into()), tx);
        inspector.send(Intent::Colour(ColourIntent::Discard));
        assert!(inspector.pending);
        inspector.send(Intent::Colour(ColourIntent::Apply));
        assert_eq!(rx.try_recv().ok().and_then(|r| r.admit(token, 8)), Some(Intent::Colour(ColourIntent::Discard)));
        assert!(rx.try_recv().is_err());
        assert_eq!(session.color(), original);
        Ok(())
    }
}
