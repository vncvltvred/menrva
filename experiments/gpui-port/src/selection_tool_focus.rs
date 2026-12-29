//! The Automatic selection Tools panel contributes its original sealed
//! actions to the window's single native focus registry. No local keyboard,
//! pointer or accessibility activation route is installed here.

use crate::{
    layout::Panel,
    panel_focus_contribution::{Activated, BoundPanel, Contribution, Entry, Error as FocusError, PanelStamp},
    selection_tool_view::{Accepted, Captured, Gate, Observation, Refusal, View},
};

pub fn stamp<Owner: Copy>(view: &View<Owner>) -> PanelStamp {
    PanelStamp { owner: view.focus_owner(), publication: view.publication() }
}

/// Publish only when the Tools panel is actually mounted. Closed, hidden or
/// overflow-only choices contribute nothing; disabled visible choices are
/// semantic controls with no activation slot or focus handle.
pub fn contribute<Owner: Copy>(view: &View<Owner>, tab_base: u32) -> Result<Contribution<Captured<Owner>>, FocusError> {
    let entries = view
        .controls()
        .into_iter()
        .map(|control| {
            let activation = if control.enabled {
                Some(view.capture(control.id).map_err(|_| FocusError::InvalidControl(control.id))?)
            } else {
                None
            };
            Ok(Entry { control, activation })
        })
        .collect::<Result<Vec<_>, FocusError>>()?;
    Contribution::new(Panel::Tools, stamp(view), view.scope(), tab_base, entries)
}

/// Transfer the original activation only from the shared Frame's
/// take_after_redeem/route_activation result. The currently redeemed control
/// is not re-resolved into an action from a newer selection observation.
/// Central HostIntent does not report input modality, and the option intent
/// is modality-independent, so this receipt has no fabricated Origin.
pub fn after_activation<Owner: Copy + Eq>(
    gate: &mut Gate<Owner>,
    activated: Activated<Captured<Owner>>,
    live: Observation<Owner>,
) -> Result<Accepted<Owner>, Refusal> {
    if activated.panel != Panel::Tools
        || activated.control != activated.action.control()
        || activated.stamp.owner != activated.control.owner
        || activated.stamp.publication != activated.action.publication()
    {
        return Err(Refusal::Stale);
    }
    gate.admit_captured(activated.action, activated.control, live)
}

/// Verify the actual bound registry controls before attaching their handles.
/// Global tab order is established by the shared contribution; it is not
/// compared against the view's original local ordering.
pub fn check_binding<Owner: Copy, H: Clone + Eq>(view: &View<Owner>, bound: &BoundPanel<H>) -> Result<(), FocusError> {
    if bound.panel() != Panel::Tools || bound.stamp() != stamp(view) || bound.scope() != view.scope() {
        return Err(FocusError::StalePublication(view.focus_owner()));
    }
    let controls = view.controls();
    for c in &controls {
        let b = bound.binding(c.id).ok_or(FocusError::MissingBinding(c.id))?;
        if b.control.id != c.id
            || b.control.scope != c.scope
            || b.control.role != c.role
            || b.control.label != c.label
            || b.control.label_key != c.label_key
            || b.control.visible != c.visible
            || b.control.enabled != c.enabled
            || b.handle.is_some() != c.enabled
        {
            return Err(FocusError::WrongBinding(c.id));
        }
    }
    if bound.focus_handles().len() != controls.iter().filter(|c| c.enabled).count() {
        return Err(FocusError::StalePublication(view.focus_owner()));
    }
    Ok(())
}

pub mod native {
    use super::*;
    use crate::{
        native_focus::{Access, Dispatch, FocusColours, Presentation},
        panel_chrome::PanelTokens,
        panel_focus_contribution::native::decorate,
        selection_tool_view::{Row, Widget},
    };
    use gpui::{Context, Div, FocusHandle, Role, Stateful, Toggled, div, prelude::*, px, rgb};
    use std::rc::Rc;

    pub struct Parts<'a, Owner> {
        pub view: &'a View<Owner>,
        pub bound: &'a BoundPanel<FocusHandle>,
        pub tokens: PanelTokens,
        pub width: u32,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum RenderError {
        BodyTooSmall,
        Focus(FocusError),
    }

