//! Experimental native GPUI shell. Artwork, input and GPU work stay with their actual owners.

pub mod studio_shell;

use gpui::{
    AnyElement, AnyView, App, Bounds, Context, KeyDownEvent, QuitMode, Role, ScrollHandle, Subscription, Window,
    WindowBounds, WindowOptions, div, prelude::*, px, rgb, size,
};
use menrva_gpui_experiment::{
    focus_accessibility::{FocusId, OwnerEpoch, Scope},
    layout::{Inspector, Layout, LayoutPlan, Panel, ShellLayout},
    native_focus::{self as focus, HostIntent, KeyPolicy, NativeFocus},
    panel_chrome::{PanelNotice, native::notice},
    platform_services::{Services, lifecycle::intercept_close},
    studio_theme::{ChromeTokens, EdgeRole, SurfaceRole, TextRole, Theme},
    studio_toolbar::ToolbarRow,
    workspace_controls::{
        Availability, Choice, ControlGeometry, ControlIntent, PreferenceFeedback, native as controls, placement_label,
    },
    workspace_prefs::{PrefsError, WorkspacePrefs},
};
use std::{num::NonZeroU64, rc::Rc};
use studio_shell::{Navigation, Page, Status, back, inspector_id, tool_id};

const TOKENS: ChromeTokens = Theme::NeutralDark.tokens();
const CHROME: u32 = TOKENS.surface(SurfaceRole::Chrome).hex();
const PANEL: u32 = TOKENS.surface(SurfaceRole::Panel).hex();
const WELL: u32 = TOKENS.surface(SurfaceRole::Recessed).hex();
const EDGE: u32 = TOKENS.edge(EdgeRole::Decorative).hex();
const INK: u32 = TOKENS.text(TextRole::Primary).hex();
const MUTED: u32 = TOKENS.text(TextRole::Secondary).hex();
const CRIMSON: u32 = TOKENS.surface(SurfaceRole::Selected).hex();
const TEAL: u32 = TOKENS.edge(EdgeRole::Focus).hex();
const HEADER: f32 = 52.0;
const FOOTER: f32 = 30.0;

pub struct Studio {
    nav: Navigation,
    focus: NativeFocus,
    frame: u64,
    owner: OwnerEpoch,
    epoch: NonZeroU64,
    scroll: ScrollHandle,
    tools: Vec<ToolbarRow>,
    tool_scroll: ScrollHandle,
    message: Option<&'static str>,
    services: Services,
    feedback: PreferenceFeedback,
    _subscriptions: Vec<Subscription>,
    gallery: Option<AnyView>,
    #[cfg(feature = "native-viewport")]
    canvas: Option<native::Connection>,
    #[cfg(feature = "native-viewport")]
    canvas_observers: Option<(gpui::FocusHandle, Subscription, Subscription)>,
    #[cfg(feature = "native-viewport")]
    scheduled: bool,
}

