//! Mounted panel participation in the window's existing NativeFocus registry.
//! The shell retains this frame across render-only changes. The controller
//! owns the actual worker publication and supplies sealed action values, not
//! another click/key router, fabricated focus handles or mutable document.

use crate::{
    focus_accessibility::{Control, EventStamp, FocusId, OwnerEpoch, Role, Scope},
    layout::Panel,
    native_focus::Binding,
};
use std::{collections::BTreeSet, num::NonZeroU64};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct PanelStamp {
    /// Fresh globally allocated panel incarnation; never an inspector name,
    /// row number, document token or a reused owner from an unmounted panel.
    pub owner: OwnerEpoch,
    /// Exact monotonically published controller state within this owner.
    pub publication: NonZeroU64,
}

/// `activation` is a controller's original, potentially non-Clone action
/// receipt. For example a captured layer ticket, not an ID resolved later to
/// another layer. Local text/composite events use their own typed banks and
/// the `LocalAdmission` route below, never this generic button action slot.
pub struct Entry<A> {
    pub control: Control,
    pub activation: Option<A>,
}

pub struct Contribution<A> {
    panel: Panel,
    stamp: PanelStamp,
    scope: Scope,
    entries: Vec<Entry<A>>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidControl(FocusId),
    DuplicateIdentity(FocusId),
    DuplicateOwner(OwnerEpoch),
    DuplicatePanel(Panel),
    WrongScope(OwnerEpoch),
    OrderExhausted(FocusId),
    RetiredOwner(OwnerEpoch),
    UnknownOwner(OwnerEpoch),
    StalePublication(OwnerEpoch),
    InvalidFrame,
    StaleFrame,
    CancellationRequired,
    MissingBinding(FocusId),
    WrongBinding(FocusId),
    AliasedHandle(FocusId),
    Covered(OwnerEpoch),
    UnknownControl(FocusId),
    Disabled(FocusId),
    NotActivation(FocusId),
    NotLocal(FocusId),
    NotFocused(FocusId),
    Consumed(FocusId),
}

impl<A> Contribution<A> {
    /// `tab_base` is the host's chosen global placement of this panel's local
    /// control order. Preserve exact localized labels and stable semantic IDs.
    /// An unmounted/hidden node does not belong in a contribution at all.
    pub fn new(
        panel: Panel,
        stamp: PanelStamp,
        scope: Scope,
        tab_base: u32,
        mut entries: Vec<Entry<A>>,
    ) -> Result<Self, Error> {
        if matches!(scope, Scope::Modal(owner) if owner != stamp.owner) {
            return Err(Error::WrongScope(stamp.owner));
        }
        let mut ids = BTreeSet::new();
        for entry in &mut entries {
            let c = &mut entry.control;
            if c.id.owner != stamp.owner
                || c.scope != scope
                || !c.visible
                || c.role == Role::Canvas
                || c.label.trim().is_empty()
                || c.label_key.trim().is_empty()
                || entry.activation.is_some() != (c.enabled && c.role.activates())
            {
                return Err(Error::InvalidControl(c.id));
            }
            if !ids.insert(c.id) {
                return Err(Error::DuplicateIdentity(c.id));
            }
            c.tab_order = c.tab_order.checked_add(tab_base).ok_or(Error::OrderExhausted(c.id))?;
        }
        Ok(Self { panel, stamp, scope, entries })
    }

    pub fn panel(&self) -> Panel {
        self.panel
    }
    pub fn stamp(&self) -> PanelStamp {
        self.stamp
    }
    pub fn scope(&self) -> Scope {
        self.scope
    }
    pub fn controls(&self) -> impl Iterator<Item = &Control> {
        self.entries.iter().map(|e| &e.control)
    }
    /// Wrap independent panel types in the shell's common domain-action enum.
    /// Move original action values; never clone, requalify or derive them
    /// from a later control lookup just to fit a heterogeneous mounted frame.
    pub fn map_activation<B>(self, mut wrap: impl FnMut(A) -> B) -> Contribution<B> {
        Contribution {
            panel: self.panel,
            stamp: self.stamp,
            scope: self.scope,
            entries: self
                .entries
                .into_iter()
                .map(|entry| Entry { control: entry.control, activation: entry.activation.map(&mut wrap) })
                .collect(),
        }
    }
}

/// The full set of mounted panel declarations for the upcoming render.
/// Retaining does not recreate a consumed action or an old publication.
/// Omitting an owner retires it. Publish needs a strictly newer controller
/// publication, or a fresh globally allocated owner for a newly mounted pane.
pub enum Mount<A> {
    Retain(OwnerEpoch),
    Publish(Contribution<A>),
}

/// Central registration and action custody, NOT another focus model. The
/// only focus state lives in NativeFocus. Keep the same Frame for the life of
/// the window, including disconnected/covered periods. `reconcile` invalidates
/// previous bindings, then `NativeFocus::replace_frame` installs controls and
/// `bind` records exactly that registry's current EventStamp and handles.
pub struct Frame<A> {
    scope: Scope,
    shell: Vec<Control>,
    mounted: Vec<Contribution<A>>,
    high_owner: Option<OwnerEpoch>,
    valid: bool,
    bound: Option<EventStamp>,
    last_bound: Option<EventStamp>,
    cancel_required: bool,
}

impl<A> Default for Frame<A> {
    fn default() -> Self {
        Self {
            scope: Scope::Workspace,
            shell: Vec::new(),
            mounted: Vec::new(),
            high_owner: None,
            valid: false,
            bound: None,
            last_bound: None,
            cancel_required: true,
        }
    }
}

impl<A> Frame<A> {
    pub fn assemble(scope: Scope, shell: Vec<Control>, mounted: Vec<Contribution<A>>) -> Result<Self, Error> {
        let mut frame = Self::default();
        frame.reconcile(scope, shell, mounted.into_iter().map(Mount::Publish).collect())?;
        Ok(frame)
    }

