//! Experimental native GPUI shell. Artwork, input and GPU work stay with their actual owners.

// Proving Job: Send reaches the canvas session's nested WGPU pipeline types.
#![cfg_attr(all(feature = "native-viewport", unix), recursion_limit = "256")]

use menrva_gpui_experiment::studio_shell;

use gpui::{
    AnyElement, App, Bounds, Context, KeyDownEvent, QuitMode, Role, ScrollHandle, Subscription, Window, WindowBounds,
    WindowOptions, div, prelude::*, px, rgb, size,
};
use menrva_gpui_experiment::{
    dock_panel_host::{DockPlan, Slot, SlotContent, native::compose},
    focus_accessibility::{FocusId, OwnerEpoch, Scope},
    layout::{Inspector, Layout, LayoutPlan, Panel, ShellLayout},
    native_focus::{self as focus, HostIntent, KeyPolicy, NativeFocus},
    panel_chrome::{PanelNotice, native::notice},
    platform_services::{Services, lifecycle::intercept_close},
    studio_theme::{ChromeMetrics, EdgeRole, SurfaceRole, TextRole},
    studio_toolbar::ToolbarRow,
    workspace_controls::{
        Availability, Choice, ControlGeometry, ControlIntent, PreferenceFeedback, native as controls, placement_label,
    },
    workspace_prefs::{PrefsError, WorkspacePrefs},
    workspace_splitter::ResizeStamp,
};
use std::{num::NonZeroU64, rc::Rc};
use studio_shell::{Navigation, Page, Status, back, inspector_id, tool_id};

use studio_shell::settings::{self, Edit, Workspace};
const HEADER: f32 = 52.0;
const FOOTER: f32 = 30.0;

/// A successful GPUI item reveal is consumed during prepaint. A shorter
/// list or a narrower row can clip the same focused choice on a later frame.
#[derive(Default)]
struct ChooserViewport {
    last: Option<(OwnerEpoch, u32, u32)>,
}

impl ChooserViewport {
    fn needs_reveal(&mut self, owner: OwnerEpoch, geometry: ControlGeometry, focus_changed: bool) -> bool {
        let next = (owner, geometry.drawer_width, geometry.drawer_height);
        self.last.replace(next) != Some(next) || focus_changed
    }
}

pub struct Studio {
    nav: Navigation,
    settings: Workspace,
    save: Option<gpui::Task<()>>,
    settings_scroll: focus::DirectListReveal,
    layout_generation: u64,
    geometry_generation: u64,
    focus: NativeFocus,
    frame: u64,
    owner: OwnerEpoch,
    epoch: NonZeroU64,
    scroll: ScrollHandle,
    chooser_viewport: ChooserViewport,
    tools: Vec<ToolbarRow>,
    toolbar_admission: Option<menrva_gpui_experiment::studio_toolbar::Admission>,
    header_scroll: focus::DirectListReveal,
    header_content: studio_shell::HeaderContent,
    inspector_scroll: focus::DirectListReveal,
    #[cfg(all(feature = "native-viewport", unix))]
    launch_scroll: focus::DirectListReveal,
    message: Option<&'static str>,
    services: Services,
    feedback: PreferenceFeedback,
    _subscriptions: Vec<Subscription>,
    #[cfg(all(feature = "native-viewport", unix))]
    gallery: Option<browse::Gallery>,
    #[cfg(feature = "native-viewport")]
    search: native::Search,
    #[cfg(feature = "native-viewport")]
    menu: native::Menu,
    #[cfg(feature = "native-viewport")]
    mounts: Vec<native::Mount>,
    #[cfg(feature = "native-viewport")]
    canvas: Option<native::Connection>,
    #[cfg(feature = "native-viewport")]
    canvas_observers: Option<(gpui::FocusHandle, Subscription, Subscription)>,
    #[cfg(feature = "native-viewport")]
    scheduled: bool,
    #[cfg(all(feature = "native-viewport", unix))]
    lost: Option<Box<native::session::Lost>>,
    #[cfg(all(feature = "native-viewport", unix))]
    selecting: Option<gpui::Task<()>>,
    #[cfg(all(feature = "native-viewport", unix))]
    document_task: Option<gpui::Task<()>>,
    #[cfg(all(feature = "native-viewport", unix))]
    document_status: Option<Status>,
    #[cfg(all(feature = "native-viewport", unix))]
    worker_seconds: Option<u64>,
    #[cfg(all(feature = "native-viewport", unix))]
    inspector: native::session::InspectorHost,
    #[cfg(all(feature = "native-viewport", unix))]
    close_when_ready: bool,
}

