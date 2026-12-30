//! Mount the existing inspector and Science Studio on the shell's exclusive
//! document route. The shell owns the stage, action host and worker ticket.

#[path = "paint_focus.rs"]
pub mod focus;

mod lifecycle {
    use std::{
        rc::{Rc, Weak},
        sync::Arc,
    };

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(super) enum Task {
        Open,
        Inspect,
        Study,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(super) enum State {
        Pending(Task),
        Idle,
        Queued(Task),
        Closed,
    }

    impl State {
        pub fn waiting_label(self) -> Option<&'static str> {
            let (Self::Pending(task) | Self::Queued(task)) = self else { return None };
            Some(match task {
                Task::Open => "Waiting for the document…",
                Task::Inspect => "Updating the read-only preview…",
                Task::Study => "Waiting for a settled sample…",
            })
        }

        /// An inspector can notify for focus, folds and clipboard actions
        /// while its one-place channel is full. Only signal once per item.
        pub fn wake(&mut self, task: Task) -> bool {
            match *self {
                Self::Idle => {
                    *self = Self::Queued(task);
                    true
                }
                Self::Queued(current) | Self::Pending(current) if current == task => false,
                _ => {
                    *self = Self::Closed;
                    false
                }
            }
        }

        pub fn take(&mut self) -> Option<Task> {
            let Self::Queued(task) = *self else { return None };
            *self = Self::Pending(task);
            Some(task)
        }

        pub fn accept(&mut self, task: Task) -> bool {
            let matched = *self == Self::Pending(task);
            *self = if matched { Self::Idle } else { Self::Closed };
            matched
        }
    }

    // Keep identity, never the driver or its last potentially large selection.
    pub(super) struct Origin<S, A, R> {
        stage: Weak<S>,
        actions: Weak<A>,
        latest: Option<std::sync::Weak<R>>,
    }

    impl<S, A, R> Origin<S, A, R> {
        pub fn new(stage: &Rc<S>, actions: &Rc<A>, latest: Option<&Arc<R>>) -> Self {
            Self { stage: Rc::downgrade(stage), actions: Rc::downgrade(actions), latest: latest.map(Arc::downgrade) }
        }

        pub fn attached(&self) -> bool {
            self.stage.strong_count() > 0 && self.actions.strong_count() > 0
        }

