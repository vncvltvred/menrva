//! Worker-local admission of an already reviewed, installed plugin menu receipt.
//! No plugin launch, installation, generic command-by-name route or UI callback.
//! Core's bool is queue admission, not evidence that the effect has completed.

use crate::{
    dispatch::SessionToken,
    document_session::{Busy, HostWork, Phase, Snapshot, Stamp},
    plugin_inspector_view::{ActionIdentity, Place, core_adapter::BoundReceipt},
};
use menrva_core::{CanvasSession, Plugins};
use std::{
    marker::PhantomData,
    panic::{RefUnwindSafe, UnwindSafe},
    rc::Rc,
    sync::{Arc, Weak},
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    ForeignOwner,
    ForeignManager,
    ForeignSession,
    StaleDocument,
    InactiveDocument,
    InputBusy,
    EditorOpen,
    ExportBusy,
    CanvasError,
    HostBusy,
    HostUnqualified,
    RestrictedUnqualified,
    NotRegisteredCard,
    SafeModePending,
    StaleRegistration,
    CoreRefused,
    Exhausted,
}

// End the exported auto-trait graph at the original receipt. Callers can
// inspect its identity, but only dispatch can move it out for revalidation.
// Keep the concrete receipt's thread and unwind guarantees at this boundary.
trait RegisteredReceipt: Send + Sync + UnwindSafe + RefUnwindSafe {
    fn identity(&self) -> &ActionIdentity;
    fn into_bound(self: Box<Self>) -> BoundReceipt<SessionToken>;
}

impl RegisteredReceipt for BoundReceipt<SessionToken>
where
    Weak<CanvasSession>: Send,
{
    fn identity(&self) -> &ActionIdentity {
        BoundReceipt::identity(self)
    }

    fn into_bound(self: Box<Self>) -> BoundReceipt<SessionToken> {
        *self
    }
}

/// This type cannot be constructed from a label, command name, user-provided
/// script or manifest action. The inspector already consumed its UI ticket.
///
/// The manager and both callback hosts reach the artwork through a weak
/// session. Check that edge here so each `Send` proof can reuse it without
/// expanding the session's GPU graph deep inside the receipt.
///
/// A separate crate can check the transfer without first naming a session.
///
/// ```
/// use menrva_gpui_experiment::plugin_command_admission::Invocation;
///
/// fn assert_send<T: Send>() {}
/// assert_send::<Invocation>();
///
/// fn assert_other_traits<T: Sync + Unpin + std::panic::UnwindSafe + std::panic::RefUnwindSafe + 'static>() {}
/// assert_other_traits::<Invocation>();
/// ```
#[must_use]
pub struct Invocation
where
    Weak<CanvasSession>: Send,
{
    reviewed: Stamp,
    receipt: Box<dyn RegisteredReceipt>,
}

impl Invocation {
    pub fn new(reviewed: Stamp, receipt: BoundReceipt<SessionToken>) -> Result<Self, Refusal> {
        if reviewed.token() != receipt.owner() {
            return Err(Refusal::ForeignOwner);
        }
        registered_card(receipt.identity())?;
        Ok(Self { reviewed, receipt: Box::new(receipt) })
    }

    pub fn identity(&self) -> &ActionIdentity {
        self.receipt.identity()
    }
}

// A real core-enabled build must type-check the one-shot original receipt as
// Send; no unsafe implementation or reconstructed transport is allowed.
const _: fn() = || {
    fn assert_send<T: Send>() {}
    assert_send::<BoundReceipt<SessionToken>>();
    assert_send::<Invocation>();
};

fn registered_card(identity: &ActionIdentity) -> Result<(), Refusal> {
    // The core target registration is zero for an App or Missing target.
    // Those need their own typed application command admission, not this path.
    if identity.description.place != Place::Card
        || identity.registration.menu == 0
        || identity.registration.command == 0
    {
        return Err(Refusal::NotRegisteredCard);
    }
    Ok(())
}

