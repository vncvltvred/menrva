//! Model-driven native handle admission, parameterized for renderer-free verification.

use crate::focus_accessibility::{
    Control, Decision, EventStamp, FocusId, FocusModel, FrameError, Key, KeyDown, Modifiers, Origin, OwnerEpoch, Scope,
    ShortcutScope,
};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct ActivationTicket {
    id: FocusId,
    stamp: EventStamp,
    sequence: u64,
}

/// Continuation of one already-admitted local native event while its host
/// FocusChanged notification runs. Not a command/activation receipt.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LocalGuard {
    id: FocusId,
    stamp: EventStamp,
    sequence: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Route {
    Consume,
    Owner(FocusId),
    Focus(Option<FocusId>),
    Activate(ActivationTicket),
    Dismiss(OwnerEpoch),
    Shortcut(ShortcutScope),
}

impl Route {
    pub fn consumed(self) -> bool {
        !matches!(self, Self::Owner(_))
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum RegistryError {
    Frame(FrameError),
    AliasedHandle(FocusId),
}

#[derive(Clone, Debug)]
pub struct Binding<H> {
    pub control: Control,
    pub stamp: EventStamp,
    pub handle: Option<H>,
    pub focus_visible: bool,
}

impl<H> Binding<H> {
    pub fn stable_id(&self) -> String {
        format!("focus-{}-{}", self.control.id.owner.0, self.control.id.control)
    }

    /// Keep author identity stable; only the internal GPUI node is scoped
    /// to the current routing boundary. A delayed platform action naming a
    /// covered/replaced node must not name a newly exposed listener.
    pub(super) fn native_element_id(&self) -> String {
        self.stamp.native_element_id(&self.stable_id())
    }

    /// A mounted activation's exact action bank can be replaced while the
    /// semantic FocusId, author ID and physical FocusHandle remain stable.
    /// Only activation controls follow that publication; local composites
    /// and text editors retain their own state/geometry ownership.
    pub(crate) fn published_element_id(&self, publication: std::num::NonZeroU64) -> String {
        let id = self.native_element_id();
        if self.control.role.activates() { format!("{id}-publication-{publication}") } else { id }
    }
}

/// A reveal request belongs to the direct child roster of one actual render,
/// not a numeric row index captured by a prior input handler. This state
/// carries no native handles and performs no focus or action admission.
#[derive(Debug, Default)]
pub(crate) struct DirectRevealState {
    children: Option<Vec<Option<FocusId>>>,
    focused: Option<FocusId>,
    layout_geometry: [u64; 2],
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct DirectRevealPlan {
    pub(crate) replace_handle: bool,
    pub(crate) item: Option<usize>,
}

impl DirectRevealState {
    pub(super) fn mounted(&self) -> bool {
        self.children.is_some()
    }

    pub(crate) fn update(
        &mut self,
        children: &[Option<FocusId>],
        focused: Option<FocusId>,
        layout_geometry: [u64; 2],
    ) -> DirectRevealPlan {
        let roster_changed = self.children.as_deref() != Some(children);
        // All actual direct children participate in indexing, even disabled or
        // non-focusable ones. An aliased semantic ID is never a reveal target.
        let mut identities = BTreeSet::new();
        let unique = children.iter().flatten().all(|id| identities.insert(*id));
        let item = focused.filter(|_| unique).and_then(|id| children.iter().position(|child| *child == Some(id)));
        let next = item.and(focused);
        let target_changed = self.focused != next;
        let changed = roster_changed || target_changed || self.layout_geometry != layout_geometry;
        // GPUI retains an invalid requested active-item index until a later
        // prepaint. Replacing its handle discards such a queue on roster
        // changes, or if a formerly focused list has no new reveal target.
        let replace_handle = self.mounted() && (roster_changed || (self.focused.is_some() && next.is_none()));
        if roster_changed {
            self.children = Some(children.to_vec());
        }
        self.focused = next;
        self.layout_geometry = layout_geometry;
        DirectRevealPlan { replace_handle, item: if changed { item } else { None } }
    }

    pub(crate) fn unmount(&mut self) -> bool {
        if !self.mounted() {
            return false;
        }
        *self = Self::default();
        true
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PressRoute {
    Local,
    Shortcut(ShortcutScope),
}

#[derive(Debug)]
pub struct Registry<H> {
    model: FocusModel,
    controls: BTreeMap<FocusId, Control>,
    handles: BTreeMap<FocusId, H>,
    active: bool,
    suspended: bool,
    sequence: u64,
    ticket: Option<ActivationTicket>,
    local: Option<LocalGuard>,
    initial_focus: Option<(OwnerEpoch, FocusId)>,
    // Track admitted logical presses to keep physical repeats/releases within
    // the same owner. GPUI's key is not a hardware scan code; the text and
    // canvas adapters retain their source-specific physical identity.
    pressed: BTreeMap<String, (FocusId, PressRoute)>,
}

impl<H> Default for Registry<H> {
    fn default() -> Self {
        Self {
            model: FocusModel::default(),
            controls: BTreeMap::new(),
            handles: BTreeMap::new(),
            active: true,
            suspended: false,
            sequence: 0,
            ticket: None,
            local: None,
            initial_focus: None,
            pressed: BTreeMap::new(),
        }
    }
}

impl<H: Clone + Eq> Registry<H> {
    pub fn stamp(&self) -> EventStamp {
        self.model.stamp()
    }

    pub fn scope(&self) -> Scope {
        self.model.scope()
    }

    pub fn focused(&self) -> Option<FocusId> {
        if self.suspended { None } else { self.model.focused() }
    }

    pub fn active(&self) -> bool {
        self.active
    }

    pub fn current(&self, stamp: EventStamp) -> bool {
        self.active && !self.suspended && self.stamp() == stamp
    }

    /// Immediately capture this event's local continuation, including IME
    /// events whose logical key is empty or not kept in the bounded press map.
    pub fn local_guard(&self, stamp: EventStamp, id: FocusId) -> Option<LocalGuard> {
        self.local.filter(|guard| guard.id == id && guard.stamp == stamp && self.current_local(*guard))
    }

    /// A root local handler can run only while the exact admitted event and
    /// its owner survive the intervening host callback. A cancellation may
    /// keep both the FocusId and EventStamp unchanged.
    pub fn current_local(&self, guard: LocalGuard) -> bool {
        self.local == Some(guard) && self.current(guard.stamp) && self.focused() == Some(guard.id)
    }

    pub fn binding(&self, id: FocusId) -> Option<Binding<H>> {
        if self.suspended {
            return None;
        }
        let control = self.controls.get(&id)?;
        if control.scope != self.scope() || !control.visible {
            return None;
        }
        Some(Binding {
            control: control.clone(),
            stamp: self.stamp(),
            handle: self.handles.get(&id).cloned(),
            focus_visible: self.model.focus_visible(id),
        })
    }

    pub fn focused_handle(&self) -> Option<&H> {
        let id = self.focused()?;
        self.handles.get(&id)
    }

    /// Handles survive localization, ordering and a temporary modal cover; not
    /// destruction, disablement, a scope/role change, or ownership replacement.
    /// Reject malformed/aliased registries without publishing their callbacks.
    pub fn replace_frame(
        &mut self,
        frame: u64,
        controls: Vec<Control>,
        mut make_handle: impl FnMut(&Control) -> H,
    ) -> Result<Route, RegistryError> {
        if frame <= self.model.frame() {
            return Err(RegistryError::Frame(FrameError::Stale));
        }
        let mut ids = BTreeSet::new();
        let mut next_handles = BTreeMap::new();
        for control in &controls {
            if !ids.insert(control.id) {
                self.suspend();
                return Err(RegistryError::Frame(FrameError::DuplicateIdentity(control.id)));
            }
            if control.label.trim().is_empty() || control.label_key.trim().is_empty() {
                self.suspend();
                return Err(RegistryError::Frame(FrameError::MissingLabel(control.id)));
            }
            if control.visible && control.enabled {
                let previous = self.controls.get(&control.id);
                let reusable = previous.is_some_and(|old| old.role == control.role && old.scope == control.scope);
                let handle = if reusable { self.handles.get(&control.id).cloned() } else { None }
                    .unwrap_or_else(|| make_handle(control));
                if next_handles.values().any(|other| other == &handle) {
                    self.suspend();
                    return Err(RegistryError::AliasedHandle(control.id));
                }
                next_handles.insert(control.id, handle);
            }
        }
        let previous_target = self.focused();
        let previous_handle = self.focused_handle().cloned();
        let decision = self.model.replace_controls(frame, controls.clone()).map_err(RegistryError::Frame)?;
        self.handles = next_handles;
        self.controls = controls.into_iter().map(|c| (c.id, c)).collect();
        self.suspended = false;
        self.ticket = None;
        self.local = None;
        if previous_target != self.focused() || previous_handle.as_ref() != self.focused_handle() {
            self.pressed.clear();
        }
        // A modal may open before its subtree mounts. Install its logical
        // initial target on the first complete frame, including while inactive,
        // so the host cursor and later native restoration agree. Never retry
        // a target that was unavailable on that first frame.
        if let Some((owner, id)) = self.initial_focus.take()
            && self.scope() == Scope::Modal(owner)
            && self.binding(id).is_some_and(|b| b.handle.is_some())
        {
            let initial = self.model.mount_modal_initial(self.stamp(), owner, id);
            if matches!(initial, Decision::Focus(_)) {
                return Ok(self.route(initial));
            }
        }
        Ok(self.route(decision))
    }

    fn suspend(&mut self) {
        self.suspended = true;
        self.cancel();
    }

    pub fn cancel(&mut self) {
        self.ticket = None;
        self.local = None;
        self.pressed.clear();
        self.model.cancel_activation();
    }

    pub fn set_active(&mut self, active: bool) {
        if self.active != active {
            self.active = active;
            self.cancel();
            self.model.set_window_active(active);
        }
    }

    pub fn open_modal(&mut self, stamp: EventStamp, owner: OwnerEpoch, initial: Option<FocusId>) -> Route {
        if !self.current(stamp) {
            return Route::Consume;
        }
        let decision = self.model.open_modal(owner, initial);
        if matches!(decision, Decision::Focus(_)) {
            self.cancel();
            self.initial_focus = initial.filter(|id| !self.controls.contains_key(id)).map(|id| (owner, id));
        }
        self.route(decision)
    }

    pub fn close_modal(&mut self, stamp: EventStamp, owner: OwnerEpoch) -> Route {
        if !self.current(stamp) {
            return Route::Consume;
        }
        let decision = self.model.close_modal(owner);
        if matches!(decision, Decision::Focus(_)) {
            self.cancel();
            self.initial_focus = None;
        }
        self.route(decision)
    }

    pub fn request_focus(&mut self, stamp: EventStamp, id: FocusId, origin: Origin) -> Route {
        if !self.current(stamp) || self.binding(id).is_none_or(|b| b.handle.is_none()) {
            return Route::Consume;
        }
        let before = self.focused();
        let decision = self.model.request_focus(stamp, id, origin);
        if before != self.focused() || origin == Origin::Pointer {
            self.pressed.clear();
            self.ticket = None;
            self.local = None;
        }
        self.route(decision)
    }

    /// Observe a native handle only if it is admitted by the current scope and
    /// registry. None means the native active-scope fallback or an actual blur.
    /// Unknown/covered handles are never allowed to originate keyboard routing.
    pub fn observe(&mut self, stamp: EventStamp, actual: Option<&H>, origin: Origin) -> bool {
        if !self.current(stamp) {
            return false;
        }
        if self.focused_handle() == actual {
            return true;
        }
        let target = actual.and_then(|handle| {
            self.handles.iter().find_map(|(id, h)| {
                (h == handle && self.binding(*id).is_some_and(|b| b.handle.is_some())).then_some(*id)
            })
        });
        if let Some(id) = target {
            matches!(self.request_focus(stamp, id, origin), Route::Focus(Some(target)) if target == id)
        } else {
            self.cancel();
            false
        }
    }

    pub fn pointer_or_assistive(&mut self, stamp: EventStamp, id: FocusId, origin: Origin) -> Route {
        if !self.current(stamp) || self.binding(id).is_none_or(|b| b.handle.is_none()) {
            return Route::Consume;
        }
        self.cancel();
        let decision = self.model.activate(stamp, id, origin);
        self.route(decision)
    }

    /// Called only for a physical focus change. A fresh activation may take
    /// focus once, before the host callback. A stale ticket cannot move focus
    /// or disturb a successor. Plain restoration breaks all pending input.
    pub(super) fn begin_native_transfer(&mut self, initiating: Option<ActivationTicket>) -> bool {
        if let Some(ticket) = initiating {
            return self.ticket == Some(ticket) && self.current(ticket.stamp) && self.focused() == Some(ticket.id);
        }
        self.cancel();
        true
    }

    /// Native deferred restoration is not an input event. If a rendered
    /// control has lost actual focus, cancel its press/ticket *before*
    /// restoring the same logical target. Do not adopt an unknown handle or
    /// let a superseded render revoke a newer owner's press.
    pub(super) fn cancel_displaced_input(&mut self, stamp: EventStamp, actual: Option<&H>) {
        if self.current(stamp) && self.focused_handle() != actual {
            self.cancel();
        }
    }

    /// Reject an event without letting a stale render cancel its successor.
    pub(super) fn reject_native_input(&mut self, stamp: EventStamp) -> Route {
        if self.current(stamp) {
            self.cancel();
        }
        Route::Consume
    }

    /// A fresh Tab from the actual rendered scope fallback enters the scope.
    /// A genuinely empty modal also retains its existing Escape dismissal.
    /// Neither is a control's key press; never admit activation, shortcut,
    /// IME input, or a retained held press.
    pub(super) fn key_from_fallback(&mut self, stamp: EventStamp, event: KeyDown) -> Route {
        if !self.current(stamp) {
            return Route::Consume;
        }
        self.cancel();
        if event.modifiers.other || event.held || event.composing || event.shortcut.is_some() {
            return Route::Consume;
        }
        let decision = match event.key {
            Key::Tab => self.model.enter_from_fallback(stamp, event.modifiers.shift),
            Key::Escape
                if !event.modifiers.shift && self.focused().is_none() && matches!(self.scope(), Scope::Modal(_)) =>
            {
                self.model.key_down(event, false)
            }
            _ => return Route::Consume,
        };
        self.route(decision)
    }

    /// This router never classifies tool/app bindings itself. Only the supplied
    /// typed policy can produce a Shortcut outcome; the host's dispatcher rechecks it.
    pub fn key_down(
        &mut self,
        stamp: EventStamp,
        actual: Option<&H>,
        logical_key: &str,
        event: KeyDown,
        document_ready: bool,
    ) -> Route {
        // None is not evidence that the actual scope fallback owns input.
        // Only the explicitly identified rendered fallback can enter that route.
        if actual.is_none() {
            return self.reject_native_input(stamp);
        }
        if !self.observe(stamp, actual, Origin::Programmatic) {
            return Route::Consume;
        }
        self.ticket = None;
        self.local = None;
        let before = self.focused();
        if !event.held {
            self.pressed.remove(logical_key);
        }
        if event.held && event.key != Key::Tab && self.pressed.get(logical_key).map(|(id, _)| *id) != before {
            return Route::Consume;
        }
        let decision = self.model.key_down(event, document_ready);
        let admitted_route = match decision {
            Decision::Owner(_) => Some(PressRoute::Local),
            Decision::Shortcut(scope) => Some(PressRoute::Shortcut(scope)),
            _ => None,
        };
        if event.held
            && event.key != Key::Tab
            && admitted_route.is_some()
            && self.pressed.get(logical_key).map(|(_, route)| *route) != admitted_route
        {
            return Route::Consume;
        }
        if before != self.focused() {
            self.pressed.clear();
        }
        // Preserve a key's original ownership across repeats; Tab explicitly
        // traverses owners. Bounded storage for a malformed synthetic feed.
        if !event.held
            && let (Some(id), Some(admitted_route)) = (before, admitted_route)
            && before == self.focused()
            && self.pressed.len() < 256
            && !logical_key.is_empty()
        {
            self.pressed.insert(logical_key.to_owned(), (id, admitted_route));
        }
        self.route(decision)
    }

    pub fn key_up(
        &mut self,
        stamp: EventStamp,
        actual: Option<&H>,
        logical_key: &str,
        key: Key,
        modifiers: Modifiers,
    ) -> Route {
        // None is not evidence that the actual scope fallback owns input.
        // Only the explicitly identified rendered fallback can enter that route.
        if actual.is_none() {
            return self.reject_native_input(stamp);
        }
        if !self.observe(stamp, actual, Origin::Programmatic) {
            return Route::Consume;
        }
        self.ticket = None;
        self.local = None;
        let pressed = self.pressed.remove(logical_key);
        let decision = self.model.key_up(key, modifiers);
        if key == Key::Other
            && matches!(decision, Decision::Handled)
            && let Some((owner, PressRoute::Local)) = pressed
            && self.focused() == Some(owner)
        {
            return self.route(Decision::Owner(owner));
        }
        self.route(decision)
    }

    fn route(&mut self, decision: Decision) -> Route {
        match decision {
            Decision::Handled => Route::Consume,
            Decision::Owner(id) => {
                let Some(sequence) = self.sequence.checked_add(1) else { return Route::Consume };
                self.sequence = sequence;
                self.local = Some(LocalGuard { id, stamp: self.stamp(), sequence });
                Route::Owner(id)
            }
            Decision::Focus(id) => Route::Focus(id),
            Decision::Dismiss(owner) => Route::Dismiss(owner),
            Decision::Shortcut(scope) => Route::Shortcut(scope),
            Decision::Activate(id) => {
                let Some(sequence) = self.sequence.checked_add(1) else {
                    return Route::Consume;
                };
                self.sequence = sequence;
                let ticket = ActivationTicket { id, stamp: self.stamp(), sequence };
                self.ticket = Some(ticket);
                Route::Activate(ticket)
            }
        }
    }

    /// A host focus notification can change the physical handle without
    /// updating the semantic registry. Native delivery must retain the
    /// original ticket until after that callback and verify the real handle.
    pub fn redeem_observed(&mut self, ticket: ActivationTicket, actual: Option<&H>) -> Option<FocusId> {
        if actual.is_none() || self.focused_handle() != actual {
            // Consume only this exact obsolete receipt, not a newer event
            // installed by a reentrant host callback.
            if self.ticket == Some(ticket) {
                self.ticket = None;
            }
            return None;
        }
        self.redeem(ticket)
    }

    /// Redeem once before returning a real action intent. GPUI keyboard-generated
    /// ClickEvent must never generate another ticket: the model's admitted key-up
    /// owns it. A rerender, focus or modal/window transfer invalidates the ticket.
    pub fn redeem(&mut self, ticket: ActivationTicket) -> Option<FocusId> {
        if self.ticket != Some(ticket)
            || !self.current(ticket.stamp)
            || self.focused() != Some(ticket.id)
            || self
                .binding(ticket.id)
                .is_none_or(|binding| binding.handle.is_none() || !binding.control.role.activates())
        {
            return None;
        }
        self.ticket = None;
        Some(ticket.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::focus_accessibility::{Role, Shortcut, ShortcutScope};
    use std::num::NonZeroU64;

    const WORK: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN);
    const MODAL: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN.saturating_add(1));
    const INNER: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN.saturating_add(2));
    const NEW: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN.saturating_add(3));
    const FIRST: FocusId = FocusId { owner: WORK, control: 1 };
    const CANVAS: FocusId = FocusId { owner: WORK, control: 2 };
    const SEARCH: FocusId = FocusId { owner: MODAL, control: 1 };
    const APPLY: FocusId = FocusId { owner: MODAL, control: 2 };
    const CONFIRM: FocusId = FocusId { owner: INNER, control: 1 };

    fn node(id: FocusId, scope: Scope, role: Role, label: &'static str) -> Control {
        Control {
            id,
            scope,
            role,
            label_key: label,
            label: label.into(),
            tab_order: u32::try_from(id.control).unwrap_or(100),
            visible: true,
            enabled: true,
        }
    }

    fn nodes() -> Vec<Control> {
        vec![
            node(FIRST, Scope::Workspace, Role::Button, "Open"),
            node(CANVAS, Scope::Workspace, Role::Canvas, "Canvas"),
            node(SEARCH, Scope::Modal(MODAL), Role::TextField, "Search"),
            node(APPLY, Scope::Modal(MODAL), Role::Button, "Apply"),
            node(CONFIRM, Scope::Modal(INNER), Role::Button, "Confirm"),
        ]
    }

    fn handle(control: &Control) -> u64 {
        control.id.owner.0.get() * 100 + control.id.control
    }

    fn registry() -> Registry<u64> {
        let mut registry = Registry::default();
        assert_eq!(registry.replace_frame(1, nodes(), handle), Ok(Route::Focus(Some(FIRST))));
        registry
    }

    fn down(key: Key) -> KeyDown {
        KeyDown { key, modifiers: Modifiers::default(), held: false, composing: false, shortcut: None }
    }

    #[test]
    fn stable_handle_and_author_id_survive_rerender_translation_and_order() {
        let mut registry = registry();
        let binding = registry.binding(FIRST);
        assert!(binding.is_some_and(|b| b.handle == Some(101) && b.stable_id() == "focus-1-1"));
        let old_stamp = registry.stamp();
        let mut controls = nodes();
        controls.reverse();
        for c in &mut controls {
            if c.id == FIRST {
                c.label = "開く".into();
            }
        }
        assert_eq!(registry.replace_frame(2, controls, |_| 999), Ok(Route::Focus(Some(FIRST))));
        assert!(registry.binding(FIRST).is_some_and(|b| b.handle == Some(101) && b.control.label == "開く"));
        assert_eq!(registry.pointer_or_assistive(old_stamp, FIRST, Origin::Pointer), Route::Consume);
    }

    #[test]
    fn internal_native_node_retires_at_modal_and_window_boundaries_but_not_repaint() -> Result<(), &'static str> {
        let mut registry = registry();
        let before = registry.binding(FIRST).ok_or("original binding")?;
        let first = before.native_element_id();
        let author = before.stable_id();
        let focus_handle = before.handle;
        let stamp = before.stamp;
        // Preserve native identity, author ID and external focus handle on a
        // normal render (including localized label changes).
        let mut updated = nodes();
        for c in &mut updated {
            if c.id == FIRST {
                c.label = "Open artwork".into();
            }
        }
        assert_eq!(registry.replace_frame(2, updated, handle), Ok(Route::Focus(Some(FIRST))));
        assert!(registry.binding(FIRST).is_some_and(|b| {
            b.native_element_id() == first && b.stable_id() == author && b.handle == focus_handle
        }));

        let open = registry.stamp();
        let lease = registry.pointer_or_assistive(open, FIRST, Origin::Assistive);
        assert!(matches!(lease, Route::Activate(_)));
        assert_eq!(registry.open_modal(open, MODAL, Some(APPLY)), Route::Focus(Some(APPLY)));
        assert!(registry.binding(FIRST).is_none());
        assert_eq!(registry.close_modal(registry.stamp(), MODAL), Route::Focus(Some(FIRST)));
        let returned = registry.binding(FIRST).ok_or("returned binding")?;
        assert_eq!(returned.stable_id(), author);
        assert_eq!(returned.handle, focus_handle);
        assert_ne!(returned.native_element_id(), first);
        assert_eq!(registry.pointer_or_assistive(stamp, FIRST, Origin::Assistive), Route::Consume);
        if let Route::Activate(lease) = lease {
            assert_eq!(registry.redeem(lease), None);
        }

        let before_blur = returned.stamp;
        registry.set_active(false);
        registry.set_active(true);
        let reactivated = registry.binding(FIRST).ok_or("reactivated binding")?;
        assert_eq!(reactivated.stable_id(), author);
        assert_eq!(reactivated.handle, focus_handle);
        assert_ne!(reactivated.native_element_id(), returned.native_element_id());
        assert_ne!(reactivated.native_element_id(), first);
        assert_eq!(registry.pointer_or_assistive(before_blur, FIRST, Origin::Assistive), Route::Consume);
        Ok(())
    }

    #[test]
    fn published_identity_changes_only_activation_controls_not_local_geometry_owner() -> Result<(), &'static str> {
        let mut registry = registry();
        let first = registry.binding(FIRST).ok_or("button binding")?;
        let one = std::num::NonZeroU64::MIN;
        let two = one.saturating_add(1);
        assert_ne!(first.published_element_id(one), first.published_element_id(two));
        assert_eq!(first.stable_id(), "focus-1-1");
        let mut controls = nodes();
        for c in &mut controls {
            if c.id == FIRST {
                c.role = Role::Composite;
            }
        }
        assert_eq!(registry.replace_frame(2, controls, |c| handle(c) + 1000), Ok(Route::Focus(Some(FIRST))));
        let local = registry.binding(FIRST).ok_or("composite binding")?;
        assert_eq!(local.published_element_id(one), local.native_element_id());
        assert_eq!(local.published_element_id(two), local.native_element_id());
        assert_eq!(registry.open_modal(registry.stamp(), MODAL, Some(SEARCH)), Route::Focus(Some(SEARCH)));
        let text = registry.binding(SEARCH).ok_or("text binding")?;
        assert_eq!(text.published_element_id(one), text.published_element_id(two));
        assert_eq!(text.published_element_id(two), text.native_element_id());
        Ok(())
    }

    #[test]
    fn common_modal_container_node_uses_same_boundary_identity_without_changing_author_id() {
        let mut registry = registry();
        assert_eq!(registry.open_modal(registry.stamp(), MODAL, Some(APPLY)), Route::Focus(Some(APPLY)));
        let author = "focus-modal-2";
        let old = registry.stamp().native_element_id(author);
        assert_eq!(registry.replace_frame(2, nodes(), handle), Ok(Route::Focus(Some(APPLY))));
        assert_eq!(registry.stamp().native_element_id(author), old);
        let before_blur = registry.stamp();
        registry.set_active(false);
        registry.set_active(true);
        assert_ne!(registry.stamp().native_element_id(author), old);
        assert_eq!(registry.focused_handle(), Some(&202));
        assert_eq!(registry.key_from_fallback(before_blur, down(Key::Tab)), Route::Consume);
        assert_eq!(registry.pointer_or_assistive(before_blur, APPLY, Origin::Assistive), Route::Consume);
    }

    #[test]
    fn disabled_hidden_and_covered_controls_cannot_install_click_or_focus_handle() {
        let mut registry = registry();
        let mut controls = nodes();
        for c in &mut controls {
            if c.id == FIRST {
                c.enabled = false;
            }
        }
        assert_eq!(registry.replace_frame(2, controls, handle), Ok(Route::Focus(Some(CANVAS))));
        assert!(registry.binding(FIRST).is_some_and(|b| b.handle.is_none() && b.control.label == "Open"));
        assert_eq!(registry.request_focus(registry.stamp(), FIRST, Origin::Assistive), Route::Consume);
        assert_eq!(registry.pointer_or_assistive(registry.stamp(), FIRST, Origin::Pointer), Route::Consume);
        assert_eq!(registry.open_modal(registry.stamp(), MODAL, Some(SEARCH)), Route::Focus(Some(SEARCH)));
        assert!(registry.binding(CANVAS).is_none());
        assert!(!registry.observe(registry.stamp(), Some(&102), Origin::Pointer));
        assert_eq!(registry.focused(), Some(SEARCH));
    }

    #[test]
    fn actual_scope_fallback_tab_enters_first_or_last_enabled_control_without_activating() {
        let mut registry = registry();
        let stamp = registry.stamp();
        assert_eq!(registry.open_modal(stamp, MODAL, Some(APPLY)), Route::Focus(Some(APPLY)));
        let stamp = registry.stamp();
        // No known native control owns the fallback. Ordinary unknown native
        // observations must remain rejected rather than infer a target.
        assert_eq!(registry.key_down(stamp, None, "tab", down(Key::Tab), true), Route::Consume);
        assert_eq!(registry.focused(), Some(APPLY));
        assert_eq!(registry.key_from_fallback(stamp, down(Key::Tab)), Route::Focus(Some(SEARCH)));
        assert!(registry.binding(SEARCH).is_some_and(|b| b.focus_visible));
        let reverse = KeyDown { modifiers: Modifiers { shift: true, other: false }, ..down(Key::Tab) };
        assert_eq!(registry.key_from_fallback(stamp, reverse), Route::Focus(Some(APPLY)));
        assert!(registry.binding(APPLY).is_some_and(|b| b.focus_visible));
        assert!(registry.binding(FIRST).is_none());
        let mut controls = nodes();
        for c in &mut controls {
            if c.id == APPLY {
                c.enabled = false;
            } else if c.id == SEARCH {
                c.visible = false;
            }
        }
        assert_eq!(registry.replace_frame(2, controls, handle), Ok(Route::Focus(None)));
        let stamp = registry.stamp();
        assert_eq!(registry.key_from_fallback(stamp, reverse), Route::Focus(None));
        assert_eq!(registry.focused(), None);
    }

    #[test]
    fn fallback_traversal_revokes_press_and_rejects_old_owners_or_non_tab_input() {
        let mut registry = registry();
        let stamp = registry.stamp();
        assert_eq!(registry.key_down(stamp, Some(&101), "enter", down(Key::Enter), false), Route::Consume);
        assert_eq!(registry.key_from_fallback(stamp, down(Key::Tab)), Route::Focus(Some(FIRST)));
        assert_eq!(registry.key_up(stamp, Some(&101), "enter", Key::Enter, Modifiers::default()), Route::Consume);
        let stale = registry.pointer_or_assistive(stamp, FIRST, Origin::Assistive);
        assert!(matches!(stale, Route::Activate(_)));
        assert_eq!(registry.key_from_fallback(stamp, down(Key::Space)), Route::Consume);
        if let Route::Activate(ticket) = stale {
            assert_eq!(registry.redeem(ticket), None);
        }
        for event in [
            down(Key::Enter),
            down(Key::Escape),
            KeyDown { composing: true, ..down(Key::Tab) },
            KeyDown { held: true, ..down(Key::Tab) },
            KeyDown { modifiers: Modifiers { shift: false, other: true }, ..down(Key::Tab) },
            KeyDown { shortcut: Some(Shortcut { scope: ShortcutScope::App, repeatable: false }), ..down(Key::Tab) },
        ] {
            assert_eq!(registry.key_from_fallback(stamp, event), Route::Consume);
            assert_eq!(registry.focused(), Some(FIRST));
        }
        assert_eq!(registry.open_modal(stamp, MODAL, Some(APPLY)), Route::Focus(Some(APPLY)));
        assert_eq!(registry.key_from_fallback(stamp, down(Key::Tab)), Route::Consume);
        assert_eq!(registry.focused(), Some(APPLY));
        let stamp = registry.stamp();
        registry.set_active(false);
        assert_eq!(registry.key_from_fallback(stamp, down(Key::Tab)), Route::Consume);
        registry.set_active(true);
        assert_eq!(registry.key_from_fallback(stamp, down(Key::Tab)), Route::Consume);
        assert_eq!(registry.focused(), Some(APPLY));
    }

    #[test]
    fn empty_modal_fallback_escape_dismisses_only_its_exact_owner() {
        let mut registry = registry();
        let workspace_stamp = registry.stamp();
        assert_eq!(registry.key_down(workspace_stamp, Some(&101), "enter", down(Key::Enter), false), Route::Consume);
        assert_eq!(registry.open_modal(workspace_stamp, NEW, None), Route::Focus(None));
        let stamp = registry.stamp();
        // Without a physical fallback witness, even an empty modal is inert.
        assert_eq!(registry.key_down(stamp, None, "escape", down(Key::Escape), true), Route::Consume);
        assert_eq!(registry.key_down(stamp, Some(&101), "escape", down(Key::Escape), true), Route::Consume);
        assert_eq!(registry.key_from_fallback(stamp, down(Key::Enter)), Route::Consume);
        assert_eq!(registry.key_from_fallback(stamp, down(Key::Space)), Route::Consume);
        assert_eq!(registry.key_from_fallback(stamp, KeyDown { held: true, ..down(Key::Escape) }), Route::Consume);
        assert_eq!(registry.key_from_fallback(stamp, KeyDown { composing: true, ..down(Key::Escape) }), Route::Consume);
        assert_eq!(
            registry.key_from_fallback(
                stamp,
                KeyDown { modifiers: Modifiers { shift: true, other: false }, ..down(Key::Escape) }
            ),
            Route::Consume
        );
        assert_eq!(registry.key_from_fallback(workspace_stamp, down(Key::Escape)), Route::Consume);
        assert_eq!(registry.key_from_fallback(stamp, down(Key::Escape)), Route::Dismiss(NEW));
        assert_eq!(registry.key_up(stamp, None, "escape", Key::Escape, Modifiers::default()), Route::Consume);
        assert_eq!(registry.close_modal(stamp, NEW), Route::Focus(Some(FIRST)));
        let returned = registry.stamp();
        assert_eq!(registry.key_up(returned, Some(&101), "enter", Key::Enter, Modifiers::default()), Route::Consume);
        assert_eq!(registry.key_from_fallback(stamp, down(Key::Escape)), Route::Consume);
        assert_eq!(registry.pointer_or_assistive(workspace_stamp, FIRST, Origin::Assistive), Route::Consume);
    }

    #[test]
    fn immediate_native_restore_breaks_same_stamp_press_and_local_continuation() -> Result<(), &'static str> {
        let mut registry = registry();
        assert_eq!(registry.open_modal(registry.stamp(), MODAL, Some(APPLY)), Route::Focus(Some(APPLY)));
        let stamp = registry.stamp();
        assert_eq!(registry.key_down(stamp, Some(&202), "enter", down(Key::Enter), false), Route::Consume);
        assert_eq!(registry.request_focus(stamp, APPLY, Origin::Assistive), Route::Focus(Some(APPLY)));
        assert!(registry.begin_native_transfer(None));
        assert_eq!(registry.key_up(stamp, Some(&202), "enter", Key::Enter, Modifiers::default()), Route::Consume);

        assert_eq!(registry.key_down(stamp, Some(&201), "a", down(Key::Other), false), Route::Owner(SEARCH));
        let guard = registry.local_guard(stamp, SEARCH).ok_or("missing text event")?;
        assert!(registry.begin_native_transfer(None));
        assert!(!registry.current_local(guard));
        assert_eq!(registry.key_up(stamp, Some(&201), "a", Key::Other, Modifiers::default()), Route::Consume);
        Ok(())
    }