        pub fn matches(&self, stage: &Rc<S>, actions: &Rc<A>, latest: Option<&Arc<R>>) -> bool {
            self.stage.ptr_eq(&Rc::downgrade(stage))
                && self.actions.ptr_eq(&Rc::downgrade(actions))
                && match (&self.latest, latest) {
                    (None, None) => true,
                    (Some(old), Some(now)) => old.ptr_eq(&Arc::downgrade(now)),
                    _ => false,
                }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn waiting_label_tracks_the_current_operation_only() {
            let mut state = State::Pending(Task::Open);
            assert_eq!(state.waiting_label(), Some("Waiting for the document…"));
            assert!(state.accept(Task::Open));
            assert_eq!(state.waiting_label(), None);
            for (task, label) in
                [(Task::Inspect, "Updating the read-only preview…"), (Task::Study, "Waiting for a settled sample…")]
            {
                assert!(state.wake(task));
                assert_eq!(state.waiting_label(), Some(label));
                assert_eq!(state.take(), Some(task));
                assert_eq!(state.waiting_label(), Some(label));
                assert!(state.accept(task));
                assert_eq!(state.waiting_label(), None);
            }
            assert!(!state.accept(Task::Study));
            assert_eq!(state.waiting_label(), None);
        }

        #[test]
        fn notifications_collapse_without_reissuing_or_crossing_channels() {
            let mut state = State::Pending(Task::Open);
            assert!(state.accept(Task::Open));
            for task in [Task::Inspect, Task::Study] {
                assert!(state.wake(task));
                assert!(!state.wake(task));
                assert_eq!(state.take(), Some(task));
                assert_eq!(state.take(), None);
                assert!(!state.wake(task));
                assert!(state.accept(task));
            }
            assert_eq!(state, State::Idle);
        }

        #[test]
        fn conflicting_wakes_and_wrong_or_late_receipts_retire_both_widgets() {
            for mut state in [State::Queued(Task::Inspect), State::Pending(Task::Inspect)] {
                assert!(!state.wake(Task::Study));
                assert_eq!(state, State::Closed);
                assert!(!state.accept(Task::Inspect));
                assert_eq!(state.take(), None);
            }
            let mut state = State::Pending(Task::Study);
            assert!(!state.accept(Task::Inspect));
            assert!(!state.accept(Task::Study));
            assert_eq!(state, State::Closed);
        }

        #[test]
        fn same_values_cannot_replace_stage_action_host_or_action_receipt() {
            let stage = Rc::new(1);
            let actions = Rc::new(2);
            let latest = Arc::new(7);
            let original = Origin::new(&stage, &actions, Some(&latest));
            assert!(original.matches(&stage, &actions, Some(&latest)));
            assert!(!original.matches(&Rc::new(1), &actions, Some(&latest)));
            assert!(!original.matches(&stage, &Rc::new(2), Some(&latest)));
            assert!(!original.matches(&stage, &actions, Some(&Arc::new(7))));
            assert!(!original.matches(&stage, &actions, None));
            let empty = Origin::new(&stage, &actions, None);
            assert!(empty.matches(&stage, &actions, None));
            assert!(!empty.matches(&stage, &actions, Some(&latest)));
            assert_eq!(Arc::strong_count(&latest), 1);
            drop(stage);
            assert!(!original.attached());
        }
    }
}

use super::{Action, Inspector, Intent, Pane};
use crate::{
    colour_panel::ColourIntent,
    dispatch::SessionToken,
    document_session::{HostWork, Snapshot, Stamp},
    document_worker::{Command, PaintPermit, PaintStage},
    layout::Panel,
    native_viewport::{BindingWitness, NativeViewport, ViewError},
    paint_study_worker::{Client, Delivery, Focus, Panel as InspectorKind, Refusal, Reply, Request},
    panel_chrome::PanelTokens,
    science_studio::{ScienceStudio, StudyRequested},
    studio_action_host::{ActionView, Snapshot as ActionSnapshot},
};
use gpui::{AppContext, Div, Entity, Subscription, div, prelude::*, rgb};
use lifecycle::{Origin, State, Task};
use std::{cell::RefCell, rc::Rc, sync::Arc};

/// Called by the inspector button builder before adding focus or click handlers.
/// Navigation, copy, paste and local previews remain usable.
pub(super) fn inactive(action: &Action) -> bool {
    match action {
        Action::Send(Intent::Brush(_)) => true,
        Action::Send(Intent::Colour(intent)) => !matches!(
            intent,
            ColourIntent::Browse(_)
                | ColourIntent::Swatch(_)
                | ColourIntent::Channel(..)
                | ColourIntent::Atlas(_)
                | ColourIntent::Notation(_)
                | ColourIntent::Conditions(_)
                | ColourIntent::Discard
        ),
        Action::Toggle(_) | Action::Copy(_) | Action::PasteNotation | Action::LibraryPage(_) | Action::Textures(_) => {
            false
        }
    }
}

/// Borrow only the currently attached driver's view of the document. Pass
/// the same action channel used by the viewport renderer and its action sink.
pub struct Host<'a> {
    pub snapshot: &'a Snapshot,
    pub work: HostWork,
    pub actions: &'a Rc<RefCell<ActionView>>,
    pub stage: &'a Rc<PaintStage>,
    pub viewport: &'a mut NativeViewport,
    pub focus: Focus,
}

#[derive(Debug)]
pub enum Error {
    Study(Refusal),
    View(ViewError),
}

impl From<Refusal> for Error {
    fn from(reason: Refusal) -> Self {
        Self::Study(reason)
    }
}

