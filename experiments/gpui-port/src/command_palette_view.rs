//! Read-only presentation of the actual command palette model.
//! Native controls emit generation-bound owner requests, not actions.

use crate::{
    command_palette_model::{self as palette, CommandId, Disabled, Host, OpenTicket, Palette, Reject, RowTicket},
    focus_accessibility::{Control, FocusId, Origin, OwnerEpoch, Role as FocusRole, Scope},
};
use std::{collections::BTreeSet, num::NonZeroU64};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Full,
    CloseOnly,
    /// No minimum-sized control fits; the modal owner must close/cancel.
    TooSmall,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Geometry {
    width: u32,
    height: u32,
    compact: bool,
    mode: Mode,
}

impl Geometry {
    pub const TARGET: u32 = 44;

    pub fn width(self) -> u32 {
        self.width
    }
    pub fn height(self) -> u32 {
        self.height
    }
    pub fn compact(self) -> bool {
        self.compact
    }
    pub fn mode(self) -> Mode {
        self.mode
    }

    /// Logical pixels in the owner's actual available modal body. Never
    /// enlarge a hit target past that body to make an impossible viewport fit.
    pub fn for_body(width: u32, height: u32) -> Self {
        let inset_x = width.saturating_sub(240).min(24);
        let inset_y = height.saturating_sub(260).min(24);
        let width = width.saturating_sub(inset_x).min(640);
        let height = height.saturating_sub(inset_y).min(560);
        let mode = if width < Self::TARGET || height < Self::TARGET {
            Mode::TooSmall
        } else if width < 240 || height < 260 {
            Mode::CloseOnly
        } else {
            Mode::Full
        };
        Self { width, height, compact: width < 420, mode }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchEditor {
    /// The shell supplies a real native text editing element and focus handle.
    Ready,
    /// A visible message, never an inert rectangle posing as a text input.
    Unavailable(&'static str),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp<Owner> {
    owner: Owner,
    open: OpenTicket,
    modal: OwnerEpoch,
    frame: NonZeroU64,
}

impl<Owner: Copy> Stamp<Owner> {
    pub fn owner(self) -> Owner {
        self.owner
    }
    pub fn open(self) -> OpenTicket {
        self.open
    }
    pub fn modal(self) -> OwnerEpoch {
        self.modal
    }
    pub fn frame(self) -> NonZeroU64 {
        self.frame
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    ticket: RowTicket,
    pub label: &'static str,
    pub category: &'static str,
    pub description: &'static str,
    /// Classic desktop catalog metadata, not a qualified native binding.
    pub shortcut: &'static str,
    pub selected: bool,
    pub available: Result<(), Disabled>,
}

impl Row {
    pub fn id(&self) -> CommandId {
        self.ticket.id()
    }
    pub fn ticket(&self) -> RowTicket {
        self.ticket
    }

    // GPUI routes delayed accessibility actions and retains pointer state
    // by internal element path. A new query must retire the old listener's
    // node even when the semantic command and its focus handle survive.
    fn native_element_id(&self, author_id: &str) -> String {
        format!("{author_id}-query-{}", self.ticket.query_revision())
    }

    pub fn accessible_description(&self) -> String {
        let mut text = format!("{} · {}", self.category, self.description);
        // The native host has no admitted command-shortcut route. A catalog
        // default is not an accelerator and must not be announced as one.
        if let Err(reason) = self.available {
            text.push_str(&format!(" Unavailable: {}.", reason.label()));
        }
        text
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Activate(RowTicket),
    Close,
    RequestFocus(FocusId),
    /// COMMITTED text only, not keyboard/IME composition events.
    EditQuery(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request<Owner> {
    stamp: Stamp<Owner>,
    action: Action,
    origin: Origin,
}

impl<Owner: Copy> Request<Owner> {
    pub fn stamp(&self) -> Stamp<Owner> {
        self.stamp
    }
    pub fn action(&self) -> &Action {
        &self.action
    }
    pub fn origin(&self) -> Origin {
        self.origin
    }
    pub fn control_id(&self) -> FocusId {
        let owner = self.stamp.modal;
        match self.action {
            Action::Activate(ticket) => FocusId { owner, control: row_control(ticket.id()) },
            Action::Close => FocusId { owner, control: CLOSE },
            Action::RequestFocus(id) => id,
            Action::EditQuery(_) => FocusId { owner, control: SEARCH },
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Model(Reject),
    MissingCommand,
    MissingUnavailableReason,
    IdentityCollision,
    Stale,
    Disabled(Disabled),
    Hidden,
    NoAction,
}

impl From<Reject> for Error {
    fn from(error: Reject) -> Self {
        Self::Model(error)
    }
}

/// These numbers occupy a namespace separate from the hash-derived row IDs.
const CLOSE: u64 = 1;
const SEARCH: u64 = 2;

/// Stable semantic control identity (FNV-1a over fixed catalog IDs). The
/// complete catalog is collision-checked on capture; never hash row indices,
/// labels or untrusted runtime plugin names into this namespace.
fn row_control(id: CommandId) -> u64 {
    let mut hash = 0xcbf29ce484222325_u64;
    for byte in id.as_str().bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash | (1_u64 << 63)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Presentation<Owner> {
    stamp: Stamp<Owner>,
    geometry: Geometry,
    editor: SearchEditor,
    query: String,
    rows: Vec<Row>,
}

impl<Owner: Copy + Eq> Presentation<Owner> {
    /// Only the serialized owner can supply a live palette ticket, qualified
    /// display context and monotonically changing frame/modal identity.
    pub fn capture(
        palette: &Palette<Owner>,
        host: &impl Host<Owner>,
        stamp: Stamp<Owner>,
        geometry: Geometry,
        editor: SearchEditor,
    ) -> Result<Self, Error> {
        if matches!(editor,SearchEditor::Unavailable(reason) if reason.trim().is_empty()) {
            return Err(Error::MissingUnavailableReason);
        }
        let mut controls = BTreeSet::from([CLOSE, SEARCH]);
        for row in palette::CATALOG {
            if !controls.insert(row_control(row.id)) {
                return Err(Error::IdentityCollision);
            }
        }
        let selected = palette.selected();
        let rows = palette
            .rows(stamp.owner, stamp.open)?
            .into_iter()
            .map(|ticket| {
                let command = palette::command(ticket.id()).ok_or(Error::MissingCommand)?;
                Ok(Row {
                    ticket,
                    label: command.label,
                    category: command.category,
                    description: command.description,
                    shortcut: command.shortcut,
                    selected: selected == Some(ticket.id()),
                    available: palette::availability(host, stamp.owner, command),
                })
            })
            .collect::<Result<Vec<_>, Error>>()?;
        Ok(Self { stamp, geometry, editor, query: palette.query().to_owned(), rows })
    }

    pub fn stamp(&self) -> Stamp<Owner> {
        self.stamp
    }
    pub fn geometry(&self) -> Geometry {
        self.geometry
    }
    pub fn editor(&self) -> SearchEditor {
        self.editor
    }
    pub fn query(&self) -> &str {
        &self.query
    }
    pub fn rows(&self) -> &[Row] {
        &self.rows
    }
    pub fn available_count(&self) -> usize {
        self.rows.iter().filter(|r| r.available.is_ok()).count()
    }

    pub fn result_status(&self) -> String {
        let count = self.rows.len();
        let available = self.available_count();
        if count == 0 {
            "No commands match your search.".to_owned()
        } else {
            format!("{count} {} · {available} available", if count == 1 { "command" } else { "commands" })
        }
    }

    pub fn close_id(&self) -> FocusId {
        FocusId { owner: self.stamp.modal, control: CLOSE }
    }
    pub fn search_id(&self) -> FocusId {
        FocusId { owner: self.stamp.modal, control: SEARCH }
    }
    pub fn row_id(&self, row: &Row) -> FocusId {
        FocusId { owner: self.stamp.modal, control: row_control(row.id()) }
    }

    /// Register with the single window focus owner, not a second tab router.
    /// Disabled options remain readable but receive no focus/action handle.
    pub fn controls(&self) -> Vec<Control> {
        let scope = Scope::Modal(self.stamp.modal);
        let mut controls = Vec::new();
        if self.geometry.mode == Mode::TooSmall {
            return controls;
        }
        let full = self.geometry.mode == Mode::Full;
        if full && self.editor == SearchEditor::Ready {
            controls.push(Control {
                id: self.search_id(),
                scope,
                role: FocusRole::TextField,
                label_key: "palette.search",
                label: "Find a command".into(),
                tab_order: 0,
                visible: true,
                enabled: true,
            });
        }
        controls.push(Control {
            id: self.close_id(),
            scope,
            role: FocusRole::Button,
            label_key: "palette.close",
            label: "Close command palette".into(),
            tab_order: 1,
            visible: true,
            enabled: true,
        });
        if full {
            for (index, row) in self.rows.iter().enumerate() {
                controls.push(Control {
                    id: self.row_id(row),
                    scope,
                    role: FocusRole::Button,
                    label_key: row.id().as_str(),
                    label: row.label.into(),
                    tab_order: 2 + u32::try_from(index).unwrap_or(u32::MAX - 2),
                    visible: true,
                    enabled: row.available.is_ok(),
                });
            }
        }
        controls
    }

    fn request(&self, action: Action, origin: Origin) -> Request<Owner> {
        Request { stamp: self.stamp, action, origin }
    }

    /// Pointer, assistive and already-admitted keyboard activations share
    /// this one explicit row/close mapping. Never accept a raw key here.
    pub fn activate_control(&self, id: FocusId, origin: Origin) -> Result<Request<Owner>, Error> {
        if id.owner != self.stamp.modal {
            return Err(Error::Stale);
        }
        if origin == Origin::Programmatic {
            return Err(Error::NoAction);
        }
        if self.geometry.mode == Mode::TooSmall {
            return Err(Error::Hidden);
        }
        if id == self.close_id() {
            return Ok(self.request(Action::Close, origin));
        }
        if self.geometry.mode != Mode::Full {
            return Err(Error::Hidden);
        }
        if id == self.search_id() {
            return Err(Error::NoAction);
        }
        let row = self.rows.iter().find(|row| self.row_id(row) == id).ok_or(Error::Stale)?;
        row.available.map_err(Error::Disabled)?;
        Ok(self.request(Action::Activate(row.ticket), origin))
    }

    pub fn request_focus(&self, id: FocusId, origin: Origin) -> Result<Request<Owner>, Error> {
        if id.owner != self.stamp.modal {
            return Err(Error::Stale);
        }
        if !self.controls().iter().any(|c| c.id == id && c.visible && c.enabled) {
            return Err(Error::Hidden);
        }
        Ok(self.request(Action::RequestFocus(id), origin))
    }

    pub fn edit_query(&self, committed: &str) -> Result<Request<Owner>, Error> {
        if self.geometry.mode != Mode::Full || self.editor != SearchEditor::Ready {
            return Err(Error::Hidden);
        }
        // The actual composition/selection owner sends committed text; the
        // palette model applies its existing bound and returns the new query.
        let committed = committed.chars().take(100).collect();
        Ok(self.request(Action::EditQuery(committed), Origin::Programmatic))
    }

    /// Revalidate an old native callback against the CURRENT presentation
    /// before handing it to the palette model/focus owner, which must still
    /// verify live owner, readiness, and availability at dispatch.
    pub fn validate(&self, request: &Request<Owner>) -> Result<(), Error> {
        if self.stamp != request.stamp {
            return Err(Error::Stale);
        }
        match &request.action {
            Action::Activate(ticket) => {
                let row = self.rows.iter().find(|r| r.ticket == *ticket).ok_or(Error::Stale)?;
                self.activate_control(self.row_id(row), request.origin).map(|_| ())
            }
            Action::Close => self.activate_control(self.close_id(), request.origin).map(|_| ()),
            Action::RequestFocus(id) => self.request_focus(*id, request.origin).map(|_| ()),
            Action::EditQuery(_) => {
                if self.geometry.mode == Mode::Full && self.editor == SearchEditor::Ready {
                    Ok(())
                } else {
                    Err(Error::Hidden)
                }
            }
        }
    }

    fn selected_position(&self) -> Option<(CommandId, usize)> {
        if self.geometry.mode != Mode::Full {
            return None;
        }
        let (index, row) = self.rows.iter().enumerate().find(|(_, r)| r.selected)?;
        Some((row.id(), index))
    }
}

/// Per-palette scroll custody. Repaint or an unrelated availability change
/// must not yank the scroll position after the user deliberately scrolls.
pub struct Reveal<Owner> {
    previous: Option<(Owner, OpenTicket, OwnerEpoch, CommandId, usize)>,
}

impl<Owner: Copy + Eq> Default for Reveal<Owner> {
    fn default() -> Self {
        Self { previous: None }
    }
}

impl<Owner: Copy + Eq> Reveal<Owner> {
    pub fn update(&mut self, view: &Presentation<Owner>) -> Option<usize> {
        self.update_with_focus(view, None)
    }

    /// Tab/assistive focus on a real row must be revealed too. It does
    /// not change the search's selected command.
    pub fn update_with_focus(&mut self, view: &Presentation<Owner>, keyboard_focus: Option<FocusId>) -> Option<usize> {
        let focused = if view.geometry.mode == Mode::Full {
            keyboard_focus.and_then(|id| {
                view.rows
                    .iter()
                    .enumerate()
                    .find(|(_, row)| row.available.is_ok() && view.row_id(row) == id)
                    .map(|(i, row)| (row.id(), i))
            })
        } else {
            None
        };
        let next = focused
            .or_else(|| view.selected_position())
            .map(|(id, index)| (view.stamp.owner, view.stamp.open, view.stamp.modal, id, index));
        let changed = next != self.previous;
        self.previous = next;
        if changed { next.map(|key| key.4) } else { None }
    }
}

/// Stable native element / accessibility IDs, scoped to one modal owner.
pub fn element_id(id: FocusId) -> String {
    format!("palette-{}-{}", id.owner.0.get(), id.control)
}

pub fn stamp<Owner: Copy>(owner: Owner, open: OpenTicket, modal: OwnerEpoch, frame: NonZeroU64) -> Stamp<Owner> {
    Stamp { owner, open, modal, frame }
}

/// Native GPUI presentation. The host supplies the actual text editor,
/// native focus handles, scroll handle and one serialized dispatch callback.
pub mod native {
    use super::*;
    use gpui::{
        AccessibleAction, AnyElement, ClickEvent, Context, Div, FocusHandle, FontWeight, Role, ScrollHandle, Stateful,
        Window, div, prelude::*, px, rgb, rgba,
    };
    use std::rc::Rc;

    #[derive(Clone, Copy, Debug)]
    pub struct Colours {
        pub surface: u32,
        pub recessed: u32,
        pub divider: u32,
        pub ink: u32,
        pub muted: u32,
        pub selected: u32,
        pub focus: u32,
        pub unavailable: u32,
    }

    impl Colours {
        pub const DARK: Self = Self {
            surface: 0x222124,
            recessed: 0x19181a,
            divider: 0x343136,
            ink: 0xece7e2,
            muted: 0xbbb2b5,
            selected: 0x44292f,
            focus: 0x50b8aa,
            unavailable: 0xf0b1ad,
        };
    }

    pub type Dispatch<T, Owner> = Rc<dyn Fn(&mut T, Request<Owner>, &mut Window, &mut Context<T>)>;

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum RenderError {
        BodyTooSmall,
        SearchEditorMismatch,
        EditorFocusMismatch,
        MissingFocus(FocusId),
        DuplicateFocus(FocusId),
        InvalidRequest,
    }

    pub struct EditorPart {
        pub element: AnyElement,
        /// Exact registry handle used by the actual editor's input handler.
        pub focus: FocusHandle,
    }

    pub struct Parts<'a, Owner> {
        pub view: &'a Presentation<Owner>,
        /// Actual text editor supplied by the shell; it owns UTF-16/IME,
        /// caret, selection and committed-query callbacks. None iff unavailable.
        pub editor: Option<EditorPart>,
        /// Window-owner fallback registered on this modal root, once only.
        pub fallback: &'a FocusHandle,
        pub focus_handles: &'a [(FocusId, FocusHandle)],
        /// Current keyboard/assistive-visible focus from the same registry.
        pub keyboard_focus: Option<FocusId>,
        pub scroll: &'a ScrollHandle,
        pub reveal: &'a mut Reveal<Owner>,
        pub colours: Colours,
    }

    fn handle(handles: &[(FocusId, FocusHandle)], id: FocusId) -> Result<&FocusHandle, RenderError> {
        let mut found = handles.iter().filter(|(key, _)| *key == id);
        let (_, handle) = found.next().ok_or(RenderError::MissingFocus(id))?;
        if found.next().is_some() || handles.iter().any(|(key, h)| *key != id && h == handle) {
            return Err(RenderError::DuplicateFocus(id));
        }
        Ok(handle)
    }

    fn bind_action<T: 'static, Owner: Copy + Eq + 'static>(
        element: Stateful<Div>,
        view: &Presentation<Owner>,
        id: FocusId,
        focus: &FocusHandle,
        dispatch: Dispatch<T, Owner>,
        cx: &Context<T>,
    ) -> Result<Stateful<Div>, RenderError> {
        let pointer = view.activate_control(id, Origin::Pointer).map_err(|_| RenderError::InvalidRequest)?;
        let assistive = view.activate_control(id, Origin::Assistive).map_err(|_| RenderError::InvalidRequest)?;
        let focus_request = view.request_focus(id, Origin::Assistive).map_err(|_| RenderError::InvalidRequest)?;
        let weak_focus = cx.weak_entity();
        let focus_dispatch = Rc::clone(&dispatch);
        let weak_click = cx.weak_entity();
        let pointer_dispatch = Rc::clone(&dispatch);
        Ok(element
            .track_focus(focus)
            .cursor_pointer()
            .on_click(cx.listener(move |shell, event: &ClickEvent, window, cx| {
                // Window-level focus owner already accepts keyboard once.
                // GPUI synthesized keyboard clicks must NEVER dispatch here.
                if matches!(event, ClickEvent::Mouse(_) | ClickEvent::Touch(_)) {
                    pointer_dispatch(shell, pointer.clone(), window, cx);
                }
                cx.stop_propagation();
            }))
            .on_a11y_action(AccessibleAction::Click, move |_, window, app| {
                let _ = weak_click.update(app, |shell, cx| dispatch(shell, assistive.clone(), window, cx));
            })
            .on_a11y_action(AccessibleAction::Focus, move |_, window, app| {
                let _ = weak_focus.update(app, |shell, cx| focus_dispatch(shell, focus_request.clone(), window, cx));
            }))
    }

    /// No local keymap, focus allocation or mutation of the core/palette.
    /// Register view.controls() with the window owner before calling this.
    /// Missing/aliased native handles fail closed rather than rendering an
    /// unreachable interactive control. The native owner must shield the
    /// entire modal opening/closing turn, not only the visual rectangle.
    pub fn render<T: 'static, Owner: Copy + Eq + 'static>(
        parts: Parts<'_, Owner>,
        dispatch: Dispatch<T, Owner>,
        cx: &Context<T>,
    ) -> Result<Stateful<Div>, RenderError> {
        let Parts { view, editor, fallback, focus_handles, keyboard_focus, scroll, reveal, colours } = parts;
        let geometry = view.geometry();
        if geometry.mode == Mode::TooSmall {
            return Err(RenderError::BodyTooSmall);
        }
        // An editor cannot be silently replaced with a mock text field.
        let editor_expected = geometry.mode == Mode::Full && view.editor() == SearchEditor::Ready;
        if editor.is_some() != editor_expected {
            return Err(RenderError::SearchEditorMismatch);
        }
        let controls = view.controls();
        if let Some(id) = keyboard_focus
            && !controls.iter().any(|c| c.id == id && c.enabled && c.visible)
        {
            return Err(RenderError::MissingFocus(id));
        }
        for control in controls.iter().filter(|c| c.enabled && c.visible) {
            if handle(focus_handles, control.id)? == fallback {
                return Err(RenderError::DuplicateFocus(control.id));
            }
        }
        if let Some(editor) = editor.as_ref()
            && handle(focus_handles, view.search_id())? != &editor.focus
        {
            return Err(RenderError::EditorFocusMismatch);
        }
        let modal_id = format!("palette-{}-dialog", view.stamp().modal().0.get());
        let close_id = view.close_id();
        let close_element_id = element_id(close_id);
        let close = bind_action(
            div()
                .id(close_element_id.clone())
                .role(Role::Button)
                .accessibility_id(close_element_id)
                .aria_label("Close command palette")
                .min_w(px(Geometry::TARGET as f32))
                .min_h(px(Geometry::TARGET as f32))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded_md()
                .bg(rgb(colours.recessed))
                .border_2()
                .border_color(rgb(if keyboard_focus == Some(close_id) { colours.focus } else { colours.divider }))
                .focus_visible(move |s| s.border_color(rgb(colours.focus)))
                .text_sm()
                .text_color(rgb(colours.ink))
                .child("Close"),
            view,
            close_id,
            handle(focus_handles, close_id)?,
            Rc::clone(&dispatch),
            cx,
        )?;
        let mut dialog = div()
            .w(px(geometry.width as f32))
            .h(px(geometry.height as f32))
            .min_w_0()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .rounded_md()
            .bg(rgb(colours.surface))
            .text_color(rgb(colours.ink));
        if geometry.mode == Mode::CloseOnly {
            // Not enough space for search and a minimum target list. Keep the
            // sole close action reachable rather than clipping its hit area.
            let _ = reveal.update_with_focus(view, keyboard_focus);
            dialog = dialog.child(close.w_full());
            if geometry.height >= 100 && geometry.width >= 130 {
                dialog = dialog.child(div().p_2().text_sm().child("Enlarge the window for command search."));
            }
        } else {
            dialog = dialog.border_1().border_color(rgb(colours.divider)).p_3().gap_2();
            let heading = div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .min_h(px(44.0))
                .child(div().min_w_0().font_weight(FontWeight::SEMIBOLD).text_ellipsis().child("Commands"))
                .child(close);
            dialog = dialog.child(heading);
            match editor {
                Some(editor) => {
                    // The supplied real element owns its search_id focus
                    // handle and accessible input label. Do not wrap it in a
                    // conflicting fake role or register a second input handler.
                    dialog = dialog.child(div().h(px(44.0)).min_w_0().w_full().overflow_hidden().child(editor.element));
                }
                None => {
                    let reason = match view.editor() {
                        SearchEditor::Unavailable(reason) => reason,
                        SearchEditor::Ready => return Err(RenderError::SearchEditorMismatch),
                    };
                    let message = if view.query().is_empty() {
                        reason.to_owned()
                    } else {
                        format!("Search: {} · {}", view.query(), reason)
                    };
                    let id = format!("palette-{}-search-unavailable", view.stamp().modal().0.get());
                    dialog = dialog.child(
                        div()
                            .id(id.clone())
                            .accessibility_id(id)
                            .role(Role::Status)
                            .aria_label(message.clone())
                            .min_h(px(44.0))
                            .bg(rgb(colours.recessed))
                            .p_2()
                            .text_sm()
                            .text_color(rgb(colours.unavailable))
                            .child(message),
                    );
                }
            }
            let status_id = format!("palette-{}-status", view.stamp().modal().0.get());
            let status = view.result_status();
            dialog = dialog.child(
                div()
                    .id(status_id.clone())
                    .accessibility_id(status_id)
                    .role(Role::Status)
                    .aria_label(status.clone())
                    .text_xs()
                    .text_color(rgb(colours.muted))
                    .child(status),
            );
            let list_id = format!("palette-{}-results", view.stamp().modal().0.get());
            let mut list = div()
                .id(list_id.clone())
                .accessibility_id(list_id)
                .role(Role::ListBox)
                .aria_label("Command results")
                .min_w_0()
                .min_h_0()
                .flex_1()
                .flex()
                .flex_col()
                .overflow_y_scroll()
                .track_scroll(scroll)
                .gap_1();
            if let Some(index) = reveal.update_with_focus(view, keyboard_focus) {
                scroll.scroll_to_item(index);
            }
            for (index, row) in view.rows().iter().enumerate() {
                let id = view.row_id(row);
                let stable = element_id(id);
                let enabled = row.available.is_ok();
                let label = if enabled { row.label.to_owned() } else { format!("{} (unavailable)", row.label) };
                let title = div().min_w_0().font_weight(FontWeight::SEMIBOLD).child(row.label);
                let mut top = div().flex().min_w_0().gap_1();
                if geometry.compact {
                    top = top.flex_col().child(title);
                } else {
                    top = top.child(title.flex_1());
                }
                // Do not render catalog defaults as live accelerators.
                let detail = format!("{} · {}", row.category, row.description);
                let mut option = div()
                    .id(row.native_element_id(&stable))
                    .accessibility_id(stable)
                    .role(Role::ListBoxOption)
                    .aria_label(label)
                    .aria_description(row.accessible_description())
                    .aria_selected(row.selected)
                    .aria_position_in_set(index + 1)
                    .aria_size_of_set(view.rows().len())
                    .min_h(px(Geometry::TARGET as f32))
                    .flex_shrink_0()
                    .min_w_0()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .rounded_md()
                    .px_2()
                    .py_2()
                    .bg(rgb(if row.selected { colours.selected } else { colours.recessed }))
                    .border_2()
                    .border_color(rgb(if keyboard_focus == Some(id) {
                        colours.focus
                    } else if row.selected {
                        colours.divider
                    } else {
                        colours.recessed
                    }))
                    .text_sm()
                    .text_color(rgb(if enabled { colours.ink } else { colours.muted }))
                    .child(top)
                    .child(div().text_xs().text_color(rgb(colours.muted)).child(detail));
                if let Err(reason) = row.available {
                    // GPUI 0.3.0 has no disabled ARIA setter. Preserve the
                    // semantic list option and readable reason, but install
                    // neither a focus handle nor any activation action.
                    option = option.child(div().text_xs().text_color(rgb(colours.unavailable)).child(reason.label()));
                } else {
                    option = bind_action(
                        option.focus_visible(move |s| s.border_color(rgb(colours.focus))),
                        view,
                        id,
                        handle(focus_handles, id)?,
                        Rc::clone(&dispatch),
                        cx,
                    )?;
                }
                list = list.child(option);
            }
            if view.rows().is_empty() {
                list = list.child(
                    div().p_3().text_sm().text_color(rgb(colours.muted)).child("Try a tool, panel or file operation."),
                );
            }
            dialog = dialog.child(list);
            if geometry.height >= 300 {
                let hint = if view.editor() == SearchEditor::Ready {
                    match view.rows().iter().find(|row| row.selected) {
                        Some(row) if row.available.is_ok() => "↑ ↓ Navigate · Enter Run · Esc Close",
                        Some(_) => "↑ ↓ Navigate · Selected unavailable · Esc Close",
                        None => "No matching command · Esc Close",
                    }
                } else {
                    "Tab Navigate · Enter activates focused control · Esc Close"
                };
                dialog = dialog.child(div().text_xs().text_color(rgb(colours.muted)).child(hint));
            }
        }
        // The native focus owner must mount only the active modal tree for
        // accessibility and enforce the full-screen canvas/input shield.
        Ok(div()
            .id(modal_id.clone())
            .role(Role::Dialog)
            .accessibility_id(modal_id)
            .aria_label("Command palette")
            .track_focus(fallback)
            .size_full()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(0x00000099))
            .child(dialog))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use palette::{Context, Event, Focus, Outcome, Readiness, Receipt, Target};

    #[derive(Default)]
    struct Recorder {
        ctx: Context,
        ready: Vec<Target>,
        seen: Vec<Target>,
    }
    impl Host<u64> for Recorder {
        fn context(&self, _: u64) -> Context {
            self.ctx
        }
        fn supports(&self, owner: u64, target: Target) -> bool {
            owner == 7 && self.ready.contains(&target)
        }
        fn invoke(&mut self, owner: u64, target: Target) -> Receipt {
            if !self.supports(owner, target) {
                return Receipt::Refused;
            }
            self.seen.push(target);
            Receipt::Applied
        }
    }
    fn ready() -> Readiness {
        Readiness {
            canvas_shown: true,
            input_quiescent: true,
            commands_drained: true,
            no_other_modal_or_mode: true,
            no_held_or_dragging_input: true,
            no_plugin_key_capture: true,
        }
    }
    fn epoch(n: u64) -> Result<OwnerEpoch, Error> {
        Ok(OwnerEpoch(NonZeroU64::new(n).ok_or(Error::Stale)?))
    }
    fn frame(n: u64) -> Result<NonZeroU64, Error> {
        NonZeroU64::new(n).ok_or(Error::Stale)
    }
    fn canvas() -> Geometry {
        Geometry::for_body(1360, 830)
    }
    fn make(
        p: &Palette<u64>,
        host: &Recorder,
        t: OpenTicket,
        frame_no: u64,
        geometry: Geometry,
        editor: SearchEditor,
    ) -> Result<Presentation<u64>, Error> {
        Presentation::capture(p, host, stamp(7, t, epoch(9)?, frame(frame_no)?), geometry, editor)
    }
    fn find<'a>(s: &'a Presentation<u64>, id: &str) -> Result<&'a Row, Error> {
        s.rows().iter().find(|row| row.id().as_str() == id).ok_or(Error::MissingCommand)
    }
    fn target(id: &str) -> Result<Target, Error> {
        palette::CATALOG.iter().find(|row| row.id.as_str() == id).map(|row| row.target).ok_or(Error::MissingCommand)
    }

    #[test]
    fn actual_model_filter_order_selection_and_disabled_reasons_are_preserved() -> Result<(), Error> {
        let mut p = Palette::default();
        let host = Recorder::default();
        let t = p.open(7, ready(), Focus::Canvas)?;
        p.set_query(7, t, "color", Focus::Search)?;
        let s = make(&p, &host, t, 1, canvas(), SearchEditor::Ready)?;
        let expected: Vec<_> = palette::matches("color").iter().map(|c| c.id).collect();
        assert_eq!(s.rows().iter().map(Row::id).collect::<Vec<_>>(), expected);
        assert_eq!(s.query(), "color");
        assert_eq!(s.rows().iter().find(|r| r.selected).map(Row::id), p.selected());
        assert_eq!(s.available_count(), 0);
        assert!(s.rows().iter().all(|r| r.available.is_err()));
        let r = find(&s, "adjust.balance")?;
        assert!(r.accessible_description().contains("Not available in this native host"));
        assert_eq!(r.shortcut, "Ctrl/⌘ B");
        assert!(!r.accessible_description().contains(r.shortcut));
        assert_eq!(s.activate_control(s.row_id(r), Origin::Pointer), Err(Error::Disabled(Disabled::HostUnavailable)));
        p.set_query(7, t, "nonexistent", Focus::Search)?;
        let empty = make(&p, &host, t, 2, canvas(), SearchEditor::Ready)?;
        assert!(empty.rows().is_empty());
        assert_eq!(empty.result_status(), "No commands match your search.");
        Ok(())
    }

    #[test]
    fn focus_controls_stable_and_collisions_checked_across_all_96_rows() -> Result<(), Error> {
        let mut p = Palette::default();
        let mut host = Recorder::default();
        let t = p.open(7, ready(), Focus::Canvas)?;
        host.ready.push(target("file.save")?);
        let all = make(&p, &host, t, 1, canvas(), SearchEditor::Ready)?;
        let ids: BTreeSet<_> = all.controls().iter().map(|c| c.id).collect();
        assert_eq!(ids.len(), 98);
        assert_eq!(all.controls().len(), 98);
        assert_eq!(all.controls().iter().filter(|c| c.enabled).count(), 3);
        let save = find(&all, "file.save")?;
        assert!(save.available.is_ok());
        assert_eq!(save.shortcut, "Ctrl/⌘ S");
        assert_eq!(save.accessible_description(), format!("{} · {}", save.category, save.description));
        let save_id = all.row_id(save);
        p.set_query(7, t, "save artwork", Focus::Search)?;
        let filtered = make(&p, &host, t, 2, canvas(), SearchEditor::Ready)?;
        assert_eq!(filtered.row_id(find(&filtered, "file.save")?), save_id);
        assert_eq!(element_id(save_id), element_id(filtered.row_id(find(&filtered, "file.save")?)));
        let controls = filtered.controls();
        assert!(controls.iter().any(|c| c.id == filtered.search_id() && c.role == FocusRole::TextField && c.enabled));
        assert!(controls.iter().any(|c| c.id == save_id && c.role == FocusRole::Button && c.enabled));
        let modal_scope = Scope::Modal(epoch(9)?);
        assert!(controls.iter().all(|c| c.scope == modal_scope));
        Ok(())
    }

    #[test]
    fn query_edits_retire_native_row_targets_but_keep_semantic_focus() -> Result<(), Error> {
        let mut p = Palette::default();
        let host = Recorder { ready: vec![target("workspace.layouts")?], ..Recorder::default() };
        let t = p.open(7, ready(), Focus::Canvas)?;
        let original = make(&p, &host, t, 1, canvas(), SearchEditor::Ready)?;
        let row = find(&original, "workspace.layouts")?;
        let id = original.row_id(row);
        let stable = element_id(id);
        let initial = row.native_element_id(&stable);
        let old = original.activate_control(id, Origin::Assistive)?;

        p.set_query(7, t, "workspace layouts", Focus::Search)?;
        let filtered = make(&p, &host, t, 2, canvas(), SearchEditor::Ready)?;
        let current = find(&filtered, "workspace.layouts")?;
        assert_eq!(filtered.row_id(current), id);
        assert_eq!(filtered.validate(&old), Err(Error::Stale));
        let active = current.native_element_id(&stable);
        assert_ne!(active, initial, "old platform requests must not find the new listener");

        p.set_query(7, t, "workspace layouts", Focus::Search)?;
        let repaint = make(&p, &host, t, 3, canvas(), SearchEditor::Ready)?;
        assert_eq!(find(&repaint, "workspace.layouts")?.native_element_id(&stable), active);
        p.set_query(7, t, "", Focus::Search)?;
        let restored = make(&p, &host, t, 4, canvas(), SearchEditor::Ready)?;
        let returned = find(&restored, "workspace.layouts")?;
        assert_eq!(restored.row_id(returned), id);
        assert!(returned.selected);
        assert_ne!(returned.native_element_id(&stable), initial);
        Ok(())
    }

    #[test]
    fn action_requests_are_sealed_to_exact_open_frame_owner_and_current_command() -> Result<(), Error> {
        let mut p = Palette::default();
        let mut h = Recorder { ready: vec![target("file.save")?], ..Recorder::default() };
        let t = p.open(7, ready(), Focus::Canvas)?;
        p.set_query(7, t, "save artwork", Focus::Search)?;
        let current = make(&p, &h, t, 1, canvas(), SearchEditor::Ready)?;
        let row = find(&current, "file.save")?;
        let id = current.row_id(row);
        let request = current.activate_control(id, Origin::Pointer)?;
        assert_eq!(request.origin(), Origin::Pointer);
        assert_eq!(request.control_id(), id);
        assert_eq!(request.stamp().owner(), 7);
        assert_eq!(request.stamp().open(), t);
        assert_eq!(current.validate(&request), Ok(()));
        assert!(h.seen.is_empty(), "presentation never executes commands");
        // Owner explicitly redeems this exact row through the real palette.
        let Action::Activate(ticket) = request.action() else { return Err(Error::NoAction) };
        assert_eq!(
            p.handle(7, t, ready(), Focus::Search, &[Event::Click(*ticket)], &mut h),
            Outcome::Invoked(Receipt::Applied)
        );
        assert_eq!(h.seen, [target("file.save")?]);
        assert_eq!(
            p.handle(7, t, ready(), Focus::Search, &[Event::Click(*ticket)], &mut h),
            Outcome::Refused(Reject::Stale)
        );
        p.release(7, t)?;
        let next = p.open(7, ready(), Focus::Canvas)?;
        let reopened =
            Presentation::capture(&p, &h, stamp(7, next, epoch(10)?, frame(2)?), canvas(), SearchEditor::Ready)?;
        assert_eq!(reopened.validate(&request), Err(Error::Stale));
        assert_eq!(reopened.activate_control(id, Origin::Keyboard), Err(Error::Stale));
        Ok(())
    }

    #[test]
    fn stale_query_revision_and_changed_availability_do_not_target_first_result() -> Result<(), Error> {
        let mut p = Palette::default();
        let mut h = Recorder { ready: vec![target("file.save")?], ..Recorder::default() };
        let t = p.open(7, ready(), Focus::Canvas)?;
        let old = make(&p, &h, t, 1, canvas(), SearchEditor::Ready)?;
        let row = find(&old, "file.save")?;
        let id = old.row_id(row);
        let request = old.activate_control(id, Origin::Assistive)?;
        p.set_query(7, t, "redo", Focus::Search)?;
        let next = make(&p, &h, t, 2, canvas(), SearchEditor::Ready)?;
        assert_eq!(next.validate(&request), Err(Error::Stale));
        assert_eq!(next.activate_control(id, Origin::Keyboard), Err(Error::Stale));
        p.set_query(7, t, "save", Focus::Search)?;
        h.ready.clear();
        let disabled = make(&p, &h, t, 3, canvas(), SearchEditor::Ready)?;
        let row = find(&disabled, "file.save")?;
        assert_eq!(
            disabled.activate_control(disabled.row_id(row), Origin::Keyboard),
            Err(Error::Disabled(Disabled::HostUnavailable))
        );
        assert_eq!(disabled.request_focus(disabled.row_id(row), Origin::Assistive), Err(Error::Hidden));
        assert!(h.seen.is_empty());
        Ok(())
    }

    #[test]
    fn query_callback_is_owned_committed_bounded_and_search_is_not_an_action() -> Result<(), Error> {
        let mut p = Palette::default();
        let h = Recorder::default();
        let t = p.open(7, ready(), Focus::Canvas)?;
        let s = make(&p, &h, t, 1, canvas(), SearchEditor::Ready)?;
        assert_eq!(s.activate_control(s.search_id(), Origin::Keyboard), Err(Error::NoAction));
        assert_eq!(s.activate_control(s.close_id(), Origin::Programmatic), Err(Error::NoAction));
        let q = s.edit_query(&"é".repeat(150))?;
        let Action::EditQuery(text) = q.action() else { return Err(Error::NoAction) };
        assert_eq!(text.chars().count(), 100);
        assert_eq!(q.control_id(), s.search_id());
        p.set_query(q.stamp().owner(), q.stamp().open(), text, Focus::Search)?;
        assert_eq!(p.query(), text);
        let no_editor = make(&p, &h, t, 2, canvas(), SearchEditor::Unavailable("Native editor unavailable"))?;
        assert_eq!(no_editor.edit_query("save"), Err(Error::Hidden));
        assert_eq!(no_editor.request_focus(no_editor.search_id(), Origin::Assistive), Err(Error::Hidden));
        assert!(!no_editor.controls().iter().any(|c| c.role == FocusRole::TextField));
        Ok(())
    }

    #[test]
    fn geometry_never_exceeds_body_and_degrades_to_close_only_or_unavailable() -> Result<(), Error> {
        for width in [0, 1, 43, 44, 120, 239, 240, 263, 264, 419, 420, 640, 1360, u32::MAX] {
            for height in [0, 43, 44, 259, 260, 283, 284, 300, 560, 830, u32::MAX] {
                let g = Geometry::for_body(width, height);
                assert!(g.width() <= width && g.height() <= height);
                assert!(g.width() <= 640 && g.height() <= 560);
                match g.mode() {
                    Mode::TooSmall => assert!(g.width() < 44 || g.height() < 44),
                    Mode::CloseOnly => {
                        assert!(g.width() >= 44 && g.height() >= 44 && (g.width() < 240 || g.height() < 260))
                    }
                    Mode::Full => assert!(g.width() >= 240 && g.height() >= 260),
                }
            }
        }
        let mut p = Palette::default();
        let h = Recorder::default();
        let t = p.open(7, ready(), Focus::Canvas)?;
        let small = make(&p, &h, t, 1, Geometry::for_body(44, 44), SearchEditor::Ready)?;
        assert_eq!(small.controls().len(), 1);
        assert_eq!(small.activate_control(small.close_id(), Origin::Keyboard)?.action(), &Action::Close);
        assert_eq!(small.edit_query("save"), Err(Error::Hidden));
        let tiny = make(&p, &h, t, 2, Geometry::for_body(43, 44), SearchEditor::Ready)?;
        assert!(tiny.controls().is_empty());
        assert_eq!(tiny.activate_control(tiny.close_id(), Origin::Pointer), Err(Error::Hidden));
        Ok(())
    }

    #[test]
    fn reveal_only_follows_selection_or_rank_changes_not_repaint() -> Result<(), Error> {
        let mut p = Palette::default();
        let mut h = Recorder::default();
        let t = p.open(7, ready(), Focus::Canvas)?;
        let mut reveal = Reveal::default();
        let first = make(&p, &h, t, 1, canvas(), SearchEditor::Ready)?;
        assert_eq!(reveal.update(&first), Some(0));
        assert_eq!(reveal.update(&first), None);
        let repaint = make(&p, &h, t, 2, canvas(), SearchEditor::Ready)?;
        assert_eq!(reveal.update(&repaint), None);
        assert_eq!(p.handle(7, t, ready(), Focus::Search, &[Event::Down], &mut h), Outcome::NoAction);
        let moved = make(&p, &h, t, 3, canvas(), SearchEditor::Ready)?;
        assert_eq!(reveal.update(&moved), Some(1));
        p.set_query(7, t, "redo", Focus::Search)?;
        let filtered = make(&p, &h, t, 4, canvas(), SearchEditor::Ready)?;
        assert_eq!(reveal.update(&filtered), Some(0));
        let narrow = make(&p, &h, t, 5, Geometry::for_body(100, 100), SearchEditor::Ready)?;
        assert_eq!(reveal.update(&narrow), None);
        let expand = make(&p, &h, t, 6, canvas(), SearchEditor::Ready)?;
        assert_eq!(reveal.update(&expand), Some(0));
        Ok(())
    }

    #[test]
    fn tab_focus_reveals_real_enabled_row_without_reselecting_search() -> Result<(), Error> {
        let mut p = Palette::default();
        let h = Recorder { ready: vec![target("file.save")?], ..Recorder::default() };
        let t = p.open(7, ready(), Focus::Canvas)?;
        let s = make(&p, &h, t, 1, canvas(), SearchEditor::Ready)?;
        let row = find(&s, "file.save")?;
        let index = s.rows().iter().position(|r| r.id() == row.id()).ok_or(Error::Stale)?;
        let mut reveal = Reveal::default();
        assert_eq!(reveal.update(&s), Some(0));
        assert_eq!(reveal.update_with_focus(&s, Some(s.row_id(row))), Some(index));
        assert_eq!(reveal.update_with_focus(&s, Some(s.row_id(row))), None);
        assert_eq!(s.rows().iter().find(|r| r.selected).map(Row::id), p.selected());
        assert_eq!(reveal.update_with_focus(&s, Some(s.search_id())), Some(0));
        Ok(())
    }

    #[test]
    fn actual_focus_model_keyboard_activation_and_palette_receipt_are_exactly_once() -> Result<(), Error> {
        use crate::focus_accessibility::{Decision, FocusModel, Key, KeyDown, Modifiers};
        let mut p = Palette::default();
        let mut h = Recorder { ready: vec![target("file.save")?], ..Recorder::default() };
        let t = p.open(7, ready(), Focus::Canvas)?;
        p.set_query(7, t, "save artwork", Focus::Search)?;
        let s = make(&p, &h, t, 1, canvas(), SearchEditor::Ready)?;
        let id = s.row_id(find(&s, "file.save")?);
        let disabled = s.row_id(find(&s, "file.save-as")?);
        let mut f = FocusModel::default();
        f.open_modal(s.stamp().modal(), Some(s.search_id()));
        assert_eq!(
            f.replace_controls(1, s.controls()).map_err(|_| Error::Stale)?,
            Decision::Focus(Some(s.search_id()))
        );
        assert_eq!(f.request_focus(f.stamp(), disabled, Origin::Assistive), Decision::Handled);
        assert_eq!(f.request_focus(f.stamp(), id, Origin::Keyboard), Decision::Focus(Some(id)));
        let enter =
            KeyDown { key: Key::Enter, modifiers: Modifiers::default(), held: false, composing: false, shortcut: None };
        assert_eq!(f.key_down(enter, true), Decision::Handled);
        assert_eq!(f.key_down(KeyDown { held: true, ..enter }, true), Decision::Handled);
        assert_eq!(f.key_up(Key::Enter, Modifiers::default()), Decision::Activate(id));
        assert_eq!(f.key_up(Key::Enter, Modifiers::default()), Decision::Handled);
        assert_eq!(f.activate(f.stamp(), id, Origin::Keyboard), Decision::Handled);
        // A single focus-owner receipt becomes a single palette-model event.
        let req = s.activate_control(id, Origin::Keyboard)?;
        let Action::Activate(ticket) = req.action() else { return Err(Error::NoAction) };
        assert_eq!(
            p.handle(7, t, ready(), Focus::Row(*ticket), &[Event::Enter { repeated: false }], &mut h),
            Outcome::Invoked(Receipt::Applied)
        );
        assert_eq!(h.seen, [target("file.save")?]);
        assert_eq!(
            p.handle(7, t, ready(), Focus::Row(*ticket), &[Event::Click(*ticket)], &mut h),
            Outcome::Refused(Reject::Stale)
        );
        assert!(p.shields_canvas());
        Ok(())
    }
}