impl Studio {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        restored: Option<Result<&WorkspacePrefs, &PrefsError>>,
    ) -> Self {
        window.set_window_title("Menrva · GPUI experiment");
        let (layout, feedback) = match restored {
            None => (ShellLayout::default(), PreferenceFeedback::Quiet),
            Some(Ok(prefs)) => (prefs.state(), PreferenceFeedback::restored(Ok(prefs.status()))),
            Some(Err(error)) => (ShellLayout::default(), PreferenceFeedback::restored(Err(error))),
        };
        let subscriptions = vec![
            cx.observe_window_bounds(window, Self::remeasure),
            cx.observe_window_display(window, Self::remeasure),
            NativeFocus::observe_window(Self::access, Self::deactivate, window, cx),
            cx.observe_window_activation(window, Self::focus_changed),
            cx.observe_window_visibility(window, |studio, _, window, cx| studio.remeasure(window, cx)),
        ];
        let weak = cx.weak_entity();
        intercept_close(window, cx, move |window, cx| {
            let _ = weak.update(cx, |studio, cx| studio.close_window(window, cx));
        });
        Self {
            nav: Navigation::new(layout),
            focus: NativeFocus::new(window, cx),
            frame: 0,
            owner: OwnerEpoch(NonZeroU64::MIN),
            epoch: NonZeroU64::MIN,
            scroll: ScrollHandle::new(),
            tools: Vec::new(),
            tool_scroll: ScrollHandle::new(),
            message: None,
            services: Services::new(window),
            feedback,
            _subscriptions: subscriptions,
            gallery: None,
            #[cfg(feature = "native-viewport")]
            canvas: None,
            #[cfg(feature = "native-viewport")]
            canvas_observers: None,
            #[cfg(feature = "native-viewport")]
            scheduled: false,
        }
    }

    fn close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.services.busy() || window.has_active_prompt() {
            self.message = Some("Finish the active operation before closing");
            cx.notify();
            return;
        }
        #[cfg(feature = "native-viewport")]
        if self.canvas.is_some() {
            self.close(cx);
            return;
        }
        window.remove_window();
    }

    /// The config owner may persist this on an explicit user request. No I/O on launch or selection.
    pub fn workspace(&self) -> ShellLayout {
        self.nav.layout
    }

    /// A real gallery can be mounted before any document is attached.
    pub fn set_gallery(&mut self, view: Option<AnyView>, cx: &mut Context<Self>) {
        self.gallery = view;
        cx.notify();
    }

    fn access(view: &mut Self) -> &mut NativeFocus {
        &mut view.focus
    }

    fn deactivate(&mut self) {
        #[cfg(feature = "native-viewport")]
        if let Some(link) = &mut self.canvas {
            link.publish(false, false);
        }
    }

    fn remeasure(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(feature = "native-viewport")]
        if let Some(link) = &mut self.canvas {
            link.invalidate();
        }
        self.focus_changed(window, cx);
    }

    fn focus_changed(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(feature = "native-viewport")]
        self.publish(_window);
        cx.notify();
    }

    fn availability(&self, panel: Panel) -> Availability {
        if self.panel_view(panel).is_some() {
            Availability::Available
        } else {
            Availability::Unavailable("No native controller")
        }
    }

    fn local_key(&mut self, _id: FocusId, event: &KeyDownEvent, _window: &mut Window, _cx: &mut Context<Self>) -> bool {
        let Scope::Modal(owner) = self.focus.scope() else { return false };
        let key = &event.keystroke;
        let m = key.modifiers;
        if event.prefer_character_input
            || m.shift
            || m.alt
            || m.platform
            || m.control
            || m.function
            || !matches!(key.key.as_str(), "up" | "down")
        {
            return false;
        }
        focus::step_workspace_focus(&mut self.focus, owner, &mut self.nav.chooser, key.key == "up", &self.scroll)
    }

    fn dispatch(&mut self, event: HostIntent, window: &mut Window, cx: &mut Context<Self>) {
        let modal = match self.focus.scope() {
            Scope::Modal(owner) => Some(owner),
            Scope::Workspace => None,
        };
        let intent = match event {
            HostIntent::Shortcut(_) => return, // A scope is not a command identity.
            HostIntent::FocusChanged(id) => {
                if let Some(owner) = modal {
                    focus::reveal_workspace_focus(&self.focus, owner, &mut self.nav.chooser, &self.scroll);
                } else if let Some(index) = self.tools.iter().position(|t| Some(tool_id(self.owner, t.action)) == id) {
                    self.tool_scroll.scroll_to_item(index);
                }
                self.focus_changed(window, cx);
                return;
            }
            HostIntent::Dismiss(owner) if modal == Some(owner) => ControlIntent::Dismiss,
            HostIntent::Dismiss(_) => return,
            HostIntent::Activate(id) if id == back(modal.unwrap_or(self.owner)) => ControlIntent::Dismiss,
            HostIntent::Activate(id) => {
                if modal.is_none() {
                    if let Some(tab) = Inspector::ALL.into_iter().find(|tab| inspector_id(self.owner, *tab) == id) {
                        if self.nav.inspect(tab) {
                            cx.notify();
                        }
                        return;
                    }
                    #[cfg(feature = "native-viewport")]
                    if let Some(intent) = self
                        .tools
                        .iter()
                        .find(|t| tool_id(self.owner, t.action) == id)
                        .and_then(|t| t.availability.ok())
                    {
                        self.activate_tool(intent, window, cx);
                        return;
                    }
                }
                let Some(intent) =
                    focus::workspace_intent(id, self.owner, modal, self.nav.chooser, |panel| self.availability(panel))
                else {
                    return;
                };
                intent
            }
        };
        let availability = match intent {
            ControlIntent::RevealFeature(p) => self.availability(p),
            _ => Availability::Unavailable("No feature requested"),
        };
        if matches!(intent, ControlIntent::OpenPresets | ControlIntent::OpenFeatures) {
            let Some(epoch) = self.epoch.checked_add(1) else { return };
            self.epoch = epoch;
            let owner = OwnerEpoch(epoch);
            if !self.nav.apply(intent, |_| availability) {
                return;
            }
            let initial = self.nav.chooser.cursor.map(|c| focus::workspace_choice_id(owner, c));
            self.focus.open_modal(self.focus.stamp(), owner, initial);
            if self.focus.scope() != Scope::Modal(owner) {
                self.nav.chooser.dismiss();
                return;
            }
            self.scroll = ScrollHandle::new();
        } else {
            if !self.nav.apply(intent, |_| availability) {
                return;
            }
            if let Some(owner) = modal {
                self.focus.close_modal(self.focus.stamp(), owner);
            }
        }
        self.focus.sync_focus(window, cx);
        self.remeasure(window, cx);
    }

    fn button(
        &self,
        id: FocusId,
        text: impl Into<String>,
        selected: Option<bool>,
        disabled: Option<&str>,
        cx: &Context<Self>,
    ) -> AnyElement {
        let Some(binding) = self.focus.binding(id) else { return div().into_any_element() };
        let mut base = div()
            .flex()
            .items_center()
            .flex_shrink_0()
            .rounded_md()
            .bg(rgb(if selected == Some(true) { CRIMSON } else { CHROME }))
            .text_sm()
            .px_2()
            .py_1()
            .child(text.into());
        if binding.handle.is_some() {
            base = base.cursor_pointer().hover(|style| style.bg(rgb(EDGE)));
        } else {
            base = base.text_color(rgb(TOKENS.text(TextRole::Disabled).hex()));
        }
        let choice = matches!(binding.control.scope, Scope::Modal(_)) && selected.is_some();
        let presentation = focus::Presentation {
            role: if choice { Role::ListBoxOption } else { Role::Button },
            selected: if choice { selected } else { None },
            disabled_description: disabled,
            colours: focus::FocusColours {
                normal_edge: TOKENS
                    .edge(if selected == Some(true) { EdgeRole::Selected } else { EdgeRole::Control })
                    .hex(),
                focused_edge: TEAL,
            },
        };
        focus::control(base, &binding, presentation, Self::access, Rc::new(Self::dispatch), cx).into_any_element()
    }

    fn chooser(
        &self,
        owner: OwnerEpoch,
        plan: LayoutPlan,
        geometry: ControlGeometry,
        cx: &Context<Self>,
    ) -> AnyElement {
        let label = if matches!(self.nav.chooser.cursor, Some(Choice::Preset(_))) { "Workspaces" } else { "Features" };
        let mut list =
            focus::workspace_scroll(&self.scroll, owner, label.into()).flex_1().min_h_0().flex().flex_col().gap_1();
        for choice in self.nav.chooser.choices() {
            let (selected, where_, disabled) = match choice {
                Choice::Preset(p) => (self.nav.layout.layout == p, None, None),
                Choice::Feature(p) => {
                    let unavailable = match self.availability(p) {
                        Availability::Available => None,
                        Availability::Unavailable(s) => Some(s),
                    };
                    (self.nav.feature == Some(p), Some(placement_label(plan.placement(p))), unavailable)
                }
            };
            let mut text = choice.label().to_owned();
            if let Some(detail) = disabled.or(where_) {
                text.push_str(" · ");
                text.push_str(detail);
            }
            list =
                list.child(self.button(focus::workspace_choice_id(owner, choice), text, Some(selected), disabled, cx));
        }
        div()
            .w(px(geometry.drawer_width as f32))
            .h(px(geometry.drawer_height as f32))
            .flex()
            .flex_col()
            .p_2()
            .gap_2()
            .bg(rgb(PANEL))
            .child(div().flex().items_center().justify_between().child(label).child(self.button(
                back(owner),
                "Close",
                None,
                None,
                cx,
            )))
            .child(list)
            .into_any_element()
    }

    fn panel_view(&self, panel: Panel) -> Option<AnyView> {
        if matches!(self.status(), Status::Closing | Status::Fatal(_)) {
            return None;
        }
        if panel == Panel::Files {
            return self.gallery.clone();
        }
        #[cfg(feature = "native-viewport")]
        if let Some(link) = &self.canvas {
            return link.host.panel(panel);
        }
        None
    }

    fn destination(&self, panel: Panel, cx: &Context<Self>) -> AnyElement {
        let mut content =
            div().size_full().min_h_0().min_w_0().overflow_hidden().bg(rgb(PANEL)).p_2().flex().flex_col().gap_2();
        if self.nav.page() == Page::Work && self.nav.layout.layout == Layout::Studio {
            let mut tabs = div().flex().gap_1();
            for inspector in Inspector::ALL {
                tabs = tabs.child(self.button(
                    inspector_id(self.owner, inspector),
                    inspector.label(),
                    Some(inspector == self.nav.layout.inspector),
                    None,
                    cx,
                ));
            }
            content = content.child(tabs);
        }
        if let Some(view) = self.panel_view(panel) {
            content = content.child(view);
        } else {
            content = content.child(div().text_sm().child(panel.label())).child(notice(
                panel,
                PanelNotice::Unavailable("No native controller"),
                TOKENS.panel_tokens(),
            ));
        }
        content.into_any_element()
    }

    fn status(&self) -> Status {
        #[cfg(feature = "native-viewport")]
        if let Some(link) = &self.canvas {
            return link.gate.status();
        }
        Status::Disconnected
    }

    fn viewport(&self, _cx: &Context<Self>) -> AnyElement {
        let status = self.status();
        let area = div().flex_1().min_h_0().min_w_0().overflow_hidden().bg(rgb(WELL));
        #[cfg(feature = "native-viewport")]
        if let Some(link) = &self.canvas
            && !matches!(status, Status::Fatal(_) | Status::Closing)
        {
            let token = link.token;
            let measure = _cx.weak_entity();
            let paint = _cx.weak_entity();
            let canvas = gpui::canvas(
                move |bounds, window, app| {
                    measure.update(app, |studio, cx| studio.measure(token, bounds, window, cx)).unwrap_or(false)
                },
                move |bounds, ready, window, app| {
                    if ready {
                        let _ = paint.update(app, |studio, cx| studio.paint(token, bounds, window, cx));
                    }
                },
            )
            .size_full();
            let id = studio_shell::canvas(self.owner);
            let Some(binding) = self.focus.binding(id) else {
                return area.border_1().border_color(rgb(WELL)).child(canvas).into_any_element();
            };
            let stamp = binding.stamp;
            let presentation = focus::Presentation {
                role: Role::Group,
                selected: None,
                disabled_description: None,
                colours: focus::FocusColours { normal_edge: WELL, focused_edge: TEAL },
            };
            return focus::control(area, &binding, presentation, Self::access, Rc::new(Self::dispatch), _cx)
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    _cx.listener(move |studio, _, window, cx| {
                        if matches!(
                            studio.focus.request_focus(
                                stamp,
                                id,
                                menrva_gpui_experiment::focus_accessibility::Origin::Pointer
                            ),
                            focus::Route::Focus(_)
                        ) {
                            studio.focus.sync_focus(window, cx);
                            studio.focus_changed(window, cx);
                        }
                    }),
                )
                .child(canvas)
                .into_any_element();
        }
        area.flex()
            .flex_col()
            .justify_center()
            .items_center()
            .gap_2()
            .child(div().text_xl().child(status.label()))
            .child(div().text_sm().text_color(rgb(MUTED)).child(status.detail()))
            .into_any_element()
    }

    fn work(&self, plan: LayoutPlan, cx: &Context<Self>) -> AnyElement {
        let mut row = div().flex().flex_1().min_h_0().min_w_0();
        if plan.rail_width != 0 {
            let rail = div().w(px(plan.rail_width as f32)).flex_shrink_0().bg(rgb(PANEL)).overflow_hidden();
            row = row.child(if let Some(tools) = self.panel_view(Panel::Tools) {
                rail.child(tools)
            } else {
                rail.flex()
                    .flex_col()
                    .items_center()
                    .pt_3()
                    .gap_1()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child("Tools")
                    .child("Offline")
            });
        }
        if let Some(dock) = plan.left {
            row = row.child(div().w(px(dock.extent as f32)).flex_shrink_0().child(self.destination(dock.panel, cx)));
        }
        row = row.child(self.viewport(cx));
        if let Some(dock) = plan.right {
            row = row.child(div().w(px(dock.extent as f32)).flex_shrink_0().child(self.destination(dock.panel, cx)));
        }
        let mut body = div().flex_1().min_h_0().flex().flex_col().child(row);
        if let Some(deck) = plan.bottom {
            body = body.child(div().h(px(deck.extent as f32)).flex_shrink_0().child(self.destination(deck.panel, cx)));
        }
        body.into_any_element()
    }
}