impl Host<'_> {
    fn check(&mut self, binding: &BindingWitness) -> Result<Option<Arc<ActionSnapshot>>, Error> {
        let token = self.snapshot.stamp.token();
        let busy = &self.snapshot.busy;
        if self.snapshot.phase != crate::document_session::Phase::Active {
            return Err(Refusal::Stale.into());
        }
        if !self.snapshot.canvas_made || busy.canvas_error.is_some() {
            return Err(Refusal::Unavailable.into());
        }
        if self.work != HostWork::Settled
            || busy.queued != (0, 0)
            || busy.returned_actions != 0
            || busy.editor_open
            || busy.input_unsettled
            || !busy.export_stage.is_empty()
        {
            return Err(Refusal::Busy.into());
        }
        if !binding.live(token) || !self.viewport.accepts_publication(token, binding).map_err(Error::View)? {
            return Err(Refusal::Stale.into());
        }
        let latest = self.actions.try_borrow().map_err(|_| Refusal::Busy)?.snapshot(token);
        // None is also the normal state before the first action. Admission
        // always requires a valid stage and the worker's own handoff check.
        if latest.as_ref().is_some_and(|a| a.token != token || a.info.error.is_some()) {
            return Err(Refusal::Stale.into());
        }
        Ok(latest)
    }

    fn outgoing(&self, request: Box<Request>, binding: &BindingWitness) -> Outgoing {
        Outgoing {
            token: self.snapshot.stamp.token(),
            request,
            binding: binding.clone(),
            permit: self.stage.permit(self.work),
        }
    }
}

/// Submit immediately through the existing driver with the issuing token.
/// Cancellation still requires consuming the outer worker's terminal receipt.
#[must_use]
pub struct Outgoing {
    token: SessionToken,
    request: Box<Request>,
    permit: PaintPermit,
    binding: BindingWitness,
}

impl Outgoing {
    pub fn token(&self) -> SessionToken {
        self.token
    }
    pub fn command<J>(self) -> Result<Command<J>, Refusal> {
        if !self.binding.live(self.token) {
            return Err(Refusal::Stale);
        }
        Ok(Command::PaintStudy(self.request, self.permit))
    }
}

