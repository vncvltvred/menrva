//! Shell-facing composition of the actual mounted layer, selection, plugin,
//! and read-only paint/study controllers. The window owns one Frame/NativeFocus.
//! Controllers retain their original serialized worker/gate ownership and receipts.

#[cfg(feature = "native-viewport")]
use crate::paint_controls::study_view::{Presentation as PaintPresentation, focus as paint};
use crate::{
    focus_accessibility::{Control, EventStamp, FocusId, Origin, Scope},
    layer_focus_bridge::{self as layer_focus, LayerActivation, LayerMount, OpacityKey},
    layer_inspector_view::Ticket as LayerTicket,
    layout::{LayoutPlan, Panel, Placement},
    panel_focus_contribution::{
        self as focus, Activated, Contribution, Entry, Frame, LocalAdmission, Mount, PanelStamp,
    },
    plugin_inspector_view as plugin,
    search_editor::{EditorPermit, QueryEdit},
    selection_tool_focus, selection_tool_view as selection,
};
use std::{num::NonZeroU64, rc::Rc};

#[cfg(feature = "native-viewport")]
fn is_paint_panel(panel: Panel) -> bool {
    matches!(panel, Panel::Colour | Panel::Brush | Panel::ScientificStudy)
}

/// The existing shell's measured work layout or explicit drawer. A covered
/// modal retains only these logically mounted workspace controllers; it does
/// not make an offscreen/collapsed panel a native focus target.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Surface {
    pub plan: LayoutPlan,
    pub drawer: Option<Panel>,
    /// Exact measured content width supplied to the selection native renderer.
    /// The ordinary 56-point Tools rail is NOT its interactive panel.
    pub selection_width: Option<u32>,
}
impl Surface {
    pub fn contains(self, panel: Panel) -> bool {
        let placed =
            self.drawer.map_or_else(|| self.plan.placement(panel) != Placement::Drawer, |drawer| drawer == panel);
        placed && (panel != Panel::Tools || self.selection_width.is_some_and(|width| width >= 180))
    }
}

pub enum Action<S, P> {
    Selection(selection::Captured<S>),
    Layer(LayerActivation),
    Plugin(PluginActivation<P>),
    #[cfg(feature = "native-viewport")]
    Paint(paint::PaintActivation),
}

/// Holds the exact presentation-bound plugin request as a private witness.
/// `View::activate` is a pure request projection. Its origin argument here
/// describes the projection, not an observed OS event; no origin is reported
/// as actual input. The domain outcome below transfers only the sealed event.
#[must_use]
pub struct PluginActivation<P> {
    stamp: PanelStamp,
    witness: plugin::Request<P>,
}

pub enum PluginOutcome<P> {
    Navigate(plugin::Navigation),
    Registered(plugin::Ticket<P>),
}

/// Domain action transfer after the existing NativeFocus registry's sole
/// redemption. Shell is an exact currently registered shell control, never
/// a fallthrough for an unknown panel/control. No action is executed here.
pub enum Routed<S, P> {
    Shell,
    Selection(Activated<selection::Captured<S>>),
    Layer(Activated<LayerActivation>),
    Plugin(Activated<PluginActivation<P>>),
    #[cfg(feature = "native-viewport")]
    Paint(Activated<paint::PaintActivation>),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    Focus(focus::Error),
    Plugin(plugin::Error),
    Layer(layer_focus::Error),
    Hidden(Panel),
    Duplicate(Panel),
    MissingPanel(Panel),
    Replaced(Panel),
    WrongScope(Panel),
    MissingContribution,
    Exhausted,
    InvalidFrame,
    StaleQuery,
}
impl From<focus::Error> for Error {
    fn from(e: focus::Error) -> Self {
        Self::Focus(e)
    }
}
impl From<plugin::Error> for Error {
    fn from(e: plugin::Error) -> Self {
        Self::Plugin(e)
    }
}
impl From<layer_focus::Error> for Error {
    fn from(e: layer_focus::Error) -> Self {
        Self::Layer(e)
    }
}

/// New visual publication or retain an already mounted controller. Layer
/// contribution and its exact visual mount arrive together from the actual
/// LayerController; a narrow read-only layer mount has no contribution.
/// Selection/plugin contributions are prepared once from a new actual View.
pub enum Update<S, P> {
    Retain(Panel),
    Selection {
        view: Rc<selection::View<S>>,
        tab_base: u32,
    },
    Layers {
        mount: Rc<LayerMount>,
        contribution: Option<Contribution<LayerActivation>>,
    },
    Plugins {
        view: Rc<plugin::View<P>>,
        tab_base: u32,
    },
    #[cfg(feature = "native-viewport")]
    Paint(paint::Mounted),
}

enum Visual<S, P> {
    Selection {
        stamp: PanelStamp,
        view: Rc<selection::View<S>>,
    },
    Layers {
        mount: Rc<LayerMount>,
        contributed: bool,
    },
    Plugins {
        stamp: PanelStamp,
        view: Rc<plugin::View<P>>,
        editor: Option<EditorPermit>,
        query_revision: u64,
    },
    #[cfg(feature = "native-viewport")]
    Paint {
        view: Rc<paint::View>,
    },
}
impl<S, P> Visual<S, P> {
    fn panel(&self) -> Panel {
        match self {
            Self::Selection { .. } => Panel::Tools,
            Self::Layers { .. } => Panel::Layers,
            Self::Plugins { .. } => Panel::Actions,
            #[cfg(feature = "native-viewport")]
            Self::Paint { view } => view.panel(),
        }
    }
    fn stamp(&self) -> PanelStamp {
        match self {
            Self::Selection { stamp, .. } | Self::Plugins { stamp, .. } => *stamp,
            Self::Layers { mount, .. } => mount.stamp(),
            #[cfg(feature = "native-viewport")]
            Self::Paint { view } => view.stamp(),
        }
    }
    fn contributed(&self) -> bool {
        !matches!(self, Self::Layers { contributed: false, .. })
    }
    fn cancel_gesture(&self) {
        if let Self::Layers { mount, .. } = self {
            mount.cancel_gesture();
        }
    }
    fn retire(&self, preserve_editor: bool) {
        match self {
            Self::Layers { mount, .. } => mount.retire(),
            Self::Plugins { editor: Some(editor), .. } if !preserve_editor => editor.revoke(),
            #[cfg(feature = "native-viewport")]
            Self::Paint { view } => view.retire(),
            _ => {}
        }
    }
}