    /// Validate a complete upcoming panel publication without partial
    /// replacement. Any failure revokes all previously bound callbacks, even
    /// though old payloads remain owned until a valid reconciliation/drop.
    /// Covered workspace registrations are retained ONLY for focus restoration
    /// when a modal closes; no native bindings/actions are exposed for them.
    pub fn reconcile(&mut self, scope: Scope, shell: Vec<Control>, updates: Vec<Mount<A>>) -> Result<(), Error> {
        // A held press belongs to its original panel PUBLICATION, not just
        // its semantic ID. Replacing an action behind an unchanged FocusId
        // must cancel old Registry pending/local presses before binding. A
        // plain Retain-only repaint does not interrupt an ongoing key.
        let cancel = self.cancel_required
            || !self.valid
            || self.scope != scope
            || updates.len() != self.mounted.len()
            || updates.iter().any(|update| matches!(update, Mount::Publish(_)));
        self.valid = false;
        self.bound = None;
        self.cancel_required = true; // malformed update also fails closed
        let mut owners = BTreeSet::new();
        let mut panels = Vec::new();
        let mut ids = BTreeSet::new();
        let mut shell_owners = BTreeSet::new();
        for c in &shell {
            shell_owners.insert(c.id.owner);
            if !ids.insert(c.id) {
                return Err(Error::DuplicateIdentity(c.id));
            }
            if c.label_key.trim().is_empty() || c.label.trim().is_empty() {
                return Err(Error::InvalidControl(c.id));
            }
        }
        let mut high = self.high_owner;
        for update in &updates {
            let c = match update {
                Mount::Retain(owner) => {
                    self.mounted.iter().find(|c| c.stamp.owner == *owner).ok_or(Error::UnknownOwner(*owner))?
                }
                Mount::Publish(c) => {
                    if let Some(old) = self.mounted.iter().find(|old| old.stamp.owner == c.stamp.owner) {
                        if old.panel != c.panel || old.scope != c.scope {
                            return Err(Error::RetiredOwner(c.stamp.owner));
                        }
                        if c.stamp.publication <= old.stamp.publication {
                            return Err(Error::StalePublication(c.stamp.owner));
                        }
                    } else {
                        // Constant-space retirement watermark, no ever-growing
                        // historical owner set. Same-frame fresh owners may be
                        // presented in any draw order but all exceed the old mark.
                        if self.high_owner.is_some_and(|last| c.stamp.owner <= last) {
                            return Err(Error::RetiredOwner(c.stamp.owner));
                        }
                        high = Some(high.map_or(c.stamp.owner, |old| old.max(c.stamp.owner)));
                    }
                    c
                }
            };
            let owner = c.stamp.owner;
            if shell_owners.contains(&owner) || !owners.insert(owner) {
                return Err(Error::DuplicateOwner(owner));
            }
            if panels.contains(&c.panel) {
                return Err(Error::DuplicatePanel(c.panel));
            }
            panels.push(c.panel);
            if c.scope != scope && !(c.scope == Scope::Workspace && matches!(scope, Scope::Modal(_))) {
                return Err(Error::WrongScope(owner));
            }
            for control in c.controls() {
                if !ids.insert(control.id) {
                    return Err(Error::DuplicateIdentity(control.id));
                }
            }
        }
        // Validation above used only references. Transfer the original action
        // banks for retained owners; never clone or remint them on repaint.
        let mut prior = std::mem::take(&mut self.mounted);
        let mut next = Vec::with_capacity(updates.len());
        for update in updates {
            match update {
                Mount::Publish(c) => next.push(c),
                Mount::Retain(owner) => {
                    let index = prior.iter().position(|c| c.stamp.owner == owner).ok_or(Error::UnknownOwner(owner))?;
                    next.push(prior.remove(index));
                }
            }
        }
        self.scope = scope;
        self.shell = shell;
        self.mounted = next;
        self.high_owner = high;
        self.valid = true;
        self.cancel_required = cancel;
        Ok(())
    }

    /// A render-only shell/frame change may retain ALL existing contributions;
    /// this neither changes their publication nor replaces their action slots.
    /// Explicitly `reconcile` to unmount panels or present a new publication.
    pub fn refresh_shell(&mut self, scope: Scope, shell: Vec<Control>) -> Result<(), Error> {
        let updates = self.mounted.iter().map(|c| Mount::Retain(c.stamp.owner)).collect();
        self.reconcile(scope, shell, updates)
    }

    pub fn controls(&self) -> Result<Vec<Control>, Error> {
        if !self.valid {
            return Err(Error::InvalidFrame);
        }
        Ok(self.shell.iter().chain(self.mounted.iter().flat_map(Contribution::controls)).cloned().collect())
    }

    /// Call only after the entire combined registration succeeds. Binding
    /// a covered control, missing a current handle, or presenting a different
    /// semantic Control than the registered one fails closed. `lookup` is
    /// the real registry's current binding table, not a panel handle factory.
    fn bind<H: Clone + Eq>(
        &mut self,
        stamp: EventStamp,
        scope: Scope,
        mut lookup: impl FnMut(FocusId) -> Option<Binding<H>>,
    ) -> Result<BoundFrame<H>, Error> {
        self.bound = None;
        if !self.valid {
            return Err(Error::InvalidFrame);
        }
        if self.cancel_required {
            return Err(Error::CancellationRequired);
        }
        if scope != self.scope || self.last_bound == Some(stamp) {
            return Err(Error::StaleFrame);
        }
        let mut handles: Vec<H> = Vec::new();
        fn check<H: Clone + Eq>(
            c: &Control,
            stamp: EventStamp,
            lookup: &mut impl FnMut(FocusId) -> Option<Binding<H>>,
            handles: &mut Vec<H>,
        ) -> Result<Binding<H>, Error> {
            let binding = lookup(c.id).ok_or(Error::MissingBinding(c.id))?;
            if binding.stamp != stamp || binding.control != *c || binding.handle.is_some() != c.enabled {
                return Err(Error::WrongBinding(c.id));
            }
            if let Some(h) = &binding.handle {
                if handles.iter().any(|seen| seen == h) {
                    return Err(Error::AliasedHandle(c.id));
                }
                handles.push(h.clone());
            }
            Ok(binding)
        }
        for shell in &self.shell {
            if shell.visible && shell.scope == scope {
                let _ = check(shell, stamp, &mut lookup, &mut handles)?;
            } else if lookup(shell.id).is_some() {
                return Err(Error::WrongBinding(shell.id));
            }
        }
        let mut panels = Vec::new();
        for c in &self.mounted {
            if c.scope != scope {
                if c.controls().any(|control| lookup(control.id).is_some()) {
                    return Err(Error::Covered(c.stamp.owner));
                }
                continue;
            }
            let bindings = c
                .controls()
                .map(|control| check(control, stamp, &mut lookup, &mut handles))
                .collect::<Result<Vec<_>, _>>()?;
            panels.push(BoundPanel { panel: c.panel, stamp: c.stamp, scope: c.scope, event: stamp, bindings });
        }
        self.bound = Some(stamp);
        self.last_bound = Some(stamp);
        Ok(BoundFrame { event: stamp, scope, panels })
    }

