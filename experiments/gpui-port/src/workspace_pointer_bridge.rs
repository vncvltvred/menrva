//! Single-window shell bridge for the existing workspace splitter owner.
//! Capture ordering is established at the existing root element; canvas
//! cancellation, route qualification and geometry retirement remain the
//! actual Studio/worker's responsibility.

use crate::{
    dock_panel_host::DockPlan,
    workspace_pointer_owner::{
        CompletedResize, HandleStamp, Motion, PointerError, PointerRoute, Position, Press, WorkspaceAdmission,
        WorkspacePointerOwner,
    },
    workspace_splitter::{DockTarget, ResizeBounds, ResizeContext, SizePreferences, Step},
};
use std::{marker::PhantomData, num::NonZeroU64, rc::Rc};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Snapshot {
    pub context: ResizeContext,
    pub preferences: SizePreferences,
    pub admission: WorkspaceAdmission,
    pub route: Option<PointerRoute>,
}

/// These are central dispatch origins, not identifications inferred from
/// mouse event fields. GPUI can only use an explicitly isolated UI stream.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Gpui,
    IdentifiedNativeMouse(NonZeroU64),
}

impl Origin {
    fn qualified(self, snapshot: Snapshot) -> Option<PointerRoute> {
        match (self, snapshot.route) {
            (Self::Gpui, Some(route @ PointerRoute::IsolatedUiMouse(_))) => Some(route),
            (Self::IdentifiedNativeMouse(id), Some(route @ PointerRoute::IdentifiedNativeMouse(current)))
                if id == current =>
            {
                Some(route)
            }
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BridgeError {
    WrongWindow,
    Retiring,
    StaleDispatch,
    Exhausted,
    Pointer(PointerError),
}

impl From<PointerError> for BridgeError {
    fn from(value: PointerError) -> Self {
        Self::Pointer(value)
    }
}

/// Only the real host can acknowledge a retired viewport's new input
/// geometry/worker barrier. An old asynchronous acknowledgement is inert.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetirementTicket {
    serial: NonZeroU64,
    after_frame: u64,
}

/// Exact shell frame that can receive a fresh measured viewport/worker
/// receipt. Private identity: a caller must retain the frame from this
/// bridge when requesting the actual geometry, not reconstruct one from an
/// unrelated callback. Even invisible size wishes and route changes matter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetirementFrame {
    generation: u64,
    context: ResizeContext,
    preferences: SizePreferences,
    route: Option<PointerRoute>,
}

impl RetirementFrame {
    pub const fn generation(self) -> u64 {
        self.generation
    }

    pub const fn context(self) -> ResizeContext {
        self.context
    }

    pub const fn preferences(self) -> SizePreferences {
        self.preferences
    }