impl Studio {
    pub fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        restored: Option<Result<WorkspacePrefs, PrefsError>>,
    ) -> Self {
        window.set_window_title("Menrva · GPUI experiment");
        let (settings, layout, feedback) = Workspace::restore(restored);
        #[cfg(all(feature = "native-viewport", unix))]
        let bounds = {
            // GPUI 0.3 also calls bounds_changed immediately after activation.
            // Keep the normal resize path unless only the active bit changed.
            let metrics = |w: &Window| (w.bounds(), w.viewport_size(), w.scale_factor(), w.rem_size());
            let mut last = (window.is_window_active(), metrics(window));
            cx.observe_window_bounds(window, move |studio, window, cx| {
                let now = (window.is_window_active(), metrics(window));
                let (active, geometry) = std::mem::replace(&mut last, now);
                let activation_only = active != now.0 && geometry == now.1;
                let keep =
                    activation_only && window.is_visible() && !window.has_active_prompt() && studio.idle_canvas();
                studio.refresh_layout(window, cx, keep);
            })
        };
        #[cfg(not(all(feature = "native-viewport", unix)))]
        let bounds = cx.observe_window_bounds(window, Self::remeasure);
        let subscriptions = vec![
            bounds,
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
            settings,
            save: None,
            settings_scroll: focus::DirectListReveal::default(),
            layout_generation: 1,
            geometry_generation: 1,
            focus: NativeFocus::new(window, cx),
            frame: 0,
            owner: OwnerEpoch(NonZeroU64::MIN),
            epoch: NonZeroU64::MIN,
            scroll: ScrollHandle::new(),
            chooser_viewport: ChooserViewport::default(),
            tools: Vec::new(),
            toolbar_admission: None,
            header_scroll: focus::DirectListReveal::default(),
            header_content: studio_shell::HeaderContent::default(),
            inspector_scroll: focus::DirectListReveal::default(),
            #[cfg(all(feature = "native-viewport", unix))]
            launch_scroll: focus::DirectListReveal::default(),
            message: None,
            services: Services::new(window),
            feedback,
            _subscriptions: subscriptions,
            #[cfg(all(feature = "native-viewport", unix))]
            gallery: None,
            #[cfg(feature = "native-viewport")]
            search: Default::default(),
            #[cfg(feature = "native-viewport")]
            menu: native::Menu::new(window),
            #[cfg(feature = "native-viewport")]
            mounts: Vec::new(),
            #[cfg(feature = "native-viewport")]
            canvas: None,
            #[cfg(feature = "native-viewport")]
            canvas_observers: None,
            #[cfg(feature = "native-viewport")]
            scheduled: false,
            #[cfg(all(feature = "native-viewport", unix))]
            lost: None,
            #[cfg(all(feature = "native-viewport", unix))]
            selecting: None,
            #[cfg(all(feature = "native-viewport", unix))]
            document_task: None,
            #[cfg(all(feature = "native-viewport", unix))]
            document_status: None,
            #[cfg(all(feature = "native-viewport", unix))]
            worker_seconds: None,
            #[cfg(all(feature = "native-viewport", unix))]
            inspector: Default::default(),
            #[cfg(all(feature = "native-viewport", unix))]
            close_when_ready: false,
        }
    }

    fn close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(all(feature = "native-viewport", unix))]
        if self.selecting.is_some() {
            return;
        }
        #[cfg(all(feature = "native-viewport", unix))]
        if self.lost.is_some() {
            // driver_failed revoked the service. A transport fault retains
            // that dead lease until explicit abandonment, never as a drain.
            if self.save.is_none() && !window.has_active_prompt() {
                self.confirm_abandonment(window, cx);
            }
            return;
        }
        if self.save.is_some() || self.services.busy() || window.has_active_prompt() {
            self.message = Some("Finish the active operation before closing");
            cx.notify();
            return;
        }
        #[cfg(feature = "native-viewport")]
        if self.canvas.is_some() {
            self.close(cx);
            return;
        }
        #[cfg(all(feature = "native-viewport", unix))]
        if self.document_status == Some(Status::Starting) {
            self.close_when_ready = true;
            cx.notify();
            return;
        }
        window.remove_window();
    }

    /// The config owner may persist this on an explicit user request. No I/O on launch or selection.
    pub fn workspace(&self) -> ShellLayout {
        self.nav.layout
    }

    fn access(view: &mut Self) -> &mut NativeFocus {
        &mut view.focus
    }

    fn unmount_lists(&mut self) {
        self.settings_scroll.unmount();
        self.header_scroll.unmount();
        self.inspector_scroll.unmount();
        #[cfg(all(feature = "native-viewport", unix))]
        {
            self.launch_scroll.unmount();
            self.inspector.unmount_property_lists();
            self.hide_browse();
        }
    }

    fn deactivate(&mut self) {
        self.unmount_lists();
        #[cfg(feature = "native-viewport")]
        self.search.interrupt();
        #[cfg(feature = "native-viewport")]
        if let Some(link) = &mut self.canvas {
            link.deactivate();
        }
    }

    fn remeasure(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.refresh_layout(window, cx, false);
    }

    fn refresh_layout(&mut self, window: &mut Window, cx: &mut Context<Self>, _keep_canvas: bool) {
        #[cfg(all(feature = "native-viewport", unix))]
        self.end_study(cx);
        self.geometry_generation = self.geometry_generation.saturating_add(1);
        #[cfg(feature = "native-viewport")]
        if !_keep_canvas && let Some(link) = &mut self.canvas {
            link.invalidate();
        }
        self.focus_changed(window, cx);
    }

    fn focus_changed(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(all(feature = "native-viewport", unix))]
        self.cancel_lost_layer_gesture(_window);
        #[cfg(feature = "native-viewport")]
        self.publish(_window);
        cx.notify();
    }

    fn availability(&self, panel: Panel) -> Availability {
        #[cfg(all(feature = "native-viewport", unix))]
        if matches!(panel, Panel::Colour | Panel::Brush | Panel::ScientificStudy) {
            // A full-screen drawer replaces the scene. It cannot stand in for
            // an authenticated dock on an acknowledged canvas.
            return Availability::Unavailable("Requires a dock beside the canvas");
        }
        #[cfg(all(feature = "native-viewport", unix))]
        if panel == Panel::Layers && self.layer_available() {
            return Availability::Available;
        }
        #[cfg(feature = "native-viewport")]
        if self.controller(panel).is_some() {
            return Availability::Available;
        }
        #[cfg(all(feature = "native-viewport", unix))]
        if panel == Panel::Files && self.gallery.is_some() && self.status() == Status::Disconnected {
            return Availability::Available;
        }
        if panel == Panel::Settings {
            Availability::Available
        } else {
            Availability::Unavailable("No native controller")
        }
    }

    fn local_key(&mut self, _id: FocusId, event: &KeyDownEvent, _window: &mut Window, _cx: &mut Context<Self>) -> bool {
        #[cfg(feature = "native-viewport")]
        if self.search.active.is_some() {
            return self.search_key(_id, event, _window, _cx);
        }
        #[cfg(feature = "native-viewport")]
        if self.focus.scope() == Scope::Workspace {
            #[cfg(unix)]
            if self.nav.feature == Some(Panel::Files) {
                return self.browse_key(_id, event, _window, _cx);
            }
            #[cfg(unix)]
            if self.opacity_key(_id, event, _window, _cx) {
                return true;
            }
            return self.panel_event(_id, native::PanelEvent::LocalKey(event), _window, _cx);
        }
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
        #[cfg(all(feature = "native-viewport", unix))]
        if self.selecting.is_some() {
            return;
        }
        #[cfg(feature = "native-viewport")]
        if self.search_event(event, window, cx) || self.command_event(event, window, cx) {
            return;
        }
        let modal = match self.focus.scope() {
            Scope::Modal(owner) => Some(owner),
            Scope::Workspace => None,
        };
        let intent = match event {
            HostIntent::Shortcut(_) => return, // A scope is not a command identity.
            HostIntent::FocusChanged(_target) => {
                if let Some(owner) = modal {
                    focus::reveal_workspace_focus(&self.focus, owner, &mut self.nav.chooser, &self.scroll);
                }
                #[cfg(all(feature = "native-viewport", unix))]
                if self.nav.feature == Some(Panel::Files) && modal.is_none() {
                    self.cancel_browse_reveal();
                    self.focus_changed(window, cx);
                    return;
                }
                #[cfg(feature = "native-viewport")]
                if let Some(id) = _target
                    && modal.is_none()
                    && id.owner != self.owner
                {
                    self.panel_event(id, native::PanelEvent::Focused, window, cx);
                }
                self.focus_changed(window, cx);
                return;
            }
            HostIntent::Dismiss(owner) if modal == Some(owner) => ControlIntent::Dismiss,
            HostIntent::Dismiss(_) => return,
            HostIntent::Activate(id) if id == back(modal.unwrap_or(self.owner)) => ControlIntent::Dismiss,
            HostIntent::Activate(id) => {
                if modal.is_none() {
                    #[cfg(feature = "native-viewport")]
                    if id.owner != self.owner {
                        #[cfg(unix)]
                        if self.nav.feature == Some(Panel::Files) {
                            self.browse_activate(id, window, cx);
                            return;
                        }
                        #[cfg(unix)]
                        if self.study_activation(id, window, cx) || self.layer_activation(id, window, cx) {
                            return;
                        }
                        self.panel_event(id, native::PanelEvent::Activate, window, cx);
                        return;
                    }
                    #[cfg(all(feature = "native-viewport", unix))]
                    if let Some(action) =
                        studio_shell::launch::Action::resolve(self.owner, id, self.nav.page(), self.status())
                    {
                        self.choose(action, window, cx);
                        return;
                    }
                    if self.nav.feature == Some(Panel::Settings) && id.owner == self.owner && id.control >= 50 {
                        self.settings_edit(id, window, cx);
                        return;
                    }
                    if let Some(tab) = Inspector::ALL.into_iter().find(|tab| inspector_id(self.owner, *tab) == id) {
                        if self.nav.inspect(tab) {
                            self.layout_generation = self.layout_generation.saturating_add(1);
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
        self.layout_generation = self.layout_generation.saturating_add(1);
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
        let tool = self.tools.iter().find(|row| tool_id(self.owner, row.action) == id);
        let selected = match tool {
            Some(row) => studio_shell::mode_toggle(self.toolbar_admission, row),
            None => selected,
        };
        let target = px(ChromeMetrics::STANDARD.target_min as f32);
        let mut base = div()
            .min_w(target)
            .min_h(target)
            .flex()
            .items_center()
            .flex_shrink_0()
            .rounded_md()
            .bg(rgb(if selected == Some(true) {
                self.settings.theme.tokens().surface(SurfaceRole::Selected).hex()
            } else {
                self.settings.theme.tokens().surface(SurfaceRole::Chrome).hex()
            }))
            .text_sm()
            .px_2()
            .py_1();
        let inspector = Inspector::ALL.into_iter().any(|tab| inspector_id(self.owner, tab) == id);
        let mode = tool.is_some_and(|row| {
            use menrva_gpui_experiment::studio_toolbar::ToolbarAction::*;
            matches!(row.action, Paint | Erase | Smudge)
        });
        if inspector || mode {
            // Reserve the same space in both states so changing selection
            // cannot move the focused sibling out of its measured bounds.
            let mut marker = div()
                .flex_shrink_0()
                .w(px(ChromeMetrics::STANDARD.selected_marker as f32))
                .h(px(ChromeMetrics::STANDARD.title_text as f32));
            if selected == Some(true) {
                marker = marker.bg(rgb(self.settings.theme.tokens().edge(EdgeRole::Selected).hex()));
            }
            base = base.gap_1().child(marker);
        }
        base = base.child(text.into());
        if binding.handle.is_some() {
            let hover = self.settings.theme.tokens().hover_surface(selected == Some(true)).hex();
            base = base.cursor_pointer().hover(move |style| style.bg(rgb(hover)));
        } else {
            base = base.text_color(rgb(self.settings.theme.tokens().text(TextRole::Disabled).hex()));
        }
        let choice = matches!(binding.control.scope, Scope::Modal(_)) && selected.is_some();
        let presentation = focus::Presentation {
            role: if choice { Role::ListBoxOption } else { Role::Button },
            selected: if choice { selected } else { None },
            disabled_description: disabled,
            colours: focus::FocusColours {
                normal_edge: self
                    .settings
                    .theme
                    .tokens()
                    .edge(if selected == Some(true) { EdgeRole::Selected } else { EdgeRole::Control })
                    .hex(),
                focused_edge: self.settings.theme.tokens().edge(EdgeRole::Focus).hex(),
            },
        };
        let mut control = focus::control(base, &binding, presentation, Self::access, Rc::new(Self::dispatch), cx);
        if mode && let Some(active) = selected {
            control = control.aria_toggled(if active { gpui::Toggled::True } else { gpui::Toggled::False });
        } else if inspector && selected == Some(true) {
            control = control.aria_description("Current inspector");
        }
        control.into_any_element()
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
                        #[cfg(all(feature = "native-viewport", unix))]
                        Availability::Unavailable(_)
                            if matches!(p, Panel::Colour | Panel::Brush | Panel::ScientificStudy) =>
                        {
                            Some(studio_shell::StudyDock::drawer_reason(self.nav.layout, plan, p))
                        }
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
            .bg(rgb(self.settings.theme.tokens().surface(SurfaceRole::Panel).hex()))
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

    fn panel_view(&self, panel: Panel, _cx: &Context<Self>) -> Option<AnyElement> {
        if matches!(self.status(), Status::Closing | Status::Fatal(_)) {
            return None;
        }
        if panel == Panel::Files {
            return None;
        }
        #[cfg(all(feature = "native-viewport", unix))]
        if matches!(panel, Panel::Colour | Panel::Brush | Panel::ScientificStudy) {
            return self.study_panel(panel);
        }
        #[cfg(all(feature = "native-viewport", unix))]
        if panel == Panel::Layers
            && let Some(rows) = self.layer_rows(_cx)
        {
            return Some(rows);
        }
        #[cfg(feature = "native-viewport")]
        if let Some(mount) = self.mounts.iter().find(|m| m.frame.panel == panel) {
            let bindings = mount
                .frame
                .rows()
                .iter()
                .filter(|row| row.visible)
                .map(|row| self.focus.binding(row.id))
                .collect::<Option<Vec<_>>>()?;
            return Some(mount.controller.render(native::PanelBindings { token: mount.token, bindings, cx: _cx }));
        }
        None
    }

    fn destination(&mut self, panel: Panel, pane: Option<AnyElement>, cx: &Context<Self>) -> AnyElement {
        let mut content = div()
            .size_full()
            .min_h_0()
            .min_w_0()
            .overflow_hidden()
            .bg(rgb(self.settings.theme.tokens().surface(SurfaceRole::Panel).hex()))
            .p_2()
            .flex()
            .flex_col()
            .gap_2();
        if self.nav.page() == Page::Work && self.nav.layout.layout == Layout::Studio {
            let roster = Inspector::ALL.map(|inspector| Some(inspector_id(self.owner, inspector)));
            let handle =
                self.inspector_scroll.mounted(&self.focus, &roster, [self.layout_generation, self.geometry_generation]);
            let mut tabs = div()
                .id("studio-inspector-tabs")
                .role(Role::Group)
                .aria_label("Studio inspector")
                .flex()
                .flex_shrink_0()
                .w_full()
                .min_w_0()
                .gap_1()
                .whitespace_nowrap()
                .overflow_x_scroll()
                .track_scroll(&handle);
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
        let view = if panel == Panel::Files { pane } else { self.panel_view(panel, cx) };
        if let Some(view) = view {
            content = content.child(view);
        } else {
            content = content.child(div().text_sm().child(panel.label())).child(notice(
                panel,
                PanelNotice::Unavailable("No native controller"),
                self.settings.theme.tokens().panel_tokens(),
            ));
        }
        content.into_any_element()
    }

    fn status(&self) -> Status {
        #[cfg(feature = "native-viewport")]
        if let Some(link) = &self.canvas {
            return link.gate.status();
        }
        #[cfg(all(feature = "native-viewport", unix))]
        if let Some(status) = self.document_status {
            return status;
        }
        Status::Disconnected
    }

    fn viewport(&mut self, _cx: &Context<Self>) -> AnyElement {
        let status = self.status();
        let area = div().size_full().min_h_0().min_w_0().overflow_hidden().bg(rgb(self
            .settings
            .theme
            .tokens()
            .surface(SurfaceRole::Recessed)
            .hex()));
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
                return area
                    .border_1()
                    .border_color(rgb(self.settings.theme.tokens().surface(SurfaceRole::Recessed).hex()))
                    .child(canvas)
                    .into_any_element();
            };
            let stamp = binding.stamp;
            let presentation = focus::Presentation {
                role: Role::Group,
                selected: None,
                disabled_description: None,
                colours: focus::FocusColours {
                    normal_edge: self.settings.theme.tokens().surface(SurfaceRole::Recessed).hex(),
                    focused_edge: self.settings.theme.tokens().edge(EdgeRole::Focus).hex(),
                },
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
        #[cfg(all(feature = "native-viewport", unix))]
        if status == Status::Disconnected {
            let title = "Start in Studio";
            let mut items = vec![(None, div().flex_shrink_0().text_xl().child(title).into_any_element())];
            let guidance = [
                "New and Import create a session in a private folder you choose.",
                "Compatible imports may omit private oil data and undo history.",
                "Gallery is read only. Painting and saving are unavailable.",
            ];
            for label in guidance {
                items.push((None, div().flex_shrink_0().text_sm().child(label).into_any_element()));
            }
            for action in studio_shell::launch::Action::ALL {
                let control = action.control(self.owner);
                items.push((Some(control.id), self.button(control.id, control.label, None, None, _cx)));
            }
            if let Some(message) = self.message {
                items.push((
                    None,
                    div().id("launch-feedback").role(Role::Status).flex_shrink_0().child(message).into_any_element(),
                ));
            }
            let (roster, elements): (Vec<_>, Vec<_>) = items.into_iter().unzip();
            let handle =
                self.launch_scroll.mounted(&self.focus, &roster, [self.layout_generation, self.geometry_generation]);
            return area
                .id("studio-launch")
                .role(Role::Group)
                .aria_label(title)
                .aria_description(guidance.join(" "))
                .overflow_scroll()
                .track_scroll(&handle)
                .flex()
                .flex_col()
                .items_center()
                .gap_2()
                .p_3()
                .children(elements)
                .into_any_element();
        }
        area.flex()
            .flex_col()
            .justify_center()
            .items_center()
            .gap_2()
            .child(div().text_xl().child(status.label()))
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(self.settings.theme.tokens().text(TextRole::Secondary).hex()))
                    .child(status.detail()),
            )
            .into_any_element()
    }

    fn dock_plan(&self, window: &Window) -> Option<DockPlan> {
        let size = window.viewport_size();
        self.settings.plan(
            self.nav.layout,
            ResizeStamp {
                document: self.owner.0.get(),
                layout: self.layout_generation,
                geometry: self.geometry_generation,
            },
            f32::from(size.width),
            f32::from(size.height) - HEADER - FOOTER,
        )
    }

    fn settings_edit(&mut self, id: FocusId, window: &mut Window, cx: &mut Context<Self>) {
        if !window.is_window_active() || self.services.busy() || self.focus.focused() != Some(id) {
            return;
        }
        let Some(plan) = self.dock_plan(window) else { return };
        let Some(row) =
            self.settings.rows(self.owner, &plan).into_iter().find(|r| r.control.id == id && r.control.enabled)
        else {
            return;
        };
        match row.edit {
            Edit::Save(field) => {
                if self.save.is_some() {
                    return;
                }
                let Some(publication) = self.settings.publish(field, self.nav.layout) else { return };
                let task = cx.background_executor().spawn(async move { publication.execute() });
                self.save = Some(cx.spawn_in(window, async move |weak, app| {
                    let (prefs, feedback) = task.await;
                    let _ = weak.update_in(app, |view, _, cx| {
                        view.settings.returned(prefs);
                        view.save = None;
                        view.feedback = feedback;
                        cx.notify();
                    });
                }));
            }
            edit => {
                if self.settings.apply(edit, &plan) {
                    #[cfg(all(feature = "native-viewport", unix))]
                    if matches!(edit, Edit::Theme(_)) {
                        self.gallery_theme(cx);
                    }
                    self.layout_generation = self.layout_generation.saturating_add(1);
                }
            }
        }
        cx.notify();
    }

    fn footer(&self, status: Status, width: f32, window: &Window) -> AnyElement {
        #[cfg(all(feature = "native-viewport", unix))]
        let seconds = self.worker_seconds;
        #[cfg(not(all(feature = "native-viewport", unix)))]
        let seconds = None;
        let compact = width < 660.0 * (f32::from(window.rem_size()) / 16.0).max(1.0);
        let feedback = self.feedback.text();
        let text = studio_shell::StatusText::new(status, seconds, feedback, self.message, compact);
        let tokens = self.settings.theme.tokens();
        let colours = menrva_gpui_experiment::studio_theme::native::workspace_colours(tokens);
        // Keep the existing body partition. A tall line starts at the top of
        // the scrollable region, and long details never wrap out of sight.
        let mut line = div().flex().flex_shrink_0().min_h(px(FOOTER - 1.0)).items_center().gap_2().px_2();
        if !text.leading.is_empty() {
            line = line.child(div().flex_shrink_0().child(text.leading));
        }
        if let Some(feedback) = controls::feedback_with_density(self.feedback, colours, compact) {
            line = line.child(div().flex_shrink_0().child(feedback));
        }
        if !text.trailing.is_empty() {
            line = line.child(div().flex_shrink_0().child(text.trailing));
        }
        // A new alert starts at its leading edge. Elapsed ticks alone never
        // reset the user's scroll position.
        let id = format!("studio-status-{status:?}-{}-{:?}-{:?}", seconds.is_some(), self.feedback, self.message);
        div()
            .id(id)
            .accessibility_id("studio-status")
            .role(if matches!(status, Status::Fatal(_)) { Role::Alert } else { Role::Status })
            .w_full()
            .min_w_0()
            .h(px(FOOTER))
            .flex_shrink_0()
            .flex()
            .items_start()
            .whitespace_nowrap()
            .overflow_scroll()
            .text_xs()
            .text_color(rgb(tokens.text(TextRole::Secondary).hex()))
            .border_t_1()
            .border_color(rgb(tokens.edge(EdgeRole::Decorative).hex()))
            .aria_label(status.label())
            .aria_description(text.description)
            .child(line)
            .into_any_element()
    }

    fn header(&mut self, width: f32, geometry: ControlGeometry, cx: &Context<Self>) -> AnyElement {
        // One horizontal list keeps every button reachable when the title
        // alone fills the window. Decorations and disabled tools still occupy
        // direct child slots in GPUI's prepaint bounds.
        let mut items = Vec::new();
        if width >= 660. {
            items.push((
                (None, "Menrva".to_owned()),
                div().flex_shrink_0().text_xl().child("Menrva").into_any_element(),
            ));
            items.push((
                (None, "GPUI".to_owned()),
                div()
                    .flex_shrink_0()
                    .text_xs()
                    .text_color(rgb(self.settings.theme.tokens().edge(EdgeRole::Focus).hex()))
                    .child("GPUI")
                    .into_any_element(),
            ));
        }
        let mut button = |id, text: String, selected, reason: Option<&str>| {
            let element = self.button(id, text.as_str(), selected, reason, cx);
            items.push(((Some(id), text), element));
        };
        let label = if geometry.compact {
            "Workspace".to_owned()
        } else {
            format!("Workspace · {}", self.nav.layout.layout.label())
        };
        for (id, text) in [
            (focus::workspace_trigger_id(self.owner, true), label),
            (focus::workspace_trigger_id(self.owner, false), "Features".to_owned()),
        ] {
            button(id, text, None, None);
        }
        #[cfg(feature = "native-viewport")]
        for search in [false, true] {
            let row = studio_shell::commands::trigger(self.owner, search);
            if self.focus.binding(row.id).is_some() {
                button(row.id, row.label, None, None);
            }
        }
        if self.nav.feature.is_some() {
            let id = back(self.owner);
            button(id, "Back".into(), None, None);
        } else {
            for tool in &self.tools {
                let id = tool_id(self.owner, tool.action);
                let reason = tool.availability.err().map(|e| e.label());
                let mut text = tool.action.label().to_owned();
                if reason.is_some() {
                    text.push_str(" · Unavailable");
                }
                button(id, text, None, reason);
            }
        }
        let (content, elements): (Vec<_>, Vec<_>) = items.into_iter().unzip();
        let (roster, revision) = self.header_content.observe(content);
        let handle = self.header_scroll.mounted(&self.focus, &roster, [revision, self.geometry_generation]);
        div()
            .id("studio-tools")
            .role(Role::Group)
            .aria_label("Workspace and canvas actions")
            .w_full()
            .min_w_0()
            .h(px(HEADER))
            .flex_shrink_0()
            .px_2()
            .flex()
            .gap_1()
            .items_center()
            .whitespace_nowrap()
            .overflow_x_scroll()
            .track_scroll(&handle)
            .border_b_1()
            .border_color(rgb(self.settings.theme.tokens().edge(EdgeRole::Decorative).hex()))
            .children(elements)
            .into_any_element()
    }

    fn settings_view(&mut self, rows: Vec<settings::Row>, cx: &Context<Self>) -> AnyElement {
        // Direct GPUI children include disabled rows. Resolve focus against
        // this render's exact list, never an index queued by the key event.
        let roster: Vec<_> = rows.iter().map(|r| Some(r.control.id)).collect();
        let handle =
            self.settings_scroll.mounted(&self.focus, &roster, [self.layout_generation, self.geometry_generation]);
        let label = if self.save.is_some() {
            "Saving preferences…"
        } else if self.settings.can_save() {
            "Choose which settings to save"
        } else {
            "Changes apply to this window"
        };
        let mut list = div()
            .id("studio-preferences")
            .role(Role::Group)
            .aria_label("Workspace settings")
            .flex()
            .flex_col()
            .min_h_0()
            .flex_1()
            .items_start()
            .gap_2()
            .p_3()
            .overflow_y_scroll()
            .track_scroll(&handle);
        for row in rows {
            list = list.child(self.button(
                row.control.id,
                row.control.label,
                row.selected,
                (!row.control.enabled).then_some("Dock limit reached"),
                cx,
            ));
        }
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .bg(rgb(self.settings.theme.tokens().surface(SurfaceRole::Panel).hex()))
            .child(div().px_3().pt_2().text_sm().child(label))
            .child(list)
            .into_any_element()
    }

    fn work(&mut self, dock: &DockPlan, cx: &Context<Self>) -> AnyElement {
        let bound = dock.bind(|request| {
            Some(match request.slot {
                Slot::Canvas => SlotContent::Available(self.viewport(cx)),
                Slot::ToolsRail => match self.panel_view(Panel::Tools, cx) {
                    Some(view) => SlotContent::Available(view),
                    None => SlotContent::Unavailable("Not yet\nready"),
                },
                Slot::Dock(target) => SlotContent::Available(self.destination(target.panel, None, cx)),
            })
        });
        match bound {
            Ok(bound) => compose(bound, self.settings.theme.tokens(), |_| None).into_any_element(),
            Err(_) => div().id("dock-error").role(Role::Alert).child("Workspace unavailable").into_any_element(),
        }
    }
    fn install_frame(
        &mut self,
        status: Status,
        dock: &DockPlan,
        _window: &Window,
        cx: &mut Context<Self>,
    ) -> (bool, Vec<settings::Row>, Option<AnyElement>) {
        let plan = dock.layout_plan();
        let retained = self.focus.binding(studio_shell::canvas(self.owner)).and_then(|b| b.handle).is_some();
        let canvas_target = self.nav.canvas_target(status, self.focus.scope(), plan, retained);
        #[cfg(feature = "native-viewport")]
        self.refresh_tools(_window);
        let mut entries =
            self.nav.controls(self.owner, self.focus.scope(), plan, canvas_target, &self.tools, |panel| {
                self.availability(panel)
            });
        let settings_rows =
            if self.nav.feature == Some(Panel::Settings) { self.settings.rows(self.owner, dock) } else { Vec::new() };
        entries.extend(settings_rows.iter().map(|r| r.control.clone()));
        #[cfg(all(feature = "native-viewport", unix))]
        if status == Status::Disconnected && self.nav.feature.is_none() {
            entries.extend(studio_shell::launch::Action::ALL.map(|action| action.control(self.owner)));
        }
        #[cfg(feature = "native-viewport")]
        self.register_panels(dock, &mut entries);
        self.frame = self.frame.saturating_add(1);
        #[cfg(all(feature = "native-viewport", unix))]
        if let Some(controls) = self.failure_controls(_window) {
            // Keep covered launcher identities only for focus restoration.
            // A stopped document has no panel, editor or canvas routes.
            entries.extend(controls);
            return (self.focus.replace_frame(self.frame, entries, cx).is_ok(), settings_rows, None);
        }
        #[cfg(feature = "native-viewport")]
        self.project_menu(_window, &mut entries);
        #[cfg(feature = "native-viewport")]
        self.project_search(_window, &mut entries);
        #[cfg(all(feature = "native-viewport", unix))]
        let (installed, pane) = {
            let base = entries.len();
            let browse = self.register_browse(_window, cx, &mut entries);
            let fallback = browse.then(|| entries.iter().take(base).cloned().collect());
            if !self.install_panels(dock, entries, _window, cx) {
                self.hide_browse();
                (false, None)
            } else if let Some(shell) = fallback {
                if let Some(pane) = self.render_browse_pane(cx) {
                    (true, Some(pane))
                } else {
                    // Reject the entire partial binding set. Keep Back reachable.
                    self.focus.cancel();
                    self.hide_browse();
                    self.frame = self.frame.saturating_add(1);
                    (self.install_panels(dock, shell, _window, cx), None)
                }
            } else {
                (true, None)
            }
        };
        #[cfg(not(all(feature = "native-viewport", unix)))]
        let (installed, pane) = (self.focus.replace_frame(self.frame, entries, cx).is_ok(), None);
        (installed, settings_rows, pane)
    }
}

impl Render for Studio {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(all(feature = "native-viewport", unix))]
        if self.selecting.is_some() {
            self.unmount_lists();
            let message = "Waiting for selection · choose or cancel in the dialog";
            return div()
                .id("studio-picker")
                .size_full()
                .role(Role::Status)
                .aria_label(message)
                .bg(rgb(self.settings.theme.tokens().surface(SurfaceRole::Panel).hex()))
                .text_color(rgb(self.settings.theme.tokens().text(TextRole::Primary).hex()))
                .child(message)
                .into_any_element();
        }
        let size = window.viewport_size();
        let width = f32::from(size.width);
        let height = f32::from(size.height);
        let Some(dock) = self.dock_plan(window) else {
            self.deactivate();
            return div().id("layout-error").role(Role::Alert).child("Workspace bounds unavailable").into_any_element();
        };
        let plan = dock.layout_plan();
        let geometry = ControlGeometry::for_body(dock.context().width, dock.context().height);
        let before = self.focus.focused();
        let status = self.status();
        let (installed, settings_rows, pane) = self.install_frame(status, &dock, window, cx);
        #[cfg(all(feature = "native-viewport", unix))]
        let (status, installed, settings_rows, pane) = {
            // Layer or Study validation can synchronously revoke the device
            // while installing the frame. Invalidate its focus stamp before
            // exposing any controls. A stopped link admits no further reads.
            let current = self.status();
            if current != status {
                self.focus.cancel();
                self.canvas_observers = None;
                let (ok, rows, next_pane) = self.install_frame(current, &dock, window, cx);
                cx.notify();
                (current, ok, rows, next_pane)
            } else {
                (status, installed, settings_rows, pane)
            }
        };
        if !installed {
            self.deactivate();
            return div()
                .id("focus-error")
                .role(Role::Alert)
                .size_full()
                .flex()
                .flex_col()
                .child(div().flex_1().child("Studio focus unavailable"))
                .child(self.footer(status, width, window))
                .into_any_element();
        }
        if self.focus.scope() != Scope::Workspace {
            self.unmount_lists();
        } else {
            #[cfg(all(feature = "native-viewport", unix))]
            if self.nav.page() != Page::Work || status != Status::Disconnected {
                self.launch_scroll.unmount();
            }
            if self.nav.feature != Some(Panel::Settings) {
                self.settings_scroll.unmount();
            }
            if self.nav.page() != Page::Work || self.nav.layout.layout != Layout::Studio || plan.right.is_none() {
                self.inspector_scroll.unmount();
            }
        }
        self.focus.sync_after_render(Self::access, window, cx);
        #[cfg(all(feature = "native-viewport", unix))]
        if self.focus.scope() == Scope::Workspace {
            self.prepare_properties(&dock, window, cx);
        }
        #[cfg(all(feature = "native-viewport", unix))]
        if let Some(dialog) = self.failure_surface(window, cx) {
            // This modal owns the only key capture and accessibility subtree.
            return dialog;
        }
        #[cfg(feature = "native-viewport")]
        self.track_canvas(window, cx);
        let root = match self.focus.scope() {
            #[cfg(feature = "native-viewport")]
            Scope::Modal(_) if self.search.active.is_some() => self.search_surface(window, cx),
            #[cfg(feature = "native-viewport")]
            Scope::Modal(_) if self.menu.active.is_some() => self.menu_surface(cx),
            Scope::Modal(owner) => {
                let (_, full) = self.nav.plan(width, height);
                if self.chooser_viewport.needs_reveal(owner, full, before != self.focus.focused()) {
                    focus::reveal_workspace_focus(&self.focus, owner, &mut self.nav.chooser, &self.scroll);
                }
                focus::modal_surface(owner, "Workspace chooser".into(), &self.focus)
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(self.chooser(owner, plan, full, cx))
            }
            Scope::Workspace => {
                let title = self.header(width, geometry, cx);
                let footer = self.footer(status, width, window);
                let body = if self.nav.feature == Some(Panel::Settings) {
                    self.settings_view(settings_rows, cx)
                } else if let Some(panel) = self.nav.feature {
                    div().flex_1().min_h_0().child(self.destination(panel, pane, cx)).into_any_element()
                } else {
                    self.work(&dock, cx)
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
            root.overflow_hidden()
                .bg(rgb(self.settings.theme.tokens().surface(SurfaceRole::Chrome).hex()))
                .text_color(rgb(self.settings.theme.tokens().text(TextRole::Primary).hex())),
            self.focus.stamp(),
            Self::access,
            #[cfg(feature = "native-viewport")]
            |studio, _| studio.key_policy(),
            #[cfg(not(feature = "native-viewport"))]
            |_, _| KeyPolicy::default(),
            Self::local_key,
            Rc::new(Self::dispatch),
            cx,
        )
        .into_any_element()
    }
}

#[cfg(all(feature = "native-viewport", unix))]
mod browse {
    use super::*;
    use gpui::{Entity, FocusHandle};
    use menrva_gpui_experiment::{
        focus_accessibility::{Control, EventStamp, Origin},
        gallery_view::{
            browse::{BrowseKey, BrowseRoster},
            native::{BrowseCurrent, BrowseHost, BrowseScroll, GalleryPane, render_browse},
        },
    };
    use std::cell::RefCell;
    use studio_shell::browse::Projection;

    // Back may retain the original bounded inventory, never its old routes.
    pub(super) struct Gallery {
        pane: Entity<GalleryPane>,
        _watch: Subscription,
        surface: Option<Surface>,
    }

    #[derive(Clone, Copy, PartialEq)]
    struct Geometry {
        window: gpui::AnyWindowHandle,
        size: gpui::Size<gpui::Pixels>,
        scale: f32,
        rem: gpui::Pixels,
        layout: u64,
        bounds: u64,
    }

    struct Publication {
        reveal_live: std::cell::Cell<bool>,
        stamp: EventStamp,
        focused: Option<FocusId>,
    }

    #[derive(Default)]
    struct Lists {
        tools: focus::DirectListReveal,
        rows: focus::DirectListReveal,
        pager: focus::DirectListReveal,
        flow: ScrollHandle,
        last_focus: Option<FocusId>,
        last_selection: Option<FocusId>,
        last_revision: Option<u64>,
    }

    struct Surface {
        projection: Projection,
        geometry: Geometry,
        revision: u64,
        lists: Lists,
        live: Option<Rc<Publication>>,
        restore: Option<FocusId>,
    }

    impl Surface {
        fn matches(&self, next: &BrowseRoster) -> bool {
            self.projection.roster.same_live_page(next) && &self.projection.roster == next
        }

        fn render(&mut self, studio: &Studio, pane: &Entity<GalleryPane>, cx: &Context<Studio>) -> Option<AnyElement> {
            let projection = &self.projection;
            let publication = Rc::new(Publication {
                reveal_live: std::cell::Cell::new(true),
                stamp: studio.focus.stamp(),
                focused: studio.focus.focused(),
            });
            let frame = publication.clone();
            let weak = cx.weak_entity();
            let original = pane.downgrade();
            let current: Rc<BrowseCurrent> = Rc::new(move |window, app| {
                weak.read_with(app, |studio, app| {
                    studio.visible_browse(window, app).is_some_and(|(gallery, surface)| {
                        frame.reveal_live.get()
                            && gallery.pane == original
                            && studio.focus.focused() == frame.focused
                            && surface.live.as_ref().is_some_and(|p| Rc::ptr_eq(p, &frame))
                    })
                })
                .unwrap_or(false)
            });

            let t = studio.settings.theme.tokens();
            let seen_handles = RefCell::new(Vec::<FocusHandle>::new());
            let dispatch: focus::Dispatch<Studio> = Rc::new(Studio::dispatch);
            let decorate = |base: gpui::Div, key: &BrowseKey| {
                let item = projection.find(key)?;
                let binding = studio.focus.binding(item.control.id)?;
                let handle = binding.handle.as_ref()?;
                let mut handles = seen_handles.borrow_mut();
                if binding.stamp != publication.stamp || binding.control != item.control || handles.contains(handle) {
                    return None;
                }
                handles.push(handle.clone());
                let edge = if item.selected == Some(true) { EdgeRole::Selected } else { EdgeRole::Control };
                let presentation = focus::Presentation {
                    role: if item.selected.is_some() { Role::ListBoxOption } else { Role::Button },
                    selected: item.selected,
                    disabled_description: None,
                    colours: focus::FocusColours {
                        normal_edge: t.edge(edge).hex(),
                        focused_edge: t.edge(EdgeRole::Focus).hex(),
                    },
                };
                let element = focus::control(base, &binding, presentation, Studio::access, dispatch.clone(), cx);
                Some(element.when_some(item.description.clone(), |e, text| e.aria_description(text)))
            };

            let lists = &mut self.lists;
            let focus = projection.focused(publication.focused);
            let selected = projection.selected();
            let focused = focus.map(|i| i.control.id);
            let selection = selected.map(|i| i.control.id);
            let resized = lists.last_revision != Some(self.revision);
            let target = if let Some(item) = focus {
                (resized || lists.last_focus != focused).then_some(item)
            } else {
                selected.filter(|_| resized || lists.last_selection != selection)
            };
            let expected = &projection.roster;
            let (tools, rows, pager);
            let scroll = if expected.single_flow() {
                BrowseScroll::Flow { pane: &lists.flow, reveal: target.map(|i| &i.key) }
            } else {
                let [top, options, bottom] = projection.lists();
                let revision = [self.revision, self.geometry.bounds];
                tools = lists.tools.mounted(&studio.focus, &top, revision);
                rows = lists.rows.mounted(&studio.focus, &options, revision);
                pager = lists.pager.mounted(&studio.focus, &bottom, revision);
                if focus.is_none()
                    && let Some(item) = target
                    && let Some(index) = options.iter().position(|id| *id == Some(item.control.id))
                {
                    rows.scroll_to_item(index);
                }
                BrowseScroll::Split { tools: &tools, rows: &rows, pager: &pager }
            };
            let element = render_browse(pane, BrowseHost { expected, decorate: &decorate, scroll, current }, cx)?;
            if seen_handles.borrow().len() != projection.items.len() {
                return None;
            }
            lists.last_focus = focused;
            lists.last_selection = selection;
            lists.last_revision = Some(self.revision);
            self.live = Some(publication);
            Some(element)
        }
    }

    impl Studio {
        pub(super) fn set_gallery(&mut self, pane: Option<Entity<GalleryPane>>, cx: &mut Context<Self>) {
            self.focus.cancel();
            self.gallery = pane.map(|pane| {
                // Preview-only notifications still repaint the borrowed element.
                let watch = cx.observe(&pane, |s, source, cx| {
                    let Some(g) = s.gallery.as_mut().filter(|g| g.pane == source) else { return };
                    if let Some(surface) = g.surface.as_mut()
                        && !source.read(cx).browse_roster().is_some_and(|r| surface.matches(&r))
                    {
                        surface.live = None;
                        s.focus.cancel();
                    }
                    cx.notify();
                });
                Gallery { pane, _watch: watch, surface: None }
            });
            self.gallery_theme(cx);
            cx.notify();
        }

        pub(super) fn gallery_theme(&self, cx: &mut Context<Self>) {
            if let Some(g) = &self.gallery {
                g.pane.update(cx, |pane, c| pane.set_theme(self.settings.theme, c));
            }
        }

        pub(super) fn cancel_browse_reveal(&self) {
            if let Some(frame) = self.gallery.as_ref().and_then(|g| g.surface.as_ref()).and_then(|s| s.live.as_ref()) {
                frame.reveal_live.set(false);
            }
        }

        pub(super) fn hide_browse(&mut self) {
            if let Some(g) = &mut self.gallery
                && g.surface.take().is_some()
            {
                self.focus.cancel();
            }
        }

        fn browse_geometry(&self, w: &Window) -> Option<Geometry> {
            (self.nav.page() == Page::Drawer(Panel::Files)
                && self.focus.scope() == Scope::Workspace
                && self.status() == Status::Disconnected
                && self.canvas.is_none()
                && self.selecting.is_none()
                && self.lost.is_none()
                && !self.services.busy()
                && w.is_visible()
                && w.is_window_active()
                && !w.has_active_prompt())
            .then(|| Geometry {
                window: w.window_handle(),
                size: w.viewport_size(),
                scale: w.scale_factor(),
                rem: w.rem_size(),
                layout: self.layout_generation,
                bounds: self.geometry_generation,
            })
        }

        fn visible_browse(&self, w: &Window, app: &App) -> Option<(&Gallery, &Surface)> {
            let g = self.gallery.as_ref()?;
            let s = g.surface.as_ref()?;
            (s.live.as_ref()?.stamp == self.focus.stamp()
                && s.geometry == self.browse_geometry(w)?
                && s.matches(&g.pane.read(app).browse_roster()?))
            .then_some((g, s))
        }

        pub(super) fn register_browse(&mut self, w: &Window, cx: &Context<Self>, entries: &mut Vec<Control>) -> bool {
            let Some(geometry) = self.browse_geometry(w) else {
                self.hide_browse();
                return false;
            };
            let Some(g) = self.gallery.as_mut() else { return false };

            let previous = g.surface.take();
            let Some(roster) = g.pane.read(cx).browse_roster() else {
                self.focus.cancel();
                return false;
            };
            let prior = previous.as_ref().filter(|p| p.projection.roster.same_live_page(&roster));
            let same_mode = prior.filter(|p| p.projection.roster.single_flow() == roster.single_flow());
            let owner = if let Some(p) = same_mode {
                p.projection.owner
            } else {
                let Some(epoch) = self.epoch.checked_add(1) else {
                    self.focus.cancel();
                    return false;
                };
                self.epoch = epoch;
                OwnerEpoch(epoch)
            };
            let unchanged = same_mode.is_some_and(|p| p.geometry == geometry && p.matches(&roster));
            if !unchanged {
                self.focus.cancel();
            }
            let Some(projection) = Projection::new(roster, owner, same_mode.map(|p| &p.projection)) else {
                self.focus.cancel();
                return false;
            };
            let restore = prior
                .filter(|p| p.projection.owner != owner)
                .and_then(|p| p.projection.focused(self.focus.focused()))
                .and_then(|i| projection.find(&i.key))
                .map(|item| item.control.id);
            let revision = same_mode.map_or(1, |p| p.revision.wrapping_add(u64::from(!unchanged)));
            let lists = previous.filter(|p| p.projection.owner == owner).map(|p| p.lists).unwrap_or_default();
            entries.extend(projection.items.iter().map(|i| i.control.clone()));
            g.surface = Some(Surface { projection, geometry, revision, lists, live: None, restore });
            true
        }

        pub(super) fn render_browse_pane(&mut self, cx: &Context<Self>) -> Option<AnyElement> {
            let mut surface = self.gallery.as_mut()?.surface.take()?;
            if let Some(id) = surface.restore.take() {
                self.focus.request_focus(self.focus.stamp(), id, Origin::Programmatic);
            }
            let pane = &self.gallery.as_ref()?.pane;
            let element = surface.render(self, pane, cx)?;
            let g = self.gallery.as_mut()?;
            g.surface = Some(surface);
            Some(element)
        }

        fn browse_target(&self, id: FocusId, w: &Window, app: &App) -> Option<(&Gallery, &Surface)> {
            let pair = self.visible_browse(w, app)?;
            let binding = self.focus.binding(id)?;
            let handle = binding.handle?;
            (self.focus.focused() == Some(id)
                && handle.is_rendered(w)
                && handle.is_focused(w)
                && pair.1.projection.focused(Some(id))?.control == binding.control)
                .then_some(pair)
        }

        pub(super) fn browse_key(&mut self, id: FocusId, event: &KeyDownEvent, w: &Window, cx: &Context<Self>) -> bool {
            let key = &event.keystroke;
            let m = key.modifiers;
            if event.prefer_character_input
                || event.is_held
                || self.key_policy().composing
                || m.shift
                || m.alt
                || m.control
                || m.platform
                || m.function
                || !matches!(key.key.as_str(), "up" | "down")
            {
                return false;
            }
            let Some((_, surface)) = self.browse_target(id, w, cx) else { return false };
            let Some(next) = surface.projection.adjacent(id, key.key == "up") else { return false };
            if next != id && self.focus.binding(next).and_then(|b| b.handle).is_some_and(|h| h.is_rendered(w)) {
                self.focus.request_focus(self.focus.stamp(), next, Origin::Keyboard);
            }
            true
        }

        pub(super) fn browse_activate(&mut self, id: FocusId, w: &Window, cx: &mut Context<Self>) {
            let Some((g, surface)) = self.browse_target(id, w, cx) else { return };
            let Some(item) = surface.projection.focused(Some(id)) else { return };
            // Root already redeemed the event. Child resolves the original
            // roster and private row token once. No retry or Open fallback.
            g.pane.update(cx, |pane, c| pane.activate_browse(&surface.projection.roster, &item.key, c));
        }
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

    use menrva_gpui_experiment::focus_accessibility::Control as PanelControl;

    pub enum PanelEvent<'a> {
        Focused,
        Activate,
        LocalKey(&'a KeyDownEvent),
    }

    /// Return one stable controller per document and panel. A remount gets
    /// a fresh epoch. Register only controls actually rendered by this owner.
    pub trait MountedPanel {
        fn panel(&self) -> Panel;
        fn controls(&self, owner: OwnerEpoch) -> Vec<PanelControl>;
        fn render(&self, parts: PanelBindings<'_>) -> AnyElement;
        fn dispatch(
            &self,
            token: SessionToken,
            id: FocusId,
            event: PanelEvent<'_>,
            window: &mut Window,
            app: &mut App,
        ) -> bool;
    }

    pub struct PanelBindings<'a> {
        pub token: SessionToken,
        pub bindings: Vec<focus::Binding<gpui::FocusHandle>>,
        pub(super) cx: &'a Context<'a, Studio>,
    }

    impl PanelBindings<'_> {
        /// Use this for actionable controls, and the supplied registry
        /// handle for text/composite children. No private Tab or Enter map.
        pub fn button(
            &self,
            id: FocusId,
            base: gpui::Div,
            style: focus::Presentation<'_>,
        ) -> Option<gpui::Stateful<gpui::Div>> {
            let binding = self.bindings.iter().find(|b| b.control.id == id && b.control.role.activates())?;
            Some(focus::control(base, binding, style, Studio::access, Rc::new(Studio::dispatch), self.cx))
        }
    }

    pub(super) struct Mount {
        pub(super) frame: studio_shell::PanelFrame,
        pub(super) token: SessionToken,
        pub(super) controller: Rc<dyn MountedPanel>,
    }

    impl Studio {
        pub(super) fn controller(&self, panel: Panel) -> Option<Rc<dyn MountedPanel>> {
            if matches!(panel, Panel::Settings | Panel::Files) {
                return None;
            }
            #[cfg(unix)]
            if matches!(panel, Panel::Layers | Panel::Colour | Panel::Brush | Panel::ScientificStudy)
                && self.canvas.as_ref()?.host.layer_port().is_some()
            {
                return None;
            }
            let link = self.canvas.as_ref().filter(|l| l.gate.status() == Status::Connected)?;
            link.host.panel(panel).filter(|p| p.panel() == panel)
        }

        pub(super) fn register_panels(&mut self, dock: &DockPlan, entries: &mut Vec<PanelControl>) {
            let previous = std::mem::take(&mut self.mounts);
            let Some(token) = self.canvas.as_ref().map(|l| l.token) else { return };
            let visible = if let Some(panel) = self.nav.feature {
                vec![panel]
            } else {
                dock.slots().iter().filter_map(|r| r.slot.panel()).collect()
            };
            for panel in visible {
                let Some(controller) = self.controller(panel) else { continue };
                let owner = if let Some(existing) = previous
                    .iter()
                    .find(|m| m.token == token && m.frame.panel == panel && Rc::ptr_eq(&m.controller, &controller))
                {
                    existing.frame.owner
                } else {
                    let Some(next) = self.epoch.checked_add(1) else { continue };
                    self.epoch = next;
                    OwnerEpoch(next)
                };
                let Some(frame) = studio_shell::PanelFrame::checked(panel, owner, controller.controls(owner)) else {
                    continue;
                };
                entries.extend_from_slice(frame.rows());
                self.mounts.push(Mount { frame, controller, token });
            }
        }

        pub(super) fn panel_event(
            &self,
            id: FocusId,
            event: PanelEvent<'_>,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) -> bool {
            if !window.is_window_active()
                || self.services.busy()
                || window.has_active_prompt()
                || self.focus.scope() != Scope::Workspace
                || self.focus.focused() != Some(id)
            {
                return false;
            }
            let Some(m) = self.mounts.iter().find(|m| m.frame.target(id).is_some()) else { return false };
            if self.canvas.as_ref().map(|l| l.token) != Some(m.token)
                || !self.controller(m.frame.panel).is_some_and(|p| Rc::ptr_eq(&p, &m.controller))
                || m.controller.controls(m.frame.owner) != m.frame.rows()
            {
                return false;
            }
            let consumed = m.controller.dispatch(m.token, id, event, window, cx);
            if consumed {
                cx.notify();
            }
            consumed
        }
    }

    use menrva_gpui_experiment::{focus_accessibility::Origin, studio_menu as menu};
    use studio_shell::commands::{Routes, trigger};

    use menrva_gpui_experiment::{
        command_palette_view as pv,
        search_editor::{
            EditorPermit, QueryEdit,
            native::{Appearance, SearchEditor},
        },
    };

    struct Editor {
        entity: gpui::Entity<SearchEditor>,
        permit: EditorPermit,
        revision: u64,
        composing: bool,
        _subscriptions: [Subscription; 2],
    }
    impl Drop for Editor {
        fn drop(&mut self) {
            self.permit.revoke();
        }
    }

    pub(super) struct Search {
        model: palette::Palette<SessionToken>,
        pub(super) active: Option<(SessionToken, OwnerEpoch, palette::OpenTicket)>,
        view: Option<pv::Presentation<SessionToken>>,
        editor: Option<Editor>,
        scroll: ScrollHandle,
        reveal: pv::Reveal<SessionToken>,
        cancelled: bool,
    }

    impl Default for Search {
        fn default() -> Self {
            Self {
                model: Default::default(),
                active: None,
                view: None,
                editor: None,
                scroll: ScrollHandle::new(),
                reveal: Default::default(),
                cancelled: false,
            }
        }
    }

    impl Search {
        pub(super) fn interrupt(&mut self) {
            self.editor = None;
            self.view = None;
            if let Some((owner, _, ticket)) = self.active {
                let _ = self.model.cancel(owner, ticket);
                self.cancelled = true;
            }
        }
        pub(super) fn reset(&mut self) {
            self.interrupt();
            if let Some((owner, _, ticket)) = self.active.take() {
                let _ = self.model.release(owner, ticket);
            }
            self.cancelled = false;
        }
    }

    impl Studio {
        fn search_geometry(window: &Window) -> pv::Geometry {
            let size = window.viewport_size();
            pv::Geometry::for_body(f32::from(size.width) as u32, f32::from(size.height) as u32)
        }

        // Called only after commands_ready checked the current active worker
        // snapshot, zero contacts and idle queue. This host has no plugin
        // keyboard capture, embedded editor or parallel mutation path.
        fn palette_ready(&self, window: &Window) -> Option<(SessionToken, palette::Context, palette::Readiness)> {
            let (token, context) = self.commands_ready(window)?;
            if self.menu.active.is_some() || Self::search_geometry(window).mode() != pv::Mode::Full {
                return None;
            }
            Some((
                token,
                context,
                palette::Readiness {
                    canvas_shown: true,
                    input_quiescent: true,
                    commands_drained: true,
                    no_other_modal_or_mode: true,
                    no_held_or_dragging_input: true,
                    no_plugin_key_capture: true,
                },
            ))
        }

        fn begin_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
            let Some((token, context, ready)) = self.palette_ready(window) else { return };
            let Some(epoch) = self.epoch.checked_add(1) else { return };
            let Some(frame) = NonZeroU64::new(self.frame) else { return };
            // Deliberately transfer the launcher to the *rendered* canvas.
            // Never claim canvas focus while an editor or another tool owns it.
            let id = studio_shell::canvas(self.owner);
            if !matches!(self.focus.request_focus(self.focus.stamp(), id, Origin::Programmatic), focus::Route::Focus(_))
            {
                return;
            }
            self.focus.sync_focus(window, cx);
            if !self.focus.binding(id).and_then(|b| b.handle).is_some_and(|h| h.is_focused(window)) {
                return;
            }
            let Ok(ticket) = self.search.model.open(token, ready, palette::Focus::Canvas) else { return };
            self.epoch = epoch;
            let modal = OwnerEpoch(epoch);
            self.search.active = Some((token, modal, ticket));
            self.search.scroll = ScrollHandle::new();
            let routes = Routes { owner: token, context, nav: &mut self.nav };
            let Ok(view) = pv::Presentation::capture(
                &self.search.model,
                &routes,
                pv::stamp(token, ticket, modal, frame),
                Self::search_geometry(window),
                pv::SearchEditor::Ready,
            ) else {
                self.search.reset();
                return;
            };
            self.focus.open_modal(self.focus.stamp(), modal, Some(view.search_id()));
            if self.focus.scope() != Scope::Modal(modal) {
                self.search.reset();
                return;
            }
            self.focus.sync_focus(window, cx);
            self.focus_changed(window, cx);
        }

        pub(super) fn project_search(&mut self, window: &Window, entries: &mut Vec<PanelControl>) {
            let ready = self.palette_ready(window);
            if ready.is_some() {
                entries.push(trigger(self.owner, true));
            }
            let Some((token, modal, ticket)) = self.search.active else { return };
            self.search.view = None;
            if let Some((current, context, _)) = ready
                && current == token
                && !self.search.cancelled
                && self.focus.scope() == Scope::Modal(modal)
                && let Some(frame) = NonZeroU64::new(self.frame)
                && let Ok(view) = pv::Presentation::capture(
                    &self.search.model,
                    &Routes { owner: token, context, nav: &mut self.nav },
                    pv::stamp(token, ticket, modal, frame),
                    Self::search_geometry(window),
                    pv::SearchEditor::Ready,
                )
            {
                entries.extend(view.controls());
                self.search.view = Some(view);
            } else if window.is_window_active() {
                self.focus.close_modal(self.focus.stamp(), modal);
                self.search.reset();
            } else {
                self.search.interrupt();
            }
        }

        fn editor(
            &mut self,
            id: FocusId,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) -> Option<pv::native::EditorPart> {
            let focus = self.focus.binding(id)?.handle?;
            if self
                .search
                .editor
                .as_ref()
                .is_some_and(|e| e.permit.id() != id || e.entity.read(cx).focus_handle() != &focus)
            {
                self.search.editor = None;
            }
            if self.search.editor.is_none() {
                let t = self.settings.theme.tokens();
                let style = Appearance {
                    label: "Find a command".into(),
                    placeholder: "Search commands".into(),
                    background: t.surface(SurfaceRole::Recessed).hex(),
                    text: t.text(TextRole::Primary).hex(),
                    muted: t.text(TextRole::Secondary).hex(),
                    selection: t.surface(SurfaceRole::Selected).hex(),
                    edge: t.edge(EdgeRole::Control).hex(),
                    focused_edge: t.edge(EdgeRole::Focus).hex(),
                };
                let permit = EditorPermit::new(id);
                let entity = cx.new(|c| {
                    SearchEditor::new(permit.clone(), focus.clone(), self.search.model.query(), style, window, c)
                });
                let subscription = cx.subscribe_in(&entity, window, Self::query_edit);
                let observe = cx.observe_in(&entity, window, |s, entity, _, cx| {
                    if let Some(e) = &mut s.search.editor
                        && e.entity == entity
                    {
                        e.composing = entity.read(cx).composing();
                    }
                });
                self.search.editor = Some(Editor {
                    entity,
                    permit,
                    revision: 0,
                    composing: false,
                    _subscriptions: [subscription, observe],
                });
            }
            Some(pv::native::EditorPart {
                element: self.search.editor.as_ref()?.entity.clone().into_any_element(),
                focus,
            })
        }

        fn query_edit(
            &mut self,
            source: &gpui::Entity<SearchEditor>,
            edit: &QueryEdit,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) {
            let Some((token, modal, ticket)) = self.search.active else { return };
            if self.focus.scope() != Scope::Modal(modal)
                || self.palette_ready(window).is_none_or(|(current, _, _)| current != token)
            {
                return;
            }
            let Some(editor) = &mut self.search.editor else { return };
            let live = source.read(cx);
            if &editor.entity != source
                || !editor.permit.is_live()
                || editor.permit.id() != edit.owner
                || edit.revision <= editor.revision
                || edit.revision != live.revision()
                || live.committed_query() != edit.query
                || !live.focus_handle().is_focused(window)
            {
                return;
            }
            let Some(view) = &self.search.view else { return };
            let Ok(req) = view.edit_query(&edit.query) else { return };
            if req.control_id() != edit.owner || view.validate(&req).is_err() {
                return;
            }
            let pv::Action::EditQuery(query) = req.action() else { return };
            if self.search.model.set_query(token, ticket, query, palette::Focus::Search).is_err() {
                return;
            }
            editor.revision = edit.revision;
            // Rows from the just-edited query can no longer activate. The
            // sealed model also checks their original query revision.
            let actual = self.search.model.query();
            if actual != edit.query {
                source.update(cx, |e, c| e.reconcile_committed(actual, window, c));
            }
            cx.notify();
        }

        fn search_input(
            &mut self,
            focus: palette::Focus,
            event: palette::Event,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) {
            let Some((token, modal, ticket)) = self.search.active else { return };
            let Some((current, context, ready)) = self.palette_ready(window) else { return };
            if token != current || self.focus.scope() != Scope::Modal(modal) {
                return;
            }
            let mut routes = Routes { owner: token, context, nav: &mut self.nav };
            let outcome = self.search.model.handle(token, ticket, ready, focus, &[event], &mut routes);
            if matches!(outcome, palette::Outcome::Closed | palette::Outcome::Invoked(_)) {
                self.search.interrupt();
                self.leave_commands(modal, window, cx);
                self.search.reset();
            }
            cx.notify();
        }

        pub(super) fn search_key(
            &mut self,
            id: FocusId,
            event: &KeyDownEvent,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) -> bool {
            let Some(editor) = &self.search.editor else { return false };
            if editor.permit.id() != id || event.prefer_character_input || editor.entity.read(cx).composing() {
                return false;
            }
            let m = event.keystroke.modifiers;
            if m.shift || m.alt || m.control || m.platform || m.function {
                return false;
            }
            let action = match event.keystroke.key.as_str() {
                "up" => palette::Event::Up,
                "down" => palette::Event::Down,
                "enter" => palette::Event::Enter { repeated: event.is_held },
                "escape" if !event.is_held => palette::Event::Escape,
                _ => return false,
            };
            self.search_input(palette::Focus::Search, action, window, cx);
            true
        }

        fn take_search(&mut self, request: pv::Request<SessionToken>, window: &mut Window, cx: &mut Context<Self>) {
            if !self.search.view.as_ref().is_some_and(|v| v.validate(&request).is_ok()) || self.search.cancelled {
                return;
            }
            match *request.action() {
                pv::Action::Close => self.search_input(palette::Focus::Close, palette::Event::Close, window, cx),
                pv::Action::Activate(row) => {
                    self.search_input(palette::Focus::Row(row), palette::Event::Click(row), window, cx)
                }
                pv::Action::RequestFocus(id) => {
                    self.focus.request_focus(self.focus.stamp(), id, request.origin());
                    self.focus.sync_focus(window, cx);
                    cx.notify();
                }
                pv::Action::EditQuery(_) => (), // Only the retained editor may commit.
            }
        }

        pub(super) fn search_event(&mut self, event: HostIntent, window: &mut Window, cx: &mut Context<Self>) -> bool {
            if let Some((_, modal, _)) = self.search.active {
                match event {
                    HostIntent::Dismiss(owner) if owner == modal => {
                        self.search.interrupt();
                        self.leave_commands(modal, window, cx);
                        self.search.reset();
                    }
                    HostIntent::Activate(id) => {
                        if let Some(req) =
                            self.search.view.as_ref().and_then(|v| v.activate_control(id, Origin::Keyboard).ok())
                        {
                            self.take_search(req, window, cx);
                        }
                    }
                    HostIntent::FocusChanged(_) => self.focus_changed(window, cx),
                    _ => (),
                }
                return true;
            }
            if matches!(event,HostIntent::Activate(id) if id==trigger(self.owner,true).id)
                && self.focus.scope() == Scope::Workspace
            {
                self.begin_search(window, cx);
                return true;
            }
            false
        }

        pub(super) fn search_surface(
            &mut self,
            window: &mut Window,
            cx: &mut Context<Self>,
        ) -> gpui::Stateful<gpui::Div> {
            let t = self.settings.theme.tokens();
            if let Some(id) = self.search.view.as_ref().map(|v| v.search_id())
                && let Some(editor) = self.editor(id, window, cx)
                && let Some(view) = &self.search.view
            {
                let handles = self.command_handles(view.controls());
                let parts = pv::native::Parts {
                    view,
                    editor: Some(editor),
                    focus_handles: &handles,
                    fallback: self.focus.fallback_handle(),
                    keyboard_focus: self.focus.focused(),
                    scroll: &self.search.scroll,
                    reveal: &mut self.search.reveal,
                    colours: pv::native::Colours {
                        surface: t.surface(SurfaceRole::Panel).hex(),
                        recessed: t.surface(SurfaceRole::Recessed).hex(),
                        divider: t.edge(EdgeRole::Control).hex(),
                        ink: t.text(TextRole::Primary).hex(),
                        muted: t.text(TextRole::Secondary).hex(),
                        selected: t.surface(SurfaceRole::Selected).hex(),
                        focus: t.edge(EdgeRole::Focus).hex(),
                        unavailable: t.text(TextRole::Disabled).hex(),
                    },
                };
                if let Ok(element) = pv::native::render(parts, Rc::new(Self::take_search), cx) {
                    return element;
                }
            }
            self.search.editor = None;
            div()
                .id("commands-unavailable")
                .track_focus(self.focus.fallback_handle())
                .role(Role::Alert)
                .child("Search unavailable · Esc to close")
        }
        pub(super) fn key_policy(&self) -> KeyPolicy {
            KeyPolicy {
                composing: self
                    .search
                    .editor
                    .as_ref()
                    .is_some_and(|e| e.composing && self.focus.focused() == Some(e.permit.id())),
                ..Default::default()
            }
        }
    }

    pub(super) struct Menu {
        gate: menu::MenuGate<SessionToken>,
        pub(super) active: Option<(OwnerEpoch, SessionToken, menu::Path)>,
        view: Option<menu::Fallback>,
        reveal: menu::Reveal,
        scroll: ScrollHandle,
    }

    impl Menu {
        pub(super) fn new(window: &Window) -> Self {
            let id = NonZeroU64::new(window.window_handle().window_id().as_u64()).unwrap_or(NonZeroU64::MIN);
            Self {
                gate: menu::MenuGate::new(id),
                active: None,
                view: None,
                reveal: Default::default(),
                scroll: ScrollHandle::new(),
            }
        }
        pub(super) fn clear(&mut self) {
            self.gate.revoke();
            self.active = None;
            self.view = None;
        }
    }

    impl Studio {
        fn commands_ready(&self, window: &Window) -> Option<(SessionToken, palette::Context)> {
            let link = self.canvas.as_ref()?;
            if self.nav.page() != Page::Work
                || self.services.busy()
                || self.save.is_some()
                || !window.is_window_active()
                || !window.is_visible()
                || window.has_active_prompt()
                || link.gate.status() != Status::Connected
                || !link.host.commands_idle(link.token)
            {
                return None;
            }
            Some((link.token, link.host.context(link.token)))
        }

        fn menu_context(&self, window: &Window) -> Option<(menu::Context<SessionToken>, palette::Context)> {
            let (token, context) = self.commands_ready(window)?;
            let (_, active, _) = self.menu.active?;
            if token != active {
                return None;
            }
            Some((
                menu::Context {
                    owner: token,
                    revision: NonZeroU64::new(self.frame)?,
                    active_window: true,
                    document_open: true,
                    ready: true,
                    observed: None,
                },
                context,
            ))
        }

        pub(super) fn project_menu(&mut self, window: &Window, entries: &mut Vec<PanelControl>) {
            let size = window.viewport_size();
            let geometry = menu::Geometry::for_body(f32::from(size.width) as u32, f32::from(size.height) as u32);
            if self.commands_ready(window).is_some() && geometry.fits() {
                entries.push(trigger(self.owner, false));
            }
            let Some((modal, token, path)) = self.menu.active else { return };
            self.menu.view = None;
            self.menu.gate.revoke();
            if let Some((ctx, context)) = self.menu_context(window)
                && let Ok(snapshot) = self.menu.gate.publish(
                    ctx,
                    menu::native::default_capability(),
                    false,
                    &Routes { owner: token, context, nav: &mut self.nav },
                )
                && let Ok(view) =
                    menu::Fallback::new(&snapshot, path, ctx.revision, modal, self.focus.scope(), geometry)
                && geometry.fits()
            {
                entries.extend(view.controls());
                self.menu.view = Some(view);
            } else if window.is_window_active() {
                self.focus.close_modal(self.focus.stamp(), modal);
                self.menu.clear();
            }
        }

        pub(super) fn command_event(&mut self, event: HostIntent, window: &mut Window, cx: &mut Context<Self>) -> bool {
            if let Some((modal, _, _)) = self.menu.active {
                match event {
                    HostIntent::Dismiss(owner) if owner == modal => self.leave_commands(modal, window, cx),
                    HostIntent::Activate(id) => {
                        if let Some(req) = self.menu.view.as_ref().and_then(|v| v.activate(id, Origin::Keyboard).ok()) {
                            self.take_menu(req, window, cx);
                        }
                    }
                    HostIntent::FocusChanged(_) => self.focus_changed(window, cx),
                    _ => (),
                }
                return true;
            }
            let HostIntent::Activate(id) = event else { return false };
            if id != trigger(self.owner, false).id || self.focus.scope() != Scope::Workspace {
                return false;
            }
            let Some((token, _)) = self.commands_ready(window) else { return true };
            let Some(next) = self.epoch.checked_add(1) else { return true };
            self.epoch = next;
            let modal = OwnerEpoch(next);
            self.focus.open_modal(self.focus.stamp(), modal, None);
            if self.focus.scope() == Scope::Modal(modal) {
                self.menu.active = Some((modal, token, menu::Path::Root));
                self.menu.scroll = ScrollHandle::new();
                self.focus.sync_focus(window, cx);
                self.focus_changed(window, cx);
            }
            true
        }

        fn leave_commands(&mut self, modal: OwnerEpoch, window: &mut Window, cx: &mut Context<Self>) {
            self.menu.clear();
            self.focus.close_modal(self.focus.stamp(), modal);
            if self.nav.chooser.cursor.is_some() {
                if let Some(epoch) = self.epoch.checked_add(1) {
                    self.epoch = epoch;
                    let owner = OwnerEpoch(epoch);
                    let initial = self.nav.chooser.cursor.map(|c| focus::workspace_choice_id(owner, c));
                    self.focus.open_modal(self.focus.stamp(), owner, initial);
                    self.scroll = ScrollHandle::new();
                }
                if self.focus.scope() != Scope::Modal(OwnerEpoch(self.epoch)) {
                    self.nav.chooser.dismiss();
                }
            }
            self.focus.sync_focus(window, cx);
            self.focus_changed(window, cx);
        }

        fn take_menu(&mut self, request: menu::Request, window: &mut Window, cx: &mut Context<Self>) {
            let Some((modal, token, _)) = self.menu.active else { return };
            if self.focus.scope() != Scope::Modal(modal)
                || !self.menu.view.as_ref().is_some_and(|v| v.validate(request).is_ok())
            {
                return;
            }
            let Some((ctx, context)) = self.menu_context(window) else { return };
            match request.event() {
                menu::Event::Close | menu::Event::Open(menu::Path::Closed) => self.leave_commands(modal, window, cx),
                menu::Event::Open(path) => {
                    self.menu.active = Some((modal, token, path));
                    self.menu.view = None;
                    self.menu.gate.revoke();
                    self.menu.scroll = ScrollHandle::new();
                }
                menu::Event::Activate(ticket) => {
                    let mut host = Routes { owner: token, context, nav: &mut self.nav };
                    if self.menu.gate.dispatch(ticket, ctx, &mut host) != Ok(palette::Receipt::Applied) {
                        self.message = Some("Command unavailable");
                    }
                    self.leave_commands(modal, window, cx);
                }
                menu::Event::Focus(id) => {
                    self.focus.request_focus(self.focus.stamp(), id, request.origin());
                    self.focus.sync_focus(window, cx);
                }
            }
            cx.notify();
        }

        fn command_handles(&self, controls: Vec<PanelControl>) -> Vec<(FocusId, gpui::FocusHandle)> {
            controls.into_iter().filter_map(|c| Some((c.id, self.focus.binding(c.id)?.handle?))).collect()
        }

        pub(super) fn menu_surface(&mut self, cx: &Context<Self>) -> gpui::Stateful<gpui::Div> {
            let theme = self.settings.theme.tokens();
            if let Some(view) = &self.menu.view {
                let handles = self.command_handles(view.controls());
                let parts = menu::native::Parts {
                    view,
                    focus_handles: &handles,
                    fallback: Some(self.focus.fallback_handle()),
                    keyboard_focus: self.focus.focused(),
                    scroll: &self.menu.scroll,
                    reveal: &mut self.menu.reveal,
                    colours: menu::native::Colours {
                        surface: theme.surface(SurfaceRole::Panel).hex(),
                        recessed: theme.surface(SurfaceRole::Recessed).hex(),
                        divider: theme.edge(EdgeRole::Control).hex(),
                        ink: theme.text(TextRole::Primary).hex(),
                        muted: theme.text(TextRole::Secondary).hex(),
                        focus: theme.edge(EdgeRole::Focus).hex(),
                    },
                };
                if let Ok(element) = menu::native::render_fallback(parts, Rc::new(Self::take_menu), cx) {
                    return element;
                }
            }
            div()
                .id("menu-unavailable")
                .track_focus(self.focus.fallback_handle())
                .role(Role::Status)
                .child("Menu unavailable · Esc to close")
        }
    }

    pub trait Host: ToolbarHost<SessionToken> {
        #[cfg(unix)]
        fn layer_port(&self) -> Option<session::LayerPort> {
            None
        }
        fn commands_idle(&self, _: SessionToken) -> bool {
            false
        }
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
        fn panel(&self, panel: Panel) -> Option<Rc<dyn MountedPanel>>;
    }

    pub struct Connection {
        pub(super) host: Box<dyn Host>,
        pub(super) gate: Gate,
        view: NativeViewport,
        retired: bool,
        session: Option<Weak<CanvasSession>>,
        #[cfg(unix)]
        stage: Option<Rc<menrva_gpui_experiment::document_worker::PaintStage>>,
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
            let mut link = Self::prepared(host, token, view);
            link.session = Some(session);
            Ok(link)
        }

        fn prepared(host: Box<dyn Host>, token: SessionToken, view: NativeViewport) -> Self {
            Self {
                host,
                gate: Gate::default(),
                view,
                retired: false,
                session: None,
                #[cfg(unix)]
                stage: None,
                review: None,
                permission: None,
                prompt: None,
                token,
                last: None,
                bounds: None,
                dirty: false,
            }
        }

        pub(super) fn deactivate(&mut self) {
            self.publish(false, false);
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

        // Release the CPU front, paint acknowledgement and wake now, even
        // if a close prompt or the final input barrier takes a long time.
        // The one outstanding frame still returns through finish().
        fn withdraw_layout(&mut self) -> Result<(), ViewError> {
            self.bounds = None;
            self.dirty = false;
            self.view.retire_layout()
        }

        pub(super) fn invalidate(&mut self) {
            let retired = self.withdraw_layout();
            let cancel = self.gate.invalidate();
            if let Err(error) = retired {
                eprintln!("Menrva GPUI layout retirement failed: {error:?}");
                self.fault("Cannot retire canvas layout");
            }
            self.publish(false, false);
            self.host.wake(self.token, None);
            if cancel {
                self.host.retire(self.token, AfterCancel::ResumeSameSession);
            }
        }

        fn fault(&mut self, reason: &'static str) {
            #[cfg(unix)]
            {
                self.stage = None;
            }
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
            self.search.reset();
            self.menu.clear();
            self.mounts.clear();
            #[cfg(unix)]
            {
                self.inspector = Default::default();
            }
            self.tools.clear();
            self.toolbar_admission = None;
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

        pub(super) fn refresh_tools(&mut self, window: &Window) {
            self.toolbar_admission = None;
            let Some(link) = &self.canvas else {
                self.tools.clear();
                return;
            };
            if self.nav.page() != Page::Work || link.gate.status() != Status::Connected {
                self.tools.clear();
                return;
            }
            let mut admission = link.host.toolbar(link.token);
            if admission.expected.is_none() {
                self.tools.clear();
                return;
            }
            admission.ready &= window.is_window_active() && !self.services.busy() && !window.has_active_prompt();
            let next = admission.rows(link.token, link).to_vec();
            if self.tools != next {
                self.focus.cancel();
            }
            self.toolbar_admission = Some(admission);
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
            #[cfg(unix)]
            if self.selecting.is_some() || self.lost.is_some() || self.document_status.is_some() {
                return Err(next);
            }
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
                let active = window.is_visible()
                    && window.is_window_active()
                    && self.nav.page() == Page::Work
                    && self.focus.scope() == Scope::Workspace;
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
                    #[cfg(unix)]
                    if self.document_task.is_some() {
                        eprintln!("Menrva GPUI canvas scene accepted {ticket:?}, bounds {bounds:?}");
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
            #[cfg(unix)]
            self.end_study(cx);
            let Some(link) = &mut self.canvas else { return };
            let cancel = link.gate.start_close();
            if let Err(error) = link.withdraw_layout() {
                eprintln!("Menrva GPUI closing layout retirement failed: {error:?}");
                link.fault("Cannot retire canvas layout");
            }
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
            let Some(link) = self.canvas.as_mut().filter(|v| {
                v.token == previous
                    && next != previous
                    && match &v.session {
                        Some(identity) => source.ptr_eq(identity),
                        // Binding never succeeded. Only a permanently stopped
                        // connection may accept the close cancellation token.
                        None => matches!(v.gate.status(), Status::Fatal(_)) && v.review.is_some(),
                    }
            }) else {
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
            // Settings can start a preference save while the worker drains.
            // Resume this exact review before asking for permission to discard.
            if self.save.is_some() {
                self.message = Some("Finish the active operation before closing");
                link.host.resume(stamp);
                cx.notify();
                return true;
            }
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
            if barrier != Barrier::Drained || link.token != stamp.token() {
                return false;
            }
            // The reviewed document is irrevocably closed. Retire its port
            // even when presentation cleanup or window permission fails.
            let Some(permission) = link.permission.take() else { return false };
            let detached = if link.retired { Ok(()) } else { link.view.attach(None) };
            self.canvas = None;
            #[cfg(unix)]
            {
                self.document_task = None;
            }
            self.reset_owner(window, cx);
            match detached {
                Ok(()) => {
                    if self.services.finish_exit(window, cx, current, permission, barrier).is_ok() {
                        return true;
                    }
                    self.message = Some("Artwork closed · close the window again");
                }
                Err(error) => {
                    eprintln!("Menrva GPUI viewport retirement failed: {error:?}");
                    self.message = Some("Artwork closed · viewport release failed");
                }
            }
            cx.notify();
            true
        }
    }

    // Creation is opt-in and isolated. No Gallery import, autosave, command
    // mutation or OS pointer source is implied by renderer availability.
    #[cfg(unix)]
    pub(crate) mod session {
        use super::*;
        use gpui::{AsyncWindowContext, WeakEntity};
        use menrva_core::ArtworkStore;
        use menrva_gpu::Gpu;
        use menrva_gpui_experiment::{
            app_actions::Stop,
            dispatch::{Progress, Reject},
            document_session::{Error, HostWork, Next, Start},
            document_worker::{Command as Work, Config, Event, Outcome, PaintStage},
            native_input::Route,
            staging::StagingPool,
            studio_action_host::{self, ActionView, CursorPolicy},
            viewport::TargetLimits,
            viewport_runtime::{
                FrameWake,
                native::{self as runtime, Receipt, Refused, Request, Worker},
            },
        };
        use menrva_gpui_experiment::{
            gallery_model::BrowseOrigin,
            gallery_view::native::GalleryPane,
            platform_services::{Error as PickerError, admission::selected},
        };
        use std::{
            cell::RefCell,
            future::{Future, pending, poll_fn},
            task::{Poll, Waker},
            time::Duration,
        };
        use studio_shell::developer;
        use studio_shell::launch::{self, Action, Selection};

        /// Retain the actual failed owner until the user explicitly abandons
        /// it. There is no command consumer left and no reviewable drain stamp.
        pub(crate) struct Lost {
            _worker: Owner,
            failed_bind: bool,
            _connection: Option<Connection>,
            consent: studio_shell::Abandonment,
            prompt: Option<FailureScope>,
        }

        use menrva_gpui_experiment::decision_dialog::{
            Geometry as DecisionGeometry, Request as DecisionRequest, native as decisions,
        };

        struct FailureScope {
            choice: studio_shell::failure::Decision,
            scroll: decisions::DecisionScroll,
        }

        impl Studio {
            fn failure_idle(&self, window: &Window) -> bool {
                self.canvas.is_none()
                    && self.save.is_none()
                    && self.document_task.is_none()
                    && self.selecting.is_none()
                    && matches!(self.document_status, Some(Status::Fatal(_)))
                    && self
                        .lost
                        .as_ref()
                        .is_some_and(|lost| !self.services.busy() || lost._worker.bridge.ticket().is_err())
                    && !window.has_active_prompt()
                    && window.is_window_active()
                    && window.is_visible()
            }

            pub(crate) fn confirm_abandonment(&mut self, window: &mut Window, cx: &mut Context<Self>) {
                if !self.failure_idle(window) || self.focus.scope() != Scope::Workspace {
                    return;
                }
                let Some(lost) = self.lost.as_mut().filter(|lost| lost.prompt.is_none()) else { return };
                let Some(epoch) = self.epoch.checked_add(1) else { return };
                let owner = OwnerEpoch(epoch);
                let Some(choice) = studio_shell::failure::Decision::open(&mut lost.consent, owner, lost.failed_bind)
                else {
                    return;
                };
                self.epoch = epoch;
                self.focus.open_modal(self.focus.stamp(), owner, choice.view().initial_focus());
                if self.focus.scope() != Scope::Modal(owner) {
                    choice.revoke(&mut lost.consent);
                    return;
                }
                lost.prompt = Some(FailureScope { choice, scroll: Default::default() });
                self.focus.sync_focus(window, cx);
                cx.notify();
            }

            fn failure_geometry(window: &Window) -> DecisionGeometry {
                let size = window.viewport_size();
                DecisionGeometry::for_viewport(f32::from(size.width) as u32, f32::from(size.height) as u32)
            }

            pub(crate) fn failure_controls(&self, window: &Window) -> Option<Vec<PanelControl>> {
                let prompt = self.lost.as_ref()?.prompt.as_ref()?;
                Some(prompt.choice.view().controls_for(Self::failure_geometry(window)))
            }

            fn failure_answer(&mut self, request: DecisionRequest, window: &mut Window, cx: &mut Context<Self>) {
                let Scope::Modal(owner) = self.focus.scope() else { return };
                let idle = self.failure_idle(window) && Self::failure_geometry(window).usable();
                let Some(lost) = self.lost.as_mut() else { return };
                let Some(prompt) = &mut lost.prompt else { return };
                let Some(abandon) = prompt.choice.resolve(&mut lost.consent, owner, lost.failed_bind, request, idle)
                else {
                    return;
                };
                // Retire all callbacks before calling out to the window. The
                // original failed worker is still retained even on Cancel.
                lost.prompt = None;
                self.focus.close_modal(self.focus.stamp(), owner);
                if abandon {
                    window.remove_window();
                } else {
                    self.focus.sync_focus(window, cx);
                    cx.notify();
                }
            }

            pub(crate) fn failure_surface(&self, window: &Window, cx: &Context<Self>) -> Option<AnyElement> {
                let prompt = self.lost.as_ref()?.prompt.as_ref()?;
                let view = prompt.choice.view();
                let tokens = self.settings.theme.tokens();
                let style = decisions::Style {
                    geometry: Self::failure_geometry(window),
                    colours: decisions::Colours {
                        backdrop: tokens.surface(SurfaceRole::Chrome).hex(),
                        panel: tokens.surface(SurfaceRole::Panel).hex(),
                        ink: tokens.text(TextRole::Primary).hex(),
                        muted: tokens.text(TextRole::Secondary).hex(),
                        edge: tokens.edge(EdgeRole::Control).hex(),
                        focus_edge: tokens.edge(EdgeRole::Focus).hex(),
                        button: tokens.surface(SurfaceRole::Recessed).hex(),
                        destructive: tokens.surface(SurfaceRole::Selected).hex(),
                        destructive_ink: tokens.text(TextRole::Error).hex(),
                        disabled: tokens.surface(SurfaceRole::Recessed).hex(),
                    },
                    routing: decisions::Routing::CaptureHere,
                };
                let dispatch =
                    decisions::scope_dispatch(view, Rc::new(Self::failure_answer), Rc::new(|_, _, _, c| c.notify()));
                Some(match decisions::render(view, &self.focus, style, Self::access, dispatch, &prompt.scroll, cx) {
                    Ok(root) => root.into_any_element(),
                    Err(_) => div()
                        .id("abandon-unavailable")
                        .role(Role::Alert)
                        .size_full()
                        .child("Close decision unavailable. The window remains open.")
                        .into_any_element(),
                })
            }

            fn driver_failed(&mut self, worker: Owner, failed_bind: bool, window: &mut Window, cx: &mut Context<Self>) {
                self.end_study(cx);
                self.document_task = None;
                let mut connection = self.canvas.take();
                if let Some(link) = &mut connection {
                    link.prompt = None;
                    link.permission = None;
                    link.stage = None;
                    // No live consumer remains. Revoke the renderer witness
                    // before retaining the owner for a separate decision.
                    // In particular, do not manufacture a frame completion.
                    if link.session.is_some() {
                        link.dirty = false;
                        link.bounds = None;
                        if let Err(error) = link.view.attach(None) {
                            eprintln!("Menrva GPUI lost viewport detach failed: {error:?}");
                        }
                    }
                }
                self.services.cancel();
                self.lost = Some(Box::new(Lost {
                    _worker: worker,
                    failed_bind,
                    _connection: connection,
                    consent: Default::default(),
                    prompt: None,
                }));
                self.reset_owner(window, cx);
                self.document_status = Some(Status::Fatal(if failed_bind {
                    "Canvas initialization failed and the core refused close. Unsaved changes remain at risk."
                } else {
                    "Document worker stopped. Close the window to review the risk of losing changes."
                }));
                if failed_bind && !window.has_active_prompt() && !self.services.busy() && self.save.is_none() {
                    self.confirm_abandonment(window, cx);
                }
                cx.notify();
            }
        }

        use menrva_gpui_experiment::platform_services::host_bridge::{
            Effect, HostBridge, PackageSource, PinnedPackage,
        };
        use std::sync::Arc;

        pub(crate) enum Setup {
            Fixture(Config),
            Selected { folder: launch::PendingFolder, pin: Option<Box<PinnedPackage>>, epoch: NonZeroU64 },
        }

        enum Launch {
            New { width: u32, height: u32 },
            Package { pin: Box<PinnedPackage>, fresh: std::path::PathBuf, epoch: NonZeroU64 },
        }

        enum Begin {
            New { width: u32, height: u32 },
            Opened(SessionToken),
        }
        enum Ready {
            Gallery(BrowseOrigin),
            Document(Setup),
        }

        // Only the existing consumer reports elapsed time. A slow receipt
        // has no effect on custody, cancellation or close permission.
        #[derive(Default)]
        struct Wait {
            started: Option<Instant>,
            elapsed: studio_shell::WaitElapsed,
        }
        impl Wait {
            fn report(&mut self, ui: &WeakEntity<Studio>, cx: &mut AsyncWindowContext, waiting: bool) {
                let now = self.started.get_or_insert_with(Instant::now).elapsed();
                if let Some(change) = self.elapsed.update(waiting.then_some(now)) {
                    let _ = ui.update_in(cx, |s, _, c| {
                        s.worker_seconds = change;
                        c.notify();
                    });
                }
            }
        }

        // The bridge owns the only worker for its entire lifetime. Preserve
        // the private source through any lazy reads, review, Stop and join.
        struct Owner {
            bridge: HostBridge<Request<Job>, Receipt<Delivery>>,
            source: Option<Arc<PackageSource>>,
        }

        impl Owner {
            async fn begin(
                &mut self,
                start: Launch,
                store: Arc<ArtworkStore>,
                ui: &WeakEntity<Studio>,
                app: &mut AsyncWindowContext,
            ) -> ResultOf<Begin> {
                let (pin, fresh, epoch) = match start {
                    Launch::New { width, height } => return Ok(Begin::New { width, height }),
                    Launch::Package { pin, fresh, epoch } => (pin, fresh, epoch),
                };
                let ticket = self.bridge.ticket().map_err(|_| Protocol("Worker busy before import"))?;
                if ticket.generation().is_some() {
                    return Err(Protocol("Import requires an empty worker"));
                }
                let request = app
                    .background_executor()
                    .spawn(async move { pin.prepare(ticket, &fresh, &store) })
                    .await
                    .map_err(|_| Protocol("Selected package changed or could not be staged"))?;
                ui.update_in(app, |s, w, _| {
                    if s.epoch != epoch
                        || s.canvas.is_some()
                        || s.document_status != Some(Status::Starting)
                        || s.lost.is_some()
                        || s.save.is_some()
                        || s.selecting.is_some()
                        || s.focus.scope() != Scope::Workspace
                        || s.nav.page() != Page::Work
                    {
                        return Err(Protocol("Package selection expired"));
                    }
                    self.bridge
                        .submit(&s.services, w, Document::Gallery(s.epoch.get()), HostWork::Settled, request)
                        .map_err(|_| Protocol("Package admission refused"))
                })
                .map_err(|_| Protocol("Window was released"))??;
                let mut wait = Wait::default();
                loop {
                    let reply = self.bridge.poll(|issued, current, effect, revoked| (issued, current, effect, revoked));
                    wait.report(ui, app, matches!(&reply, Ok(None)));
                    let reply = reply.map_err(|_| Protocol("Package receipt lost"))?;
                    let Some((issued, current, effect, revoked)) = reply else {
                        app.background_executor().timer(CHECK).await;
                        continue;
                    };
                    return match effect {
                        Effect::Opened { token, source: Some(source) } => {
                            self.source = Some(source);
                            if revoked
                                || ticket != issued
                                || current != Document::Gallery(epoch.get())
                                || self.bridge.ticket().map_err(|_| Protocol("Import owner busy"))?.generation()
                                    != Some(token)
                                || !ui
                                    .update_in(app, |s, _, _| {
                                        s.epoch == epoch
                                            && s.canvas.is_none()
                                            && s.document_status == Some(Status::Starting)
                                    })
                                    .unwrap_or(false)
                            {
                                return Err(Protocol("Opened package has a stale owner"));
                            }
                            Ok(Begin::Opened(token))
                        }
                        Effect::Failed(error) => Err(Fault::Owner(error)),
                        _ => Err(Protocol("Package open did not produce a source")),
                    };
                }
            }
        }

        fn selection_error(error: PickerError) -> &'static str {
            match error {
                PickerError::Cancelled => "Selection cancelled",
                PickerError::Path(_) => "Choose a .procraft package",
                _ => "File chooser unavailable or expired",
            }
        }

        impl Studio {
            fn pending_choice(&self, epoch: NonZeroU64) -> bool {
                self.selecting.is_some()
                    && self.epoch == epoch
                    && self.canvas.is_none()
                    && self.nav.page() == Page::Work
                    && self.status() == Status::Disconnected
            }

            pub(crate) fn choose(&mut self, action: Action, window: &mut Window, cx: &mut Context<Self>) {
                if self.selecting.is_some()
                    || self.document_task.is_some()
                    || self.services.busy()
                    || self.save.is_some()
                    || window.has_active_prompt()
                    || !window.is_window_active()
                {
                    return;
                }
                let Some(epoch) = self.epoch.checked_add(1) else { return };
                self.epoch = epoch;
                self.focus.cancel();
                self.message = None;
                let executor = cx.background_executor().clone();
                // A single retained task owns both dialogs. Do not create a store
                // when either picker was cancelled or its window was released.
                self.selecting = Some(cx.spawn_in(window, async move |ui, app| {
                    let result = async {
                        const EXPIRED: &str = "Selection expired";
                        let source = if action == Action::Open {
                            let request = ui
                                .update_in(app, |s, w, c| {
                                    if !s.pending_choice(epoch) {
                                        return Err(EXPIRED);
                                    }
                                    s.services.open(w, c, Document::Gallery(s.epoch.get())).map_err(selection_error)
                                })
                                .map_err(|_| EXPIRED)??;
                            let held = request.await.map_err(selection_error)?;
                            let choice = ui
                                .update_in(app, move |s, w, _| {
                                    if !s.pending_choice(epoch) {
                                        return Err(EXPIRED);
                                    }
                                    s.services
                                        .worker_package(w, Document::Gallery(s.epoch.get()), held)
                                        .map_err(selection_error)
                                })
                                .map_err(|_| EXPIRED)??;
                            // Pin the selected file and keep its service lease before
                            // another dialog can race replacement of the original path.
                            Some(executor.spawn(async move { choice.pin() }).await.map_err(selection_error)?)
                        } else {
                            None
                        };
                        let request = ui
                            .update_in(app, |s, w, c| {
                                if !s.pending_choice(epoch) || w.has_active_prompt() {
                                    return Err(EXPIRED);
                                }
                                let prompt = if action == Action::Browse {
                                    "Browse Gallery read only"
                                } else {
                                    "Create session in this private folder"
                                };
                                Ok(c.prompt_for_paths(gpui::PathPromptOptions {
                                    files: false,
                                    directories: true,
                                    multiple: false,
                                    prompt: Some(prompt.into()),
                                }))
                            })
                            .map_err(|_| EXPIRED)??;
                        let folders = selected(request.await).map_err(selection_error)?;
                        if !ui.update_in(app, |s, _, _| s.pending_choice(epoch)).unwrap_or(false) {
                            return Err(EXPIRED);
                        }
                        executor
                            .spawn(async move {
                                let path = source.as_ref().map(|pin| pin.selected().to_owned());
                                // The picker yields paths. Hold the original directory at
                                // application acceptance, before crossing back to the UI.
                                let origin = if action == Action::Browse {
                                    if path.is_some() {
                                        return Err("Unexpected source for Gallery");
                                    }
                                    let [folder] = folders.as_slice() else { return Err("Choose one folder") };
                                    Some(
                                        BrowseOrigin::accept(folder)
                                            .map_err(|_| "Choose an accessible Gallery folder without aliases")?,
                                    )
                                } else {
                                    None
                                };
                                match launch::selected(action, folders, path)? {
                                    Selection::Gallery(root) => {
                                        let origin = origin
                                            .filter(|pin| pin.path().as_os_str() == std::ffi::OsStr::new(&root))
                                            .ok_or("Gallery choice expired")?;
                                        Ok(Ready::Gallery(origin))
                                    }
                                    Selection::Document { fresh, .. } => {
                                        // Still a chooser result. The owner can disappear
                                        // before this background inspection returns.
                                        Ok(Ready::Document(Setup::Selected {
                                            folder: launch::PendingFolder::inspect(fresh)?,
                                            pin: source.map(Box::new),
                                            epoch,
                                        }))
                                    }
                                }
                            })
                            .await
                    }
                    .await;
                    let _ = ui.update_in(app, move |s, w, c| {
                        let current = s.pending_choice(epoch);
                        s.selecting = None;
                        if current {
                            match result {
                                Err(reason) => s.message = Some(reason),
                                Ok(Ready::Gallery(origin)) => {
                                    let pane = c.new(move |c| GalleryPane::browse(origin, c));
                                    s.set_gallery(Some(pane), c);
                                    s.nav.feature = Some(Panel::Files);
                                    s.message = Some("Gallery · read only");
                                    s.remeasure(w, c);
                                }
                                Ok(Ready::Document(setup)) => s.start_document(setup, w, c),
                            }
                        }
                        c.notify();
                    });
                }));
                cx.notify();
            }
        }

        const LIMITS: TargetLimits = TargetLimits { max_edge: 4096, max_bytes: 64 * 1024 * 1024 };
        const CHECK: Duration = Duration::from_millis(4);
        type Command = Work<Request<Job>>;
        type Reply = Event<Request<Job>, Receipt<Delivery>>;

        pub(crate) fn prepare(path: &std::path::Path) -> Result<Config, &'static str> {
            developer::reserve(path).map(configuration)
        }

        fn configuration(paths: developer::Paths) -> Config {
            Config {
                store: ArtworkStore::open(paths.gallery),
                locks: paths.locks,
                capacity: 4,
                request_limit: 64,
                weight_limit: 128,
            }
        }

        impl runtime::Job for Job {
            type Delivery = Delivery;
            fn run(self, source: &mut SessionSource) -> Delivery {
                Job::run(self, source)
            }
            fn cancel(self, reason: SourceError) -> Delivery {
                Job::cancel(self, reason)
            }
        }

        enum Control {
            Retire(AfterCancel),
            Resume(Stamp),
            Commit(Stamp, Leave),
        }
        enum Signal {
            Layer(layer::Job),
            Study(StudyKey),
            Frame(Job),
            Control(Control),
            Wake,
        }
        struct Port {
            token: SessionToken,
            layers: layer::LayerController,
            pane: Option<Pane>,
            queued_layer: Option<layer::Job>,
            layer_block: Option<&'static str>,
            observed: Option<Rc<Snapshot>>,
            study: Option<StudyKey>,
            actions: Rc<RefCell<ActionView>>,
            draw: Option<Job>,
            control: Option<Control>,
            wake: FrameWake<SessionToken>,
            waiter: Option<Waker>,
            fault: Option<&'static str>,
        }
        impl Port {
            fn new(token: SessionToken, actions: &Rc<RefCell<ActionView>>) -> Self {
                Self {
                    token,
                    study: None,
                    actions: actions.clone(),
                    observed: None,
                    draw: None,
                    layers: layer::LayerController::new(token),
                    pane: None,
                    queued_layer: None,
                    layer_block: None,
                    control: None,
                    wake: FrameWake::new(token),
                    waiter: None,
                    fault: None,
                }
            }
            fn signal(&mut self) {
                if let Some(w) = self.waiter.take() {
                    w.wake();
                }
            }
            fn control(&mut self, token: SessionToken, command: Control) {
                if self.token != token || self.control.is_some() {
                    self.fault = Some("Conflicting document transition");
                } else {
                    self.study = None;
                    self.layers.retire();
                    self.pane = None;
                    self.control = Some(command);
                }
                self.signal();
            }
            fn available(&self) -> bool {
                self.fault.is_some() || self.draw.is_some() || self.control.is_some()
            }
        }

        use menrva_gpui_experiment::{
            document_worker::Refusal,
            layer_controller as layer, layer_focus_bridge as rows, layer_inspector_view as inspector,
            layers_panel as flat, mounted_panel_focus as panels,
            native_viewport::BindingWitness,
            panel_focus_contribution::{BoundFrame, LocalAdmission},
        };

        // No other consumer or session handle. The opaque return value exposes
        // the existing UI mailbox only to this serialized driver.
        pub struct LayerPort(Rc<RefCell<Port>>);

        #[derive(Default)]
        pub(crate) struct InspectorHost {
            active: panels::MountedPanels<SessionToken, SessionToken>,
            bound: Option<BoundFrame<gpui::FocusHandle>>,
            blend: Option<BlendList>,
            properties: Option<PropertyScroll>,
            study: Option<Study>,
            mounted_study: Option<StudyKey>,
            refused: Option<StudySite>,
            rows: RefCell<Vec<(Panel, gpui::Div)>>,
        }

        // Only this exact expanded publication can reuse an inner scroll queue.
        // Dropping it revokes the handle, including a request pending prepaint.
        struct BlendList {
            mount: std::rc::Weak<rows::LayerMount>,
            placement: Placement,
            rem: gpui::Pixels,
            event: menrva_gpui_experiment::focus_accessibility::EventStamp,
            reveal: focus::DirectListReveal,
            handle: ScrollHandle,
        }

        use menrva_gpui_experiment::layer_property_editor as property;

        struct PropertyRead {
            request: rows::PropertyMeasureRequest,
            handle: gpui::FocusHandle,
            reading: studio_shell::PropertyReading<rows::MeasuredProperty>,
        }

        // A pending Rc belongs to exactly one render and its two installed
        // handles. The outer scroll survives ordinary repaints, the Rc does not.
        struct PropertyScroll {
            mount: std::rc::Weak<rows::LayerMount>,
            placement: Placement,
            viewport: gpui::Size<gpui::Pixels>,
            scale: f32,
            rem: gpui::Pixels,
            outer: ScrollHandle,
            target: Option<FocusId>,
            pending: Option<Rc<PropertyRead>>,
        }

        impl PropertyScroll {
            fn matches(&self, mount: &Rc<rows::LayerMount>, placement: Placement, w: &Window) -> bool {
                self.mount.ptr_eq(&Rc::downgrade(mount))
                    && self.placement == placement
                    && self.viewport == w.viewport_size()
                    && self.scale == w.scale_factor()
                    && self.rem == w.rem_size()
            }

            fn route(&self) -> Option<rows::native::PropertyMeasureRoute<'_>> {
                let read = self.pending.clone()?;
                Some(rows::native::PropertyMeasureRoute {
                    request: read.request,
                    outer_scroll: &self.outer,
                    record: Rc::new(move |measured| read.reading.record(measured)),
                })
            }
        }

        fn scroll_unchanged(handle: &ScrollHandle, recorded: property::ScrollGeometry) -> bool {
            let bounds = handle.bounds();
            let offset = handle.offset();
            let max = handle.max_offset();
            let rect = recorded.bounds;
            [f32::from(bounds.origin.x), f32::from(bounds.origin.y)] == [rect.left, rect.top]
                && [f32::from(bounds.size.width), f32::from(bounds.size.height)] == [rect.width, rect.height]
                && [f32::from(offset.x), f32::from(offset.y)] == recorded.offset
                && [f32::from(max.x), f32::from(max.y)] == recorded.max_offset
        }

        impl InspectorHost {
            pub(crate) fn unmount_property_lists(&mut self) {
                self.blend = None;
                self.properties = None;
            }
        }

        #[derive(Clone, Copy, PartialEq, Eq)]
        struct Placement {
            geometry: inspector::Geometry,
            layout: u64,
            bounds: u64,
            drawer: bool,
        }
        struct Pane {
            placement: Placement,
            binding: BindingWitness,
        }
        impl Port {
            fn hide_layers(&mut self) {
                self.layers.hide();
                self.pane = None;
                self.layer_block = None;
            }
            fn queue_layer(&mut self, job: layer::Job) {
                self.queued_layer = Some(job);
                self.signal();
            }
        }
        impl Studio {
            pub(crate) fn idle_canvas(&self) -> bool {
                let Some(link) = &self.canvas else { return false };
                if self.nav.page() != Page::Work
                    || self.focus.scope() != Scope::Workspace
                    || self.services.busy()
                    || self.scheduled
                    || link.retired
                    || link.dirty
                    || link.gate.status() != Status::Connected || !link.gate.can_begin()
                    || link.view.acknowledged().is_none()
                    // A failed replacement can retain the old ticket but has no wake.
                    || link.view.wake().is_none_or(|wake| wake.wants_frame)
                    || !link.host.commands_idle(link.token)
                {
                    return false;
                }
                let Some(LayerPort(port)) = link.host.layer_port() else { return false };
                let p = port.borrow();
                // An empty queue can also mean the driver is awaiting a worker
                // reply, including layer readback after its ledger was cleared.
                // Only Driver::wait installs this waker, and signal takes it.
                p.token == link.token
                    && p.waiter.is_some()
                    && !p.available()
                    && p.study.is_none()
                    && p.queued_layer.is_none()
                    && !p.layers.pending()
            }

            pub(crate) fn layer_available(&self) -> bool {
                self.canvas.as_ref().is_some_and(|link| {
                    link.gate.may_measure()
                        && link.session.is_some()
                        && link.host.layer_port().is_some()
                        && !link.retired
                        && link.host.commands_idle(link.token)
                })
            }
            fn placement(&self, dock: &DockPlan, w: &Window) -> Option<Placement> {
                if !self.layer_available()
                    || self.focus.scope() != Scope::Workspace
                    || self.services.busy()
                    || w.has_active_prompt()
                    || !w.is_visible()
                    || !w.is_window_active()
                {
                    return None;
                }
                let drawer = self.nav.feature == Some(Panel::Layers);
                let width = if drawer {
                    dock.context().width
                } else if self.nav.feature.is_none() && self.status() == Status::Connected {
                    dock.slots().iter().find(|r| r.slot.panel() == Some(Panel::Layers))?.bounds.width
                } else {
                    return None;
                };
                // GPUI p_2 contributes half a rem on each side.
                let geometry = inspector::Geometry::new(width as f32 - f32::from(w.rem_size()));
                geometry.interactive.then_some(Placement {
                    geometry,
                    layout: self.layout_generation,
                    bounds: self.geometry_generation,
                    drawer,
                })
            }
            fn accepts_layers(&mut self, port: &Rc<RefCell<Port>>, placement: Placement) -> bool {
                let Some(link) = self.canvas.as_mut() else { return false };
                if !link.host.layer_port().is_some_and(|p| Rc::ptr_eq(port, &p.0)) {
                    return false;
                }
                let result = {
                    let p = port.borrow();
                    let Some(pane) = p.pane.as_ref() else { return false };
                    if p.token != link.token || pane.placement != placement || !pane.binding.live(link.token) {
                        return false;
                    }
                    link.view.accepts_publication(link.token, &pane.binding)
                };
                // Fault publication can re-enter the port. Never hold the
                // observer borrow while deactivating input and the viewport.
                match result {
                    Ok(current) => current,
                    Err(_) => {
                        link.fault("Layer renderer lost");
                        false
                    }
                }
            }
            fn layer_current(&mut self, port: &Rc<RefCell<Port>>, w: &Window) -> bool {
                self.dock_plan(w)
                    .and_then(|d| self.placement(&d, w))
                    .is_some_and(|place| self.accepts_layers(port, place))
            }
            fn publish_layers(
                &mut self,
                dock: &DockPlan,
                w: &Window,
            ) -> Option<panels::Update<SessionToken, SessionToken>> {
                let LayerPort(port) = self.canvas.as_ref()?.host.layer_port()?;
                if self.inspector.active.layers().is_some_and(|m| !m.publication_live())
                    && !port.borrow().layers.pending()
                {
                    port.borrow_mut().hide_layers();
                }
                let Some(placement) = self.placement(dock, w) else {
                    port.borrow_mut().hide_layers();
                    return None;
                };
                if !self.accepts_layers(&port, placement) {
                    port.borrow_mut().hide_layers();
                    let link = self.canvas.as_mut()?;
                    let binding = match link.stage.as_ref()?.publication_binding(&mut link.view) {
                        Ok(binding) => binding,
                        Err(_) => {
                            link.fault("Layer renderer unavailable");
                            return None;
                        }
                    };
                    let next = self.epoch.checked_add(1)?;
                    self.epoch = next;
                    let mut p = port.borrow_mut();
                    p.layers.show(OwnerEpoch(next)).ok()?;
                    p.pane = Some(Pane { placement, binding });
                }
                let mut p = port.borrow_mut();
                if p.layer_block.is_some() || p.layers.pending() {
                    return None;
                }
                if !p.layers.has_view() {
                    if let Ok(Some(job)) = p.layers.next(flat::Context::Ready) {
                        p.queue_layer(job);
                    }
                    return None;
                }
                let surface = rows::Surface {
                    namespace: "studio",
                    geometry: placement.geometry,
                    scope: Scope::Workspace,
                    tab_base: 200,
                    visible: true,
                    // Compact inspectors retain the original previous/next
                    // blend actions. Only wide properties own the full list.
                    blend_expanded: !placement.geometry.compact,
                };
                match p.layers.mount(surface, true) {
                    Ok(layer::Mounted::Publish { mount, contribution }) => {
                        Some(panels::Update::Layers { mount, contribution })
                    }
                    Ok(layer::Mounted::Retain(_)) => Some(panels::Update::Retain(Panel::Layers)),
                    Err(layer::Block::Stale) => {
                        p.hide_layers();
                        None
                    }
                    Err(_) => {
                        p.layer_block = Some("Layer controls unavailable");
                        None
                    }
                }
            }
            fn paint_updates(
                &mut self,
                key: StudyKey,
                cx: &mut Context<Self>,
            ) -> Result<Vec<panels::Update<SessionToken, SessionToken>>, study::focus::FocusError> {
                use study::focus::FocusError;
                let Some(entity) = self.pair(key) else { return Ok(Vec::new()) };
                let reading = self.reading(key).ok_or(FocusError::Stale)?;
                let link = self.canvas.as_mut().ok_or(FocusError::Stale)?;
                entity.update(cx, |v, c| v.validate(reading.host(&mut link.view), c)).map_err(FocusError::Host)?;
                let presentation = entity.read(cx);
                let mut updates = Vec::new();
                for panel in key.site.panels.panels() {
                    if presentation.element(panel).is_some() {
                        continue;
                    }
                    // A fold or page change replaces the contribution, but not
                    // the semantic controls still visible in this exact study.
                    // Removed panels and different incarnations start afresh.
                    let previous =
                        self.inspector.active.paint(panel).filter(|_| self.inspector.mounted_study == Some(key));
                    if previous.as_ref().is_some_and(|v| v.current(presentation)) {
                        updates.push(panels::Update::Retain(panel));
                        continue;
                    }
                    self.epoch = self.epoch.checked_add(1).ok_or(FocusError::Stale)?;
                    let owner = previous.map_or(OwnerEpoch(self.epoch), |v| v.stamp().owner);
                    let stamp = PanelStamp { owner, publication: self.epoch };
                    let tab = if panel == Panel::ScientificStudy { 100_000 } else { 200 };
                    let mounted = presentation.prepare(reading.host(&mut link.view), panel, stamp, tab, cx)?;
                    updates.push(panels::Update::Paint(mounted));
                }
                Ok(updates)
            }

            fn render_study(&mut self, key: StudyKey, cx: &Context<Self>) -> Result<(), study::focus::FocusError> {
                use study::focus::{FocusError, Route};
                let Some(entity) = self.pair(key) else { return Ok(()) };
                let reading = self.reading(key).ok_or(FocusError::Stale)?;
                let link = self.canvas.as_mut().ok_or(FocusError::Stale)?;
                let presentation = entity.read(cx);
                let bound = self.inspector.bound.as_ref().ok_or(FocusError::Stale)?;
                let mut rendered = Vec::new();
                for panel in key.site.panels.panels() {
                    let element = if let Some(wait) = presentation.element(panel) {
                        wait
                    } else {
                        let view = self.inspector.active.paint(panel).ok_or(FocusError::Stale)?;
                        let admitted = bound.panel(panel).ok_or(FocusError::Stale)?;
                        let route =
                            Route { focus: &self.focus, access: Self::access, dispatch: Rc::new(Self::dispatch), cx };
                        view.render(presentation, reading.host(&mut link.view), admitted, route)?
                    };
                    rendered.push((panel, element));
                }
                // Publish both or neither. Each dock consumes its element once.
                *self.inspector.rows.get_mut() = rendered;
                Ok(())
            }

            pub(crate) fn study_panel(&self, panel: Panel) -> Option<AnyElement> {
                self.canvas.as_ref()?.host.layer_port()?;
                let mut elements = self.inspector.rows.borrow_mut();
                if let Some(i) = elements.iter().position(|(p, _)| *p == panel) {
                    let (_, child) = elements.swap_remove(i);
                    return Some(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .min_h_0()
                            .min_w_0()
                            .overflow_hidden()
                            .child(div().text_xs().child("Read-only preview"))
                            .child(child)
                            .into_any_element(),
                    );
                }
                let status =
                    if self.inspector.study.is_some() { "Waiting for the study…" } else { "Study unavailable" };
                Some(div().id(("study-status", panel as usize)).role(Role::Status).child(status).into_any_element())
            }

            pub(crate) fn study_activation(&mut self, id: FocusId, w: &Window, cx: &mut Context<Self>) -> bool {
                let Some(key) = self.inspector.study.as_ref().map(|s| s.key) else { return false };
                let Some(view) = key
                    .site
                    .panels
                    .panels()
                    .filter_map(|p| self.inspector.active.paint(p))
                    .find(|v| v.stamp().owner == id.owner)
                else {
                    return false;
                };
                if !self.current_study(key, w) {
                    self.refuse_study(key, cx);
                    return true;
                }
                let Ok(Some(panels::Routed::Paint(activated))) =
                    panels::native::route_activation(&mut self.inspector.active, &self.focus, HostIntent::Activate(id))
                else {
                    return true;
                };
                let (Some(entity), Some(reading), Some(link)) =
                    (self.pair(key), self.reading(key), self.canvas.as_mut())
                else {
                    self.refuse_study(key, cx);
                    return true;
                };
                let result = entity.update(cx, |v, c| view.activate(v, reading.host(&mut link.view), activated, c));
                if let Err(error) = result {
                    self.study_error(key, error, cx);
                }
                cx.notify();
                true
            }

            fn study_error(&mut self, key: StudyKey, error: study::focus::FocusError, cx: &mut Context<Self>) {
                if matches!(error, study::focus::FocusError::Host(study::Error::View(_)))
                    && let Some(link) = self.canvas.as_mut().filter(|l| l.token == key.site.token)
                {
                    link.fault("Study renderer lost");
                }
                self.refuse_study(key, cx);
            }

            pub(crate) fn install_panels(
                &mut self,
                dock: &DockPlan,
                entries: Vec<PanelControl>,
                w: &Window,
                cx: &mut Context<Self>,
            ) -> bool {
                let surface =
                    panels::Surface { plan: dock.layout_plan(), drawer: self.nav.feature, selection_width: None };
                self.inspector.rows.get_mut().clear();
                let mut updates: Vec<_> = self.publish_layers(dock, w).into_iter().collect();
                let key = self.sync_study(dock, w, cx);
                if let Some(key) = key {
                    match self.paint_updates(key, cx) {
                        Ok(next) => updates.extend(next),
                        Err(error) => self.study_error(key, error, cx),
                    }
                }
                let pair = key.and_then(|k| self.pair(k));
                self.inspector.bound = None;
                let panels = &mut self.inspector.active;
                let result = if let Some(pair) = &pair {
                    panels.reconcile_with_paint(surface, self.focus.scope(), entries, updates, pair.read(cx))
                } else {
                    panels.reconcile(surface, self.focus.scope(), entries, updates)
                };
                if result.is_ok() {
                    self.inspector.bound = panels::native::install(panels, &mut self.focus, self.frame, cx).ok();
                    if self.inspector.bound.is_some() {
                        if let Some(key) = key
                            && let Err(error) = self.render_study(key, cx)
                        {
                            self.study_error(key, error, cx);
                        } else {
                            self.inspector.mounted_study = key;
                            self.inspector.blend = self.prepare_blend(dock, w);
                            return true;
                        }
                    }
                }
                self.inspector.active.fail_closed();
                self.focus.cancel();
                if let Some(key) = key {
                    self.refuse_study(key, cx);
                }
                if let Some(LayerPort(port)) = self.canvas.as_ref().and_then(|link| link.host.layer_port()) {
                    port.borrow_mut().hide_layers();
                }
                false
            }
            fn prepare_blend(&mut self, dock: &DockPlan, w: &Window) -> Option<BlendList> {
                let mount = self.inspector.active.layers()?;
                let bound = self.inspector.bound.as_ref()?.panel(Panel::Layers)?;
                let children = rows::native::blend_reveal_roster(&mount, Some(bound), &self.focus)?;
                let placement = self.placement(dock, w)?;
                let rem = w.rem_size();
                let mount = Rc::downgrade(&mount);
                let mut reveal = self
                    .inspector
                    .blend
                    .take()
                    .filter(|old| old.mount.ptr_eq(&mount) && old.placement == placement && old.rem == rem)
                    .map(|old| old.reveal)
                    .unwrap_or_default();
                // Use the exact renderer roster, including holes for disabled
                // siblings. The property body is a separate scroll container.
                let handle = reveal.mounted(&self.focus, &children, [placement.layout, placement.bounds]);
                Some(BlendList { mount, placement, rem, event: self.focus.stamp(), reveal, handle })
            }
            pub(crate) fn prepare_properties(&mut self, dock: &DockPlan, w: &mut Window, cx: &Context<Self>) {
                let previous = self.inspector.properties.take();
                let Some(mount) = self.inspector.active.layers() else { return };
                let Some(bound) = self.inspector.bound.as_ref().and_then(|f| f.panel(Panel::Layers)) else { return };
                let Some(placement) = self.placement(dock, w) else { return };
                if !mount.publication_live() || mount.stamp() != bound.stamp() {
                    return;
                }
                let mut scroll =
                    previous.filter(|p| p.matches(&mount, placement, w)).unwrap_or_else(|| PropertyScroll {
                        mount: Rc::downgrade(&mount),
                        placement,
                        viewport: w.viewport_size(),
                        scale: w.scale_factor(),
                        rem: w.rem_size(),
                        outer: ScrollHandle::new(),
                        target: None,
                        pending: None,
                    });
                // Only keyboard/assistive focus should move a partially
                // visible control. Do not shift a pointer's opacity track.
                let request = rows::native::property_measure_request(
                    &mount,
                    Some(bound),
                    &self.focus,
                    [placement.layout, placement.bounds],
                )
                .filter(|r| self.focus.binding(r.focus_id()).is_some_and(|b| b.focus_visible));
                scroll.pending = None;
                let target = request.map(|r| r.focus_id());
                if target != scroll.target
                    && let Some(request) = request
                    && let Some(handle) = bound.handle(request.focus_id())
                {
                    let read = Rc::new(PropertyRead { request, handle: handle.clone(), reading: Default::default() });
                    scroll.pending = Some(read.clone());
                    // Queued after sync_after_render. Prepaint records only.
                    cx.on_next_frame(w, move |studio, w, cx| studio.finish_property_read(read, w, cx));
                }
                scroll.target = target;
                self.inspector.properties = Some(scroll);
            }

            fn finish_property_read(&mut self, read: Rc<PropertyRead>, w: &Window, cx: &mut Context<Self>) {
                let Some(scroll) = self.inspector.properties.as_mut() else { return };
                if scroll.pending.take_if(|pending| Rc::ptr_eq(pending, &read)).is_none() {
                    return;
                }
                let Some(measured) = read.reading.finish() else { return };
                if measured.request != read.request
                    || self.selecting.is_some()
                    || w.captured_hitbox().is_some()
                    || !read.handle.is_rendered(w)
                    || !read.handle.is_focused(w)
                {
                    return;
                }
                let Some(dock) = self.dock_plan(w) else { return };
                let Some(placement) = self.placement(&dock, w) else { return };
                let Some(scroll) = self.inspector.properties.as_ref() else { return };
                let Some(mount) = self.inspector.active.layers() else { return };
                let Some(bound) = self.inspector.bound.as_ref().and_then(|f| f.panel(Panel::Layers)) else { return };
                let id = read.request.focus_id();
                let current = rows::native::property_measure_request(
                    &mount,
                    Some(bound),
                    &self.focus,
                    [placement.layout, placement.bounds],
                );
                let g = measured.geometry;
                if current != Some(read.request)
                    || !scroll.matches(&mount, placement, w)
                    || bound.handle(id) != Some(&read.handle)
                    || !self.focus.binding(id).is_some_and(|b| b.focus_visible)
                    || scroll.outer.children_count() != 1
                    || !scroll_unchanged(&scroll.outer, g.outer)
                {
                    return;
                }
                if let Some(inner) = g.inner {
                    let Some(list) = self.inspector.blend.as_ref() else { return };
                    if list.event != read.request.event_stamp()
                        || !list.mount.ptr_eq(&scroll.mount)
                        || !scroll_unchanged(&list.handle, inner)
                        || !rows::native::blend_reveal_roster(&mount, Some(bound), &self.focus).is_some_and(
                            |children| children.len() == list.handle.children_count() && children.contains(&Some(id)),
                        )
                    {
                        return;
                    }
                }
                let mut offset = scroll.outer.offset();
                if let Some(y) = studio_shell::property_scroll_y(
                    [g.viewport.top, g.viewport.height],
                    [g.target.top, g.target.height],
                    f32::from(offset.y),
                    f32::from(scroll.outer.max_offset().y),
                ) {
                    offset.y = px(y);
                    scroll.outer.set_offset(offset);
                    cx.notify();
                }
            }
            pub(crate) fn layer_rows(&self, cx: &Context<Self>) -> Option<AnyElement> {
                let LayerPort(port) = self.canvas.as_ref()?.host.layer_port()?;
                let Some(mount) = self.inspector.active.layers() else {
                    let p = port.borrow();
                    let status = p.layer_block.unwrap_or(if p.layers.pending() {
                        "Waiting for layers"
                    } else {
                        "Layers unavailable"
                    });
                    return Some(div().id("layers-status").role(Role::Status).child(status).into_any_element());
                };
                let bound = self.inspector.bound.as_ref()?.panel(Panel::Layers)?;
                let theme = self.settings.theme.tokens();
                let tokens = inspector::Tokens {
                    surface: theme.surface(SurfaceRole::Panel).hex(),
                    row: theme.surface(SurfaceRole::Chrome).hex(),
                    selected: theme.surface(SurfaceRole::Selected).hex(),
                    picked: theme.surface(SurfaceRole::Recessed).hex(),
                    ink: theme.text(TextRole::Primary).hex(),
                    muted: theme.text(TextRole::Secondary).hex(),
                    edge: theme.edge(EdgeRole::Control).hex(),
                    focus: theme.edge(EdgeRole::Focus).hex(),
                    button: theme.surface(SurfaceRole::Panel).hex(),
                };
                let dispatch: focus::Dispatch<Self> = Rc::new(Self::dispatch);
                let body = rows::native::rows(&mount, Some(bound), tokens, Self::access, &dispatch, cx)?;
                let stamp = mount.stamp();
                let validate: rows::native::ValidateLocal<Self> =
                    Rc::new(|studio, admission, window, cx| studio.admit_opacity(admission, window, cx));
                // Keep the exact publication that supplied the original
                // ticket, not a stamp sampled from a later visible layer.
                let deliver: rows::native::Deliver<Self> =
                    Rc::new(move |s, ticket, w, c| s.commit_property(stamp, ticket, w, c));
                let blend = self
                    .inspector
                    .blend
                    .as_ref()
                    .filter(|list| list.event == self.focus.stamp() && list.mount.ptr_eq(&Rc::downgrade(&mount)));
                let scroll =
                    self.inspector.properties.as_ref().filter(|scroll| scroll.mount.ptr_eq(&Rc::downgrade(&mount)));
                let Some(properties) = rows::native::properties_with_measurement(
                    &mount,
                    bound,
                    tokens,
                    None,
                    blend.map(|list| &list.handle),
                    scroll.and_then(PropertyScroll::route),
                    Self::access,
                    dispatch,
                    validate,
                    deliver,
                    cx,
                ) else {
                    return Some(body.into_any_element());
                };
                let properties = div()
                    .id("studio-layer-properties")
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .overflow_y_scroll()
                    .when_some(scroll, |body, state| body.track_scroll(&state.outer))
                    .child(properties);
                Some(
                    div()
                        .flex_1()
                        .min_w_0()
                        .min_h_0()
                        .flex()
                        .flex_col()
                        .child(body)
                        .child(properties)
                        .into_any_element(),
                )
            }
            pub(crate) fn cancel_lost_layer_gesture(&self, window: &Window) {
                if let Some(mount) = self.inspector.active.layers()
                    && (!window.is_visible()
                        || !window.is_window_active()
                        || window.has_active_prompt()
                        || self.focus.scope() != Scope::Workspace
                        || mount.opacity_id() != self.focus.focused())
                {
                    mount.cancel_gesture();
                }
            }
            fn commit_property(
                &mut self,
                stamp: PanelStamp,
                ticket: inspector::Ticket,
                w: &Window,
                cx: &mut Context<Self>,
            ) {
                let Some(mount) = self.inspector.active.layers().filter(|m| m.stamp() == stamp) else { return };
                let Some(LayerPort(port)) = self.canvas.as_ref().and_then(|l| l.host.layer_port()) else { return };
                if !mount.publication_live() || !self.layer_current(&port, w) {
                    port.borrow_mut().hide_layers();
                } else {
                    let mut p = port.borrow_mut();
                    match p.layers.edit(stamp, ticket, flat::Context::Ready) {
                        Ok(job) => p.queue_layer(job),
                        Err(_) => {
                            p.hide_layers();
                            self.message = Some("Layer property expired");
                        }
                    }
                }
                cx.notify();
            }

            fn admit_opacity(&mut self, admission: LocalAdmission, w: &Window, cx: &mut Context<Self>) -> bool {
                let Some(mount) = self.inspector.active.layers() else { return false };
                if mount.stamp() != admission.stamp()
                    || mount.opacity_id() != Some(admission.control())
                    || self
                        .inspector
                        .active
                        .validate_local(self.focus.stamp(), self.focus.scope(), self.focus.focused(), admission)
                        .is_err()
                {
                    return false;
                }
                let Some(LayerPort(port)) = self.canvas.as_ref().and_then(|l| l.host.layer_port()) else {
                    return false;
                };
                if !self.layer_current(&port, w) {
                    port.borrow_mut().hide_layers();
                    cx.notify();
                    return false;
                }
                true
            }

            pub(crate) fn opacity_key(
                &mut self,
                id: FocusId,
                event: &KeyDownEvent,
                w: &Window,
                cx: &mut Context<Self>,
            ) -> bool {
                let Some(mount) = self.inspector.active.layers().filter(|m| m.opacity_id() == Some(id)) else {
                    return false;
                };
                let Some(key) = studio_shell::opacity_key(
                    &event.keystroke.key,
                    event.keystroke.modifiers.modified(),
                    event.prefer_character_input,
                    event.is_held,
                ) else {
                    return true;
                };
                let Ok(Some(admission)) = self.inspector.active.local_after_route(
                    self.focus.stamp(),
                    self.focus.scope(),
                    self.focus.focused(),
                    id,
                ) else {
                    return true;
                };
                if !self.admit_opacity(admission, w, cx) {
                    return true;
                }
                let key = match key {
                    studio_shell::OpacityCommand::Decrease => rows::OpacityKey::Decrease,
                    studio_shell::OpacityCommand::Increase => rows::OpacityKey::Increase,
                    studio_shell::OpacityCommand::Minimum => rows::OpacityKey::Minimum,
                    studio_shell::OpacityCommand::Maximum => rows::OpacityKey::Maximum,
                };
                mount.cancel_gesture();
                if let Ok(ticket) = self.inspector.active.layer_opacity_key(
                    self.focus.stamp(),
                    self.focus.scope(),
                    self.focus.focused(),
                    admission,
                    key,
                ) {
                    self.commit_property(admission.stamp(), ticket, w, cx);
                }
                true
            }
            pub(crate) fn layer_activation(&mut self, id: FocusId, w: &Window, cx: &mut Context<Self>) -> bool {
                let Some(mount) = self.inspector.active.layers().filter(|m| m.stamp().owner == id.owner) else {
                    return false;
                };
                let Some(LayerPort(port)) = self.canvas.as_ref().and_then(|link| link.host.layer_port()) else {
                    return true;
                };
                if !self.layer_current(&port, w) {
                    port.borrow_mut().hide_layers();
                    cx.notify();
                    return true;
                }
                if let Ok(Some(panels::Routed::Layer(activated))) =
                    panels::native::route_activation(&mut self.inspector.active, &self.focus, HostIntent::Activate(id))
                    && activated.stamp == mount.stamp()
                    && let Ok(ticket) = activated.action.activate()
                {
                    let mut p = port.borrow_mut();
                    match p.layers.edit(activated.stamp, ticket, flat::Context::Ready) {
                        Ok(job) => p.queue_layer(job),
                        Err(_) => {
                            p.hide_layers();
                            self.message = Some("Layer control expired");
                        }
                    }
                }
                cx.notify();
                true
            }
        }

        // A successful Select can reaffirm the only current layer. The
        // document sequence alone cannot establish a change or a dirty edit.
        fn layer_feedback(outcome: flat::Outcome, old: Option<u64>, new: Option<u64>, dirty: bool) -> &'static str {
            if outcome != flat::Outcome::Applied {
                return "Layer change refused";
            }
            let changed = matches!((old, new), (Some(a), Some(b)) if a != b);
            match (changed, dirty) {
                (true, true) => "Active layer changed · unsaved",
                (true, false) => "Active layer changed",
                (false, true) => "Layer command complete · unsaved",
                (false, false) => "Layer command complete",
            }
        }

        #[test]
        fn layer_feedback_needs_observed_layer_ids_and_document_dirty_state() {
            use flat::Outcome::{Applied, Refused};
            assert_eq!(layer_feedback(Applied, Some(1), Some(2), true), "Active layer changed · unsaved");
            assert_eq!(layer_feedback(Applied, Some(1), Some(2), false), "Active layer changed");
            assert_eq!(layer_feedback(Applied, Some(1), Some(1), true), "Layer command complete · unsaved");
            for (old, new) in [(Some(1), Some(1)), (None, Some(2)), (Some(1), None), (None, None)] {
                assert_eq!(layer_feedback(Applied, old, new, false), "Layer command complete");
            }
            assert_eq!(layer_feedback(Refused(flat::Disabled::Stale), Some(1), Some(2), true), "Layer change refused");
        }

        impl Driver<'_> {
            async fn drive_layer(
                &mut self,
                port: &Rc<RefCell<Port>>,
                token: SessionToken,
                job: layer::Job,
            ) -> ResultOf<()> {
                let current = self.update(|s, w, _| s.layer_current(port, w))?;
                let ready = job.token() == token
                    && current
                    && port.borrow().layers.dispatch_ready(&job, flat::Context::Ready).is_ok();
                let (flight, command) = job.into_worker::<Request<Job>>();
                let edit_stamp = match &command {
                    Work::LayerAction(stamp, ..) => Some(*stamp),
                    _ => None,
                };
                let editing = edit_stamp.is_some();
                let terminal = if !ready {
                    layer::Terminal::Unstarted(Refusal::Cancelled)
                } else {
                    match self.transfer(Some(token), command).await {
                        Ok(Outcome::Ran(result)) => layer::Terminal::Matched(result),
                        Ok(Outcome::Returned(reason, _)) => layer::Terminal::Unstarted(reason),
                        Err(_) => layer::Terminal::Uncertain,
                    }
                };
                // Check the actual mounted renderer again at delivery. Revoking
                // the view does not undo an edit the worker already completed.
                let current = self.update(|s, w, _| s.layer_current(port, w))?;
                let (receipt, same_pane) = {
                    let mut p = port.borrow_mut();
                    if !current {
                        p.hide_layers();
                    }
                    // A valid renderer may now serve a different pane on this
                    // document. Capture the original flight before consuming it.
                    let same_pane = current && p.layers.flight_current(&flight);
                    let result = p.layers.complete(flight, terminal);
                    // Only the pane whose action bank was spent needs a new owner.
                    if editing && same_pane {
                        p.hide_layers();
                    }
                    (result, same_pane)
                };
                let mut applied = false;
                match receipt {
                    layer::Receipt::Action { stamp, outcome, current_mount } => {
                        let before = port
                            .borrow()
                            .observed
                            .as_ref()
                            .filter(|s| current_mount && Some(s.stamp) == edit_stamp)
                            .and_then(|s| s.current_layer.as_ref().map(|row| row.0));
                        self.observe(port, token).await?;
                        let feedback = {
                            let p = port.borrow();
                            let s = p
                                .observed
                                .as_ref()
                                .filter(|s| s.stamp == stamp)
                                .ok_or(Protocol("Layer readback changed"))?;
                            layer_feedback(outcome, before, s.current_layer.as_ref().map(|row| row.0), s.dirty)
                        };
                        applied = outcome == flat::Outcome::Applied;
                        self.update(|s, _, _| {
                            if let Some(link) = &s.canvas
                                && link.token == token
                                && !link.retired
                                && link.gate.may_measure()
                                && link.host.layer_port().is_some_and(|p| Rc::ptr_eq(port, &p.0))
                            {
                                s.message = Some(feedback);
                            }
                        })?;
                    }
                    layer::Receipt::NeedLayers | layer::Receipt::LayersReady | layer::Receipt::Revoked => {}
                    layer::Receipt::Unstarted(Refusal::Cancelled) => {}
                    layer::Receipt::Uncertain => return Err(Protocol("Layer result uncertain")),
                    layer::Receipt::ModelUnavailable => port.borrow_mut().layer_block = Some("3D layers unavailable"),
                    layer::Receipt::OwnerRefused(_) | layer::Receipt::Busy | layer::Receipt::Unstarted(_) => {
                        if editing {
                            self.observe(port, token).await?;
                            self.update(|s, _, _| s.message = Some("Layer change refused"))?;
                        } else if same_pane {
                            port.borrow_mut().layer_block = Some("Layer request refused");
                        }
                    }
                }
                self.update(|s, w, c| {
                    if applied {
                        s.request_frame(token, w, c);
                    }
                    c.notify();
                })
            }
        }

        use menrva_gpui_experiment::{
            document_worker::Ticket as WorkerTicket, paint_controls::study_view as study, paint_study_worker as reads,
            panel_chrome::PanelTokens, panel_focus_contribution::PanelStamp,
        };
        use studio_shell::StudyDock;

        #[derive(Clone, Copy, PartialEq, Eq)]
        struct StudySite {
            token: SessionToken,
            panels: StudyDock,
            layout: u64,
            geometry: u64,
            colors: PanelTokens,
        }

        #[derive(Clone, Copy, PartialEq, Eq)]
        struct StudyKey {
            site: StudySite,
            incarnation: NonZeroU64,
        }

        struct Study {
            key: StudyKey,
            pair: Option<Pair>,
        }

        struct Pair {
            entity: gpui::Entity<study::Presentation>,
            _subscriptions: [Subscription; 2],
        }

        // Short-lived borrows of the live inspector identity. Do not carry a
        // stage or a read across an await or retain a mutable mailbox borrow
        // during an entity callback.
        struct Reading {
            stage: Rc<PaintStage>,
            snapshot: Rc<Snapshot>,
            actions: Rc<RefCell<ActionView>>,
            focus: reads::Focus,
        }
        impl Reading {
            fn host<'a>(&'a self, viewport: &'a mut NativeViewport) -> study::Host<'a> {
                study::Host {
                    snapshot: &self.snapshot,
                    work: HostWork::Settled,
                    actions: &self.actions,
                    stage: &self.stage,
                    viewport,
                    focus: self.focus,
                }
            }
        }

        impl Studio {
            fn study_site(&self, dock: &DockPlan, w: &Window) -> Option<StudySite> {
                if self.focus.scope() != Scope::Workspace
                    || !w.is_window_active()
                    || !w.is_visible()
                    || w.has_active_prompt()
                    || self.services.busy()
                    || self.save.is_some()
                    || self.selecting.is_some()
                {
                    return None;
                }
                let panels = StudyDock::measured(dock.layout_plan(), self.nav.page())?;
                let link = self.canvas.as_ref()?;
                if link.gate.status() != Status::Connected
                    || link.retired
                    || link.stage.is_none()
                    || link.view.acknowledged().is_none()
                    || !link.host.commands_idle(link.token)
                {
                    return None;
                }
                let LayerPort(port) = link.host.layer_port()?;
                let p = port.borrow();
                if p.queued_layer.is_some() || p.layers.pending() || p.token != link.token {
                    return None;
                }
                Some(StudySite {
                    token: link.token,
                    panels,
                    layout: self.layout_generation,
                    geometry: self.geometry_generation,
                    colors: self.settings.theme.tokens().panel_tokens(),
                })
            }
            fn current_study(&self, key: StudyKey, w: &Window) -> bool {
                self.inspector.study.as_ref().is_some_and(|s| s.key == key)
                    && self.dock_plan(w).and_then(|d| self.study_site(&d, w)) == Some(key.site)
            }
            fn reading(&self, key: StudyKey) -> Option<Reading> {
                let link = self.canvas.as_ref()?;
                if link.token != key.site.token || !self.inspector.study.as_ref().is_some_and(|s| s.key == key) {
                    return None;
                }
                let LayerPort(port) = link.host.layer_port()?;
                let p = port.borrow();
                let snapshot = p.observed.clone()?;
                if p.token != link.token
                    || snapshot.stamp.token() != link.token
                    || snapshot.phase != Phase::Active
                    || snapshot.busy.queued != (0, 0)
                    || p.control.is_some()
                    || p.fault.is_some()
                {
                    return None;
                }
                // The reader validates the first reference against actual
                // material. No pixel is selected on the user's behalf.
                let focus = reads::Focus {
                    panel: if key.site.panels.inspector == Some(Panel::Brush) {
                        reads::Panel::Brush
                    } else {
                        reads::Panel::Colour
                    },
                    reference_index: 0,
                    chosen_pixel: None,
                };
                Some(Reading { stage: link.stage.clone()?, snapshot, actions: p.actions.clone(), focus })
            }
            fn pair(&self, key: StudyKey) -> Option<gpui::Entity<study::Presentation>> {
                let current = self.inspector.study.as_ref().filter(|s| s.key == key)?;
                Some(current.pair.as_ref()?.entity.clone())
            }
            pub(crate) fn end_study(&mut self, cx: &mut Context<Self>) {
                self.inspector.rows.get_mut().clear();
                self.inspector.mounted_study = None;
                let Some(current) = self.inspector.study.take() else { return };
                if let Some(LayerPort(port)) = self.canvas.as_ref().and_then(|l| l.host.layer_port()) {
                    let mut p = port.borrow_mut();
                    if p.study == Some(current.key) {
                        p.study = None;
                    }
                }
                if let Some(pair) = current.pair {
                    drop(pair._subscriptions);
                    pair.entity.update(cx, |v, c| v.close(c));
                }
            }
            fn refuse_study(&mut self, key: StudyKey, cx: &mut Context<Self>) {
                if self.inspector.study.as_ref().is_some_and(|s| s.key == key) {
                    self.end_study(cx);
                    self.inspector.refused = Some(key.site);
                    cx.notify();
                }
            }
            fn request_study(&self, key: StudyKey) {
                if let Some(LayerPort(port)) = self.canvas.as_ref().and_then(|l| l.host.layer_port()) {
                    let mut p = port.borrow_mut();
                    if p.token == key.site.token && p.control.is_none() && p.fault.is_none() && p.study.is_none() {
                        p.study = Some(key);
                        p.signal();
                    }
                }
            }
            fn sync_study(&mut self, dock: &DockPlan, w: &Window, cx: &mut Context<Self>) -> Option<StudyKey> {
                let visible = self.study_site(dock, w);
                if self.inspector.refused != visible {
                    self.inspector.refused = None;
                }
                if self.inspector.study.as_ref().map(|s| s.key.site) != visible {
                    self.end_study(cx);
                }
                let site = visible?;
                if self.inspector.refused.is_some() {
                    return None;
                }
                if let Some(current) = &self.inspector.study {
                    return Some(current.key);
                }
                self.epoch = self.epoch.checked_add(1)?;
                let key = StudyKey { site, incarnation: self.epoch };
                self.inspector.study = Some(Study { key, pair: None });
                self.request_study(key);
                Some(key)
            }
            // A failed device check in Host::check detaches the viewport.
            // Keep ordinary study refusals local, but revoke canvas admission
            // immediately if preparing the request lost its renderer.
            fn checked_study<T>(link: &mut Connection, result: Result<T, study::Error>) -> Option<T> {
                match result {
                    Ok(value) => Some(value),
                    Err(study::Error::Study(_)) => None,
                    Err(study::Error::View(_)) => {
                        link.fault("Study renderer lost");
                        None
                    }
                }
            }

            fn study_request(&mut self, key: StudyKey, w: &Window, cx: &mut Context<Self>) -> Option<study::Outgoing> {
                if !self.current_study(key, w) {
                    return None;
                }
                let reading = self.reading(key)?;
                if let Some(entity) = self.pair(key) {
                    let link = self.canvas.as_mut()?;
                    let next = entity.update(cx, |v, c| v.next(reading.host(&mut link.view), c));
                    return Self::checked_study(link, next).flatten();
                }
                let link = self.canvas.as_mut()?;
                let witness = match reading.stage.publication_binding(&mut link.view) {
                    Ok(witness) => witness,
                    Err(_) => {
                        link.fault("Study renderer unavailable");
                        return None;
                    }
                };
                let opening = study::Presentation::open(reading.host(&mut link.view), witness, key.site.colors);
                let (presentation, outgoing) = Self::checked_study(link, opening)?;
                let entity = cx.new(|_| presentation);
                let redraw = cx.observe(&entity, move |s, source, c| {
                    if s.pair(key).as_ref() == Some(&source) {
                        c.notify();
                    }
                });
                let event = cx.subscribe(&entity, move |s, source, ready: &study::Ready, c| {
                    if s.pair(key).as_ref() != Some(&source) {
                        return;
                    }
                    match ready {
                        study::Ready::Work => s.request_study(key),
                        study::Ready::Closed => s.refuse_study(key, c),
                    }
                    c.notify();
                });
                self.inspector.study.as_mut()?.pair = Some(Pair { entity, _subscriptions: [redraw, event] });
                cx.notify();
                Some(outgoing)
            }
            fn publish_study(
                &mut self,
                key: StudyKey,
                worker: &mut Worker<Job>,
                ticket: WorkerTicket,
                reply: reads::Reply,
                w: &Window,
                cx: &mut Context<Self>,
            ) -> bool {
                if !self.current_study(key, w) {
                    return false;
                }
                let (Some(entity), Some(reading)) = (self.pair(key), self.reading(key)) else { return false };
                let Some(link) = self.canvas.as_mut() else { return false };
                // The original worker ticket is consumed on this turn. No
                // command, frame, or detached publication can intervene.
                match worker.publish_for_stage(ticket, &reading.stage, &mut link.view, |viewport| {
                    entity.update(cx, |v, c| v.accept(reading.host(viewport), reply, c))
                }) {
                    Ok(Some(Ok(()))) => true,
                    Err(_) | Ok(Some(Err(study::Error::View(_)))) => {
                        link.fault("Study renderer lost");
                        false
                    }
                    _ => false,
                }
            }
        }

        impl Driver<'_> {
            async fn drive_study(
                &mut self,
                port: &Rc<RefCell<Port>>,
                token: SessionToken,
                key: StudyKey,
            ) -> ResultOf<()> {
                if key.site.token != token || !self.update(|s, w, _| s.current_study(key, w))? {
                    return self.update(|s, _, c| s.refuse_study(key, c));
                }
                // Always acquire the actual active snapshot before preparing a
                // request. Cover, close and replacement can run while waiting.
                self.observe(port, token).await?;
                let next = self.update(|s, w, c| s.study_request(key, w, c))?;
                let Some(command) = next.filter(|o| o.token() == token).and_then(|o| o.command::<Request<Job>>().ok())
                else {
                    return self.update(|s, _, c| s.refuse_study(key, c));
                };
                let ticket = self.worker.ticket();
                let reply = match self.transfer(Some(token), command).await? {
                    Outcome::Ran(Ok(Event::PaintStudy(reply))) => reply,
                    Outcome::Returned(..) | Outcome::Ran(Err(_)) => {
                        return self.update(|s, _, c| s.refuse_study(key, c));
                    }
                    _ => return Err(Protocol("Unexpected study receipt")),
                };
                let worker = &mut *self.worker;
                self.ui
                    .update_in(self.cx, |s, w, c| {
                        if !s.publish_study(key, worker, ticket, *reply, w, c) {
                            s.refuse_study(key, c);
                        }
                        c.notify();
                    })
                    .map_err(|_| Protocol("Window was released"))
            }
        }

        struct Bridge {
            port: Rc<RefCell<Port>>,
            input: NativeInput,
        }

        // There is no synchronous mutation acknowledgement for a queued
        // operation. Only the renderer and reviewed leave are admitted here.
        impl palette::Host<SessionToken> for Bridge {
            fn context(&self, token: SessionToken) -> palette::Context {
                let port = self.port.borrow();
                let Some(s) = port.observed.as_ref().filter(|s| s.stamp.token() == token && port.token == token) else {
                    return palette::Context::default();
                };
                palette::Context { can_undo: s.can_undo, can_redo: s.can_redo, ..Default::default() }
            }
            fn supports(&self, _: SessionToken, _: palette::Target) -> bool {
                false
            }
            fn invoke(&mut self, _: SessionToken, _: palette::Target) -> palette::Receipt {
                palette::Receipt::Refused
            }
        }
        impl ToolbarHost<SessionToken> for Bridge {}
        impl Host for Bridge {
            fn layer_port(&self) -> Option<LayerPort> {
                Some(LayerPort(self.port.clone()))
            }
            // No plugin or keyboard capture owner is installed here. No
            // operation can edit the observed document outside this worker.
            fn commands_idle(&self, token: SessionToken) -> bool {
                let port = self.port.borrow();
                let Some(s) = port.observed.as_ref() else { return false };
                let busy = &s.busy;
                port.token == token
                    && s.stamp.token() == token
                    && s.phase == Phase::Active
                    && self.input.count() == 0
                    && port.control.is_none()
                    && port.fault.is_none()
                    && busy.queued.0 == 0
                    && busy.returned_actions == 0
                    && !busy.input_unsettled
                    && !busy.editor_open
                    && busy.export_stage.is_empty()
                    && busy.canvas_error.is_none()
            }
            fn input(&mut self) -> &mut NativeInput {
                &mut self.input
            }
            fn interrupted(&mut self, _: SessionToken, cancel: super::Command, barrier: bool) {
                // A frame-only fixture has no physical event reader.
                if !barrier || !matches!(cancel, super::Command::CancelAll) {
                    let mut port = self.port.borrow_mut();
                    port.fault = Some("Unexpected fixture contact");
                    port.signal();
                }
            }
            fn toolbar(&self, _: SessionToken) -> toolbar::Admission {
                toolbar::Admission { expected: None, observed: None, ready: false }
            }
            fn submit(&mut self, job: Job) -> Option<Delivery> {
                let mut port = self.port.borrow_mut();
                if port.available() {
                    return Some(job.cancel(SourceError::NoDraw));
                }
                port.draw = Some(job);
                port.signal();
                None
            }
            fn wake(&mut self, token: SessionToken, due: Option<Instant>) {
                let mut port = self.port.borrow_mut();
                if port.wake.replace(token, due) {
                    port.signal();
                }
            }
            fn retire(&mut self, token: SessionToken, after: AfterCancel) {
                self.port.borrow_mut().control(token, Control::Retire(after));
            }
            fn resume(&mut self, stamp: Stamp) {
                self.port.borrow_mut().control(stamp.token(), Control::Resume(stamp));
            }
            fn commit_close(&mut self, stamp: Stamp, leave: Leave) {
                self.port.borrow_mut().control(stamp.token(), Control::Commit(stamp, leave));
            }
            fn panel(&self, _: Panel) -> Option<Rc<dyn MountedPanel>> {
                None
            }
        }

        #[derive(Debug)]
        enum Fault {
            FailedBindClose,
            Owner(Error),
            Protocol(&'static str),
        }
        impl From<Error> for Fault {
            fn from(e: Error) -> Self {
                Self::Owner(e)
            }
        }
        use Fault::Protocol;
        type ResultOf<T> = Result<T, Fault>;

        struct Driver<'a> {
            worker: &'a mut Worker<Job>,
            actions: Rc<RefCell<ActionView>>,
            pool: StagingPool,
            retired: Option<runtime::Retired>,
            attached: bool,
            ui: WeakEntity<Studio>,
            cx: &'a mut AsyncWindowContext,
        }

        impl Driver<'_> {
            fn update<T>(
                &mut self,
                f: impl FnOnce(&mut Studio, &mut Window, &mut Context<Studio>) -> T,
            ) -> ResultOf<T> {
                self.ui.update_in(self.cx, f).map_err(|_| Protocol("Window was released"))
            }

            // A bounded poll runs only with one outstanding worker receipt.
            // It also progresses behind a hidden or closing window.
            async fn transfer(
                &mut self,
                origin: Option<SessionToken>,
                command: Command,
            ) -> ResultOf<Outcome<Command, Result<Reply, Error>>> {
                let ticket = self.worker.ticket();
                if ticket.generation() != origin {
                    return Err(Protocol("Stale worker token"));
                }
                if let Err((reason, command)) = self.worker.submit(ticket, command) {
                    return Ok(Outcome::Returned(reason, command));
                }
                let mut wait = Wait::default();
                loop {
                    let reply = self.worker.poll();
                    wait.report(&self.ui, self.cx, matches!(&reply, Ok(None)));
                    match reply.map_err(|_| Protocol("Worker lost its receipt"))? {
                        None => self.cx.background_executor().timer(CHECK).await,
                        Some(reply) if reply.ticket != ticket || reply.current != self.worker.ticket().generation() => {
                            return Err(Protocol("Wrong worker receipt"));
                        }
                        Some(reply) => return Ok(reply.outcome),
                    }
                }
            }

            // Ordinary commands keep their frame-refusal mapping. Typed
            // controllers can instead redeem the original terminal outcome.
            async fn issue(&mut self, origin: Option<SessionToken>, command: Command) -> ResultOf<Reply> {
                match self.transfer(origin, command).await? {
                    Outcome::Returned(reason, command) => Self::unstarted(command, Refused::Queue(reason)),
                    Outcome::Ran(Ok(Event::FrameRefused { reason, job })) => {
                        Ok(Event::Frame(job.refuse(Refused::Owner(reason))))
                    }
                    Outcome::Ran(result) => result.map_err(Fault::Owner),
                }
            }

            fn unstarted(command: Command, reason: Refused) -> ResultOf<Reply> {
                if let Work::Frame(request) = command {
                    Ok(Event::Frame(request.refuse(reason)))
                } else {
                    Err(Protocol("Worker refused the transition"))
                }
            }
            async fn stop(&mut self) -> ResultOf<()> {
                if !matches!(self.issue(None, Work::Stop).await?, Event::Stopped) {
                    return Err(Protocol("Worker did not stop"));
                }
                let mut wait = Wait::default();
                loop {
                    let joined = self.worker.try_join();
                    wait.report(&self.ui, self.cx, matches!(&joined, Ok(false)));
                    if joined.map_err(|_| Protocol("Worker join failed"))? {
                        return Ok(());
                    }
                    self.cx.background_executor().timer(CHECK).await;
                }
            }

            // A sleeping connection has no polling timer. A newer deadline,
            // a submitted frame or an intercepted close wakes this same task.
            async fn wait(&self, port: &RefCell<Port>, token: SessionToken) -> ResultOf<Signal> {
                loop {
                    let due = {
                        let mut p = port.borrow_mut();
                        if token != p.token {
                            return Err(Protocol("Stale connection"));
                        }
                        if let Some(reason) = p.fault {
                            return Err(Protocol(reason));
                        }
                        if let Some(job) = p.queued_layer.take() {
                            return Ok(Signal::Layer(job));
                        }
                        if let Some(job) = p.draw.take() {
                            return Ok(Signal::Frame(job));
                        }
                        if let Some(command) = p.control.take() {
                            return Ok(Signal::Control(command));
                        }
                        if let Some(key) = p.study.take() {
                            return Ok(Signal::Study(key));
                        }
                        if p.wake.take(token, Instant::now(), false) {
                            return Ok(Signal::Wake);
                        }
                        p.wake.deadline()
                    };
                    let mut timer = std::pin::pin!(async {
                        if let Some(when) = due {
                            self.cx.background_executor().timer(when.saturating_duration_since(Instant::now())).await;
                        } else {
                            pending::<()>().await;
                        }
                    });
                    poll_fn(|cx| {
                        let mut p = port.borrow_mut();
                        if p.available()
                            || p.queued_layer.is_some()
                            || p.study.is_some()
                            || due != p.wake.deadline()
                            || timer.as_mut().poll(cx).is_ready()
                        {
                            Poll::Ready(())
                        } else {
                            p.waiter = Some(cx.waker().clone());
                            Poll::Pending
                        }
                    })
                    .await;
                    port.borrow_mut().waiter = None;
                }
            }
            async fn retire(&mut self, token: SessionToken, clock: Instant) -> ResultOf<Stamp> {
                let mut next = Work::BeginRetirement;
                loop {
                    next = match self.issue(Some(token), next).await {
                        Ok(Event::Draining) => Work::Advance,
                        Ok(Event::Progress(Progress::Executed | Progress::ActionsPending)) => {
                            Work::Drain { budget: 16 }
                        }
                        Ok(Event::Drained { blocked: Some(block), .. }) => {
                            self.update(|s, w, c| s.action_status(token, Some(block), w, c))?;
                            return Err(Protocol("Retirement blocked by a returned action"));
                        }
                        Ok(Event::Drained { drain, .. }) => {
                            // The old presentation is retiring. Only inspect the
                            // receipt, never mark a retired frame as current.
                            if drain.applied > 0
                                && self.actions.borrow().snapshot(token).is_some_and(|s| s.token != token)
                            {
                                return Err(Protocol("Foreign action receipt"));
                            }
                            match drain.stop {
                                Stop::Budget => Work::Drain { budget: 16 },
                                Stop::Empty => Work::Advance,
                                _ => return Err(Protocol("Retirement action refused")),
                            }
                        }
                        Ok(Event::Progress(Progress::AwaitingQuiescence)) => Work::FinishRetirement,
                        Err(Fault::Owner(Error::Dispatch(Reject::Busy))) => {
                            self.cx.background_executor().timer(CHECK).await;
                            Work::Deadline
                        }
                        Ok(Event::Deadline(None)) => Work::FinishRetirement,
                        Ok(Event::Deadline(Some(due))) if due.is_finite() && due >= 0. => {
                            let wait = Duration::try_from_secs_f64(due / 1000.)
                                .map_err(|_| Protocol("Invalid input deadline"))?;
                            self.cx.background_executor().timer(wait.saturating_sub(clock.elapsed()).max(CHECK)).await;
                            Work::PollCancel { now_ms: clock.elapsed().as_secs_f64() * 1000. }
                        }
                        Ok(Event::Reviewing(stamp)) if stamp.token() == token => return Ok(stamp),
                        Err(error) => return Err(error),
                        _ => return Err(Protocol("Unexpected retirement receipt")),
                    };
                }
            }

            async fn observe(&mut self, port: &RefCell<Port>, token: SessionToken) -> ResultOf<()> {
                let Event::Snapshot(snapshot) = self.issue(Some(token), Work::Snapshot).await? else {
                    return Err(Protocol("Missing document receipt"));
                };
                if snapshot.stamp.token() != token || snapshot.phase != Phase::Active || port.borrow().token != token {
                    return Err(Protocol("Stale document receipt"));
                }
                port.borrow_mut().observed = Some(Rc::from(snapshot));
                Ok(())
            }

            // Revalidate both before asking the worker to restore and
            // after its reply. A weak session may outlive a fatal viewport.
            fn restoring<'s>(
                s: &'s mut Studio,
                stamp: Stamp,
                session: &Weak<CanvasSession>,
            ) -> ResultOf<Option<&'s mut Connection>> {
                let link = s
                    .canvas
                    .as_mut()
                    .filter(|l| {
                        l.token == stamp.token()
                            && l.retired
                            && l.gate.closing()
                            && l.gate.can_detach()
                            && l.review.is_some_and(|(review, _)| review == stamp)
                            && l.permission.is_none()
                            && l.prompt.is_none()
                            && l.session.as_ref().is_some_and(|old| old.ptr_eq(session))
                    })
                    .ok_or(Protocol("Expired viewport restore"))?;
                if !link.gate.can_restore() {
                    // The old presentation was detached at precommit. Keep
                    // it detached and let the next review start from scratch.
                    link.retired = false;
                    return Ok(None);
                }
                Ok(Some(link))
            }

            async fn resume(&mut self, port: &RefCell<Port>, stamp: Stamp) -> ResultOf<SessionToken> {
                let previous = stamp.token();
                // Transfer the one old stage only across an ordinary resume.
                // A precommit detach has already revoked its generation.
                let previous_stage = self
                    .update(|s, _, _| s.canvas.as_mut().filter(|l| l.token == previous).and_then(|l| l.stage.take()))?;
                let Event::Resumed { next, source } = self.issue(Some(previous), Work::Resume(stamp)).await? else {
                    return Err(Protocol("Expected a resume receipt"));
                };
                if previous == next || self.worker.ticket().generation() != Some(next) {
                    return Err(Protocol("Invalid resume token"));
                }
                let mut stage = None;
                if let Some(retired) = self.retired.take() {
                    if self.update(|s, _, _| Self::restoring(s, stamp, &source).map(|link| link.is_some()))?? {
                        let restored = self.issue(Some(next), Work::Frame(retired.restore(next))).await?;
                        stage = Self::bound_stage(&restored);
                        let Event::Frame(Receipt::Bound { token, session, binding }) = restored else {
                            return Err(Protocol("Viewport restore failed"));
                        };
                        if token != next || !session.ptr_eq(&source) {
                            return Err(Protocol("Foreign viewport restore"));
                        }
                        self.update(move |s, _, _| {
                            let Some(link) = Self::restoring(s, stamp, &session)? else {
                                return Ok(());
                            };
                            link.view.attach(Some(*binding)).map_err(|_| Protocol("Cannot restore the viewport"))?;
                            link.retired = false;
                            Ok::<_, Fault>(())
                        })??;
                    }
                } else if let Some(old) = previous_stage {
                    stage = Rc::try_unwrap(old).ok().and_then(|old| old.resumed(previous, next, &source));
                }
                // A failed device bind never attached an action source. Such
                // a connection can only cancel a close and stay stopped.
                if self.attached && !self.actions.borrow_mut().resumed(previous, next, &source) {
                    return Err(Protocol("Action owner rejected the resumed identity"));
                }
                *port.borrow_mut() = Port::new(next, &self.actions);
                if self.attached {
                    self.observe(port, next).await?;
                }
                self.update(|s, w, c| {
                    if !s.resumed(previous, next, &source, w, c) {
                        return Err(Protocol("Unexpected resume source"));
                    }
                    if let Some(link) =
                        s.canvas.as_mut().filter(|l| l.token == next && !matches!(l.gate.status(), Status::Fatal(_)))
                    {
                        link.stage = stage.map(Rc::new);
                    }
                    Ok::<_, Fault>(())
                })??;
                Ok(next)
            }

            fn bound_stage(reply: &Reply) -> Option<PaintStage> {
                let Event::Frame(receipt) = reply else { return None };
                PaintStage::bound(receipt)
            }

            async fn drive(
                &mut self,
                view: NativeViewport,
                input: NativeInput,
                start: ResultOf<Begin>,
            ) -> ResultOf<()> {
                let clock = Instant::now();
                let opened = match start {
                    Ok(Begin::New { width, height }) => {
                        match self.issue(None, Work::Open(Start::New { width, height })).await {
                            Ok(Event::Opened(token)) => Ok(token),
                            Ok(_) => Err(Protocol("Expected a new document")),
                            Err(error) => Err(error),
                        }
                    }
                    Ok(Begin::Opened(token)) => Ok(token),
                    Err(error) => Err(error),
                };
                let mut token = match opened {
                    Ok(token) => token,
                    Err(error) => {
                        if self.worker.ticket().generation().is_none() {
                            self.stop().await?;
                        }
                        return Err(error);
                    }
                };
                let port = Rc::new(RefCell::new(Port::new(token, &self.actions)));
                let host = Box::new(Bridge { port: Rc::clone(&port), input });
                let mut link = Connection::prepared(host, token, view);
                let binding = self.issue(Some(token), Work::Frame(Request::bind(token))).await?;
                let stage = Self::bound_stage(&binding);
                match binding {
                    Event::Frame(Receipt::Bound { token: t, session, binding }) if t == token => {
                        // This host has no qualified physical reader yet. Keep the
                        // brush cursor explicitly disabled, never guess proximity.
                        if !self.actions.borrow_mut().attach(token, &session, CursorPolicy::Hidden) {
                            return Err(Protocol("Action owner rejected the renderer identity"));
                        }
                        self.attached = true;
                        link.session = Some(session);
                        if let Err(error) = link.view.attach(Some(*binding)) {
                            eprintln!("Menrva GPUI document attach failed: {error:?}");
                            link.fault("Cannot attach this viewport");
                        } else {
                            link.stage = stage.map(Rc::new);
                        }
                    }
                    Event::Frame(Receipt::BindFailed { token: t, error }) if t == token => {
                        eprintln!("Menrva GPUI document device failed: {error:?}");
                        link.fault("Could not initialize the canvas device");
                    }
                    Event::Frame(Receipt::Unstarted { token: t, reason, cancelled: None }) if t == token => {
                        eprintln!("Menrva GPUI document bind refused: {reason:?}");
                        link.fault("The owner refused the canvas device");
                    }
                    _ => return Err(Protocol("Wrong viewport binding receipt")),
                }
                if self.attached {
                    self.observe(&port, token).await?;
                }
                self.update(move |s, w, c| {
                    s.document_status = None;
                    s.connect(Box::new(link), w, c).map_err(|_| Protocol("Window already owns a document"))?;
                    s.message = Some("Unsaved · painting and saving unavailable");
                    if std::mem::take(&mut s.close_when_ready) {
                        s.close(c);
                    }
                    Ok::<_, Fault>(())
                })??;
                loop {
                    match self.wait(&port, token).await? {
                        Signal::Layer(job) => self.drive_layer(&port, token, job).await?,
                        Signal::Study(key) => self.drive_study(&port, token, key).await?,
                        Signal::Wake => self.update(|s, w, c| s.request_frame(token, w, c))?,
                        Signal::Frame(job) => {
                            port.borrow_mut().wake.replace(token, None);
                            let result = self.issue(Some(token), Work::Frame(Request::draw(token, job))).await?;
                            match result {
                                Event::Frame(Receipt::Finished { token: t, delivery }) if t == token => {
                                    self.update(|s, w, c| s.finish(delivery, w, c))?
                                }
                                Event::Frame(Receipt::Unstarted { token: t, reason, cancelled: Some(delivery) })
                                    if t == token =>
                                {
                                    eprintln!("Menrva GPUI frame refused: {reason:?}");
                                    self.update(|s, w, c| {
                                        s.finish(delivery, w, c);
                                        s.fatal(token, "Frame refused by the document owner", w, c);
                                    })?;
                                }
                                _ => return Err(Protocol("Wrong frame receipt")),
                            }
                        }
                        Signal::Control(Control::Retire(after)) => {
                            let stamp = self.retire(token, clock).await?;
                            if after == AfterCancel::ResumeSameSession {
                                token = self.resume(&port, stamp).await?;
                                continue;
                            }
                            let Event::Snapshot(review) = self.issue(Some(token), Work::Snapshot).await? else {
                                return Err(Protocol("No closing snapshot"));
                            };
                            if review.stamp != stamp {
                                return Err(Protocol("Closing snapshot changed"));
                            }
                            // This new document has no file binding or successful save.
                            let document = Document::Canvas { session: token, edits: stamp.edits(), saved: None };
                            if !self.update(|s, w, c| s.review_close(&review, document, w, c))? {
                                return Err(Protocol("Close review not admitted"));
                            }
                        }
                        Signal::Control(Control::Resume(stamp)) => token = self.resume(&port, stamp).await?,
                        Signal::Control(Control::Commit(stamp, leave)) => {
                            // The foreground has consumed every job. Release the
                            // presentation lease before declaring settled work.
                            let pool = self.pool.clone();
                            let retired = self.update(|s, _, _| {
                                let link = s
                                    .canvas
                                    .as_mut()
                                    .filter(|l| {
                                        l.token == token && l.gate.can_detach() && l.gate.closing() && !l.retired
                                    })
                                    .ok_or(Protocol("Stale viewport retirement"))?;
                                let (review, document) = link.review.ok_or(Protocol("Missing review"))?;
                                if review != stamp
                                    || !link.permission.as_ref().is_some_and(|p| p.check(&document).is_ok())
                                {
                                    return Err(Protocol("Expired close review"));
                                }
                                let Some(session) = &link.session else {
                                    return if matches!(link.gate.status(), Status::Fatal(_)) {
                                        Ok(None)
                                    } else {
                                        Err(Protocol("Missing renderer identity"))
                                    };
                                };
                                link.stage = None;
                                let receipt = runtime::retire_presentation(&mut link.view, &pool, token, session)
                                    .map_err(|_| Protocol("Viewport retirement incomplete"))?;
                                link.retired = true;
                                Ok(Some(receipt))
                            })??;
                            self.retired = retired;
                            let work = match &self.retired {
                                Some(receipt) => receipt.work(self.worker),
                                // A failed bind has no renderer source or restoration
                                // receipt. Still check this worker and the exact pool.
                                None if !self.attached
                                    && self.worker.ticket().generation() == Some(token)
                                    && self.worker.pending() == 0
                                    && self.pool.in_use()
                                        == (menrva_gpui_experiment::staging::InUse { frames: 0, bytes: 0 }) =>
                                {
                                    HostWork::Settled
                                }
                                None => HostWork::Outstanding,
                            };
                            if work != HostWork::Settled {
                                return Err(Protocol("Document resources still outstanding"));
                            }
                            let result = self.issue(Some(token), Work::Commit(stamp, leave, Next::Close, work)).await;
                            match result {
                                Ok(Event::Committed { stamp: accepted, next: None }) if accepted == stamp => {
                                    self.retired = None;
                                    self.stop().await?;
                                    if !self
                                        .update(|s, w, c| s.close_result(stamp, Ok(None), Barrier::Drained, w, c))?
                                    {
                                        return Err(Protocol("Close receipt expired"));
                                    }
                                    return Ok(());
                                }
                                Err(Fault::Owner(error)) => {
                                    // A failed bind with a persistent core canvas error
                                    // cannot become editable by resuming its old token.
                                    // Keep the owner and ask again. Neither the prior
                                    // discard nor a long wait authorizes abandonment.
                                    if !self.attached && matches!(&error, Error::Busy) {
                                        let Event::Snapshot(fresh) = self.issue(Some(token), Work::Snapshot).await?
                                        else {
                                            return Err(Protocol("Missing refused-close review"));
                                        };
                                        let stopped = self.update(|s, _, _| {
                                            s.canvas.as_ref().is_some_and(|link| {
                                                link.token == token
                                                    && link.session.is_none()
                                                    && link.gate.closing()
                                                    && matches!(link.gate.status(), Status::Fatal(_))
                                                    && link.review.is_some_and(|(review, document)| {
                                                        review == stamp
                                                            && link
                                                                .permission
                                                                .as_ref()
                                                                .is_some_and(|p| p.check(&document).is_ok())
                                                    })
                                            })
                                        })?;
                                        if studio_shell::failed_bind_review(
                                            stamp,
                                            (fresh.phase == Phase::Reviewing).then_some(fresh.stamp),
                                            fresh.busy.canvas_error.is_some(),
                                            stopped,
                                        ) {
                                            return Err(Fault::FailedBindClose);
                                        }
                                    }
                                    if !self
                                        .update(|s, w, c| s.close_result(stamp, Err(error), Barrier::Pending, w, c))?
                                    {
                                        return Err(Protocol("Close refusal lost its owner"));
                                    }
                                }
                                Err(error) => return Err(error),
                                _ => return Err(Protocol("Unexpected close result")),
                            }
                        }
                    }
                }
            }
        }

        impl Studio {
            fn open_failed(&mut self, reason: &'static str, window: &mut Window, cx: &mut Context<Self>) {
                self.document_task = None;
                self.document_status = None;
                self.message = Some(reason);
                if std::mem::take(&mut self.close_when_ready) {
                    self.close_window(window, cx);
                }
                cx.notify();
            }

            pub(crate) fn start_document(&mut self, setup: Setup, window: &mut Window, cx: &mut Context<Self>) {
                self.document_status = Some(Status::Starting);
                let pool = StagingPool::new(2, 128 * 1024 * 1024);
                self.document_task = Some(cx.spawn_in(window, async move |ui, app| {
                    let run = async {
                        let view = NativeViewport::new().map_err(|_| Protocol("Viewport unavailable"))?;
                        let input =
                            NativeInput::new(Route::NativeOnly).map_err(|_| Protocol("Input admission unavailable"))?;
                        let (config, start) = match setup {
                            Setup::Fixture(config) => {
                                (config, Launch::New { width: developer::WIDTH, height: developer::HEIGHT })
                            }
                            Setup::Selected { folder, pin, epoch } => {
                                // The sole retained document task now owns this
                                // launch. No picker task can create a store.
                                let current = |s: &Self| {
                                    s.epoch == epoch
                                        && s.status() == Status::Starting
                                        && s.canvas.is_none()
                                        && s.selecting.is_none()
                                        && s.lost.is_none()
                                        && s.nav.page() == Page::Work
                                        && s.focus.scope() == Scope::Workspace
                                };
                                if !ui.update_in(app, |s, _, _| current(s)).unwrap_or(false) {
                                    return Err(Protocol("Session launch expired"));
                                }
                                let (config, fresh, pin) = app
                                    .background_executor()
                                    .spawn(async move {
                                        let reserved = match &pin {
                                            Some(source) => {
                                                source.reserve_session(Document::Gallery(epoch.get()), folder)
                                            }
                                            None => folder.reserve(),
                                        };
                                        reserved.map(|(path, paths)| (configuration(paths), path, pin))
                                    })
                                    .await
                                    .map_err(Protocol)?;
                                ui.update_in(app, |s, _, c| {
                                    if !current(s) {
                                        return Err(Protocol("Session launch expired"));
                                    }
                                    s.set_gallery(None, c);
                                    Ok(())
                                })
                                .map_err(|_| Protocol("Window was released"))??;
                                let start = match pin {
                                    Some(pin) => Launch::Package { pin, fresh, epoch },
                                    None => Launch::New { width: 1024, height: 768 },
                                };
                                (config, start)
                            }
                        };
                        let (factory, actions) = studio_action_host::channel();
                        let renderer_pool = pool.clone();
                        let store = Arc::clone(&config.store);
                        let worker = Worker::<Job>::spawn(config, move || {
                            runtime::Renderer::<_, Job, _>::new(
                                factory.host(),
                                Gpu::headless,
                                LIMITS,
                                renderer_pool.clone(),
                            )
                        })
                        .map_err(|_| Protocol("Document worker unavailable"))?;
                        let mut owner = Owner { bridge: HostBridge::new(worker), source: None };
                        let begin = owner.begin(start, store, &ui, app).await;
                        let result = match owner.bridge.idle_worker() {
                            Ok(worker) => {
                                Driver {
                                    worker,
                                    actions: Rc::new(RefCell::new(actions)),
                                    pool,
                                    retired: None,
                                    attached: false,
                                    ui: ui.clone(),
                                    cx: app,
                                }
                                .drive(view, input, begin)
                                .await
                            }
                            Err(_) => Err(Protocol("Unresolved import owner")),
                        };
                        if let Err(error) = result {
                            eprintln!("Menrva GPUI driver stopped: {error:?}");
                            let failed_bind = matches!(&error, Fault::FailedBindClose);
                            let reason = match error {
                                Fault::FailedBindClose => "Canvas close refused",
                                Fault::Protocol(message) => message,
                                Fault::Owner(_) => "Could not open the document",
                            };
                            let _ = ui.update_in(app, move |s, w, c| {
                                if s.canvas.is_some() || !owner.bridge.ticket().is_ok_and(|t| t.generation().is_none())
                                {
                                    s.driver_failed(owner, failed_bind, w, c);
                                } else {
                                    s.open_failed(reason, w, c);
                                }
                            });
                        }
                        Ok::<(), Fault>(())
                    }
                    .await;
                    if let Err(error) = run {
                        eprintln!("Menrva GPUI document stopped: {error:?}");
                        let reason = match error {
                            Fault::Protocol(message) => message,
                            Fault::Owner(_) => "Document owner failed",
                            Fault::FailedBindClose => "Canvas close refused",
                        };
                        let _ = ui.update_in(app, |s, w, c| {
                            s.open_failed(reason, w, c);
                        });
                    }
                }));
            }
        }

        // Exercise the driver's receipt boundary without a Gallery chooser, editing
        // profile or GPUI activation. Only a real in-memory New yields the token.
        #[cfg(all(test, target_os = "linux"))]
        mod gallery_handoff {
            use super::*;
            use menrva_gpui_experiment::document_worker::Refusal;

            fn receive(worker: &mut Worker<Job>, issued: WorkerTicket) -> Result<Reply, String> {
                let start = Instant::now();
                loop {
                    if let Some(reply) = worker.poll().map_err(|e| format!("{e:?}"))? {
                        assert_eq!(reply.ticket, issued);
                        assert_eq!(reply.current, worker.ticket().generation());
                        assert_eq!(worker.pending(), 0);
                        return match reply.outcome {
                            Outcome::Ran(result) => result.map_err(|e| format!("{e:?}")),
                            Outcome::Returned(reason, _) => Err(format!("unstarted: {reason:?}")),
                        };
                    }
                    if start.elapsed() >= Duration::from_secs(15) {
                        return Err("worker receipt missing".into());
                    }
                    std::thread::park_timeout(CHECK);
                }
            }

            fn issue(worker: &mut Worker<Job>, command: Command) -> Result<Reply, String> {
                let issued = worker.ticket();
                worker.submit(issued, command).map_err(|(e, _)| format!("{e:?}"))?;
                receive(worker, issued)
            }

            #[test]
            fn opened_worker_transfers_with_or_without_an_unread_retirement() -> Result<(), String> {
                // The executable is a regular file. Neither child is usable
                // as a directory, and the test never requests a writable store.
                let file = std::env::current_exe().map_err(|e| e.to_string())?;
                assert!(file.is_file());
                let root = file.join("no-gallery").into_os_string().into_string().map_err(|_| "non-UTF8 path")?;
                let config = Config {
                    store: ArtworkStore::for_reading(root),
                    locks: file.join("no-locks"),
                    capacity: 1,
                    request_limit: 1,
                    weight_limit: 2,
                };
                let (factory, actions) = studio_action_host::channel();
                let pool = StagingPool::new(2, 128 * 1024 * 1024);
                let worker = Worker::<Job>::spawn(config, move || {
                    runtime::Renderer::<_, Job, _>::new(factory.host(), Gpu::headless, LIMITS, pool.clone())
                })
                .map_err(|e| e.to_string())?;
                let mut pump = HostBridge::new(worker);
                let detached = pump.ticket().map_err(|e| format!("{e:?}"))?;
                assert_eq!(detached.generation(), None);
                let worker = pump.idle_worker().map_err(|e| format!("{e:?}"))?;
                worker
                    .submit(detached, Work::Open(Start::New { width: 24, height: 18 }))
                    .map_err(|(e, _)| format!("{e:?}"))?;
                assert!(matches!(pump.ticket(), Err(Refusal::Busy)));
                let worker = pump.idle_worker().map_err(|e| format!("{e:?}"))?;
                let Event::Opened(token) = receive(worker, detached)? else {
                    return Err("missing Opened".into());
                };

                // This is the idle, already-opened handoff used before a
                // permitted bind. Do not open again or request a device.
                let mut owner = Owner { bridge: pump, source: None };
                let issued = owner.bridge.ticket().map_err(|e| format!("{e:?}"))?;
                assert_eq!(issued.generation(), Some(token));
                let worker = owner.bridge.idle_worker().map_err(|e| format!("{e:?}"))?;
                assert_eq!(worker.pending(), 0);
                assert_eq!(worker.ticket(), issued);
                assert!(owner.source.is_none());

                // The other handoff has already submitted BeginRetirement.
                // Move the original pump across that boundary with its ticket.
                let mut pump = owner.bridge;
                pump.idle_worker()
                    .map_err(|e| format!("{e:?}"))?
                    .submit(issued, Work::BeginRetirement)
                    .map_err(|(e, _)| format!("{e:?}"))?;
                let mut retained = Owner { bridge: pump, source: None };
                assert!(matches!(retained.bridge.ticket(), Err(Refusal::Busy)));
                assert!(matches!(retained.bridge.poll(|_, _, _, _| ()), Ok(None)));
                assert!(!retained.bridge.cancel(issued));
                let worker = retained.bridge.idle_worker().map_err(|e| format!("{e:?}"))?;
                assert_eq!(worker.pending(), 1);
                let next = worker.ticket();
                assert_ne!(next, issued);
                assert_eq!(next.generation(), Some(token));
                assert!(matches!(worker.submit(next, Work::Advance), Err((Refusal::Busy, Work::Advance))));
                assert_eq!(worker.pending(), 1);
                assert!(matches!(receive(worker, issued)?, Event::Draining));
                assert_eq!(retained.bridge.ticket(), Ok(next));

                // Continue the existing retirement sequence only after
                // consuming that exact barrier. No stale scene may bind.
                let worker = retained.bridge.idle_worker().map_err(|e| format!("{e:?}"))?;
                assert!(matches!(issue(worker, Work::Advance)?, Event::Progress(Progress::Executed)));
                let Event::Drained { drain, blocked: None } = issue(worker, Work::Drain { budget: 16 })? else {
                    return Err("blocked action during retirement".into());
                };
                assert_eq!(drain.stop, Stop::Empty);
                assert_eq!(drain.applied, 0);
                assert!(matches!(issue(worker, Work::Advance)?, Event::Progress(Progress::AwaitingQuiescence)));
                let Event::Reviewing(stamp) = issue(worker, Work::FinishRetirement)? else {
                    return Err("missing review".into());
                };
                assert_eq!(stamp.token(), token);
                let Event::Snapshot(review) = issue(worker, Work::Snapshot)? else {
                    return Err("missing review snapshot".into());
                };
                assert_eq!(review.stamp, stamp);
                assert_eq!(review.phase, Phase::Reviewing);
                assert!(review.dirty && review.directory.is_none() && !review.canvas_made);

                // Only this test's explicitly reviewed, unsaved blank canvas.
                let close = Work::Commit(stamp, Leave::DiscardReviewedChanges, Next::Close, HostWork::Settled);
                assert!(matches!(issue(worker, close)?, Event::Committed { stamp: s, next: None } if s == stamp));
                assert_eq!(worker.ticket().generation(), None);
                assert!(matches!(issue(worker, Work::Stop)?, Event::Stopped));
                let start = Instant::now();
                while !worker.try_join().map_err(|e| format!("{e:?}"))? {
                    if start.elapsed() >= Duration::from_secs(5) {
                        return Err("missing worker join".into());
                    }
                    std::thread::park_timeout(CHECK);
                }
                drop(actions);
                Ok(())
            }
        }
    }
}

