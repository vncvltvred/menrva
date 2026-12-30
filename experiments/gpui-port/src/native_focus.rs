//! Native GPUI focus connection for the experimental window. The host owns
//! input cancellation, command execution, modal contents and document state.

mod state;
mod workspace;

pub use state::{ActivationTicket, Binding, RegistryError, Route};
pub use workspace::{
    workspace_choice_id, workspace_choices, workspace_intent, workspace_trigger_id, workspace_triggers,
};

use crate::{
    focus_accessibility::{
        Control, EventStamp, FocusId, Key, KeyDown, Modifiers, Origin, OwnerEpoch, Scope, Shortcut, ShortcutScope,
    },
    workspace_controls::WorkspaceChooser,
};
use gpui::{
    AccessibleAction, App, ClickEvent, Context, Div, FocusHandle, KeyDownEvent, KeyUpEvent, Role as NativeRole,
    ScrollHandle, Stateful, Subscription, Window, div, prelude::*, rgb,
};
use state::{DirectRevealState, Registry};
use std::{num::NonZeroU64, rc::Rc};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FocusSync {
    Applied,
    AwaitingRender,
    Inactive,
}

#[derive(Debug)]
pub struct NativeFocus {
    registry: Registry<FocusHandle>,
    fallback: FocusHandle,
    awaiting_render: bool,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct KeyPolicy {
    pub document_ready: bool,
    pub composing: bool,
    pub shortcut: Option<Shortcut>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum HostIntent {
    /// Input ownership/lifecycle notification, not an artwork command.
    FocusChanged(Option<FocusId>),
    Activate(FocusId),
    Dismiss(OwnerEpoch),
    Shortcut(ShortcutScope),
}

pub type Access<T> = fn(&mut T) -> &mut NativeFocus;
pub type Dispatch<T> = Rc<dyn Fn(&mut T, HostIntent, &mut Window, &mut Context<T>)>;
pub type LocalKey<T> = fn(&mut T, FocusId, &KeyDownEvent, &mut Window, &mut Context<T>) -> bool;

impl NativeFocus {
    pub fn new(window: &Window, cx: &App) -> Self {
        let mut registry = Registry::default();
        registry.set_active(window.is_window_active());
        Self { registry, fallback: cx.focus_handle().tab_stop(false), awaiting_render: false }
    }

    pub fn stamp(&self) -> EventStamp {
        self.registry.stamp()
    }

    pub fn scope(&self) -> Scope {
        self.registry.scope()
    }

    pub fn focused(&self) -> Option<FocusId> {
        self.registry.focused()
    }

    /// Mount once on the active scope's root, including an empty modal.
    /// Never attach this same handle separately to the covered subtree.
    pub fn fallback_handle(&self) -> &FocusHandle {
        &self.fallback
    }

    pub fn replace_frame(&mut self, frame: u64, controls: Vec<Control>, cx: &App) -> Result<Route, RegistryError> {
        self.registry.replace_frame(frame, controls, |_| cx.focus_handle().tab_stop(false))
    }

    pub fn binding(&self, id: FocusId) -> Option<Binding<FocusHandle>> {
        self.registry.binding(id)
    }

    pub fn open_modal(&mut self, stamp: EventStamp, owner: OwnerEpoch, initial: Option<FocusId>) -> Route {
        self.registry.open_modal(stamp, owner, initial)
    }

    pub fn close_modal(&mut self, stamp: EventStamp, owner: OwnerEpoch) -> Route {
        self.registry.close_modal(stamp, owner)
    }

    pub fn request_focus(&mut self, stamp: EventStamp, id: FocusId, origin: Origin) -> Route {
        self.registry.request_focus(stamp, id, origin)
    }

    pub fn cancel(&mut self) {
        self.registry.cancel();
    }

    /// Text/composite views may report a current native focus observation with
    /// its actual input origin. Other unknown native handles are never admitted.
    pub fn observe_focus(&mut self, stamp: EventStamp, origin: Origin, window: &Window, cx: &App) -> bool {
        let actual = self.actual(window, cx);
        self.registry.observe(stamp, actual.as_ref(), origin)
    }

    /// An explicit native activation/focus subscription is retained by the host.
    /// It must also cancel its canvas gesture state on a loss of ownership.
    pub fn observe_window<T: 'static>(
        access: Access<T>,
        cancel_host_input: fn(&mut T),
        window: &mut Window,
        cx: &Context<T>,
    ) -> Subscription {
        cx.observe_window_activation(window, move |view, window, cx| {
            let active = window.is_window_active();
            access(view).registry.set_active(active);
            if !active {
                cancel_host_input(view);
            } else {
                access(view).sync_focus(window, cx);
            }
            cx.notify();
        })
    }

    fn actual(&self, window: &Window, cx: &App) -> Option<FocusHandle> {
        window.focused(cx).filter(|handle| handle != &self.fallback && handle.is_rendered(window))
    }

    pub fn key_down(
        &mut self,
        stamp: EventStamp,
        event: &KeyDownEvent,
        policy: KeyPolicy,
        window: &Window,
        cx: &App,
    ) -> Route {
        if self.awaiting_render {
            return self.registry.reject_native_input(stamp);
        }
        if !accepts_native_input(window) {
            return self.registry.reject_native_input(stamp);
        }
        let stroke = &event.keystroke;
        let input = KeyDown {
            key: key(&stroke.key),
            modifiers: modifiers(stroke.modifiers),
            held: event.is_held,
            composing: policy.composing || event.prefer_character_input,
            shortcut: policy.shortcut,
        };
        // GPUI exposes Focus for the tracked dialog root itself. Its default
        // accessibility action can focus this container, not a logical row.
        // Enter its scope on fresh Tab, or retain empty modal Escape.
        // Never treat an unknown, unrendered or absent handle as fallback.
        if window.focused(cx).as_ref() == Some(&self.fallback) && self.fallback.is_rendered(window) {
            return self.registry.key_from_fallback(stamp, input);
        }
        let actual = self.actual(window, cx);
        self.registry.key_down(stamp, actual.as_ref(), &stroke.key, input, policy.document_ready)
    }

    pub fn key_up(&mut self, stamp: EventStamp, event: &KeyUpEvent, window: &Window, cx: &App) -> Route {
        if self.awaiting_render {
            return self.registry.reject_native_input(stamp);
        }
        // Native local releases must obey the same window/prompt admission
        // as key-down, not bypass delivery through Route::Owner.
        if !accepts_native_input(window) {
            return self.registry.reject_native_input(stamp);
        }
        let actual = self.actual(window, cx);
        let stroke = &event.keystroke;
        self.registry.key_up(stamp, actual.as_ref(), &stroke.key, key(&stroke.key), modifiers(stroke.modifiers))
    }

    pub fn pointer_or_assistive(&mut self, stamp: EventStamp, id: FocusId, origin: Origin) -> Route {
        if self.awaiting_render {
            return Route::Consume;
        }
        self.registry.pointer_or_assistive(stamp, id, origin)
    }

    pub fn redeem(&mut self, ticket: ActivationTicket) -> Option<FocusId> {
        self.registry.redeem(ticket)
    }

    /// A retained accessibility callback must not bypass a native prompt, an
    /// unmounted control or the actual active window's focus transition.
    pub(crate) fn native_control_ready(&self, stamp: EventStamp, id: FocusId, window: &Window) -> bool {
        !self.awaiting_render
            && accepts_native_input(window)
            && self.registry.current(stamp)
            && self.binding(id).and_then(|b| b.handle).is_some_and(|h| h.is_rendered(window))
    }

    fn native_control_focused(&self, stamp: EventStamp, id: FocusId, window: &Window) -> bool {
        self.native_control_ready(stamp, id, window)
            && self.focused() == Some(id)
            && self.registry.focused_handle().is_some_and(|h| h.is_focused(window))
    }

    /// Only focus handles present in the most recently rendered GPUI tree.
    /// During a modal/frame transition use its active root fallback, never an
    /// underlying handle, and consume keys until the desired target mounts.
    pub fn sync_focus(&mut self, window: &mut Window, cx: &mut App) -> FocusSync {
        self.sync_with_activation(None, window, cx)
    }

    fn sync_with_activation(
        &mut self,
        initiating: Option<ActivationTicket>,
        window: &mut Window,
        cx: &mut App,
    ) -> FocusSync {
        if !self.registry.active() || !window.is_window_active() {
            return FocusSync::Inactive;
        }
        let desired = self.registry.focused_handle().cloned();
        self.awaiting_render = desired.as_ref().is_some_and(|h| !h.is_rendered(window));
        if self.awaiting_render {
            // A visual control that no longer exists in the rendered tree
            // cannot retain a physical press merely because its ID survived.
            self.registry.cancel();
        }
        let target = desired
            .as_ref()
            .filter(|h| h.is_rendered(window))
            .or_else(|| self.fallback.is_rendered(window).then_some(&self.fallback));
        if let Some(target) = target {
            // A same-ID restore after physical displacement must break the press.
            // An unmounted target was already cancelled above and needs its fallback.
            if !target.is_focused(window) && (self.awaiting_render || self.registry.begin_native_transfer(initiating)) {
                window.focus(target, cx);
            }
        } else if window.focused(cx).is_some() {
            window.blur(cx);
        }
        if self.awaiting_render { FocusSync::AwaitingRender } else { FocusSync::Applied }
    }

    /// Call once after registering a new render's complete frame. A callback
    /// whose frame or modal boundary was superseded can never restore old focus.
    pub fn sync_after_render<T: 'static>(&mut self, access: Access<T>, window: &mut Window, cx: &Context<T>) {
        if !self.registry.active() || !window.is_window_active() {
            return;
        }
        let wanted = self.registry.focused_handle().unwrap_or(&self.fallback);
        if !self.awaiting_render && wanted.is_rendered(window) && wanted.is_focused(window) {
            return;
        }
        let stamp = self.stamp();
        // The actual native focus may have moved independently of our logical
        // focus (e.g. GPUI's accessibility Focus on a dialog container).
        // Restoring the same handle must not resurrect its old physical press.
        let actual = self.actual(window, cx);
        self.registry.cancel_displaced_input(stamp, actual.as_ref());
        cx.on_next_frame(window, move |view, window, cx| {
            let focus = access(view);
            if focus.registry.current(stamp) {
                // The native focus may also have changed since this render.
                let actual = focus.actual(window, cx);
                focus.registry.cancel_displaced_input(stamp, actual.as_ref());
                focus.sync_focus(window, cx);
            }
        });
    }
}