enum Plan<S, P> {
    Retain(Panel),
    Publish(Visual<S, P>),
}

/// Domain gates remain owned by their actual controllers. An unmount revokes
/// display admission but never forgets a pending selection worker terminal.
/// A replacement publication already supersedes the old gate: don't revoke
/// the fresh projection accidentally after composing it.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Retirement {
    pub selection_unmounted: bool,
    pub plugin_unmounted: bool,
}
impl Retirement {
    pub fn revoke<S: Copy + Eq, P: Copy + Eq>(self, selection: &mut selection::Gate<S>, plugins: &mut plugin::Gate<P>) {
        if self.selection_unmounted {
            selection.revoke();
        }
        if self.plugin_unmounted {
            plugins.revoke();
        }
    }
}

/// Keep for the whole window. Only the actual root registry determines focus;
/// this is custody of the mounted visuals and their original action values.
/// The shell (not this helper) owns the monotonic root frame and domain workers.
pub struct MountedPanels<S, P> {
    frame: Frame<Action<S, P>>,
    visuals: Vec<Visual<S, P>>,
    scope: Scope,
    valid: bool,
    plugin_publication: u64,
}
impl<S, P> Default for MountedPanels<S, P> {
    fn default() -> Self {
        Self {
            frame: Frame::default(),
            visuals: Vec::new(),
            scope: Scope::Workspace,
            valid: false,
            plugin_publication: 0,
        }
    }
}

impl<S, P> Drop for MountedPanels<S, P> {
    fn drop(&mut self) {
        // GPUI callbacks can retain a LayerMount Rc or cloned EditorPermit
        // after the shell replaces its complete focus composition. Dropping
        // the registry's action bank alone cannot revoke those independent
        // local handles. Retire every visual publication, including covered
        // ones, rather than waiting for the final external clone to drop.
        for visual in &self.visuals {
            visual.retire(false);
        }
    }
}

impl<S: Copy + Eq, P: Copy + Eq> MountedPanels<S, P> {
    fn visual(&self, panel: Panel) -> Option<&Visual<S, P>> {
        self.visuals.iter().find(|v| v.panel() == panel)
    }

    /// Complete upcoming mount set derived from actual shell layout/drawer.
    /// Only expose panels with a real controller publication. A modal cover
    /// may retain its workspace registration for focus restoration but its
    /// native renderer/activation/local editor cannot be used while covered.
    pub fn reconcile(
        &mut self,
        surface: Surface,
        scope: Scope,
        shell: Vec<Control>,
        updates: Vec<Update<S, P>>,
    ) -> Result<Retirement, Error> {
        self.reconcile_inner(
            surface,
            scope,
            shell,
            updates,
            #[cfg(feature = "native-viewport")]
            None,
        )
    }

    /// Read-only paint and study panels share one source Presentation. Unlike
    /// a label/tab comparison, the exact retained source can establish that a
    /// view has not been retired by a local action, new publication, or worker
    /// state change. Call after the actual host has validated this source.
    /// The renderer and activation still perform their own fresh Host checks.
    #[cfg(feature = "native-viewport")]
    pub fn reconcile_with_paint(
        &mut self,
        surface: Surface,
        scope: Scope,
        shell: Vec<Control>,
        updates: Vec<Update<S, P>>,
        presentation: &PaintPresentation,
    ) -> Result<Retirement, Error> {
        self.reconcile_inner(surface, scope, shell, updates, Some(presentation))
    }

