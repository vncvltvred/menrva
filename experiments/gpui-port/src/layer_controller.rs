//! UI-side custody of the serialized 2D layer worker route. The existing
//! Driver remains the sole submit/poll consumer of DocumentWorker; this
//! controller owns only immutable receipts, the mounted focus contribution,
//! and one in-flight command. No session Arc, renderer weak reference, or
//! mutable layer copy crosses this bridge.

use crate::{
    dispatch::SessionToken,
    document_session::{Error as OwnerError, Phase, Snapshot as DocumentSnapshot, Stamp},
    document_worker::{Command, Event, Refusal as QueueRefusal},
    focus_accessibility::{FocusId, OwnerEpoch},
    layer_focus_bridge::{
        self as focus, Domain, LayerActivation, LayerFocusIds, LayerMount, LayerRenameActivation, RenameAction,
        RenameMount, RenameOpen, RenameReceipt, Surface,
    },
    layer_inspector_view::Ticket,
    layer_property_editor as property, layers_panel as flat,
    panel_focus_contribution::{Contribution, PanelStamp},
    search_editor::EditorPermit,
};
use std::{num::NonZeroU64, rc::Rc, sync::Arc};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Block {
    Hidden,
    Pending,
    NotReady,
    Stale,
    Busy,
    ModelUnavailable,
    Uncertain,
    Exhausted,
    Focus(focus::Error),
    Property(property::Refusal),
}

/// This small generic tracker is the actual controller's one-flight and
/// revocation logic, independently testable without manufacturing a Stamp.
mod protocol {
    use super::Block;
    use std::num::NonZeroU64;