fn key(name: &str) -> Key {
    match name {
        "tab" => Key::Tab,
        "enter" => Key::Enter,
        "space" => Key::Space,
        "escape" => Key::Escape,
        _ => Key::Other,
    }
}

fn modifiers(native: gpui::Modifiers) -> Modifiers {
    Modifiers { shift: native.shift, other: native.control || native.platform || native.alt || native.function }
}

fn stop(window: &mut Window, cx: &mut App) {
    window.prevent_default();
    cx.stop_propagation();
}

fn accepts_native_input(window: &Window) -> bool {
    window.is_visible() && window.is_window_active() && !window.has_active_prompt()
}

/// Shared delivery for root keyboard capture and native pointer/assistive
/// controls, including plugin presentations. False means no admitted action
/// or focus transfer survived the native/host lifecycle.
pub(crate) fn deliver<T: 'static>(
    view: &mut T,
    access: Access<T>,
    route: Route,
    previous: Option<FocusId>,
    dispatch: &Dispatch<T>,
    window: &mut Window,
    cx: &mut Context<T>,
) -> bool {
    if !accepts_native_input(window) {
        access(view).cancel();
        return false;
    }
    let event_stamp = access(view).stamp();
    // Only this delivery may move focus for its own new activation. A nested
    // sync_focus from FocusChanged cannot inherit the ticket.
    let initiating = if let Route::Activate(ticket) = route { Some(ticket) } else { None };
    access(view).sync_with_activation(initiating, window, cx);
    let focused = access(view).focused();
    if previous != focused {
        dispatch(view, HostIntent::FocusChanged(focused), window, cx);
    }
    // FocusChanged is a real host callback. It can retire a panel, cancel
    // a press, change scope or reset the entire native owner. Do not turn
    // the one-shot ticket into a bare FocusId before that lifecycle step.
    let current =
        accepts_native_input(window) && access(view).registry.current(event_stamp) && access(view).focused() == focused;
    let physically_focused = focused.is_some_and(|id| access(view).native_control_focused(event_stamp, id, window));
    let intent = if current {
        match route {
            Route::Activate(ticket) => {
                let actual = access(view).actual(window, cx).filter(|_| physically_focused);
                access(view).registry.redeem_observed(ticket, actual.as_ref()).map(HostIntent::Activate)
            }
            Route::Dismiss(owner) => Some(HostIntent::Dismiss(owner)),
            // A focus transfer may change document/command readiness after
            // the host classified this shortcut. Require a fresh press rather
            // than reusing the pre-transition policy on a new owner.
            Route::Shortcut(scope) if previous == focused && physically_focused => Some(HostIntent::Shortcut(scope)),
            Route::Consume | Route::Owner(_) | Route::Focus(_) | Route::Shortcut(_) => None,
        }
    } else {
        None
    };
    let delivered = if let Some(intent) = intent {
        dispatch(view, intent, window, cx);
        true
    } else {
        current && matches!(route, Route::Focus(Some(id)) if focused == Some(id) && physically_focused)
    };
    cx.notify();
    delivered
}