fn main() -> std::process::ExitCode {
    use std::cell::Cell;
    let (settings_path, args) = match settings::parse(std::env::args_os().skip(1)) {
        Ok(options) => options,
        Err(error) => {
            eprintln!("Menrva GPUI: {error}");
            return std::process::ExitCode::FAILURE;
        }
    };
    let restored = settings_path.as_deref().map(settings::load);
    let requested = match studio_shell::developer::target(args) {
        Ok(requested) => requested,
        Err(error) => {
            eprintln!("Menrva GPUI: {error}");
            return std::process::ExitCode::FAILURE;
        }
    };
    #[cfg(not(all(feature = "native-viewport", unix)))]
    if requested.is_some() {
        eprintln!("The development fixture requires native-viewport on Unix");
        return std::process::ExitCode::FAILURE;
    }
    #[cfg(all(feature = "native-viewport", unix))]
    let fixture = match requested.as_deref().map(native::session::prepare).transpose() {
        Ok(config) => config,
        Err(reason) => {
            eprintln!("Menrva GPUI: {reason}");
            return std::process::ExitCode::FAILURE;
        }
    };
    let failed = Rc::new(Cell::new(false));
    let failure = Rc::clone(&failed);
    gpui_platform::application().with_quit_mode(QuitMode::LastWindowClosed).run(move |app: &mut App| {
        let bounds = Bounds::centered(None, size(px(1280.0), px(840.0)), app);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(320.), px(200.))),
            ..Default::default()
        };
        let opening = app.open_window(options, move |window, app| {
            app.new(|cx| {
                let studio = Studio::new(window, cx, restored);
                #[cfg(all(feature = "native-viewport", unix))]
                let mut studio = studio;
                #[cfg(all(feature = "native-viewport", unix))]
                if let Some(config) = fixture {
                    studio.document_status = Some(studio_shell::Status::Starting);
                    cx.defer_in(window, move |view, window, cx| {
                        view.start_document(native::session::Setup::Fixture(config), window, cx)
                    });
                }
                studio
            })
        });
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