    fn row<T: 'static, Owner: Copy>(
        parts: &Parts<'_, Owner>,
        row: Row,
        access: Access<T>,
        dispatch: Dispatch<T>,
        cx: &Context<T>,
    ) -> Result<Stateful<Div>, RenderError> {
        let c = parts.tokens;
        let source = matches!(row.widget, Widget::Automatic | Widget::Active | Widget::Reference);
        let mut base = div()
            .min_h(px(44.))
            .min_w(px(44.))
            .w_full()
            .flex_shrink_0()
            .flex()
            .flex_col()
            .justify_center()
            .px_2()
            .py_1()
            .rounded_md()
            .bg(rgb(c.recessed))
            .text_sm()
            .text_color(rgb(if row.availability.is_ok() || row.selected { c.text } else { c.secondary }))
            .child(if row.selected {
                format!("{} · selected", row.widget.label())
            } else {
                row.widget.label().to_owned()
            });
        if let Err(reason) = row.availability {
            base = base.child(div().text_xs().text_color(rgb(c.secondary)).child(reason.reason()));
        }
        let presentation = Presentation {
            role: Role::Button,
            selected: None,
            disabled_description: row.availability.err().map(Refusal::reason),
            colours: FocusColours { normal_edge: c.divider, focused_edge: c.focus },
        };
        let mut element =
            decorate(base, parts.bound, row.id, presentation, access, dispatch, cx).map_err(RenderError::Focus)?;
        if source {
            element = element.aria_toggled(if row.selected { Toggled::True } else { Toggled::False });
        }
        Ok(element)
    }

    /// Only the central binding decorates focus, mouse/touch and AT routes.
    /// The root capture consumes keyboard once; there are no duplicate local
    /// callbacks or synthetic keyboard clicks.
    pub fn render<T: 'static, Owner: Copy>(
        parts: Parts<'_, Owner>,
        access: Access<T>,
        dispatch: Dispatch<T>,
        cx: &Context<T>,
    ) -> Result<Stateful<Div>, RenderError> {
        if parts.width < 180 {
            return Err(RenderError::BodyTooSmall);
        }
        check_binding(parts.view, parts.bound).map_err(RenderError::Focus)?;
        let v = parts.view;
        let c = parts.tokens;
        let stable = format!("selection-wand-{}", v.focus_owner().0.get());
        let mut root = div()
            .id(stable.clone())
            .accessibility_id(stable)
            .role(Role::Group)
            .aria_label("Automatic selection options")
            .w(px(parts.width as f32))
            .min_w_0()
            .min_h_0()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_2()
            .p_2()
            .bg(rgb(c.surface))
            .text_color(rgb(c.text))
            .child(div().text_sm().child("Automatic selection"))
            .child(
                div()
                    .text_xs()
                    .text_color(rgb(c.secondary))
                    .child("Gap closure is measured in canvas pixels; it does not paint or close ColorDrop gaps."),
            );
        let gap = v.observation().map_or_else(
            || "Awaiting artwork options".into(),
            |o| {
                if o.options.gap() == 0 {
                    "Close gaps: None".into()
                } else {
                    format!("Close gaps: {} px", o.options.gap())
                }
            },
        );
        root = root.child(div().text_sm().child(gap));
        for item in v.rows().iter().copied().filter(|r| matches!(r.widget, Widget::GapDown | Widget::GapUp)) {
            root = root.child(row(&parts, item, access, Rc::clone(&dispatch), cx)?);
        }
        root = root.child(div().text_sm().child("Sample layer"));
        for item in v
            .rows()
            .iter()
            .copied()
            .filter(|r| matches!(r.widget, Widget::Automatic | Widget::Active | Widget::Reference))
        {
            root = root.child(row(&parts, item, access, Rc::clone(&dispatch), cx)?);
        }
        Ok(root.child(div().text_xs().text_color(rgb(c.secondary)).child("Automatic uses the reference layer when designated; otherwise it uses the active layer."))
            .child(div().text_xs().text_color(rgb(c.secondary)).child("Threshold and Continue Fill controls require the separate selection gesture owner and are not available here.")))
    }
}
/// The actual core option route is separate from native focus callbacks.
#[cfg(feature = "core-adapter")]
pub mod worker {
    use crate::{
        dispatch::SessionToken,
        document_session::{HostWork, Phase, Snapshot, Stamp},
        selection_tool_view::{Accepted, Mode, Observation, Options, Refusal, core_adapter},
    };
    use menrva_core::CanvasSession;
    use std::{
        marker::PhantomData,
        num::NonZeroU64,
        rc::Rc,
        sync::{Arc, Weak},
    };