impl Render for Studio {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let size = window.viewport_size();
        let width = f32::from(size.width);
        let height = f32::from(size.height);
        let (plan, geometry) = self.nav.plan(width, height - HEADER - FOOTER);
        let status = self.status();
        let live = matches!(status, Status::Connected);
        #[cfg(feature = "native-viewport")]
        self.refresh_tools(width, window);
        let entries = self
            .nav
            .controls(self.owner, self.focus.scope(), plan, live, &self.tools, |panel| self.availability(panel));
        let before = self.focus.focused();
        self.frame = self.frame.saturating_add(1);
        if self.focus.replace_frame(self.frame, entries, cx).is_err() {
            self.deactivate();
            return div().id("focus-error").role(Role::Alert).child("Studio focus unavailable").into_any_element();
        }
        self.focus.sync_after_render(Self::access, window, cx);
        if before != self.focus.focused()
            && let Scope::Modal(owner) = self.focus.scope()
        {
            focus::reveal_workspace_focus(&self.focus, owner, &mut self.nav.chooser, &self.scroll);
        }
        #[cfg(feature = "native-viewport")]
        self.track_canvas(window, cx);
        let root = match self.focus.scope() {
            Scope::Modal(owner) => {
                let (_, full) = self.nav.plan(width, height);
                focus::modal_surface(owner, "Workspace chooser".into(), &self.focus)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(self.chooser(owner, plan, full, cx))
            }
            Scope::Workspace => {
                let mut title = div()
                    .w_full()
                    .h(px(HEADER))
                    .flex_shrink_0()
                    .px_2()
                    .flex()
                    .gap_2()
                    .items_center()
                    .border_b_1()
                    .border_color(rgb(EDGE));
                if width >= 660. {
                    title = title
                        .child(div().text_xl().child("Menrva"))
                        .child(div().text_xs().text_color(rgb(TEAL)).child("GPUI"));
                }
                let label = if geometry.compact {
                    "Workspace".to_owned()
                } else {
                    format!("Workspace · {}", self.nav.layout.layout.label())
                };
                title = title
                    .child(self.button(focus::workspace_trigger_id(self.owner, true), label, None, None, cx))
                    .child(self.button(focus::workspace_trigger_id(self.owner, false), "Features", None, None, cx));
                if self.nav.feature.is_some() {
                    title = title.child(self.button(back(self.owner), "Back", None, None, cx));
                } else if !self.tools.is_empty() {
                    let mut bar = div()
                        .id("studio-tools")
                        .role(Role::Group)
                        .aria_label("Canvas actions")
                        .flex()
                        .min_w_0()
                        .flex_1()
                        .overflow_x_scroll()
                        .track_scroll(&self.tool_scroll)
                        .gap_1();
                    for tool in &self.tools {
                        let reason = tool.availability.err().map(|e| e.label());
                        let mut text = tool.action.label().to_owned();
                        if reason.is_some() {
                            text.push_str(" · Unavailable");
                        }
                        bar = bar.child(self.button(
                            tool_id(self.owner, tool.action),
                            text,
                            Some(tool.selected),
                            reason,
                            cx,
                        ));
                    }
                    title = title.child(bar);
                }
                let mut footer = div()
                    .id("studio-status")
                    .role(if matches!(status, Status::Fatal(_)) { Role::Alert } else { Role::Status })
                    .h(px(FOOTER))
                    .flex_shrink_0()
                    .px_3()
                    .flex()
                    .gap_3()
                    .items_center()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .border_t_1()
                    .border_color(rgb(EDGE))
                    .aria_label(status.label())
                    .aria_description(status.detail())
                    .child(status.label());
                let colours = menrva_gpui_experiment::studio_theme::native::workspace_colours(TOKENS);
                if let Some(feedback) = controls::feedback(self.feedback, colours) {
                    footer = footer.child(feedback);
                } else if width >= 660. {
                    footer = footer.child(self.message.unwrap_or("Command search unavailable"));
                }
                let body = if let Some(panel) = self.nav.feature {
                    div().flex_1().min_h_0().child(self.destination(panel, cx)).into_any_element()
                } else {
                    self.work(plan, cx)
                };
                div()
                    .id("studio")
                    .size_full()
                    .track_focus(self.focus.fallback_handle())
                    .flex()
                    .flex_col()
                    .child(title)
                    .child(body)
                    .child(footer)
            }
        };
        // Scope alone is never permission to infer or execute a command.
        focus::capture_keys(
            root.overflow_hidden().bg(rgb(CHROME)).text_color(rgb(INK)),
            self.focus.stamp(),
            Self::access,
            |_, _| KeyPolicy::default(),
            Self::local_key,
            Rc::new(Self::dispatch),
            cx,
        )
        .into_any_element()
    }
}