    fn matches(self, current: Snapshot) -> bool {
        self.context == current.context && self.preferences == current.preferences && self.route == current.route
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetirementProof {
    pub ticket: RetirementTicket,
    pub frame: RetirementFrame,
    /// Actual acknowledged worker barrier, not an old observation of idle.
    pub canvas_quiescent: bool,
    /// Actual newly measured/presented viewport, not retire_layout success.
    pub geometry_current: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Effect {
    pub consumed: bool,
    pub redraw: bool,
    pub terminal: Option<CompletedResize>,
    pub retirement: Option<RetirementTicket>,
    pub error: Option<BridgeError>,
}

impl Effect {
    fn refused(error: impl Into<BridgeError>) -> Self {
        Self { error: Some(error.into()), ..Self::default() }
    }

    fn consume() -> Self {
        Self { consumed: true, ..Self::default() }
    }

    pub fn has_work(self) -> bool {
        self.redraw || self.terminal.is_some() || self.retirement.is_some() || self.error.is_some()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DownEffect {
    pub dispatch: Option<NonZeroU64>,
    pub effect: Effect,
}

#[derive(Debug, Clone, Copy)]
struct Pending {
    press: Press,
    snapshot: Snapshot,
    route: PointerRoute,
}

#[derive(Debug)]
pub struct FrameEffect {
    pub plan: Result<DockPlan, BridgeError>,
    pub effect: Effect,
}

/// Owned by one window, not a reusable global/shared pointer route. W is
/// WindowId in the actual adapter and an explicit identity in model tests.
#[derive(Debug)]
pub struct WorkspacePointerBridge<W> {
    window: W,
    owner: WorkspacePointerOwner,
    pending: Option<Pending>,
    dispatch: u64,
    active_route: Option<PointerRoute>,
    current_frame: Option<Snapshot>,
    last_frame: u64,
    retirement: Option<RetirementTicket>,
    retired: u64,
    exhausted: bool,
    _window_thread: PhantomData<Rc<()>>,
}

impl<W: Copy + Eq> WorkspacePointerBridge<W> {
    pub fn new(window: W) -> Self {
        Self {
            window,
            owner: WorkspacePointerOwner::default(),
            pending: None,
            dispatch: 0,
            active_route: None,
            current_frame: None,
            last_frame: 0,
            retirement: None,
            retired: 0,
            exhausted: false,
            _window_thread: PhantomData,
        }
    }

    pub fn blocks_canvas(&self) -> bool {
        self.exhausted || self.owner.blocks_canvas() || self.retirement.is_some()
    }

    pub fn retirement(&self) -> Option<RetirementTicket> {
        self.retirement
    }

    /// Capture the exact latest eligible Work frame when beginning new
    /// measurement/presentation. The worker may still be draining at render
    /// time. A modal, inactive or hidden frame cannot be a geometry receipt.
    pub fn retirement_frame(&self, window: W) -> Option<RetirementFrame> {
        let ticket = self.retirement?;
        let current = self.current_frame?;
        let a = current.admission;
        if window != self.window
            || self.exhausted
            || self.last_frame <= ticket.after_frame
            || !a.window_active
            || !a.work_visible
            || !a.unmodal
        {
            return None;
        }
        Some(RetirementFrame {
            generation: self.last_frame,
            context: current.context,
            preferences: current.preferences,
            route: current.route,
        })
    }

    /// Re-observe the actual live host on receipt, because a close, modal or
    /// document/layout/route change can happen between renders. Neither an
    /// old frame nor an idle-looking cached worker snapshot can open input.
    pub fn acknowledge_retirement(&mut self, window: W, proof: RetirementProof, current: Snapshot) -> bool {
        if self.retirement != Some(proof.ticket)
            || self.retirement_frame(window) != Some(proof.frame)
            || !proof.frame.matches(current)
            || !current.admission.ready()
            || !proof.canvas_quiescent
            || !proof.geometry_current
            || self.owner.blocks_canvas()
        {
            return false;
        }
        self.retirement = None;
        true
    }

    fn issue_retirement(&mut self, effect: &mut Effect) {
        self.active_route = None;
        self.pending = None;
        effect.redraw = true;
        let Some(serial) = self.retired.checked_add(1).and_then(NonZeroU64::new) else {
            self.exhausted = true;
            effect.error = Some(BridgeError::Exhausted);
            return;
        };
        self.retired = serial.get();
        let ticket = RetirementTicket { serial, after_frame: self.last_frame };
        self.retirement = Some(ticket);
        effect.retirement = Some(ticket);
    }

    fn reconcile(&mut self, effect: &mut Effect) {
        if self.active_route.is_some() && !self.owner.blocks_canvas() {
            self.issue_retirement(effect);
        }
    }

    /// Focus, close, prompt, route/device loss or leaving the Work page.
    /// This invalidates only this window; the fence is retained until the
    /// actual host acknowledges the retirement, not another mouse up.
    pub fn invalidate(&mut self, window: W) -> Effect {
        if window != self.window {
            return Effect::refused(BridgeError::WrongWindow);
        }
        self.pending = None;
        self.current_frame = None;
        let _ = self.owner.clear_frame();
        let mut effect = Effect::default();
        self.reconcile(&mut effect);
        effect
    }

    /// For an existing entity lifecycle callback that has no Window
    /// parameter (for example the native-focus deactivation callback).
    /// This instance already owns exactly one window; the host must still
    /// retain any returned retirement ticket and notify its normal UI.
    pub fn invalidate_owned_window(&mut self) -> Effect {
        self.invalidate(self.window)
    }

    /// Window mouse-exit or Escape. Only a held splitter is consumed; an
    /// ordinary pointer exit or Escape still reaches the existing UI/focus.
    pub fn cancel_pointer(&mut self, window: W) -> Effect {
        if window != self.window {
            return Effect::refused(BridgeError::WrongWindow);
        }
        self.pending = None;
        if !self.owner.cancel_current() {
            return Effect::default();
        }
        let mut effect = Effect::consume();
        self.reconcile(&mut effect);
        effect
    }

    pub fn frame(&mut self, window: W, generation: u64, snapshot: Snapshot) -> FrameEffect {
        if window != self.window {
            return FrameEffect { plan: Err(BridgeError::WrongWindow), effect: Effect::default() };
        }
        let mut effect = Effect::default();
        let result = self.owner.publish_frame(generation, snapshot.context, snapshot.preferences);
        // A stale render is not a lifecycle authority over a newer gesture.
        if matches!(result, Err(PointerError::StaleFrame)) {
            return FrameEffect { plan: Err(PointerError::StaleFrame.into()), effect };
        }
        self.pending = None;
        self.last_frame = generation;
        self.current_frame = result.is_ok().then_some(snapshot);
        if self.active_route.is_some() && (self.active_route != snapshot.route || !snapshot.admission.ready()) {
            self.owner.cancel_current();
        }
        self.reconcile(&mut effect);
        let plan = result
            .map_err(BridgeError::from)
            .and_then(|_| self.owner.display_plan(snapshot.context, snapshot.preferences).map_err(BridgeError::from));
        FrameEffect { plan, effect }
    }

    pub fn handle(&self, window: W, target: DockTarget) -> Result<(HandleStamp, ResizeBounds), BridgeError> {
        if window != self.window {
            return Err(BridgeError::WrongWindow);
        }
        self.owner.handle(target).map_err(BridgeError::from)
    }

    // A current live snapshot may become ready after the rendered Work
    // frame (e.g. worker drainage), but cannot make a modal or hidden
    // frame into a live hit target.
    fn rendered_work_matches(&self, snapshot: Snapshot) -> bool {
        self.current_frame.is_some_and(|frame| {
            frame.context == snapshot.context
                && frame.preferences == snapshot.preferences
                && frame.admission.window_active
                && frame.admission.work_visible
                && frame.admission.unmodal
        })
    }

    pub fn pointer_enabled(&self, window: W, snapshot: Snapshot) -> bool {
        self.step_enabled(window, snapshot)
            && snapshot.route.is_some()
            && self.current_frame.is_some_and(|frame| frame.route == snapshot.route)
    }

    /// Semantic increments are independent of the physical pointer route.
    /// Activation/focus qualification remains mandatory at dispatch.
    pub fn step_enabled(&self, window: W, snapshot: Snapshot) -> bool {
        window == self.window
            && !self.blocks_canvas()
            && snapshot.admission.ready()
            && self.rendered_work_matches(snapshot)
    }

    /// Called once in the root's capture phase. A fresh press belongs to that
    /// synchronous dispatch only. The callback gets a fresh window serial,
    /// not a timestamp or a source identity. A nonprimary event yields None.
    pub fn capture_down(
        &mut self,
        window: W,
        snapshot: Option<Snapshot>,
        origin: Origin,
        decode: impl FnOnce(NonZeroU64) -> Option<Press>,
    ) -> DownEffect {
        if window != self.window {
            return DownEffect { dispatch: None, effect: Effect::refused(BridgeError::WrongWindow) };
        }
        self.pending = None;
        if let Some(effect) = self.check_live(snapshot, origin) {
            return DownEffect { dispatch: None, effect };
        }
        // check_live already validated the held route. Only a new claim
        // requires an unblocked canvas and a current rendered handle.
        let held = self.owner.blocks_canvas();
        let Some(snapshot) = snapshot.filter(|s| held || self.pointer_enabled(window, *s)) else {
            return DownEffect { dispatch: None, effect: Effect::default() };
        };
        let Some(route) = origin.qualified(snapshot) else {
            return DownEffect { dispatch: None, effect: Effect::default() };
        };
        let Some(serial) = self.dispatch.checked_add(1).and_then(NonZeroU64::new) else {
            self.exhausted = true;
            let mut effect = self.cancel_pointer(window);
            effect.error = Some(BridgeError::Exhausted);
            return DownEffect { dispatch: None, effect };
        };
        self.dispatch = serial.get();
        let press = decode(serial).filter(|press| press.sequence == serial);
        if held {
            // A primary up has no matching press identity. After another
            // primary down it cannot safely commit the previous preview.
            let effect = if press.is_some() { self.cancel_pointer(window) } else { Effect::consume() };
            return DownEffect { dispatch: None, effect };
        }
        let Some(press) = press else {
            return DownEffect { dispatch: None, effect: Effect::default() };
        };
        self.pending = Some(Pending { press, snapshot, route });
        DownEffect { dispatch: Some(serial), effect: Effect::default() }
    }

    pub fn pending_press(&self, window: W) -> Option<Press> {
        (window == self.window).then(|| self.pending.map(|p| p.press)).flatten()
    }

    /// End-of-dispatch cleanup. A delayed cleanup cannot erase a newer down.
    pub fn expire_dispatch(&mut self, window: W, serial: NonZeroU64) {
        if window == self.window && self.pending.is_some_and(|p| p.press.sequence == serial) {
            self.pending = None;
        }
    }

    /// Called from the actual hit-tested splitter handle's bubble callback.
    /// Native conversion verifies matching handle/context/axis before claim.
    pub fn claim(&mut self, window: W, handle: HandleStamp, snapshot: Snapshot, press: Press) -> Effect {
        if window != self.window {
            return Effect::refused(BridgeError::WrongWindow);
        }
        let Some(pending) = self.pending else {
            return Effect::refused(BridgeError::StaleDispatch);
        };
        if pending.press != press || pending.snapshot != snapshot || self.blocks_canvas() {
            return Effect::refused(BridgeError::StaleDispatch);
        }
        if self.owner.handle(handle.target()).map(|(current, _)| current) != Ok(handle) {
            return Effect::refused(PointerError::StaleFrame);
        }
        self.pending = None;
        match self.owner.begin(
            handle,
            snapshot.context,
            snapshot.preferences,
            snapshot.admission,
            Some(pending.route),
            press,
        ) {
            Ok(_) => {
                self.active_route = Some(pending.route);
                Effect { consumed: true, redraw: true, ..Effect::default() }
            }
            Err(error) => Effect::refused(error),
        }
    }

    /// While a lease is active, a changed source/window state cancels. A
    /// foreign event is swallowed but cannot end the actual qualified lease.
    fn check_live(&mut self, snapshot: Option<Snapshot>, origin: Origin) -> Option<Effect> {
        let route = self.active_route?;
        let live = snapshot.filter(|s| {
            s.admission.ready() && s.route == Some(route) && self.owner.display_plan(s.context, s.preferences).is_ok()
        });
        if live.is_none() {
            self.owner.cancel_current();
            let mut effect = Effect::consume();
            self.reconcile(&mut effect);
            return Some(effect);
        }
        if live.and_then(|s| origin.qualified(s)) != Some(route) {
            return Some(Effect::consume());
        }
        None
    }

    pub fn motion(&mut self, window: W, snapshot: Option<Snapshot>, origin: Origin, motion: Motion) -> Effect {
        if window != self.window {
            return Effect::refused(BridgeError::WrongWindow);
        }
        self.pending = None;
        if let Some(effect) = self.check_live(snapshot, origin) {
            return effect;
        }
        let (Some(lease), Some(route), Some(snapshot)) = (self.owner.active_lease(), self.active_route, snapshot)
        else {
            return Effect::default();
        };
        let mut effect = Effect::consume();
        match self.owner.moved(lease, route, snapshot.context, snapshot.preferences, snapshot.admission, motion) {
            Ok(_) => effect.redraw = true,
            Err(error) => effect.error = Some(error.into()),
        }
        self.reconcile(&mut effect);
        effect
    }

    pub fn release(
        &mut self,
        window: W,
        snapshot: Option<Snapshot>,
        origin: Origin,
        primary: Option<Position>,
    ) -> Effect {
        if window != self.window {
            return Effect::refused(BridgeError::WrongWindow);
        }
        self.pending = None;
        if let Some(effect) = self.check_live(snapshot, origin) {
            return effect;
        }
        let (Some(lease), Some(route), Some(snapshot)) = (self.owner.active_lease(), self.active_route, snapshot)
        else {
            return Effect::default();
        };
        let mut effect = Effect::consume();
        if let Some(position) = primary {
            match self.owner.release(lease, route, snapshot.context, snapshot.preferences, snapshot.admission, position)
            {
                Ok(receipt) => effect.terminal = Some(receipt),
                Err(error) => effect.error = Some(error.into()),
            }
            self.reconcile(&mut effect);
        }
        effect
    }

    /// The existing focused keyboard/AT route can form the same terminal
    /// receipt without a pointer stream. No-op steps need no retirement.
    pub fn step(
        &mut self,
        window: W,
        handle: HandleStamp,
        snapshot: Snapshot,
        activation_qualified: bool,
        step: Step,
    ) -> Effect {
        if window != self.window {
            return Effect::refused(BridgeError::WrongWindow);
        }
        if self.blocks_canvas() {
            return Effect::refused(BridgeError::Retiring);
        }
        if !self.step_enabled(window, snapshot) {
            return Effect::refused(PointerError::NotAdmitted);
        }
        let receipt = match self.owner.step(
            handle,
            snapshot.context,
            snapshot.preferences,
            snapshot.admission,
            activation_qualified,
            step,
        ) {
            Ok(receipt) => receipt,
            Err(error) => return Effect::refused(error),
        };
        let mut check = snapshot.preferences;
        match receipt.apply(snapshot.context, &mut check) {
            Ok(false) => Effect::consume(),
            Ok(true) => {
                let mut effect = Effect { consumed: true, terminal: Some(receipt), ..Effect::default() };
                self.issue_retirement(&mut effect);
                effect
            }
            Err(error) => Effect::refused(error),
        }
    }
}

/// Pinned GPUI 0.3 integration. This wraps the existing root, without a new
/// hitbox, focus scope, overlay, native hook or platform capture. The sole
/// logical window route is registered before the child's paint listeners.
pub mod native {
    use super::*;
    use crate::{
        studio_theme::ChromeTokens,
        workspace_pointer_owner::native as event,
        workspace_splitter::native::{self as splitter, Dispatch, HandleEvent},
    };
    use gpui::{
        AnyElement, App, Bounds, Context, DispatchPhase, Element, ElementId, GlobalElementId, InspectorElementId,
        IntoElement, KeyDownEvent, LayoutId, MouseDownEvent, MouseExitEvent, MouseMoveEvent, MouseUpEvent, Pixels,
        WeakEntity, Window, WindowId,
    };

    /// Implemented by the existing Studio entity. Its current viewport and
    /// input owner supply Snapshot, and its existing settings owner applies a
    /// terminal receipt. The effect callback starts/acknowledges real geometry
    /// retirement and renders changed status; it is not another dispatcher.
    pub trait Host: Sized + 'static {
        fn workspace_pointer(&mut self) -> &mut WorkspacePointerBridge<WindowId>;
        fn workspace_pointer_ref(&self) -> &WorkspacePointerBridge<WindowId>;
        fn workspace_pointer_snapshot(&self, window: &Window) -> Option<Snapshot>;
        fn workspace_pointer_effect(&mut self, effect: Effect, window: &mut Window, cx: &mut Context<Self>);
        fn workspace_pointer_step_qualified(&self, handle: HandleStamp, window: &Window) -> bool;
    }

    fn live<T: Host>(host: &T, window: &Window) -> Option<Snapshot> {
        let mut state = host.workspace_pointer_snapshot(window)?;
        state.admission.window_active &= window.is_window_active();
        state.admission.work_visible &= window.is_visible();
        state.admission.unmodal &= !window.has_active_prompt();
        Some(state)
    }

    fn deliver<T: Host>(host: &mut T, effect: Effect, window: &mut Window, cx: &mut Context<T>) {
        if effect.consumed {
            window.prevent_default();
            cx.stop_propagation();
        }
        if effect.has_work() {
            host.workspace_pointer_effect(effect, window, cx);
            cx.notify();
        }
    }

    /// Call on root deactivation, viewport/device loss, before close/modal
    /// or document replacement. The real host retains the retirement ticket.
    pub fn invalidate<T: Host>(host: &mut T, window: &mut Window, cx: &mut Context<T>) {
        let effect = host.workspace_pointer().invalidate(window.window_handle().window_id());
        deliver(host, effect, window, cx);
    }

    /// Call exactly once for the Work render, after assigning its real frame
    /// generation. The caller uses this checked plan for actual dock slots.
    /// Other pages retain their usual composition and invalidate this route.
    pub fn frame<T: Host>(host: &mut T, generation: u64, window: &mut Window, cx: &mut Context<T>) -> Option<DockPlan> {
        let Some(snapshot) = live(host, window) else {
            invalidate(host, window, cx);
            return None;
        };
        let id = window.window_handle().window_id();
        let FrameEffect { plan, mut effect } = host.workspace_pointer().frame(id, generation, snapshot);
        match plan {
            Ok(plan) => {
                deliver(host, effect, window, cx);
                Some(plan)
            }
            Err(error) => {
                if effect.error.is_none() {
                    effect.error = Some(error);
                }
                deliver(host, effect, window, cx);
                None
            }
        }
    }

    /// The worker/viewport owner supplies the retained frame identity and
    /// real barrier/presentation proof. Recheck actual window activity,
    /// visibility, modal/prompt and live shell book before releasing the
    /// fence, then let the existing canvas admission path publish readiness.
    pub fn acknowledge_retirement<T: Host>(
        host: &mut T,
        proof: RetirementProof,
        window: &Window,
        cx: &mut Context<T>,
    ) -> bool {
        let Some(current) = live(host, window) else { return false };
        let accepted =
            host.workspace_pointer().acknowledge_retirement(window.window_handle().window_id(), proof, current);
        if accepted {
            cx.notify();
        }
        accepted
    }

    /// Insert into the existing DockPlan compositor's handle closure. This
    /// reuses the native splitter widget and its numeric accessibility claims.
    /// Unqualified connected routes leave the handle disabled rather than
    /// claiming a GPUI device identity; the compact Settings steps remain.
    pub fn dock_handle<T: Host>(
        host: &T,
        target: DockTarget,
        tokens: ChromeTokens,
        window: &Window,
        cx: &Context<T>,
    ) -> Option<AnyElement> {
        let snapshot = live(host, window)?;
        let id = window.window_handle().window_id();
        let bridge = host.workspace_pointer_ref();
        let (stamp, bounds) = bridge.handle(id, target).ok()?;
        let pointer =
            bridge.pointer_enabled(id, snapshot) && matches!(snapshot.route, Some(PointerRoute::IsolatedUiMouse(_)));
        let semantic = bridge.step_enabled(id, snapshot);
        Some(
            splitter::handle_with_admission(
                stamp.context(),
                bounds,
                tokens,
                pointer,
                semantic,
                handle_dispatch(stamp),
                cx,
            )
            .into_any_element(),
        )
    }

    /// Render dispatcher for the existing splitter handle; stamp is captured
    /// at actual render, not synthesized at activation. Only a qualified
    /// isolated UI mouse can claim a GPUI press. Identified native mouse
    /// owners use the same bridge explicitly from their central native route,
    /// never a promoted GPUI callback masquerading as that device.
    pub fn handle_dispatch<T: Host>(stamp: HandleStamp) -> Dispatch<T> {
        Rc::new(move |host, requested, window, cx| {
            let id = window.window_handle().window_id();
            let Some(snapshot) = live(host, window) else {
                invalidate(host, window, cx);
                return;
            };
            let effect = match requested {
                HandleEvent::Begin { .. } => {
                    if !matches!(snapshot.route, Some(PointerRoute::IsolatedUiMouse(_))) {
                        return;
                    }
                    let Some(press) = host.workspace_pointer().pending_press(id) else { return };
                    let Some(press) = event::handle_press(stamp, requested, press) else { return };
                    host.workspace_pointer().claim(id, stamp, snapshot, press)
                }
                HandleEvent::Step { .. } => {
                    let Some(step) = event::handle_step(stamp, requested) else { return };
                    let admitted = host.workspace_pointer_step_qualified(stamp, window);
                    host.workspace_pointer().step(id, stamp, snapshot, admitted, step)
                }
            };
            deliver(host, effect, window, cx);
        })
    }

    /// One root wrapper, replacing no focus or document route. Parent root
    /// and all child ids, layout, hitboxes and accessible controls remain as
    /// they were. No zero-size hitbox or additional widget is inserted.
    pub struct PointerRoot<T> {
        child: AnyElement,
        entity: WeakEntity<T>,
    }

    pub fn root<T: Host>(child: AnyElement, cx: &Context<T>) -> PointerRoot<T> {
        PointerRoot { child, entity: cx.weak_entity() }
    }

    impl<T: Host> Element for PointerRoot<T> {
        type RequestLayoutState = ();
        type PrepaintState = ();

        fn id(&self) -> Option<ElementId> {
            None
        }

        fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
            None
        }

        fn request_layout(
            &mut self,
            _: Option<&GlobalElementId>,
            _: Option<&InspectorElementId>,
            window: &mut Window,
            cx: &mut App,
        ) -> (LayoutId, Self::RequestLayoutState) {
            (self.child.request_layout(window, cx), ())
        }

        fn prepaint(
            &mut self,
            _: Option<&GlobalElementId>,
            _: Option<&InspectorElementId>,
            _: Bounds<Pixels>,
            _: &mut Self::RequestLayoutState,
            window: &mut Window,
            cx: &mut App,
        ) {
            self.child.prepaint(window, cx);
        }

        fn paint(
            &mut self,
            _: Option<&GlobalElementId>,
            _: Option<&InspectorElementId>,
            _: Bounds<Pixels>,
            _: &mut Self::RequestLayoutState,
            _: &mut Self::PrepaintState,
            window: &mut Window,
            cx: &mut App,
        ) {
            let entity = self.entity.clone();
            window.on_mouse_event(move |down: &MouseDownEvent, phase: DispatchPhase, window, app| {
                if !phase.capture() {
                    return;
                }
                let _ = entity.update(app, |host, cx| {
                    let id = window.window_handle().window_id();
                    let snapshot = live(host, window);
                    let result = host
                        .workspace_pointer()
                        .capture_down(id, snapshot, Origin::Gpui, |serial| event::primary_press(down, serial));
                    if let Some(serial) = result.dispatch {
                        // GPUI queues this at the end of the current effect
                        // cycle even when another child stops propagation.
                        // Exact serial cleanup cannot clear a later press.
                        cx.defer_in(window, move |host, _, _| {
                            host.workspace_pointer().expire_dispatch(id, serial);
                        });
                    }
                    deliver(host, result.effect, window, cx);
                });
            });
            let entity = self.entity.clone();
            window.on_mouse_event(move |motion: &MouseMoveEvent, phase: DispatchPhase, window, app| {
                if phase.capture() {
                    let _ = entity.update(app, |host, cx| {
                        let id = window.window_handle().window_id();
                        let snapshot = live(host, window);
                        let effect = host.workspace_pointer().motion(id, snapshot, Origin::Gpui, event::motion(motion));
                        deliver(host, effect, window, cx);
                    });
                }
            });
            let entity = self.entity.clone();
            window.on_mouse_event(move |up: &MouseUpEvent, phase: DispatchPhase, window, app| {
                if phase.capture() {
                    let _ = entity.update(app, |host, cx| {
                        let id = window.window_handle().window_id();
                        let snapshot = live(host, window);
                        let effect =
                            host.workspace_pointer().release(id, snapshot, Origin::Gpui, event::primary_release(up));
                        deliver(host, effect, window, cx);
                    });
                }
            });
            let entity = self.entity.clone();
            window.on_mouse_event(move |_: &MouseExitEvent, phase: DispatchPhase, window, app| {
                if phase.capture() {
                    let _ = entity.update(app, |host, cx| {
                        let effect = host.workspace_pointer().cancel_pointer(window.window_handle().window_id());
                        deliver(host, effect, window, cx);
                    });
                }
            });
            let entity = self.entity.clone();
            window.on_key_event(move |key: &KeyDownEvent, phase: DispatchPhase, window, app| {
                let m = key.keystroke.modifiers;
                if phase.capture()
                    && key.keystroke.key == "escape"
                    && !key.prefer_character_input
                    && !(m.shift || m.alt || m.control || m.platform || m.function)
                {
                    let _ = entity.update(app, |host, cx| {
                        let effect = host.workspace_pointer().cancel_pointer(window.window_handle().window_id());
                        deliver(host, effect, window, cx);
                    });
                }
            });
            self.child.paint(window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        layout::{Inspector, Layout, Panel, ShellLayout},
        workspace_splitter::{DockSide, ResizeStamp},
    };
    type Check<T = ()> = Result<T, Box<dyn std::error::Error>>;
    fn checked<T, E: std::fmt::Debug>(value: Result<T, E>) -> Check<T> {
        value.map_err(|e| format!("{e:?}").into())
    }
    const WINDOW: u64 = 17;
    const TARGET: DockTarget = DockTarget { side: DockSide::Right, panel: Panel::Layers };
    const POSITION: Position = Position { x: 500., y: 100. };
    const MOVED: Position = Position { x: 460., y: 850. };
    const ROUTE: PointerRoute = PointerRoute::IsolatedUiMouse(NonZeroU64::MIN);

    fn snapshot() -> Snapshot {
        let context = ResizeContext {
            stamp: ResizeStamp { document: 1, layout: 2, geometry: 3 },
            shell: ShellLayout { layout: Layout::Studio, inspector: Inspector::Layers },
            width: 1600,
            height: 900,
        };
        Snapshot {
            context,
            preferences: SizePreferences::new(context.shell.layout),
            admission: WorkspaceAdmission {
                window_active: true,
                work_visible: true,
                unmodal: true,
                canvas_quiescent: true,
            },
            route: Some(ROUTE),
        }
    }

    fn press(sequence: NonZeroU64) -> Option<Press> {
        Some(Press { sequence, position: POSITION, first_focus_click: false })
    }

    fn framed() -> Check<(WorkspacePointerBridge<u64>, Snapshot, HandleStamp)> {
        let mut bridge = WorkspacePointerBridge::new(WINDOW);
        let state = snapshot();
        checked(bridge.frame(WINDOW, 1, state).plan)?;
        let (handle, _) = checked(bridge.handle(WINDOW, TARGET))?;
        Ok((bridge, state, handle))
    }

    fn proof(ticket: RetirementTicket, generation: u64, state: Snapshot) -> RetirementProof {
        RetirementProof {
            ticket,
            frame: RetirementFrame {
                generation,
                context: state.context,
                preferences: state.preferences,
                route: state.route,
            },
            canvas_quiescent: true,
            geometry_current: true,
        }
    }

    fn ready_proof(bridge: &WorkspacePointerBridge<u64>, ticket: RetirementTicket) -> Check<RetirementProof> {
        Ok(RetirementProof {
            ticket,
            frame: bridge.retirement_frame(WINDOW).ok_or("fresh retirement frame")?,
            canvas_quiescent: true,
            geometry_current: true,
        })
    }

    fn begin(bridge: &mut WorkspacePointerBridge<u64>, state: Snapshot, handle: HandleStamp) -> Check {
        let down = bridge.capture_down(WINDOW, Some(state), Origin::Gpui, press);
        assert!(down.dispatch.is_some() && !down.effect.consumed);
        let press = bridge.pending_press(WINDOW).ok_or("current pointer press")?;
        let effect = bridge.claim(WINDOW, handle, state, press);
        assert!(effect.consumed && effect.redraw);
        assert_eq!(effect.terminal, None);
        assert!(bridge.blocks_canvas());
        Ok(())
    }

    #[test]
    fn only_one_window_and_same_dispatch_can_claim_rendered_handle() -> Check {
        let (mut bridge, state, old) = framed()?;
        let other = bridge.capture_down(99, Some(state), Origin::Gpui, press);
        assert_eq!(other.effect.error, Some(BridgeError::WrongWindow));
        assert!(bridge.pending_press(WINDOW).is_none());
        checked(bridge.frame(WINDOW, 2, state).plan)?;
        let (fresh, _) = checked(bridge.handle(WINDOW, TARGET))?;
        let down = bridge.capture_down(WINDOW, Some(state), Origin::Gpui, press);
        let serial = down.dispatch.ok_or("down")?;
        let p = bridge.pending_press(WINDOW).ok_or("press")?;
        let stale = bridge.claim(WINDOW, old, state, p);
        assert_eq!(stale.error, Some(BridgeError::Pointer(PointerError::StaleFrame)));
        assert_eq!(bridge.pending_press(WINDOW), Some(p));
        assert_eq!(bridge.frame(WINDOW, 1, state).plan, Err(BridgeError::Pointer(PointerError::StaleFrame)));
        // An old render or cleanup cannot erase the current synchronous down.
        assert_eq!(bridge.pending_press(WINDOW), Some(p));
        bridge.expire_dispatch(99, serial);
        assert_eq!(bridge.pending_press(WINDOW), Some(p));
        let newer = bridge.capture_down(WINDOW, Some(state), Origin::Gpui, press).dispatch.ok_or("second down")?;
        bridge.expire_dispatch(WINDOW, serial);
        let p = bridge.pending_press(WINDOW).ok_or("new press")?;
        assert_eq!(p.sequence, newer);
        assert!(bridge.claim(WINDOW, fresh, state, p).consumed);
        assert_eq!(bridge.claim(WINDOW, fresh, state, p).error, Some(BridgeError::StaleDispatch));
        bridge.expire_dispatch(WINDOW, newer);
        assert!(bridge.blocks_canvas());
        assert!(!bridge.invalidate(99).consumed);
        assert!(bridge.blocks_canvas());
        Ok(())
    }

    #[test]
    fn old_fractional_geometry_route_or_non_work_frame_never_admit_new_splitter() -> Check {
        use crate::workspace_splitter::SizePreference;
        let (mut bridge, state, _) = framed()?;
        // Floor-to-logical-point plans may retain their integer width when
        // actual window bounds or display scale changes. The host's fresh
        // geometry stamp is still mandatory before admitting a handle.
        let mut moved = state;
        moved.context.stamp.geometry += 1;
        assert!(!bridge.pointer_enabled(WINDOW, moved));
        assert!(!bridge.step_enabled(WINDOW, moved));
        assert!(bridge.capture_down(WINDOW, Some(moved), Origin::Gpui, press).dispatch.is_none());
        let mut size_changed = state;
        size_changed.preferences.set(SizePreference { target: TARGET, extent: 300 });
        assert!(!bridge.pointer_enabled(WINDOW, size_changed));
        let mut native = state;
        native.route = Some(PointerRoute::IdentifiedNativeMouse(NonZeroU64::MIN));
        assert!(!bridge.pointer_enabled(WINDOW, native));
        let origin = Origin::IdentifiedNativeMouse(NonZeroU64::MIN);
        assert!(bridge.capture_down(WINDOW, Some(native), origin, press).dispatch.is_none());
        // Semantic admission deliberately does not depend on mouse identity.
        assert!(bridge.step_enabled(WINDOW, native));
        for (generation, admission) in [
            (2, WorkspaceAdmission { unmodal: false, ..state.admission }),
            (3, WorkspaceAdmission { work_visible: false, ..state.admission }),
            (4, WorkspaceAdmission { window_active: false, ..state.admission }),
        ] {
            checked(bridge.frame(WINDOW, generation, Snapshot { admission, ..state }).plan)?;
            let (handle, _) = checked(bridge.handle(WINDOW, TARGET))?;
            assert!(!bridge.pointer_enabled(WINDOW, state));
            assert!(!bridge.step_enabled(WINDOW, state));
            assert!(bridge.step(WINDOW, handle, state, true, Step::Grow).terminal.is_none());
        }
        checked(bridge.frame(WINDOW, 5, native).plan)?;
        assert!(bridge.pointer_enabled(WINDOW, native));
        assert!(bridge.capture_down(WINDOW, Some(native), origin, press).dispatch.is_some());
        Ok(())
    }

    #[test]
    fn overlapping_primary_retires_splitter_without_applying_later_release() -> Check {
        let (mut bridge, state, handle) = framed()?;
        begin(&mut bridge, state, handle)?;
        assert!(bridge.motion(WINDOW, Some(state), Origin::Gpui, Motion::PrimaryHeld(MOVED)).redraw);
        checked(bridge.frame(WINDOW, 2, state).plan)?;
        let second = bridge.capture_down(WINDOW, Some(state), Origin::Gpui, |sequence| {
            Some(Press { sequence, position: MOVED, first_focus_click: false })
        });
        assert!(second.effect.consumed && second.effect.redraw);
        assert!(second.dispatch.is_none() && bridge.pending_press(WINDOW).is_none());
        assert!(second.effect.terminal.is_none());
        let ticket = second.effect.retirement.ok_or("cancelled preview")?;
        let up = bridge.release(WINDOW, Some(state), Origin::Gpui, Some(MOVED));
        assert!(up.terminal.is_none() && up.retirement.is_none());
        assert!(bridge.blocks_canvas());
        assert!(!bridge.acknowledge_retirement(WINDOW, proof(ticket, 2, state), state));
        checked(bridge.frame(WINDOW, 3, state).plan)?;
        let fresh = ready_proof(&bridge, ticket)?;
        assert!(bridge.acknowledge_retirement(WINDOW, fresh, state));
        let (new_handle, _) = checked(bridge.handle(WINDOW, TARGET))?;
        begin(&mut bridge, state, new_handle)?;
        assert!(bridge.release(WINDOW, Some(state), Origin::Gpui, Some(MOVED)).terminal.is_some());
        Ok(())
    }

    #[test]
    fn nonprimary_foreign_and_stale_dispatch_cannot_retire_held_splitter() -> Check {
        let (mut bridge, state, handle) = framed()?;
        begin(&mut bridge, state, handle)?;
        let foreign = Origin::IdentifiedNativeMouse(NonZeroU64::MIN);
        for down in [
            bridge.capture_down(WINDOW, Some(state), Origin::Gpui, |_| None),
            bridge.capture_down(WINDOW, Some(state), foreign, press),
            bridge.capture_down(WINDOW, Some(state), Origin::Gpui, |_| press(NonZeroU64::MIN)),
        ] {
            assert!(down.dispatch.is_none() && down.effect.consumed && !down.effect.has_work());
        }
        assert!(bridge.release(WINDOW, Some(state), Origin::Gpui, Some(MOVED)).terminal.is_some());
        Ok(())
    }

    #[test]
    fn exhausted_dispatch_retires_held_splitter_without_commit() -> Check {
        let (mut bridge, state, handle) = framed()?;
        begin(&mut bridge, state, handle)?;
        bridge.dispatch = u64::MAX;
        let down = bridge.capture_down(WINDOW, Some(state), Origin::Gpui, press);
        assert_eq!(down.effect.error, Some(BridgeError::Exhausted));
        assert!(down.effect.consumed && down.effect.retirement.is_some());
        assert!(bridge.release(WINDOW, Some(state), Origin::Gpui, Some(MOVED)).terminal.is_none());
        assert!(bridge.blocks_canvas());
        Ok(())
    }

    #[test]
    fn first_focus_click_unqualified_route_and_expired_press_never_begin() -> Check {
        let (mut bridge, mut state, handle) = framed()?;
        let result = bridge.capture_down(WINDOW, Some(state), Origin::Gpui, |sequence| {
            Some(Press { sequence, position: POSITION, first_focus_click: true })
        });
        let p = bridge.pending_press(WINDOW).ok_or("focus press")?;
        assert_eq!(bridge.claim(WINDOW, handle, state, p).error, Some(BridgeError::Pointer(PointerError::FocusOnly)));
        assert!(result.dispatch.is_some());
        assert!(!bridge.blocks_canvas());
        let serial = bridge.capture_down(WINDOW, Some(state), Origin::Gpui, press).dispatch.ok_or("press")?;
        let p = bridge.pending_press(WINDOW).ok_or("press")?;
        bridge.expire_dispatch(WINDOW, serial);
        assert_eq!(bridge.claim(WINDOW, handle, state, p).error, Some(BridgeError::StaleDispatch));
        state.route = Some(PointerRoute::IdentifiedNativeMouse(NonZeroU64::MIN));
        assert_eq!(bridge.capture_down(WINDOW, Some(state), Origin::Gpui, press).dispatch, None);
        state.route = Some(ROUTE);
        state.admission.canvas_quiescent = false;
        assert_eq!(bridge.capture_down(WINDOW, Some(state), Origin::Gpui, press).dispatch, None);
        assert!(!bridge.blocks_canvas());
        Ok(())
    }

    #[test]
    fn release_yields_terminal_book_and_requires_fresh_geometry_fence() -> Check {
        use crate::workspace_prefs::WorkspacePrefs;
        use std::{fs, path::PathBuf};
        struct Scratch(PathBuf);
        impl Drop for Scratch {
            fn drop(&mut self) {
                let _ = fs::remove_dir_all(&self.0);
            }
        }
        let temp = Scratch(std::env::temp_dir().join(format!("gpui-pointer-bridge-{}", std::process::id())));
        fs::create_dir(&temp.0)?;
        let mut prefs = WorkspacePrefs::load(&temp.0)?;
        let (mut bridge, mut state, handle) = framed()?;
        begin(&mut bridge, state, handle)?;
        assert!(bridge.motion(WINDOW, Some(state), Origin::Gpui, Motion::PrimaryHeld(MOVED)).redraw);
        let preview = checked(bridge.frame(WINDOW, 2, state).plan)?;
        assert_eq!(preview.layout_plan().right.map(|dock| dock.extent), Some(360));
        assert_eq!(fs::read_dir(&temp.0)?.count(), 0);
        let terminal = bridge.release(WINDOW, Some(state), Origin::Gpui, Some(MOVED));
        assert!(terminal.consumed && terminal.redraw);
        let receipt = terminal.terminal.ok_or("terminal")?;
        let ticket = terminal.retirement.ok_or("retirement")?;
        assert!(bridge.blocks_canvas());
        assert!(checked(receipt.apply(state.context, &mut state.preferences))?);
        assert_eq!(receipt.apply(state.context, &mut state.preferences), Err(PointerError::Stale));
        assert_eq!(fs::read_dir(&temp.0)?.count(), 0);
        let old_proof = proof(ticket, 2, state);
        assert!(bridge.retirement_frame(WINDOW).is_none());
        assert!(!bridge.acknowledge_retirement(WINDOW, old_proof, state)); // no post-terminal frame
        state.context.stamp.layout += 1;
        checked(bridge.frame(WINDOW, 3, state).plan)?;
        assert!(!bridge.acknowledge_retirement(WINDOW, old_proof, state)); // stale context
        let new_proof = ready_proof(&bridge, ticket)?;
        assert!(!bridge.acknowledge_retirement(
            WINDOW,
            RetirementProof { canvas_quiescent: false, ..new_proof },
            state
        ));
        assert!(!bridge.acknowledge_retirement(
            WINDOW,
            RetirementProof { geometry_current: false, ..new_proof },
            state
        ));
        assert!(!bridge.acknowledge_retirement(99, new_proof, state));
        assert!(bridge.acknowledge_retirement(WINDOW, new_proof, state));
        assert!(!bridge.acknowledge_retirement(WINDOW, new_proof, state));
        assert!(!bridge.blocks_canvas());
        assert_eq!(bridge.release(WINDOW, Some(state), Origin::Gpui, Some(MOVED)).terminal, None);
        // Only the separate existing explicit Save action publishes.
        assert!(prefs.save_sizes(state.preferences)?.is_some());
        assert_eq!(WorkspacePrefs::load(&temp.0)?.sizes(Layout::Studio), state.preferences);
        Ok(())
    }

    #[test]
    fn semantic_steps_without_mouse_route_are_qualified_and_retire_once() -> Check {
        let (mut bridge, mut state, _) = framed()?;
        state.route = None;
        checked(bridge.frame(WINDOW, 2, state).plan)?;
        let (handle, _) = checked(bridge.handle(WINDOW, TARGET))?;
        assert!(!bridge.pointer_enabled(WINDOW, state));
        assert!(bridge.step_enabled(WINDOW, state));
        assert!(!bridge.step_enabled(99, state));
        let mut modal = state;
        modal.admission.unmodal = false;
        assert!(!bridge.step_enabled(WINDOW, modal));
        let mut stale = state;
        stale.context.stamp.geometry += 1;
        assert!(!bridge.step_enabled(WINDOW, stale));
        assert!(bridge.step(WINDOW, handle, state, false, Step::Grow).terminal.is_none());
        let admitted = bridge.step(WINDOW, handle, state, true, Step::Grow);
        assert!(admitted.terminal.is_some() && admitted.retirement.is_some());
        assert!(!bridge.step_enabled(WINDOW, state));
        assert!(bridge.step(WINDOW, handle, state, true, Step::Grow).terminal.is_none());
        Ok(())
    }

    #[test]
    fn route_loss_close_focus_and_lost_button_cancel_without_terminal() -> Check {
        for cause in 0..6 {
            let (mut bridge, mut state, handle) = framed()?;
            begin(&mut bridge, state, handle)?;
            let _ = bridge.motion(WINDOW, Some(state), Origin::Gpui, Motion::PrimaryHeld(MOVED));
            let effect = match cause {
                0 => bridge.cancel_pointer(WINDOW),
                1 => {
                    state.route = None;
                    bridge.release(WINDOW, Some(state), Origin::Gpui, Some(MOVED))
                }
                2 => {
                    state.admission.window_active = false;
                    bridge.motion(WINDOW, Some(state), Origin::Gpui, Motion::PrimaryHeld(MOVED))
                }
                3 => bridge.invalidate_owned_window(),
                4 => bridge.motion(WINDOW, Some(state), Origin::Gpui, Motion::PrimaryLost),
                _ => {
                    // A geometry/owner change is a lifecycle reason even
                    // before the next render, including for another down.
                    state.context.stamp.geometry += 1;
                    bridge.capture_down(WINDOW, Some(state), Origin::Gpui, press).effect
                }
            };
            let ticket = effect.retirement.ok_or("cancel fence")?;
            assert!(bridge.blocks_canvas());
            assert_eq!(effect.terminal, None);
            assert_eq!(bridge.release(WINDOW, Some(state), Origin::Gpui, Some(MOVED)).terminal, None);
            assert!(!bridge.acknowledge_retirement(WINDOW, proof(ticket, 1, state), state));
            state = snapshot();
            let plan = checked(bridge.frame(WINDOW, 2, state).plan)?;
            assert_eq!(plan.layout_plan().right.map(|dock| dock.extent), Some(320));
            let proof = ready_proof(&bridge, ticket)?;
            assert!(bridge.acknowledge_retirement(WINDOW, proof, state));
            assert!(!bridge.blocks_canvas());
            assert_eq!(bridge.cancel_pointer(WINDOW), Effect::default()); // normal Escape/exit passes
        }
        Ok(())
    }

    #[test]
    fn promoted_gpui_events_cannot_consume_an_identified_native_release() -> Check {
        let (mut bridge, mut state, handle) = framed()?;
        state.route = Some(PointerRoute::IdentifiedNativeMouse(NonZeroU64::MIN));
        checked(bridge.frame(WINDOW, 2, state).plan)?;
        let (handle, _) = checked(bridge.handle(WINDOW, handle.target()))?;
        let native = Origin::IdentifiedNativeMouse(NonZeroU64::MIN);
        assert!(bridge.capture_down(WINDOW, Some(state), Origin::Gpui, press).dispatch.is_none());
        assert!(bridge.capture_down(WINDOW, Some(state), native, press).dispatch.is_some());
        let actual = bridge.pending_press(WINDOW).ok_or("identified press")?;
        assert!(bridge.claim(WINDOW, handle, state, actual).consumed);
        let foreign = bridge.release(WINDOW, Some(state), Origin::Gpui, Some(MOVED));
        assert!(foreign.consumed && foreign.terminal.is_none() && foreign.retirement.is_none());
        assert!(bridge.blocks_canvas());
        assert!(bridge.motion(WINDOW, Some(state), native, Motion::PrimaryHeld(MOVED)).redraw);
        let terminal = bridge.release(WINDOW, Some(state), native, Some(MOVED));
        assert!(terminal.terminal.is_some() && terminal.retirement.is_some());
        Ok(())
    }

    #[test]
    fn step_uses_same_terminal_gate_and_stale_retirement_cannot_reopen_new_drag() -> Check {
        let (mut bridge, mut state, handle) = framed()?;
        assert_eq!(bridge.step(WINDOW, handle, state, false, Step::Grow).terminal, None);
        state.route = None; // keyboard/AT does not need mouse proof
        let step = bridge.step(WINDOW, handle, state, true, Step::Grow);
        let receipt = step.terminal.ok_or("step")?;
        let ticket = step.retirement.ok_or("step fence")?;
        assert_eq!(bridge.step(WINDOW, handle, state, true, Step::Grow).error, Some(BridgeError::Retiring));
        assert!(checked(receipt.apply(state.context, &mut state.preferences))?);
        state.context.stamp.layout += 1;
        state.route = Some(ROUTE);
        checked(bridge.frame(WINDOW, 2, state).plan)?;
        let proof = ready_proof(&bridge, ticket)?;
        assert!(bridge.acknowledge_retirement(WINDOW, proof, state));
        let (handle, _) = checked(bridge.handle(WINDOW, TARGET))?;
        begin(&mut bridge, state, handle)?;
        let newer = bridge.cancel_pointer(WINDOW).retirement.ok_or("new fence")?;
        checked(bridge.frame(WINDOW, 3, state).plan)?;
        assert!(!bridge.acknowledge_retirement(WINDOW, proof, state));
        let fresh = ready_proof(&bridge, newer)?;
        assert!(bridge.acknowledge_retirement(WINDOW, fresh, state));
        Ok(())
    }

    #[test]
    fn modal_or_inactive_frame_and_live_service_change_cannot_acknowledge_retirement() -> Check {
        let (mut bridge, mut state, handle) = framed()?;
        begin(&mut bridge, state, handle)?;
        let ticket = bridge.cancel_pointer(WINDOW).retirement.ok_or("ticket")?;
        for (generation, admission) in [
            (2, WorkspaceAdmission { unmodal: false, ..state.admission }),
            (3, WorkspaceAdmission { window_active: false, ..state.admission }),
            (4, WorkspaceAdmission { work_visible: false, ..state.admission }),
        ] {
            let blocked = Snapshot { admission, ..state };
            checked(bridge.frame(WINDOW, generation, blocked).plan)?;
            assert!(bridge.retirement_frame(WINDOW).is_none());
            assert!(!bridge.acknowledge_retirement(WINDOW, proof(ticket, generation, blocked), blocked));
            assert!(bridge.blocks_canvas());
        }
        checked(bridge.frame(WINDOW, 5, state).plan)?;
        let observed = ready_proof(&bridge, ticket)?;
        // The actual window can enter a prompt or close before another
        // render; the old Work-ready frame is not current admission.
        for admission in [
            WorkspaceAdmission { unmodal: false, ..state.admission },
            WorkspaceAdmission { window_active: false, ..state.admission },
            WorkspaceAdmission { work_visible: false, ..state.admission },
            WorkspaceAdmission { canvas_quiescent: false, ..state.admission },
        ] {
            assert!(!bridge.acknowledge_retirement(WINDOW, observed, Snapshot { admission, ..state }));
            assert!(bridge.blocks_canvas());
        }
        // The measured Work frame can precede worker drainage. Readiness
        // must come from the live host at acknowledgement, not the render.
        state.admission.canvas_quiescent = false;
        checked(bridge.frame(WINDOW, 6, state).plan)?;
        let measured = ready_proof(&bridge, ticket)?;
        assert!(!bridge.acknowledge_retirement(WINDOW, measured, state));
        state.admission.canvas_quiescent = true;
        assert!(bridge.acknowledge_retirement(WINDOW, measured, state));
        Ok(())
    }

    #[test]
    fn identical_context_changed_book_route_or_frame_does_not_reopen_old_geometry() -> Check {
        use crate::workspace_splitter::SizePreference;
        let (mut bridge, mut state, handle) = framed()?;
        begin(&mut bridge, state, handle)?;
        let ticket = bridge.cancel_pointer(WINDOW).retirement.ok_or("ticket")?;
        checked(bridge.frame(WINDOW, 2, state).plan)?;
        let observed = ready_proof(&bridge, ticket)?;
        // Latent inspector wish changes the full book without changing the
        // current canvas geometry or external Layout/Geometry stamp.
        let mut changed = state;
        changed
            .preferences
            .set(SizePreference { target: DockTarget { side: DockSide::Right, panel: Panel::Brush }, extent: 240 });
        assert_eq!(
            checked(state.context.project(state.preferences))?,
            checked(state.context.project(changed.preferences))?
        );
        assert!(!bridge.acknowledge_retirement(WINDOW, observed, changed)); // before rerender
        checked(bridge.frame(WINDOW, 3, changed).plan)?;
        assert!(!bridge.acknowledge_retirement(WINDOW, observed, changed));
        let fresh = ready_proof(&bridge, ticket)?;
        state = changed;
        state.route = None;
        assert!(!bridge.acknowledge_retirement(WINDOW, fresh, state));
        checked(bridge.frame(WINDOW, 4, state).plan)?;
        let fresh = ready_proof(&bridge, ticket)?;
        checked(bridge.frame(WINDOW, 5, state).plan)?;
        assert!(!bridge.acknowledge_retirement(WINDOW, fresh, state)); // stale exact frame
        let current = ready_proof(&bridge, ticket)?;
        assert!(bridge.acknowledge_retirement(WINDOW, current, state));
        Ok(())
    }

    #[test]
    fn changed_frame_cancels_and_overflow_is_fail_closed() -> Check {
        let (mut bridge, mut state, handle) = framed()?;
        begin(&mut bridge, state, handle)?;
        state.context.stamp.geometry += 1;
        let effect = bridge.frame(WINDOW, 2, state).effect;
        assert!(effect.retirement.is_some() && effect.terminal.is_none());
        let ticket = effect.retirement.ok_or("frame fence")?;
        assert!(!bridge.acknowledge_retirement(WINDOW, proof(ticket, 2, state), state));
        checked(bridge.frame(WINDOW, 3, state).plan)?;
        let fresh = ready_proof(&bridge, ticket)?;
        assert!(bridge.acknowledge_retirement(WINDOW, fresh, state));
        bridge.dispatch = u64::MAX;
        let exhausted = bridge.capture_down(WINDOW, Some(state), Origin::Gpui, press);
        assert_eq!(exhausted.effect.error, Some(BridgeError::Exhausted));
        assert!(bridge.blocks_canvas());
        Ok(())
    }
}