/// Install exactly once on the active scope root. GPUI processes keymap actions
/// before raw capture: do not register competing global/native Tab/Enter/Space
/// or document actions. The host supplies its already-classified key policy.
pub fn capture_keys<T: 'static, E: gpui::InteractiveElement>(
    root: E,
    stamp: EventStamp,
    access: Access<T>,
    policy: fn(&T, &KeyDownEvent) -> KeyPolicy,
    local_key: LocalKey<T>,
    dispatch: Dispatch<T>,
    cx: &Context<T>,
) -> E {
    let down_dispatch = Rc::clone(&dispatch);
    root.capture_key_down(cx.listener(move |view, event, window, cx| {
        if !access(view).registry.current(stamp) {
            stop(window, cx);
            return;
        }
        let input_policy = policy(view, event);
        let before = access(view).focused();
        let was_visible = before.and_then(|id| access(view).binding(id)).is_some_and(|b| b.focus_visible);
        let route = access(view).key_down(stamp, event, input_policy, window, cx);
        if let Route::Owner(id) = route {
            let Some(guard) = access(view).registry.local_guard(stamp, id) else {
                stop(window, cx);
                return;
            };
            if access(view).binding(id).is_some_and(|b| b.focus_visible != was_visible) {
                cx.notify();
            }
            if before != Some(id) {
                down_dispatch(view, HostIntent::FocusChanged(Some(id)), window, cx);
            }
            // FocusChanged may synchronously replace or cancel the local
            // event, even when its semantic ID/frame is unchanged. Preserve
            // legitimate native text/IME events without a logical key name.
            if !access(view).registry.current_local(guard) || !access(view).native_control_focused(stamp, id, window) {
                stop(window, cx);
                if access(view).registry.current_local(guard) {
                    access(view).cancel();
                }
                if accepts_native_input(window) {
                    access(view).sync_focus(window, cx);
                }
                cx.notify();
                return;
            }
            let handled = local_key(view, id, event, window, cx);
            if handled
                || !access(view).registry.current_local(guard)
                || !access(view).native_control_focused(stamp, id, window)
            {
                stop(window, cx);
                if access(view).registry.current_local(guard) && !access(view).native_control_focused(stamp, id, window)
                {
                    access(view).cancel();
                }
                let focused = access(view).focused();
                if focused != Some(id) {
                    down_dispatch(view, HostIntent::FocusChanged(focused), window, cx);
                }
                if accepts_native_input(window) {
                    access(view).sync_focus(window, cx);
                }
                cx.notify();
            }
        } else {
            stop(window, cx);
            deliver(view, access, route, before, &down_dispatch, window, cx);
        }
    }))
    .capture_key_up(cx.listener(move |view, event, window, cx| {
        if !access(view).registry.current(stamp) {
            stop(window, cx);
            return;
        }
        let before = access(view).focused();
        let route = access(view).key_up(stamp, event, window, cx);
        if route.consumed() {
            stop(window, cx);
            deliver(view, access, route, before, &dispatch, window, cx);
        }
    }))
    .on_modifiers_changed(cx.listener(move |view, _, _, _| access(view).cancel()))
}