/// Nonblocking GPUI boundary. The host owns the serialized session, input,
/// GPU waits and deadline timer. The shell owns only the reference viewport.
#[cfg(feature = "native-viewport")]
pub mod native {
    use super::*;
    use gpui::Pixels;
    use menrva_core::CanvasSession;
    use menrva_gpui_experiment::{
        app_actions::{BlockReason, Blocked},
        command_palette_model as palette,
        dispatch::{AfterCancel, SessionToken},
        document_session::{Leave, Phase, Snapshot, Stamp},
        frame_publisher::{FrameTask, Reply},
        input_bridge::Command,
        native_input::NativeInput,
        native_viewport::{Binding, NativeViewport, SessionSource, SourceError, ViewError},
        platform_services::{
            Document, Pending,
            exit::Exit,
            lifecycle::{Barrier, Clearance},
        },
        staging::StageError,
        studio_toolbar::{self as toolbar, ToolbarHost, ToolbarIntent, ToolbarTarget},
        viewport::{Completion, FrameTicket},
    };
    use std::{sync::Weak, time::Instant};
    use studio_shell::{Admission, Gate};

    /// Keep the ticket and its unique terminal reply paired across the worker boundary.
    #[must_use]
    pub struct Job(FrameTask<CanvasSession>);
    #[must_use]
    pub struct Delivery(FrameTicket, Reply<SourceError>);