    fn reconcile_inner(
        &mut self,
        surface: Surface,
        scope: Scope,
        shell: Vec<Control>,
        updates: Vec<Update<S, P>>,
        #[cfg(feature = "native-viewport")] paint_source: Option<&PaintPresentation>,
    ) -> Result<Retirement, Error> {
        self.valid = false;
        // Fail closed immediately for old local gestures if layout or panel
        // admission changes. A mere retain-only workspace repaint preserves
        // the current local gesture; the editor validates measured geometry.
        if self.scope != scope {
            for v in &self.visuals {
                v.cancel_gesture();
            }
        }
        // Retain Rc only for failure cleanup, not another action bank.
        let incoming_layers: Vec<_> = updates
            .iter()
            .filter_map(|update| if let Update::Layers { mount, .. } = update { Some(Rc::clone(mount)) } else { None })
            .collect();
        #[cfg(feature = "native-viewport")]
        let incoming_paint: Vec<_> = updates
            .iter()
            .filter_map(
                |update| if let Update::Paint(mounted) = update { Some(Rc::clone(&mounted.view)) } else { None },
            )
            .collect();
        let mut plans = Vec::new();
        let mut mounts = Vec::new();
        let mut seen = Vec::new();
        let result = (|| {
            for update in updates {
                let panel = match &update {
                    Update::Retain(p) => *p,
                    Update::Selection { .. } => Panel::Tools,
                    Update::Layers { .. } => Panel::Layers,
                    Update::Plugins { .. } => Panel::Actions,
                    #[cfg(feature = "native-viewport")]
                    Update::Paint(mounted) => mounted.view.panel(),
                };
                if !surface.contains(panel) {
                    return Err(Error::Hidden(panel));
                }
                if seen.contains(&panel) {
                    return Err(Error::Duplicate(panel));
                }
                seen.push(panel);
                match update {
                    Update::Retain(panel) => {
                        let current = self.visual(panel).ok_or(Error::MissingPanel(panel))?;
                        // External controller retirement (worker claim, hide,
                        // failure) can revoke a shared mount between renders.
                        // Retaining that declaration would register handles
                        // whose real native renderer now refuses to mount.
                        match current {
                            Visual::Layers { mount, contributed } if *contributed != mount.publication_live() => {
                                return Err(Error::Replaced(panel));
                            }
                            Visual::Plugins { editor: Some(permit), .. } if !permit.is_live() => {
                                return Err(Error::Replaced(panel));
                            }
                            #[cfg(feature = "native-viewport")]
                            Visual::Paint { view } if !paint_source.is_some_and(|p| view.current(p)) => {
                                return Err(Error::Replaced(panel));
                            }
                            _ => {}
                        }
                        if current.contributed() {
                            mounts.push(Mount::Retain(current.stamp().owner));
                        }
                        plans.push(Plan::Retain(panel));
                    }
                    Update::Selection { view, tab_base } => {
                        if view.scope() != Scope::Workspace {
                            return Err(Error::WrongScope(panel));
                        }
                        let stamp = selection_tool_focus::stamp(&view);
                        if self.visual(panel).is_some_and(|v| v.stamp() == stamp) {
                            return Err(Error::Replaced(panel));
                        }
                        let entry =
                            selection_tool_focus::contribute(&view, tab_base)?.map_activation(Action::Selection);
                        mounts.push(Mount::Publish(entry));
                        plans.push(Plan::Publish(Visual::Selection { stamp, view }));
                    }
                    Update::Layers { mount, contribution } => {
                        if self.visual(panel).is_some_and(|v| v.stamp() == mount.stamp()) {
                            return Err(Error::Replaced(panel));
                        }
                        let contributed = contribution.is_some();
                        if contributed != mount.publication_live() {
                            mount.retire();
                            return Err(Error::MissingContribution);
                        }
                        if let Some(c) = contribution {
                            if c.panel() != Panel::Layers || c.stamp() != mount.stamp() {
                                mount.retire();
                                return Err(Error::MissingContribution);
                            }
                            if c.scope() != Scope::Workspace {
                                mount.retire();
                                return Err(Error::WrongScope(panel));
                            }
                            mounts.push(Mount::Publish(c.map_activation(Action::Layer)));
                        }
                        plans.push(Plan::Publish(Visual::Layers { mount, contributed }));
                    }
                    Update::Plugins { view, tab_base } => {
                        if !view.geometry.fits() || view.controls().iter().any(|c| c.scope != Scope::Workspace) {
                            return Err(Error::WrongScope(panel));
                        }
                        let wants_editor = view.editor == plugin::SearchEditor::Ready;
                        let (editor, query_revision) = match self.visual(panel) {
                            Some(Visual::Plugins { stamp, view: previous, editor, query_revision })
                                if stamp.owner == view.focus_owner() =>
                            {
                                if previous.as_ref() == view.as_ref()
                                    || editor.is_some() != wants_editor
                                    || editor.as_ref().is_some_and(|permit| !permit.is_live())
                                {
                                    return Err(Error::Replaced(panel));
                                }
                                (editor.clone(), *query_revision)
                            }
                            _ => (wants_editor.then(|| EditorPermit::new(view.search_id())), 0),
                        };
                        // Actual plugin Gate::project supplies a different View
                        // with its private publication; an equal View can't mint
                        // a fresh native action bank by repainting the shell.
                        let publication =
                            self.plugin_publication.checked_add(1).and_then(NonZeroU64::new).ok_or(Error::Exhausted)?;
                        let stamp = PanelStamp { owner: view.focus_owner(), publication };
                        let entries = view
                            .controls()
                            .into_iter()
                            .map(|control| {
                                let activation = if control.enabled && control.role.activates() {
                                    Some(Action::Plugin(PluginActivation {
                                        stamp,
                                        witness: view.activate(control.id, Origin::Keyboard)?,
                                    }))
                                } else {
                                    None
                                };
                                Ok(Entry { control, activation })
                            })
                            .collect::<Result<Vec<_>, Error>>()?;
                        let c = Contribution::new(panel, stamp, Scope::Workspace, tab_base, entries)?;
                        self.plugin_publication = publication.get();
                        mounts.push(Mount::Publish(c));
                        plans.push(Plan::Publish(Visual::Plugins { stamp, view, editor, query_revision }));
                    }
                    #[cfg(feature = "native-viewport")]
                    Update::Paint(paint::Mounted { view, contribution }) => {
                        let stamp = view.stamp();
                        if !is_paint_panel(panel) || !paint_source.is_some_and(|p| view.current(p)) {
                            return Err(Error::Replaced(panel));
                        }
                        if self.visual(panel).is_some_and(|v| v.stamp() == stamp) {
                            return Err(Error::Replaced(panel));
                        }
                        if contribution.panel() != panel || contribution.stamp() != stamp {
                            return Err(Error::MissingContribution);
                        }
                        if contribution.scope() != Scope::Workspace {
                            return Err(Error::WrongScope(panel));
                        }
                        // Transfer the original non-cloneable PaintActivation
                        // once; no reprojecting the button from its display ID.
                        mounts.push(Mount::Publish(contribution.map_activation(Action::Paint)));
                        plans.push(Plan::Publish(Visual::Paint { view }));
                    }
                }
            }
            self.frame.reconcile(scope, shell, mounts)?;
            Ok::<(), Error>(())
        })();
        if let Err(error) = result {
            // Malformed composition never leaves display authority awaiting
            // a later valid repaint. Retire the old and incoming local banks,
            // discard root contributions while preserving the owner watermark.
            for plan in &plans {
                if let Plan::Publish(v) = plan {
                    v.retire(false);
                }
            }
            for mount in incoming_layers {
                mount.retire();
            }
            #[cfg(feature = "native-viewport")]
            for view in incoming_paint {
                view.retire();
            }
            self.fail_closed();
            return Err(error);
        }
        let mut prior = std::mem::take(&mut self.visuals);
        let mut next = Vec::with_capacity(plans.len());
        for plan in plans {
            match plan {
                Plan::Retain(panel) => {
                    let i = prior.iter().position(|v| v.panel() == panel).ok_or(Error::MissingPanel(panel))?;
                    next.push(prior.remove(i));
                }
                Plan::Publish(v) => {
                    if let Some(i) = prior.iter().position(|old| old.panel() == v.panel()) {
                        let old = prior.remove(i);
                        let preserve = matches!((&old, &v), (Visual::Plugins { stamp: a, .. }, Visual::Plugins { stamp: b, .. }) if a.owner == b.owner);
                        old.retire(preserve);
                    }
                    next.push(v);
                }
            }
        }
        let mut retired = Retirement::default();
        for old in &prior {
            old.retire(false);
            if old.panel() == Panel::Tools {
                retired.selection_unmounted = true;
            }
            if old.panel() == Panel::Actions {
                retired.plugin_unmounted = true;
            }
        }
        self.visuals = next;
        self.scope = scope;
        self.valid = true;
        Ok(retired)
    }

