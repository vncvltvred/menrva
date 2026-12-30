//! Window-local focus and keyboard ownership. No document, renderer or GPUI dependency.
//!
//! Semantic identity survives rerendering and translation. An owner epoch must never be
//! reused when the logical owner (document, modal, panel, or row) is replaced.

use std::collections::BTreeSet;
use std::num::NonZeroU64;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct OwnerEpoch(pub NonZeroU64);

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
pub struct FocusId {
    pub owner: OwnerEpoch,
    pub control: u64,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Scope {
    Workspace,
    Modal(OwnerEpoch),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Role {
    Button,
    Toggle,
    Tab,
    TextField,
    Composite,
    Canvas,
}

impl Role {
    pub const fn activates(self) -> bool {
        matches!(self, Self::Button | Self::Toggle | Self::Tab)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Control {
    pub id: FocusId,
    pub scope: Scope,
    pub role: Role,
    /// Stable localization message key (never a translated identifier).
    pub label_key: &'static str,
    /// The currently resolved, human-readable accessible name.
    pub label: String,
    pub tab_order: u32,
    pub visible: bool,
    pub enabled: bool,
}

impl Control {
    const fn eligible(&self) -> bool {
        self.visible && self.enabled
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum FrameError {
    Stale,
    DuplicateIdentity(FocusId),
    MissingLabel(FocusId),
}

/// Identity of the frame and modal/window routing boundary that installed a native callback.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EventStamp {
    frame: u64,
    boundary: u64,
}

impl EventStamp {
    /// GPUI's internal accessibility node follows the element ID path.
    /// Retire that node on modal/window boundaries, not ordinary repaint.
    /// This is identity only; it neither grants nor checks input admission.
    pub(crate) fn native_element_id(self, author_id: &str) -> String {
        format!("{author_id}-boundary-{}", self.boundary)
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Origin {
    Pointer,
    Keyboard,
    Assistive,
    Programmatic,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Key {
    Tab,
    Enter,
    Space,
    Escape,
    Other,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Modifiers {
    pub shift: bool,
    /// Control, command/super, Alt, or any other shortcut modifier.
    pub other: bool,
}

impl Modifiers {
    const fn plain(self) -> bool {
        !self.shift && !self.other
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ShortcutScope {
    /// Explicit application chrome command (not an arbitrary key press).
    App,
    Document,
    Tool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Shortcut {
    pub scope: ShortcutScope,
    /// Explicitly repeatable incremental actions, not a default for every binding.
    pub repeatable: bool,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct KeyDown {
    pub key: Key,
    pub modifiers: Modifiers,
    pub held: bool,
    /// Either an ongoing IME composition or an event that prefers character input.
    pub composing: bool,
    pub shortcut: Option<Shortcut>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Decision {
    /// Consume at the focus router. Do not dispatch a second action.
    Handled,
    /// Give input exclusively to this focused owner (e.g. text/IME or a composite).
    Owner(FocusId),
    /// Synchronize the native focus. None means no eligible control in the active scope.
    Focus(Option<FocusId>),
    /// Route one explicit intent to the current owner. Revalidate in the action dispatcher.
    Activate(FocusId),
    /// Ask the modal owner to dismiss; do not close automatically.
    Dismiss(OwnerEpoch),
    /// Forward this already-classified shortcut to its existing dispatcher, not raw key handlers.
    Shortcut(ShortcutScope),
}

#[derive(Clone, Copy, Debug)]
struct Modal {
    owner: OwnerEpoch,
    restore: Option<FocusId>,
}

#[derive(Clone, Copy, Debug)]
struct Pending {
    id: FocusId,
    key: Key,
    role: Role,
}

#[derive(Debug)]
pub struct FocusModel {
    frame: u64,
    boundary: u64,
    controls: Vec<Control>,
    modals: Vec<Modal>,
    last_modal: Option<OwnerEpoch>,
    focused: Option<FocusId>,
    focus_visible: bool,
    active_window: bool,
    pending: Option<Pending>,
    local_presses: Vec<(Key, FocusId)>,
}

impl Default for FocusModel {
    fn default() -> Self {
        Self {
            frame: 0,
            boundary: 0,
            controls: Vec::new(),
            modals: Vec::new(),
            last_modal: None,
            focused: None,
            focus_visible: false,
            active_window: true,
            pending: None,
            local_presses: Vec::new(),
        }
    }
}

impl FocusModel {
    pub fn frame(&self) -> u64 {
        self.frame
    }

    pub fn stamp(&self) -> EventStamp {
        EventStamp { frame: self.frame, boundary: self.boundary }
    }

    fn current(&self, stamp: EventStamp) -> bool {
        self.boundary != u64::MAX && self.active_window && self.stamp() == stamp
    }

    fn advance_boundary(&mut self) {
        // Never wrap into a previously issued callback stamp. In the exhausted state
        // native requests are rejected until a fresh window model is created.
        self.boundary = self.boundary.saturating_add(1);
        self.cancel_activation();
    }

    pub fn scope(&self) -> Scope {
        self.modals.last().map_or(Scope::Workspace, |m| Scope::Modal(m.owner))
    }

    pub fn focused(&self) -> Option<FocusId> {
        self.focused
    }

    pub fn focus_visible(&self, id: FocusId) -> bool {
        self.active_window && self.focus_visible && self.focused == Some(id)
    }

    /// Report the active subtree only. Hidden and covered controls must not enter the
    /// native accessibility tree. Disabled visible controls retain their names.
    pub fn exposed_controls(&self) -> impl DoubleEndedIterator<Item = &Control> {
        self.controls.iter().filter(|control| control.scope == self.scope() && control.visible)
    }

    fn eligible(&self, id: FocusId) -> Option<&Control> {
        self.exposed_controls().find(|control| control.id == id && control.eligible())
    }

    fn boundary(&self, reverse: bool) -> Option<FocusId> {
        let mut targets = self.exposed_controls().filter(|c| c.eligible());
        if reverse { targets.next_back() } else { targets.next() }.map(|c| c.id)
    }

    fn move_focus(&mut self, target: Option<FocusId>, origin: Origin) -> Decision {
        if self.focused != target {
            self.cancel_activation();
            self.focused = target;
        }
        match origin {
            Origin::Pointer => {
                self.focus_visible = false;
                self.cancel_activation();
            }
            Origin::Keyboard | Origin::Assistive => self.focus_visible = true,
            Origin::Programmatic => {}
        }
        Decision::Focus(target)
    }

    /// Reconcile a complete, monotonically numbered frame before painting or routing events.
    /// Rejection is atomic; no partially installed registry. Equal tab orders use registration
    /// order (not translated labels). Preserve the current owner if it remains eligible.
    pub fn replace_controls(&mut self, frame: u64, mut controls: Vec<Control>) -> Result<Decision, FrameError> {
        if frame <= self.frame {
            return Err(FrameError::Stale);
        }
        let mut seen = BTreeSet::new();
        for control in &controls {
            if !seen.insert(control.id) {
                return Err(FrameError::DuplicateIdentity(control.id));
            }
            if control.label_key.trim().is_empty() || control.label.trim().is_empty() {
                return Err(FrameError::MissingLabel(control.id));
            }
        }
        let old_role = self.focused.and_then(|id| self.eligible(id)).map(|c| c.role);
        controls.sort_by_key(|control| control.tab_order);
        self.frame = frame;
        self.controls = controls;
        let target = self.focused.filter(|id| self.eligible(*id).is_some()).or_else(|| self.boundary(false));
        // A control changing from an activation role to a different role cannot receive
        // a pending activation merely because its id is unchanged.
        if target.and_then(|id| self.eligible(id)).map(|c| c.role) != old_role
            || self.pending.is_some_and(|p| !self.eligible(p.id).is_some_and(|c| c.role == p.role))
        {
            self.cancel_activation();
        }
        Ok(self.move_focus(target, Origin::Programmatic))
    }

    /// Open a new modal ownership epoch. Owner IDs are allocated monotonically, including
    /// nested and reopened dialogs. The caller may register its controls in the next frame;
    /// an empty modal owns all input until that frame arrives.
    pub fn open_modal(&mut self, owner: OwnerEpoch, initial: Option<FocusId>) -> Decision {
        if !self.active_window || self.last_modal.is_some_and(|last| owner <= last) {
            return Decision::Handled;
        }
        self.last_modal = Some(owner);
        self.modals.push(Modal { owner, restore: self.focused });
        self.advance_boundary();
        let target = initial.filter(|id| self.eligible(*id).is_some()).or_else(|| self.boundary(false));
        self.move_focus(target, Origin::Keyboard)
    }

    /// Only the current modal owner may close. Restore the exact previous owner if
    /// it is still visible and enabled; never rebind by a row number or the label.
    pub fn close_modal(&mut self, owner: OwnerEpoch) -> Decision {
        if self.modals.last().is_none_or(|modal| modal.owner != owner) {
            return Decision::Handled;
        }
        let Some(modal) = self.modals.pop() else {
            return Decision::Handled;
        };
        self.advance_boundary();
        let target = modal.restore.filter(|id| self.eligible(*id).is_some()).or_else(|| self.boundary(false));
        self.move_focus(target, Origin::Programmatic)
    }

    /// Apply a native focus observation/request only against the frame and routing
    /// boundary that generated it.
    /// An old handle, covered control, disabled or hidden control cannot acquire focus.
    pub fn request_focus(&mut self, stamp: EventStamp, id: FocusId, origin: Origin) -> Decision {
        if !self.current(stamp) || self.eligible(id).is_none() {
            return Decision::Handled;
        }
        self.move_focus(Some(id), origin)
    }

    /// The registry has just mounted the first complete frame of this exact
    /// modal. Preserve its already-chosen logical initial target even if the
    /// OS window deactivated before that frame. This is lifecycle state only:
    /// native request/activation/key admission still requires an active window.
    pub(crate) fn mount_modal_initial(&mut self, stamp: EventStamp, owner: OwnerEpoch, id: FocusId) -> Decision {
        if self.boundary == u64::MAX
            || self.stamp() != stamp
            || self.scope() != Scope::Modal(owner)
            || id.owner != owner
            || self.eligible(id).is_none()
        {
            return Decision::Handled;
        }
        self.move_focus(Some(id), Origin::Keyboard)
    }

    /// An OS blur interrupts held keys, including a down/up pair that straddles refocus.
    /// The logical target is retained for native restoration, but cannot receive input while inactive.
    pub fn set_window_active(&mut self, active: bool) {
        if self.active_window != active {
            self.active_window = active;
            self.advance_boundary();
        }
    }

    /// Pointer and assistive activation share the same validity check; the keyboard
    /// path uses key_down/key_up instead of synthesizing another native click.
    pub fn activate(&mut self, stamp: EventStamp, id: FocusId, origin: Origin) -> Decision {
        if !matches!(origin, Origin::Pointer | Origin::Assistive)
            || !self.current(stamp)
            || !self.eligible(id).is_some_and(|c| c.role.activates())
        {
            return Decision::Handled;
        }
        self.cancel_activation();
        self.move_focus(Some(id), origin);
        Decision::Activate(id)
    }

    /// When the rendered active-scope container itself has native focus,
    /// traversal enters the scope at its boundary, not at the last logical
    /// control. The native adapter must first prove actual fallback ownership.
    pub(crate) fn enter_from_fallback(&mut self, stamp: EventStamp, reverse: bool) -> Decision {
        if !self.current(stamp) {
            return Decision::Handled;
        }
        self.cancel_activation();
        self.move_focus(self.boundary(reverse), Origin::Keyboard)
    }

    fn tab(&mut self, reverse: bool) -> Decision {
        let current = self.focused;
        let target = {
            let targets = self.exposed_controls().filter(|c| c.eligible()).map(|c| c.id);
            if reverse {
                targets.rev().skip_while(|id| Some(*id) != current).nth(1)
            } else {
                targets.skip_while(|id| Some(*id) != current).nth(1)
            }
        };
        let target = target.or_else(|| self.boundary(reverse));
        self.move_focus(target, Origin::Keyboard)
    }

    pub fn key_down(&mut self, event: KeyDown, document_ready: bool) -> Decision {
        if !self.active_window {
            return Decision::Handled;
        }
        let role = self.focused.and_then(|id| self.eligible(id)).map(|c| c.role);
        // IME composition, including Enter/Escape/Tab and AltGr, owns the keystroke.
        if event.composing {
            self.cancel_activation();
            return if role == Some(Role::TextField) { self.owner_down(event.key) } else { Decision::Handled };
        }
        if self.focused.is_some() {
            self.focus_visible = true;
        }
        // Preserve a clean press across repeats but invalidate it on another key,
        // modifier, or synthetic duplicate down.
        if self.pending.is_some_and(|p| !(p.key == event.key && event.held && event.modifiers.plain())) {
            self.pending = None;
        }
        if event.key == Key::Tab && !event.modifiers.other {
            self.cancel_activation();
            return self.tab(event.modifiers.shift);
        }
        if role == Some(Role::TextField) {
            return self.owner_down(event.key);
        }
        if event.key == Key::Escape
            && event.modifiers.plain()
            && let Scope::Modal(owner) = self.scope()
        {
            return if event.held { Decision::Handled } else { Decision::Dismiss(owner) };
        }
        if matches!(event.key, Key::Enter | Key::Space) && event.modifiers.plain() && role.is_some_and(Role::activates)
        {
            self.focus_visible = true;
            if !event.held
                && let (Some(id), Some(role)) = (self.focused, role)
            {
                self.pending = Some(Pending { id, key: event.key, role });
            }
            return Decision::Handled;
        }
        if let Some(shortcut) = event.shortcut {
            let allowed = self.scope() == Scope::Workspace
                && match shortcut.scope {
                    ShortcutScope::App => matches!(role, Some(Role::Canvas | Role::Button | Role::Toggle | Role::Tab)),
                    ShortcutScope::Document | ShortcutScope::Tool => role == Some(Role::Canvas) && document_ready,
                };
            // A recognized shortcut blocked by an owner is NOT allowed to fall through
            // into a raw canvas/tool handler. Text and composites may still edit locally.
            if allowed {
                return if !event.held || shortcut.repeatable {
                    Decision::Shortcut(shortcut.scope)
                } else {
                    Decision::Handled
                };
            }
            return if role == Some(Role::Composite) { self.owner_down(event.key) } else { Decision::Handled };
        }
        self.owner_down(event.key)
    }

    // Only recognized local key presses can release through this router. Arbitrary
    // other physical keys stay in the native router, where their real identities exist.
    fn owner_down(&mut self, key: Key) -> Decision {
        let Some(id) = self.focused else { return Decision::Handled };
        if key != Key::Other && !self.local_presses.contains(&(key, id)) {
            self.local_presses.push((key, id));
        }
        Decision::Owner(id)
    }

    pub fn key_up(&mut self, key: Key, modifiers: Modifiers) -> Decision {
        if !self.active_window {
            self.pending = None;
            return Decision::Handled;
        }
        if let Some(press) = self.pending.take() {
            if key == press.key
                && modifiers.plain()
                && self.focused == Some(press.id)
                && self.eligible(press.id).is_some_and(|c| c.role == press.role)
            {
                return Decision::Activate(press.id);
            }
            return Decision::Handled;
        }
        let owner = self.local_presses.iter().find(|(pressed, _)| *pressed == key).map(|(_, id)| *id);
        self.local_presses.retain(|(pressed, _)| *pressed != key);
        if owner.is_some() && owner == self.focused {
            owner.map_or(Decision::Handled, Decision::Owner)
        } else {
            Decision::Handled
        }
    }

    /// Cancel pending keyboard activation on native input cancellation or modifier change.
    pub fn cancel_activation(&mut self) {
        self.pending = None;
        self.local_presses.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const WORKSPACE: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN);
    const MODAL: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN.saturating_add(1));
    const NESTED: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN.saturating_add(2));
    const REPLACEMENT: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN.saturating_add(3));

    const fn id(owner: OwnerEpoch, control: u64) -> FocusId {
        FocusId { owner, control }
    }

    const LAYOUT: FocusId = id(WORKSPACE, 1);
    const CANVAS: FocusId = id(WORKSPACE, 2);
    const TOOL: FocusId = id(WORKSPACE, 3);
    const SEARCH: FocusId = id(MODAL, 1);
    const APPLY: FocusId = id(MODAL, 2);
    const CANCEL: FocusId = id(MODAL, 3);
    const INNER: FocusId = id(NESTED, 1);

    fn control(id: FocusId, scope: Scope, role: Role, label: &'static str, order: u32) -> Control {
        Control {
            id,
            scope,
            role,
            label_key: label,
            label: label.into(),
            tab_order: order,
            visible: true,
            enabled: true,
        }
    }

    fn nodes() -> Vec<Control> {
        vec![
            control(CANVAS, Scope::Workspace, Role::Canvas, "Drawing canvas", 20),
            control(LAYOUT, Scope::Workspace, Role::Tab, "Studio layout", 10),
            control(TOOL, Scope::Workspace, Role::Toggle, "Brush tool", 30),
            control(APPLY, Scope::Modal(MODAL), Role::Button, "Apply", 20),
            control(SEARCH, Scope::Modal(MODAL), Role::TextField, "Search", 10),
            control(CANCEL, Scope::Modal(MODAL), Role::Button, "Cancel", 30),
            control(INNER, Scope::Modal(NESTED), Role::Button, "Confirm", 10),
        ]
    }

    fn model() -> FocusModel {
        let mut focus = FocusModel::default();
        assert_eq!(focus.replace_controls(1, nodes()), Ok(Decision::Focus(Some(LAYOUT))));
        focus
    }

    const fn down(key: Key) -> KeyDown {
        KeyDown {
            key,
            modifiers: Modifiers { shift: false, other: false },
            held: false,
            composing: false,
            shortcut: None,
        }
    }

    fn shortcut(scope: ShortcutScope, held: bool, repeatable: bool) -> KeyDown {
        KeyDown {
            key: Key::Other,
            modifiers: Modifiers { other: true, ..Modifiers::default() },
            held,
            shortcut: Some(Shortcut { scope, repeatable }),
            ..down(Key::Other)
        }
    }

    #[test]
    fn inactive_modal_initial_lifecycle_does_not_weaken_native_input_admission() {
        let mut focus = model();
        let mut controls = nodes();
        let foreign = id(WORKSPACE, 42);
        controls.push(control(foreign, Scope::Modal(MODAL), Role::Button, "Foreign owner", 40));
        assert_eq!(focus.replace_controls(2, controls), Ok(Decision::Focus(Some(LAYOUT))));
        assert_eq!(focus.open_modal(MODAL, None), Decision::Focus(Some(SEARCH)));
        let active = focus.stamp();
        focus.set_window_active(false);
        let stamp = focus.stamp();
        assert_eq!(focus.mount_modal_initial(active, MODAL, APPLY), Decision::Handled);
        assert_eq!(focus.mount_modal_initial(stamp, NESTED, INNER), Decision::Handled);
        assert_eq!(focus.mount_modal_initial(stamp, MODAL, foreign), Decision::Handled);
        assert_eq!(focus.mount_modal_initial(stamp, MODAL, APPLY), Decision::Focus(Some(APPLY)));
        assert!(!focus.focus_visible(APPLY));
        assert_eq!(focus.request_focus(stamp, SEARCH, Origin::Assistive), Decision::Handled);
        assert_eq!(focus.activate(stamp, APPLY, Origin::Assistive), Decision::Handled);
        assert_eq!(focus.key_down(down(Key::Enter), true), Decision::Handled);
        assert_eq!(focus.key_up(Key::Enter, Modifiers::default()), Decision::Handled);
        focus.set_window_active(true);
        assert_eq!(focus.focused(), Some(APPLY));
        assert!(focus.focus_visible(APPLY));
        assert_eq!(focus.mount_modal_initial(stamp, MODAL, SEARCH), Decision::Handled);
        assert_eq!(focus.close_modal(MODAL), Decision::Focus(Some(LAYOUT)));
    }

    #[test]
    fn tab_order_wraps_skipping_disabled_and_hidden_controls() {
        let mut registry = nodes();
        for node in &mut registry {
            if node.id == CANVAS {
                node.enabled = false;
            }
            if node.id == TOOL {
                node.visible = false;
            }
        }
        registry.push(control(id(WORKSPACE, 9), Scope::Workspace, Role::Button, "Gallery", 40));
        let mut focus = model();
        assert_eq!(focus.replace_controls(2, registry), Ok(Decision::Focus(Some(LAYOUT))));
        let next = id(WORKSPACE, 9);
        assert_eq!(focus.key_down(down(Key::Tab), true), Decision::Focus(Some(next)));
        assert_eq!(focus.key_down(down(Key::Tab), true), Decision::Focus(Some(LAYOUT)));
        let reverse = KeyDown { modifiers: Modifiers { shift: true, other: false }, ..down(Key::Tab) };
        assert_eq!(focus.key_down(reverse, true), Decision::Focus(Some(next)));
        assert!(focus.focus_visible(next));
        assert!(!focus.focus_visible(LAYOUT));
        assert!(focus.exposed_controls().any(|c| c.id == CANVAS && !c.enabled));
        assert!(!focus.exposed_controls().any(|c| c.id == TOOL));
    }

    #[test]
    fn stable_equal_tab_orders_follow_registration_not_label_or_id() {
        let mut focus = FocusModel::default();
        let first = control(TOOL, Scope::Workspace, Role::Button, "Z", 0);
        let next = control(LAYOUT, Scope::Workspace, Role::Button, "A", 0);
        assert_eq!(focus.replace_controls(1, vec![first, next]), Ok(Decision::Focus(Some(TOOL))));
        assert_eq!(focus.key_down(down(Key::Tab), false), Decision::Focus(Some(LAYOUT)));
    }

    #[test]
    fn nested_modal_isolates_focus_and_restores_exact_predecessor() {
        let mut focus = model();
        assert_eq!(focus.request_focus(focus.stamp(), TOOL, Origin::Pointer), Decision::Focus(Some(TOOL)));
        let before_modal = focus.stamp();
        assert_eq!(focus.open_modal(MODAL, Some(APPLY)), Decision::Focus(Some(APPLY)));
        let stamp = focus.stamp();
        assert!(focus.exposed_controls().all(|c| c.scope == Scope::Modal(MODAL)));
        assert_eq!(focus.request_focus(stamp, TOOL, Origin::Assistive), Decision::Handled);
        assert_eq!(focus.activate(stamp, TOOL, Origin::Pointer), Decision::Handled);
        assert_eq!(focus.key_down(down(Key::Tab), true), Decision::Focus(Some(CANCEL)));
        assert_eq!(focus.key_down(down(Key::Tab), true), Decision::Focus(Some(SEARCH)));
        assert_eq!(focus.open_modal(NESTED, None), Decision::Focus(Some(INNER)));
        assert_eq!(focus.close_modal(MODAL), Decision::Handled);
        assert_eq!(focus.key_down(down(Key::Tab), true), Decision::Focus(Some(INNER)));
        assert_eq!(focus.close_modal(NESTED), Decision::Focus(Some(SEARCH)));
        assert_eq!(focus.close_modal(MODAL), Decision::Focus(Some(TOOL)));
        assert_eq!(focus.open_modal(MODAL, None), Decision::Handled);
        // Even without a new render, a callback from before a scope boundary cannot act.
        assert_eq!(focus.activate(stamp, TOOL, Origin::Pointer), Decision::Handled);
        assert_eq!(focus.activate(before_modal, TOOL, Origin::Pointer), Decision::Handled);
    }

    #[test]
    fn empty_modal_never_falls_through_to_canvas() {
        let mut focus = model();
        assert_eq!(focus.open_modal(REPLACEMENT, Some(CANVAS)), Decision::Focus(None));
        assert_eq!(focus.key_down(down(Key::Tab), true), Decision::Focus(None));
        assert_eq!(focus.key_down(shortcut(ShortcutScope::Document, false, true), true), Decision::Handled);
        assert_eq!(focus.key_down(down(Key::Escape), true), Decision::Dismiss(REPLACEMENT));
        assert_eq!(focus.key_down(KeyDown { held: true, ..down(Key::Escape) }, true), Decision::Handled);
        assert_eq!(focus.close_modal(REPLACEMENT), Decision::Focus(Some(LAYOUT)));
    }

    #[test]
    fn deleted_or_disabled_restoration_owner_uses_current_deterministic_fallback() {
        let mut focus = model();
        assert_eq!(focus.request_focus(focus.stamp(), TOOL, Origin::Keyboard), Decision::Focus(Some(TOOL)));
        assert_eq!(focus.open_modal(MODAL, None), Decision::Focus(Some(SEARCH)));
        let mut registry = nodes();
        registry.retain(|c| c.id != TOOL);
        // Same label and logical control number, but a different owner epoch.
        registry.push(control(id(REPLACEMENT, TOOL.control), Scope::Workspace, Role::Toggle, "Brush tool", 30));
        assert_eq!(focus.replace_controls(2, registry), Ok(Decision::Focus(Some(SEARCH))));
        assert_eq!(focus.close_modal(MODAL), Decision::Focus(Some(LAYOUT)));
        assert_eq!(focus.request_focus(focus.stamp(), TOOL, Origin::Pointer), Decision::Handled);
        assert_eq!(focus.request_focus(focus.stamp(), CANVAS, Origin::Keyboard), Decision::Focus(Some(CANVAS)));
        assert_eq!(focus.open_modal(NESTED, None), Decision::Focus(Some(INNER)));
        let mut registry = nodes();
        for c in &mut registry {
            if c.id == CANVAS {
                c.enabled = false;
            }
        }
        assert_eq!(focus.replace_controls(3, registry), Ok(Decision::Focus(Some(INNER))));
        assert_eq!(focus.close_modal(NESTED), Decision::Focus(Some(LAYOUT)));
    }

    #[test]
    fn stale_frame_duplicate_id_or_blank_label_is_rejected_atomically() {
        let mut focus = model();
        let before = focus.stamp();
        assert_eq!(focus.replace_controls(1, Vec::new()), Err(FrameError::Stale));
        let mut registry = nodes();
        registry.push(control(CANVAS, Scope::Modal(NESTED), Role::Button, "Unrelated", 100));
        assert_eq!(focus.replace_controls(2, registry), Err(FrameError::DuplicateIdentity(CANVAS)));
        let mut registry = nodes();
        for c in &mut registry {
            if c.id == LAYOUT {
                c.label = " \t\n ".into();
            }
        }
        assert_eq!(focus.replace_controls(2, registry), Err(FrameError::MissingLabel(LAYOUT)));
        let mut registry = nodes();
        for c in &mut registry {
            if c.id == TOOL {
                c.label_key = "";
            }
        }
        assert_eq!(focus.replace_controls(2, registry), Err(FrameError::MissingLabel(TOOL)));
        assert_eq!(focus.stamp(), before);
        assert_eq!(focus.focused(), Some(LAYOUT));
        assert_eq!(focus.exposed_controls().count(), 3);
    }

    #[test]
    fn translated_names_do_not_change_focus_or_identity() {
        let mut focus = model();
        assert_eq!(focus.request_focus(focus.stamp(), TOOL, Origin::Keyboard), Decision::Focus(Some(TOOL)));
        let before = focus.stamp();
        let mut registry = nodes();
        for c in &mut registry {
            if c.id == TOOL {
                c.label = "ブラシ".into();
            }
            if c.id == LAYOUT {
                c.label = "استوديو".into();
            }
        }
        assert_eq!(focus.replace_controls(2, registry), Ok(Decision::Focus(Some(TOOL))));
        assert!(focus.exposed_controls().any(|c| c.id == TOOL && c.label == "ブラシ" && c.label_key == "Brush tool"));
        assert_eq!(focus.activate(before, TOOL, Origin::Assistive), Decision::Handled);
        assert_eq!(focus.activate(focus.stamp(), TOOL, Origin::Assistive), Decision::Activate(TOOL));
        assert!(focus.focus_visible(TOOL));
    }

    #[test]
    fn keyboard_only_activation_is_once_on_matching_release_not_repeat_or_click_echo() {
        let mut focus = model();
        let plain = Modifiers::default();
        assert_eq!(focus.key_down(down(Key::Enter), true), Decision::Handled);
        for _ in 0..50 {
            assert_eq!(focus.key_down(KeyDown { held: true, ..down(Key::Enter) }, true), Decision::Handled);
        }
        // Rerendering the same semantic control does not drop the clean press.
        assert_eq!(focus.replace_controls(2, nodes()), Ok(Decision::Focus(Some(LAYOUT))));
        assert_eq!(focus.key_up(Key::Enter, plain), Decision::Activate(LAYOUT));
        assert_eq!(focus.key_up(Key::Enter, plain), Decision::Handled);
        assert_eq!(focus.activate(focus.stamp(), LAYOUT, Origin::Keyboard), Decision::Handled);
        assert_eq!(focus.key_down(down(Key::Space), true), Decision::Handled);
        assert_eq!(focus.key_up(Key::Space, plain), Decision::Activate(LAYOUT));
        assert_eq!(focus.key_up(Key::Space, plain), Decision::Handled);
    }

    #[test]
    fn interrupted_press_cannot_activate_on_focus_aba_or_role_change() {
        let mut focus = model();
        assert_eq!(focus.key_down(down(Key::Enter), true), Decision::Handled);
        assert_eq!(focus.request_focus(focus.stamp(), CANVAS, Origin::Pointer), Decision::Focus(Some(CANVAS)));
        assert_eq!(focus.request_focus(focus.stamp(), LAYOUT, Origin::Keyboard), Decision::Focus(Some(LAYOUT)));
        assert_eq!(focus.key_up(Key::Enter, Modifiers::default()), Decision::Handled);
        assert_eq!(focus.key_down(down(Key::Enter), true), Decision::Handled);
        let mut registry = nodes();
        for c in &mut registry {
            if c.id == LAYOUT {
                c.role = Role::Toggle;
            }
        }
        assert_eq!(focus.replace_controls(2, registry), Ok(Decision::Focus(Some(LAYOUT))));
        assert_eq!(focus.key_up(Key::Enter, Modifiers::default()), Decision::Handled);
        assert_eq!(focus.key_down(down(Key::Enter), true), Decision::Handled);
        assert_eq!(focus.key_up(Key::Space, Modifiers::default()), Decision::Handled);
        assert_eq!(focus.key_up(Key::Enter, Modifiers::default()), Decision::Handled);
        assert_eq!(focus.key_down(down(Key::Space), true), Decision::Handled);
        focus.cancel_activation();
        assert_eq!(focus.key_up(Key::Space, Modifiers::default()), Decision::Handled);
    }

    #[test]
    fn blur_and_focus_restore_cancel_press_and_old_callbacks() {
        let mut focus = model();
        let stamp = focus.stamp();
        assert_eq!(focus.key_down(down(Key::Enter), true), Decision::Handled);
        focus.set_window_active(false);
        assert!(!focus.focus_visible(LAYOUT));
        assert_eq!(focus.key_down(down(Key::Tab), true), Decision::Handled);
        assert_eq!(focus.activate(stamp, LAYOUT, Origin::Assistive), Decision::Handled);
        focus.set_window_active(true);
        assert_eq!(focus.focused(), Some(LAYOUT));
        assert_eq!(focus.key_up(Key::Enter, Modifiers::default()), Decision::Handled);
        assert_eq!(focus.activate(stamp, LAYOUT, Origin::Pointer), Decision::Handled);
        assert_eq!(focus.activate(focus.stamp(), LAYOUT, Origin::Pointer), Decision::Activate(LAYOUT));
        assert!(!focus.focus_visible(LAYOUT));
        assert_eq!(focus.key_down(down(Key::Tab), true), Decision::Focus(Some(CANVAS)));
        assert!(focus.focus_visible(CANVAS));
    }

    #[test]
    fn typing_composition_and_clipboard_never_reach_global_document_shortcuts() {
        let mut focus = model();
        assert_eq!(focus.open_modal(MODAL, Some(SEARCH)), Decision::Focus(Some(SEARCH)));
        for scope in [ShortcutScope::App, ShortcutScope::Document, ShortcutScope::Tool] {
            assert_eq!(focus.key_down(shortcut(scope, false, false), true), Decision::Owner(SEARCH));
        }
        for key in [Key::Tab, Key::Space, Key::Enter, Key::Escape, Key::Other] {
            assert_eq!(focus.key_down(KeyDown { composing: true, ..down(key) }, true), Decision::Owner(SEARCH));
            assert_eq!(focus.focused(), Some(SEARCH));
        }
        assert_eq!(focus.key_down(down(Key::Escape), true), Decision::Owner(SEARCH));
        assert_eq!(focus.key_down(down(Key::Tab), true), Decision::Focus(Some(APPLY)));
        assert_eq!(focus.key_down(down(Key::Escape), true), Decision::Dismiss(MODAL));
        assert_eq!(focus.key_up(Key::Escape, Modifiers::default()), Decision::Handled);
    }

    #[test]
    fn shortcuts_require_the_right_scope_document_and_repeat_policy() {
        let mut focus = model();
        assert_eq!(
            focus.key_down(shortcut(ShortcutScope::App, false, false), false),
            Decision::Shortcut(ShortcutScope::App)
        );
        assert_eq!(focus.key_down(shortcut(ShortcutScope::Document, false, false), true), Decision::Handled);
        assert_eq!(focus.key_down(shortcut(ShortcutScope::Tool, false, false), true), Decision::Handled);
        assert_eq!(focus.request_focus(focus.stamp(), CANVAS, Origin::Keyboard), Decision::Focus(Some(CANVAS)));
        for scope in [ShortcutScope::Document, ShortcutScope::Tool] {
            assert_eq!(focus.key_down(shortcut(scope, false, true), false), Decision::Handled);
            assert_eq!(focus.key_down(shortcut(scope, false, false), true), Decision::Shortcut(scope));
            assert_eq!(focus.key_down(shortcut(scope, true, false), true), Decision::Handled);
            assert_eq!(focus.key_down(shortcut(scope, true, true), true), Decision::Shortcut(scope));
        }
        assert_eq!(focus.open_modal(MODAL, Some(APPLY)), Decision::Focus(Some(APPLY)));
        for scope in [ShortcutScope::App, ShortcutScope::Document, ShortcutScope::Tool] {
            assert_eq!(focus.key_down(shortcut(scope, false, true), true), Decision::Handled);
        }
    }

    #[test]
    fn canvas_space_release_does_not_cross_focus_or_modal_ownership() {
        let mut focus = model();
        assert_eq!(focus.request_focus(focus.stamp(), CANVAS, Origin::Pointer), Decision::Focus(Some(CANVAS)));
        assert_eq!(focus.key_down(down(Key::Space), true), Decision::Owner(CANVAS));
        assert_eq!(focus.key_up(Key::Space, Modifiers::default()), Decision::Owner(CANVAS));
        assert_eq!(focus.key_down(down(Key::Space), true), Decision::Owner(CANVAS));
        assert_eq!(focus.open_modal(MODAL, Some(APPLY)), Decision::Focus(Some(APPLY)));
        assert_eq!(focus.close_modal(MODAL), Decision::Focus(Some(CANVAS)));
        assert_eq!(focus.key_up(Key::Space, Modifiers::default()), Decision::Handled);
    }

    #[test]
    fn disabled_coverage_and_focus_only_navigation_never_emit_artwork_intents() {
        let mut registry = nodes();
        for c in &mut registry {
            if c.id == TOOL {
                c.enabled = false;
            }
        }
        let mut focus = model();
        assert_eq!(focus.replace_controls(2, registry), Ok(Decision::Focus(Some(LAYOUT))));
        let stamp = focus.stamp();
        let outcomes = [
            focus.activate(stamp, TOOL, Origin::Assistive),
            focus.request_focus(stamp, TOOL, Origin::Keyboard),
            focus.key_down(down(Key::Tab), true),
            focus.key_down(down(Key::Tab), true),
            focus.open_modal(MODAL, Some(SEARCH)),
            focus.key_down(shortcut(ShortcutScope::Tool, false, true), true),
            focus.key_down(down(Key::Tab), true),
            focus.key_up(Key::Enter, Modifiers::default()),
            focus.close_modal(MODAL),
        ];
        // The fake receiver accepts explicit activation/shortcut intents only. No focus,
        // ownership, Tab or dismissal outcome may mutate the document through this boundary.
        assert_eq!(outcomes.iter().filter(|d| matches!(d, Decision::Activate(_) | Decision::Shortcut(_))).count(), 0);
    }
}