    impl Job {
        /// Run only on the serialized session worker.
        pub fn run(self, source: &mut SessionSource) -> Delivery {
            Delivery(self.0.ticket(), self.0.run(source))
        }
        /// For a refused job that has never started.
        pub fn cancel(self, reason: SourceError) -> Delivery {
            Delivery(self.0.ticket(), self.0.cancel(reason))
        }
    }

    pub trait Host: ToolbarHost<SessionToken> {
        /// Exactly one NativeInput per native window. Hardware event readers
        /// use this same epoch and capture owner. No GPUI mouse promotion.
        fn input(&mut self) -> &mut NativeInput;
        /// On geometry/session teardown fold CancelAll into the mandatory
        /// dispatcher barrier. Other focus changes retain FIFO cancellation.
        fn interrupted(&mut self, token: SessionToken, cancel: Command, barrier: bool);
        fn toolbar(&self, token: SessionToken) -> toolbar::Admission;
        /// Return a cancellation on refusal. Otherwise deliver once via finish.
        fn submit(&mut self, job: Job) -> Option<Delivery>;
        /// Replace the current deadline. Call request_frame only when due.
        fn wake(&mut self, token: SessionToken, due: Option<Instant>);
        /// Stop ingress, drain, and drive DocumentSession::begin_retirement
        /// through finish_retirement. Resume on resize. Return review_close
        /// on close. Never discard based on this request alone.
        fn retire(&mut self, token: SessionToken, after: AfterCancel);
        fn resume(&mut self, stamp: Stamp);
        /// Recheck the exact review, release frame resources and commit only
        /// Next::Close with settled host work. Report the outcome once.
        fn commit_close(&mut self, stamp: Stamp, leave: Leave);
        fn panel(&self, panel: Panel) -> Option<AnyView>;
    }

    pub struct Connection {
        pub(super) host: Box<dyn Host>,
        pub(super) gate: Gate,
        view: NativeViewport,
        session: Weak<CanvasSession>,
        pub(super) token: SessionToken,
        last: Option<Admission>,
        bounds: Option<(Bounds<Pixels>, f32)>,
        dirty: bool,
        review: Option<(Stamp, Document)>,
        permission: Option<Pending<Clearance>>,
        prompt: Option<gpui::Task<()>>,
    }

    impl Connection {
        /// Supply frame_source, token and binding from one DocumentSession. The
        /// producer independently verifies its session before issuing a draw.
        pub fn new(
            host: Box<dyn Host>,
            session: Weak<CanvasSession>,
            token: SessionToken,
            binding: Binding,
        ) -> Result<Self, ViewError> {
            let mut view = NativeViewport::new()?;
            view.attach(Some(binding))?;
            Ok(Self {
                host,
                gate: Gate::default(),
                view,
                session,
                review: None,
                permission: None,
                prompt: None,
                token,
                last: None,
                bounds: None,
                dirty: false,
            })
        }

        fn publish(&mut self, active: bool, focused: bool) {
            let state = self.gate.admission(active, focused);
            if self.last != Some(state) {
                self.last = Some(state);
                match state.install(self.host.input()) {
                    Ok(Some(cancel)) => {
                        self.host.interrupted(self.token, cancel, self.gate.closing() || !self.gate.may_measure())
                    }
                    Ok(None) => {}
                    Err(_) => self.gate.stop("Input epoch exhausted"),
                }
            }
        }