    pub fn selection(&self) -> Option<&selection::View<S>> {
        if !self.exposed() {
            return None;
        }
        if let Some(Visual::Selection { view, .. }) = self.visual(Panel::Tools) { Some(view) } else { None }
    }
    pub fn layers(&self) -> Option<Rc<LayerMount>> {
        if !self.exposed() {
            return None;
        }
        if let Some(Visual::Layers { mount, .. }) = self.visual(Panel::Layers) { Some(Rc::clone(mount)) } else { None }
    }
    pub fn plugin(&self) -> Option<&plugin::View<P>> {
        if !self.exposed() {
            return None;
        }
        if let Some(Visual::Plugins { view, .. }) = self.visual(Panel::Actions) { Some(view) } else { None }
    }
    /// Only the active, reconciled native paint/study view may be rendered.
    /// A caller still supplies the matching Host and installed BoundPanel.
    #[cfg(feature = "native-viewport")]
    pub fn paint(&self, panel: Panel) -> Option<Rc<paint::View>> {
        if !self.exposed() {
            return None;
        }
        if let Some(Visual::Paint { view }) = self.visual(panel) { Some(Rc::clone(view)) } else { None }
    }

    pub fn plugin_editor(&self) -> Option<EditorPermit> {
        if !self.exposed() {
            return None;
        }
        if let Some(Visual::Plugins { editor, .. }) = self.visual(Panel::Actions) { editor.clone() } else { None }
    }
    fn exposed(&self) -> bool {
        self.valid && self.scope == Scope::Workspace
    }
    /// Window blur/gesture-owner loss without destroying the current mount.
    /// SearchEditor's real focus-loss observer independently cancels IME draft.
    pub fn cancel_local_gestures(&self) {
        for visual in &self.visuals {
            visual.cancel_gesture();
        }
    }

    /// Root on a terminal host/registry failure. No old visual/action bank
    /// survives. External actual selection/plugin gates must also be revoked;
    /// their outstanding worker terminal receipts are intentionally retained.
    pub fn fail_closed(&mut self) {
        self.valid = false;
        for visual in &self.visuals {
            visual.retire(false);
        }
        self.visuals.clear();
        let _ = self.frame.reconcile(self.scope, Vec::new(), Vec::new());
    }

    fn check(&self) -> Result<(), Error> {
        if self.valid { Ok(()) } else { Err(Error::InvalidFrame) }
    }

    /// Root capture already redeemed; transfer exactly that action to the
    /// controller. No re-resolve by label or numeric ID and no raw click path.
    fn route(
        &mut self,
        event: EventStamp,
        scope: Scope,
        focused: Option<FocusId>,
        id: FocusId,
    ) -> Result<Routed<S, P>, Error> {
        self.check()?;
        let Some(Activated { panel, stamp, control, action }) =
            self.frame.take_after_redeem(event, scope, focused, id)?
        else {
            return Ok(Routed::Shell);
        };
        match action {
            Action::Selection(action) if panel == Panel::Tools => {
                Ok(Routed::Selection(Activated { panel, stamp, control, action }))
            }
            Action::Layer(action) if panel == Panel::Layers => {
                Ok(Routed::Layer(Activated { panel, stamp, control, action }))
            }
            Action::Plugin(action) if panel == Panel::Actions => {
                Ok(Routed::Plugin(Activated { panel, stamp, control, action }))
            }
            #[cfg(feature = "native-viewport")]
            Action::Paint(action) if is_paint_panel(panel) => {
                Ok(Routed::Paint(Activated { panel, stamp, control, action }))
            }
            _ => Err(Error::Replaced(panel)),
        }
    }

    pub fn local_after_route(
        &self,
        event: EventStamp,
        scope: Scope,
        focused: Option<FocusId>,
        id: FocusId,
    ) -> Result<Option<LocalAdmission>, Error> {
        self.check()?;
        Ok(self.frame.local_after_route(event, scope, focused, id)?)
    }
    pub fn validate_local(
        &self,
        event: EventStamp,
        scope: Scope,
        focused: Option<FocusId>,
        admission: LocalAdmission,
    ) -> Result<(), Error> {
        self.check()?;
        Ok(self.frame.validate_local(event, scope, focused, admission)?)
    }

    /// Root's existing LocalKey handler for the currently focused layer
    /// opacity Composite. Revalidate the exact LocalAdmission immediately,
    /// then transfer the real one-shot controller ticket. Pointer/assistive
    /// gestures similarly use validate_local through the N4 native renderer.
    pub fn layer_opacity_key(
        &self,
        event: EventStamp,
        scope: Scope,
        focused: Option<FocusId>,
        admission: LocalAdmission,
        key: OpacityKey,
    ) -> Result<LayerTicket, Error> {
        self.validate_local(event, scope, focused, admission)?;
        let mount = self.layers().ok_or(Error::MissingPanel(Panel::Layers))?;
        if admission.panel() != Panel::Layers || admission.stamp() != mount.stamp() {
            return Err(Error::Replaced(Panel::Layers));
        }
        Ok(mount.opacity_key(&admission, key)?)
    }

    /// Validate the actual held private plugin View stamp again, and transfer
    /// only its original domain payload. No root Origin is invented. The
    /// controller consumes Registered via its own live plugin::Gate::admit;
    /// this helper does not call or qualify any plugin worker/callback.
    pub fn plugin_action(&self, activated: Activated<PluginActivation<P>>) -> Result<PluginOutcome<P>, Error> {
        let Some(Visual::Plugins { stamp, view, .. }) = self.visual(Panel::Actions).filter(|_| self.exposed()) else {
            return Err(Error::MissingPanel(Panel::Actions));
        };
        if activated.panel != Panel::Actions
            || activated.stamp != *stamp
            || activated.action.stamp != *stamp
            || activated.control != activated.action.witness.control()
        {
            return Err(Error::Replaced(Panel::Actions));
        }
        view.validate(&activated.action.witness)?;
        match activated.action.witness.event() {
            plugin::Event::Navigate(n) => Ok(PluginOutcome::Navigate(n.clone())),
            plugin::Event::Action(ticket) => Ok(PluginOutcome::Registered(ticket.clone())),
            plugin::Event::Focus(_) => Err(Error::Replaced(Panel::Actions)),
        }
    }