    fn current(&self, event: EventStamp, scope: Scope) -> Result<(), Error> {
        if !self.valid {
            return Err(Error::InvalidFrame);
        }
        if self.bound != Some(event) || self.scope != scope {
            return Err(Error::StaleFrame);
        }
        Ok(())
    }

    fn shell_control(&self, id: FocusId) -> bool {
        self.shell.iter().any(|c| c.id == id && c.visible && c.enabled && c.scope == self.scope)
    }

    /// Call exclusively from the root's HostIntent::Activate after its
    /// existing Registry::redeem; not from raw key/click events. This is
    /// transfer of the original domain action value, not a second activation
    /// ticket. `None` belongs only to an exact, currently registered shell
    /// control; unknown or retired owners may not fall back to app commands.
    pub fn take_after_redeem(
        &mut self,
        event: EventStamp,
        scope: Scope,
        focused: Option<FocusId>,
        id: FocusId,
    ) -> Result<Option<Activated<A>>, Error> {
        self.current(event, scope)?;
        if focused != Some(id) {
            return Err(Error::NotFocused(id));
        }
        if self.shell_control(id) {
            if self.shell.iter().any(|c| c.id == id && c.role.activates()) {
                return Ok(None);
            }
            return Err(Error::NotActivation(id));
        }
        let c = self.mounted.iter_mut().find(|c| c.stamp.owner == id.owner).ok_or(Error::UnknownControl(id))?;
        if c.scope != scope {
            return Err(Error::Covered(id.owner));
        }
        let entry = c.entries.iter_mut().find(|e| e.control.id == id).ok_or(Error::UnknownControl(id))?;
        if !entry.control.enabled {
            return Err(Error::Disabled(id));
        }
        if !entry.control.role.activates() {
            return Err(Error::NotActivation(id));
        }
        let action = entry.activation.take().ok_or(Error::Consumed(id))?;
        Ok(Some(Activated { panel: c.panel, stamp: c.stamp, control: id, action }))
    }

    /// Existing Registry::Owner route for a focused editable/composite node.
    /// Shell's exact controls are left to their own local-key dispatcher.
    pub fn local_after_route(
        &self,
        event: EventStamp,
        scope: Scope,
        focused: Option<FocusId>,
        id: FocusId,
    ) -> Result<Option<LocalAdmission>, Error> {
        self.current(event, scope)?;
        if focused != Some(id) {
            return Err(Error::NotFocused(id));
        }
        if self.shell_control(id) {
            return Ok(None);
        }
        let c = self.mounted.iter().find(|c| c.stamp.owner == id.owner).ok_or(Error::UnknownControl(id))?;
        if c.scope != scope {
            return Err(Error::Covered(id.owner));
        }
        let entry = c.entries.iter().find(|entry| entry.control.id == id).ok_or(Error::UnknownControl(id))?;
        local_control(&entry.control)?;
        Ok(Some(LocalAdmission { panel: c.panel, stamp: c.stamp, control: id, event }))
    }

    /// Revalidate a pointer/AT composite focus receipt or an existing local key
    /// route immediately before using the controller's original edit bank.
    pub fn validate_local(
        &self,
        event: EventStamp,
        scope: Scope,
        focused: Option<FocusId>,
        admission: LocalAdmission,
    ) -> Result<(), Error> {
        if self.local_after_route(event, scope, focused, admission.control)? != Some(admission) {
            return Err(Error::StaleFrame);
        }
        Ok(())
    }
}

fn local_control(c: &Control) -> Result<(), Error> {
    if !c.enabled {
        return Err(Error::Disabled(c.id));
    }
    if !matches!(c.role, Role::Composite | Role::TextField) {
        return Err(Error::NotLocal(c.id));
    }
    Ok(())
}

pub struct Activated<A> {
    pub panel: Panel,
    pub stamp: PanelStamp,
    pub control: FocusId,
    pub action: A,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct LocalAdmission {
    panel: Panel,
    stamp: PanelStamp,
    control: FocusId,
    event: EventStamp,
}
impl LocalAdmission {
    pub fn panel(self) -> Panel {
        self.panel
    }
    pub fn stamp(self) -> PanelStamp {
        self.stamp
    }
    pub fn control(self) -> FocusId {
        self.control
    }
    pub fn event_stamp(self) -> EventStamp {
        self.event
    }
}

#[derive(Clone, Debug)]
pub struct BoundFrame<H> {
    event: EventStamp,
    scope: Scope,
    panels: Vec<BoundPanel<H>>,
}
impl<H> BoundFrame<H> {
    pub fn panel(&self, panel: Panel) -> Option<&BoundPanel<H>> {
        self.panels.iter().find(|p| p.panel == panel)
    }
    pub fn event_stamp(&self) -> EventStamp {
        self.event
    }
    pub fn scope(&self) -> Scope {
        self.scope
    }
    pub fn panels(&self) -> impl Iterator<Item = &BoundPanel<H>> {
        self.panels.iter()
    }
}

/// Exact registry binding data for the ACTUALLY exposed panel tree. A covered
/// root never receives one of these in the active frame. Clone for native
/// render callbacks; stale callbacks must be revalidated at event time.
#[derive(Clone, Debug)]
pub struct BoundPanel<H> {
    panel: Panel,
    stamp: PanelStamp,
    scope: Scope,
    event: EventStamp,
    bindings: Vec<Binding<H>>,
}
impl<H: Clone + Eq> BoundPanel<H> {
    pub fn panel(&self) -> Panel {
        self.panel
    }
    pub fn stamp(&self) -> PanelStamp {
        self.stamp
    }
    pub fn scope(&self) -> Scope {
        self.scope
    }
    pub fn event_stamp(&self) -> EventStamp {
        self.event
    }
    pub fn binding(&self, id: FocusId) -> Option<&Binding<H>> {
        self.bindings.iter().find(|b| b.control.id == id)
    }
    pub fn handle(&self, id: FocusId) -> Option<&H> {
        self.binding(id)?.handle.as_ref()
    }
    pub fn focus_handles(&self) -> Vec<(FocusId, H)> {
        self.bindings.iter().filter_map(|b| b.handle.clone().map(|h| (b.control.id, h))).collect()
    }
    /// Useful for the panel's actual measured scroll/row mapping. Never
    /// assume this registration index equals a row in a virtualized list.
    pub fn focused_id(
        &self,
        event: EventStamp,
        scope: Scope,
        focused: Option<FocusId>,
    ) -> Result<Option<FocusId>, Error> {
        if event != self.event || scope != self.scope {
            return Err(Error::StaleFrame);
        }
        Ok(focused.filter(|id| self.handle(*id).is_some()))
    }
    fn local(
        &self,
        event: EventStamp,
        scope: Scope,
        focused: Option<FocusId>,
        id: FocusId,
    ) -> Result<LocalAdmission, Error> {
        if self.focused_id(event, scope, focused)? != Some(id) {
            return Err(Error::NotFocused(id));
        }
        let binding = self.binding(id).ok_or(Error::UnknownControl(id))?;
        local_control(&binding.control)?;
        Ok(LocalAdmission { panel: self.panel, stamp: self.stamp, control: id, event })
    }
}

/// Real GPUI 0.3.0 integration. Root `capture_keys` remains the ONLY keyboard
/// activation owner. Decorate before calling `.id()`/`.tab_index()`; the
/// registry's actual FocusHandle, labels and event stamp own the element.
pub mod native {
    use super::*;
    use crate::{
        focus_accessibility::Origin,
        native_focus::{self, Access, Dispatch, HostIntent, NativeFocus, Presentation, Route},
    };
    use gpui::{Context, Div, FocusHandle, ScrollHandle, Stateful, Window};