        pub(super) fn invalidate(&mut self) {
            self.bounds = None;
            self.dirty = false;
            let cancel = self.gate.invalidate();
            self.publish(false, false);
            self.host.wake(self.token, None);
            if cancel {
                self.host.retire(self.token, AfterCancel::ResumeSameSession);
            }
        }

        fn fault(&mut self, reason: &'static str) {
            self.gate.stop(reason);
            self.host.wake(self.token, None);
            self.publish(false, false);
            if let Err(error) = self.view.attach(None) {
                eprintln!("Menrva GPUI detach failed: {error:?}");
            }
        }

        fn resized(&mut self, bounds: Bounds<Pixels>, scale: f32) {
            if !self.gate.may_measure() || self.bounds == Some((bounds, scale)) {
                return;
            }
            if self.bounds.is_some() {
                self.invalidate();
                if !self.gate.may_measure() {
                    return;
                }
            }
            // Force a fresh generation even if the window returned to its old
            // dimensions while the previous token was becoming quiescent.
            self.bounds = Some((bounds, scale));
            let result = self.view.resize(Bounds::default(), scale).and_then(|_| self.view.resize(bounds, scale));
            match result {
                Ok(geometry) => {
                    self.gate.measured(Ok(geometry));
                    self.dirty = geometry.is_some();
                }
                Err(ViewError::Geometry(error)) => self.gate.measured(Err(error)),
                Err(error) => {
                    eprintln!("Menrva GPUI resize failed: {error:?}");
                    self.fault("Viewport resize failed");
                }
            }
        }
    }

    // Reuse the same catalogue and command owner for projection and dispatch.
    impl palette::Host<SessionToken> for Connection {
        fn context(&self, owner: SessionToken) -> palette::Context {
            self.host.context(owner)
        }
        fn supports(&self, owner: SessionToken, target: palette::Target) -> bool {
            self.host.supports(owner, target)
        }
        fn invoke(&mut self, owner: SessionToken, target: palette::Target) -> palette::Receipt {
            self.host.invoke(owner, target)
        }
    }
    // Smudge stays default-disabled until its separately qualified route exists.
    impl ToolbarHost<SessionToken> for Connection {}

    impl Studio {
        fn reset_owner(&mut self, window: &Window, cx: &Context<Self>) {
            self.nav.reset_transient();
            self.focus = NativeFocus::new(window, cx);
            self.epoch = self.epoch.saturating_add(1);
            self.owner = OwnerEpoch(self.epoch);
            self.canvas_observers = None;
            self.tools.clear();
            self.message = None;
        }

        pub(super) fn track_canvas(&mut self, window: &mut Window, cx: &mut Context<Self>) {
            let id = studio_shell::canvas(self.owner);
            let handle = self.focus.binding(id).and_then(|b| b.handle);
            if self.canvas_observers.as_ref().map(|(h, _, _)| h) != handle.as_ref() {
                self.canvas_observers = handle.map(|h| {
                    let on = cx.on_focus(&h, window, Self::focus_changed);
                    let off = cx.on_blur(&h, window, Self::focus_changed);
                    (h, on, off)
                });
            }
            self.publish(window);
        }

        pub(super) fn refresh_tools(&mut self, width: f32, window: &Window) {
            let Some(link) = &self.canvas else {
                self.tools.clear();
                return;
            };
            if width < 560. || self.nav.page() != Page::Work || link.gate.status() != Status::Connected {
                self.tools.clear();
                return;
            }
            let mut admission = link.host.toolbar(link.token);
            admission.ready &= window.is_window_active() && !self.services.busy() && !window.has_active_prompt();
            let next = admission.rows(link.token, link).to_vec();
            if self.tools != next {
                self.focus.cancel();
            }
            self.tools = next;
        }

        pub(super) fn activate_tool(&mut self, intent: ToolbarIntent, window: &mut Window, cx: &mut Context<Self>) {
            if self.nav.page() != Page::Work
                || !window.is_window_active()
                || !window.is_visible()
                || window.has_active_prompt()
                || self.services.busy()
            {
                return;
            }
            let Some(link) = &mut self.canvas else { return };
            let token = link.token;
            if link.gate.status() != Status::Connected {
                return;
            }
            let Ok(ToolbarTarget::Catalog { target, .. }) = link.host.toolbar(token).admit(intent, token, link) else {
                self.message = Some("Action unavailable");
                cx.notify();
                return;
            };
            match link.host.invoke(token, target) {
                palette::Receipt::Applied => {
                    self.message = None;
                    self.request_frame(token, window, cx);
                }
                palette::Receipt::Refused => self.message = Some("Action refused"),
                palette::Receipt::Uncertain => self.fatal(token, "Action outcome uncertain", window, cx),
            }
            cx.notify();
        }
    }
    impl Studio {
        pub fn connect(
            &mut self,
            next: Box<Connection>,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) -> Result<(), Box<Connection>> {
            if self.canvas.is_some() {
                return Err(next);
            }
            self.reset_owner(window, cx);
            self.canvas = Some(*next);
            self.remeasure(window, cx);
            Ok(())
        }