struct Widgets {
    inspector: Entity<Inspector>,
    studio: Entity<ScienceStudio>,
    _subscriptions: [Subscription; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ready {
    Work,
    Closed,
}

impl gpui::EventEmitter<Ready> for Presentation {}

/// One GPUI entity per focus. Keep this entity only for the lifetime of
/// the attached pair. Never remap a delayed callback to a replacement view.
pub struct Presentation {
    client: Option<Client>,
    state: State,
    binding: BindingWitness,
    stamp: Stamp,
    revision: u64,
    layer: Option<u64>,
    tool: menrva_core::ToolKind,
    extent: [u32; 2],
    focus: Focus,
    owner: Origin<PaintStage, RefCell<ActionView>, ActionSnapshot>,
    colors: PanelTokens,
    widgets: Option<Widgets>,
    publications: focus::Publications,
}

impl Presentation {
    pub fn open(mut host: Host<'_>, binding: BindingWitness, colors: PanelTokens) -> Result<(Self, Outgoing), Error> {
        let latest = host.check(&binding)?;
        let (client, request) = Client::open(host.snapshot, host.work, host.focus)?;
        let view = Self {
            client: Some(client),
            state: State::Pending(Task::Open),
            binding,
            stamp: host.snapshot.stamp,
            revision: host.snapshot.revision,
            layer: host.snapshot.current_layer.as_ref().map(|l| l.0),
            tool: host.snapshot.tool,
            extent: [host.snapshot.width, host.snapshot.height],
            focus: host.focus,
            owner: Origin::new(host.stage, host.actions, latest.as_ref()),
            colors,
            widgets: None,
            publications: focus::Publications::default(),
        };
        let outgoing = host.outgoing(request, &view.binding);
        Ok((view, outgoing))
    }

    pub fn close(&mut self, cx: &mut Context<Self>) {
        self.state = State::Closed;
        self.publications = focus::Publications::default();
        self.widgets = None;
        if let Some(client) = self.client.take() {
            client.cancel();
            cx.emit(Ready::Closed);
            cx.notify();
        }
    }

    fn wake(&mut self, task: Task, cx: &mut Context<Self>) {
        if self.state.wake(task) {
            cx.emit(Ready::Work);
            cx.notify();
        } else if self.state == State::Closed {
            self.close(cx);
        }
    }

    fn verify(&self, host: &mut Host<'_>) -> Result<(), Error> {
        let latest = host.check(&self.binding)?;
        if self.state == State::Closed
            || self.focus != host.focus
            || self.stamp != host.snapshot.stamp
            || self.revision != host.snapshot.revision
            || self.tool != host.snapshot.tool
            || self.extent != [host.snapshot.width, host.snapshot.height]
            || self.layer != host.snapshot.current_layer.as_ref().map(|l| l.0)
            || !self.owner.matches(host.stage, host.actions, latest.as_ref())
        {
            return Err(Refusal::Stale.into());
        }
        Ok(())
    }

    /// Also call on shell invalidation. Never hold a published view across
    /// input, retirement, a changed source or an unverified renderer.
    pub fn validate(&mut self, mut host: Host<'_>, cx: &mut Context<Self>) -> Result<(), Error> {
        self.verify(&mut host).inspect_err(|_| self.close(cx))
    }

    /// Handle Ready::Work once. Local navigation and acknowledgements do
    /// not wake the driver and no second study queue is created.
    pub fn next(&mut self, mut host: Host<'_>, cx: &mut Context<Self>) -> Result<Option<Outgoing>, Error> {
        let mut issue = || {
            self.verify(&mut host)?;
            let Some(task) = self.state.take() else { return Ok(None) };
            let client = self.client.as_mut().ok_or(Refusal::Cancelled)?;
            let request = match task {
                Task::Inspect => client.inspector(host.snapshot, host.work)?.ok_or(Refusal::Stale)?,
                Task::Study => client.study(host.snapshot, host.work)?,
                Task::Open => return Err(Refusal::Stale.into()),
            };
            Ok(Some(host.outgoing(request, &self.binding)))
        };
        issue().inspect_err(|_| self.close(cx))
    }

    /// Call on the matching exclusive receipt before admitting another
    /// worker command. A rejected delivery tears down both controls.
    pub fn accept(&mut self, mut host: Host<'_>, reply: Reply, cx: &mut Context<Self>) -> Result<(), Error> {
        self.publications = focus::Publications::default();
        let result = self.deliver(&mut host, reply, cx);
        if result.is_err() {
            self.close(cx);
        } else {
            cx.notify();
        }
        result
    }

    fn deliver(&mut self, host: &mut Host<'_>, reply: Reply, cx: &mut Context<Self>) -> Result<(), Error> {
        self.verify(host)?;
        let client = self.client.as_mut().ok_or(Refusal::Cancelled)?;
        let delivery = client.accept(reply, host.snapshot, host.work)?;
        let task = match &delivery {
            Delivery::Opened { .. } => Task::Open,
            Delivery::Inspected { .. } => Task::Inspect,
            Delivery::Studied(_) => Task::Study,
        };
        if !self.state.accept(task) {
            return Err(Refusal::Stale.into());
        }
        let token = self.stamp.token();
        match delivery {
            Delivery::Opened { inspector, submit, studio } => {
                if self.widgets.is_some()
                    || !matches!(
                        (self.focus.panel, &inspector.pane),
                        (InspectorKind::Colour, Pane::Colour(_) | Pane::Unavailable(_))
                            | (InspectorKind::Brush, Pane::Brush(_))
                    )
                {
                    return Err(Refusal::Stale.into());
                }
                let inspector = cx.new(|_| {
                    let mut view = Inspector::new(token, inspector.revision, inspector.pane, submit);
                    view.preview_only = true;
                    view.colors = self.colors;
                    view
                });
                let studio = cx.new(|_| ScienceStudio::new(*studio, self.colors));
                let inspect = cx.observe(&inspector, |this, entity, cx| {
                    if entity.read(cx).pending {
                        this.wake(Task::Inspect, cx);
                    }
                });
                let study = cx.subscribe(&studio, |this, _, _: &StudyRequested, cx| this.wake(Task::Study, cx));
                self.widgets = Some(Widgets { inspector, studio, _subscriptions: [inspect, study] });
            }
            Delivery::Inspected { inspector, studio } => {
                let widgets = self.widgets.as_ref().ok_or(Refusal::Stale)?;
                if inspector.refusal.is_none() != studio.is_some() {
                    return Err(Refusal::Stale.into());
                }
                let status = inspector.refusal.map(|r| r.to_string());
                if !widgets
                    .inspector
                    .update(cx, |view, cx| view.publish(token, inspector.revision, inspector.pane, status, cx))
                    || studio.is_some_and(|p| !widgets.studio.update(cx, |view, cx| view.publish(*p, cx)))
                {
                    return Err(Refusal::Stale.into());
                }
            }
            Delivery::Studied(publication) => {
                let widgets = self.widgets.as_ref().ok_or(Refusal::Stale)?;
                if !widgets.studio.update(cx, |view, cx| view.publish(*publication, cx)) {
                    return Err(Refusal::Stale.into());
                }
            }
        }
        Ok(())
    }

    pub fn set_colors(&mut self, colors: PanelTokens, cx: &mut Context<Self>) {
        self.colors = colors;
        if let Some(widgets) = &self.widgets {
            widgets.inspector.update(cx, |view, cx| {
                view.colors = colors;
                cx.notify();
            });
            widgets.studio.update(cx, |view, cx| view.set_colors(colors, cx));
        }
        cx.notify();
    }

    fn supports(&self, panel: Panel) -> bool {
        matches!(
            (panel, self.focus.panel),
            (Panel::ScientificStudy, _) | (Panel::Colour, InspectorKind::Colour) | (Panel::Brush, InspectorKind::Brush)
        )
    }

    /// Pending placeholder only. Idle panels require the window's actual
    /// bindings via prepare and focus::View::render, never raw entities.
    pub fn element(&self, panel: Panel) -> Option<Div> {
        let label = self.state.waiting_label()?;
        if !self.supports(panel) || !self.owner.attached() || !self.binding.live(self.stamp.token()) {
            return None;
        }
        Some(
            div()
                .bg(rgb(self.colors.surface))
                .text_sm()
                .text_color(rgb(self.colors.secondary))
                .child(waiting_status(panel, label)),
        )
    }
}

fn waiting_status(panel: Panel, label: &'static str) -> gpui::Stateful<Div> {
    div().id(("paint-study-wait", panel as usize)).role(gpui::Role::Status).aria_label(label).child(label)
}

#[cfg(test)]
mod presentation_tests {
    use super::*;
    use crate::brush_panel::BrushIntent;

    #[test]
    fn waiting_panels_have_distinct_named_statuses_without_actions() -> Result<(), &'static str> {
        use gpui::accesskit::{Action as AccessibleAction, Node, Role};
        for task in [Task::Open, Task::Inspect, Task::Study] {
            let label = State::Pending(task).waiting_label().ok_or("missing waiting label")?;
            for panel in [Panel::Colour, Panel::Brush, Panel::ScientificStudy] {
                let status = waiting_status(panel, label);
                assert_eq!(gpui::Element::id(&status), Some(("paint-study-wait", panel as usize).into()));
                assert_eq!(gpui::Element::a11y_role(&status), Some(Role::Status));
                let mut node = Node::new(Role::Status);
                gpui::Element::write_a11y_info(&status, &mut node);
                assert_eq!(node.label(), Some(label));
                assert!(!node.supports_action(AccessibleAction::Click));
                assert!(!node.supports_action(AccessibleAction::Focus));
            }
        }
        Ok(())
    }

    #[test]
    fn previews_remain_available_but_no_authoring_button_is_interactive() {
        for intent in [ColourIntent::Apply, ColourIntent::ApplyClipped] {
            assert!(inactive(&Action::Send(Intent::Colour(intent))));
        }
        for intent in
            [BrushIntent::BeginStudio, BrushIntent::Select(2), BrushIntent::LiveOil(None), BrushIntent::Wet(None)]
        {
            assert!(inactive(&Action::Send(Intent::Brush(intent))));
        }
        for intent in [ColourIntent::Atlas(3), ColourIntent::Discard, ColourIntent::Conditions(Default::default())] {
            assert!(!inactive(&Action::Send(Intent::Colour(intent))));
        }
        assert!(!inactive(&Action::PasteNotation));
        assert!(!inactive(&Action::Copy("5R 5/6".into())));
    }
}