    /// Consume the editor's exact committed revision from a live native
    /// subscription. Caller supplies the actual editor readback, not just the
    /// event's data repeated as proof. Preedit never reaches this route.
    pub fn plugin_query(
        &mut self,
        event: EventStamp,
        scope: Scope,
        focused: Option<FocusId>,
        edit: QueryEdit,
        editor_revision: u64,
        editor_query: &str,
    ) -> Result<plugin::Navigation, Error> {
        let admitted = self.local_after_route(event, scope, focused, edit.owner)?.ok_or(Error::StaleQuery)?;
        self.validate_local(event, scope, focused, admitted)?;
        let Some(Visual::Plugins { stamp, view, editor: Some(permit), query_revision }) =
            self.visuals.iter_mut().find(|v| v.panel() == Panel::Actions)
        else {
            return Err(Error::StaleQuery);
        };
        if admitted.panel() != Panel::Actions
            || admitted.stamp() != *stamp
            || permit.id() != edit.owner
            || !permit.is_live()
            || edit.revision != editor_revision
            || edit.query != editor_query
            || edit.revision <= *query_revision
        {
            return Err(Error::StaleQuery);
        }
        let request = view.edit_query(&edit.query)?;
        view.validate(&request)?;
        let plugin::Event::Navigate(n @ plugin::Navigation::Query(_)) = request.event() else {
            return Err(Error::StaleQuery);
        };
        *query_revision = edit.revision;
        Ok(n.clone())
    }
}

pub mod native {
    use super::*;
    use crate::native_focus::{self, Dispatch, HostIntent, NativeFocus, Route};
    use gpui::{App, Context, FocusHandle, Window};