    /// Actual mode ownership supplied by the worker host. A bare paint tool
    /// selection or an opened inspector is not a qualified Automatic mode.
    pub trait Host {
        fn mode(&self, _owner: SessionToken, _session: &CanvasSession) -> Mode {
            Mode::Unknown
        }
        fn work(&self) -> HostWork {
            HostWork::Outstanding
        }
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Outcome {
        /// Core returned the exact requested options. Not a mask or undo receipt.
        OptionsConfirmed(Options),
        /// Nothing submitted to core.
        Refused(Refusal),
        /// Setter was called but authoritative option/reference readback failed.
        /// Do not replay or pretend a rollback.
        Unconfirmed,
    }
    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Terminal {
        pub publication: NonZeroU64,
        pub reviewed: Stamp,
        pub outcome: Outcome,
    }

    /// Construct only on the serialized document owner from its exact
    /// attached CanvasSession, not frame_source (renderer-only).
    /// No UI element or event pump belongs in this owner.
    pub struct Binding {
        owner: SessionToken,
        session: Weak<CanvasSession>,
        sequence: u64,
        latest: Option<Observation<Stamp>>,
        _worker_local: PhantomData<Rc<()>>,
    }

    fn ready(snapshot: &Snapshot, host: HostWork) -> bool {
        let busy = &snapshot.busy;
        snapshot.phase == Phase::Active
            && busy.queued == (0, 0)
            && busy.returned_actions == 0
            && !busy.input_unsettled
            && !busy.editor_open
            && busy.export_stage.is_empty()
            && busy.canvas_error.is_none()
            && host == HostWork::Settled
    }

    impl Binding {
        pub fn new(owner: SessionToken, session: &Arc<CanvasSession>) -> Self {
            Self { owner, session: Arc::downgrade(session), sequence: 0, latest: None, _worker_local: PhantomData }
        }
        fn belongs(&self, session: &Arc<CanvasSession>, snapshot: &Snapshot) -> bool {
            self.owner == snapshot.stamp.token() && self.session.ptr_eq(&Arc::downgrade(session))
        }
        /// Called on the worker. If the real host has not provided Automatic
        /// mode ownership, the result remains read-only.
        pub fn observe(
            &mut self,
            session: &Arc<CanvasSession>,
            snapshot: &Snapshot,
            host: &impl Host,
        ) -> Result<Observation<Stamp>, Refusal> {
            self.latest = None;
            if !self.belongs(session, snapshot) {
                return Err(Refusal::Stale);
            }
            let sequence = self.sequence.checked_add(1).and_then(NonZeroU64::new).ok_or(Refusal::Exhausted)?;
            self.sequence = sequence.get();
            let mode = host.mode(self.owner, session);
            let observed = core_adapter::read(session, snapshot.stamp, sequence, mode, ready(snapshot, host.work()))?;
            self.latest = Some(observed);
            Ok(observed)
        }

        /// Revalidates the exact original observation, live mode, current
        /// snapshot, source options/reference and session. The core setter
        /// may take back an unfinished preview; it is never invoked by focus.
        pub fn apply(
            &mut self,
            accepted: Accepted<Stamp>,
            session: &Arc<CanvasSession>,
            snapshot: &Snapshot,
            host: &impl Host,
        ) -> Terminal {
            let publication = accepted.publication();
            let old = accepted.observation();
            let reviewed = old.owner;
            let result = (|| {
                if !self.belongs(session, snapshot) || reviewed != snapshot.stamp || self.latest != Some(old) {
                    return Err(Refusal::Stale);
                }
                let mode = host.mode(self.owner, session);
                let live =
                    core_adapter::read(session, snapshot.stamp, old.sequence, mode, ready(snapshot, host.work()))?;
                let next = accepted.redeem(live)?;
                // Invalidate the exact review before the only mutation call.
                self.latest = None;
                let pair = core_adapter::options(next);
                session.set_wand_options(pair.source, pair.gap);
                // The setter has no success boolean. Compare actual option
                // and reference readback. Fresh document Stamp and sequence
                // are obtained by the worker in a separate observe call.
                let actual = core_adapter::read(
                    session,
                    snapshot.stamp,
                    old.sequence,
                    host.mode(self.owner, session),
                    ready(snapshot, host.work()),
                );
                if actual.is_ok_and(|after| {
                    after.options == next
                        && after.has_reference == old.has_reference
                        && after.mode == Mode::Automatic
                        && after.ready
                }) {
                    Ok(Outcome::OptionsConfirmed(next))
                } else {
                    Ok(Outcome::Unconfirmed)
                }
            })();
            Terminal { publication, reviewed, outcome: result.unwrap_or_else(Outcome::Refused) }
        }
    }
}