        pub(super) fn publish(&mut self, window: &Window) {
            if let Some(link) = &mut self.canvas {
                let active = window.is_visible() && window.is_window_active() && self.nav.page() == Page::Work;
                let id = studio_shell::canvas(self.owner);
                let focused = self.focus.focused() == Some(id)
                    && self.focus.binding(id).and_then(|b| b.handle).is_some_and(|h| h.is_focused(window));
                link.publish(active, focused);
            }
        }

        pub(super) fn measure(
            &mut self,
            token: SessionToken,
            bounds: Bounds<Pixels>,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) -> bool {
            if !window.is_visible() || self.nav.page() != Page::Work {
                return false;
            }
            let Some(link) = self.canvas.as_mut().filter(|v| v.token == token) else { return false };
            let before = link.gate.status();
            link.resized(bounds, window.scale_factor());
            if before != link.gate.status() {
                cx.notify();
            }
            let ready = link.gate.can_paint();
            self.schedule(window, cx);
            ready
        }

        pub(super) fn paint(
            &mut self,
            token: SessionToken,
            bounds: Bounds<Pixels>,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) {
            let Some(link) = self.canvas.as_mut().filter(|v| v.token == token && v.gate.can_paint()) else { return };
            match link.view.paint(window, bounds) {
                Ok(Some(ticket)) if link.view.acknowledged() == Some(ticket) => {
                    if !link.gate.painted() {
                        return;
                    }
                }
                Ok(None) => return,
                Err(ViewError::Moved) => link.invalidate(),
                Err(error) => {
                    eprintln!("Menrva GPUI scene failed: {error:?}");
                    link.fault("Canvas scene submission failed");
                }
                Ok(Some(_)) => link.fault("Scene acknowledgement did not match"),
            }
            self.focus_changed(window, cx);
        }

        fn schedule(&mut self, window: &mut Window, cx: &Context<Self>) {
            if self.scheduled || !self.canvas.as_ref().is_some_and(|link| link.dirty && link.gate.can_begin()) {
                return;
            }
            self.scheduled = true;
            cx.on_next_frame(window, |studio, window, cx| {
                studio.scheduled = false;
                if !window.is_visible() || studio.nav.page() != Page::Work {
                    return;
                }
                let Some(link) = studio.canvas.as_mut().filter(|link| link.dirty && link.gate.can_begin()) else {
                    return;
                };
                link.dirty = false;
                match link.view.begin() {
                    Ok(Some(task)) => {
                        link.gate.submitted(task.ticket());
                        if let Some(cancelled) = link.host.submit(Job(task)) {
                            studio.finish(cancelled, window, cx);
                        }
                    }
                    Ok(None) => {}
                    Err(error) => {
                        eprintln!("Menrva GPUI frame request failed: {error:?}");
                        link.fault("Could not start canvas frame");
                        cx.notify();
                    }
                }
            });
        }

        pub fn request_frame(&mut self, token: SessionToken, window: &mut Window, cx: &Context<Self>) {
            if let Some(link) = self.canvas.as_mut().filter(|v| v.token == token && v.gate.can_paint()) {
                link.view.request_redraw();
                link.dirty = true;
                self.schedule(window, cx);
            }
        }

        /// Never flag a queued scene as displayed or a staged image as a GPU fence.
        pub fn finish(&mut self, delivery: Delivery, window: &mut Window, cx: &mut Context<Self>) {
            let Some(link) = &mut self.canvas else { return };
            if !link.gate.returned(delivery.0) {
                return;
            }
            match link.view.publish(delivery.1) {
                Ok(Completion::Accepted) if link.gate.can_paint() => {
                    let wake = link.view.wake();
                    link.host.wake(link.token, wake.and_then(|notice| notice.due));
                    if wake.is_some_and(|wake| wake.wants_frame) {
                        link.view.request_redraw();
                        link.dirty = true;
                    }
                    cx.notify();
                }
                Ok(Completion::Accepted | Completion::Stale) => {}
                Err(ViewError::Source(
                    SourceError::NoDraw | SourceError::Staging(StageError::BudgetExhausted | StageError::Capacity),
                )) => {
                    // No hot retry. Preserve an already accepted scene and
                    // await the next explicit input, document or timer wake.
                    eprintln!("Menrva GPUI reference frame unavailable");
                }
                other => {
                    eprintln!("Menrva GPUI publication failed: {other:?}");
                    link.fault("Canvas frame publication failed");
                    cx.notify();
                }
            }
            self.schedule(window, cx);
        }

        pub fn fatal(
            &mut self,
            token: SessionToken,
            reason: &'static str,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) {
            let Some(link) = self.canvas.as_mut().filter(|v| v.token == token) else { return };
            link.fault(reason);
            self.reset_owner(window, cx);
            self.focus_changed(window, cx);
        }

        pub fn action_status(
            &mut self,
            token: SessionToken,
            blocked: Option<Blocked>,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) {
            let Some(link) = self.canvas.as_mut().filter(|v| v.token == token) else { return };
            match blocked {
                Some(b) if matches!(b.reason, BlockReason::Uncertain | BlockReason::ForeignSession) => {
                    self.fatal(token, b.plan.name, window, cx);
                    return;
                }
                Some(b) => link.gate.block(Some(b.plan.name)),
                None => {
                    link.gate.block(None);
                    self.request_frame(token, window, cx);
                }
            }
            self.focus_changed(window, cx);
        }