#[cfg(test)]
mod chooser_tests {
    use super::{ChooserViewport, ControlGeometry, NonZeroU64, OwnerEpoch};

    #[test]
    fn chooser_reveals_a_retained_choice_once_when_its_drawer_resizes() {
        let mut viewport = ChooserViewport::default();
        let owner = OwnerEpoch(NonZeroU64::MIN);
        let full = ControlGeometry::for_body(1280, 840);
        let short = ControlGeometry::for_body(1280, 200);
        let narrow = ControlGeometry::for_body(320, 200);
        assert!(viewport.needs_reveal(owner, full, true));
        assert!(!viewport.needs_reveal(owner, full, false));
        // Compact header alone does not change the chooser's actual bounds.
        assert!(!viewport.needs_reveal(owner, ControlGeometry::for_body(500, 800), false));
        assert!(viewport.needs_reveal(owner, short, false));
        assert!(!viewport.needs_reveal(owner, short, false));
        assert!(viewport.needs_reveal(owner, narrow, false));
        assert!(viewport.needs_reveal(owner, narrow, true));
        assert!(!viewport.needs_reveal(owner, narrow, false));
        assert!(viewport.needs_reveal(OwnerEpoch(owner.0.saturating_add(1)), narrow, false));
    }
}

#[cfg(test)]
mod launch_options_tests {
    use super::{settings, studio_shell::developer};
    use std::ffi::OsString;

    #[test]
    fn dedicated_settings_and_new_fixture_keep_distinct_launch_ownership() -> Result<(), &'static str> {
        let root = std::env::current_dir().map_err(|_| "Cannot read current directory")?;
        let settings_path = root.join("menrva-options-settings");
        let fixture_path = root.join("menrva-options-artwork");
        let (chosen, args) = settings::parse([
            OsString::from("--gpui-settings-dir"),
            settings_path.clone().into_os_string(),
            developer::FLAG.into(),
            fixture_path.clone().into_os_string(),
        ])?;
        assert_eq!(chosen, Some(settings_path.clone()));
        assert_eq!(developer::target(args)?, Some(fixture_path));
        let (chosen, args) = settings::parse(["--gpui-settings-dir".into(), settings_path.into_os_string()])?;
        assert!(chosen.is_some());
        assert_eq!(developer::target(args)?, None);
        assert!(settings::parse(["--gpui-settings-dir".into(), "relative".into()]).is_err());
        let (_, args) = settings::parse([developer::FLAG.into(), "relative".into()])?;
        assert!(developer::target(args).is_err());
        Ok(())
    }
}
