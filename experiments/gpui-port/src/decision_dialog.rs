//! Reviewed user decisions, not document operations. The window owns focus
//! and the worker owns save, discard, resume, and close.

use crate::focus_accessibility::{Control, FocusId, OwnerEpoch, Role, Scope};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Choice {
    Cancel,
    Save,
    Discard,
    Continue,
}

impl Choice {
    fn control(self, owner: OwnerEpoch) -> FocusId {
        let control = match self {
            Self::Cancel => 1,
            Self::Save => 2,
            Self::Discard => 3,
            Self::Continue => 4,
        };
        FocusId { owner, control }
    }

    fn label_key(self) -> &'static str {
        match self {
            Self::Cancel => "Cancel",
            Self::Save => "Save changes",
            Self::Discard => "Discard changes",
            Self::Continue => "Continue",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Kind {
    DirtyLeave,
    CallerDecision,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Availability {
    Enabled,
    Disabled(String),
}

impl Availability {
    fn enabled(&self) -> bool {
        matches!(self, Self::Enabled)
    }

    fn valid(&self) -> bool {
        match self {
            Self::Enabled => true,
            Self::Disabled(reason) => !reason.trim().is_empty(),
        }
    }
}

/// All displayed strings are supplied by the caller's locale. The detail
/// should identify the reviewed artwork/operation and its consequences.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Text {
    pub title: String,
    pub detail: String,
    pub pending: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ActionText {
    pub label: String,
    pub detail: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DirtyActions {
    pub cancel: ActionText,
    pub save: ActionText,
    pub discard: ActionText,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct CallerActions {
    pub cancel: ActionText,
    pub proceed: ActionText,
    pub destructive: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Button {
    choice: Choice,
    text: ActionText,
    availability: Availability,
    destructive: bool,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Specification {
    kind: Kind,
    text: Text,
    buttons: Vec<Button>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Error {
    InvalidCopy,
    Busy,
    StaleOwner,
    StalePresentation,
    StaleReview,
    NotReviewed,
    NotDirty,
    UnknownChoice,
    Disabled,
    Revoked,
    Exhausted,
}

impl Specification {
    pub fn dirty_leave(
        text: Text,
        actions: DirtyActions,
        save: Availability,
        discard: Availability,
    ) -> Result<Self, Error> {
        Self::validated(
            Kind::DirtyLeave,
            text,
            vec![
                Button {
                    choice: Choice::Cancel,
                    text: actions.cancel,
                    availability: Availability::Enabled,
                    destructive: false,
                },
                Button { choice: Choice::Discard, text: actions.discard, availability: discard, destructive: true },
                Button { choice: Choice::Save, text: actions.save, availability: save, destructive: false },
            ],
        )
    }

    pub fn caller(text: Text, actions: CallerActions, proceed: Availability) -> Result<Self, Error> {
        Self::validated(
            Kind::CallerDecision,
            text,
            vec![
                Button {
                    choice: Choice::Cancel,
                    text: actions.cancel,
                    availability: Availability::Enabled,
                    destructive: false,
                },
                Button {
                    choice: Choice::Continue,
                    text: actions.proceed,
                    availability: proceed,
                    destructive: actions.destructive,
                },
            ],
        )
    }

    fn validated(kind: Kind, text: Text, buttons: Vec<Button>) -> Result<Self, Error> {
        let mut labels = std::collections::BTreeSet::new();
        if [text.title.as_str(), text.detail.as_str(), text.pending.as_str()].iter().any(|s| s.trim().is_empty())
            || buttons.iter().any(|button| {
                button.text.label.trim().is_empty()
                    || button.text.detail.trim().is_empty()
                    || !button.availability.valid()
                    || !labels.insert(button.text.label.trim())
            })
        {
            return Err(Error::InvalidCopy);
        }
        Ok(Self { kind, text, buttons })
    }

    fn check_review<R>(&self, review: &Review<R>) -> Result<(), Error> {
        if !review.settled {
            return Err(Error::NotReviewed);
        }
        if self.kind == Kind::DirtyLeave && !review.dirty {
            return Err(Error::NotDirty);
        }
        Ok(())
    }
}

/// The host must retain the exact reviewed worker identity. For document
/// decisions use DocumentSession::Stamp, not just edit count or a filename.
/// A settled flag is a presentation prerequisite, never a worker barrier.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Review<R> {
    pub stamp: R,
    pub dirty: bool,
    pub settled: bool,
}

#[cfg(feature = "core-adapter")]
pub fn document_review(
    snapshot: &crate::document_session::Snapshot,
    host: crate::document_session::HostWork,
) -> Review<crate::document_session::Stamp> {
    use crate::document_session::{HostWork, Phase};
    let busy = &snapshot.busy;
    Review {
        stamp: snapshot.stamp,
        dirty: snapshot.dirty,
        settled: snapshot.phase == Phase::Reviewing
            && host == HostWork::Settled
            && busy.queued.0 == 0
            && busy.returned_actions == 0
            && !busy.input_unsettled
            && !busy.editor_open
            && busy.export_stage.is_empty()
            && busy.canvas_error.is_none(),
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Ticket {
    owner: OwnerEpoch,
    generation: u64,
}

impl Ticket {
    pub fn owner(self) -> OwnerEpoch {
        self.owner
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Input {
    Activate(FocusId),
    Dismiss(OwnerEpoch),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Request {
    ticket: Ticket,
    input: Input,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ButtonView {
    pub id: FocusId,
    pub choice: Choice,
    pub label: String,
    pub detail: String,
    pub disabled_reason: Option<String>,
    pub destructive: bool,
    pub enabled: bool,
}

/// A snapshot from the current dialog generation. Construct native handlers
/// from this exact value; no stale row can be resolved by a translated label.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Presentation {
    ticket: Ticket,
    kind: Kind,
    title: String,
    detail: String,
    status: Option<String>,
    buttons: Vec<ButtonView>,
}

impl Presentation {
    pub fn ticket(&self) -> Ticket {
        self.ticket
    }

    pub fn owner(&self) -> OwnerEpoch {
        self.ticket.owner
    }

    pub fn kind(&self) -> Kind {
        self.kind
    }
    pub fn title(&self) -> &str {
        &self.title
    }
    pub fn detail(&self) -> &str {
        &self.detail
    }
    pub fn status(&self) -> Option<&str> {
        self.status.as_deref()
    }
    pub fn buttons(&self) -> &[ButtonView] {
        &self.buttons
    }

    /// Cancel is always the first tab stop and the initial focus; if every
    /// button is pending/disabled, only the modal's native fallback is used.
    pub fn initial_focus(&self) -> Option<FocusId> {
        self.buttons.iter().find(|button| button.choice == Choice::Cancel && button.enabled).map(|button| button.id)
    }

    pub fn controls_for(&self, geometry: Geometry) -> Vec<Control> {
        if geometry.usable() { self.controls() } else { Vec::new() }
    }

    pub fn controls(&self) -> Vec<Control> {
        self.buttons
            .iter()
            .enumerate()
            .map(|(order, button)| Control {
                id: button.id,
                scope: Scope::Modal(self.owner()),
                role: Role::Button,
                label_key: button.choice.label_key(),
                label: button.label.clone(),
                tab_order: u32::try_from(order).unwrap_or(u32::MAX),
                visible: true,
                enabled: button.enabled,
            })
            .collect()
    }

    pub fn request(&self, input: Input) -> Request {
        Request { ticket: self.ticket, input }
    }
}

#[derive(Debug)]
struct Active<R> {
    ticket: Ticket,
    review: Review<R>,
    spec: Specification,
    answered: bool,
    live: Arc<AtomicBool>,
}

/// Non-cloneable, one-shot receipt for the worker. It is a reviewed choice,
/// not permission to destroy a window, or evidence of a successful save.
#[derive(Debug)]
#[must_use]
pub struct Receipt<R> {
    ticket: Ticket,
    review: Review<R>,
    choice: Choice,
    live: Arc<AtomicBool>,
}

#[derive(Debug)]
pub struct ReviewedOutcome<R> {
    ticket: Ticket,
    review: Review<R>,
    choice: Choice,
}

impl<R> ReviewedOutcome<R> {
    pub fn into_parts(self) -> (Ticket, Review<R>, Choice) {
        (self.ticket, self.review, self.choice)
    }
}

impl<R> Receipt<R> {
    pub fn ticket(&self) -> Ticket {
        self.ticket
    }
}

impl<R: Eq> Receipt<R> {
    /// Consume once at the worker's exact current reviewed state. A window
    /// that retires the pending modal before this handoff revokes the receipt.
    /// DocumentSession still checks its own stamp and barriers inside workers.
    pub fn redeem(self, observed: &Review<R>) -> Result<ReviewedOutcome<R>, Error> {
        if self.review != *observed {
            return Err(Error::StaleReview);
        }
        if self.live.compare_exchange(true, false, Ordering::AcqRel, Ordering::Acquire).is_err() {
            return Err(Error::Revoked);
        }
        Ok(ReviewedOutcome { ticket: self.ticket, review: self.review, choice: self.choice })
    }
}

#[derive(Debug)]
pub struct Dialog<R> {
    last_owner: Option<OwnerEpoch>,
    generation: u64,
    active: Option<Active<R>>,
}

impl<R> Default for Dialog<R> {
    fn default() -> Self {
        Self { last_owner: None, generation: 0, active: None }
    }
}

impl<R> Drop for Dialog<R> {
    fn drop(&mut self) {
        if let Some(active) = &self.active {
            active.live.store(false, Ordering::Release);
        }
    }
}

impl<R: Clone + Eq> Dialog<R> {
    pub fn open(&mut self, owner: OwnerEpoch, review: Review<R>, spec: Specification) -> Result<Ticket, Error> {
        if self.active.is_some() {
            return Err(Error::Busy);
        }
        if self.last_owner.is_some_and(|last| owner <= last) {
            return Err(Error::StaleOwner);
        }
        spec.check_review(&review)?;
        let generation = self.generation.checked_add(1).ok_or(Error::Exhausted)?;
        self.generation = generation;
        self.last_owner = Some(owner);
        let ticket = Ticket { owner, generation };
        self.active = Some(Active { ticket, review, spec, answered: false, live: Arc::new(AtomicBool::new(true)) });
        Ok(ticket)
    }

    /// Update labels/availability on the same reviewed state before an answer.
    /// A different review is a new modal owner, not a recycled destructive choice.
    pub fn revise(&mut self, ticket: Ticket, observed: &Review<R>, spec: Specification) -> Result<Ticket, Error> {
        let active = self.active.as_mut().ok_or(Error::StalePresentation)?;
        if active.ticket != ticket {
            return Err(Error::StalePresentation);
        }
        if active.answered {
            return Err(Error::Busy);
        }
        if active.review != *observed || active.spec.kind != spec.kind {
            return Err(Error::StaleReview);
        }
        spec.check_review(observed)?;
        let generation = self.generation.checked_add(1).ok_or(Error::Exhausted)?;
        self.generation = generation;
        active.ticket = Ticket { owner: ticket.owner, generation };
        active.spec = spec;
        Ok(active.ticket)
    }

    pub fn presentation(&self) -> Option<Presentation> {
        let active = self.active.as_ref()?;
        let buttons = active
            .spec
            .buttons
            .iter()
            .map(|button| {
                let disabled_reason = if active.answered {
                    Some(active.spec.text.pending.clone())
                } else if let Availability::Disabled(reason) = &button.availability {
                    Some(reason.clone())
                } else {
                    None
                };
                ButtonView {
                    id: button.choice.control(active.ticket.owner),
                    choice: button.choice,
                    label: button.text.label.clone(),
                    detail: button.text.detail.clone(),
                    disabled_reason,
                    destructive: button.destructive,
                    enabled: !active.answered && button.availability.enabled(),
                }
            })
            .collect();
        Some(Presentation {
            ticket: active.ticket,
            kind: active.spec.kind,
            title: active.spec.text.title.clone(),
            detail: active.spec.text.detail.clone(),
            status: active.answered.then(|| active.spec.text.pending.clone()),
            buttons,
        })
    }

    pub fn respond(&mut self, request: Request, observed: &Review<R>) -> Result<Receipt<R>, Error> {
        let active = self.active.as_mut().ok_or(Error::StalePresentation)?;
        if active.ticket != request.ticket {
            return Err(Error::StalePresentation);
        }
        if active.answered {
            return Err(Error::Busy);
        }
        if active.review != *observed {
            return Err(Error::StaleReview);
        }
        active.spec.check_review(observed)?;
        let button = match request.input {
            Input::Dismiss(owner) if owner == active.ticket.owner => {
                active.spec.buttons.iter().find(|button| button.choice == Choice::Cancel)
            }
            Input::Activate(id) => {
                active.spec.buttons.iter().find(|button| button.choice.control(active.ticket.owner) == id)
            }
            Input::Dismiss(_) => None,
        }
        .ok_or(Error::UnknownChoice)?;
        if !button.availability.enabled() {
            return Err(Error::Disabled);
        }
        active.answered = true;
        Ok(Receipt {
            ticket: active.ticket,
            review: active.review.clone(),
            choice: button.choice,
            live: Arc::clone(&active.live),
        })
    }

    /// Acknowledge the worker's terminal result, not a UI animation or button
    /// click. A failed/cancelled save requires a fresh worker review to retry.
    pub fn complete(&mut self, ticket: Ticket) -> Result<(), Error> {
        let active = self.active.as_ref().ok_or(Error::StalePresentation)?;
        if active.ticket != ticket {
            return Err(Error::StalePresentation);
        }
        if !active.answered {
            return Err(Error::NotReviewed);
        }
        self.retire(ticket)
    }

    /// Revoke a locally retired/replaced presentation without producing ANY
    /// worker choice. This cannot undo an already redeemed/in-progress action.
    pub fn retire(&mut self, ticket: Ticket) -> Result<(), Error> {
        let active = self.active.as_ref().ok_or(Error::StalePresentation)?;
        if active.ticket != ticket {
            return Err(Error::StalePresentation);
        }
        active.live.store(false, Ordering::Release);
        self.active = None;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Geometry {
    pub width: u32,
    pub height: u32,
    pub stacked_actions: bool,
}

impl Geometry {
    pub fn for_viewport(width: u32, height: u32) -> Self {
        let width = width.saturating_sub(16).min(520);
        let height = height.saturating_sub(16).min(480);
        Self { width, height, stacked_actions: width < 480 || height < 280 }
    }

    pub fn usable(self) -> bool {
        self.width >= 96 && self.height >= 80
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::focus_accessibility::{Decision, FocusModel, Key, KeyDown, Modifiers, Origin};
    use std::num::NonZeroU64;

    const WORKSPACE: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN);
    const MODAL: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN.saturating_add(1));
    const NEXT_MODAL: OwnerEpoch = OwnerEpoch(NonZeroU64::MIN.saturating_add(2));
    const CANVAS: FocusId = FocusId { owner: WORKSPACE, control: 1 };

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    struct WorkerStamp {
        session: u64,
        edits: u64,
        save_sequence: u64,
        recovery: u64,
    }

    fn review() -> Review<WorkerStamp> {
        Review {
            stamp: WorkerStamp { session: 5, edits: 8, save_sequence: 2, recovery: 1 },
            dirty: true,
            settled: true,
        }
    }

    fn text() -> Text {
        Text {
            title: "Unsaved artwork".into(),
            detail: "This artwork has unsaved changes.".into(),
            pending: "Waiting for the document worker.".into(),
        }
    }

    fn action(label: &str, detail: &str) -> ActionText {
        ActionText { label: label.into(), detail: detail.into() }
    }

    fn dirty_actions() -> DirtyActions {
        DirtyActions {
            cancel: action("Keep editing", "Return to this artwork."),
            save: action("Save changes", "Continue only after saving succeeds."),
            discard: action("Discard changes", "Unsaved changes will be lost."),
        }
    }

    fn spec(save: Availability, discard: Availability) -> Result<Specification, Error> {
        Specification::dirty_leave(text(), dirty_actions(), save, discard)
    }

    fn opened(save: Availability, discard: Availability) -> Result<Dialog<WorkerStamp>, Error> {
        let mut dialog = Dialog::default();
        let _ticket = dialog.open(MODAL, review(), spec(save, discard)?)?;
        Ok(dialog)
    }

    fn view<R: Clone + Eq>(dialog: &Dialog<R>) -> Result<Presentation, Error> {
        dialog.presentation().ok_or(Error::StalePresentation)
    }

    fn key(key: Key) -> KeyDown {
        KeyDown { key, modifiers: Modifiers::default(), held: false, composing: false, shortcut: None }
    }

    fn canvas() -> Control {
        Control {
            id: CANVAS,
            scope: Scope::Workspace,
            role: Role::Canvas,
            label_key: "Canvas",
            label: "Canvas".into(),
            tab_order: 0,
            visible: true,
            enabled: true,
        }
    }

    #[test]
    fn dirty_dialog_defaults_cancel_and_discard_is_visibly_destructive() -> Result<(), Error> {
        let dialog = opened(Availability::Enabled, Availability::Enabled)?;
        let view = view(&dialog)?;
        assert_eq!(view.kind(), Kind::DirtyLeave);
        assert_eq!(view.initial_focus(), Some(Choice::Cancel.control(MODAL)));
        assert!(view.status().is_none());
        assert_eq!(
            view.buttons().iter().map(|button| button.choice).collect::<Vec<_>>(),
            [Choice::Cancel, Choice::Discard, Choice::Save]
        );
        assert!(
            view.buttons()
                .iter()
                .filter(|button| button.destructive)
                .all(|button| button.choice == Choice::Discard && button.detail.contains("lost"))
        );
        let controls = view.controls();
        assert!(
            controls
                .iter()
                .all(|c| c.scope == Scope::Modal(MODAL) && c.role == Role::Button && !c.label_key.is_empty())
        );
        assert_eq!(controls.first().map(|c| c.id), view.initial_focus());
        Ok(())
    }

    #[test]
    fn malformed_or_ambiguous_copy_is_refused_before_presentation() {
        let mut actions = dirty_actions();
        actions.discard.detail.clear();
        assert_eq!(
            Specification::dirty_leave(text(), actions, Availability::Enabled, Availability::Enabled),
            Err(Error::InvalidCopy)
        );
        let mut actions = dirty_actions();
        actions.discard.label = actions.save.label.clone();
        assert_eq!(
            Specification::dirty_leave(text(), actions, Availability::Enabled, Availability::Enabled),
            Err(Error::InvalidCopy)
        );
        assert_eq!(spec(Availability::Disabled(" ".into()), Availability::Enabled), Err(Error::InvalidCopy));
    }

    #[test]
    fn no_dirty_or_unsettled_worker_review_can_open_a_destructive_dialog() -> Result<(), Error> {
        let mut dialog = Dialog::default();
        let spec = spec(Availability::Enabled, Availability::Enabled)?;
        let clean = Review { dirty: false, ..review() };
        let busy = Review { settled: false, ..review() };
        assert_eq!(dialog.open(MODAL, clean, spec.clone()), Err(Error::NotDirty));
        assert_eq!(dialog.open(MODAL, busy, spec.clone()), Err(Error::NotReviewed));
        assert!(dialog.presentation().is_none());
        assert!(dialog.open(MODAL, review(), spec).is_ok());
        Ok(())
    }

    #[test]
    fn disabled_or_foreign_button_cannot_issue_a_receipt() -> Result<(), Error> {
        let mut dialog = opened(Availability::Disabled("Destination unavailable".into()), Availability::Enabled)?;
        let view = view(&dialog)?;
        let save = Choice::Save.control(MODAL);
        assert!(view.buttons().iter().any(|button| button.id == save
            && !button.enabled
            && button.disabled_reason.as_deref() == Some("Destination unavailable")));
        assert_eq!(dialog.respond(view.request(Input::Activate(save)), &review()).err(), Some(Error::Disabled));
        assert_eq!(
            dialog.respond(view.request(Input::Activate(Choice::Discard.control(NEXT_MODAL))), &review()).err(),
            Some(Error::UnknownChoice)
        );
        assert_eq!(
            dialog.respond(view.request(Input::Dismiss(NEXT_MODAL)), &review()).err(),
            Some(Error::UnknownChoice)
        );
        assert!(dialog.presentation().is_some_and(|p| p.status().is_none()));
        Ok(())
    }

    #[test]
    fn exact_worker_revision_is_required_before_ui_answer_and_worker_handoff() -> Result<(), Error> {
        let mut dialog = opened(Availability::Enabled, Availability::Enabled)?;
        let p = view(&dialog)?;
        let request = p.request(Input::Activate(Choice::Discard.control(MODAL)));
        for changed in [
            Review { stamp: WorkerStamp { session: 6, ..review().stamp }, ..review() },
            Review { stamp: WorkerStamp { edits: 9, ..review().stamp }, ..review() },
            Review { stamp: WorkerStamp { save_sequence: 3, ..review().stamp }, ..review() },
            Review { stamp: WorkerStamp { recovery: 2, ..review().stamp }, ..review() },
            Review { dirty: false, ..review() },
            Review { settled: false, ..review() },
        ] {
            assert_eq!(dialog.respond(request, &changed).err(), Some(Error::StaleReview));
        }
        let receipt = dialog.respond(request, &review())?;
        let revised = Review { stamp: WorkerStamp { save_sequence: 3, ..review().stamp }, ..review() };
        assert_eq!(receipt.redeem(&revised).err(), Some(Error::StaleReview));
        Ok(())
    }

    #[test]
    fn duplicate_click_or_escape_after_save_answer_is_busy_and_pending_controls_are_inert() -> Result<(), Error> {
        let mut dialog = opened(Availability::Enabled, Availability::Enabled)?;
        let p = view(&dialog)?;
        let request = p.request(Input::Activate(Choice::Save.control(MODAL)));
        let receipt = dialog.respond(request, &review())?;
        assert_eq!(dialog.respond(request, &review()).err(), Some(Error::Busy));
        assert_eq!(dialog.respond(p.request(Input::Dismiss(MODAL)), &review()).err(), Some(Error::Busy));
        let pending = view(&dialog)?;
        assert_eq!(pending.status(), Some("Waiting for the document worker."));
        assert!(pending.controls().iter().all(|c| !c.enabled));
        assert_eq!(pending.initial_focus(), None);
        let (ticket, observed, choice) = receipt.redeem(&review())?.into_parts();
        assert_eq!(ticket, p.ticket());
        assert_eq!(observed, review());
        assert_eq!(choice, Choice::Save);
        // A Save outcome is only the explicit choice; it performs no save,
        // discard, permission manufacture, close or automatic retry.
        assert!(dialog.presentation().is_some());
        dialog.complete(ticket)?;
        assert!(dialog.presentation().is_none());
        Ok(())
    }

    #[test]
    fn retire_and_drop_revoke_queued_worker_receipts_without_retargeting() -> Result<(), Error> {
        let mut dialog = opened(Availability::Enabled, Availability::Enabled)?;
        let p = view(&dialog)?;
        let receipt = dialog.respond(p.request(Input::Activate(Choice::Discard.control(MODAL))), &review())?;
        dialog.retire(p.ticket())?;
        assert_eq!(receipt.redeem(&review()).err(), Some(Error::Revoked));
        let _ = dialog.open(NEXT_MODAL, review(), spec(Availability::Enabled, Availability::Enabled)?)?;
        assert_eq!(
            dialog.respond(p.request(Input::Activate(Choice::Discard.control(MODAL))), &review()).err(),
            Some(Error::StalePresentation)
        );
        let p2 = view(&dialog)?;
        let receipt = dialog.respond(p2.request(Input::Activate(Choice::Discard.control(NEXT_MODAL))), &review())?;
        drop(dialog);
        assert_eq!(receipt.redeem(&review()).err(), Some(Error::Revoked));
        Ok(())
    }

    #[test]
    fn cross_thread_revocation_and_worker_redemption_keep_exact_choice() -> Result<(), Error> {
        let mut dialog = opened(Availability::Enabled, Availability::Enabled)?;
        let p = view(&dialog)?;
        let receipt = dialog.respond(p.request(Input::Activate(Choice::Discard.control(MODAL))), &review())?;
        let gate = Arc::new(std::sync::Barrier::new(2));
        let worker_gate = Arc::clone(&gate);
        let worker = std::thread::spawn(move || {
            worker_gate.wait();
            receipt.redeem(&review())
        });
        dialog.retire(p.ticket())?;
        gate.wait();
        assert!(matches!(worker.join(), Ok(Err(Error::Revoked))));

        let _ = dialog.open(NEXT_MODAL, review(), spec(Availability::Enabled, Availability::Enabled)?)?;
        let p = view(&dialog)?;
        let receipt = dialog.respond(p.request(Input::Activate(Choice::Save.control(NEXT_MODAL))), &review())?;
        let worker = std::thread::spawn(move || receipt.redeem(&review()).map(ReviewedOutcome::into_parts));
        let outcome = worker.join().map_err(|_| Error::Revoked)??;
        assert_eq!(outcome, (p.ticket(), review(), Choice::Save));
        dialog.complete(p.ticket())?;
        Ok(())
    }

    #[test]
    fn revised_availability_invalidates_old_native_callbacks_and_keeps_cancel_default() -> Result<(), Error> {
        let mut dialog = opened(Availability::Enabled, Availability::Enabled)?;
        let before = view(&dialog)?;
        let old = before.request(Input::Activate(Choice::Discard.control(MODAL)));
        let _ = dialog.revise(
            before.ticket(),
            &review(),
            spec(Availability::Enabled, Availability::Disabled("Checking".into()))?,
        )?;
        let current = view(&dialog)?;
        assert_ne!(before.ticket(), current.ticket());
        assert_eq!(before.initial_focus(), current.initial_focus());
        assert_eq!(dialog.respond(old, &review()).err(), Some(Error::StalePresentation));
        assert_eq!(
            dialog.respond(current.request(Input::Activate(Choice::Discard.control(MODAL))), &review()).err(),
            Some(Error::Disabled)
        );
        Ok(())
    }

    #[test]
    fn complete_must_match_pending_generation_and_owner_epoch_cannot_be_reused() -> Result<(), Error> {
        let mut dialog = opened(Availability::Enabled, Availability::Enabled)?;
        let p = view(&dialog)?;
        assert_eq!(dialog.complete(p.ticket()), Err(Error::NotReviewed));
        let wrong = Ticket { owner: NEXT_MODAL, generation: p.ticket().generation };
        assert_eq!(dialog.retire(wrong), Err(Error::StalePresentation));
        let r = dialog.respond(p.request(Input::Dismiss(MODAL)), &review())?;
        let (ticket, _, choice) = r.redeem(&review())?.into_parts();
        assert_eq!(choice, Choice::Cancel);
        assert_eq!(dialog.complete(wrong), Err(Error::StalePresentation));
        dialog.complete(ticket)?;
        assert_eq!(
            dialog.open(MODAL, review(), spec(Availability::Enabled, Availability::Enabled)?),
            Err(Error::StaleOwner)
        );
        assert!(dialog.open(NEXT_MODAL, review(), spec(Availability::Enabled, Availability::Enabled)?).is_ok());
        Ok(())
    }

    #[test]
    fn real_focus_model_keyboard_default_enter_redeems_cancel_once_not_discard() -> Result<(), Error> {
        let mut dialog = opened(Availability::Enabled, Availability::Enabled)?;
        let p = view(&dialog)?;
        let mut focus = FocusModel::default();
        let mut controls = vec![canvas()];
        controls.extend(p.controls());
        assert_eq!(focus.replace_controls(1, controls), Ok(Decision::Focus(Some(CANVAS))));
        assert_eq!(focus.open_modal(MODAL, p.initial_focus()), Decision::Focus(Some(Choice::Cancel.control(MODAL))));
        assert_eq!(focus.key_down(key(Key::Enter), false), Decision::Handled);
        let decision = focus.key_up(Key::Enter, Modifiers::default());
        assert_eq!(decision, Decision::Activate(Choice::Cancel.control(MODAL)));
        if let Decision::Activate(id) = decision {
            let receipt = dialog.respond(p.request(Input::Activate(id)), &review())?;
            let (_, _, choice) = receipt.redeem(&review())?.into_parts();
            assert_eq!(choice, Choice::Cancel);
        }
        assert_eq!(focus.key_up(Key::Enter, Modifiers::default()), Decision::Handled);
        assert_eq!(dialog.respond(p.request(Input::Dismiss(MODAL)), &review()).err(), Some(Error::Busy));
        Ok(())
    }

    #[test]
    fn real_focus_model_traps_tabs_skips_disabled_and_escape_is_cancel_even_on_discard() -> Result<(), Error> {
        let mut dialog = opened(Availability::Disabled("No destination".into()), Availability::Enabled)?;
        let p = view(&dialog)?;
        let mut focus = FocusModel::default();
        let mut controls = vec![canvas()];
        controls.extend(p.controls());
        assert_eq!(focus.replace_controls(1, controls), Ok(Decision::Focus(Some(CANVAS))));
        assert_eq!(focus.open_modal(MODAL, p.initial_focus()), Decision::Focus(Some(Choice::Cancel.control(MODAL))));
        assert_eq!(focus.request_focus(focus.stamp(), CANVAS, Origin::Assistive), Decision::Handled);
        assert_eq!(focus.key_down(key(Key::Tab), false), Decision::Focus(Some(Choice::Discard.control(MODAL))));
        assert_eq!(focus.key_down(key(Key::Tab), false), Decision::Focus(Some(Choice::Cancel.control(MODAL))));
        let shift_tab = KeyDown { modifiers: Modifiers { shift: true, other: false }, ..key(Key::Tab) };
        assert_eq!(focus.key_down(shift_tab, false), Decision::Focus(Some(Choice::Discard.control(MODAL))));
        let decision = focus.key_down(key(Key::Escape), false);
        assert_eq!(decision, Decision::Dismiss(MODAL));
        if let Decision::Dismiss(owner) = decision {
            let receipt = dialog.respond(p.request(Input::Dismiss(owner)), &review())?;
            let (ticket, _, choice) = receipt.redeem(&review())?.into_parts();
            assert_eq!(choice, Choice::Cancel);
            dialog.complete(ticket)?;
        }
        assert_eq!(focus.close_modal(MODAL), Decision::Focus(Some(CANVAS)));
        Ok(())
    }

    #[test]
    fn focus_only_and_resize_do_not_produce_choice_and_tiny_view_is_inert() -> Result<(), Error> {
        let dialog = opened(Availability::Enabled, Availability::Enabled)?;
        let p = view(&dialog)?;
        for (w, h) in [(0, 0), (80, 60), (320, 240), (520, 320), (1024, 768), (u32::MAX, u32::MAX)] {
            let geometry = Geometry::for_viewport(w, h);
            assert!(geometry.width <= w && geometry.height <= h && geometry.width <= 520 && geometry.height <= 480);
            if geometry.usable() {
                assert_eq!(p.controls_for(geometry).len(), 3);
            } else {
                assert!(p.controls_for(geometry).is_empty());
            }
        }
        let mut focus = FocusModel::default();
        assert!(focus.replace_controls(1, p.controls()).is_ok());
        assert!(matches!(focus.open_modal(MODAL, p.initial_focus()), Decision::Focus(_)));
        for _ in 0..12 {
            assert!(matches!(focus.key_down(key(Key::Tab), false), Decision::Focus(_)));
        }
        assert!(view(&dialog)?.status().is_none());
        Ok(())
    }

    #[test]
    fn other_caller_decision_is_explicit_and_cannot_be_mapped_to_discard() -> Result<(), Error> {
        let spec = Specification::caller(
            Text {
                title: "Remove reference".into(),
                detail: "Remove the reviewed reference.".into(),
                pending: "Working".into(),
            },
            CallerActions {
                cancel: action("Cancel", "Keep the reference."),
                proceed: action("Remove reference", "The reference will be removed."),
                destructive: true,
            },
            Availability::Enabled,
        )?;
        let mut dialog = Dialog::default();
        let current = Review { dirty: false, ..review() };
        let _ = dialog.open(MODAL, current.clone(), spec)?;
        let p = view(&dialog)?;
        assert_eq!(p.initial_focus(), Some(Choice::Cancel.control(MODAL)));
        assert!(p.buttons().iter().any(|button| button.choice == Choice::Continue && button.destructive));
        assert_eq!(
            dialog.respond(p.request(Input::Activate(Choice::Discard.control(MODAL))), &current).err(),
            Some(Error::UnknownChoice)
        );
        let receipt = dialog.respond(p.request(Input::Activate(Choice::Continue.control(MODAL))), &current)?;
        let (_, _, choice) = receipt.redeem(&current)?.into_parts();
        assert_eq!(choice, Choice::Continue);
        Ok(())
    }

    #[test]
    fn generation_exhaustion_fails_closed_without_reusing_ticket() -> Result<(), Error> {
        let mut dialog = Dialog::<WorkerStamp>::default();
        dialog.generation = u64::MAX;
        assert_eq!(
            dialog.open(MODAL, review(), spec(Availability::Enabled, Availability::Enabled)?),
            Err(Error::Exhausted)
        );
        assert!(dialog.presentation().is_none());
        Ok(())
    }
}

// --- Native GPUI presentation ---
pub mod native {
    use super::*;
    use crate::native_focus::{self, Access, Dispatch, FocusColours, HostIntent, KeyPolicy, NativeFocus};
    use gpui::{Context, Div, Role, ScrollHandle, Stateful, Window, div, prelude::*, px, rgb};
    use std::{cell::Cell, rc::Rc};

    #[derive(Clone, Copy, Debug)]
    pub struct Colours {
        pub backdrop: u32,
        pub panel: u32,
        pub ink: u32,
        pub muted: u32,
        pub edge: u32,
        pub focus_edge: u32,
        pub button: u32,
        pub destructive: u32,
        pub destructive_ink: u32,
        pub disabled: u32,
    }

    /// The active root may already have the existing NativeFocus capture. Use
    /// exactly one mode; never capture the same key twice on ancestor/child.
    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub enum Routing {
        AlreadyCapturedByHost,
        CaptureHere,
    }

    #[derive(Clone, Copy, Debug)]
    pub struct Style {
        pub geometry: Geometry,
        pub colours: Colours,
        pub routing: Routing,
    }

    /// Persist one per displayed modal. Reveal the focused actual child only
    /// when owner/focus/geometry changes; do not override manual scrolling
    /// on unrelated renders.
    pub struct DecisionScroll {
        handle: ScrollHandle,
        last: Cell<Option<(Ticket, FocusId, Geometry)>>,
    }

    impl Default for DecisionScroll {
        fn default() -> Self {
            Self { handle: ScrollHandle::new(), last: Cell::new(None) }
        }
    }

    impl DecisionScroll {
        fn reveal(&self, view: &super::Presentation, focus: &NativeFocus, geometry: Geometry) {
            let target = focus.focused().map(|id| (view.ticket(), id, geometry));
            if target == self.last.replace(target) {
                return;
            }
            let Some((_, id, _)) = target else { return };
            let Some(index) = view.buttons().iter().position(|button| button.id == id && button.enabled) else {
                return;
            };
            let first_button = 2 + usize::from(view.status().is_some());
            self.handle.scroll_to_item(first_button + if geometry.stacked_actions { index } else { 0 });
        }
    }

    pub type Answer<T> = Rc<dyn Fn(&mut T, Request, &mut Window, &mut Context<T>)>;
    pub type FocusNotice<T> = Rc<dyn Fn(&mut T, Option<FocusId>, &mut Window, &mut Context<T>)>;

    /// Both root keyboard capture and native button/AT clicks use this same
    /// freshly rendered ticket. Shortcuts belong to no owner in this modal.
    pub fn scope_dispatch<T: 'static>(
        view: &super::Presentation,
        answer: Answer<T>,
        focus_notice: FocusNotice<T>,
    ) -> Dispatch<T> {
        let ticket = view.ticket();
        Rc::new(move |host, intent, window, cx| match intent {
            HostIntent::Activate(id) if id.owner == ticket.owner() => {
                answer(host, Request { ticket, input: Input::Activate(id) }, window, cx);
            }
            HostIntent::Dismiss(owner) if owner == ticket.owner() => {
                answer(host, Request { ticket, input: Input::Dismiss(owner) }, window, cx);
            }
            HostIntent::FocusChanged(id) => focus_notice(host, id, window, cx),
            HostIntent::Activate(_) | HostIntent::Dismiss(_) | HostIntent::Shortcut(_) => {}
        })
    }

    /// Only paint a current, complete, admitted modal subtree. If the registry
    /// does not match the current presentation, fail closed: the host must
    /// retain modal ownership and show an inert fallback until reconciled.
    pub fn render<T: 'static>(
        view: &super::Presentation,
        focus: &NativeFocus,
        style: Style,
        access: Access<T>,
        dispatch: Dispatch<T>,
        scroll: &DecisionScroll,
        cx: &Context<T>,
    ) -> Result<Stateful<Div>, Error> {
        if focus.scope() != Scope::Modal(view.owner()) {
            return Err(Error::StalePresentation);
        }
        let Style { geometry, colours, routing } = style;
        let controls = view.controls_for(geometry);
        let mut rendered_buttons = Vec::new();
        for (button, expected) in view.buttons().iter().zip(controls.iter()) {
            let binding = focus.binding(button.id).ok_or(Error::StalePresentation)?;
            if binding.control != *expected
                || binding.stamp != focus.stamp()
                || binding.handle.is_some() != button.enabled
            {
                return Err(Error::StalePresentation);
            }
            let background = if !button.enabled {
                colours.disabled
            } else if button.destructive {
                colours.destructive
            } else {
                colours.button
            };
            let ink = if !button.enabled {
                colours.muted
            } else if button.destructive {
                colours.destructive_ink
            } else {
                colours.ink
            };
            let mut base =
                div().min_w_0().min_h(px(44.)).rounded_md().px_3().py_2().flex().flex_col().gap_1().bg(rgb(background));
            if !geometry.stacked_actions {
                base = base.flex_1();
            } else {
                // The outer scroll viewport, not these button boxes, owns
                // vertical overflow when the warning and actions do not fit.
                base = base.w_full().flex_shrink_0();
            }
            if button.enabled {
                base = base.cursor_pointer();
            }
            base = base
                .child(div().min_w_0().flex_shrink_0().text_sm().text_color(rgb(ink)).child(button.label.clone()))
                .child(div().min_w_0().flex_shrink_0().text_xs().text_color(rgb(ink)).child(button.detail.clone()));
            if let Some(reason) = &button.disabled_reason {
                base = base.child(
                    div().min_w_0().flex_shrink_0().text_xs().text_color(rgb(colours.muted)).child(reason.clone()),
                );
            }
            let description = button
                .disabled_reason
                .as_ref()
                .map_or_else(|| button.detail.clone(), |reason| format!("{} {}", button.detail, reason));
            rendered_buttons.push(
                native_focus::control(
                    base,
                    &binding,
                    native_focus::Presentation {
                        role: Role::Button,
                        selected: None,
                        disabled_description: button.disabled_reason.as_deref(),
                        colours: FocusColours { normal_edge: colours.edge, focused_edge: colours.focus_edge },
                    },
                    access,
                    Rc::clone(&dispatch),
                    cx,
                )
                .aria_description(description),
            );
        }

        let mut content = div()
            .id(format!("decision-scroll-{}", view.owner().0))
            .w(px(geometry.width as f32))
            .max_h(px(geometry.height as f32))
            .overflow_y_scroll()
            .track_scroll(&scroll.handle)
            .flex()
            .flex_col()
            .gap_3()
            .p_3()
            .rounded_lg()
            .border_1()
            .border_color(rgb(colours.edge))
            .bg(rgb(colours.panel))
            .text_color(rgb(colours.ink))
            .child(div().min_w_0().flex_shrink_0().text_lg().child(view.title().to_owned()))
            .child(div().min_w_0().flex_shrink_0().text_sm().child(view.detail().to_owned()));
        if let Some(status) = view.status() {
            let id = format!("decision-status-{}", view.owner().0);
            content = content.child(
                div()
                    .id(id.clone())
                    .role(Role::Status)
                    .accessibility_id(id)
                    .aria_label(status.to_owned())
                    .min_w_0()
                    .flex_shrink_0()
                    .text_sm()
                    .text_color(rgb(colours.muted))
                    .child(status.to_owned()),
            );
        }
        // The actual direct-child indices match DecisionScroll::reveal.
        if geometry.stacked_actions {
            content = content.children(rendered_buttons);
        } else {
            content =
                content.child(div().w_full().flex().flex_row().flex_shrink_0().gap_2().children(rendered_buttons));
        }
        if geometry.usable() {
            scroll.reveal(view, focus, geometry);
        }

        // This is the active scope, not a second OS prompt. The shell must
        // replace the covered native interactive/accessibility subtree.
        let root = native_focus::modal_surface(view.owner(), view.title().to_owned(), focus)
            .role(if view.buttons().iter().any(|button| button.destructive) { Role::AlertDialog } else { Role::Dialog })
            .aria_description(view.detail().to_owned())
            .bg(rgb(colours.backdrop))
            .flex()
            .flex_col()
            .justify_center()
            .items_center()
            .child(content);

        Ok(match routing {
            Routing::AlreadyCapturedByHost => root,
            Routing::CaptureHere => native_focus::capture_keys(
                root,
                focus.stamp(),
                access,
                |_, _| KeyPolicy::default(),
                |_, _, _, _, _| false,
                dispatch,
                cx,
            ),
        })
    }
}