        pub(super) fn close(&mut self, cx: &mut Context<Self>) {
            let Some(link) = &mut self.canvas else { return };
            let cancel = link.gate.start_close();
            link.publish(false, false);
            link.host.wake(link.token, None);
            if cancel {
                link.host.retire(link.token, AfterCancel::Detach);
            }
            cx.notify();
        }

        /// Accept only the original source after a completed resize or an
        /// abandoned close. The caller retains early replies for later delivery.
        pub fn resumed(
            &mut self,
            previous: SessionToken,
            next: SessionToken,
            source: &Weak<CanvasSession>,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) -> bool {
            let Some(link) =
                self.canvas.as_mut().filter(|v| v.token == previous && next != previous && source.ptr_eq(&v.session))
            else {
                return false;
            };
            if link.gate.has_job() {
                return false;
            }
            let resize = link.gate.resumed();
            if !resize {
                if link.review.is_none() || link.permission.is_some() || link.prompt.is_some() {
                    return false;
                }
                link.review = None;
                link.gate.resume_editing();
            }
            link.token = next;
            link.bounds = None;
            link.dirty = false;
            link.last = None;
            link.publish(false, false);
            if link.gate.closing() {
                link.host.retire(next, AfterCancel::Detach);
            }
            self.focus.cancel();
            self.focus_changed(window, cx);
            true
        }

        /// The broker must hold the reviewed session frozen. No filesystem or
        /// document operation runs inside the window callback.
        pub fn review_close(
            &mut self,
            snapshot: &Snapshot,
            current: Document,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) -> bool {
            let stamp = snapshot.stamp;
            let Some(link) = self.canvas.as_mut().filter(|v| v.token == stamp.token()) else { return false };
            if !link.gate.closing()
                || !link.gate.can_detach()
                || link.review.is_some()
                || snapshot.phase != Phase::Reviewing
                || !matches!(current, Document::Canvas{session,edits,..} if session==stamp.token()&&edits==stamp.edits())
                || (snapshot.dirty && !current.dirty())
            {
                return false;
            }
            link.review = Some((stamp, current));
            let Ok(request) = self.services.request_exit(window, cx, current, Exit::CloseWindow) else {
                link.host.resume(stamp);
                return true;
            };
            link.prompt = Some(cx.spawn_in(window, async move |weak, app| {
                let response = request.await;
                let _ = weak.update_in(app, move |studio, _, cx| {
                    let Some(link) = studio.canvas.as_mut().filter(|v| v.review == Some((stamp, current))) else {
                        return;
                    };
                    link.prompt = None;
                    match response {
                        Ok(approval) if approval.check(&current).is_ok() => {
                            let leave =
                                if current.dirty() { Leave::DiscardReviewedChanges } else { Leave::OnlyIfClean };
                            link.permission = Some(approval);
                            link.host.commit_close(stamp, leave);
                        }
                        _ => link.host.resume(stamp),
                    }
                    cx.notify();
                });
            }));
            true
        }

        /// Report only the matching worker commit result. A failed commit
        /// leaves the old session in review and requires a fresh input token.
        pub fn close_result(
            &mut self,
            stamp: Stamp,
            outcome: Result<Option<SessionToken>, menrva_gpui_experiment::document_session::Error>,
            barrier: Barrier,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) -> bool {
            let Some(link) = &mut self.canvas else { return false };
            let Some((pending, current)) = link.review else { return false };
            if pending != stamp || link.permission.is_none() {
                return false;
            }
            match outcome {
                Err(_) => {
                    link.permission = None;
                    self.message = Some("Close refused");
                    link.host.resume(stamp);
                    cx.notify();
                    return true;
                }
                Ok(Some(_)) => {
                    link.fault("Close returned a replacement document");
                    cx.notify();
                    return true;
                }
                Ok(None) => {}
            }
            if barrier != Barrier::Drained || window.has_active_prompt() {
                return false;
            }
            if let Err(error) = link.view.attach(None) {
                eprintln!("Menrva GPUI viewport retirement failed: {error:?}");
                link.fault("Viewport retirement failed");
                cx.notify();
                return false;
            }
            let Some(permission) = link.permission.take() else { return false };
            self.canvas = None;
            self.reset_owner(window, cx);
            if let Err(error) = self.services.finish_exit(window, cx, current, permission, barrier) {
                eprintln!("Menrva GPUI close permission expired: {error:?}");
                self.message = Some("Artwork closed · window remains open");
                cx.notify();
            }
            true
        }
    }
}

fn main() -> std::process::ExitCode {
    use std::cell::Cell;
    let failed = Rc::new(Cell::new(false));
    let failure = Rc::clone(&failed);
    gpui_platform::application().with_quit_mode(QuitMode::LastWindowClosed).run(move |app: &mut App| {
        let bounds = Bounds::centered(None, size(px(1280.0), px(840.0)), app);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(320.), px(200.))),
            ..Default::default()
        };
        let opening = app.open_window(options, |window, app| app.new(|cx| Studio::new(window, cx, None)));
        app.spawn(async move |cx: &mut gpui::AsyncApp| match opening.await {
            Ok(_) => cx.update(|app| app.activate(false)),
            Err(error) => {
                failure.set(true);
                eprintln!("Menrva GPUI could not open the Studio window: {error:#}");
                cx.update(|app| app.quit());
            }
        })
        .detach();
    });
    if failed.get() { std::process::ExitCode::FAILURE } else { std::process::ExitCode::SUCCESS }
}