    /// Root still supplies its real monotonically increasing window frame
    /// counter and actual NativeFocus. No independent registry or key capture.
    pub fn install<S: Copy + Eq, P: Copy + Eq>(
        panels: &mut MountedPanels<S, P>,
        focus: &mut NativeFocus,
        frame: u64,
        app: &App,
    ) -> Result<focus::BoundFrame<FocusHandle>, focus::native::InstallError> {
        panels.check().map_err(|_| focus::native::InstallError::Contribution(focus::Error::InvalidFrame))?;
        let result = focus::native::install(&mut panels.frame, focus, frame, app);
        if result.is_err() {
            focus.cancel();
            panels.fail_closed();
        }
        result
    }
    pub fn route_activation<S: Copy + Eq, P: Copy + Eq>(
        panels: &mut MountedPanels<S, P>,
        focus: &NativeFocus,
        intent: HostIntent,
    ) -> Result<Option<Routed<S, P>>, Error> {
        if let HostIntent::Activate(id) = intent {
            panels.route(focus.stamp(), focus.scope(), focus.focused(), id).map(Some)
        } else {
            Ok(None)
        }
    }
    /// Clone only the actual visual Rc and stamped binding for the existing
    /// plugin renderer's pointer/AT callback. It must not invoke plugin action
    /// or navigation directly. Keyboard came from the root capture already.
    #[derive(Clone)]
    pub struct PluginInput<P> {
        view: Rc<plugin::View<P>>,
        bound: focus::BoundPanel<FocusHandle>,
    }
    pub fn plugin_input<S: Copy + Eq, P: Copy + Eq>(
        panels: &MountedPanels<S, P>,
        bound: &focus::BoundFrame<FocusHandle>,
    ) -> Result<PluginInput<P>, Error> {
        let Some(Visual::Plugins { stamp, view, .. }) = panels.visual(Panel::Actions).filter(|_| panels.exposed())
        else {
            return Err(Error::MissingPanel(Panel::Actions));
        };
        let p = bound.panel(Panel::Actions).ok_or(Error::MissingPanel(Panel::Actions))?;
        if p.stamp() != *stamp {
            return Err(Error::Replaced(Panel::Actions));
        }
        Ok(PluginInput { view: Rc::clone(view), bound: p.clone() })
    }
    /// A real request from plugin native::render. Only pointer/AT can claim
    /// a central Registry ticket here; Keyboard is ignored because root
    /// capture already redeemed it. QueryEdit has the separate local path.
    pub fn plugin_pointer<T: 'static, P: Copy + Eq>(
        input: &PluginInput<P>,
        request: plugin::Request<P>,
        view: &mut T,
        route: focus::native::LocalRoute<'_, T>,
        window: &mut Window,
        cx: &mut Context<T>,
    ) -> Result<bool, Error> {
        if !matches!(request.origin(), Origin::Pointer | Origin::Assistive) {
            return Ok(false);
        }
        if !window.is_visible() || !window.is_window_active() || window.has_active_prompt() {
            return Ok(false);
        }
        input.view.validate(&request)?;
        let id = request.control();
        let focus = route.access;
        let dispatch: &Dispatch<T> = route.dispatch;
        let native_focus = focus(view);
        let stamp = input.bound.event_stamp();
        if native_focus.stamp() != stamp || native_focus.scope() != input.bound.scope() {
            return Err(Error::Focus(focus::Error::StaleFrame));
        }
        let original = input.bound.binding(id).ok_or(focus::Error::UnknownControl(id))?;
        let current = native_focus.binding(id).ok_or(focus::Error::MissingBinding(id))?;
        if original.control != current.control
            || original.stamp != current.stamp
            || original.handle != current.handle
            || current.handle.as_ref().is_none_or(|h| !h.is_rendered(window))
        {
            return Err(Error::Focus(focus::Error::WrongBinding(id)));
        }
        if !native_focus.native_control_ready(stamp, id, window) {
            return Ok(false);
        }
        let before = native_focus.focused();
        let result = match request.event() {
            plugin::Event::Focus(target) if *target == id => native_focus.request_focus(stamp, id, request.origin()),
            plugin::Event::Action(_) | plugin::Event::Navigate(_) => {
                native_focus.pointer_or_assistive(stamp, id, request.origin())
            }
            _ => return Ok(false),
        };
        if !matches!(result, Route::Activate(_) | Route::Focus(Some(_))) {
            return Ok(false);
        }
        // Keep the original ticket sealed through the shared native delivery's
        // FocusChanged callback. Equal frame/ID does not prove cancellation
        // did not occur; only the live Registry can redeem the exact receipt.
        Ok(native_focus::deliver(view, focus, result, before, dispatch, window, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        focus_accessibility::{OwnerEpoch, Role},
        layer_focus_bridge::{Domain, LayerFocusIds, Surface as LayerSurface},
        layer_inspector_view as layer_view, layers_panel as layer,
        layout::{Layout, ShellLayout},
        native_focus::workspace_triggers,
    };
    use std::{fmt::Debug, sync::Arc};
    type Check<T = ()> = Result<T, String>;
    fn ok<T, E: Debug>(r: Result<T, E>) -> Check<T> {
        r.map_err(|e| format!("{e:?}"))
    }
    fn some<T>(v: Option<T>, context: &str) -> Check<T> {
        v.ok_or_else(|| format!("missing {context}"))
    }
    const SHELL: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN);
    const TOOLS: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN.saturating_add(1));
    const LAYERS: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN.saturating_add(2));
    const PLUGINS: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN.saturating_add(3));
    const MODAL: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN.saturating_add(4));
    const NEXT: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN.saturating_add(5));
    fn shell() -> Vec<Control> {
        workspace_triggers(SHELL, "Workspace".into(), "Features".into(), 0).to_vec()
    }
    fn surface(layout: Layout, drawer: Option<Panel>) -> Surface {
        let plan = ShellLayout { layout, ..ShellLayout::default() }.plan(1280, 800);
        // Actual measured fixture content width for an explicitly opened Tools
        // drawer; otherwise the real plan's rail width (56 in Studio).
        Surface {
            plan,
            drawer,
            selection_width: if drawer == Some(Panel::Tools) { Some(300) } else { Some(plan.rail_width) },
        }
    }
    fn observation() -> Check<selection::Observation<u64>> {
        Ok(selection::Observation {
            owner: 7,
            sequence: NonZeroU64::MIN,
            options: ok(selection::Options::new(selection::Source::Automatic, 3))?,
            has_reference: false,
            mode: selection::Mode::Automatic,
            ready: true,
        })
    }
    fn selection_view(gate: &mut selection::Gate<u64>, owner: OwnerEpoch) -> Check<Rc<selection::View<u64>>> {
        let o = observation()?;
        Ok(Rc::new(ok(gate.project(Some((o.owner, o.sequence)), Some(o), owner, Scope::Workspace))?))
    }
    struct Source;
    impl layer::LayerSource for Source {
        fn read_layers(&self) -> Result<layer::ReadState, layer::Disabled> {
            Ok(layer::ReadState {
                revision: 1,
                model: false,
                rows: vec![layer::LayerRow {
                    id: 1,
                    name: "Paint".into(),
                    kind: layer::Kind::Paint,
                    parent: None,
                    depth: 0,
                    collapsed: false,
                    current: true,
                    picked: false,
                    visible: true,
                    soloed_out: false,
                    locked: false,
                    opacity: 0.5,
                    blend: 7,
                    alpha_lock: false,
                    clipped: false,
                    can_clip: false,
                    reference: false,
                    assisted: false,
                    private: false,
                    text: false,
                    plugin_kind: None,
                    filter: None,
                    label: None,
                }],
                modes: vec![layer::BlendChoice { id: 7, label: "Normal".into() }],
                solo: None,
                background_visible: true,
                can_add: true,
                can_undo: false,
                can_redo: false,
            })
        }
        // No artwork mutation is simulated or performed here.
        fn apply(&self, _: layer::CoreCall) -> Result<(), layer::Disabled> {
            Err(layer::Disabled::CoreRefused)
        }
    }
    fn layer_mount() -> Check<(Rc<LayerMount>, Option<Contribution<LayerActivation>>)> {
        let source = Arc::new(Source);
        let mut inspector = ok(layer::Inspector::new(&source))?;
        let snapshot = ok(inspector.refresh(layer::Context::Ready))?;
        let mut ids = LayerFocusIds::new(LAYERS, Domain::Artwork);
        let layer = ok(ids.artwork(
            PanelStamp { owner: LAYERS, publication: NonZeroU64::MIN },
            LayerSurface {
                namespace: "fixture-layers",
                geometry: layer_view::Geometry::new(400.),
                scope: Scope::Workspace,
                tab_base: 200,
                visible: true,
                blend_expanded: false,
            },
            snapshot,
            None,
        ))?;
        Ok((Rc::new(layer.mount), layer.contribution))
    }
    struct PluginHost(bool);
    impl plugin::Host<u64> for PluginHost {
        fn qualification(&self, _: u64, _: &plugin::ActionIdentity) -> plugin::Qualification {
            if self.0 { plugin::Qualification::Ready } else { plugin::Qualification::Unqualified }
        }
    }
    fn inventory() -> Check<plugin::Inventory> {
        let action = plugin::ActionDescription {
            key: "art.example.card".into(),
            label: "Card".into(),
            place: plugin::Place::Card,
        };
        ok(plugin::Inventory::from_readout(plugin::Readout {
            before: 1,
            after: 1,
            restricted: false,
            safe_mode_pending: false,
            commands: vec![],
            plugins: vec![plugin::Installed {
                id: "art.example".into(),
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
                evidence: plugin::Evidence::Registered(plugin::Registration { menu: 5, command: 6 }),
            }],
        }))
    }
    fn plugin_view(
        gate: &mut plugin::Gate<u64>,
        inv: &plugin::Inventory,
        owner: OwnerEpoch,
        qualified: bool,
    ) -> Check<Rc<plugin::View<u64>>> {
        let mut state = plugin::State::default();
        state.navigate(plugin::Navigation::Detail(plugin::Detail::Actions));
        Ok(Rc::new(ok(gate.project(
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
            &PluginHost(qualified),
        ))?))
    }

    #[test]
    fn actual_tools_drawer_and_layer_dock_share_root_and_retire_on_real_layout_switch() -> Check {
        let mut selection_gate = selection::Gate::default();
        let selected = selection_view(&mut selection_gate, TOOLS)?;
        let (layer, contribution) = layer_mount()?;
        let layer_count = some(contribution.as_ref(), "layer contribution")?.controls().count();
        let mut panels = MountedPanels::<u64, u64>::default();
        let work = surface(Layout::Studio, None);
        assert_eq!(work.plan.rail_width, 56);
        assert!(!work.contains(Panel::Tools) && work.contains(Panel::Layers) && !work.contains(Panel::Actions));
        let drawer = surface(Layout::Studio, Some(Panel::Tools));
        assert!(drawer.contains(Panel::Tools) && !drawer.contains(Panel::Layers));
        assert_eq!(
            ok(panels.reconcile(
                drawer,
                Scope::Workspace,
                shell(),
                vec![Update::Selection { view: Rc::clone(&selected), tab_base: 100 }]
            ))?,
            Retirement::default()
        );
        let controls = ok(panels.frame.controls())?;
        assert_eq!(controls.len(), shell().len() + selected.controls().len());
        assert!(controls.iter().any(|c| c.id.owner == TOOLS));
        assert!(!controls.iter().any(|c| c.id.owner == LAYERS));
        let id = some(controls.iter().find(|c| c.id.owner == TOOLS && c.enabled), "selection control")?.id;
        let event = crate::focus_accessibility::FocusModel::default().stamp();
        assert!(matches!(
            panels.route(event, Scope::Workspace, Some(id), id),
            Err(Error::Focus(focus::Error::StaleFrame))
        ));
        assert_eq!(some(panels.selection(), "mounted selection")?.publication(), selected.publication());
        ok(panels.reconcile(drawer, Scope::Workspace, shell(), vec![Update::Retain(Panel::Tools)]))?;
        assert_eq!(ok(panels.frame.controls())?, controls);
        let retired = ok(panels.reconcile(
            work,
            Scope::Workspace,
            shell(),
            vec![Update::Layers { mount: Rc::clone(&layer), contribution }],
        ))?;
        assert!(retired.selection_unmounted && !retired.plugin_unmounted);
        retired.revoke(&mut selection_gate, &mut plugin::Gate::<u64>::default());
        assert!(panels.selection().is_none());
        assert!(Rc::ptr_eq(&some(panels.layers(), "mounted layers")?, &layer));
        let controls = ok(panels.frame.controls())?;
        assert_eq!(controls.len(), shell().len() + layer_count);
        assert!(controls.iter().any(|c| c.id.owner == LAYERS));
        assert!(!controls.iter().any(|c| c.id.owner == TOOLS));
        let retired = ok(panels.reconcile(surface(Layout::Canvas, None), Scope::Workspace, shell(), vec![]))?;
        assert_eq!(retired, Retirement::default());
        assert!(panels.layers().is_none());
        assert_eq!(ok(panels.frame.controls())?, shell());
        assert!(matches!(
            panels.reconcile(work, Scope::Workspace, shell(), vec![Update::Retain(Panel::Layers)]),
            Err(Error::MissingPanel(Panel::Layers))
        ));
        Ok(())
    }

    #[test]
    fn actual_plugin_drawer_cover_preserves_editor_permit_then_unmount_revokes_it() -> Check {
        let inv = inventory()?;
        let mut gate = plugin::Gate::default();
        let view = plugin_view(&mut gate, &inv, PLUGINS, false)?;
        let drawer = surface(Layout::Studio, Some(Panel::Actions));
        assert!(!drawer.contains(Panel::Layers));
        let mut panels = MountedPanels::<u64, u64>::default();
        ok(panels.reconcile(
            drawer,
            Scope::Workspace,
            shell(),
            vec![Update::Plugins { view: Rc::clone(&view), tab_base: 100 }],
        ))?;
        let permit = some(panels.plugin_editor(), "actual editor permit")?;
        assert!(permit.is_live());
        let controls = ok(panels.frame.controls())?;
        assert!(controls.iter().any(|c| c.id == view.search_id() && c.role == Role::TextField));
        assert!(!controls.iter().any(|c| c.label_key == "plugin-inspector.registered-action"));
        // Covered workspace registration retained strictly for focus restore;
        // actual native bound panels are absent (Frame binding tested there).
        ok(panels.reconcile(drawer, Scope::Modal(MODAL), shell(), vec![Update::Retain(Panel::Actions)]))?;
        assert!(panels.plugin().is_none() && panels.plugin_editor().is_none());
        assert!(permit.is_live()); // Native SearchEditor blur handles preedit cancellation.
        assert_eq!(ok(panels.frame.controls())?, controls);
        ok(panels.reconcile(drawer, Scope::Workspace, shell(), vec![Update::Retain(Panel::Actions)]))?;
        assert_eq!(some(panels.plugin(), "restored plugin")?.search_id(), permit.id());
        let restored = some(panels.plugin_editor(), "restored permit")?;
        assert!(restored.is_live());
        let retired = ok(panels.reconcile(surface(Layout::Studio, None), Scope::Workspace, shell(), vec![]))?;
        assert!(retired.plugin_unmounted);
        retired.revoke(&mut selection::Gate::<u64>::default(), &mut gate);
        assert!(!permit.is_live() && !restored.is_live());
        assert!(panels.plugin().is_none());
        Ok(())
    }

    #[test]
    fn plugin_reprojection_requires_new_real_view_and_retires_editor_on_error() -> Check {
        let inv = inventory()?;
        let mut gate = plugin::Gate::default();
        let v = plugin_view(&mut gate, &inv, PLUGINS, false)?;
        let drawer = surface(Layout::Studio, Some(Panel::Actions));
        let mut panels = MountedPanels::<u64, u64>::default();
        ok(panels.reconcile(
            drawer,
            Scope::Workspace,
            shell(),
            vec![Update::Plugins { view: Rc::clone(&v), tab_base: 100 }],
        ))?;
        let permit = some(panels.plugin_editor(), "permit")?;
        let newer = plugin_view(&mut gate, &inv, PLUGINS, false)?;
        ok(panels.reconcile(
            drawer,
            Scope::Workspace,
            shell(),
            vec![Update::Plugins { view: Rc::clone(&newer), tab_base: 100 }],
        ))?;
        assert!(permit.is_live());
        assert_eq!(some(panels.plugin_editor(), "same editor")?.id(), permit.id());
        // The View carries private Gate publication identity: handing the
        // exact same View again is not a fresh worker/controller projection.
        assert!(matches!(
            panels.reconcile(drawer, Scope::Workspace, shell(), vec![Update::Plugins { view: newer, tab_base: 100 }]),
            Err(Error::Replaced(Panel::Actions))
        ));
        assert!(!permit.is_live());
        assert!(panels.plugin().is_none());
        assert!(matches!(panels.check(), Err(Error::InvalidFrame)));
        // Actual new owner is required after a fail-closed disposal.
        let fresh = plugin_view(&mut gate, &inv, NEXT, false)?;
        ok(panels.reconcile(drawer, Scope::Workspace, shell(), vec![Update::Plugins { view: fresh, tab_base: 100 }]))?;
        assert_ne!(some(panels.plugin_editor(), "fresh editor")?.id(), permit.id());
        Ok(())
    }

    #[test]
    fn hidden_tools_or_plugin_views_cannot_contribute_or_expose_actions() -> Check {
        let mut selection_gate = selection::Gate::default();
        let selected = selection_view(&mut selection_gate, TOOLS)?;
        let mut panels = MountedPanels::<u64, u64>::default();
        assert!(matches!(
            panels.reconcile(
                surface(Layout::Canvas, None),
                Scope::Workspace,
                shell(),
                vec![Update::Selection { view: selected, tab_base: 100 }]
            ),
            Err(Error::Hidden(Panel::Tools))
        ));
        assert!(panels.selection().is_none());
        let inv = inventory()?;
        let v = plugin_view(&mut plugin::Gate::default(), &inv, PLUGINS, true)?;
        assert!(matches!(
            panels.reconcile(
                surface(Layout::Studio, None),
                Scope::Workspace,
                shell(),
                vec![Update::Plugins { view: v, tab_base: 100 }]
            ),
            Err(Error::Hidden(Panel::Actions))
        ));
        assert!(panels.plugin().is_none());
        Ok(())
    }

    #[test]
    fn drop_revokes_retained_layer_local_bank_and_covered_plugin_editor() -> Check {
        let (layer, contribution) = layer_mount()?;
        assert!(layer.publication_live());
        let mut panels = MountedPanels::<u64, u64>::default();
        ok(panels.reconcile(
            surface(Layout::Studio, None),
            Scope::Workspace,
            shell(),
            vec![Update::Layers { mount: Rc::clone(&layer), contribution }],
        ))?;
        let external = some(panels.layers(), "external native layer Rc")?;
        assert!(external.publication_live());
        // Simulate the real owner's composition replacement/destructor while
        // native callbacks still hold the old property/row mount.
        drop(panels);
        assert!(!layer.publication_live());
        assert!(!external.publication_live());

        let inv = inventory()?;
        let view = plugin_view(&mut plugin::Gate::default(), &inv, PLUGINS, false)?;
        let drawer = surface(Layout::Studio, Some(Panel::Actions));
        let mut panels = MountedPanels::<u64, u64>::default();
        ok(panels.reconcile(drawer, Scope::Workspace, shell(), vec![Update::Plugins { view, tab_base: 100 }]))?;
        let permit = some(panels.plugin_editor(), "external native editor permit")?;
        let mut buffer = crate::search_editor::QueryBuffer::new(permit.clone(), "old");
        assert_eq!(buffer.preedit(None, "仮", None), crate::search_editor::Effect::Preview);
        ok(panels.reconcile(drawer, Scope::Modal(MODAL), shell(), vec![Update::Retain(Panel::Actions)]))?;
        assert!(permit.is_live()); // a temporary cover only retains the logical editor owner
        drop(panels); // actual final disposal, not a temporary hide
        assert!(!permit.is_live());
        assert_eq!(buffer.replace(None, "late"), crate::search_editor::Effect::Rejected);
        assert_eq!(buffer.committed_text(), "old");
        Ok(())
    }

    #[test]
    fn externally_retired_layer_or_editor_cannot_register_or_retain_live_focus_controls() -> Check {
        let (mount, contribution) = layer_mount()?;
        let mut panels = MountedPanels::<u64, u64>::default();
        let work = surface(Layout::Studio, None);
        ok(panels.reconcile(
            work,
            Scope::Workspace,
            shell(),
            vec![Update::Layers { mount: Rc::clone(&mount), contribution }],
        ))?;
        assert!(mount.publication_live());
        mount.retire(); // actual serialized controller invalidates its local UI bank
        assert!(matches!(
            panels.reconcile(work, Scope::Workspace, shell(), vec![Update::Retain(Panel::Layers)]),
            Err(Error::Replaced(Panel::Layers))
        ));
        assert!(panels.layers().is_none());

        let (mount, _original_contribution) = layer_mount()?;
        assert!(mount.publication_live());
        let mut panels = MountedPanels::<u64, u64>::default();
        assert!(matches!(
            panels.reconcile(
                work,
                Scope::Workspace,
                shell(),
                vec![Update::Layers { mount: Rc::clone(&mount), contribution: None }]
            ),
            Err(Error::MissingContribution)
        ));
        assert!(!mount.publication_live());
        assert!(panels.layers().is_none());

        let inv = inventory()?;
        let view = plugin_view(&mut plugin::Gate::default(), &inv, PLUGINS, false)?;
        let drawer = surface(Layout::Studio, Some(Panel::Actions));
        let mut panels = MountedPanels::<u64, u64>::default();
        ok(panels.reconcile(drawer, Scope::Workspace, shell(), vec![Update::Plugins { view, tab_base: 100 }]))?;
        let permit = some(panels.plugin_editor(), "editor permit")?;
        permit.revoke(); // real external editor retired before a layout repaint
        assert!(matches!(
            panels.reconcile(drawer, Scope::Workspace, shell(), vec![Update::Retain(Panel::Actions)]),
            Err(Error::Replaced(Panel::Actions))
        ));
        assert!(panels.plugin().is_none());
        Ok(())
    }
}