#[derive(Clone, Copy, Debug)]
pub struct FocusColours {
    pub normal_edge: u32,
    pub focused_edge: u32,
}

/// Decorate actual native elements from an admitted visible binding. The caller
/// supplies the precise role/selected state and localized content, including a
/// meaningful disabled description where needed. Div has no disabled ARIA
/// setter in GPUI 0.3.0; no handle or action is installed for disabled rows.
pub struct Presentation<'a> {
    pub role: NativeRole,
    pub selected: Option<bool>,
    pub disabled_description: Option<&'a str>,
    pub colours: FocusColours,
}

pub fn control<T: 'static>(
    base: Div,
    binding: &Binding<FocusHandle>,
    presentation: Presentation<'_>,
    access: Access<T>,
    dispatch: Dispatch<T>,
    cx: &Context<T>,
) -> Stateful<Div> {
    control_with_element_id(base, binding, binding.native_element_id(), presentation, access, dispatch, cx)
}

/// The existing mounted-panel bridge supplies its exact action publication.
/// No change to author identity, native focus or activation redemption.
pub(crate) fn published_control<T: 'static>(
    base: Div,
    binding: &Binding<FocusHandle>,
    publication: NonZeroU64,
    presentation: Presentation<'_>,
    access: Access<T>,
    dispatch: Dispatch<T>,
    cx: &Context<T>,
) -> Stateful<Div> {
    control_with_element_id(
        base,
        binding,
        binding.published_element_id(publication),
        presentation,
        access,
        dispatch,
        cx,
    )
}