    #[derive(Clone, Copy, Debug, Eq, PartialEq)]
    pub(super) struct Key<K> {
        serial: NonZeroU64,
        boundary: u64,
        pub(super) kind: K,
    }
    pub(super) struct Ledger<K> {
        next: NonZeroU64,
        boundary: u64,
        pending: Option<Key<K>>,
        faulted: bool,
    }
    impl<K: Copy + Eq> Default for Ledger<K> {
        fn default() -> Self {
            Self { next: NonZeroU64::MIN, boundary: 0, pending: None, faulted: false }
        }
    }
    impl<K: Copy + Eq> Ledger<K> {
        pub(super) fn pending(&self) -> bool {
            self.pending.is_some()
        }
        pub(super) fn dispatch_ready(&self, key: Key<K>) -> bool {
            !self.faulted && self.pending == Some(key) && key.boundary == self.boundary
        }
        pub(super) fn faulted(&self) -> bool {
            self.faulted
        }
        pub(super) fn fault(&mut self) {
            self.faulted = true;
        }
        pub(super) fn start(&mut self, kind: K) -> Result<Key<K>, Block> {
            if self.faulted {
                return Err(Block::Uncertain);
            }
            if self.pending() {
                return Err(Block::Pending);
            }
            let key = Key { serial: self.next, boundary: self.boundary, kind };
            let Some(next) = self.next.checked_add(1) else {
                self.fault();
                return Err(Block::Exhausted);
            };
            self.next = next;
            self.pending = Some(key);
            Ok(key)
        }
        pub(super) fn invalidate(&mut self) {
            // A still-pending command must have its terminal receipt consumed.
            // Revocation changes only whether its read may become presentation.
            if let Some(boundary) = self.boundary.checked_add(1) {
                self.boundary = boundary;
            } else {
                self.fault();
            }
        }
        pub(super) fn complete(&mut self, key: Key<K>) -> Result<bool, Block> {
            if self.pending != Some(key) {
                self.fault();
                return Err(Block::Uncertain);
            }
            self.pending = None;
            Ok(!self.faulted && key.boundary == self.boundary)
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        #[test]
        fn one_flight_persists_across_repeated_revocation_and_completes_once() -> Result<(), Block> {
            let mut book = Ledger::default();
            let read = book.start(1)?;
            assert_eq!(book.start(2), Err(Block::Pending));
            assert!(book.dispatch_ready(read));
            book.invalidate();
            book.invalidate();
            assert!(book.pending());
            assert!(!book.dispatch_ready(read));
            assert_eq!(book.complete(read), Ok(false));
            let fresh = book.start(2)?;
            assert_ne!(read, fresh);
            assert_eq!(book.complete(fresh), Ok(true));
            assert_eq!(book.complete(fresh), Err(Block::Uncertain));
            assert_eq!(book.start(3), Err(Block::Uncertain));
            Ok(())
        }
        #[test]
        fn wrong_receipt_never_clears_the_real_flight() -> Result<(), Block> {
            let mut book = Ledger::default();
            let a = book.start(1)?;
            assert_eq!(book.complete(Key { kind: 2, ..a }), Err(Block::Uncertain));
            assert!(book.pending());
            assert_eq!(book.complete(a), Ok(false));
            assert!(!book.pending());
            assert_eq!(book.start(3), Err(Block::Uncertain));
            Ok(())
        }
        #[test]
        fn counters_fail_closed_instead_of_reusing_authority() -> Result<(), Block> {
            let mut book = Ledger::<u8> { next: NonZeroU64::MAX, ..Default::default() };
            assert_eq!(book.start(1), Err(Block::Exhausted));
            let mut other = Ledger::<u8> { boundary: u64::MAX, ..Default::default() };
            let key = other.start(1)?;
            other.invalidate();
            assert_eq!(other.complete(key), Ok(false));
            assert!(other.faulted());
            Ok(())
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Expected {
    Snapshot,
    Layers(Stamp),
    Edit(Stamp),
    Rename(Stamp),
}

/// Only the driver may turn this into a worker command; dropping it without
/// reporting that it never started leaves this controller intentionally busy.
#[must_use = "forward to the sole worker dispatcher and consume its terminal receipt"]
pub struct Job {
    flight: Flight,
    command: Operation,
}
enum Operation {
    Snapshot,
    Layers(Stamp),
    Edit(Stamp, flat::Request),
    Rename(Stamp, flat::Request),
}
impl Operation {
    fn expected(&self) -> Expected {
        match self {
            Self::Snapshot => Expected::Snapshot,
            Self::Layers(stamp) => Expected::Layers(*stamp),
            Self::Edit(stamp, _) => Expected::Edit(*stamp),
            Self::Rename(stamp, _) => Expected::Rename(*stamp),
        }
    }
}
#[must_use = "return the exact flight with the matching worker terminal outcome"]
pub struct Flight {
    origin: Rc<()>,
    token: SessionToken,
    key: protocol::Key<Expected>,
}
impl Job {
    pub fn token(&self) -> SessionToken {
        self.flight.token
    }
    /// A rename uses the existing LayerAction command; the UI driver must
    /// first remove its committed editor and recheck real placement,
    /// document/input eligibility and the exact originating flight.
    pub fn is_rename(&self) -> bool {
        matches!(self.command, Operation::Rename(..))
    }
    /// `Flight` stays with the UI driver, not on the worker. `Command` is the
    /// actual existing typed worker route and contains the original request.
    /// Call `LayerController::dispatch_ready` immediately before submitting;
    /// if denied, split only to report Unstarted without sending the command.
    pub fn into_worker<J>(self) -> (Flight, Command<J>) {
        let Self { flight, command } = self;
        let command = match command {
            Operation::Snapshot => Command::Snapshot,
            Operation::Layers(stamp) => Command::Layers(stamp, flat::Context::Ready),
            Operation::Edit(stamp, request) | Operation::Rename(stamp, request) => {
                Command::LayerAction(stamp, request, flat::Context::Ready)
            }
        };
        (flight, command)
    }
}

/// The sole transport driver must first match the actual worker ticket and
/// current session generation, exactly as Driver::issue does. A transport
/// error with no proof of an unstarted command is Uncertain, never a retry.
pub enum Terminal<J, D> {
    Matched(Result<Event<J, D>, OwnerError>),
    Unstarted(QueueRefusal),
    Uncertain,
}

#[derive(Debug)]
pub enum Receipt {
    NeedLayers,
    LayersReady,
    Busy,
    ModelUnavailable,
    /// Actual worker response, including fulfilled edit after a hidden or
    /// retired mount. Frame/document refresh still belongs to the driver.
    Action {
        stamp: Stamp,
        outcome: flat::Outcome,
        current_mount: bool,
    },
    OwnerRefused(OwnerError),
    Unstarted(QueueRefusal),
    Revoked,
    Uncertain,
}

struct Presented {
    stamp: Stamp,
    snapshot: Arc<flat::Snapshot>,
    publication: NonZeroU64,
}

struct RenameDraft {
    presented: Presented,
    original: property::ArtworkRename,
    identity: Rc<()>,
    permit: EditorPermit,
    mounted: Option<Rc<RenameMount>>,
    publication: u64,
}

/// Shell-owned, non-cloneable witness to one editor, not a document
/// handle or an independently actionable row. The original layer snapshot
/// and source lease stay in LayerController. The shell must mount the exact
/// fresh editor owner with central focus, preserve the initial text exactly,
/// and revalidate its actual committed text on explicit Commit.
#[must_use = "bind the exact editor or cancel the rename"]
pub struct RenameLease {
    identity: Rc<()>,
    permit: EditorPermit,
    initial: String,
    token: SessionToken,
    original_panel: PanelStamp,
}

impl RenameLease {
    pub fn permit(&self) -> &EditorPermit {
        &self.permit
    }
    pub fn editor_id(&self) -> FocusId {
        self.permit.id()
    }
    pub fn initial(&self) -> &str {
        &self.initial
    }
    pub fn token(&self) -> SessionToken {
        self.token
    }
    pub fn original_panel(&self) -> PanelStamp {
        self.original_panel
    }
}
impl Drop for RenameLease {
    fn drop(&mut self) {
        self.permit.revoke();
    }
}

enum State {
    Hidden,
    NeedSnapshot,
    NeedLayers(Stamp),
    Ready(Presented),
    Renaming(RenameDraft),
    RenamePending,
    ModelUnavailable,
    Faulted,
}

/// Shell-owned publication handoff. Retain carries the same mounted control
/// and central contribution; never mint another contribution on a frame-only
/// render. Publish carries the contribution exactly once.
pub enum Mounted {
    Publish { mount: Rc<LayerMount>, contribution: Option<Contribution<LayerActivation>> },
    Retain(Rc<LayerMount>),
}

/// One real editor-only replacement. A corrected draft can publish a
/// fresh display bank under the SAME editor permit and owner, never a
/// new document/row lease.
pub enum RenameMounted {
    Publish { mount: Rc<RenameMount>, contribution: Contribution<LayerRenameActivation> },
    Retain(Rc<RenameMount>),
}

pub struct LayerController {
    origin: Rc<()>,
    token: SessionToken,
    ledger: protocol::Ledger<Expected>,
    state: State,
    owner: Option<OwnerEpoch>,
    last_owner: Option<OwnerEpoch>,
    focus: Option<LayerFocusIds>,
    mounted: Option<Rc<LayerMount>>,
    publication: u64,
    closed: bool,
}
impl LayerController {
    pub fn new(token: SessionToken) -> Self {
        Self {
            origin: Rc::new(()),
            token,
            ledger: protocol::Ledger::default(),
            state: State::Hidden,
            owner: None,
            last_owner: None,
            focus: None,
            mounted: None,
            publication: 0,
            closed: false,
        }
    }
    pub fn token(&self) -> SessionToken {
        self.token
    }
    pub fn pending(&self) -> bool {
        self.ledger.pending()
    }
    pub fn has_view(&self) -> bool {
        matches!(self.state, State::Ready(_)) && !self.pending()
    }

    /// The shell allocates a fresh globally unique owner on remount; it
    /// cannot reattach a detached pane using the old epoch. Initial show
    /// or replacement always requires an actual worker document/layer read.
    pub fn show(&mut self, owner: OwnerEpoch) -> Result<(), Block> {
        self.check_life()?;
        if self.owner == Some(owner) {
            return if matches!(self.state, State::Renaming(_) | State::RenamePending) {
                Err(Block::Busy)
            } else {
                Ok(())
            };
        }
        if self.last_owner.is_some_and(|old| owner <= old) {
            return Err(Block::Stale);
        }
        self.hide_inner();
        self.owner = Some(owner);
        self.last_owner = Some(owner);
        self.focus = Some(LayerFocusIds::new(owner, Domain::Artwork));
        self.state = State::NeedSnapshot;
        Ok(())
    }
    pub fn hide(&mut self) {
        if self.owner.is_some() {
            self.hide_inner();
        }
    }
    /// Retirement never abandons a claimed edit. `complete` still accepts
    /// the exact old flight, but no result can reopen this controller.
    pub fn retire(&mut self) {
        self.hide_inner();
        self.closed = true;
    }
    fn hide_inner(&mut self) {
        self.ledger.invalidate();
        self.retire_rename_owner();
        self.drop_mount();
        if let Some(mut ids) = self.focus.take() {
            ids.retire();
        }
        self.owner = None;
        if !self.ledger.faulted() {
            self.state = State::Hidden;
        }
    }
    fn drop_mount(&mut self) {
        if let Some(mount) = self.mounted.take() {
            mount.retire();
        }
    }
    fn retire_rename_owner(&mut self) {
        if let State::Renaming(draft) = &self.state {
            if let Some(mount) = &draft.mounted {
                mount.retire();
            }
            draft.permit.revoke();
        }
        // This editor epoch is never a regular layer owner, even after
        // successful commit, cancellation or a terminal refusal.
        if matches!(self.state, State::Renaming(_) | State::RenamePending) {
            self.owner = None;
        }
    }
    fn check_life(&self) -> Result<(), Block> {
        if self.closed {
            return Err(Block::Hidden);
        }
        if self.ledger.faulted() || matches!(self.state, State::Faulted) {
            return Err(Block::Uncertain);
        }
        Ok(())
    }
    fn fresh_required(&mut self) {
        self.retire_rename_owner();
        self.drop_mount();
        if self.ledger.faulted() {
            self.state = State::Faulted;
        } else if self.owner.is_some() && !self.closed {
            self.state = State::NeedSnapshot;
        } else {
            self.state = State::Hidden;
        }
    }
    fn fault(&mut self) {
        self.ledger.fault();
        self.retire_rename_owner();
        self.drop_mount();
        self.state = State::Faulted;
    }
    /// Invoke on any input/editor admission, history/other layer effect,
    /// document recovery, changed geometry eligibility, or explicit refresh.
    /// A no-pixel input still invalidates the worker inspector. Do not infer
    /// continued validity from an unchanged revision or a renderer frame.
    pub fn invalidate(&mut self) {
        self.ledger.invalidate();
        self.fresh_required();
    }

    pub fn rename_active(&self) -> bool {
        !self.closed && matches!(&self.state, State::Renaming(draft) if draft.permit.is_live())
    }

    /// Only after the actual central registry redeems the qualified Rename
    /// launcher. Use a globally fresh editor FocusId; the original layer
    /// publication is immediately and permanently retired. The editor is an
    /// inline replacement, not an unqualified core modal or a second owner
    /// of document state.
    pub fn begin_rename_from(
        &mut self,
        receipt: RenameOpen,
        editor_id: FocusId,
        context: flat::Context,
    ) -> Result<RenameLease, Block> {
        let panel = receipt.stamp();
        self.check_life()?;
        if !self.mounted.as_ref().is_some_and(|mount| mount.accepts_rename(&receipt)) {
            return Err(Block::Stale);
        }
        let opened = self.begin_rename(panel, editor_id, context);
        // The matched launcher spent its old display bank. If creating the
        // editor failed, never retain an inert old panel awaiting re-use.
        if opened.is_err() {
            self.hide();
        }
        opened
    }

    fn begin_rename(
        &mut self,
        panel: PanelStamp,
        editor_id: FocusId,
        context: flat::Context,
    ) -> Result<RenameLease, Block> {
        self.check_life()?;
        if self.pending() {
            return Err(Block::Pending);
        }
        let Some(live) = self.mounted.as_ref().filter(|live| live.stamp() == panel) else {
            return Err(Block::Stale);
        };
        if !live.publication_live() {
            self.hide();
            return Err(Block::Stale);
        }
        if self.last_owner.is_some_and(|prior| editor_id.owner <= prior) {
            return Err(Block::Stale);
        }
        let State::Ready(presented) = &self.state else {
            return Err(Block::NotReady);
        };
        if context != flat::Context::Ready {
            self.invalidate();
            return Err(Block::Busy);
        }
        let target = presented
            .snapshot
            .rows()
            .find(|row| row.data.current)
            .ok_or(Block::Property(property::Refusal::NoCurrentRow))?
            .key;
        let original = property::ArtworkRename::begin(&presented.snapshot, target).map_err(Block::Property)?;
        let initial = original.initial().to_owned();
        self.ledger.invalidate();
        if self.ledger.faulted() {
            self.fault();
            return Err(Block::Exhausted);
        }
        let State::Ready(presented) = std::mem::replace(&mut self.state, State::Hidden) else {
            self.fault();
            return Err(Block::Uncertain);
        };
        self.drop_mount();
        if let Some(mut ids) = self.focus.take() {
            ids.retire();
        }
        self.owner = Some(editor_id.owner);
        self.last_owner = Some(editor_id.owner);
        let identity = Rc::new(());
        let permit = EditorPermit::new(editor_id);
        self.state = State::Renaming(RenameDraft {
            presented,
            original,
            identity: Rc::clone(&identity),
            permit: permit.clone(),
            mounted: None,
            publication: 0,
        });
        Ok(RenameLease { identity, permit, initial, token: self.token, original_panel: panel })
    }

    fn rename_draft(&self, lease: &RenameLease) -> Result<&RenameDraft, Block> {
        if lease.token != self.token {
            return Err(Block::Stale);
        }
        let State::Renaming(draft) = &self.state else { return Err(Block::Stale) };
        if !Rc::ptr_eq(&draft.identity, &lease.identity)
            || self.owner != Some(lease.editor_id().owner)
            || draft.permit.id() != lease.editor_id()
        {
            return Err(Block::Stale);
        }
        Ok(draft)
    }

    /// Publish the exact fresh editor controls, or retain the existing bank.
    /// A spent local activation (including Commit with rejected readback)
    /// may replace its display bank under the same exact live permit and
    /// newer publication. Lost/retired permits can never be recreated here.
    pub fn mount_rename(&mut self, lease: &RenameLease, tab_base: u32) -> Result<RenameMounted, Block> {
        self.check_life()?;
        let draft = self.rename_draft(lease)?;
        if !draft.permit.is_live() {
            self.hide();
            return Err(Block::Stale);
        }
        if let Some(mount) = draft.mounted.as_ref() {
            if !mount.publication_live() {
                self.hide();
                return Err(Block::Stale);
            }
            if !mount.spent() {
                return Ok(RenameMounted::Retain(Rc::clone(mount)));
            }
        }
        let State::Renaming(draft) = &mut self.state else { return Err(Block::Stale) };
        if let Some(old) = draft.mounted.take() {
            old.supersede();
        }
        let Some(publication) = draft.publication.checked_add(1).and_then(NonZeroU64::new) else {
            self.fault();
            return Err(Block::Exhausted);
        };
        let (mount, contribution) = match RenameMount::prepare(draft.permit.clone(), publication, tab_base) {
            Ok(prepared) => prepared,
            Err(reason) => {
                self.hide();
                return Err(Block::Focus(reason));
            }
        };
        draft.publication = publication.get();
        draft.mounted = Some(Rc::clone(&mount));
        Ok(RenameMounted::Publish { mount, contribution })
    }

    /// Only an exact consumed Commit from the current editor contribution.
    /// The shell additionally validates the actual editor entity, exact
    /// permit, committed name/revision and absence of IME composition.
    pub fn commit_rename_from(
        &mut self,
        lease: &RenameLease,
        receipt: RenameReceipt,
        text: &str,
        context: flat::Context,
    ) -> Result<Job, Block> {
        self.check_life()?;
        let draft = self.rename_draft(lease)?;
        if !draft.mounted.as_ref().is_some_and(|mount| mount.accepts(&receipt, RenameAction::Commit)) {
            return Err(Block::Stale);
        }
        self.commit_rename(lease, text, context)
    }

    /// Explicit Commit's underlying editor-only operation. Invalid text
    /// leaves the current lease editable. The sole driver submits only
    /// after removing editor controls and rechecking actual readiness.
    fn commit_rename(&mut self, lease: &RenameLease, text: &str, context: flat::Context) -> Result<Job, Block> {
        self.check_life()?;
        if self.pending() {
            return Err(Block::Pending);
        }
        let draft = self.rename_draft(lease)?;
        if !draft.permit.is_live() {
            self.hide();
            return Err(Block::Stale);
        }
        if context != flat::Context::Ready {
            self.hide();
            return Err(Block::Busy);
        }
        draft.original.validate(&draft.presented.snapshot, text).map_err(Block::Property)?;
        let State::Renaming(draft) = std::mem::replace(&mut self.state, State::RenamePending) else {
            self.fault();
            return Err(Block::Uncertain);
        };
        if let Some(mount) = &draft.mounted {
            mount.retire();
        }
        draft.permit.revoke();
        let request = match draft.original.commit(&draft.presented.snapshot, text) {
            Ok(Ticket::Artwork(request)) => request,
            Ok(Ticket::Material(_)) => {
                self.fault();
                return Err(Block::ModelUnavailable);
            }
            Err(reason) => {
                self.hide();
                return Err(Block::Property(reason));
            }
        };
        let job = self.job(Operation::Rename(draft.presented.stamp, request));
        if job.is_err() {
            self.hide();
        }
        job
    }

    pub fn cancel_rename_from(&mut self, lease: &RenameLease, receipt: RenameReceipt) -> Result<(), Block> {
        self.check_life()?;
        let draft = self.rename_draft(lease)?;
        if !draft.mounted.as_ref().is_some_and(|mount| mount.accepts(&receipt, RenameAction::Cancel)) {
            return Err(Block::Stale);
        }
        self.cancel_rename(lease)
    }

    /// Explicit lifecycle cancellation uses its own lease, never an old
    /// panel stamp. A late callback cannot hide a newer editor; root's
    /// Commit/Cancel buttons use the typed after-redeem methods above.
    pub fn cancel_rename(&mut self, lease: &RenameLease) -> Result<(), Block> {
        self.check_life()?;
        self.rename_draft(lease)?;
        self.hide();
        Ok(())
    }

    fn job(&mut self, command: Operation) -> Result<Job, Block> {
        let key = self.ledger.start(command.expected())?;
        Ok(Job { flight: Flight { origin: Rc::clone(&self.origin), token: self.token, key }, command })
    }
    pub fn next(&mut self, context: flat::Context) -> Result<Option<Job>, Block> {
        self.check_life()?;
        if self.pending() {
            return Err(Block::Pending);
        }
        if self.owner.is_none() {
            return Ok(None);
        }
        if context != flat::Context::Ready {
            self.invalidate();
            return Err(Block::Busy);
        }
        match self.state {
            State::NeedSnapshot => self.job(Operation::Snapshot).map(Some),
            State::NeedLayers(stamp) => self.job(Operation::Layers(stamp)).map(Some),
            State::Ready(_) | State::Hidden => Ok(None),
            State::Renaming(_) if self.rename_active() => Ok(None),
            State::Renaming(_) => {
                self.hide();
                Err(Block::Stale)
            }
            State::RenamePending => Err(Block::Pending),
            State::ModelUnavailable => Err(Block::ModelUnavailable),
            State::Faulted => Err(Block::Uncertain),
        }
    }

    /// Check before consuming a terminal receipt. A replacement pane can be
    /// visible on this same document while the old flight still needs completion.
    pub fn flight_current(&self, flight: &Flight) -> bool {
        Rc::ptr_eq(&flight.origin, &self.origin) && flight.token == self.token && self.ledger.dispatch_ready(flight.key)
    }

    /// Recheck the originating controller and latest UI gate just before
    /// the sole driver's actual worker submission. A delayed, not-yet-sent
    /// action invalidated by input/hiding never becomes a claimed command.
    /// Return its exact Flight as Unstarted instead. Once submitted the
    /// driver must consume the terminal receipt even if the pane is gone.
    pub fn dispatch_ready(&self, job: &Job, context: flat::Context) -> Result<(), Block> {
        self.check_life()?;
        if !self.flight_current(&job.flight) {
            return Err(Block::Stale);
        }
        if self.owner.is_none() {
            return Err(Block::Hidden);
        }
        if job.is_rename() && !matches!(self.state, State::RenamePending) {
            return Err(Block::Stale);
        }
        if context != flat::Context::Ready {
            return Err(Block::Busy);
        }
        Ok(())
    }

    /// Central focus after-redeem or validated local composite route only.
    /// Reject a different panel publication before changing the current one.
    /// Retire its original mount BEFORE handing the sealed action to the
    /// transport; neither an offered nor accepted command is a document edit.
    pub fn edit(&mut self, mount: PanelStamp, ticket: Ticket, context: flat::Context) -> Result<Job, Block> {
        self.check_life()?;
        if self.pending() {
            return Err(Block::Pending);
        }
        let Some(live) = self.mounted.as_ref().filter(|live| live.stamp() == mount) else {
            return Err(Block::Stale);
        };
        if !live.publication_live() {
            // The central frame may have unmounted/retired this visual
            // before its delayed callback reached the controller. The
            // retired focus owner cannot be re-published under that epoch.
            self.hide();
            return Err(Block::Stale);
        }
        let State::Ready(presented) = &self.state else {
            return Err(Block::NotReady);
        };
        let stamp = presented.stamp;
        if context != flat::Context::Ready {
            self.invalidate();
            return Err(Block::Busy);
        }
        let Ticket::Artwork(request) = ticket else {
            self.invalidate();
            return Err(Block::ModelUnavailable);
        };
        // No UI state survives which could turn another button from the same
        // receipt into a second action, even if the worker does not start.
        self.fresh_required();
        self.job(Operation::Edit(stamp, request))
    }

    pub fn complete<J, D>(&mut self, flight: Flight, terminal: Terminal<J, D>) -> Receipt {
        if !Rc::ptr_eq(&flight.origin, &self.origin) || flight.token != self.token {
            self.fault();
            return Receipt::Uncertain;
        }
        let rename = matches!(flight.key.kind, Expected::Rename(_));
        let current = match self.ledger.complete(flight.key) {
            Ok(current) => current && self.owner.is_some() && !self.closed && !rename,
            Err(_) => {
                self.fault();
                return Receipt::Uncertain;
            }
        };
        // A rename receipt belongs to the old editor, which was already
        // closed. Retire that editor epoch if still current, without
        // disrupting a fresh pane the shell may have requested while the
        // original claimed job was in flight.
        if rename && matches!(self.state, State::RenamePending) {
            self.fresh_required();
        }
        match terminal {
            Terminal::Uncertain => {
                self.fault();
                Receipt::Uncertain
            }
            Terminal::Unstarted(reason) => {
                self.fresh_required();
                Receipt::Unstarted(reason)
            }
            Terminal::Matched(Err(error)) => {
                if current && matches!(&error, OwnerError::Layers(flat::Disabled::ModelRequiresScope)) {
                    self.state = State::ModelUnavailable;
                    return Receipt::ModelUnavailable;
                }
                self.fresh_required();
                Receipt::OwnerRefused(error)
            }
            Terminal::Matched(Ok(event)) => match (flight.key.kind, event) {
                (Expected::Snapshot, Event::Snapshot(snapshot)) if snapshot.stamp.token() == self.token => {
                    if !current {
                        return Receipt::Revoked;
                    }
                    if !ready(&snapshot) {
                        self.fresh_required();
                        return Receipt::Busy;
                    }
                    self.state = State::NeedLayers(snapshot.stamp);
                    Receipt::NeedLayers
                }
                (Expected::Layers(expected), Event::Layers { stamp, snapshot }) if stamp == expected => {
                    if !current {
                        return Receipt::Revoked;
                    }
                    if snapshot.model_unsupported() {
                        self.state = State::ModelUnavailable;
                        return Receipt::ModelUnavailable;
                    }
                    let Some(publication) = self.publication.checked_add(1).and_then(NonZeroU64::new) else {
                        self.fault();
                        return Receipt::Uncertain;
                    };
                    self.publication = publication.get();
                    self.state = State::Ready(Presented { stamp, snapshot, publication });
                    Receipt::LayersReady
                }
                (Expected::Edit(before) | Expected::Rename(before), Event::LayerAction { stamp, outcome })
                    if stamp.token() == self.token && (outcome != flat::Outcome::Applied || stamp != before) =>
                {
                    self.fresh_required();
                    // Even after hiding/revocation, the claimed worker result
                    // remains real. Caller may schedule the actual frame/read;
                    // no stale panel is allowed to display it optimistically.
                    Receipt::Action { stamp, outcome, current_mount: current }
                }
                _ => {
                    self.fault();
                    Receipt::Uncertain
                }
            },
        }
    }

    /// Called once per accepted real layer publication. Same-publication
    /// frame-only renders retain this Rc and the central focus contribution.
    /// On a shell ownership/eligibility transition call hide/show or invalidate
    /// before requesting another mount. No action can mount from pending work.
    pub fn mount(&mut self, surface: Surface<'_>, include_properties: bool) -> Result<Mounted, Block> {
        self.mount_config(surface, include_properties, false)
    }

    /// Only the actual host with a working central rename editor contribution
    /// can opt in to the local launcher. Use at initial publication; changed
    /// host/geometry policies need a fresh qualified read, not a remint.
    pub fn mount_with_rename(&mut self, surface: Surface<'_>, include_properties: bool) -> Result<Mounted, Block> {
        self.mount_config(surface, include_properties, true)
    }

    fn mount_config(
        &mut self,
        surface: Surface<'_>,
        include_properties: bool,
        rename_host: bool,
    ) -> Result<Mounted, Block> {
        self.check_life()?;
        if self.pending() {
            return Err(Block::Pending);
        }
        if !surface.visible || !surface.geometry.interactive {
            self.hide();
            return Err(Block::Hidden);
        }
        let State::Ready(presented) = &self.state else {
            return Err(Block::NotReady);
        };
        let owner = self.owner.ok_or(Block::Hidden)?;
        let panel = PanelStamp { owner, publication: presented.publication };
        if let Some(current) = self.mounted.as_ref() {
            if !current.publication_live() {
                // N5 removed the mount or failed closed. Its owner epoch
                // may never be published again. Require show(fresh_owner).
                self.hide();
                return Err(Block::Stale);
            }
            if current.stamp() == panel {
                return Ok(Mounted::Retain(Rc::clone(current)));
            }
            return Err(Block::Stale);
        }
        let detached = if include_properties {
            property::artwork_visible_detached(surface.namespace, &presented.snapshot).map_err(Block::Property)?
        } else {
            None
        };
        let ids = self.focus.as_mut().ok_or(Block::Hidden)?;
        let focus::Prepared { mount, contribution } = ids
            .artwork_with_rename(panel, surface, &presented.snapshot, detached, rename_host)
            .map_err(Block::Focus)?;
        let mount = Rc::new(mount);
        self.mounted = Some(Rc::clone(&mount));
        Ok(Mounted::Publish { mount, contribution })
    }
}

impl Drop for LayerController {
    fn drop(&mut self) {
        self.retire_rename_owner();
        self.drop_mount();
        if let Some(mut focus) = self.focus.take() {
            focus.retire();
        }
    }
}

fn ready(snapshot: &DocumentSnapshot) -> bool {
    let busy = &snapshot.busy;
    snapshot.phase == Phase::Active
        && busy.queued.0 == 0
        && busy.returned_actions == 0
        && !busy.input_unsettled
        && !busy.editor_open
        && busy.export_stage.is_empty()
        && busy.canvas_error.is_none()
}

#[cfg(test)]
mod worker_tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
    use super::*;
    use crate::{
        app_actions::DirectCoreOnly,
        dispatch::{Progress, Request},
        document_session::{HostWork, Leave, Next, Start},
        document_worker::{Config, DocumentWorker, Outcome},
        focus_accessibility::Scope,
        layer_inspector_view::Geometry,
    };
    use menrva_core::ArtworkStore;
    use std::{
        convert::Infallible,
        fs,
        path::PathBuf,
        sync::atomic::{AtomicU64, Ordering},
        thread,
        time::{Duration, Instant},
    };

    type Worker = DocumentWorker<Infallible, Infallible>;
    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn scratch_config() -> (Scratch, Config) {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = std::env::temp_dir().join(format!(
            "menrva-layer-controller-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        let scratch = Scratch(root);
        let locks = scratch.0.join("open");
        fs::create_dir(&locks).unwrap();
        let store = ArtworkStore::open(scratch.0.join("gallery").into_os_string().into_string().unwrap());
        (scratch, Config { store, locks, capacity: 2, request_limit: 2, weight_limit: 8 })
    }
    fn fixture() -> (Scratch, Worker, SessionToken) {
        let (scratch, config) = scratch_config();
        let mut worker = DocumentWorker::spawn(config, || DirectCoreOnly).unwrap();
        let Terminal::Matched(Ok(Event::Opened(token))) =
            issue(&mut worker, None, Command::Open(Start::New { width: 27, height: 19 }))
        else {
            panic!("actual worker failed to open")
        };
        (scratch, worker, token)
    }
    fn issue<J: Send + 'static, D: Send + 'static>(
        worker: &mut DocumentWorker<J, D>,
        origin: Option<SessionToken>,
        command: Command<J>,
    ) -> Terminal<J, D> {
        let ticket = worker.ticket();
        assert_eq!(ticket.generation(), origin);
        if let Err((reason, _)) = worker.submit(ticket, command) {
            return Terminal::Unstarted(reason);
        }
        let end = Instant::now() + Duration::from_secs(60);
        loop {
            if let Some(reply) = worker.poll().unwrap() {
                assert_eq!(reply.ticket, ticket);
                assert_eq!(reply.current, worker.ticket().generation());
                return match reply.outcome {
                    Outcome::Ran(result) => Terminal::Matched(result),
                    Outcome::Returned(reason, _) => Terminal::Unstarted(reason),
                };
            }
            assert!(Instant::now() < end, "worker receipt missing");
            thread::park_timeout(Duration::from_millis(1));
        }
    }
    fn raw<J: Send + 'static, D: Send + 'static>(
        worker: &mut DocumentWorker<J, D>,
        token: SessionToken,
        command: Command<J>,
    ) -> Event<J, D> {
        let Terminal::Matched(Ok(event)) = issue(worker, Some(token), command) else {
            panic!("raw worker route failed")
        };
        event
    }
    fn drive<J: Send + 'static, D: Send + 'static>(
        worker: &mut DocumentWorker<J, D>,
        controller: &mut LayerController,
        job: Job,
    ) -> Receipt {
        controller.dispatch_ready(&job, flat::Context::Ready).unwrap();
        let token = job.token();
        let (flight, command) = job.into_worker::<J>();
        controller.complete(flight, issue(worker, Some(token), command))
    }
    fn refresh<J: Send + 'static, D: Send + 'static>(
        worker: &mut DocumentWorker<J, D>,
        controller: &mut LayerController,
    ) {
        let job = controller.next(flat::Context::Ready).unwrap().unwrap();
        assert!(matches!(drive(worker, controller, job), Receipt::NeedLayers));
        let job = controller.next(flat::Context::Ready).unwrap().unwrap();
        assert!(matches!(drive(worker, controller, job), Receipt::LayersReady));
        assert!(controller.has_view());
    }
    fn owner(n: u64) -> OwnerEpoch {
        OwnerEpoch(NonZeroU64::new(n).unwrap())
    }
    fn surface() -> Surface<'static> {
        Surface {
            namespace: "worker-layer",
            geometry: Geometry::new(300.0),
            scope: Scope::Workspace,
            tab_base: 100,
            visible: true,
            blend_expanded: true,
        }
    }
    fn view(controller: &LayerController) -> &Presented {
        let State::Ready(snapshot) = &controller.state else { panic!("no real view") };
        snapshot
    }
    fn mount(controller: &mut LayerController) -> Rc<LayerMount> {
        let Mounted::Publish { mount, contribution: Some(_) } = controller.mount(surface(), true).unwrap() else {
            panic!("expected fresh contribution")
        };
        mount
    }
    fn close<J: Send + 'static, D: Send + 'static>(worker: &mut DocumentWorker<J, D>, token: SessionToken) {
        assert!(matches!(raw(worker, token, Command::BeginRetirement), Event::Draining));
        assert!(matches!(raw(worker, token, Command::Advance), Event::Progress(Progress::Executed)));
        let Event::Reviewing(stamp) = raw(worker, token, Command::FinishRetirement) else { panic!("missing review") };
        assert!(matches!(
            raw(worker, token, Command::Commit(stamp, Leave::DiscardReviewedChanges, Next::Close, HostWork::Settled)),
            Event::Committed { next: None, .. }
        ));
        assert!(matches!(issue(worker, None, Command::Stop), Terminal::Matched(Ok(Event::Stopped))));
        let end = Instant::now() + Duration::from_secs(5);
        while !worker.try_join().unwrap() {
            assert!(Instant::now() < end);
            thread::park_timeout(Duration::from_millis(1));
        }
    }

    fn rename_editor(n: u64) -> FocusId {
        FocusId { owner: owner(n), control: 1 }
    }

    fn take_contributed_action<A>(contribution: Contribution<A>, id: FocusId) -> A {
        let at = contribution.controls().filter(|c| c.enabled && c.role.activates()).position(|c| c.id == id).unwrap();
        let mut i = 0;
        let mut receipt = None;
        let _ = contribution.map_activation(|action| {
            if i == at {
                receipt = Some(action);
            }
            i += 1;
        });
        receipt.unwrap()
    }

    fn layer_data(snapshot: &flat::Snapshot) -> Vec<flat::LayerRow> {
        snapshot.rows().map(|row| row.data.clone()).collect()
    }

    // Only eligibility derived from a row's position can change; the move
    // must preserve its actual content metadata, selection and hierarchy.
    fn assert_swapped(before: &[flat::LayerRow], after: &[flat::LayerRow]) {
        assert_eq!(before.len(), 2);
        assert_eq!(after.len(), 2);
        // This witness has exactly two ordinary root paint rows, with no
        // group, mask or filter. Core can_clip requires paint immediately
        // below in the same group: the top row can clip, the bottom cannot.
        // Derive the value from this actual stack topology, not the reply.
        assert!(before.iter().all(|row| row.kind == flat::Kind::Paint
            && row.parent.is_none()
            && row.depth == 0
            && !row.locked
            && !row.clipped
            && row.filter.is_none()
            && row.plugin_kind.is_none()
            && !row.text));
        assert_eq!([before[0].can_clip, before[1].can_clip], [true, false]);
        for (position, (expected, got)) in before.iter().rev().zip(after).enumerate() {
            let mut expected = expected.clone();
            expected.can_clip = position == 0;
            assert_eq!(&expected, got);
        }
    }

    fn assert_swapped_rejects_wrong_clip_flags(before: &[flat::LayerRow], after: &[flat::LayerRow]) {
        // A genuine worker reply passed above; change ONLY one derived bit
        // in each of its retained pre/post views. The old copy-from-reply
        // comparison would accept these corrupted postimage flags.
        for position in 0..2 {
            let mut wrong_before = before.to_vec();
            wrong_before[position].can_clip = !wrong_before[position].can_clip;
            assert!(
                std::panic::catch_unwind(|| assert_swapped(&wrong_before, after)).is_err(),
                "wrong original can_clip at {position}"
            );
            let mut wrong_after = after.to_vec();
            wrong_after[position].can_clip = !wrong_after[position].can_clip;
            assert!(
                std::panic::catch_unwind(|| assert_swapped(before, &wrong_after)).is_err(),
                "wrong reordered can_clip at {position}"
            );
        }
    }

    fn move_current_down<J: Send + 'static, D: Send + 'static>(
        worker: &mut DocumentWorker<J, D>,
        controller: &mut LayerController,
        token: SessionToken,
    ) -> (Stamp, Vec<flat::LayerRow>, Vec<flat::LayerRow>) {
        use crate::focus_accessibility::Role as FocusRole;
        refresh(worker, controller);
        let initial = view(controller).snapshot.clone();
        assert_eq!(initial.rows().count(), 1);
        let mounted = mount(controller);
        let add = Ticket::Artwork(initial.panel_request(flat::PanelAction::AddPaint).unwrap());
        let job = controller.edit(mounted.stamp(), add, flat::Context::Ready).unwrap();
        assert!(matches!(
            drive(worker, controller, job),
            Receipt::Action { outcome: flat::Outcome::Applied, current_mount: true, .. }
        ));
        refresh(worker, controller);
        let original = view(controller).snapshot.clone();
        let stamp = view(controller).stamp;
        let before = layer_data(&original);
        assert_eq!(before.len(), 2);
        assert!(
            before.first().unwrap().current && !before.last().unwrap().current && before.iter().all(|row| !row.picked)
        );
        assert!(before.iter().all(|row| row.kind == flat::Kind::Paint && row.parent.is_none()));
        let row = original.rows().next().unwrap().key;

        // This is the actual mounted button bank, not a substitute request
        // constructed with a different row/direction. The test models the
        // root's central focus transfer, not a live GPUI pointer event.
        let Mounted::Publish { mount, contribution: Some(contribution) } = controller.mount(surface(), true).unwrap()
        else {
            panic!("missing qualified reorder contribution")
        };
        let prefix = format!("{}-artwork-layer-inspector-{}", surface().namespace, row.element_id());
        let down = mount.id(&format!("{prefix}-move-down")).unwrap();
        let up = mount.id(&format!("{prefix}-move-up")).unwrap();
        assert!(contribution.controls().any(|c| c.id == down && c.enabled && c.role == FocusRole::Button));
        assert!(contribution.controls().any(|c| c.id == up && !c.enabled && c.role == FocusRole::Button));
        let ticket = take_contributed_action(contribution, down).activate().unwrap();

        let duplicate = || Ticket::Artwork(original.sibling_move_request(row, flat::SiblingDirection::Down).unwrap());
        let job = controller.edit(mount.stamp(), ticket, flat::Context::Ready).unwrap();
        assert_eq!(job.token(), token);
        assert!(controller.pending() && !mount.publication_live() && !controller.has_view());
        assert!(matches!(controller.edit(mount.stamp(), duplicate(), flat::Context::Ready), Err(Block::Pending)));
        controller.dispatch_ready(&job, flat::Context::Ready).unwrap();
        let (flight, command) = job.into_worker::<J>();
        assert!(matches!(&command, Command::LayerAction(got, _, flat::Context::Ready) if *got == stamp));
        let Receipt::Action { stamp: after, outcome: flat::Outcome::Applied, current_mount: true } =
            controller.complete(flight, issue(worker, Some(token), command))
        else {
            panic!("missing actual sibling move receipt")
        };
        assert_eq!(after.token(), token);
        assert_ne!(after, stamp);
        assert!(!controller.has_view());
        assert!(matches!(controller.mount(surface(), true), Err(Block::NotReady)));
        // Even a caller bypassing the retired display must not replay the
        // original command. The real worker rejects its old document stamp.
        let delayed = original.sibling_move_request(row, flat::SiblingDirection::Down).unwrap();
        assert!(matches!(
            issue(worker, Some(token), Command::LayerAction(stamp, delayed, flat::Context::Ready)),
            Terminal::Matched(Err(OwnerError::StaleReview))
        ));
        refresh(worker, controller);
        assert_eq!(view(controller).stamp, after);
        let swapped = layer_data(&view(controller).snapshot);
        assert_swapped(&before, &swapped);
        assert_eq!(layer_data(&original), before);

        let Mounted::Publish { mount: fresh, contribution: Some(contribution) } =
            controller.mount(surface(), true).unwrap()
        else {
            panic!("missing fresh reordered mount")
        };
        assert_ne!(fresh.stamp(), mount.stamp());
        assert!(matches!(controller.edit(mount.stamp(), duplicate(), flat::Context::Ready), Err(Block::Stale)));
        // Same row's direction switches at the new boundary. An old Down
        // action cannot secretly move the other row or become an Up action.
        assert!(fresh.id(&format!("{prefix}-move-down")).is_none());
        assert!(fresh.id(&format!("{prefix}-move-up")).is_none());
        let current = view(controller).snapshot.rows().find(|r| r.data.current).unwrap();
        assert_eq!(current.key.layer(), row.layer());
        let prefix = format!("{}-artwork-layer-inspector-{}", surface().namespace, current.key.element_id());
        let fresh_down = fresh.id(&format!("{prefix}-move-down")).unwrap();
        let fresh_up = fresh.id(&format!("{prefix}-move-up")).unwrap();
        assert_ne!(fresh_down, down);
        assert_ne!(fresh_up, up);
        assert!(contribution.controls().any(|c| c.id == fresh_down && !c.enabled));
        assert!(contribution.controls().any(|c| c.id == fresh_up && c.enabled));
        assert!(controller.has_view());
        (after, before, swapped)
    }

    #[test]
    fn actual_worker_sibling_move_redeems_original_direction_and_requires_fresh_selection_snapshot() {
        let (_scratch, mut worker, token) = fixture();
        let mut controller = LayerController::new(token);
        controller.show(owner(70)).unwrap();
        let (stamp, before, after) = move_current_down(&mut worker, &mut controller, token);
        assert_swapped(&before, &after);
        assert_swapped_rejects_wrong_clip_flags(&before, &after);
        let Event::Snapshot(snapshot) = raw(&mut worker, token, Command::Snapshot) else {
            panic!("no document snapshot after reorder")
        };
        assert_eq!(snapshot.stamp, stamp);
        assert_eq!(snapshot.current_layer.unwrap().0, before.first().unwrap().id);
        // Headless core metadata does not qualify editable-canvas history.
        assert!(!snapshot.canvas_made);
        controller.retire();
        close(&mut worker, token);
    }

    #[cfg(feature = "native-viewport")]
    struct NativeFixture {
        worker: crate::viewport_runtime::native::Worker<crate::frame_publisher::FrameTask<menrva_core::CanvasSession>>,
        token: SessionToken,
        viewport: crate::native_viewport::NativeViewport,
        // Keep both the actual Studio channel and the artwork store alive
        // for the duration of the worker. Scratch is dropped last.
        _actions: crate::studio_action_host::ActionView,
        _scratch: Scratch,
    }

    #[cfg(feature = "native-viewport")]
    fn native_fixture() -> NativeFixture {
        use crate::{
            frame_publisher::FrameTask,
            native_viewport::NativeViewport,
            staging::StagingPool,
            studio_action_host::{self, CursorPolicy},
            viewport::{Completion, TargetLimits},
            viewport_runtime::native::{Receipt as FrameReceipt, Renderer, Request as Frame, Worker as NativeWorker},
        };
        use gpui::{Bounds, point, px, size};
        use menrva_core::CanvasSession;
        use menrva_gpu::Gpu;
        type Task = FrameTask<CanvasSession>;
        let (scratch, config) = scratch_config();
        let limits = TargetLimits { max_edge: 65, max_bytes: 65 * 37 * 4 };
        let pool = StagingPool::new(2, 2 * 65 * 37 * 4);
        let (factory, mut actions) = studio_action_host::channel();
        let mut worker = NativeWorker::<Task>::spawn(config, move || {
            Renderer::<_, Task, _>::new(factory.host(), Gpu::headless, limits, pool.clone())
        })
        .unwrap();
        let Terminal::Matched(Ok(Event::Opened(token))) =
            issue(&mut worker, None, Command::Open(Start::New { width: 27, height: 19 }))
        else {
            panic!("actual native worker failed to open")
        };
        let Event::Frame(FrameReceipt::Bound { token: bound, session, binding }) =
            raw(&mut worker, token, Command::Frame(Frame::bind(token)))
        else {
            panic!("no native binding")
        };
        assert_eq!(bound, token);
        assert!(actions.attach(token, &session, CursorPolicy::Hidden));
        let mut viewport = NativeViewport::new().unwrap();
        viewport.attach(Some(*binding)).unwrap();
        viewport.resize(Bounds::new(point(px(0.), px(0.)), size(px(65.), px(37.))), 1.).unwrap().unwrap();
        let job = viewport.begin().unwrap().unwrap();
        let Event::Frame(FrameReceipt::Finished { token: drawn, delivery }) =
            raw(&mut worker, token, Command::Frame(Frame::draw(token, job)))
        else {
            panic!("actual renderer did not draw")
        };
        assert_eq!(drawn, token);
        assert_eq!(viewport.publish(delivery).unwrap(), Completion::Accepted);
        let Event::Snapshot(initial) = raw(&mut worker, token, Command::Snapshot) else {
            panic!("no initial editor state")
        };
        assert!(initial.canvas_made && !initial.can_undo && !initial.can_redo);

        NativeFixture { worker, token, viewport, _actions: actions, _scratch: scratch }
    }

    #[cfg(feature = "native-viewport")]
    #[test]
    #[ignore = "requires an editable GPU and the serial native qualification slot"]
    fn actual_native_worker_sibling_move_is_one_history_step_with_retained_selection() {
        use crate::document_session::History;
        let mut fixture = native_fixture();
        let worker = &mut fixture.worker;
        let token = fixture.token;
        let mut controller = LayerController::new(token);
        controller.show(owner(71)).unwrap();
        let (mut stamp, before, after) = move_current_down(worker, &mut controller, token);
        let Event::Snapshot(moved) = raw(worker, token, Command::Snapshot) else { panic!("no moved state") };
        assert!(moved.canvas_made && moved.can_undo && !moved.can_redo);
        assert_eq!(moved.stamp, stamp);
        assert_eq!(moved.current_layer.unwrap().0, before.first().unwrap().id);

        // Verify the actual history step, not the optional command name.
        // Undo must restore only the order, and Redo must restore the exact
        // new order and selection. A second Undo removes the added layer,
        // proving the move was one step rather than zero or several.
        for (direction, expected) in [(History::Undo, &before), (History::Redo, &after), (History::Undo, &before)] {
            controller.invalidate();
            let Event::History(history) = raw(worker, token, Command::History(stamp, direction)) else {
                panic!("missing native history receipt")
            };
            assert_eq!(history.before, stamp);
            assert_eq!(history.action, direction);
            assert_ne!(history.after, stamp);
            stamp = history.after;
            refresh(worker, &mut controller);
            assert_eq!(view(&controller).stamp, stamp);
            assert_eq!(&layer_data(&view(&controller).snapshot), expected);
            let Event::Snapshot(snapshot) = raw(worker, token, Command::Snapshot) else {
                panic!("no history snapshot")
            };
            assert_eq!(snapshot.stamp, stamp);
            assert_eq!(snapshot.current_layer.unwrap().0, before.first().unwrap().id);
            assert!(snapshot.can_undo);
            assert_eq!(snapshot.can_redo, direction == History::Undo);
        }
        controller.invalidate();
        let Event::History(history) = raw(worker, token, Command::History(stamp, History::Undo)) else {
            panic!("missing add-layer undo")
        };
        assert_eq!(history.before, stamp);
        assert_ne!(history.after, stamp);
        refresh(worker, &mut controller);
        assert_eq!(view(&controller).stamp, history.after);
        let restored = layer_data(&view(&controller).snapshot);
        assert_eq!(restored.len(), 1);
        assert_eq!(restored.first().unwrap().id, before.last().unwrap().id);
        assert!(restored.first().unwrap().current);
        let Event::Snapshot(final_state) = raw(worker, token, Command::Snapshot) else {
            panic!("no restored history state")
        };
        assert!(!final_state.can_undo && final_state.can_redo);
        assert_eq!(final_state.current_layer.unwrap().0, restored.first().unwrap().id);
        controller.retire();
        fixture.viewport.attach(None).unwrap();
        close(worker, token);
    }

    fn take_pair<A>(contribution: Contribution<A>, first: FocusId, second: FocusId) -> (A, A) {
        assert_ne!(first, second);
        let controls: Vec<_> =
            contribution.controls().filter(|c| c.enabled && c.role.activates()).map(|c| c.id).collect();
        let mut index = 0;
        let (mut a, mut b) = (None, None);
        let _ = contribution.map_activation(|action| {
            let id = *controls.get(index).unwrap();
            index += 1;
            if id == first {
                a = Some(action);
            } else if id == second {
                b = Some(action);
            }
        });
        (a.unwrap(), b.unwrap())
    }

    struct OpacityWitness {
        selected_top: Vec<flat::LayerRow>,
        selected_bottom: Vec<flat::LayerRow>,
        changed: Vec<flat::LayerRow>,
        stamp: Stamp,
    }

    fn opacity_step_after_selection<J: Send + 'static, D: Send + 'static>(
        worker: &mut DocumentWorker<J, D>,
        controller: &mut LayerController,
        token: SessionToken,
    ) -> OpacityWitness {
        use crate::focus_accessibility::Role as FocusRole;
        refresh(worker, controller);
        let initial = view(controller).snapshot.clone();
        assert_eq!(initial.rows().count(), 1);
        let first = mount(controller);
        let job = controller
            .edit(
                first.stamp(),
                Ticket::Artwork(initial.panel_request(flat::PanelAction::AddPaint).unwrap()),
                flat::Context::Ready,
            )
            .unwrap();
        assert!(matches!(
            drive(worker, controller, job),
            Receipt::Action { outcome: flat::Outcome::Applied, current_mount: true, .. }
        ));
        refresh(worker, controller);
        let original = view(controller).snapshot.clone();
        let selected_top = layer_data(&original);
        let [top, bottom] = selected_top.as_slice() else { panic!("expected two real layers") };
        assert!(top.current && !bottom.current);
        assert!(selected_top.iter().all(|row| row.kind == flat::Kind::Paint && !row.picked && row.opacity == 1.0));
        let top_key = original.rows().find(|row| row.data.id == top.id).unwrap().key;
        let bottom_key = original.rows().find(|row| row.data.id == bottom.id).unwrap().key;
        let before_selection = view(controller).stamp;
        let Mounted::Publish { mount: old, contribution: Some(contribution) } =
            controller.mount(surface(), true).unwrap()
        else {
            panic!("missing real layer bank")
        };

        let top_property = format!("{}-properties-{}", surface().namespace, top_key.element_id());
        let top_down = old.id(&format!("{top_property}-opacity-decrease")).unwrap();
        let select_bottom = old
            .id(&format!("{}-artwork-layer-inspector-{}-select", surface().namespace, bottom_key.element_id()))
            .unwrap();
        assert!(contribution.controls().any(|c| c.id == top_down && c.enabled && c.role == FocusRole::Button));
        assert!(contribution.controls().any(|c| c.id == select_bottom && c.enabled && c.role == FocusRole::Toggle));
        let (delayed_opacity, select) = take_pair(contribution, top_down, select_bottom);

        // Both actions came from the actual current mounted contribution.
        // Model the root's focus redemption, not a synthetic native event.
        let job = controller.edit(old.stamp(), select.activate().unwrap(), flat::Context::Ready).unwrap();
        assert!(controller.pending() && !old.publication_live());
        assert!(matches!(delayed_opacity.activate(), Err(focus::Error::Stale)));
        let Receipt::Action { stamp: after_selection, outcome: flat::Outcome::Applied, current_mount: true } =
            drive(worker, controller, job)
        else {
            panic!("no actual select receipt")
        };
        assert_eq!(after_selection.token(), token);
        assert_ne!(after_selection, before_selection);
        refresh(worker, controller);
        assert_eq!(view(controller).stamp, after_selection);
        let selected_bottom = layer_data(&view(controller).snapshot);
        let mut expect_selected = selected_top.clone();
        for row in &mut expect_selected {
            row.current = row.id == bottom.id;
        }
        assert_eq!(selected_bottom, expect_selected);

        let snap = view(controller).snapshot.clone();
        let selected_key = snap.current_visible_row().unwrap().0;
        assert_eq!(selected_key.layer(), bottom.id);
        let prefix = format!("{}-properties-{}", surface().namespace, selected_key.element_id());
        let Mounted::Publish { mount: replaced, contribution: Some(contribution) } =
            controller.mount(surface(), true).unwrap()
        else {
            panic!("missing selected layer opacity bank")
        };
        assert!(replaced.id(&format!("{top_property}-opacity-decrease")).is_none());
        let delayed_id = replaced.id(&format!("{prefix}-opacity-decrease")).unwrap();
        let delayed = take_contributed_action(contribution, delayed_id);
        let delayed_ticket = Ticket::Artwork(snap.row_request(selected_key, flat::RowAction::Opacity(0.75)).unwrap());
        let old_epoch = replaced.stamp().owner;
        let new_epoch = OwnerEpoch(NonZeroU64::new(old_epoch.0.get() + 1).unwrap());
        controller.hide();
        assert!(!replaced.publication_live());
        assert!(matches!(controller.show(old_epoch), Err(Block::Stale)));
        controller.show(new_epoch).unwrap();
        refresh(worker, controller);
        // Reopen the owner without a document action. Same document Stamp
        // is not permission to redeem the old publication or focus ID.
        assert_eq!(view(controller).stamp, after_selection);
        assert_eq!(layer_data(&view(controller).snapshot), selected_bottom);
        assert!(matches!(delayed.activate(), Err(focus::Error::Stale)));
        let fresh = view(controller).snapshot.clone();
        let fresh_key = fresh.current_visible_row().unwrap().0;
        assert_eq!(fresh_key.layer(), bottom.id);
        let prefix = format!("{}-properties-{}", surface().namespace, fresh_key.element_id());
        let Mounted::Publish { mount: current, contribution: Some(contribution) } =
            controller.mount(surface(), true).unwrap()
        else {
            panic!("missing fresh selected opacity bank")
        };
        assert_eq!(current.stamp().owner, new_epoch);
        let decrease = current.id(&format!("{prefix}-opacity-decrease")).unwrap();
        let increase = current.id(&format!("{prefix}-opacity-increase")).unwrap();
        assert_ne!(decrease, delayed_id);
        assert!(contribution.controls().any(|c| c.id == decrease && c.enabled && c.role == FocusRole::Button));
        assert!(contribution.controls().any(|c| c.id == increase && !c.enabled && c.role == FocusRole::Button));
        assert!(matches!(controller.edit(replaced.stamp(), delayed_ticket, flat::Context::Ready), Err(Block::Stale)));
        assert!(controller.has_view() && !controller.pending());
        assert_eq!(view(controller).stamp, after_selection);

        // Original mounted step owns exactly one committed whole-percent
        // change. No numerical gesture is invented and no live preview.
        let ticket = take_contributed_action(contribution, decrease).activate().unwrap();
        let job = controller.edit(current.stamp(), ticket, flat::Context::Ready).unwrap();
        assert_eq!(job.token(), token);
        assert!(controller.pending() && !current.publication_live() && !controller.has_view());
        controller.dispatch_ready(&job, flat::Context::Ready).unwrap();
        let (flight, command) = job.into_worker::<J>();
        assert!(matches!(&command, Command::LayerAction(stamp, _, flat::Context::Ready) if *stamp == after_selection));
        let Receipt::Action { stamp, outcome: flat::Outcome::Applied, current_mount: true } =
            controller.complete(flight, issue(worker, Some(token), command))
        else {
            panic!("missing actual opacity worker receipt")
        };
        assert_eq!(stamp.token(), token);
        assert_ne!(stamp, after_selection);
        assert!(!controller.has_view());
        // An old sealed target cannot be replayed with its original stamp
        // at the actual worker after the successful property edit.
        let duplicate = fresh.row_request(fresh_key, flat::RowAction::Opacity(0.99)).unwrap();
        assert!(matches!(
            issue(worker, Some(token), Command::LayerAction(after_selection, duplicate, flat::Context::Ready)),
            Terminal::Matched(Err(OwnerError::StaleReview))
        ));
        refresh(worker, controller);
        assert_eq!(view(controller).stamp, stamp);
        let changed = layer_data(&view(controller).snapshot);
        let mut expect_changed = selected_bottom.clone();
        expect_changed.iter_mut().find(|row| row.id == bottom.id).unwrap().opacity = 0.99;
        // Exact opacity, both original identities, current row, order,
        // blend, visibility, and all other real row metadata.
        assert_eq!(changed, expect_changed);
        assert_eq!(layer_data(&fresh), selected_bottom);
        assert_eq!(layer_data(&original), selected_top);

        let Event::Snapshot(after) = raw(worker, token, Command::Snapshot) else {
            panic!("missing real opacity readback")
        };
        assert_eq!(after.stamp, stamp);
        assert_eq!(after.current_layer.unwrap().0, bottom.id);
        OpacityWitness { selected_top, selected_bottom, changed, stamp }
    }

    #[test]
    fn actual_worker_opacity_step_keeps_selected_row_and_retires_old_owner_even_at_same_stamp() {
        let (_scratch, mut worker, token) = fixture();
        let mut controller = LayerController::new(token);
        controller.show(owner(72)).unwrap();
        let witness = opacity_step_after_selection(&mut worker, &mut controller, token);
        assert_eq!(view(&controller).stamp, witness.stamp);
        assert_eq!(witness.selected_top.len(), 2);
        assert_eq!(witness.selected_bottom.iter().find(|row| row.current).unwrap().opacity, 1.0);
        assert_eq!(witness.changed.iter().find(|row| row.current).unwrap().opacity, 0.99);
        let Event::Snapshot(snapshot) = raw(&mut worker, token, Command::Snapshot) else { panic!("no core readback") };
        // Core-only fixture does not qualify editable canvas history.
        assert!(!snapshot.canvas_made);
        controller.retire();
        close(&mut worker, token);
    }

    #[cfg(feature = "native-viewport")]
    #[test]
    #[ignore = "requires an editable GPU and the serial native qualification slot"]
    fn actual_native_worker_opacity_step_is_one_history_step_on_original_selected_row() {
        use crate::document_session::History;
        let mut fixture = native_fixture();
        let worker = &mut fixture.worker;
        let token = fixture.token;
        let mut controller = LayerController::new(token);
        controller.show(owner(74)).unwrap();
        let OpacityWitness { selected_top, selected_bottom, changed, mut stamp } =
            opacity_step_after_selection(worker, &mut controller, token);
        let Event::Snapshot(edited) = raw(worker, token, Command::Snapshot) else { panic!("no editable readback") };
        assert_eq!(edited.stamp, stamp);
        assert!(edited.canvas_made && edited.can_undo && !edited.can_redo);

        // Undo restores only opacity, Redo restores the exact changed
        // state, then another Undo restores the original opacity. The
        // next Undo must be the earlier real Select (not a hidden second
        // opacity step or a stale property bank on the previous row).
        for (direction, expected) in [
            (History::Undo, &selected_bottom),
            (History::Redo, &changed),
            (History::Undo, &selected_bottom),
            (History::Undo, &selected_top),
        ] {
            controller.invalidate();
            let Event::History(history) = raw(worker, token, Command::History(stamp, direction)) else {
                panic!("missing native opacity history receipt")
            };
            assert_eq!(history.before, stamp);
            assert_eq!(history.action, direction);
            assert_ne!(history.after, stamp);
            stamp = history.after;
            refresh(worker, &mut controller);
            assert_eq!(view(&controller).stamp, stamp);
            assert_eq!(&layer_data(&view(&controller).snapshot), expected);
            let Event::Snapshot(state) = raw(worker, token, Command::Snapshot) else { panic!("no history readback") };
            assert_eq!(state.stamp, stamp);
            assert_eq!(state.current_layer.unwrap().0, expected.iter().find(|row| row.current).unwrap().id);
            assert!(state.can_undo);
            assert_eq!(state.can_redo, direction == History::Undo);
        }
        controller.retire();
        fixture.viewport.attach(None).unwrap();
        close(worker, token);
    }

    fn mounted_row_id(mount: &LayerMount, key: flat::RowKey, suffix: &str) -> Option<FocusId> {
        mount.id(&format!("{}-artwork-layer-inspector-{}-{suffix}", surface().namespace, key.element_id()))
    }

    // Exercise the real submitted flight, not a local optimistic flag.
    fn do_layer_ticket<J: Send + 'static, D: Send + 'static>(
        worker: &mut DocumentWorker<J, D>,
        controller: &mut LayerController,
        token: SessionToken,
        mount: &LayerMount,
        ticket: Ticket,
    ) -> Stamp {
        let before = view(controller).stamp;
        let job = controller.edit(mount.stamp(), ticket, flat::Context::Ready).unwrap();
        assert_eq!(job.token(), token);
        assert!(controller.pending() && !mount.publication_live() && !controller.has_view());
        controller.dispatch_ready(&job, flat::Context::Ready).unwrap();
        let (flight, command) = job.into_worker::<J>();
        assert!(matches!(&command, Command::LayerAction(stamp, _, flat::Context::Ready) if *stamp == before));
        let Receipt::Action { stamp, outcome: flat::Outcome::Applied, current_mount: true } =
            controller.complete(flight, issue(worker, Some(token), command))
        else {
            panic!("missing actual layer action receipt")
        };
        assert_eq!(stamp.token(), token);
        assert_ne!(stamp, before);
        assert!(!controller.has_view());
        assert!(matches!(controller.mount(surface(), true), Err(Block::NotReady)));
        refresh(worker, controller);
        assert_eq!(view(controller).stamp, stamp);
        stamp
    }

    struct ClippingWitness {
        unlocked: Vec<flat::LayerRow>,
        locked: Vec<flat::LayerRow>,
        clipped: Vec<flat::LayerRow>,
        stamp: Stamp,
    }

    fn clip_and_unclip_current<J: Send + 'static, D: Send + 'static>(
        worker: &mut DocumentWorker<J, D>,
        controller: &mut LayerController,
        token: SessionToken,
    ) -> ClippingWitness {
        use crate::focus_accessibility::Role as FocusRole;
        refresh(worker, controller);
        let start = view(controller).snapshot.clone();
        assert_eq!(start.rows().count(), 1);
        let panel = mount(controller);
        let add = Ticket::Artwork(start.panel_request(flat::PanelAction::AddPaint).unwrap());
        do_layer_ticket(worker, controller, token, &panel, add);
        let original = view(controller).snapshot.clone();
        let unlocked = layer_data(&original);
        let [top, bottom] = unlocked.as_slice() else { panic!("expected two actual paint rows") };
        assert!(top.current && top.can_clip && !top.locked && !bottom.current && !bottom.can_clip);
        assert!(unlocked.iter().all(|row| row.kind == flat::Kind::Paint && !row.picked && !row.clipped));
        let key = original.current_visible_row().unwrap().0;
        let Mounted::Publish { mount: panel, contribution: Some(contribution) } =
            controller.mount(surface(), true).unwrap()
        else {
            panic!("missing original lock contribution")
        };
        let lock = mounted_row_id(&panel, key, "lock").unwrap();
        assert!(contribution.controls().any(|c| c.id == lock && c.enabled && c.role == FocusRole::Button));
        // Actual current-row Lock is a separate prior layer history step.
        let locked_stamp = do_layer_ticket(
            worker,
            controller,
            token,
            &panel,
            take_contributed_action(contribution, lock).activate().unwrap(),
        );
        let locked_snap = view(controller).snapshot.clone();
        let locked = layer_data(&locked_snap);
        let mut expected = unlocked.clone();
        expected.first_mut().unwrap().locked = true;
        assert_eq!(locked, expected);
        let key = locked_snap.current_visible_row().unwrap().0;
        let Mounted::Publish { mount: old, contribution: Some(contribution) } =
            controller.mount(surface(), true).unwrap()
        else {
            panic!("missing locked layer Clip contribution")
        };
        let clip = mounted_row_id(&old, key, "clipping-mask").unwrap();
        assert!(contribution.controls().any(|c| c.id == clip && c.enabled && c.role == FocusRole::Toggle));
        let delayed = take_contributed_action(contribution, clip);
        let ui_stale = Ticket::Artwork(locked_snap.row_request(key, flat::RowAction::ClippingMask).unwrap());
        let worker_stale = locked_snap.row_request(key, flat::RowAction::ClippingMask).unwrap();

        // Same document Stamp does not revive the retired UI publication.
        let successor = OwnerEpoch(NonZeroU64::new(old.stamp().owner.0.get() + 1).unwrap());
        controller.show(successor).unwrap();
        assert!(!old.publication_live());
        assert!(matches!(controller.show(old.stamp().owner), Err(Block::Stale)));
        refresh(worker, controller);
        assert_eq!(view(controller).stamp, locked_stamp);
        assert_eq!(layer_data(&view(controller).snapshot), locked);
        assert!(matches!(delayed.activate(), Err(focus::Error::Stale)));

        let current = view(controller).snapshot.clone();
        let key = current.current_visible_row().unwrap().0;
        assert_eq!(key.layer(), top.id);
        let Mounted::Publish { mount: panel, contribution: Some(contribution) } =
            controller.mount(surface(), true).unwrap()
        else {
            panic!("missing fresh Clip bank")
        };
        let fresh_id = mounted_row_id(&panel, key, "clipping-mask").unwrap();
        assert_ne!(fresh_id, clip);
        assert!(contribution.controls().any(|c| c.id == fresh_id && c.enabled && c.role == FocusRole::Toggle));
        assert!(matches!(controller.edit(old.stamp(), ui_stale, flat::Context::Ready), Err(Block::Stale)));
        assert!(controller.has_view() && !controller.pending());
        let clipped_stamp = do_layer_ticket(
            worker,
            controller,
            token,
            &panel,
            take_contributed_action(contribution, fresh_id).activate().unwrap(),
        );
        assert_ne!(clipped_stamp, locked_stamp);
        let clipped = layer_data(&view(controller).snapshot);
        let mut expected = locked.clone();
        expected.first_mut().unwrap().clipped = true;
        assert_eq!(clipped, expected);
        assert_eq!(layer_data(&locked_snap), locked);
        assert_eq!(layer_data(&original), unlocked);

        // Deliberately bypass the retired UI and try to wrap the original
        // Clip request with the NEW document Stamp. The worker must still
        // reject the old Inspector ticket; this is not Unclip or a repeat.
        let Event::LayerAction { stamp, outcome } =
            raw(worker, token, Command::LayerAction(clipped_stamp, worker_stale, flat::Context::Ready))
        else {
            panic!("missing worker stale-ticket refusal")
        };
        assert_eq!(stamp, clipped_stamp);
        assert_eq!(outcome, flat::Outcome::Refused(flat::Disabled::Stale));
        controller.invalidate();
        refresh(worker, controller);
        assert_eq!(view(controller).stamp, clipped_stamp);
        assert_eq!(layer_data(&view(controller).snapshot), clipped);

        // Real accepted Clip readback now supplies the original qualified
        // Unclip toggle; do not manufacture a second action from a row ID.
        let current = view(controller).snapshot.clone();
        let key = current.current_visible_row().unwrap().0;
        assert_eq!(key.layer(), top.id);
        let Mounted::Publish { mount: panel, contribution: Some(contribution) } =
            controller.mount(surface(), true).unwrap()
        else {
            panic!("missing fresh Unclip bank")
        };
        let unclip = mounted_row_id(&panel, key, "clipping-mask").unwrap();
        assert_ne!(unclip, fresh_id);
        assert!(contribution.controls().any(|c| c.id == unclip && c.enabled && c.role == FocusRole::Toggle));
        let stamp = do_layer_ticket(
            worker,
            controller,
            token,
            &panel,
            take_contributed_action(contribution, unclip).activate().unwrap(),
        );
        assert_ne!(stamp, clipped_stamp);
        assert_eq!(layer_data(&view(controller).snapshot), locked);
        assert_eq!(layer_data(&current), clipped);
        let Event::Snapshot(after) = raw(worker, token, Command::Snapshot) else {
            panic!("missing actual clipping readback")
        };
        assert_eq!(after.stamp, stamp);
        assert_eq!(after.current_layer.unwrap().0, top.id);
        ClippingWitness { unlocked, locked, clipped, stamp }
    }

    #[test]
    fn actual_worker_clip_unclip_locked_paint_refuses_stale_owner_and_base_or_mask() {
        use crate::focus_accessibility::Role as FocusRole;
        let (_scratch, mut worker, token) = fixture();
        let mut controller = LayerController::new(token);
        controller.show(owner(76)).unwrap();
        let witness = clip_and_unclip_current(&mut worker, &mut controller, token);
        assert_eq!(view(&controller).stamp, witness.stamp);
        assert!(!witness.unlocked.first().unwrap().locked);
        assert!(witness.clipped.first().unwrap().clipped && witness.locked.first().unwrap().locked);
        let snapshot = view(&controller).snapshot.clone();
        let base = snapshot.rows().find(|row| !row.data.current).unwrap().key;
        let Mounted::Publish { mount: panel, contribution: Some(contribution) } =
            controller.mount(surface(), true).unwrap()
        else {
            panic!("missing current row/select bank")
        };
        let select = mounted_row_id(&panel, base, "select").unwrap();
        do_layer_ticket(
            &mut worker,
            &mut controller,
            token,
            &panel,
            take_contributed_action(contribution, select).activate().unwrap(),
        );
        let snapshot = view(&controller).snapshot.clone();
        let base = snapshot.current_visible_row().unwrap().0;
        assert!(!snapshot.current_visible_row().unwrap().1.can_clip);
        assert!(matches!(snapshot.row_request(base, flat::RowAction::ClippingMask), Err(flat::Disabled::WrongKind)));
        let Mounted::Publish { mount: panel, contribution: Some(contribution) } =
            controller.mount(surface(), true).unwrap()
        else {
            panic!("missing real base paint bank")
        };
        let clip = mounted_row_id(&panel, base, "clipping-mask").unwrap();
        assert!(contribution.controls().any(|c| c.id == clip && !c.enabled && c.role == FocusRole::Toggle));

        // An attached mask has a different native owner: the real Add Mask
        // route selects its own mask row. It never becomes the clip switch.
        let mask = mounted_row_id(&panel, base, "mask").unwrap();
        assert!(contribution.controls().any(|c| c.id == mask && c.enabled));
        do_layer_ticket(
            &mut worker,
            &mut controller,
            token,
            &panel,
            take_contributed_action(contribution, mask).activate().unwrap(),
        );
        let snapshot = view(&controller).snapshot.clone();
        let current = snapshot.rows().find(|row| row.data.current).unwrap();
        assert_eq!(current.data.kind, flat::Kind::Mask);
        assert_eq!(current.data.parent, Some(base.layer()));
        assert!(matches!(
            snapshot.row_request(current.key, flat::RowAction::ClippingMask),
            Err(flat::Disabled::WrongKind)
        ));
        let panel = mount(&mut controller);
        assert!(snapshot.rows().all(|row| mounted_row_id(&panel, row.key, "clipping-mask").is_none()));
        assert!(snapshot.rows().all(|row| !row.data.clipped));
        let Event::Snapshot(state) = raw(&mut worker, token, Command::Snapshot) else { panic!("no core readback") };
        assert!(!state.canvas_made);
        controller.retire();
        close(&mut worker, token);
    }

    #[cfg(feature = "native-viewport")]
    #[test]
    #[ignore = "requires an editable GPU and the serial native qualification slot"]
    fn actual_native_worker_clip_and_unclip_each_own_one_history_step() {
        use crate::document_session::History;
        let mut fixture = native_fixture();
        let worker = &mut fixture.worker;
        let token = fixture.token;
        let mut controller = LayerController::new(token);
        controller.show(owner(78)).unwrap();
        let ClippingWitness { unlocked, locked, clipped, mut stamp } =
            clip_and_unclip_current(worker, &mut controller, token);
        let Event::Snapshot(state) = raw(worker, token, Command::Snapshot) else {
            panic!("no editable clipping state")
        };
        assert_eq!(state.stamp, stamp);
        assert!(state.canvas_made && state.can_undo && !state.can_redo);

        // Actual Unclip undo -> Clip, actual Clip undo -> original locked
        // paint. Redo both. Then unwind to the earlier unlocked paint,
        // proving each Clip/Unclip has one history entry and no stale
        // request or rejected owner generated a hidden step.
        for (direction, expected, redo) in [
            (History::Undo, &clipped, true),
            (History::Undo, &locked, true),
            (History::Redo, &clipped, true),
            (History::Redo, &locked, false),
            (History::Undo, &clipped, true),
            (History::Undo, &locked, true),
            (History::Undo, &unlocked, true),
        ] {
            controller.invalidate();
            let Event::History(history) = raw(worker, token, Command::History(stamp, direction)) else {
                panic!("missing actual clip history receipt")
            };
            assert_eq!(history.before, stamp);
            assert_eq!(history.action, direction);
            assert_ne!(history.after, stamp);
            stamp = history.after;
            refresh(worker, &mut controller);
            assert_eq!(view(&controller).stamp, stamp);
            assert_eq!(&layer_data(&view(&controller).snapshot), expected);
            let Event::Snapshot(state) = raw(worker, token, Command::Snapshot) else { panic!("no history readback") };
            assert_eq!(state.stamp, stamp);
            assert_eq!(state.current_layer.unwrap().0, expected.first().unwrap().id);
            assert!(state.can_undo);
            assert_eq!(state.can_redo, redo);
        }
        controller.retire();
        fixture.viewport.attach(None).unwrap();
        close(worker, token);
    }

    fn assert_visibility_readback(snap: &flat::Snapshot, layer: u64, own_on: bool, group_hidden: bool) {
        let row = snap.rows().find(|row| row.data.id == layer).unwrap();
        // The core's checkbox represents own visibility, except solo;
        // group-hidden presentation is a separate truthful annotation.
        assert_eq!(row.data.visible, own_on);
        assert!(!row.data.soloed_out);
        assert_eq!(row.checked, own_on);
        let plan = crate::layer_inspector_view::artwork_view(surface().namespace, surface().geometry, snap);
        let id = format!("{}-artwork-layer-inspector-{}", surface().namespace, row.key.element_id());
        let block = plan.blocks.first().unwrap().children.iter().find(|b| b.id == id).unwrap();
        assert_eq!(block.badges.contains(&"Visibility on"), own_on);
        assert_eq!(block.badges.contains(&"Visibility off"), !own_on);
        assert_eq!(block.badges.contains(&"Hidden by group"), group_hidden);
        let spoken = if own_on { "visibility set on" } else { "visibility set off" };
        assert!(block.accessible.contains(spoken));
        assert_eq!(block.accessible.contains("hidden by group"), group_hidden);
        let toggle = block.controls.iter().find(|c| c.id == format!("{id}-visibility")).unwrap();
        assert_eq!(toggle.toggled, Some(own_on));
        assert!(toggle.accessible.contains(spoken));
        assert_eq!(toggle.accessible.contains("hidden by group"), group_hidden);
        assert!(toggle.disabled.is_none());
    }

    struct VisibilityWitness {
        original: Vec<flat::LayerRow>,
        group_hidden: Vec<flat::LayerRow>,
        both_hidden: Vec<flat::LayerRow>,
        group_restored: Vec<flat::LayerRow>,
        child: u64,
        stamp: Stamp,
    }

    fn group_and_child_visibility<J: Send + 'static, D: Send + 'static>(
        worker: &mut DocumentWorker<J, D>,
        controller: &mut LayerController,
        token: SessionToken,
    ) -> VisibilityWitness {
        use crate::focus_accessibility::Role as FocusRole;
        refresh(worker, controller);
        // Existing genuine layer commands create an expanded group, not
        // a fabricated hierarchy or renderer-only fixture.
        for action in [flat::PanelAction::AddPaint, flat::PanelAction::PickAll, flat::PanelAction::GroupPicked] {
            let snapshot = view(controller).snapshot.clone();
            let panel = mount(controller);
            let request = Ticket::Artwork(snapshot.panel_request(action).unwrap());
            do_layer_ticket(worker, controller, token, &panel, request);
        }
        let snap = view(controller).snapshot.clone();
        let original = layer_data(&snap);
        let group = snap.rows().find(|row| row.data.kind == flat::Kind::Group).unwrap().key;
        let child = snap.rows().find(|row| row.data.current).unwrap().key;
        let other =
            snap.rows().find(|row| row.data.kind == flat::Kind::Paint && !row.data.current).unwrap().key.layer();
        assert_eq!(original.len(), 3);
        assert!(original.iter().all(|row| row.visible && !row.soloed_out));
        assert!(
            original.iter().filter(|row| row.kind == flat::Kind::Paint).all(|row| row.parent == Some(group.layer()))
        );
        assert_visibility_readback(&snap, child.layer(), true, false);
        assert_visibility_readback(&snap, other, true, false);
        let initial_stamp = view(controller).stamp;
        let Mounted::Publish { mount: old, contribution: Some(c) } = controller.mount(surface(), true).unwrap() else {
            panic!("missing expanded group contribution")
        };
        let group_eye = mounted_row_id(&old, group, "visibility").unwrap();
        let child_eye = mounted_row_id(&old, child, "visibility").unwrap();
        for id in [group_eye, child_eye] {
            assert!(
                c.controls().any(|control| control.id == id && control.enabled && control.role == FocusRole::Toggle)
            );
        }
        let (hide_group, delayed_child) = take_pair(c, group_eye, child_eye);
        let stale_ui = Ticket::Artwork(snap.row_request(child, flat::RowAction::TapVisibility).unwrap());
        let stale_worker = snap.row_request(child, flat::RowAction::TapVisibility).unwrap();

        // The genuine parent Toggle changes the raw parent flag only.
        // The old child action belongs to the old visibility context.
        let hidden_stamp = do_layer_ticket(worker, controller, token, &old, hide_group.activate().unwrap());
        assert_ne!(hidden_stamp, initial_stamp);
        assert!(!old.publication_live());
        assert!(matches!(delayed_child.activate(), Err(focus::Error::Stale)));
        let hidden = view(controller).snapshot.clone();
        let group_hidden = layer_data(&hidden);
        let mut expected = original.clone();
        expected.iter_mut().find(|row| row.id == group.layer()).unwrap().visible = false;
        assert_eq!(group_hidden, expected);
        assert_eq!(layer_data(&snap), original);
        assert_visibility_readback(&hidden, child.layer(), true, true);
        assert_visibility_readback(&hidden, other, true, true);

        // A current hidden-group read is not permission to spend an old
        // panel. Change the owner at the same document Stamp, and also
        // test the worker's independent sealed-Inspector validation.
        let new_owner = OwnerEpoch(NonZeroU64::new(old.stamp().owner.0.get() + 1).unwrap());
        controller.show(new_owner).unwrap();
        assert!(matches!(controller.show(old.stamp().owner), Err(Block::Stale)));
        refresh(worker, controller);
        assert_eq!(view(controller).stamp, hidden_stamp);
        assert_eq!(layer_data(&view(controller).snapshot), group_hidden);
        let Mounted::Publish { mount: current, contribution: Some(_) } = controller.mount(surface(), true).unwrap()
        else {
            panic!("missing group-hidden fresh owner")
        };
        assert_eq!(current.stamp().owner, new_owner);
        assert!(matches!(controller.edit(old.stamp(), stale_ui, flat::Context::Ready), Err(Block::Stale)));
        assert!(controller.has_view());
        // Even rewrapping the old unhidden child request in the fresh
        // group-hidden document Stamp must refuse, not hide that child.
        let Event::LayerAction { stamp, outcome } =
            raw(worker, token, Command::LayerAction(hidden_stamp, stale_worker, flat::Context::Ready))
        else {
            panic!("missing stale visibility owner refusal")
        };
        assert_eq!(stamp, hidden_stamp);
        assert_eq!(outcome, flat::Outcome::Refused(flat::Disabled::Stale));
        controller.invalidate();
        refresh(worker, controller);
        assert_eq!(view(controller).stamp, hidden_stamp);
        assert_eq!(layer_data(&view(controller).snapshot), group_hidden);

        // Only a new worker snapshot on the current owner can supply the
        // child Toggle in the truthful group-hidden context.
        let current = view(controller).snapshot.clone();
        let child_key = current.rows().find(|row| row.data.id == child.layer()).unwrap().key;
        let Mounted::Publish { mount: panel, contribution: Some(c) } = controller.mount(surface(), true).unwrap()
        else {
            panic!("missing current group-hidden child contribution")
        };
        let child_toggle = mounted_row_id(&panel, child_key, "visibility").unwrap();
        assert_ne!(child_toggle, child_eye);
        assert!(c.controls().any(|control| control.id == child_toggle
            && control.enabled
            && control.role == FocusRole::Toggle
            && control.label.contains("visibility set on")
            && control.label.contains("hidden by group")));
        let child_stamp = do_layer_ticket(
            worker,
            controller,
            token,
            &panel,
            take_contributed_action(c, child_toggle).activate().unwrap(),
        );
        assert_ne!(child_stamp, hidden_stamp);
        let both = view(controller).snapshot.clone();
        let both_hidden = layer_data(&both);
        let mut expected = group_hidden.clone();
        expected.iter_mut().find(|row| row.id == child.layer()).unwrap().visible = false;
        assert_eq!(both_hidden, expected);
        assert_eq!(layer_data(&current), group_hidden);
        assert_visibility_readback(&both, child.layer(), false, true);
        assert_visibility_readback(&both, other, true, true);

        // Fresh actual group Toggle restores the parent's visibility,
        // without implicitly turning the deliberately hidden child on.
        let group_key = both.rows().find(|row| row.data.id == group.layer()).unwrap().key;
        let Mounted::Publish { mount: panel, contribution: Some(c) } = controller.mount(surface(), true).unwrap()
        else {
            panic!("missing current parent Show contribution")
        };
        let group_toggle = mounted_row_id(&panel, group_key, "visibility").unwrap();
        assert!(c.controls().any(|control| control.id == group_toggle
            && control.enabled
            && control.role == FocusRole::Toggle
            && control.label.contains("visibility set off")));
        let stamp = do_layer_ticket(
            worker,
            controller,
            token,
            &panel,
            take_contributed_action(c, group_toggle).activate().unwrap(),
        );
        assert_ne!(stamp, child_stamp);
        let restored = view(controller).snapshot.clone();
        let group_restored = layer_data(&restored);
        let mut expected = both_hidden.clone();
        expected.iter_mut().find(|row| row.id == group.layer()).unwrap().visible = true;
        assert_eq!(group_restored, expected);
        assert_eq!(layer_data(&both), both_hidden);
        assert_visibility_readback(&restored, child.layer(), false, false);
        assert_visibility_readback(&restored, other, true, false);
        let Event::Snapshot(after) = raw(worker, token, Command::Snapshot) else { panic!("no visibility receipt") };
        assert_eq!(after.stamp, stamp);
        assert_eq!(after.current_layer.unwrap().0, child.layer());
        VisibilityWitness { original, group_hidden, both_hidden, group_restored, child: child.layer(), stamp }
    }

    #[test]
    fn actual_worker_group_hidden_child_toggle_preserves_own_visibility_and_exact_owner() {
        let (_scratch, mut worker, token) = fixture();
        let mut controller = LayerController::new(token);
        controller.show(owner(80)).unwrap();
        let witness = group_and_child_visibility(&mut worker, &mut controller, token);
        assert_eq!(view(&controller).stamp, witness.stamp);
        assert_eq!(witness.original.len(), 3);
        assert!(witness.group_hidden.iter().find(|row| row.id == witness.child).unwrap().visible);
        assert!(!witness.both_hidden.iter().find(|row| row.id == witness.child).unwrap().visible);
        assert!(!witness.group_restored.iter().find(|row| row.id == witness.child).unwrap().visible);
        let Event::Snapshot(state) = raw(&mut worker, token, Command::Snapshot) else {
            panic!("no core visibility readback")
        };
        assert!(!state.canvas_made);
        controller.retire();
        close(&mut worker, token);
    }

    #[cfg(feature = "native-viewport")]
    #[test]
    #[ignore = "requires an editable GPU and the serial native qualification slot"]
    fn actual_native_worker_group_visibility_changes_each_own_one_history_step() {
        use crate::document_session::History;
        let mut fixture = native_fixture();
        let worker = &mut fixture.worker;
        let token = fixture.token;
        let mut controller = LayerController::new(token);
        controller.show(owner(82)).unwrap();
        let VisibilityWitness { original, group_hidden, both_hidden, group_restored, child, mut stamp } =
            group_and_child_visibility(worker, &mut controller, token);
        let Event::Snapshot(state) = raw(worker, token, Command::Snapshot) else {
            panic!("no editable visibility state")
        };
        assert_eq!(state.stamp, stamp);
        assert!(state.canvas_made && state.can_undo && !state.can_redo);

        // Exactly three actual visibility operations. Undo and Redo must
        // visit every previously received document state in order; the
        // child hidden by its parent must not become a second hidden step.
        for (direction, expected, redo) in [
            (History::Undo, &both_hidden, true),
            (History::Undo, &group_hidden, true),
            (History::Undo, &original, true),
            (History::Redo, &group_hidden, true),
            (History::Redo, &both_hidden, true),
            (History::Redo, &group_restored, false),
        ] {
            controller.invalidate();
            let Event::History(history) = raw(worker, token, Command::History(stamp, direction)) else {
                panic!("missing genuine visibility history receipt")
            };
            assert_eq!(history.before, stamp);
            assert_eq!(history.action, direction);
            assert_ne!(history.after, stamp);
            stamp = history.after;
            refresh(worker, &mut controller);
            let snapshot = &view(&controller).snapshot;
            assert_eq!(view(&controller).stamp, stamp);
            assert_eq!(&layer_data(snapshot), expected);
            let row = expected.iter().find(|row| row.id == child).unwrap();
            let group = expected.iter().find(|candidate| Some(candidate.id) == row.parent).unwrap();
            assert_visibility_readback(snapshot, child, row.visible, !group.visible);
            let Event::Snapshot(state) = raw(worker, token, Command::Snapshot) else {
                panic!("no actual history readback")
            };
            assert_eq!(state.stamp, stamp);
            assert_eq!(state.current_layer.unwrap().0, child);
            assert!(state.can_undo);
            assert_eq!(state.can_redo, redo);
        }
        controller.retire();
        fixture.viewport.attach(None).unwrap();
        close(worker, token);
    }

    struct MaskWitness {
        initial: Vec<flat::LayerRow>,
        added: Vec<flat::LayerRow>,
        paint_selected: Vec<flat::LayerRow>,
        stamp: Stamp,
    }

    fn add_mask_and_select_paint<J: Send + 'static, D: Send + 'static>(
        worker: &mut DocumentWorker<J, D>,
        controller: &mut LayerController,
        token: SessionToken,
    ) -> MaskWitness {
        use crate::focus_accessibility::Role as FocusRole;
        refresh(worker, controller);
        let initial_stamp = view(controller).stamp;
        let initial_snap = view(controller).snapshot.clone();
        let initial = layer_data(&initial_snap);
        let [paint] = initial.as_slice() else { panic!("expected the sole real paint owner") };
        assert!(paint.current && paint.kind == flat::Kind::Paint && !paint.picked && paint.parent.is_none());
        let key = initial_snap.current_visible_row().unwrap().0;
        let Mounted::Publish { mount: old, contribution: Some(contribution) } =
            controller.mount(surface(), true).unwrap()
        else {
            panic!("missing initial mask owner bank")
        };
        let id = mounted_row_id(&old, key, "mask").unwrap();
        assert!(contribution.controls().any(|c| c.id == id && c.enabled && c.role == FocusRole::Button));
        let delayed = take_contributed_action(contribution, id);
        let stale_ui = Ticket::Artwork(initial_snap.row_request(key, flat::RowAction::AddMask).unwrap());
        let stale_worker = initial_snap.row_request(key, flat::RowAction::AddMask).unwrap();

        let successor = OwnerEpoch(NonZeroU64::new(old.stamp().owner.0.get() + 1).unwrap());
        controller.show(successor).unwrap();
        assert!(!old.publication_live());
        refresh(worker, controller);
        assert_eq!(view(controller).stamp, initial_stamp);
        assert_eq!(layer_data(&view(controller).snapshot), initial);
        assert!(matches!(delayed.activate(), Err(focus::Error::Stale)));
        assert!(matches!(controller.edit(old.stamp(), stale_ui, flat::Context::Ready), Err(Block::Stale)));
        assert!(controller.has_view() && !controller.pending());

        let key = view(controller).snapshot.current_visible_row().unwrap().0;
        assert_eq!(key.layer(), paint.id);
        let Mounted::Publish { mount: panel, contribution: Some(contribution) } =
            controller.mount(surface(), true).unwrap()
        else {
            panic!("missing fresh Add Mask bank")
        };
        let fresh = mounted_row_id(&panel, key, "mask").unwrap();
        assert_ne!(fresh, id);
        let added_stamp = do_layer_ticket(
            worker,
            controller,
            token,
            &panel,
            take_contributed_action(contribution, fresh).activate().unwrap(),
        );
        let added_snap = view(controller).snapshot.clone();
        let added = layer_data(&added_snap);
        let [mask, actual_paint] = added.as_slice() else { panic!("expected one attached mask above original paint") };
        assert_ne!(mask.id, paint.id);
        assert!(mask.kind == flat::Kind::Mask && mask.current && mask.visible && !mask.picked);
        assert_eq!(mask.parent, Some(paint.id));
        assert_eq!(mask.depth, paint.depth);
        let mut expected_paint = paint.clone();
        expected_paint.current = false;
        assert_eq!(actual_paint, &expected_paint);
        let owner_row = added_snap.rows().find(|r| r.data.id == paint.id).unwrap();
        let mask_row = added_snap.rows().find(|r| r.data.id == mask.id).unwrap();
        assert_eq!(mask_row.parent, flat::Parent::MaskOwner(owner_row.key));
        assert_eq!(added_snap.current_visible_row().unwrap().0, mask_row.key);
        assert!(matches!(
            added_snap.row_request(mask_row.key, flat::RowAction::AddMask),
            Err(flat::Disabled::WrongKind)
        ));
        assert!(matches!(
            added_snap.row_request(owner_row.key, flat::RowAction::AddMask),
            Err(flat::Disabled::MaskExists)
        ));
        let Event::Snapshot(state) = raw(worker, token, Command::Snapshot) else { panic!("no actual mask readback") };
        assert_eq!(state.stamp, added_stamp);
        assert_eq!(state.current_layer.unwrap().0, mask.id);

        // The old sealed paint request remains stale even when wrapped in
        // the current actual document Stamp; it cannot add another mask.
        let Event::LayerAction { stamp, outcome } =
            raw(worker, token, Command::LayerAction(added_stamp, stale_worker, flat::Context::Ready))
        else {
            panic!("missing actual stale-mask refusal")
        };
        assert_eq!(stamp, added_stamp);
        assert_eq!(outcome, flat::Outcome::Refused(flat::Disabled::Stale));
        controller.invalidate();
        refresh(worker, controller);
        assert_eq!(view(controller).stamp, added_stamp);
        assert_eq!(layer_data(&view(controller).snapshot), added);

        let snapshot = view(controller).snapshot.clone();
        let owner = snapshot.rows().find(|r| r.data.id == paint.id).unwrap().key;
        let current = snapshot.current_visible_row().unwrap().0;
        let Mounted::Publish { mount: panel, contribution: Some(contribution) } =
            controller.mount(surface(), true).unwrap()
        else {
            panic!("missing actual mask-selected bank")
        };
        assert_eq!(current.layer(), mask.id);
        assert!(mounted_row_id(&panel, current, "mask").is_none());
        assert!(mounted_row_id(&panel, owner, "mask").is_none());
        let select = mounted_row_id(&panel, owner, "select").unwrap();
        let stamp = do_layer_ticket(
            worker,
            controller,
            token,
            &panel,
            take_contributed_action(contribution, select).activate().unwrap(),
        );
        let paint_snap = view(controller).snapshot.clone();
        let paint_selected = layer_data(&paint_snap);
        let mut expected = added.clone();
        expected[0].current = false;
        expected[1].current = true;
        assert_eq!(paint_selected, expected);
        assert_eq!(layer_data(&added_snap), added);
        assert_eq!(layer_data(&initial_snap), initial);
        let owner = paint_snap.current_visible_row().unwrap().0;
        assert_eq!(owner.layer(), paint.id);
        assert!(matches!(paint_snap.row_request(owner, flat::RowAction::AddMask), Err(flat::Disabled::MaskExists)));
        let Mounted::Publish { mount: panel, contribution: Some(contribution) } =
            controller.mount(surface(), true).unwrap()
        else {
            panic!("missing original paint bank with attached mask")
        };
        let disabled = mounted_row_id(&panel, owner, "mask").unwrap();
        assert!(contribution.controls().any(|c| c.id == disabled && !c.enabled && c.role == FocusRole::Button));
        let Event::Snapshot(state) = raw(worker, token, Command::Snapshot) else { panic!("no actual paint selection") };
        assert_eq!(state.stamp, stamp);
        assert_eq!(state.current_layer.unwrap().0, paint.id);
        MaskWitness { initial, added, paint_selected, stamp }
    }

    #[test]
    fn actual_worker_add_mask_preserves_original_paint_and_refuses_duplicate_or_stale_owner() {
        let (_scratch, mut worker, token) = fixture();
        let mut controller = LayerController::new(token);
        controller.show(owner(94)).unwrap();
        let MaskWitness { initial, added, paint_selected, stamp } =
            add_mask_and_select_paint(&mut worker, &mut controller, token);
        assert_eq!(view(&controller).stamp, stamp);
        assert_eq!(initial.len(), 1);
        assert_eq!(added.len(), 2);
        assert_eq!(layer_data(&view(&controller).snapshot), paint_selected);
        let Event::Snapshot(state) = raw(&mut worker, token, Command::Snapshot) else { panic!("no core mask state") };
        assert!(!state.canvas_made);
        controller.retire();
        close(&mut worker, token);
    }

    #[cfg(feature = "native-viewport")]
    #[test]
    #[ignore = "requires an editable GPU and the serial native qualification slot"]
    fn actual_native_worker_add_mask_and_reselect_paint_own_two_exact_history_steps() {
        use crate::document_session::History;
        let mut fixture = native_fixture();
        let worker = &mut fixture.worker;
        let token = fixture.token;
        let mut controller = LayerController::new(token);
        controller.show(owner(96)).unwrap();
        let MaskWitness { initial, added, paint_selected, mut stamp } =
            add_mask_and_select_paint(worker, &mut controller, token);
        let Event::Snapshot(state) = raw(worker, token, Command::Snapshot) else { panic!("no editable mask state") };
        assert_eq!(state.stamp, stamp);
        assert!(state.canvas_made && state.can_undo && !state.can_redo);
        // The first Undo restores the same actual mask selection. The second
        // removes it by the existing history route (not a new Delete control).
        // Redo restores the exact mask ID, parent and original paint metadata.
        for (direction, expected, can_undo, can_redo) in [
            (History::Undo, &added, true, true),
            (History::Undo, &initial, false, true),
            (History::Redo, &added, true, true),
            (History::Redo, &paint_selected, true, false),
        ] {
            controller.invalidate();
            let Event::History(history) = raw(worker, token, Command::History(stamp, direction)) else {
                panic!("missing actual mask history receipt")
            };
            assert_eq!(history.before, stamp);
            assert_eq!(history.action, direction);
            assert_ne!(history.after, stamp);
            stamp = history.after;
            refresh(worker, &mut controller);
            assert_eq!(view(&controller).stamp, stamp);
            assert_eq!(&layer_data(&view(&controller).snapshot), expected);
            let Event::Snapshot(state) = raw(worker, token, Command::Snapshot) else {
                panic!("no mask history readback")
            };
            assert_eq!(state.stamp, stamp);
            assert_eq!(state.current_layer.unwrap().0, expected.iter().find(|r| r.current).unwrap().id);
            assert_eq!(state.can_undo, can_undo);
            assert_eq!(state.can_redo, can_redo);
        }
        controller.retire();
        fixture.viewport.attach(None).unwrap();
        close(worker, token);
    }

    #[test]
    fn actual_typed_rename_launcher_and_corrected_commit_use_same_permit_only_one_worker_action() {
        use crate::{layer_focus_bridge::LayerIntent, layout::Panel, panel_focus_contribution::Activated};
        let (_scratch, mut worker, token) = fixture();
        let mut controller = LayerController::new(token);
        controller.show(owner(60)).unwrap();
        refresh(&mut worker, &mut controller);
        let original = view(&controller).stamp;
        let Mounted::Publish { mount, contribution: Some(contribution) } =
            controller.mount_with_rename(surface(), true).unwrap()
        else {
            panic!("expected qualified launcher")
        };
        let id = mount.rename_id().unwrap();
        let LayerIntent::BeginRename(open) = take_contributed_action(contribution, id).intent().unwrap() else {
            panic!("not local launcher")
        };
        let lease = controller.begin_rename_from(open, rename_editor(61), flat::Context::Ready).unwrap();
        assert!(!mount.publication_live());
        let RenameMounted::Publish { mount: old, contribution } = controller.mount_rename(&lease, 200).unwrap() else {
            panic!("expected editor-only bank")
        };
        let action = take_contributed_action(contribution, old.commit_id());
        let delayed = old
            .intent(Activated { panel: Panel::Layers, stamp: old.stamp(), control: old.commit_id(), action })
            .unwrap();
        // Root may refuse a readback (e.g. IME composition) without making
        // a controller call. A new display bank preserves the editor.
        let RenameMounted::Publish { mount: retry, contribution } = controller.mount_rename(&lease, 200).unwrap()
        else {
            panic!("expected fresh retry")
        };
        assert!(
            old.same_editor(&retry) && retry.permit().is_live() && retry.stamp().publication > old.stamp().publication
        );
        assert!(!old.publication_live());
        assert!(matches!(
            controller.commit_rename_from(&lease, delayed, "Late", flat::Context::Ready),
            Err(Block::Stale)
        ));
        let action = take_contributed_action(contribution, retry.commit_id());
        let commit = retry
            .intent(Activated { panel: Panel::Layers, stamp: retry.stamp(), control: retry.commit_id(), action })
            .unwrap();
        assert!(matches!(
            controller.commit_rename_from(&lease, commit, "", flat::Context::Ready),
            Err(Block::Property(property::Refusal::EmptyName))
        ));
        let RenameMounted::Publish { mount: corrected, contribution } = controller.mount_rename(&lease, 200).unwrap()
        else {
            panic!("expected corrected bank")
        };
        assert!(corrected.same_editor(&retry) && corrected.stamp().publication > retry.stamp().publication);
        let action = take_contributed_action(contribution, corrected.commit_id());
        let receipt = corrected
            .intent(Activated {
                panel: Panel::Layers,
                stamp: corrected.stamp(),
                control: corrected.commit_id(),
                action,
            })
            .unwrap();
        let job = controller.commit_rename_from(&lease, receipt, "Corrected", flat::Context::Ready).unwrap();
        assert!(!lease.permit().is_live() && !corrected.publication_live() && job.is_rename());
        let (flight, command) = job.into_worker::<Infallible>();
        assert!(matches!(&command, Command::LayerAction(stamp,_,flat::Context::Ready) if *stamp==original));
        assert!(matches!(
            controller.complete(flight, issue(&mut worker, Some(token), command)),
            Receipt::Action { outcome: flat::Outcome::Applied, current_mount: false, .. }
        ));
        controller.show(owner(62)).unwrap();
        refresh(&mut worker, &mut controller);
        assert_eq!(view(&controller).snapshot.rows().find(|r| r.data.current).unwrap().data.name, "Corrected");
        controller.retire();
        close(&mut worker, token);
    }

    #[test]
    fn actual_worker_rename_uses_original_stamp_and_retires_editor_owner() {
        let (_scratch, mut worker, token) = fixture();
        let mut controller = LayerController::new(token);
        controller.show(owner(30)).unwrap();
        refresh(&mut worker, &mut controller);
        let initial = view(&controller).snapshot.clone();
        let current = initial.rows().find(|row| row.data.current).unwrap();
        let initial_name = current.data.name.clone();
        let layer = current.key.layer();
        let original = view(&controller).stamp;
        let panel = mount(&mut controller);
        let stale = Ticket::Artwork(initial.panel_request(flat::PanelAction::AddPaint).unwrap());
        let lease = controller.begin_rename(panel.stamp(), rename_editor(31), flat::Context::Ready).unwrap();
        assert_eq!(lease.initial(), initial_name);
        assert_eq!(lease.token(), token);
        assert_eq!(lease.original_panel(), panel.stamp());
        assert_eq!(lease.editor_id(), rename_editor(31));
        assert!(controller.rename_active() && lease.permit().is_live());
        assert!(!panel.publication_live());
        assert!(!controller.has_view());
        assert!(controller.next(flat::Context::Ready).unwrap().is_none());
        assert!(matches!(controller.mount(surface(), true), Err(Block::NotReady)));
        assert!(matches!(controller.show(owner(31)), Err(Block::Busy)));
        assert!(matches!(controller.edit(panel.stamp(), stale, flat::Context::Ready), Err(Block::Stale)));
        for (name, reason) in [
            ("", property::Refusal::EmptyName),
            ("bad\u{0}name", property::Refusal::ControlCharacter),
            (initial_name.as_str(), property::Refusal::NoChange),
        ] {
            assert!(matches!(controller.commit_rename(&lease, name, flat::Context::Ready),
                Err(Block::Property(actual)) if actual == reason));
            assert!(controller.rename_active() && !controller.pending());
        }
        let too_long = "x".repeat(257);
        assert!(matches!(
            controller.commit_rename(&lease, &too_long, flat::Context::Ready),
            Err(Block::Property(property::Refusal::NameTooLong))
        ));
        // A legal layer name longer than the old 100-character palette cap
        // is carried byte-for-byte to the actual worker, not truncated.
        let accepted = "Layer α".repeat(21);
        let job = controller.commit_rename(&lease, &accepted, flat::Context::Ready).unwrap();
        assert!(job.is_rename());
        assert!(controller.pending() && !controller.rename_active());
        assert!(!lease.permit().is_live());
        assert!(controller.dispatch_ready(&job, flat::Context::Ready).is_ok());
        let (flight, command) = job.into_worker::<Infallible>();
        assert!(matches!(&command, Command::LayerAction(stamp, _, flat::Context::Ready) if *stamp == original));
        assert!(matches!(
            controller.complete(flight, issue(&mut worker, Some(token), command)),
            Receipt::Action { outcome: flat::Outcome::Applied, current_mount: false, .. }
        ));
        assert!(matches!(controller.show(owner(31)), Err(Block::Stale)));
        assert!(controller.next(flat::Context::Ready).unwrap().is_none());
        controller.show(owner(32)).unwrap();
        refresh(&mut worker, &mut controller);
        let renamed = view(&controller).snapshot.rows().find(|row| row.data.current).unwrap();
        assert_eq!(renamed.key.layer(), layer);
        assert_eq!(renamed.data.name, accepted);
        assert_eq!(view(&controller).snapshot.rows().count(), initial.rows().count());
        mount(&mut controller);
        controller.retire();
        close(&mut worker, token);
    }

    #[test]
    fn cancelled_or_external_editor_lease_cannot_disrupt_a_newer_editor_or_start_old_rename() {
        let (_scratch, mut worker, token) = fixture();
        let mut controller = LayerController::new(token);
        controller.show(owner(40)).unwrap();
        refresh(&mut worker, &mut controller);
        let original_name = view(&controller).snapshot.rows().find(|row| row.data.current).unwrap().data.name.clone();
        let panel = mount(&mut controller);
        let old = controller.begin_rename(panel.stamp(), rename_editor(41), flat::Context::Ready).unwrap();
        controller.cancel_rename(&old).unwrap();
        assert!(!old.permit().is_live());
        assert!(matches!(controller.show(owner(41)), Err(Block::Stale)));

        controller.show(owner(42)).unwrap();
        refresh(&mut worker, &mut controller);
        let panel = mount(&mut controller);
        let active = controller.begin_rename(panel.stamp(), rename_editor(43), flat::Context::Ready).unwrap();
        assert!(matches!(controller.commit_rename(&old, "Stale", flat::Context::Ready), Err(Block::Stale)));
        assert!(matches!(controller.cancel_rename(&old), Err(Block::Stale)));
        drop(old);
        assert!(controller.rename_active() && active.permit().is_live());
        let job = controller.commit_rename(&active, "Unstarted", flat::Context::Ready).unwrap();
        controller.invalidate();
        assert!(matches!(controller.dispatch_ready(&job, flat::Context::Ready), Err(Block::Stale)));
        let (flight, _) = job.into_worker::<Infallible>();
        assert!(matches!(
            controller.complete::<Infallible, Infallible>(flight, Terminal::Unstarted(QueueRefusal::Cancelled)),
            Receipt::Unstarted(QueueRefusal::Cancelled)
        ));
        controller.show(owner(44)).unwrap();
        refresh(&mut worker, &mut controller);
        assert_eq!(view(&controller).snapshot.rows().find(|r| r.data.current).unwrap().data.name, original_name);
        let panel = mount(&mut controller);
        let revoked = controller.begin_rename(panel.stamp(), rename_editor(45), flat::Context::Ready).unwrap();
        revoked.permit().revoke();
        assert!(!controller.rename_active());
        assert!(matches!(controller.commit_rename(&revoked, "Unreachable", flat::Context::Ready), Err(Block::Stale)));
        assert!(matches!(controller.show(owner(45)), Err(Block::Stale)));
        controller.show(owner(46)).unwrap();
        refresh(&mut worker, &mut controller);
        let panel = mount(&mut controller);
        let dropped = controller.begin_rename(panel.stamp(), rename_editor(47), flat::Context::Ready).unwrap();
        let permit = dropped.permit().clone();
        drop(dropped);
        assert!(!permit.is_live());
        assert!(matches!(controller.next(flat::Context::Ready), Err(Block::Stale)));
        controller.show(owner(48)).unwrap();
        refresh(&mut worker, &mut controller);
        let panel = mount(&mut controller);
        let final_editor = controller.begin_rename(panel.stamp(), rename_editor(49), flat::Context::Ready).unwrap();
        let permit = final_editor.permit().clone();
        drop(controller);
        assert!(!permit.is_live());
        close(&mut worker, token);
    }

    #[test]
    fn claimed_rename_terminal_does_not_retire_new_pane_or_lose_actual_effect() {
        let (_scratch, mut worker, token) = fixture();
        let mut controller = LayerController::new(token);
        controller.show(owner(50)).unwrap();
        refresh(&mut worker, &mut controller);
        let panel = mount(&mut controller);
        let lease = controller.begin_rename(panel.stamp(), rename_editor(51), flat::Context::Ready).unwrap();
        let job = controller.commit_rename(&lease, "Claimed rename", flat::Context::Ready).unwrap();
        assert!(controller.dispatch_ready(&job, flat::Context::Ready).is_ok());
        let (flight, command) = job.into_worker::<Infallible>();
        let ticket = worker.ticket();
        worker.submit(ticket, command).unwrap_or_else(|(e, _)| panic!("submission failed: {e:?}"));
        controller.hide();
        controller.show(owner(52)).unwrap();
        assert!(controller.pending());
        let end = Instant::now() + Duration::from_secs(15);
        let terminal = loop {
            if let Some(reply) = worker.poll().unwrap() {
                assert_eq!(reply.ticket, ticket);
                assert_eq!(reply.current, Some(token));
                break match reply.outcome {
                    Outcome::Ran(result) => Terminal::Matched(result),
                    Outcome::Returned(reason, _) => Terminal::Unstarted(reason),
                };
            }
            assert!(Instant::now() < end);
            thread::park_timeout(Duration::from_millis(1));
        };
        assert!(matches!(
            controller.complete(flight, terminal),
            Receipt::Action { outcome: flat::Outcome::Applied, current_mount: false, .. }
        ));
        // No show(old editor) or new hide is required: the newer requested
        // owner may read the actual post-rename state.
        refresh(&mut worker, &mut controller);
        assert_eq!(view(&controller).snapshot.rows().find(|r| r.data.current).unwrap().data.name, "Claimed rename");
        assert_eq!(mount(&mut controller).stamp().owner, owner(52));
        controller.retire();
        close(&mut worker, token);
    }

    #[test]
    fn actual_worker_edit_retires_mount_and_requires_fresh_real_snapshot() {
        let (_scratch, mut worker, token) = fixture();
        let mut controller = LayerController::new(token);
        controller.show(owner(5)).unwrap();
        refresh(&mut worker, &mut controller);
        let initial = view(&controller).snapshot.clone();
        let start = initial.rows().count();
        let first = mount(&mut controller);
        assert!(matches!(controller.mount(surface(),true),Ok(Mounted::Retain(again)) if Rc::ptr_eq(&first,&again)));
        // Actual sealed worker-issued request; this unit test models the root
        // calling edit after its real focus redemption, not native pointer UI.
        let ticket = Ticket::Artwork(initial.panel_request(flat::PanelAction::AddPaint).unwrap());
        let delayed = Ticket::Artwork(initial.panel_request(flat::PanelAction::AddPaint).unwrap());
        let job = controller.edit(first.stamp(), ticket, flat::Context::Ready).unwrap();
        assert!(controller.pending());
        assert!(!controller.has_view());
        assert!(matches!(controller.mount(surface(), true), Err(Block::Pending)));
        assert!(matches!(controller.edit(first.stamp(), delayed, flat::Context::Ready), Err(Block::Pending)));
        assert_eq!(initial.rows().count(), start);
        assert!(matches!(
            drive(&mut worker, &mut controller, job),
            Receipt::Action { outcome: flat::Outcome::Applied, current_mount: true, .. }
        ));
        assert!(!controller.has_view());
        assert!(matches!(controller.mount(surface(), true), Err(Block::NotReady)));
        refresh(&mut worker, &mut controller);
        assert_eq!(view(&controller).snapshot.rows().count(), start + 1);
        let next = mount(&mut controller);
        assert_ne!(next.stamp(), first.stamp());
        let stale = Ticket::Artwork(initial.panel_request(flat::PanelAction::AddPaint).unwrap());
        assert!(matches!(controller.edit(first.stamp(), stale, flat::Context::Ready), Err(Block::Stale)));
        assert!(controller.has_view());
        // A no-pixel input also stops the original bank (even if stamp equal).
        controller.invalidate();
        assert!(matches!(raw(&mut worker, token, Command::Input(Request::Tick(1.0))), Event::Input(Ok(()))));
        assert!(matches!(raw(&mut worker, token, Command::Advance), Event::Progress(Progress::Executed)));
        refresh(&mut worker, &mut controller);
        assert_ne!(view(&controller).snapshot.key(), initial.key());
        controller.retire();
        close(&mut worker, token);
    }

    #[test]
    fn hidden_claimed_edit_keeps_real_terminal_result_but_never_remounts() {
        let (_scratch, mut worker, token) = fixture();
        let mut controller = LayerController::new(token);
        controller.show(owner(10)).unwrap();
        refresh(&mut worker, &mut controller);
        let initial = view(&controller).snapshot.clone();
        let first = mount(&mut controller);
        let request = Ticket::Artwork(initial.panel_request(flat::PanelAction::AddPaint).unwrap());
        let job = controller.edit(first.stamp(), request, flat::Context::Ready).unwrap();
        controller.dispatch_ready(&job, flat::Context::Ready).unwrap();
        let (flight, command) = job.into_worker::<Infallible>();
        let ticket = worker.ticket();
        worker.submit(ticket, command).unwrap_or_else(|(e, _)| panic!("submission failed: {e:?}"));
        controller.hide();
        assert!(controller.pending());
        // Poll the actual original receipt even after the drawer closes.
        let end = Instant::now() + Duration::from_secs(15);
        let terminal = loop {
            if let Some(reply) = worker.poll().unwrap() {
                assert_eq!(reply.ticket, ticket);
                assert_eq!(reply.current, Some(token));
                break match reply.outcome {
                    Outcome::Ran(result) => Terminal::Matched(result),
                    Outcome::Returned(reason, _) => Terminal::Unstarted(reason),
                };
            }
            assert!(Instant::now() < end);
            thread::park_timeout(Duration::from_millis(1));
        };
        assert!(matches!(
            controller.complete(flight, terminal),
            Receipt::Action { outcome: flat::Outcome::Applied, current_mount: false, .. }
        ));
        assert!(!controller.has_view());
        assert!(controller.next(flat::Context::Ready).unwrap().is_none());
        assert!(matches!(controller.show(owner(10)), Err(Block::Stale)));
        controller.show(owner(11)).unwrap();
        refresh(&mut worker, &mut controller);
        assert_eq!(view(&controller).snapshot.rows().count(), initial.rows().count() + 1);
        mount(&mut controller);
        controller.retire();
        close(&mut worker, token);
    }

    #[test]
    fn actual_worker_collapsed_current_keeps_group_controls_to_expand() {
        let (_scratch, mut worker, token) = fixture();
        let mut controller = LayerController::new(token);
        controller.show(owner(18)).unwrap();
        refresh(&mut worker, &mut controller);
        // Use only actual layer operations; keep the original selection as
        // a child of the group, just as the shipping document does.
        for action in [flat::PanelAction::AddPaint, flat::PanelAction::PickAll, flat::PanelAction::GroupPicked] {
            let panel = mount(&mut controller);
            let ticket = Ticket::Artwork(view(&controller).snapshot.panel_request(action).unwrap());
            let job = controller.edit(panel.stamp(), ticket, flat::Context::Ready).unwrap();
            assert!(matches!(
                drive(&mut worker, &mut controller, job),
                Receipt::Action { outcome: flat::Outcome::Applied, .. }
            ));
            refresh(&mut worker, &mut controller);
        }
        let snapshot = &view(&controller).snapshot;
        let child = snapshot.rows().find(|row| row.data.current).unwrap().key.layer();
        let group = snapshot.rows().find(|row| row.data.kind == flat::Kind::Group).unwrap().key;
        let fold = Ticket::Artwork(snapshot.row_request(group, flat::RowAction::Fold(true)).unwrap());
        let panel = mount(&mut controller);
        let job = controller.edit(panel.stamp(), fold, flat::Context::Ready).unwrap();
        assert!(matches!(
            drive(&mut worker, &mut controller, job),
            Receipt::Action { outcome: flat::Outcome::Applied, .. }
        ));
        refresh(&mut worker, &mut controller);
        assert!(!view(&controller).snapshot.rows().any(|row| row.data.current));
        let panel = mount(&mut controller);
        assert!(panel.opacity_id().is_none());
        let snapshot = &view(&controller).snapshot;
        let group = snapshot.rows().find(|row| row.data.kind == flat::Kind::Group).unwrap().key;
        let unfold = Ticket::Artwork(snapshot.row_request(group, flat::RowAction::Fold(false)).unwrap());
        let job = controller.edit(panel.stamp(), unfold, flat::Context::Ready).unwrap();
        assert!(matches!(
            drive(&mut worker, &mut controller, job),
            Receipt::Action { outcome: flat::Outcome::Applied, .. }
        ));
        refresh(&mut worker, &mut controller);
        assert_eq!(view(&controller).snapshot.rows().find(|row| row.data.current).unwrap().key.layer(), child);
        assert!(mount(&mut controller).opacity_id().is_some());
        controller.retire();
        close(&mut worker, token);
    }

    #[test]
    fn externally_retired_mount_cannot_retain_or_submit_delayed_ticket() {
        let (_scratch, mut worker, token) = fixture();
        let mut controller = LayerController::new(token);
        controller.show(owner(20)).unwrap();
        refresh(&mut worker, &mut controller);
        let original = mount(&mut controller);
        let count = view(&controller).snapshot.rows().count();
        // The composition's fail_closed/unmount retires the shared mount.
        original.retire();
        assert!(matches!(controller.mount(surface(), true), Err(Block::Stale)));
        assert!(!controller.has_view());
        assert!(matches!(controller.show(owner(20)), Err(Block::Stale)));

        controller.show(owner(21)).unwrap();
        refresh(&mut worker, &mut controller);
        let replacement = mount(&mut controller);
        let delayed = Ticket::Artwork(view(&controller).snapshot.panel_request(flat::PanelAction::AddPaint).unwrap());
        replacement.retire();
        assert!(matches!(controller.edit(replacement.stamp(), delayed, flat::Context::Ready), Err(Block::Stale)));
        assert!(!controller.pending());
        assert!(controller.next(flat::Context::Ready).unwrap().is_none());
        assert!(matches!(controller.show(owner(21)), Err(Block::Stale)));

        controller.show(owner(22)).unwrap();
        refresh(&mut worker, &mut controller);
        assert_eq!(view(&controller).snapshot.rows().count(), count);
        mount(&mut controller);
        controller.retire();
        close(&mut worker, token);
    }

    #[test]
    fn replaced_pane_cannot_own_the_cancelled_selection_or_delayed_read() {
        let (_scratch, mut worker, token) = fixture();
        let mut controller = LayerController::new(token);
        controller.show(owner(60)).unwrap();
        refresh(&mut worker, &mut controller);
        let initial = view(&controller).snapshot.clone();
        let old = mount(&mut controller);
        let row = initial.current_visible_row().unwrap().0;
        let select = Ticket::Artwork(initial.row_request(row, flat::RowAction::Select).unwrap());
        let job = controller.edit(old.stamp(), select, flat::Context::Ready).unwrap();
        let (flight, _unsent) = job.into_worker::<Infallible>();
        assert!(controller.flight_current(&flight));
        controller.show(owner(61)).unwrap();
        assert!(!controller.flight_current(&flight));
        assert!(matches!(
            controller.complete::<Infallible, Infallible>(flight, Terminal::Unstarted(QueueRefusal::Cancelled)),
            Receipt::Unstarted(QueueRefusal::Cancelled)
        ));
        let job = controller.next(flat::Context::Ready).unwrap().unwrap();
        assert!(matches!(drive(&mut worker, &mut controller, job), Receipt::NeedLayers));
        let read = controller.next(flat::Context::Ready).unwrap().unwrap();
        controller.dispatch_ready(&read, flat::Context::Ready).unwrap();
        let (flight, command) = read.into_worker::<Infallible>();
        let terminal = issue(&mut worker, Some(token), command);
        assert!(controller.flight_current(&flight));
        controller.show(owner(62)).unwrap();
        assert!(!controller.flight_current(&flight));
        assert!(matches!(controller.complete(flight, terminal), Receipt::Revoked));
        assert!(matches!(controller.mount(surface(), true), Err(Block::NotReady)));
        refresh(&mut worker, &mut controller);
        assert_eq!(mount(&mut controller).stamp().owner, owner(62));
        assert!(!old.publication_live());
        controller.retire();
        close(&mut worker, token);
    }

    #[test]
    fn unstarted_and_uncertain_never_replay_or_remint() {
        let (_scratch, mut worker, token) = fixture();
        let mut controller = LayerController::new(token);
        controller.show(owner(15)).unwrap();
        refresh(&mut worker, &mut controller);
        let initial = view(&controller).snapshot.clone();
        let first = mount(&mut controller);
        let ticket = Ticket::Artwork(initial.panel_request(flat::PanelAction::AddPaint).unwrap());
        let job = controller.edit(first.stamp(), ticket, flat::Context::Ready).unwrap();
        controller.hide();
        assert!(matches!(controller.dispatch_ready(&job, flat::Context::Ready), Err(Block::Stale)));
        let (flight, _command) = job.into_worker::<Infallible>();
        // The test driver explicitly didn't submit the revoked command; only that
        // known condition admits Unstarted. No automatic edit retry.
        assert!(matches!(
            controller.complete::<Infallible, Infallible>(flight, Terminal::Unstarted(QueueRefusal::Cancelled)),
            Receipt::Unstarted(QueueRefusal::Cancelled)
        ));
        controller.show(owner(16)).unwrap();
        refresh(&mut worker, &mut controller);
        assert_eq!(view(&controller).snapshot.rows().count(), initial.rows().count());
        let next = mount(&mut controller);
        let request = Ticket::Artwork(view(&controller).snapshot.panel_request(flat::PanelAction::AddPaint).unwrap());
        let job = controller.edit(next.stamp(), request, flat::Context::Ready).unwrap();
        let (flight, _command) = job.into_worker::<Infallible>();
        assert!(matches!(
            controller.complete::<Infallible, Infallible>(flight, Terminal::Uncertain),
            Receipt::Uncertain
        ));
        assert!(matches!(controller.next(flat::Context::Ready), Err(Block::Uncertain)));
        assert!(matches!(controller.show(owner(17)), Err(Block::Uncertain)));
        controller.retire();
        close(&mut worker, token);
    }
}