    pub fn bind_native<A>(frame: &mut Frame<A>, focus: &mut NativeFocus) -> Result<BoundFrame<FocusHandle>, Error> {
        // A publication change can reuse an identical semantic ID/handle.
        // NativeFocus deliberately preserves an in-progress key on a plain
        // repaint. Cancel here before any new publication becomes actionable.
        if frame.cancel_required {
            focus.cancel();
            frame.cancel_required = false;
        }
        let result = frame.bind(focus.stamp(), focus.scope(), |id| focus.binding(id));
        if result.is_err() {
            frame.cancel_required = true;
        }
        result
    }

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub enum InstallError {
        Contribution(Error),
        Registry(native_focus::RegistryError),
    }

    /// Preferred shell call: install and bind the entire composed focus
    /// frame as one event-thread operation. No callbacks from a partially
    /// installed panel set. `frame_number` is the existing monotonic Studio
    /// frame counter; this bridge must not maintain a second native counter.
    pub fn install<A>(
        frame: &mut Frame<A>,
        focus: &mut NativeFocus,
        frame_number: u64,
        app: &gpui::App,
    ) -> Result<BoundFrame<FocusHandle>, InstallError> {
        let controls = frame.controls().map_err(InstallError::Contribution)?;
        frame.bound = None;
        if let Err(error) = focus.replace_frame(frame_number, controls, app) {
            focus.cancel();
            frame.cancel_required = true;
            return Err(InstallError::Registry(error));
        }
        bind_native(frame, focus).map_err(InstallError::Contribution)
    }
    pub fn decorate<T: 'static>(
        base: Div,
        bound: &BoundPanel<FocusHandle>,
        id: FocusId,
        presentation: Presentation<'_>,
        access: Access<T>,
        dispatch: Dispatch<T>,
        cx: &Context<T>,
    ) -> Result<Stateful<Div>, Error> {
        let binding = bound.binding(id).ok_or(Error::UnknownControl(id))?;
        Ok(native_focus::published_control(base, binding, bound.stamp.publication, presentation, access, dispatch, cx))
    }
    /// Shell consumes its existing root intent; no GPUI synthetic click is
    /// forwarded separately, and no second Registry redemption occurs here.
    pub fn route_activation<A>(
        frame: &mut Frame<A>,
        focus: &NativeFocus,
        intent: HostIntent,
    ) -> Result<Option<Activated<A>>, Error> {
        if let HostIntent::Activate(id) = intent {
            frame.take_after_redeem(focus.stamp(), focus.scope(), focus.focused(), id)
        } else {
            Ok(None)
        }
    }
    fn exact(bound: &BoundPanel<FocusHandle>, focus: &NativeFocus, id: FocusId) -> Result<(), Error> {
        if bound.event != focus.stamp() || bound.scope != focus.scope() {
            return Err(Error::StaleFrame);
        }
        let expected = bound.binding(id).ok_or(Error::UnknownControl(id))?;
        let actual = focus.binding(id).ok_or(Error::MissingBinding(id))?;
        if expected.control != actual.control || expected.handle != actual.handle || expected.stamp != actual.stamp {
            return Err(Error::WrongBinding(id));
        }
        Ok(())
    }
    /// Composite's pointer/AT event requests a legitimate semantic focus
    /// transfer and notifies the *existing host* before a local gesture/edit.
    /// Never fall through to a native or document handler on refusal. For
    /// keyboard events the root LocalKey path already owns the focus; use
    /// Frame::local_after_route there instead of requesting focus a second time.
    pub struct LocalRoute<'a, T> {
        pub access: Access<T>,
        pub dispatch: &'a Dispatch<T>,
    }

    pub fn focus_local<T: 'static>(
        view: &mut T,
        bound: &BoundPanel<FocusHandle>,
        id: FocusId,
        origin: Origin,
        route: LocalRoute<'_, T>,
        window: &mut Window,
        cx: &mut Context<T>,
    ) -> Result<LocalAdmission, Error> {
        let LocalRoute { access, dispatch } = route;
        if !matches!(origin, Origin::Pointer | Origin::Assistive)
            || !window.is_window_active()
            || !window.is_visible()
            || window.has_active_prompt()
        {
            return Err(Error::NotLocal(id));
        }
        exact(bound, access(view), id)?;
        local_control(&bound.binding(id).ok_or(Error::UnknownControl(id))?.control)?;
        let before = access(view).focused();
        let route = access(view).request_focus(bound.event, id, origin);
        if route != Route::Focus(Some(id)) {
            return Err(Error::NotFocused(id));
        }
        access(view).sync_focus(window, cx);
        let focused = access(view).focused();
        if before != focused {
            dispatch(view, HostIntent::FocusChanged(focused), window, cx);
        }
        cx.notify();
        // The root's notification can invalidate/reconfigure the panel; never
        // authorize the edit or release through a stale handle after it.
        exact(bound, access(view), id)?;
        if !bound.handle(id).is_some_and(|h| h.is_rendered(window) && h.is_focused(window)) {
            return Err(Error::NotFocused(id));
        }
        bound.local(access(view).stamp(), access(view).scope(), access(view).focused(), id)
    }
    /// Only a real focused, currently bound native element can request reveal.
    /// The caller maps its semantic ID to the actual measured/scroll list row;
    /// no invented relationship between registry ordering and row geometry.
    pub fn reveal_focused(
        bound: &BoundPanel<FocusHandle>,
        focus: &NativeFocus,
        window: &Window,
        scroll: &ScrollHandle,
        row_for: impl FnOnce(FocusId) -> Option<usize>,
    ) -> Result<bool, Error> {
        let Some(id) = bound.focused_id(focus.stamp(), focus.scope(), focus.focused())? else { return Ok(false) };
        exact(bound, focus, id)?;
        if !bound.handle(id).is_some_and(|h| h.is_focused(window) && h.is_rendered(window)) {
            return Ok(false);
        }
        let Some(row) = row_for(id) else { return Ok(false) };
        scroll.scroll_to_item(row);
        Ok(true)
    }
}