fn control_with_element_id<T: 'static>(
    base: Div,
    binding: &Binding<FocusHandle>,
    element_id: String,
    presentation: Presentation<'_>,
    access: Access<T>,
    dispatch: Dispatch<T>,
    cx: &Context<T>,
) -> Stateful<Div> {
    let Presentation { role, selected, disabled_description, colours } = presentation;
    let mut element = base
        .id(element_id)
        .role(role)
        .accessibility_id(binding.stable_id())
        .aria_label(binding.control.label.clone())
        .border_1()
        .border_color(rgb(if binding.focus_visible { colours.focused_edge } else { colours.normal_edge }));
    if let Some(selected) = selected {
        element = element.aria_selected(selected);
    }
    let Some(handle) = binding.handle.as_ref() else {
        if let Some(description) = disabled_description {
            element = element.aria_description(description.to_owned());
        }
        return element;
    };
    let id = binding.control.id;
    let stamp = binding.stamp;
    let weak = cx.weak_entity();
    let focus_dispatch = Rc::clone(&dispatch);
    element = element.track_focus(handle).on_a11y_action(AccessibleAction::Focus, move |_, window, app| {
        let _ = weak.update(app, |view, cx| {
            if !access(view).native_control_ready(stamp, id, window) {
                return;
            }
            let before = access(view).focused();
            let route = access(view).request_focus(stamp, id, Origin::Assistive);
            if matches!(route, Route::Focus(_)) {
                deliver(view, access, route, before, &focus_dispatch, window, cx);
            }
        });
    });
    if binding.control.role.activates() {
        let pointer_dispatch = Rc::clone(&dispatch);
        let weak = cx.weak_entity();
        element = element
            .on_click(cx.listener(move |view, event: &ClickEvent, window, cx| {
                // GPUI itself promotes plain Enter/Space to ClickEvent on key-up.
                // The root capture's one-shot ticket already represents that press.
                if matches!(event, ClickEvent::Mouse(_) | ClickEvent::Touch(_))
                    && access(view).native_control_ready(stamp, id, window)
                {
                    let before = access(view).focused();
                    let route = access(view).pointer_or_assistive(stamp, id, Origin::Pointer);
                    deliver(view, access, route, before, &pointer_dispatch, window, cx);
                }
                stop(window, cx);
            }))
            .on_a11y_action(AccessibleAction::Click, move |_, window, app| {
                let _ = weak.update(app, |view, cx| {
                    if !access(view).native_control_ready(stamp, id, window) {
                        return;
                    }
                    let before = access(view).focused();
                    let route = access(view).pointer_or_assistive(stamp, id, Origin::Assistive);
                    deliver(view, access, route, before, &dispatch, window, cx);
                });
            });
    }
    element
}

/// Retained by a concrete scrollable list, not by an input handler. Build
/// each list's exact direct children first in semantic order, then call
/// mounted during that same current render and attach the returned handle.
/// This works for both horizontal and vertical GPUI scroll containers.
/// Descendants inside a grouped child need their own measured reveal route.
#[derive(Debug, Default)]
pub struct DirectListReveal {
    state: DirectRevealState,
    scroll: ScrollHandle,
}

