//! Bounded complete notation edits for the exact atlas Find and Shadow
//! second-light owners. TextEdit's char_limit can truncate the very suffix
//! that makes a source notation invalid; never admit such a prefix.
use egui::{Event, Id, ImeEvent, Rect, Response, TextBuffer, TextEdit, Ui, text::CharIndex};
use menrva_core::{munsell::NOTATION_MAX_BYTES, tr};

use super::{PANEL_TITLE, Weight, argb};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Refusal {
    Length(usize),
    NonAscii,
    Control,
}
impl Refusal {
    pub(super) fn message(self) -> String {
        match self {
            Self::Length(bytes) => format!("{} ({bytes}/{NOTATION_MAX_BYTES})", tr("Notation too long; text kept")),
            Self::NonAscii => tr("Non-ASCII notation refused; text kept.").to_owned(),
            Self::Control => tr("Use one line of notation; text kept.").to_owned(),
        }
    }
}

fn refusal(s: &str) -> Option<Refusal> {
    if s.len() > NOTATION_MAX_BYTES {
        Some(Refusal::Length(s.len()))
    } else if !s.is_ascii() {
        Some(Refusal::NonAscii)
    } else if s.bytes().any(|v| v.is_ascii_control() && v != b'\t') {
        // In particular, native TextEdit can normalize line breaks in a
        // paste. Do not turn a multi-line offer into a different token.
        Some(Refusal::Control)
    } else {
        None
    }
}

struct Buffer {
    original: String,
    value: String,
    refusal: Option<Refusal>,
}
impl Buffer {
    fn reject(&mut self, reason: Refusal) {
        if self.refusal.is_none() {
            self.refusal = Some(reason);
        }
        self.value.clone_from(&self.original);
    }
}
impl TextBuffer for Buffer {
    fn is_mutable(&self) -> bool {
        true
    }
    fn as_str(&self) -> &str {
        &self.value
    }
    fn insert_text(&mut self, text: &str, at: CharIndex) -> usize {
        if self.refusal.is_some() {
            return 0;
        }
        let bytes = self.value.len().saturating_add(text.len());
        if bytes > NOTATION_MAX_BYTES {
            self.reject(Refusal::Length(bytes));
            return 0;
        }
        if let Some(reason) = refusal(text) {
            self.reject(reason);
            return 0;
        }
        TextBuffer::insert_text(&mut self.value, text, at)
    }
    fn delete_char_range(&mut self, range: std::ops::Range<CharIndex>) {
        if self.refusal.is_none() {
            TextBuffer::delete_char_range(&mut self.value, range);
        }
    }
    fn type_id(&self) -> std::any::TypeId {
        std::any::TypeId::of::<Self>()
    }
}

// Follow the qualified measurement numeric-edit transaction: consult
// actual original offers before TextEdit's single-line normalization,
// including IME and accessibility inputs addressed to this widget.
fn offered(event: &Event, id: Id, focused: bool, middle: bool) -> Option<&str> {
    match event {
        Event::Paste(s) if focused => Some(s),
        Event::Text(s) if focused && s != "\n" && s != "\r" => Some(s),
        Event::Ime(ImeEvent::Commit(s) | ImeEvent::Preedit { text: s, .. }) if focused && s != "\n" && s != "\r" => {
            Some(s)
        }
        Event::MiddleClickPaste { text, .. } if middle => Some(text),
        Event::AccessKitActionRequest(request)
            if request.target_node == id.accesskit_id()
                && request.target_tree == egui::accesskit::TreeId::ROOT
                && matches!(
                    request.action,
                    egui::accesskit::Action::SetValue | egui::accesskit::Action::ReplaceSelectedText
                ) =>
        {
            match &request.data {
                Some(egui::accesskit::ActionData::Value(text)) => Some(text),
                _ => None,
            }
        }
        _ => None,
    }
}

#[derive(Clone, Copy)]
pub(super) enum Layout {
    Find(Rect),
    Shadow,
}

/// Preserve the pre-edit draft, selection and undo state on refusal. The
/// owner must keep its Find/Calculate admission gated by the returned
/// sticky refusal until a successful complete edit, or explicit staging.
pub(super) fn edit(ui: &mut Ui, layout: Layout, id: Id, value: &mut String, refused: &mut Option<Refusal>) -> Response {
    let focused = ui.memory(|m| m.has_focus(id));
    let middle = ui.ctx().read_response(id).is_some_and(|r| r.contains_pointer());
    let (raw_refusal, editing) = ui.input(|i| {
        let reason = i.events.iter().filter_map(|e| offered(e, id, focused, middle)).find_map(refusal);
        let editing = focused && !i.events.is_empty()
            || i.events.iter().any(|e| {
                matches!(
                    e,
                    Event::Text(_)
                        | Event::Paste(_)
                        | Event::Ime(_)
                        | Event::MiddleClickPaste { .. }
                        | Event::AccessKitActionRequest(_)
                )
            });
        (reason, editing)
    });
    let previous_state = TextEdit::load_state(ui.ctx(), id).unwrap_or_default();
    let undo = editing.then(|| previous_state.undoer());
    let mut buffer = Buffer { original: value.clone(), value: value.clone(), refusal: raw_refusal };
    let editor = TextEdit::singleline(&mut buffer).id(id);
    let response = match layout {
        Layout::Find(rect) => ui.put(
            rect,
            editor
                .font(Weight::Regular.font(12.))
                .text_color(argb(PANEL_TITLE))
                .hint_text(tr("Munsell notation"))
                .desired_width(rect.width() - 8.),
        ),
        Layout::Shadow => ui.add(editor.hint_text("5R 6/8")), // i18n: literal — source notation example.
    };

    let newly_focused_edit = !focused && response.has_focus() && response.changed();
    let actual_middle = response.contains_pointer();
    if newly_focused_edit || actual_middle {
        let reason = ui.input(|i| {
            i.events.iter().filter_map(|e| offered(e, id, newly_focused_edit, actual_middle)).find_map(refusal)
        });
        if let Some(reason) = reason {
            buffer.reject(reason);
        }
    }
    if let Some(reason) = buffer.refusal {
        *refused = Some(reason);
        let mut previous_state = previous_state;
        if let Some(undo) = undo {
            previous_state.set_undoer(undo);
        }
        TextEdit::store_state(ui.ctx(), id, previous_state);
        ui.ctx().request_repaint();
    } else {
        if response.changed() {
            *refused = None;
        }
        *value = buffer.value;
    }
    response
}