// Exact generic registry implementation, independently compiled in unit
// tests without an OS window. The public Binding is converted field-for-field
// from this verbatim private module; no replacement focus algorithm exists.
#[cfg(test)]
// The actual registry is deliberately private to native_focus; source-based
// unit tests load that exact generic implementation under a test-only module.
#[allow(clippy::duplicate_mod)]
#[path = "native_focus/state.rs"]
mod test_registry;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        focus_accessibility::{Key, KeyDown, Modifiers, Origin},
        native_focus::{workspace_choice_id, workspace_choices, workspace_trigger_id, workspace_triggers},
        plugin_inspector_view as plugin,
        workspace_controls::{Availability, Choice, WorkspaceChooser},
    };
    use test_registry::{Registry, Route};

    type Check<T = ()> = Result<T, String>;
    fn ok<T, E: std::fmt::Debug>(value: Result<T, E>) -> Check<T> {
        value.map_err(|e| format!("{e:?}"))
    }
    fn some<T>(value: Option<T>, name: &str) -> Check<T> {
        value.ok_or_else(|| format!("missing {name}"))
    }
    const SHELL: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN);
    const PLUGIN: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN.saturating_add(1));
    const MODAL: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN.saturating_add(2));
    const NEXT: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN.saturating_add(3));
    const ONE: NonZeroU64 = NonZeroU64::MIN;
    const TWO: NonZeroU64 = ONE.saturating_add(1);

    struct Qualified(bool);
    impl plugin::Host<u64> for Qualified {
        fn qualification(&self, owner: u64, _: &plugin::ActionIdentity) -> plugin::Qualification {
            if self.0 && owner == 7 { plugin::Qualification::Ready } else { plugin::Qualification::Unqualified }
        }
    }
    fn inventory() -> Check<plugin::Inventory> {
        let action = plugin::ActionDescription {
            key: "art.fixture.card".into(),
            label: "Card action".into(),
            place: plugin::Place::Card,
        };
        ok(plugin::Inventory::from_readout(plugin::Readout {
            before: 3,
            after: 3,
            restricted: false,
            safe_mode_pending: false,
            commands: vec![],
            plugins: vec![plugin::Installed {
                id: "art.fixture".into(),
                name: "Example".into(),
                description: "Fixture".into(),
                version: "1".into(),
                publisher: "Example".into(),
                source: plugin::Source::File,
                parts: vec![plugin::Part::Hooks],
                api: 1,
                experimental: false,
                on: true,
                held_back: false,
                problem: None,
                permissions: vec![],
                network: plugin::Network::NotReported,
                settings: 0,
                brush_controls: 0,
                features: 0,
                artwork_kinds: 0,
                layer_kinds: 0,
                actions: vec![action.clone()],
            }],
            live: vec![plugin::LiveAction {
                description: action,
                evidence: plugin::Evidence::Registered(plugin::Registration { menu: 11, command: 22 }),
            }],
        }))
    }
    fn view(
        gate: &mut plugin::Gate<u64>,
        inv: &plugin::Inventory,
        owner: OwnerEpoch,
        qualified: bool,
    ) -> Check<plugin::View<u64>> {
        let mut state = plugin::State::default();
        state.navigate(plugin::Navigation::Detail(plugin::Detail::Actions));
        ok(gate.project(
            inv,
            &mut state,
            plugin::Projection {
                context: plugin::Context {
                    owner: 7,
                    generation: inv.generation(),
                    document_open: true,
                    editor_open: false,
                    ready: true,
                },
                focus_owner: owner,
                scope: Scope::Workspace,
                geometry: plugin::Geometry::for_body(800, 700),
                editor: plugin::SearchEditor::Ready,
            },
            &Qualified(qualified),
        ))
    }
    // The wrapper intentionally isn't Clone. The request really came from
    // the exact current plugin View; a capture cannot be regenerated by id.
    struct Original(plugin::Request<u64>);
    fn contribution(view: &plugin::View<u64>, publication: NonZeroU64) -> Check<Contribution<Original>> {
        let entries = view
            .controls()
            .into_iter()
            .map(|control| {
                let activation = if control.enabled && control.role.activates() {
                    Some(Original(ok(view.activate(control.id, Origin::Keyboard))?))
                } else {
                    None
                };
                Ok(Entry { control, activation })
            })
            .collect::<Check<Vec<_>>>()?;
        ok(Contribution::new(
            Panel::Actions,
            PanelStamp { owner: view.focus_owner(), publication },
            Scope::Workspace,
            100,
            entries,
        ))
    }
    fn shell() -> Vec<Control> {
        workspace_triggers(SHELL, "Workspace".into(), "Features".into(), 0).to_vec()
    }
    fn binding(reg: &Registry<u64>, id: FocusId) -> Option<Binding<u64>> {
        let got = reg.binding(id)?;
        Some(Binding { control: got.control, stamp: got.stamp, handle: got.handle, focus_visible: got.focus_visible })
    }
    #[derive(Default)]
    struct HostRegistry {
        reg: Registry<u64>,
        frame: u64,
        handle: u64,
    }
    impl HostRegistry {
        fn install<A>(&mut self, frame: &mut Frame<A>) -> Check<BoundFrame<u64>> {
            assert!(self.reg.active());
            self.frame += 1;
            ok(self.reg.replace_frame(self.frame, ok(frame.controls())?, |_| {
                self.handle += 1;
                self.handle
            }))?;
            // Same order as native::install + bind_native. Only this actual
            // registry cancels the pending key; not a parallel event latch.
            if frame.cancel_required {
                self.reg.cancel();
                frame.cancel_required = false;
            }
            ok(frame.bind(self.reg.stamp(), self.reg.scope(), |id| binding(&self.reg, id)))
        }
        fn focus(&mut self, id: FocusId) -> Check {
            assert_eq!(self.reg.request_focus(self.reg.stamp(), id, Origin::Keyboard), Route::Focus(Some(id)));
            Ok(())
        }
        fn enter(&mut self, up: bool) -> Route {
            let actual = self.reg.focused_handle().copied();
            if up {
                self.reg.key_up(self.reg.stamp(), actual.as_ref(), "enter", Key::Enter, Modifiers::default())
            } else {
                self.reg.key_down(
                    self.reg.stamp(),
                    actual.as_ref(),
                    "enter",
                    KeyDown {
                        key: Key::Enter,
                        modifiers: Modifiers::default(),
                        held: false,
                        composing: false,
                        shortcut: None,
                    },
                    true,
                )
            }
        }
        fn take<A>(&mut self, frame: &mut Frame<A>, route: Route) -> Check<Activated<A>> {
            let Route::Activate(ticket) = route else { return Err("no registry activation".into()) };
            let id = some(self.reg.redeem(ticket), "redeemed root ticket")?;
            assert_eq!(self.reg.redeem(ticket), None);
            some(
                ok(frame.take_after_redeem(self.reg.stamp(), self.reg.scope(), self.reg.focused(), id))?,
                "panel action",
            )
        }
    }
    fn action_id(view: &plugin::View<u64>) -> Check<FocusId> {
        some(
            view.controls().into_iter().find(|c| c.label_key == "plugin-inspector.registered-action").map(|c| c.id),
            "card focus",
        )
    }

    #[test]
    fn same_semantic_id_new_publication_cancels_held_press_and_retains_one_exact_action() -> Check {
        let inv = inventory()?;
        let mut gate = plugin::Gate::default();
        let old = view(&mut gate, &inv, PLUGIN, true)?;
        let id = action_id(&old)?;
        let mut frame = ok(Frame::assemble(Scope::Workspace, shell(), vec![contribution(&old, ONE)?]))?;
        let mut host = HostRegistry::default();
        let a = host.install(&mut frame)?;
        let panel = some(a.panel(Panel::Actions), "bound plugin")?;
        let handle = *some(panel.handle(id), "actual handle")?;
        let old_binding = some(panel.binding(id), "original binding")?;
        let old_node = old_binding.published_element_id(panel.stamp().publication);
        let author = old_binding.stable_id();
        let search = old.search_id();
        let old_search_node =
            some(panel.binding(search), "original search binding")?.published_element_id(panel.stamp().publication);
        assert_eq!(panel.stamp().publication, ONE);
        host.focus(id)?;
        assert!(host.enter(false).consumed());
        // Reproject the SAME registered key and label. Its fresh publication
        // is a different action receipt, even though the focus handle can stay.
        let new = view(&mut gate, &inv, PLUGIN, true)?;
        assert_eq!(action_id(&new)?, id);
        ok(frame.reconcile(Scope::Workspace, shell(), vec![Mount::Publish(contribution(&new, TWO)?)]))?;
        assert!(frame.cancel_required);
        assert!(matches!(
            frame.bind(host.reg.stamp(), Scope::Workspace, |id| binding(&host.reg, id)),
            Err(Error::CancellationRequired)
        ));
        let b = host.install(&mut frame)?;
        let new_panel = some(b.panel(Panel::Actions), "new binding")?;
        assert_eq!(some(new_panel.handle(id), "stable handle")?, &handle);
        let new_binding = some(new_panel.binding(id), "new action binding")?;
        assert_eq!(new_binding.stable_id(), author);
        let new_node = new_binding.published_element_id(new_panel.stamp().publication);
        assert_ne!(new_node, old_node);
        assert_eq!(new_panel.stamp().publication, TWO);
        assert_eq!(
            some(new_panel.binding(search), "new search binding")?.published_element_id(new_panel.stamp().publication),
            old_search_node
        );
        assert_eq!(host.enter(true), Route::Consume);
        assert_eq!(panel.focused_id(host.reg.stamp(), Scope::Workspace, host.reg.focused()), Err(Error::StaleFrame));
        host.focus(id)?;
        assert_eq!(host.enter(false), Route::Consume);
        // Retain-only render is not a new action publication or key owner.
        ok(frame.refresh_shell(Scope::Workspace, shell()))?;
        assert!(!frame.cancel_required);
        let retained = host.install(&mut frame)?;
        let retained_panel = some(retained.panel(Panel::Actions), "retained binding")?;
        let retained_binding = some(retained_panel.binding(id), "retained action binding")?;
        assert_eq!(retained_binding.published_element_id(retained_panel.stamp().publication), new_node);
        assert_eq!(retained_binding.stable_id(), author);
        assert_eq!(retained_binding.handle.as_ref(), Some(&handle));
        let route = host.enter(true);
        let captured = host.take(&mut frame, route)?;
        assert_eq!(captured.control, id);
        assert_eq!(captured.stamp.publication, TWO);
        ok(new.validate(&captured.action.0))?;
        assert_eq!(old.validate(&captured.action.0), Err(plugin::Error::Stale));
        // No pointer/AT duplicate can take the same stored action again.
        assert!(matches!(
            frame.take_after_redeem(host.reg.stamp(), Scope::Workspace, Some(id), id),
            Err(Error::Consumed(_))
        ));
        ok(frame.refresh_shell(Scope::Workspace, shell()))?;
        let _ = host.install(&mut frame)?;
        assert!(matches!(
            frame.take_after_redeem(host.reg.stamp(), Scope::Workspace, Some(id), id),
            Err(Error::Consumed(_))
        ));
        Ok(())
    }

    #[test]
    fn modal_cover_cannot_bind_background_but_exact_focus_and_scroll_identity_restore() -> Check {
        let inv = inventory()?;
        let mut gate = plugin::Gate::default();
        let v = view(&mut gate, &inv, PLUGIN, true)?;
        let mut frame = ok(Frame::assemble(Scope::Workspace, shell(), vec![contribution(&v, ONE)?]))?;
        let mut host = HostRegistry::default();
        let base = host.install(&mut frame)?;
        let old = some(base.panel(Panel::Actions), "plugin panel")?;
        let search = v.search_id();
        let search_handle = *some(old.handle(search), "editor handle")?;
        host.focus(search)?;
        let local = some(
            ok(frame.local_after_route(host.reg.stamp(), Scope::Workspace, Some(search), search))?,
            "local editor owner",
        )?;
        ok(frame.validate_local(host.reg.stamp(), Scope::Workspace, Some(search), local))?;
        assert_eq!(ok(old.focused_id(host.reg.stamp(), Scope::Workspace, Some(search)))?, Some(search));
        let mut chooser = WorkspaceChooser::default();
        chooser.open_features(None);
        let mut all = shell();
        all.extend(workspace_choices(MODAL, chooser, str::to_owned, |_| Availability::Available));
        let initial = workspace_choice_id(MODAL, Choice::Feature(Panel::Tools));
        let _ = host.reg.open_modal(host.reg.stamp(), MODAL, Some(initial));
        ok(frame.reconcile(Scope::Modal(MODAL), all, vec![Mount::Retain(PLUGIN)]))?;
        let cover = host.install(&mut frame)?;
        assert!(cover.panel(Panel::Actions).is_none());
        assert!(host.reg.binding(search).is_none());
        assert_eq!(
            frame.validate_local(host.reg.stamp(), Scope::Modal(MODAL), Some(search), local),
            Err(Error::Covered(PLUGIN))
        );
        assert_eq!(host.reg.close_modal(host.reg.stamp(), MODAL), Route::Focus(Some(search)));
        ok(frame.refresh_shell(Scope::Workspace, shell()))?;
        let restored = host.install(&mut frame)?;
        let panel = some(restored.panel(Panel::Actions), "restored plugin")?;
        assert_eq!(panel.handle(search), Some(&search_handle));
        assert_eq!(ok(panel.focused_id(host.reg.stamp(), Scope::Workspace, host.reg.focused()))?, Some(search));
        assert_eq!(
            frame.validate_local(host.reg.stamp(), Scope::Workspace, Some(search), local),
            Err(Error::StaleFrame)
        );
        let fresh = some(
            ok(frame.local_after_route(host.reg.stamp(), Scope::Workspace, Some(search), search))?,
            "fresh local admission",
        )?;
        assert_eq!(fresh.stamp().owner, PLUGIN);
        ok(frame.validate_local(host.reg.stamp(), Scope::Workspace, Some(search), fresh))?;
        assert_eq!(panel.local(host.reg.stamp(), Scope::Workspace, Some(search), search), Ok(fresh));
        Ok(())
    }

    #[test]
    fn rejects_duplicate_owner_and_replayed_publication_without_rearming_action_bank() -> Check {
        let inv = inventory()?;
        let mut gate = plugin::Gate::default();
        let first = view(&mut gate, &inv, PLUGIN, true)?;
        let mut frame = ok(Frame::assemble(Scope::Workspace, shell(), vec![contribution(&first, ONE)?]))?;
        let mut host = HostRegistry::default();
        let _ = host.install(&mut frame)?;
        let id = action_id(&first)?;
        let old = host.reg.stamp();
        let same = view(&mut gate, &inv, PLUGIN, true)?;
        assert_eq!(
            frame.reconcile(Scope::Workspace, shell(), vec![Mount::Publish(contribution(&same, ONE)?)]),
            Err(Error::StalePublication(PLUGIN))
        );
        assert!(matches!(frame.take_after_redeem(old, Scope::Workspace, Some(id), id), Err(Error::InvalidFrame)));
        let fresh = view(&mut gate, &inv, NEXT, true)?;
        let new = contribution(&fresh, ONE)?;
        let duplicate = contribution(&fresh, TWO)?;
        assert_eq!(
            frame.reconcile(Scope::Workspace, shell(), vec![Mount::Publish(new), Mount::Publish(duplicate)]),
            Err(Error::DuplicateOwner(NEXT))
        );
        let new = contribution(&fresh, ONE)?;
        assert_eq!(
            frame.reconcile(Scope::Workspace, shell(), vec![Mount::Retain(PLUGIN), Mount::Publish(new)]),
            Err(Error::DuplicatePanel(Panel::Actions))
        );
        // Actual removal retires the owner. A new panel publication cannot
        // revive it even if it reuses the same display name and control key.
        ok(frame.reconcile(Scope::Workspace, shell(), vec![]))?;
        let _ = host.install(&mut frame)?;
        assert_eq!(
            frame.reconcile(Scope::Workspace, shell(), vec![Mount::Publish(contribution(&same, TWO)?)]),
            Err(Error::RetiredOwner(PLUGIN))
        );
        ok(frame.reconcile(Scope::Workspace, shell(), vec![Mount::Publish(contribution(&fresh, ONE)?)]))?;
        let _ = host.install(&mut frame)?;
        assert!(host.reg.binding(id).is_none());
        assert!(matches!(
            frame.take_after_redeem(host.reg.stamp(), Scope::Workspace, Some(id), id),
            Err(Error::UnknownControl(_))
        ));
        Ok(())
    }

    #[test]
    fn missing_disabled_and_aliased_bindings_fail_closed_without_unknown_owner_fallback() -> Check {
        // Use the actual feature chooser's disabled control declarations as
        // an isolated contribution; this is not a claimed mounted Settings view.
        let mut chooser = WorkspaceChooser::default();
        chooser.open_features(None);
        let controls = workspace_choices(MODAL, chooser, str::to_owned, |_| Availability::Unavailable("No controller"));
        let id = some(controls.first(), "disabled row")?.id;
        let entries = controls.into_iter().map(|control| Entry::<Original> { control, activation: None }).collect();
        let modal = ok(Contribution::new(
            Panel::Settings,
            PanelStamp { owner: MODAL, publication: ONE },
            Scope::Modal(MODAL),
            50,
            entries,
        ))?;
        let mut frame = ok(Frame::assemble(Scope::Modal(MODAL), shell(), vec![modal]))?;
        let mut host = HostRegistry::default();
        let _ = host.reg.open_modal(host.reg.stamp(), MODAL, None);
        let b = host.install(&mut frame)?;
        let panel = some(b.panel(Panel::Settings), "modal contribution")?;
        assert!(panel.handle(id).is_none());
        assert!(panel.focus_handles().is_empty());
        assert!(matches!(
            frame.take_after_redeem(host.reg.stamp(), Scope::Modal(MODAL), Some(id), id),
            Err(Error::Disabled(_))
        ));
        let old_stamp = host.reg.stamp();
        // Reusing the same registry EventStamp after a new render reconciliation
        // is not permission to rebind, even if the declared controls match.
        ok(frame.refresh_shell(Scope::Modal(MODAL), shell()))?;
        assert!(matches!(
            frame.bind(old_stamp, Scope::Modal(MODAL), |id| binding(&host.reg, id)),
            Err(Error::StaleFrame)
        ));
        let _ = host.install(&mut frame)?;
        // Current real registry handle is deliberately removed only from this
        // negative lookup; the bridge must fail rather than invent a fallback.
        ok(frame.refresh_shell(Scope::Modal(MODAL), shell()))?;
        host.frame += 1;
        ok(host.reg.replace_frame(host.frame, ok(frame.controls())?, |_| 900))?;
        assert!(matches!(
            frame.bind(host.reg.stamp(), Scope::Modal(MODAL), |candidate| if candidate == id {
                None
            } else {
                binding(&host.reg, candidate)
            }),
            Err(Error::MissingBinding(_))
        ));
        assert!(matches!(
            frame.take_after_redeem(host.reg.stamp(), Scope::Modal(MODAL), Some(id), id),
            Err(Error::StaleFrame)
        ));
        // Now verify a distinct actual enabled panel and shell handle cannot
        // be substituted into an alias by a malformed binding lookup.
        let inv = inventory()?;
        let mut gate = plugin::Gate::default();
        let v = view(&mut gate, &inv, NEXT, true)?;
        let _ = host.reg.close_modal(host.reg.stamp(), MODAL);
        ok(frame.reconcile(Scope::Workspace, shell(), vec![Mount::Publish(contribution(&v, ONE)?)]))?;
        host.frame += 1;
        ok(host.reg.replace_frame(host.frame, ok(frame.controls())?, |_| {
            host.handle += 1;
            host.handle
        }))?;
        host.reg.cancel();
        frame.cancel_required = false;
        let shell_id = workspace_trigger_id(SHELL, true);
        let shell_handle = some(some(binding(&host.reg, shell_id), "shell binding")?.handle, "shell handle")?;
        assert!(matches!(
            frame.bind(host.reg.stamp(), Scope::Workspace, |candidate| {
                let mut b = binding(&host.reg, candidate)?;
                if candidate == v.search_id() {
                    b.handle = Some(shell_handle);
                }
                Some(b)
            }),
            Err(Error::AliasedHandle(_))
        ));
        assert!(matches!(
            frame.take_after_redeem(host.reg.stamp(), Scope::Workspace, Some(shell_id), shell_id),
            Err(Error::StaleFrame)
        ));
        Ok(())
    }

    #[test]
    fn malformed_visibility_roles_and_order_never_produce_mounted_actions() -> Check {
        let control = some(
            workspace_triggers(PLUGIN, "Actual trigger".into(), "Features".into(), 0).first().cloned(),
            "real focus control",
        )?;
        let id = control.id;
        let stamp = PanelStamp { owner: PLUGIN, publication: ONE };
        let build = |control: Control, activation: Option<()>, offset: u32| {
            Contribution::new(Panel::Actions, stamp, Scope::Workspace, offset, vec![Entry { control, activation }])
        };
        assert!(matches!(build(control.clone(), None, 0), Err(Error::InvalidControl(got)) if got == id));
        let mut hidden = control.clone();
        hidden.visible = false;
        assert!(matches!(build(hidden, Some(()), 0), Err(Error::InvalidControl(got)) if got == id));
        let mut disabled = control.clone();
        disabled.enabled = false;
        assert!(matches!(build(disabled.clone(), Some(()), 0), Err(Error::InvalidControl(got)) if got == id));
        let _ = ok(build(disabled, None, 0))?;
        let mut canvas = control.clone();
        canvas.role = Role::Canvas;
        assert!(matches!(build(canvas, None, 0), Err(Error::InvalidControl(got)) if got == id));
        let mut overflow = control.clone();
        overflow.tab_order = u32::MAX;
        assert!(matches!(build(overflow, Some(()), 1), Err(Error::OrderExhausted(got)) if got == id));
        assert!(matches!(
            Contribution::new(
                Panel::Actions,
                stamp,
                Scope::Modal(MODAL),
                0,
                vec![Entry { control: control.clone(), activation: Some(()) }]
            ),
            Err(Error::WrongScope(PLUGIN))
        ));
        assert!(
            matches!(Contribution::new(Panel::Actions, stamp, Scope::Workspace, 0, vec![Entry { control: control.clone(), activation: Some(()) }, Entry { control: control.clone(), activation: Some(()) }]), Err(Error::DuplicateIdentity(got)) if got == id)
        );
        let wrapped = ok(build(control, Some(()), 100))?.map_activation(|()| 9_u32);
        let mut frame = ok(Frame::assemble(Scope::Workspace, shell(), vec![wrapped]))?;
        let mut host = HostRegistry::default();
        let _ = host.install(&mut frame)?;
        let shell_id = workspace_trigger_id(SHELL, true);
        host.focus(shell_id)?;
        assert_eq!(host.enter(false), Route::Consume);
        let Route::Activate(ticket) = host.enter(true) else {
            return Err("expected existing shell activation".into());
        };
        assert_eq!(host.reg.redeem(ticket), Some(shell_id));
        assert!(
            ok(frame.take_after_redeem(host.reg.stamp(), Scope::Workspace, host.reg.focused(), shell_id))?.is_none()
        );
        host.focus(id)?;
        assert_eq!(host.enter(false), Route::Consume);
        let route = host.enter(true);
        assert_eq!(host.take(&mut frame, route)?.action, 9);
        Ok(())
    }
}