    #[test]
    fn only_the_initiating_activation_may_transfer_focus() -> Result<(), &'static str> {
        let mut registry = registry();
        let stamp = registry.stamp();
        let Route::Activate(old) = registry.pointer_or_assistive(stamp, FIRST, Origin::Pointer) else {
            return Err("missing pointer ticket");
        };
        let Route::Activate(new) = registry.pointer_or_assistive(stamp, FIRST, Origin::Assistive) else {
            return Err("missing assistive ticket");
        };
        assert!(!registry.begin_native_transfer(Some(old)));
        assert!(registry.begin_native_transfer(Some(new)));
        assert!(registry.begin_native_transfer(None)); // nested restore during host notification
        assert_eq!(registry.redeem_observed(new, Some(&101)), None);
        Ok(())
    }

    #[test]
    fn deferred_native_restoration_cannot_revive_press_after_actual_focus_loss() {
        let mut registry = registry();
        assert_eq!(registry.open_modal(registry.stamp(), MODAL, Some(APPLY)), Route::Focus(Some(APPLY)));
        let stamp = registry.stamp();
        assert_eq!(registry.key_down(stamp, Some(&202), "enter", down(Key::Enter), false), Route::Consume);
        // Like GPUI's default AT Focus on the modal container, the physical
        // target becomes fallback, while the semantic selected row remains.
        assert_eq!(registry.replace_frame(2, nodes(), handle), Ok(Route::Focus(Some(APPLY))));
        let mounted = registry.stamp();
        registry.cancel_displaced_input(mounted, None);
        assert_eq!(registry.focused(), Some(APPLY));
        assert_eq!(registry.focused_handle(), Some(&202));
        // Now even the restored exact handle cannot finish the prior press.
        assert_eq!(registry.key_up(mounted, Some(&202), "enter", Key::Enter, Modifiers::default()), Route::Consume);
        assert_eq!(registry.key_down(mounted, Some(&202), "enter", down(Key::Enter), false), Route::Consume);
        registry.cancel_displaced_input(stamp, None); // superseded render
        registry.cancel_displaced_input(mounted, Some(&202)); // unchanged focus
        let route = registry.key_up(mounted, Some(&202), "enter", Key::Enter, Modifiers::default());
        assert!(matches!(route, Route::Activate(_)));
        if let Route::Activate(ticket) = route {
            assert_eq!(registry.redeem_observed(ticket, Some(&202)), Some(APPLY));
        }
    }

    #[test]
    fn displaced_native_focus_revokes_exact_assistive_ticket_without_adopting_other_handle() {
        let mut registry = registry();
        assert_eq!(registry.open_modal(registry.stamp(), MODAL, Some(APPLY)), Route::Focus(Some(APPLY)));
        let stamp = registry.stamp();
        let route = registry.pointer_or_assistive(stamp, APPLY, Origin::Assistive);
        assert!(matches!(route, Route::Activate(_)));
        // Another real handle (including a covered workspace one) is not
        // permission to adopt it during restoration, and cannot preserve the
        // original ticket even if the expected physical handle returns.
        registry.cancel_displaced_input(stamp, Some(&101));
        assert_eq!(registry.focused(), Some(APPLY));
        if let Route::Activate(ticket) = route {
            assert_eq!(registry.redeem_observed(ticket, Some(&202)), None);
        }
        let route = registry.pointer_or_assistive(stamp, APPLY, Origin::Assistive);
        registry.cancel_displaced_input(stamp, Some(&202)); // no physical loss
        assert!(matches!(route, Route::Activate(_)));
        if let Route::Activate(ticket) = route {
            assert_eq!(registry.redeem_observed(ticket, Some(&202)), Some(APPLY));
        }
    }

    #[test]
    fn rejected_native_release_clears_only_the_current_press_not_its_successor() {
        let mut registry = registry();
        let stamp = registry.stamp();
        assert_eq!(registry.open_modal(stamp, MODAL, Some(SEARCH)), Route::Focus(Some(SEARCH)));
        let stamp = registry.stamp();
        assert_eq!(registry.key_down(stamp, Some(&201), "a", down(Key::Other), false), Route::Owner(SEARCH));
        assert_eq!(registry.key_up(stamp, None, "a", Key::Other, Modifiers::default()), Route::Consume);
        assert_eq!(registry.key_up(stamp, Some(&201), "a", Key::Other, Modifiers::default()), Route::Consume);
        // The native window pause/prompt rejection uses the same exact stamped
        // cancellation path. A stale event must not clear the new press.
        assert_eq!(registry.replace_frame(2, nodes(), handle), Ok(Route::Focus(Some(SEARCH))));
        let current = registry.stamp();
        assert_eq!(registry.key_down(current, Some(&201), "b", down(Key::Other), false), Route::Owner(SEARCH));
        assert_eq!(registry.reject_native_input(stamp), Route::Consume);
        assert_eq!(registry.key_up(current, Some(&201), "b", Key::Other, Modifiers::default()), Route::Owner(SEARCH));
        assert_eq!(registry.key_down(current, Some(&201), "c", down(Key::Other), false), Route::Owner(SEARCH));
        assert_eq!(registry.reject_native_input(current), Route::Consume);
        assert_eq!(registry.key_up(current, Some(&201), "c", Key::Other, Modifiers::default()), Route::Consume);
    }

    #[test]
    fn ticket_is_once_and_synthetic_keyboard_click_cannot_issue_second_ticket() {
        let mut registry = registry();
        let stamp = registry.stamp();
        assert_eq!(registry.key_down(stamp, Some(&101), "enter", down(Key::Enter), false), Route::Consume);
        for _ in 0..20 {
            assert_eq!(
                registry.key_down(stamp, Some(&101), "enter", KeyDown { held: true, ..down(Key::Enter) }, false),
                Route::Consume
            );
        }
        let route = registry.key_up(stamp, Some(&101), "enter", Key::Enter, Modifiers::default());
        if let Route::Activate(ticket) = route {
            assert_eq!(registry.redeem(ticket), Some(FIRST));
            assert_eq!(registry.redeem(ticket), None);
        } else {
            assert_eq!(route, Route::Activate(ActivationTicket { id: FIRST, stamp, sequence: 1 }));
        }
        assert_eq!(registry.pointer_or_assistive(stamp, FIRST, Origin::Keyboard), Route::Consume);
        assert_eq!(registry.key_up(stamp, Some(&101), "enter", Key::Enter, Modifiers::default()), Route::Consume);
    }

    #[test]
    fn ticket_is_revoked_on_native_focus_aba_modal_or_new_render() {
        let mut registry = registry();
        let stamp = registry.stamp();
        let route = registry.pointer_or_assistive(stamp, FIRST, Origin::Assistive);
        assert!(matches!(route, Route::Activate(_)));
        assert!(registry.observe(stamp, Some(&102), Origin::Pointer));
        assert!(registry.observe(stamp, Some(&101), Origin::Pointer));
        if let Route::Activate(ticket) = route {
            assert_eq!(registry.redeem(ticket), None);
        }
        let route = registry.pointer_or_assistive(stamp, FIRST, Origin::Pointer);
        assert_eq!(registry.open_modal(stamp, MODAL, Some(APPLY)), Route::Focus(Some(APPLY)));
        assert_eq!(registry.close_modal(registry.stamp(), MODAL), Route::Focus(Some(FIRST)));
        if let Route::Activate(ticket) = route {
            assert_eq!(registry.redeem(ticket), None);
        }
        let route = registry.pointer_or_assistive(registry.stamp(), FIRST, Origin::Assistive);
        assert_eq!(registry.replace_frame(2, nodes(), handle), Ok(Route::Focus(Some(FIRST))));
        if let Route::Activate(ticket) = route {
            assert_eq!(registry.redeem(ticket), None);
        }
    }

    #[test]
    fn old_callback_cannot_activate_or_focus_after_window_roundtrip() {
        let mut registry = registry();
        let stamp = registry.stamp();
        registry.set_active(false);
        assert_eq!(registry.pointer_or_assistive(stamp, FIRST, Origin::Assistive), Route::Consume);
        registry.set_active(true);
        assert_eq!(registry.request_focus(stamp, CANVAS, Origin::Pointer), Route::Consume);
        assert_eq!(registry.key_down(stamp, Some(&101), "enter", down(Key::Enter), false), Route::Consume);
    }

    #[test]
    fn modal_opener_registers_initial_selection_after_first_mount_and_restores() {
        let mut registry = Registry::default();
        let controls = nodes().into_iter().filter(|c| c.scope == Scope::Workspace).collect();
        assert_eq!(registry.replace_frame(1, controls, handle), Ok(Route::Focus(Some(FIRST))));
        assert_eq!(registry.open_modal(registry.stamp(), MODAL, Some(APPLY)), Route::Focus(None));
        assert_eq!(registry.replace_frame(2, nodes(), handle), Ok(Route::Focus(Some(APPLY))));
        assert_eq!(registry.open_modal(registry.stamp(), INNER, Some(CONFIRM)), Route::Focus(Some(CONFIRM)));
        assert_eq!(registry.close_modal(registry.stamp(), MODAL), Route::Consume);
        assert_eq!(registry.close_modal(registry.stamp(), INNER), Route::Focus(Some(APPLY)));
        assert_eq!(registry.close_modal(registry.stamp(), MODAL), Route::Focus(Some(FIRST)));
    }

    #[test]
    fn inactive_first_frame_keeps_modal_initial_target_and_exact_covered_focus_restoration() {
        let mut registry = Registry::default();
        let controls = nodes().into_iter().filter(|c| c.scope == Scope::Workspace).collect();
        assert_eq!(registry.replace_frame(1, controls, handle), Ok(Route::Focus(Some(FIRST))));
        let workspace_stamp = registry.stamp();
        assert_eq!(registry.request_focus(workspace_stamp, CANVAS, Origin::Keyboard), Route::Focus(Some(CANVAS)));
        assert_eq!(
            registry.key_down(workspace_stamp, Some(&102), "space", down(Key::Space), true),
            Route::Owner(CANVAS)
        );
        assert_eq!(registry.open_modal(workspace_stamp, MODAL, Some(APPLY)), Route::Focus(None));
        let opened = registry.stamp();
        registry.set_active(false);
        assert_eq!(registry.replace_frame(2, nodes(), handle), Ok(Route::Focus(Some(APPLY))));
        let inactive = registry.stamp();
        assert_eq!(registry.focused(), Some(APPLY));
        assert_eq!(registry.focused_handle(), Some(&202));
        assert!(!registry.active());
        assert!(registry.binding(APPLY).is_some_and(|b| !b.focus_visible));
        assert!(registry.binding(CANVAS).is_none());
        assert_eq!(registry.request_focus(inactive, SEARCH, Origin::Assistive), Route::Consume);
        assert_eq!(registry.pointer_or_assistive(inactive, APPLY, Origin::Assistive), Route::Consume);
        assert_eq!(registry.key_down(inactive, Some(&202), "enter", down(Key::Enter), true), Route::Consume);
        assert_eq!(registry.key_up(inactive, Some(&202), "enter", Key::Enter, Modifiers::default()), Route::Consume);
        assert_eq!(registry.close_modal(inactive, MODAL), Route::Consume);

        registry.set_active(true);
        let active = registry.stamp();
        assert_eq!(registry.focused(), Some(APPLY));
        assert_eq!(registry.focused_handle(), Some(&202));
        assert!(registry.binding(APPLY).is_some_and(|b| b.focus_visible));
        assert_eq!(registry.pointer_or_assistive(opened, APPLY, Origin::Assistive), Route::Consume);
        assert_eq!(registry.pointer_or_assistive(inactive, APPLY, Origin::Assistive), Route::Consume);
        assert_eq!(registry.key_up(active, Some(&202), "enter", Key::Enter, Modifiers::default()), Route::Consume);
        assert_eq!(registry.close_modal(active, MODAL), Route::Focus(Some(CANVAS)));
        let returned = registry.stamp();
        assert_eq!(registry.focused_handle(), Some(&102));
        assert_eq!(registry.key_up(returned, Some(&102), "space", Key::Space, Modifiers::default()), Route::Consume);
        assert_eq!(registry.pointer_or_assistive(workspace_stamp, CANVAS, Origin::Assistive), Route::Consume);
    }

    #[test]
    fn inactive_first_frame_initial_never_retries_after_unavailable_or_retired_target() {
        for first_available in [true, false] {
            let mut registry = Registry::default();
            let controls = nodes().into_iter().filter(|c| c.scope == Scope::Workspace).collect();
            assert_eq!(registry.replace_frame(1, controls, handle), Ok(Route::Focus(Some(FIRST))));
            assert_eq!(registry.open_modal(registry.stamp(), MODAL, Some(APPLY)), Route::Focus(None));
            registry.set_active(false);
            let mut controls = nodes();
            if !first_available {
                for c in &mut controls {
                    if c.id == APPLY {
                        c.enabled = false;
                    }
                }
            }
            assert_eq!(
                registry.replace_frame(2, controls, handle),
                Ok(Route::Focus(Some(if first_available { APPLY } else { SEARCH })))
            );
            assert_eq!(
                registry.replace_frame(3, nodes().into_iter().filter(|c| c.id != APPLY).collect(), handle),
                Ok(Route::Focus(Some(SEARCH)))
            );
            // The original native handle was retired; a new handle under the
            // same still-mounted logical modal cannot steal initial focus.
            assert_eq!(registry.replace_frame(4, nodes(), |c| handle(c) + 1000), Ok(Route::Focus(Some(SEARCH))));
            assert!(registry.binding(APPLY).is_some_and(|b| b.handle == Some(1202)));
            registry.set_active(true);
            let stamp = registry.stamp();
            assert_eq!(registry.focused(), Some(SEARCH));
            assert_eq!(registry.focused_handle(), Some(&201));
            assert_eq!(registry.key_up(stamp, Some(&202), "enter", Key::Enter, Modifiers::default()), Route::Consume);
            assert_eq!(registry.focused(), Some(SEARCH));
            assert_eq!(registry.close_modal(stamp, MODAL), Route::Focus(Some(FIRST)));
        }
    }

    #[test]
    fn initial_disabled_target_is_not_retried_on_later_frame() {
        let mut registry = Registry::default();
        let controls = nodes().into_iter().filter(|c| c.scope == Scope::Workspace).collect();
        assert_eq!(registry.replace_frame(1, controls, handle), Ok(Route::Focus(Some(FIRST))));
        assert_eq!(registry.open_modal(registry.stamp(), MODAL, Some(APPLY)), Route::Focus(None));
        let mut controls = nodes();
        for c in &mut controls {
            if c.id == APPLY {
                c.enabled = false;
            }
        }
        assert_eq!(registry.replace_frame(2, controls, handle), Ok(Route::Focus(Some(SEARCH))));
        assert_eq!(registry.replace_frame(3, nodes(), handle), Ok(Route::Focus(Some(SEARCH))));
    }

    #[test]
    fn invalid_frame_suspends_callbacks_until_valid_reconciliation() {
        let mut registry = registry();
        let stamp = registry.stamp();
        let mut controls = nodes();
        controls.push(node(FIRST, Scope::Workspace, Role::Button, "Duplicate"));
        assert_eq!(
            registry.replace_frame(2, controls, handle),
            Err(RegistryError::Frame(FrameError::DuplicateIdentity(FIRST)))
        );
        assert!(registry.binding(FIRST).is_none());
        assert_eq!(registry.pointer_or_assistive(stamp, FIRST, Origin::Pointer), Route::Consume);
        assert_eq!(registry.replace_frame(2, nodes(), handle), Ok(Route::Focus(Some(FIRST))));
        assert!(registry.binding(FIRST).is_some());
    }

    #[test]
    fn aliased_native_handle_refused_and_new_owner_gets_fresh_handle() {
        let mut registry = Registry::<u64>::default();
        assert_eq!(registry.replace_frame(1, nodes(), |_| 1), Err(RegistryError::AliasedHandle(CANVAS)));
        assert_eq!(registry.replace_frame(1, nodes(), handle), Ok(Route::Focus(Some(FIRST))));
        let replacement = FocusId { owner: NEW, control: FIRST.control };
        let mut controls = nodes();
        controls.retain(|c| c.id != FIRST);
        controls.push(node(replacement, Scope::Workspace, Role::Button, "Open"));
        assert_eq!(registry.replace_frame(2, controls, handle), Ok(Route::Focus(Some(replacement))));
        assert!(!registry.observe(registry.stamp(), Some(&101), Origin::Pointer));
        assert!(registry.binding(replacement).is_some_and(|b| b.handle == Some(401)));
        assert_eq!(registry.request_focus(registry.stamp(), FIRST, Origin::Assistive), Route::Consume);
    }

    #[test]
    fn observed_text_owner_and_ime_keep_raw_character_and_release_local() {
        let mut registry = registry();
        assert_eq!(registry.open_modal(registry.stamp(), MODAL, Some(APPLY)), Route::Focus(Some(APPLY)));
        let stamp = registry.stamp();
        // A real native text field accepted focus; do not route through stale former button.
        let event = KeyDown {
            composing: true,
            shortcut: Some(Shortcut { scope: ShortcutScope::Document, repeatable: true }),
            ..down(Key::Other)
        };
        assert_eq!(registry.key_down(stamp, Some(&201), "a", event, true), Route::Owner(SEARCH));
        assert_eq!(registry.key_up(stamp, Some(&201), "a", Key::Other, Modifiers::default()), Route::Owner(SEARCH));
        assert_eq!(
            registry.key_down(stamp, Some(&201), "enter", KeyDown { composing: true, ..down(Key::Enter) }, true),
            Route::Owner(SEARCH)
        );
        assert_eq!(registry.key_up(stamp, Some(&201), "enter", Key::Enter, Modifiers::default()), Route::Owner(SEARCH));
    }

    #[test]
    fn stale_repeat_and_release_never_reach_replacement_canvas() {
        let mut registry = registry();
        let stamp = registry.stamp();
        assert_eq!(registry.key_down(stamp, Some(&101), "space", down(Key::Space), true), Route::Consume);
        assert!(registry.observe(stamp, Some(&102), Origin::Pointer));
        assert_eq!(
            registry.key_down(stamp, Some(&102), "space", KeyDown { held: true, ..down(Key::Space) }, true),
            Route::Consume
        );
        assert_eq!(registry.key_up(stamp, Some(&102), "space", Key::Space, Modifiers::default()), Route::Consume);
        assert_eq!(registry.key_down(stamp, Some(&102), "r", down(Key::Other), true), Route::Owner(CANVAS));
        assert!(registry.observe(stamp, Some(&101), Origin::Pointer));
        assert!(registry.observe(stamp, Some(&102), Origin::Pointer));
        assert_eq!(
            registry.key_down(stamp, Some(&102), "r", KeyDown { held: true, ..down(Key::Other) }, true),
            Route::Consume
        );
        assert_eq!(registry.key_up(stamp, Some(&102), "r", Key::Other, Modifiers::default()), Route::Consume);
    }

    #[test]
    fn classified_shortcut_is_not_raw_local_release_and_has_no_global_fallback() {
        let mut registry = registry();
        let stamp = registry.stamp();
        assert!(registry.observe(stamp, Some(&102), Origin::Pointer));
        let event = KeyDown {
            shortcut: Some(Shortcut { scope: ShortcutScope::Document, repeatable: true }),
            ..down(Key::Other)
        };
        assert_eq!(registry.key_down(stamp, Some(&102), "z", event, true), Route::Shortcut(ShortcutScope::Document));
        assert_eq!(registry.key_up(stamp, Some(&102), "z", Key::Other, Modifiers::default()), Route::Consume);
        assert_eq!(registry.key_down(stamp, Some(&102), "z", event, false), Route::Consume);
        assert_eq!(registry.key_down(stamp, Some(&102), "z", KeyDown { held: true, ..event }, true), Route::Consume);
        assert_eq!(registry.open_modal(stamp, MODAL, Some(APPLY)), Route::Focus(Some(APPLY)));
        assert_eq!(registry.key_down(registry.stamp(), Some(&102), "z", event, true), Route::Consume);
        assert_eq!(registry.key_down(registry.stamp(), Some(&202), "z", event, true), Route::Consume);
    }

    #[test]
    fn host_lifecycle_cancellation_between_focus_and_activation_revokes_the_original_ticket() -> Result<(), &'static str>
    {
        let mut registry = registry();
        assert_eq!(registry.request_focus(registry.stamp(), CANVAS, Origin::Pointer), Route::Focus(Some(CANVAS)));
        let stamp = registry.stamp();
        let Route::Activate(ticket) = registry.pointer_or_assistive(stamp, FIRST, Origin::Assistive) else {
            return Err("expected activation ticket");
        };
        assert_eq!(registry.focused(), Some(FIRST));
        // A FocusChanged host callback can retire the current publication
        // without changing the displayed ID or advancing the native frame.
        registry.cancel();
        assert_eq!(registry.stamp(), stamp);
        assert_eq!(registry.focused(), Some(FIRST));
        assert_eq!(registry.redeem(ticket), None);
        Ok(())
    }

    #[test]
    fn direct_reveal_follows_semantic_roster_not_old_index_or_repaint() {
        let mut reveal = DirectRevealState::default();
        let other = FocusId { owner: WORK, control: 17 };
        let wide = [None, Some(FIRST), Some(CANVAS), Some(other)];
        let narrow = [None, Some(other)];
        assert_eq!(
            reveal.update(&wide, Some(other), [1, 1]),
            DirectRevealPlan { replace_handle: false, item: Some(3) },
        );
        assert_eq!(reveal.update(&wide, Some(other), [1, 1]), DirectRevealPlan { replace_handle: false, item: None },);
        // An ordinary layout change must reveal again even if the identity,
        // direct child index and ordering are otherwise unchanged.
        assert_eq!(
            reveal.update(&wide, Some(other), [1, 2]),
            DirectRevealPlan { replace_handle: false, item: Some(3) },
        );
        assert_eq!(
            reveal.update(&narrow, Some(other), [2, 2]),
            DirectRevealPlan { replace_handle: true, item: Some(1) },
        );
        assert_eq!(reveal.update(&wide, Some(other), [3, 2]), DirectRevealPlan { replace_handle: true, item: Some(3) },);
        assert_eq!(reveal.update(&wide, Some(SEARCH), [3, 2]), DirectRevealPlan { replace_handle: true, item: None },);
        assert_eq!(reveal.update(&wide, Some(SEARCH), [3, 2]), DirectRevealPlan { replace_handle: false, item: None },);
    }

    #[test]
    fn direct_reveal_can_never_address_alias_or_previous_unmounted_list() {
        let mut reveal = DirectRevealState::default();
        assert!(!reveal.unmount());
        assert_eq!(
            reveal.update(&[Some(FIRST), Some(FIRST)], Some(FIRST), [1, 1]),
            DirectRevealPlan { replace_handle: false, item: None },
        );
        assert_eq!(
            reveal.update(&[Some(FIRST)], Some(FIRST), [1, 1]),
            DirectRevealPlan { replace_handle: true, item: Some(0) },
        );
        assert!(reveal.unmount());
        assert!(!reveal.unmount());
        assert_eq!(
            reveal.update(&[Some(FIRST)], Some(FIRST), [1, 1]),
            DirectRevealPlan { replace_handle: false, item: Some(0) },
        );
        // No focused child, no deferred old-index reveal against later rows.
        assert_eq!(
            reveal.update(&[None, Some(CANVAS)], Some(FIRST), [1, 2]),
            DirectRevealPlan { replace_handle: true, item: None },
        );
    }

    #[test]
    fn native_delivery_never_redeems_against_a_different_actual_handle() -> Result<(), &'static str> {
        let mut registry = registry();
        let stamp = registry.stamp();
        let Route::Activate(old) = registry.pointer_or_assistive(stamp, FIRST, Origin::Assistive) else {
            return Err("missing original assistive ticket");
        };
        // Native focus changed during the host callback without a registry
        // update. The stale ticket is permanently discarded.
        assert_eq!(registry.redeem_observed(old, Some(&102)), None);
        assert_eq!(registry.redeem_observed(old, Some(&101)), None);
        let Route::Activate(old) = registry.pointer_or_assistive(stamp, FIRST, Origin::Pointer) else {
            return Err("missing original pointer ticket");
        };
        let Route::Activate(next) = registry.pointer_or_assistive(stamp, FIRST, Origin::Assistive) else {
            return Err("missing replacement ticket");
        };
        assert_eq!(registry.redeem_observed(old, None), None);
        assert_eq!(registry.redeem_observed(next, Some(&101)), Some(FIRST));
        assert_eq!(registry.redeem_observed(next, Some(&101)), None);
        Ok(())
    }

    #[test]
    fn assistive_modal_action_cannot_outlive_editor_focus_close_and_restore() -> Result<(), &'static str> {
        let mut registry = registry();
        assert_eq!(registry.request_focus(registry.stamp(), CANVAS, Origin::Pointer), Route::Focus(Some(CANVAS)));
        assert_eq!(registry.open_modal(registry.stamp(), MODAL, Some(SEARCH)), Route::Focus(Some(SEARCH)));
        let stamp = registry.stamp();
        let ime = KeyDown { composing: true, ..down(Key::Other) };
        assert_eq!(registry.key_down(stamp, Some(&201), "", ime, true), Route::Owner(SEARCH));
        let composing = registry.local_guard(stamp, SEARCH).ok_or("IME event not admitted")?;
        let Route::Activate(click) = registry.pointer_or_assistive(stamp, APPLY, Origin::Assistive) else {
            return Err("missing assistive activation");
        };
        assert!(!registry.current_local(composing));
        // FocusChanged closes this owner before the native callback may
        // dispatch its original activation. Restore the underlying canvas;
        // neither the old ticket nor an IME release belongs to it.
        assert_eq!(registry.close_modal(stamp, MODAL), Route::Focus(Some(CANVAS)));
        assert_eq!(registry.redeem_observed(click, Some(&202)), None);
        assert_eq!(registry.key_up(registry.stamp(), Some(&102), "", Key::Other, Modifiers::default()), Route::Consume);
        assert_eq!(registry.focused(), Some(CANVAS));
        Ok(())
    }

    #[test]
    fn host_focus_notification_cannot_forward_cancelled_or_replaced_local_event() -> Result<(), &'static str> {
        let mut registry = registry();
        assert_eq!(registry.open_modal(registry.stamp(), MODAL, Some(SEARCH)), Route::Focus(Some(SEARCH)));
        let stamp = registry.stamp();
        let target = registry.focused_handle().copied();
        assert_eq!(registry.key_down(stamp, target.as_ref(), "x", down(Key::Other), true), Route::Owner(SEARCH));
        let old = registry.local_guard(stamp, SEARCH).ok_or("local event not admitted")?;
        assert!(registry.current_local(old));
        registry.cancel(); // host callback, same FocusId and event stamp
        assert!(registry.current(stamp));
        assert_eq!(registry.focused(), Some(SEARCH));
        assert!(!registry.current_local(old));
        // Native IME events may have no logical key: keep the per-event
        // guard, not an artificial pressed-key entry for an empty string.
        let ime = KeyDown { composing: true, ..down(Key::Other) };
        assert_eq!(registry.key_down(stamp, target.as_ref(), "", ime, true), Route::Owner(SEARCH));
        let current = registry.local_guard(stamp, SEARCH).ok_or("IME event not admitted")?;
        assert!(registry.current_local(current));
        assert!(!registry.current_local(old));
        assert_eq!(registry.open_modal(stamp, INNER, Some(CONFIRM)), Route::Focus(Some(CONFIRM)));
        assert!(!registry.current_local(current));
        Ok(())
    }
}