impl DirectListReveal {
    /// Include disabled children and decorative children (None) so the
    /// calculated index equals GPUI's real direct child index. The two
    /// generation values are the host's actual layout/geometry revisions,
    /// advanced on measured or content-size changes, not every repaint.
    pub fn mounted(
        &mut self,
        focus: &NativeFocus,
        children: &[Option<FocusId>],
        layout_geometry: [u64; 2],
    ) -> ScrollHandle {
        let focused = focus.focused().filter(|&id| {
            focus.registry.current(focus.stamp()) && focus.binding(id).is_some_and(|b| b.handle.is_some())
        });
        let plan = self.state.update(children, focused, layout_geometry);
        if plan.replace_handle {
            // ScrollHandle has no public clear-active-item API. Isolate the
            // obsolete queue and ongoing scroll state in the old handle.
            // Preserve a valid position for the same mounted list; GPUI
            // clamps this offset against the new bounds during prepaint.
            let offset = self.scroll.offset();
            self.scroll = ScrollHandle::new();
            if [offset.x, offset.y].into_iter().all(|p| {
                let value = f32::from(p);
                value.is_finite() && value <= 0.0
            }) {
                self.scroll.set_offset(offset);
            }
        }
        if let Some(index) = plan.item {
            self.scroll.scroll_to_item(index);
        }
        self.scroll.clone()
    }

    /// Call when the list is absent, covered or replaced by another owner.
    /// Old native callbacks can retain only the old, detached ScrollHandle;
    /// neither queued index nor offset enters the next mount.
    pub fn unmount(&mut self) {
        if self.state.unmount() {
            self.scroll = ScrollHandle::new();
        }
    }
}

/// Active modal root: host renders only the modal's actual content in the
/// accessibility tree, not the visually covered original interactive tree.
pub fn modal_surface(owner: OwnerEpoch, label: String, focus: &NativeFocus) -> Stateful<Div> {
    let identity = format!("focus-modal-{}", owner.0);
    div()
        .id(focus.stamp().native_element_id(&identity))
        .accessibility_id(identity)
        .role(NativeRole::Dialog)
        .aria_label(label)
        .size_full()
        .occlude()
        .track_focus(focus.fallback_handle())
}

pub fn workspace_scroll(handle: &ScrollHandle, owner: OwnerEpoch, label: String) -> Stateful<Div> {
    let id = format!("workspace-scroll-{}", owner.0);
    div()
        .id(id.clone())
        .accessibility_id(id)
        .role(NativeRole::ListBox)
        .aria_label(label)
        .overflow_y_scroll()
        .track_scroll(handle)
}

/// After any Tab, arrow, pointer or assistive focus transfer, synchronize the
/// chooser's *cursor*, not its active preset/feature, and reveal the actual row.
pub fn reveal_workspace_focus(
    focus: &NativeFocus,
    owner: OwnerEpoch,
    chooser: &mut WorkspaceChooser,
    scroll: &ScrollHandle,
) {
    if focus.scope() != Scope::Modal(owner) {
        return;
    }
    let Some(id) = focus.focused() else { return };
    if let Some((index, choice)) =
        chooser.choices().into_iter().enumerate().find(|(_, choice)| workspace_choice_id(owner, *choice) == id)
    {
        chooser.cursor = Some(choice);
        scroll.scroll_to_item(index);
    }
}

/// Local chooser arrow navigation. The existing chooser controls availability;
/// skip disabled focus targets and do not execute or persist on arrow movement.
pub fn step_workspace_focus(
    focus: &mut NativeFocus,
    owner: OwnerEpoch,
    chooser: &mut WorkspaceChooser,
    backwards: bool,
    scroll: &ScrollHandle,
) -> bool {
    if focus.scope() != Scope::Modal(owner) {
        return false;
    }
    let choices = chooser.choices();
    let count = choices.len();
    if count == 0 {
        return false;
    }
    // The chooser's existing step function uses fixed catalog order.
    let mut candidate = *chooser;
    if let Some(choice) =
        choices.into_iter().find(|choice| focus.focused() == Some(workspace_choice_id(owner, *choice)))
    {
        candidate.cursor = Some(choice);
    }
    for _ in 0..count {
        candidate.step(backwards);
        if let Some(choice) = candidate.cursor {
            let id = workspace_choice_id(owner, choice);
            if focus.binding(id).is_some_and(|binding| binding.handle.is_some()) {
                let route = focus.request_focus(focus.stamp(), id, Origin::Keyboard);
                if matches!(route, Route::Focus(_)) {
                    reveal_workspace_focus(focus, owner, chooser, scroll);
                    return true;
                }
            }
        }
    }
    false
}

#[cfg(test)]
mod connected_focus_contract;
#[cfg(test)]
mod focus_editor_integration;
#[cfg(test)]
mod panel_focus_integration;

// Same exact private registry for shell tests; no production export.
#[cfg(test)]
pub(crate) mod test_registry {
    pub(crate) use super::state::{DirectRevealState, Registry, Route};
}