fn review_snapshot(reviewed: Stamp, current: &Snapshot, host_work: HostWork) -> Result<(), Refusal> {
    if reviewed.token() != current.stamp.token() {
        return Err(Refusal::ForeignOwner);
    }
    if current.phase != Phase::Active {
        return Err(Refusal::InactiveDocument);
    }
    if current.stamp != reviewed {
        return Err(Refusal::StaleDocument);
    }
    review_busy(&current.busy, host_work)
}

fn review_busy(busy: &Busy, host_work: HostWork) -> Result<(), Refusal> {
    if busy.queued.0 != 0 || busy.queued.1 != 0 || busy.returned_actions != 0 || busy.input_unsettled {
        return Err(Refusal::InputBusy);
    }
    if busy.editor_open {
        return Err(Refusal::EditorOpen);
    }
    if !busy.export_stage.is_empty() {
        return Err(Refusal::ExportBusy);
    }
    if busy.canvas_error.is_some() {
        return Err(Refusal::CanvasError);
    }
    if host_work != HostWork::Settled {
        return Err(Refusal::HostBusy);
    }
    Ok(())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Qualification {
    /// Host lacks a qualified lifecycle for the exact plugin callback.
    Unqualified,
    Busy,
    /// The actual host owns the async plugin work, side effects and handoff.
    Ready,
}

/// Implement on the actual document worker's platform/action host only.
/// The source and target may be different plugin hosts. Core's public
/// inventory does not independently prove restricted target provenance or
/// completion. The default is deliberately unavailable.
pub trait Host {
    fn work(&self) -> HostWork;
    fn qualify(&self, _owner: SessionToken, _identity: &ActionIdentity) -> Qualification {
        Qualification::Unqualified
    }
    fn restricted_qualified(&self, _owner: SessionToken, _identity: &ActionIdentity) -> bool {
        false
    }
    /// Return true only on a real terminal witness for this exact pending
    /// request: no outstanding plugin callbacks, platform commands, deferred
    /// effects, or work capable of referring to its artwork. A redraw,
    /// accepted queue bool or elapsed timer is not a terminal witness.
    fn completed(&mut self, _pending: &Pending) -> bool {
        false
    }
}

#[derive(Debug)]
pub struct Pending {
    owner: SessionToken,
    serial: u64,
    identity: ActionIdentity,
}

impl Pending {
    pub fn owner(&self) -> SessionToken {
        self.owner
    }
    pub fn serial(&self) -> u64 {
        self.serial
    }
    pub fn identity(&self) -> &ActionIdentity {
        &self.identity
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dispatch {
    /// Core accepted the registered callback for queueing. Nothing here
    /// asserts its effect, success, or continued registration.
    QueuedUnconfirmed { serial: u64 },
}

/// Construct on the exact worker that already owns the attached art and
/// manager. The constructor does not install, attach or call plugins. Never
/// construct from the document renderer's observation-only frame_source.
pub struct Admission {
    owner: SessionToken,
    manager: Weak<Plugins>,
    session: Weak<CanvasSession>,
    serial: u64,
    pending: Option<Pending>,
    // Even if the core receipt is Send, dispatch stays on the owning worker.
    _worker_local: PhantomData<Rc<()>>,
}

impl Admission {
    pub fn new(owner: SessionToken, manager: &Arc<Plugins>, session: &Arc<CanvasSession>) -> Self {
        Self {
            owner,
            manager: Arc::downgrade(manager),
            session: Arc::downgrade(session),
            serial: 0,
            pending: None,
            _worker_local: PhantomData,
        }
    }

    pub fn work(&self) -> HostWork {
        if self.pending.is_some() { HostWork::Outstanding } else { HostWork::Settled }
    }

    /// Run only through the document worker action route with a freshly read
    /// snapshot and its actual attached session. The worker owns all manager
    /// state changes (restriction, switch, attach) on this same schedule.
    /// Replacing the session/manager or changing the document invalidates it.
    pub fn dispatch(
        &mut self,
        invocation: Invocation,
        current: &Snapshot,
        manager: &Arc<Plugins>,
        session: &Arc<CanvasSession>,
        host: &impl Host,
    ) -> Result<Dispatch, Refusal> {
        if self.owner != invocation.reviewed.token() || self.owner != current.stamp.token() {
            return Err(Refusal::ForeignOwner);
        }
        if !self.manager.ptr_eq(&Arc::downgrade(manager)) {
            return Err(Refusal::ForeignManager);
        }
        if !self.session.ptr_eq(&Arc::downgrade(session)) {
            return Err(Refusal::ForeignSession);
        }
        if self.work() != HostWork::Settled {
            return Err(Refusal::HostBusy);
        }
        review_snapshot(invocation.reviewed, current, host.work())?;
        let identity = invocation.receipt.identity().clone();
        registered_card(&identity)?;
        if manager.safe_mode_offer().is_some() {
            return Err(Refusal::SafeModePending);
        }
        if manager.restricted() && !host.restricted_qualified(self.owner, &identity) {
            return Err(Refusal::RestrictedUnqualified);
        }
        match host.qualify(self.owner, &identity) {
            Qualification::Unqualified => return Err(Refusal::HostUnqualified),
            Qualification::Busy => return Err(Refusal::HostBusy),
            Qualification::Ready => {}
        }
        let serial = self.serial.checked_add(1).ok_or(Refusal::Exhausted)?;
        let owned =
            invocation.receipt.into_bound().into_owned(self.owner, manager).map_err(|_| Refusal::StaleRegistration)?;
        // Claim the handoff barrier before the only actual runtime call.
        self.serial = serial;
        self.pending = Some(Pending { owner: self.owner, serial, identity });
        if !manager.run_owned_menu_action(owned, Arc::clone(session)) {
            self.pending = None;
            return Err(Refusal::CoreRefused);
        }
        Ok(Dispatch::QueuedUnconfirmed { serial })
    }

    /// Called independently on the worker's own schedule. Only the actual
    /// lifecycle host can acknowledge completion; no routing by visible name.
    /// Until then retirement/save/another plugin command must remain blocked.
    pub fn poll_completion(&mut self, host: &mut impl Host) -> bool {
        let Some(pending) = &self.pending else { return false };
        if !host.completed(pending) {
            return false;
        }
        self.pending = None;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::plugin_inspector_view::{ActionDescription, Registration};

    fn identity(place: Place, menu: u64, command: u64) -> ActionIdentity {
        ActionIdentity {
            plugin: "io.example.installed".into(),
            version: "1".into(),
            description: ActionDescription { key: "io.example.installed.draw".into(), label: "Draw".into(), place },
            registration: Registration { menu, command },
        }
    }

    fn quiet() -> Busy {
        Busy {
            queued: (0, 0),
            returned_actions: 0,
            input_unsettled: false,
            editor_open: false,
            export_stage: String::new(),
            canvas_error: None,
        }
    }

    #[test]
    fn only_nonzero_registered_card_callbacks_are_admitted() {
        assert_eq!(registered_card(&identity(Place::Card, 1, 2)), Ok(()));
        for (place, menu, command) in [(Place::Card, 0, 2), (Place::Card, 1, 0), (Place::Canvas, 1, 2)] {
            assert_eq!(registered_card(&identity(place, menu, command)), Err(Refusal::NotRegisteredCard));
        }
    }

    #[test]
    fn every_unsettled_document_field_blocks_admission() {
        assert_eq!(review_busy(&quiet(), HostWork::Settled), Ok(()));
        for busy in [
            Busy { queued: (1, 0), ..quiet() },
            Busy { queued: (0, 1), ..quiet() },
            Busy { returned_actions: 1, ..quiet() },
            Busy { input_unsettled: true, ..quiet() },
        ] {
            assert_eq!(review_busy(&busy, HostWork::Settled), Err(Refusal::InputBusy));
        }
        assert_eq!(review_busy(&Busy { editor_open: true, ..quiet() }, HostWork::Settled), Err(Refusal::EditorOpen));
        assert_eq!(
            review_busy(&Busy { export_stage: "export".into(), ..quiet() }, HostWork::Settled),
            Err(Refusal::ExportBusy)
        );
        assert_eq!(
            review_busy(&Busy { canvas_error: Some("lost".into()), ..quiet() }, HostWork::Settled),
            Err(Refusal::CanvasError)
        );
        assert_eq!(review_busy(&quiet(), HostWork::Outstanding), Err(Refusal::HostBusy));
    }
}
