//! One serialized owner for the GPUI experiment's active native Gallery artwork.
//! Keep this on the input worker. Even reads may wait for core history or storage.

use std::{
    fs::{File, TryLockError},
    path::{Path, PathBuf},
    sync::{Arc, Weak},
};

use menrva_core::{
    ArtworkStore, CanvasSession, GalleryCreationDestination, GalleryMobileOpen, MobileError, PackageTimeLapse,
    ToolKind, ViewStudy,
};

use crate::{
    app_actions::{AppActionHost, AppActionSink, Drain, drain_actions},
    canvas_adapter::CanvasInputOwner,
    dispatch::{AfterCancel, Progress, Refused, Reject, Request, SessionToken, Transition},
    document_worker::PaintPermit,
    layers_panel as flat, model_layers_panel as model, paint_study_worker as study,
    platform_services::{Error as ClipboardError, clipboard_worker as clipboard},
    selection_tool_focus::worker as wand,
    selection_tool_view as selection,
};

#[derive(Debug)]
pub enum Error {
    Dispatch(Reject),
    Layers(flat::Disabled),
    Model(model::Refusal),
    Wand(selection::Refusal),
    Core(MobileError),
    Lock(std::io::Error),
    InUse,
    Dimensions,
    DestinationRequired,
    PackageTarget,
    MaterialConfirmationRequired,
    CanvasNotReady,
    LocationChanged,
    StaleReview,
    Dirty,
    Busy,
    NoSelection,
    ViewStudyUnavailable,
    HistoryUnavailable,
    /// A write may already be durable. Inspect this member before retrying.
    Unconfirmed(String),
    RetainedReservation {
        directory: Option<String>,
        cause: Box<Error>,
    },
}

impl From<Reject> for Error {
    fn from(e: Reject) -> Self {
        Self::Dispatch(e)
    }
}

impl From<MobileError> for Error {
    fn from(e: MobileError) -> Self {
        Self::Core(e)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Active,
    Draining,
    Reviewing,
}

/// The dispatch token identifies the exact session. Even within the same
/// session a previous Save As or an editor history step invalidates a dialog.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    token: SessionToken,
    edits: u64,
    sequence: u64,
    recovery: u64,
    phase: Phase,
}

impl Stamp {
    pub fn token(self) -> SessionToken {
        self.token
    }

    pub fn edits(self) -> u64 {
        self.edits
    }

    pub fn recovery(self) -> u64 {
        self.recovery
    }

    fn verify(self, observed: Stamp) -> Result<(), Error> {
        if self != observed {
            return Err(Error::StaleReview);
        }
        Ok(())
    }

    fn verify_clipboard(self, observed: Stamp, busy: &Busy) -> Result<(), ClipboardError> {
        if self != observed || observed.phase != Phase::Active {
            return Err(ClipboardError::Stale);
        }
        if busy.queued.1 != 0 || busy.local_handoff_busy() {
            return Err(ClipboardError::Busy);
        }
        Ok(())
    }

    fn confirmed(self, saved: Option<u64>, observed: u64) -> bool {
        saved == Some(self.edits) && self.edits == observed
    }

    fn approve(self, choice: Leave, dirty: bool) -> Result<(), Error> {
        if self.phase != Phase::Reviewing {
            return Err(Reject::Transition.into());
        }
        if dirty && choice == Leave::OnlyIfClean {
            return Err(Error::Dirty);
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Leave {
    OnlyIfClean,
    DiscardReviewedChanges,
}

/// Host work which touch quiescence alone cannot witness, including guide
/// editing, unfinished selection work, plugin effects and renderer retirement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostWork {
    Outstanding,
    Settled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum History {
    Undo,
    Redo,
}

/// A native mask receipt only. It does not certify asynchronous plugin
/// effects or presentation by the UI. Never replay an uncertain write.
#[derive(Debug)]
#[must_use]
pub struct DeselectReceipt {
    pub before: Stamp,
    pub after: Stamp,
    pub outcome: DeselectOutcome,
}

#[derive(Debug)]
pub enum DeselectOutcome {
    Cleared(Box<Snapshot>),
    Unconfirmed,
}

/// The core supplies an optional command name, not a success boolean.
/// In particular an unnamed step can move history and a step can be deferred.
#[derive(Debug)]
pub struct HistoryRequest {
    pub action: History,
    pub name: Option<String>,
    pub before: Stamp,
    pub after: Stamp,
}

#[derive(Clone, Debug)]
pub struct Busy {
    pub queued: (usize, usize),
    pub returned_actions: usize,
    pub input_unsettled: bool,
    pub editor_open: bool,
    pub export_stage: String,
    pub canvas_error: Option<String>,
}

impl Busy {
    fn input_busy(&self) -> bool {
        self.queued.0 != 0 || self.returned_actions != 0 || self.input_unsettled
    }

    fn local_handoff_busy(&self) -> bool {
        self.input_busy() || self.editor_open || !self.export_stage.is_empty() || self.canvas_error.is_some()
    }

    fn check_handoff(&self, host: HostWork) -> Result<(), Error> {
        if host != HostWork::Settled || self.local_handoff_busy() {
            return Err(Error::Busy);
        }
        Ok(())
    }
}

#[derive(Clone, Debug)]
pub struct Snapshot {
    pub stamp: Stamp,
    pub phase: Phase,
    pub title: String,
    pub width: u32,
    pub height: u32,
    pub current_layer: Option<(u64, String)>,
    pub tool: ToolKind,
    pub revision: u64,
    pub can_undo: bool,
    pub can_redo: bool,
    pub canvas_made: bool,
    pub view_study: ViewStudyState,
    pub private_material: bool,
    pub directory: Option<String>,
    pub dirty: bool,
    pub busy: Busy,
}

/// The eligibility of the main viewport. This says nothing about presentation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StudySurface {
    FlatColour,
    SceneOrSphere,
    /// Includes roughness (1), metalness (2) and any unknown channel.
    NonColour(u32),
}

/// Stored viewport preference, independent of the artwork and the detached reference pair.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ViewStudyState {
    pub requested: ViewStudy,
    pub grey: bool,
    pub surface: StudySurface,
}

impl ViewStudyState {
    fn from_core(requested: ViewStudy, grey: bool, available: bool, channel: u32) -> Self {
        let surface = match (available, channel) {
            (false, _) => StudySurface::SceneOrSphere,
            (true, 0) => StudySurface::FlatColour,
            (true, other) => StudySurface::NonColour(other),
        };
        Self { requested, grey, surface }
    }

    /// A lit scene or sphere retains a dormant request. Scalar maps are outside
    /// this colour study route even if the core would accept a study on them.
    pub fn suspended(self) -> bool {
        self.requested != ViewStudy::Off && self.surface == StudySurface::SceneOrSphere
    }

    pub fn allows(self, target: ViewStudy) -> bool {
        target == ViewStudy::Off || self.surface == StudySurface::FlatColour
    }

    /// Normal can clear a suspended preference, but a scene needs a flat colour source.
    #[cfg(feature = "native-viewport")]
    pub(crate) fn can_observe_scene(self, target: ViewStudy) -> bool {
        self.surface == StudySurface::FlatColour && self.confirms(target)
    }

    fn confirms(self, target: ViewStudy) -> bool {
        self.requested == target && !self.grey && self.allows(target)
    }
}

impl ViewStudyState {
    pub(crate) fn read(s: &CanvasSession) -> Self {
        Self::from_core(s.view_study(), s.grey_view(), s.view_study_available(), s.model_channel())
    }
}

#[derive(Debug)]
pub struct ViewStudyRequest {
    pub(crate) stamp: Stamp,
    reviewed: ViewStudyState,
    target: ViewStudy,
}

impl Snapshot {
    /// Capture at activation with the original stage permit. Never rebase a delayed action.
    pub fn request_view_study(&self, target: ViewStudy) -> ViewStudyRequest {
        ViewStudyRequest { stamp: self.stamp, reviewed: self.view_study, target }
    }
}

/// A stored setting can be read back before a corresponding scene has ever been rendered.
#[derive(Debug, PartialEq, Eq)]
pub enum ViewStudyOutcome {
    Requested(ViewStudyState),
    Unconfirmed,
}

#[derive(Debug)]
#[must_use]
pub struct ViewStudyReceipt {
    pub before: Stamp,
    pub after: Stamp,
    pub target: ViewStudy,
    pub outcome: ViewStudyOutcome,
    #[cfg(feature = "native-viewport")]
    pub(crate) scene_epoch: Weak<()>,
}

pub enum Start {
    New {
        width: u32,
        height: u32,
    },
    /// A retained Gallery selection, not a path looked up after a dialog.
    Open(Arc<GalleryMobileOpen>),
    /// An explicit external file choice. Imported packages begin unsaved in Gallery.
    ImportPackage(PathBuf),
}

impl Start {
    /// Adapt a Gallery OpenRequest without substituting a new file at
    /// its path. Keep the original pinned request alive until both checks.
    pub fn reviewed<'a>(store: &ArtworkStore, reviewed_path: impl Fn() -> Option<&'a str>) -> Result<Self, Error> {
        let directory = reviewed_path().ok_or(Error::LocationChanged)?;
        let review = store.capture_mobile_open_at(directory.to_owned()).ok_or(Error::LocationChanged)?;
        if reviewed_path() != Some(directory) || !store.mobile_open_current(Arc::clone(&review)) {
            return Err(Error::LocationChanged);
        }
        Ok(Self::Open(review))
    }
}

pub enum Next {
    Replace(Start),
    Reopen,
    Close,
}

/// An OS picker or the host's revalidated prior package receipt owns the path.
/// Neither the document title nor a Gallery path is an export destination.
pub enum PackageTarget {
    Create(PathBuf),
    ReplaceConfirmed(PathBuf),
}

pub struct PackageCopy {
    pub target: PackageTarget,
    pub seed: u64,
    pub time_lapse: Option<PackageTimeLapse>,
    pub material_copy_confirmed: bool,
}

#[derive(Debug)]
pub struct PackageReceipt {
    pub path: PathBuf,
    pub stamp: Stamp,
}

fn package_path(path: &Path, gallery: &Path, existing: bool) -> Result<String, Error> {
    if !path.is_absolute() || !path.extension().is_some_and(|e| e.eq_ignore_ascii_case("procraft")) {
        return Err(Error::PackageTarget);
    }
    let parent = path.parent().ok_or(Error::PackageTarget)?.canonicalize().map_err(|_| Error::PackageTarget)?;
    if parent.starts_with(gallery.canonicalize().map_err(|_| Error::PackageTarget)?) {
        return Err(Error::PackageTarget);
    }
    match path.symlink_metadata() {
        Ok(meta) if existing && meta.is_file() => {}
        Err(e) if !existing && e.kind() == std::io::ErrorKind::NotFound => {}
        _ => return Err(Error::PackageTarget),
    }
    path.to_str().map(str::to_owned).ok_or(Error::PackageTarget)
}

pub enum Save {
    Current,
    /// The exact root or stack captured when the user chose it.
    As(Arc<GalleryCreationDestination>),
    Cancel,
}

#[derive(Debug, PartialEq, Eq)]
pub enum SaveResult {
    Cancelled,
    Saved { directory: String, stamp: Stamp },
}

// Use the shipping desktop's advisory lock namespace (held_artwork.rs).
// Only the lock file is opened here. Core alone writes project data.
fn acquire(locks: &Path, dir: &str) -> Result<Arc<File>, Error> {
    let mut parts = dir.rsplit(['/', '\\']).filter(|s| !s.is_empty());
    let member = parts.next().ok_or(Error::LocationChanged)?;
    let parent = parts.next().ok_or(Error::LocationChanged)?;
    let name: String =
        format!("{parent}-{member}").chars().map(|c| if c.is_alphanumeric() || c == '-' { c } else { '_' }).collect();
    let path = locks.join(format!("{name}.lock"));
    let file = File::options().read(true).write(true).create(true).truncate(false).open(path).map_err(Error::Lock)?;
    match file.try_lock() {
        Ok(()) => Ok(Arc::new(file)),
        Err(TryLockError::WouldBlock) => Err(Error::InUse),
        Err(TryLockError::Error(e)) => Err(Error::Lock(e)),
    }
}

#[derive(Clone)]
struct Binding {
    review: Arc<GalleryMobileOpen>,
    lease: Arc<File>,
    saved_edits: u64,
}

impl Binding {
    fn directory(&self) -> String {
        self.review.artwork().dir
    }

    fn current(&self, store: &ArtworkStore) -> bool {
        store.mobile_open_current(Arc::clone(&self.review))
    }
}

// An absent SelectTouch cannot rule out idle Continue Fill. Require the
// host's explicit closed mode as well as the independent lifecycle gate.
fn permits_direct_clear(reported: selection::Mode, installed: bool) -> bool {
    !installed && reported == selection::Mode::Closed
}

#[test]
fn direct_clear_needs_explicit_closure_and_no_installed_tool() {
    use selection::Mode::{Automatic, Closed, ContinueFill, OtherSelection, Unknown};
    for mode in [Unknown, ContinueFill, Automatic, OtherSelection] {
        assert!(!permits_direct_clear(mode, false));
        assert!(!permits_direct_clear(mode, true));
    }
    assert!(!permits_direct_clear(Closed, true));
    assert!(permits_direct_clear(Closed, false));
}

/// Flags on the original active material only. A verified result describes
/// core state at this exclusive turn, never presentation or undo completion.
#[derive(Debug)]
pub struct ModelLayerReceipt {
    pub before: Stamp,
    pub after: Stamp,
    pub scope: model::Scope,
    pub attempted: Option<model::MaterialAction>,
    pub outcome: model::Outcome,
    pub confirmed: Option<MaterialFlags>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct MaterialFlags {
    pub revision: u64,
    pub hidden: bool,
    pub locked: bool,
    pub can_undo: bool,
    pub can_redo: bool,
}

struct MaterialClaim {
    action: model::MaterialAction,
    expected: model::ReadModel,
}

impl MaterialClaim {
    fn domain(state: &model::ReadModel) -> Result<(), model::Refusal> {
        if state.placing {
            return Err(model::Refusal::Busy);
        }
        // This route is for the lit model's ordinary Color row only.
        if state.flat || state.tile_chosen || state.scope.channel != model::Channel::Color {
            return Err(model::Refusal::WrongScope);
        }
        Ok(())
    }

    fn prepare(before: &model::ReadModel, call: &model::ModelCall) -> Result<Self, model::Refusal> {
        use model::{ModelCall, Refusal};
        Self::domain(before)?;
        // Inspector resolved the original sealed MaterialKey. Its target can
        // differ from the active part even when the entire scope is unchanged.
        let (target, action) = match *call {
            ModelCall::MaterialHidden(index, on) => (index, model::MaterialAction::SetHidden(on)),
            ModelCall::MaterialLocked(index, on) => (index, model::MaterialAction::SetLocked(on)),
            _ => return Err(Refusal::WrongKind),
        };
        if target != before.scope.part {
            return Err(Refusal::WrongScope);
        }
        let mut expected = before.clone();
        let index = usize::try_from(target).map_err(|_| Refusal::Inconsistent)?;
        let part = expected.parts.get_mut(index).ok_or(Refusal::Inconsistent)?;
        let (flag, on) = match action {
            model::MaterialAction::SetHidden(on) => (&mut part.hidden, on),
            model::MaterialAction::SetLocked(on) => (&mut part.locked, on),
        };
        if *flag == on {
            return Err(Refusal::NoChange);
        }
        *flag = on;
        expected.revision = before.revision.checked_add(1).ok_or(Refusal::Exhausted)?;
        expected.can_undo = true;
        expected.can_redo = false;
        Ok(Self { action, expected })
    }

    fn confirm(&self, read: &model::ReadModel) -> Option<MaterialFlags> {
        if read != &self.expected {
            return None;
        }
        let part = read.parts.get(usize::try_from(read.scope.part).ok()?)?;
        Some(MaterialFlags {
            revision: read.revision,
            hidden: part.hidden,
            locked: part.locked,
            can_undo: read.can_undo,
            can_redo: read.can_redo,
        })
    }
}

// Lives only on the document worker. Never retain a host callback or
// upgrade a renderer handle for admission or execution.
struct MaterialBank {
    stamp: Stamp,
    mount: PaintPermit,
    inspector: model::Inspector<CanvasSession>,
}

struct Live {
    session: Arc<CanvasSession>,
    owner: CanvasInputOwner,
    layers: Option<(Stamp, flat::Inspector<CanvasSession>)>,
    material: Option<MaterialBank>,
    study: study::Owner,
    // Only the owner keeps the current sequence alive. A frame cannot pin an old review.
    #[cfg(feature = "native-viewport")]
    scene_epoch: Option<Arc<()>>,
    wand: wand::Binding,
    token: SessionToken,
    phase: Phase,
    sequence: u64,
    binding: Option<Binding>,
    // Unshown canvases can still have lazy layer reads from the original
    // artwork after Save As. Keep the original lease until that session retires.
    source: Option<Binding>,
}

impl Live {
    fn stamp(&self) -> Stamp {
        Stamp {
            token: self.token,
            edits: self.session.edits(),
            phase: self.phase,
            sequence: self.sequence,
            recovery: self.session.reopened_after_loss(),
        }
    }

    fn verify(&self, stamp: Stamp) -> Result<(), Error> {
        stamp.verify(self.stamp())
    }

    fn invalidate_study(&mut self) {
        self.material = None;
        self.study.clear();
        #[cfg(feature = "native-viewport")]
        {
            self.scene_epoch = None;
        }
    }

    fn advance_sequence(&mut self, next: u64) {
        self.invalidate_study();
        self.sequence = next;
    }

    fn next_sequence(&self) -> Result<u64, Error> {
        self.sequence.checked_add(1).ok_or(Error::Dispatch(Reject::Exhausted))
    }

    fn dirty(&self, store: &ArtworkStore, edits: u64) -> bool {
        self.binding.as_ref().is_none_or(|b| b.saved_edits != edits || !b.current(store))
    }

    fn busy(&self, canvas_error: Option<String>) -> Busy {
        let s = &self.session;
        Busy {
            queued: self.owner.queued(),
            returned_actions: self.owner.pending_actions(),
            input_unsettled: !s.touch_input_quiescent() || s.touch_deadline().is_some(),
            editor_open: s.transform_open()
                || s.studio_brush_id().is_some()
                || s.is_adjusting()
                || s.editing_text().is_some()
                || s.quickshape_info().is_some()
                || s.crop_shown().is_some()
                || s.pour_finishing(),
            export_stage: s.export_stage(),
            canvas_error,
        }
    }

    fn check_layers(&self, stamp: Stamp, context: flat::Context, host: HostWork) -> Result<(), Error> {
        self.verify(stamp)?;
        if self.phase != Phase::Active {
            return Err(Reject::Transition.into());
        }
        if context != flat::Context::Ready
            || self.session.recolor_on()
            || self.session.arranging_pictures()
            || self.session.select_hover_mark()
        {
            return Err(Error::Layers(flat::Disabled::Busy));
        }
        self.busy(self.session.info().error).check_handoff(host)?;
        self.verify(stamp)
    }

    fn check_material(
        &self,
        stamp: Stamp,
        scope: model::Scope,
        revision: u64,
        mount: &PaintPermit,
        permit: &PaintPermit,
        host: &impl Fn() -> HostWork,
    ) -> Result<(), Error> {
        let s = &self.session;
        if !s.touch_input_quiescent() {
            return Err(Error::Busy);
        }
        if scope.channel != model::Channel::Color
            || s.texture_set() != scope.part
            || s.model_channel() != scope.channel.id()
            || s.model_flat()
            || s.channel_tile_chosen()
            || s.model_picture_box().is_some()
        {
            return Err(Error::Model(model::Refusal::WrongScope));
        }
        if !s.canvas_made() || s.recolor_on() || s.arranging_pictures() || s.select_hover_mark() {
            return Err(Error::Busy);
        }
        let info = s.info();
        if info.revision != revision {
            return Err(Error::StaleReview);
        }
        let readiness = self.busy(info.error);
        self.verify(stamp)?;
        if !s.touch_input_quiescent() {
            return Err(Error::Busy);
        }
        // All potentially blocking reads precede the real, borrowed host
        // query. Both permits must still identify the original binding.
        let work = host();
        readiness.check_handoff(work)?;
        if !mount.same_stage(permit) || !mount.current_for(stamp.token, s) {
            return Err(Reject::Stale.into());
        }
        permit.check(stamp.token, Some(work))?;
        Ok(())
    }

    fn check_leave(&self, stamp: Stamp, store: &ArtworkStore, host: HostWork, leave: Leave) -> Result<(), Error> {
        self.verify(stamp)?;
        stamp.approve(leave, self.dirty(store, stamp.edits))?;
        self.busy(self.session.info().error).check_handoff(host)?;
        self.verify(stamp)
    }
}

struct Gallery {
    store: Arc<ArtworkStore>,
    locks: PathBuf,
    limits: (usize, usize),
}

impl Gallery {
    fn attach(&self, session: Arc<CanvasSession>, binding: Option<Binding>) -> Result<Live, Error> {
        let (owner, token) = CanvasInputOwner::new(Arc::clone(&session), self.limits.0, self.limits.1)?;
        let source = binding.clone();
        Ok(Live {
            wand: wand::Binding::new(token, &session),
            session,
            owner,
            layers: None,
            material: None,
            study: study::Owner::default(),
            #[cfg(feature = "native-viewport")]
            scene_epoch: None,
            token,
            phase: Phase::Active,
            sequence: 0,
            binding,
            source,
        })
    }

    fn open(&self, review: Arc<GalleryMobileOpen>, lease: Arc<File>) -> Result<Live, Error> {
        let session = self.store.open_mobile_reviewed(Arc::clone(&review))?;
        let saved_edits = session.edits();
        let binding = Binding { review, lease, saved_edits };
        if !binding.current(&self.store) {
            return Err(Error::LocationChanged);
        }
        self.attach(session, Some(binding))
    }

    fn prepare(&self, start: Start) -> Result<Live, Error> {
        match start {
            Start::New { width, height } => {
                if width == 0 || height == 0 {
                    return Err(Error::Dimensions);
                }
                let session = CanvasSession::new(width, height);
                let info = session.info();
                // The core may clamp to a smaller device-specific maximum.
                if (info.width, info.height) != (width, height) {
                    return Err(Error::Dimensions);
                }
                self.attach(session, None)
            }
            Start::ImportPackage(path) => {
                let source = package_path(&path, Path::new(&self.store.root()), true)?;
                self.attach(CanvasSession::open_package(source)?, None)
            }
            Start::Open(review) => {
                if !self.store.mobile_open_current(Arc::clone(&review)) {
                    return Err(Error::LocationChanged);
                }
                let lease = acquire(&self.locks, &review.artwork().dir)?;
                self.open(review, lease)
            }
        }
    }

    fn reopen(&self, binding: &Binding) -> Result<Live, Error> {
        if !binding.current(&self.store) {
            return Err(Error::LocationChanged);
        }
        // Opening consumes a review exactly once. Pin the exact marker on
        // both sides of obtaining a fresh one, retaining the exclusive lease.
        let next = self.store.capture_mobile_open_at(binding.directory()).ok_or(Error::LocationChanged)?;
        if !binding.current(&self.store) {
            return Err(Error::LocationChanged);
        }
        self.open(next, Arc::clone(&binding.lease))
    }

    fn publish(
        &self,
        live: &Live,
        stamp: Stamp,
        target: Option<Arc<GalleryCreationDestination>>,
    ) -> Result<Binding, Error> {
        if !live.session.canvas_made() && live.source.as_ref().is_some_and(|b| !b.current(&self.store)) {
            return Err(Error::LocationChanged);
        }
        let reservation = target.map(|d| self.store.reserve_new_artwork_for_import(d)).transpose()?;
        let mut reserved_path = None;
        let result = (|| {
            let (directory, lease) = if let Some(r) = &reservation {
                let path = self.store.reserved_new_artwork_path(Arc::clone(r)).ok_or(Error::LocationChanged)?;
                reserved_path = Some(path.clone());
                let lease = acquire(&self.locks, &path)?;
                if self.store.reserved_new_artwork_path(Arc::clone(r)).as_ref() != Some(&path) {
                    return Err(Error::LocationChanged);
                }
                (path, lease)
            } else {
                let old = live.binding.as_ref().ok_or(Error::DestinationRequired)?;
                if !old.current(&self.store) {
                    return Err(Error::LocationChanged);
                }
                (old.directory(), Arc::clone(&old.lease))
            };
            live.verify(stamp)?;
            if !live.session.save_if_idle(directory.clone())? {
                return Err(Error::Busy);
            }
            let review = match &reservation {
                Some(r) => self.store.capture_reserved_import_open(Arc::clone(r)),
                None => self.store.capture_mobile_open_at(directory.clone()),
            };
            let Some(review) = review else { return Err(Error::Unconfirmed(directory)) };
            if review.artwork().dir != directory
                || !self.store.mobile_open_current(Arc::clone(&review))
                || !stamp.confirmed(live.session.edits_saved(), live.session.edits())
                || live.session.reopened_after_loss() != stamp.recovery
            {
                return Err(Error::Unconfirmed(directory));
            }
            Ok(Binding { review, lease, saved_edits: stamp.edits })
        })();
        match (result, reservation) {
            (Err(error @ Error::Unconfirmed(_)), _) => Err(error),
            (Err(error), Some(r)) => {
                // Core refuses to remove another owner or partial content.
                if self.store.discard_new_artwork_reservation(r) {
                    Err(error)
                } else {
                    Err(Error::RetainedReservation { directory: reserved_path, cause: Box::new(error) })
                }
            }
            (outcome, _) => outcome,
        }
    }
}

/// Construct on the serialized host. The Gallery and its private app/open
/// lock directory must be the same ones used by the supported desktop.
pub struct DocumentSession {
    gallery: Gallery,
    live: Option<Live>,
}

impl DocumentSession {
    pub fn new(
        store: Arc<ArtworkStore>,
        locks: PathBuf,
        request_limit: usize,
        weight_limit: usize,
        start: Start,
    ) -> Result<Self, Error> {
        if request_limit == 0 || weight_limit == 0 {
            return Err(Reject::Invalid.into());
        }
        let gallery = Gallery { store, locks, limits: (request_limit, weight_limit) };
        let live = gallery.prepare(start)?;
        Ok(Self { gallery, live: Some(live) })
    }

    pub fn token(&self) -> Option<SessionToken> {
        self.live.as_ref().map(|s| s.token)
    }

    fn get(&self, token: SessionToken) -> Result<&Live, Reject> {
        let live = self.live.as_ref().ok_or(Reject::Detached)?;
        if live.token != token {
            return Err(Reject::Stale);
        }
        Ok(live)
    }

    fn get_mut(&mut self, token: SessionToken) -> Result<&mut Live, Reject> {
        let live = self.live.as_mut().ok_or(Reject::Detached)?;
        if live.token != token {
            return Err(Reject::Stale);
        }
        Ok(live)
    }

    /// For a renderer on the same ownership schedule. Invalidate frame jobs
    /// by token and release all upgrades before acknowledging HostWork::Settled.
    /// Never issue input, save, history or release through this weak handle.
    pub fn frame_source(&self, token: SessionToken) -> Result<Weak<CanvasSession>, Reject> {
        let live = self.get(token)?;
        if live.phase != Phase::Active {
            return Err(Reject::Transition);
        }
        Ok(Arc::downgrade(&live.session))
    }

    pub fn snapshot(&self, token: SessionToken) -> Result<Snapshot, Error> {
        let live = self.get(token)?;
        let stamp = live.stamp();
        let s = &live.session;
        let info = s.info();
        let current_layer = s.layers().into_iter().find(|l| l.current).map(|l| (l.id, l.name));
        let result = Snapshot {
            stamp,
            phase: live.phase,
            title: s.display_name(),
            width: info.width,
            height: info.height,
            current_layer,
            tool: info.tool,
            revision: info.revision,
            can_undo: info.can_undo,
            can_redo: info.can_redo,
            canvas_made: s.canvas_made(),
            view_study: ViewStudyState::read(s),
            private_material: s.has_private_oil_material_for_export(),
            directory: live.binding.as_ref().map(Binding::directory),
            dirty: live.dirty(&self.gallery.store, stamp.edits),
            busy: live.busy(info.error),
        };
        live.verify(stamp)?;
        Ok(result)
    }

    // Binding has checked the caller's host declaration. This checks only
    // the serialized owner. It cannot attest a window, renderer or mask editor.
    fn clipboard_context(&self, stamp: Stamp) -> Result<(&Live, Snapshot), ClipboardError> {
        let live = self.get(stamp.token).map_err(|_| ClipboardError::Stale)?;
        if live.phase != Phase::Active || stamp.phase != Phase::Active || live.sequence != stamp.sequence {
            return Err(ClipboardError::Stale);
        }
        // Refuse pending work before ordinary snapshot getters can wait for core.
        if live.owner.queued() != (0, 0)
            || live.owner.pending_actions() != 0
            || !live.session.touch_input_quiescent()
            || live.owner.deadline(stamp.token).map_err(|_| ClipboardError::Stale)?.is_some()
            || live.session.plugin_kind().is_some()
            || !live.session.freehand_path().is_empty()
        {
            return Err(ClipboardError::Busy);
        }
        let now = self.snapshot(stamp.token).map_err(|_| ClipboardError::Stale)?;
        stamp.verify_clipboard(now.stamp, &now.busy)?;
        Ok((live, now))
    }

    fn mounted_snapshot(
        &self,
        token: SessionToken,
        source: &Weak<CanvasSession>,
        work: HostWork,
    ) -> Result<Snapshot, Error> {
        let live = self.get(token)?;
        if live.phase != Phase::Active {
            return Err(Reject::Transition.into());
        }
        if !std::ptr::eq(source.as_ptr(), Arc::as_ptr(&live.session)) {
            return Err(Reject::Stale.into());
        }
        let snapshot = self.snapshot(token)?;
        if !snapshot.canvas_made {
            return Err(Error::CanvasNotReady);
        }
        snapshot.busy.check_handoff(work)?;
        if live.session.recolor_on() || live.session.arranging_pictures() {
            return Err(Error::Busy);
        }
        Ok(snapshot)
    }

    /// Change only the transient view. Spend the review even for a repeated
    /// setting or a lost readback, since core edits do not track this command.
    pub(crate) fn set_view_study(
        &mut self,
        request: ViewStudyRequest,
        source: &Weak<CanvasSession>,
        check: impl Fn() -> Result<HostWork, Reject>,
    ) -> Result<ViewStudyReceipt, Error> {
        let ViewStudyRequest { stamp, reviewed, target } = request;
        let work = check()?;
        let before = self.mounted_snapshot(stamp.token, source, work)?;
        stamp.verify(before.stamp)?;
        if reviewed != before.view_study {
            return Err(Error::StaleReview);
        }
        if !reviewed.allows(target) {
            return Err(Error::ViewStudyUnavailable);
        }
        let live = self.get_mut(stamp.token)?;
        let next = live.next_sequence()?;
        let s = &live.session;
        if ViewStudyState::read(s) != reviewed {
            return Err(Error::StaleReview);
        }
        let readiness = live.busy(s.info().error);
        live.verify(stamp)?;
        readiness.check_handoff(check()?)?;

        live.layers = None;
        live.advance_sequence(next);
        #[cfg(feature = "native-viewport")]
        let scene_epoch = Arc::downgrade(live.scene_epoch.insert(Arc::new(())));
        let accepted = live.session.set_view_study(target);
        if accepted && target == ViewStudy::Off {
            // Match desktop Act::Study(Normal). Off alone leaves legacy grey enabled.
            live.session.set_grey_view(false);
        }
        let after = live.stamp();
        let outcome = if accepted
            && after == (Stamp { sequence: next, ..stamp })
            && let Ok(fresh) = self.mounted_snapshot(stamp.token, source, work)
            && fresh.stamp == after
            && fresh.revision == before.revision
            && fresh.can_undo == before.can_undo
            && fresh.can_redo == before.can_redo
            && fresh.view_study.confirms(target)
            && check() == Ok(HostWork::Settled)
        {
            ViewStudyOutcome::Requested(fresh.view_study)
        } else {
            ViewStudyOutcome::Unconfirmed
        };
        Ok(ViewStudyReceipt {
            before: stamp,
            after,
            target,
            outcome,
            #[cfg(feature = "native-viewport")]
            scene_epoch,
        })
    }

    /// Direct desktop Deselect is valid only with selection touches closed.
    /// The action host must also account for feather, guide and plugin work
    /// which core touch quiescence cannot establish.
    fn closed_selection(
        &self,
        stamp: Stamp,
        source: &Weak<CanvasSession>,
        host: &impl Fn(&CanvasSession) -> Result<(HostWork, selection::Mode), Reject>,
    ) -> Result<(Snapshot, bool), Error> {
        let live = self.get(stamp.token)?;
        let s = &live.session;
        if !source.ptr_eq(&Arc::downgrade(s)) {
            return Err(Reject::Stale.into());
        }
        // A missing lifecycle owner must not obscure an already stale review.
        live.verify(stamp)?;
        let (work, mode) = host(s)?;
        let snapshot = self.mounted_snapshot(stamp.token, source, work)?;
        stamp.verify(snapshot.stamp)?;
        if s.model_info().is_some()
            || s.plugin_kind().is_some()
            || !permits_direct_clear(mode, s.select_hover_mark())
            || !s.freehand_path().is_empty()
            || !s.selection_outlines().is_empty()
        {
            return Err(Error::Busy);
        }
        let selected = s.has_selection();
        let installed = s.select_hover_mark();
        let readiness = live.busy(s.info().error);
        live.verify(stamp)?;
        // Claim the stage last, after all blocking reads and fresh input checks.
        let (work, mode) = host(s)?;
        readiness.check_handoff(work)?;
        if !permits_direct_clear(mode, installed) {
            return Err(Error::Busy);
        }
        Ok((snapshot, selected))
    }

    pub(crate) fn deselect(
        &mut self,
        stamp: Stamp,
        source: &Weak<CanvasSession>,
        host: impl Fn(&CanvasSession) -> Result<(HostWork, selection::Mode), Reject>,
    ) -> Result<DeselectReceipt, Error> {
        let (before, selected) = self.closed_selection(stamp, source, &host)?;
        if !selected {
            return Err(Error::NoSelection);
        }
        // record_selection increments the revision once for the removed mask.
        let revision = before.revision.checked_add(1).ok_or(Reject::Exhausted)?;
        let live = self.get_mut(stamp.token)?;
        let next = live.next_sequence()?;

        // Exactly Selection::clear with the tool closed. The core alone
        // records history. Spend the review even if delivery becomes stale.
        live.layers = None;
        live.advance_sequence(next);
        live.session.close_freehand();
        live.session.select_none();
        live.session.set_selection_display(menrva_core::SelectionDisplay::Stripes);

        let after = live.stamp();
        let outcome = if after.recovery == stamp.recovery
            && let Ok((fresh, false)) = self.closed_selection(after, source, &host)
            && fresh.revision == revision
            && fresh.can_undo
            && !fresh.can_redo
        {
            DeselectOutcome::Cleared(Box::new(fresh))
        } else {
            DeselectOutcome::Unconfirmed
        };
        Ok(DeselectReceipt { before: stamp, after, outcome })
    }

    /// Observe from the serialized owner, never a renderer handle or a
    /// toolbar highlight. Unknown mode can display options but cannot edit.
    pub(crate) fn wand_options(
        &mut self,
        stamp: Stamp,
        source: &Weak<CanvasSession>,
        host: &impl wand::Host,
    ) -> Result<selection::Observation<Stamp>, Error> {
        let snapshot = self.mounted_snapshot(stamp.token, source, host.work())?;
        stamp.verify(snapshot.stamp)?;
        let live = self.get_mut(stamp.token)?;
        let mut observation = live.wand.observe(&live.session, &snapshot, host).map_err(Error::Wand)?;
        live.verify(stamp)?;
        if host.work() != HostWork::Settled {
            return Err(Error::Busy);
        }
        observation.ready &= observation.mode == selection::Mode::Automatic;
        Ok(observation)
    }

    /// The binding consumes the exact focus activation, rechecks the
    /// reference and option pair, and owns the only setter and readback.
    pub(crate) fn set_wand_options(
        &mut self,
        accepted: selection::Accepted<Stamp>,
        source: &Weak<CanvasSession>,
        host: &impl wand::Host,
    ) -> Result<(wand::Terminal, Stamp), Error> {
        let stamp = accepted.observation().owner;
        let snapshot = self.mounted_snapshot(stamp.token, source, host.work())?;
        stamp.verify(snapshot.stamp)?;
        let live = self.get_mut(stamp.token)?;
        let next = live.next_sequence()?;
        let mut terminal = live.wand.apply(accepted, &live.session, &snapshot, host);
        if !matches!(terminal.outcome, wand::Outcome::Refused(_)) {
            // After a void setter, never turn a failed verification into
            // a retryable pre-write error or claim a selection/history edit.
            if live.verify(stamp).is_err()
                || !live.session.canvas_made()
                || live.busy(live.session.info().error).check_handoff(host.work()).is_err()
            {
                terminal.outcome = wand::Outcome::Unconfirmed;
            }
            live.layers = None;
            live.advance_sequence(next);
        }
        Ok((terminal, live.stamp()))
    }

    /// Inspect a fresh pair of live state and session on the original
    /// document owner. The weak stage reference is for identity only.
    pub(crate) fn paint_study(
        &mut self,
        token: SessionToken,
        source: &Weak<CanvasSession>,
        request: study::Request,
        work: HostWork,
    ) -> Result<Box<study::Reply>, Error> {
        let snapshot = self.mounted_snapshot(token, source, work)?;
        let live = self.get_mut(token)?;
        if live.session.select_hover_mark() {
            return Err(Error::Busy);
        }
        live.verify(snapshot.stamp)?;
        let reply = live.study.execute(request, &snapshot, &live.session, work);
        live.verify(snapshot.stamp)?;
        Ok(reply)
    }

    pub(crate) fn model_layers(
        &mut self,
        stamp: Stamp,
        mount: PaintPermit,
        host: impl Fn() -> HostWork,
    ) -> Result<Arc<model::Snapshot>, Error> {
        let live = self.get_mut(stamp.token)?;
        live.layers = None;
        live.material = None;
        mount.check(stamp.token, Some(host()))?;
        if !mount.current_for(stamp.token, &live.session) {
            return Err(Reject::Stale.into());
        }
        if !live.session.touch_input_quiescent() {
            return Err(Error::Busy);
        }
        live.check_layers(stamp, flat::Context::Ready, host())?;
        if !live.session.canvas_made() {
            return Err(Error::CanvasNotReady);
        }
        let mut inspector = model::Inspector::new(&live.session).map_err(Error::Model)?;
        inspector.refresh(flat::Context::Ready).map_err(Error::Model)?;
        let snapshot = inspector.shared_snapshot().ok_or(Error::Model(model::Refusal::Stale))?;
        live.check_material(stamp, snapshot.scope(), snapshot.revision(), &mount, &mount, &host)?;
        live.material = Some(MaterialBank { stamp, mount, inspector });
        Ok(snapshot)
    }

    pub(crate) fn model_layer_action(
        &mut self,
        stamp: Stamp,
        request: model::Request,
        permit: &PaintPermit,
        host: impl Fn() -> HostWork,
    ) -> Result<ModelLayerReceipt, Error> {
        use model::ModelSource;
        let live = self.get_mut(stamp.token)?;
        live.layers = None;
        let MaterialBank { stamp: issued, mount, mut inspector } =
            live.material.take().ok_or(Error::Model(model::Refusal::Stale))?;
        issued.verify(stamp)?;
        let scope = inspector.snapshot().ok_or(Error::Model(model::Refusal::Stale))?.scope();
        if !mount.same_stage(permit) || !mount.current_for(stamp.token, &live.session) {
            return Err(Reject::Stale.into());
        }
        permit.check(stamp.token, Some(host()))?;
        if !live.session.touch_input_quiescent() {
            return Err(Error::Busy);
        }
        live.check_layers(stamp, flat::Context::Ready, host())?;
        let next = live.next_sequence()?;
        let mut attempted = None;
        let mut denied = None;
        let outcome = inspector.execute_guarded(request, flat::Context::Ready, |before, call| {
            let claim = MaterialClaim::prepare(before, call)?;
            if let Err(error) = live.check_material(stamp, scope, before.revision, &mount, permit, &host) {
                denied = Some(error);
                return Err(model::Refusal::Busy);
            }
            attempted = Some(claim);
            Ok(())
        });
        if let Some(error) = denied {
            return Err(error);
        }
        let Some(claim) = attempted else {
            if !live.session.touch_input_quiescent() {
                return Err(Error::Busy);
            }
            return Ok(ModelLayerReceipt {
                before: stamp,
                after: live.stamp(),
                scope,
                attempted: None,
                outcome,
                confirmed: None,
            });
        };
        // A void setter ran. Lose the review even on missing readback or
        // renderer loss, and never return a retryable preflight error.
        live.advance_sequence(next);
        let read = live.session.read_model();
        let after = live.stamp();
        let confirmed = read.ok().and_then(|state| claim.confirm(&state)).filter(|flags| {
            // State::edits wraps revision + steps + ended strokes. A settled
            // change_scene_look increments revision and flushes one outside step.
            outcome == model::Outcome::Applied
                && after.recovery == stamp.recovery
                && after.edits == stamp.edits.wrapping_add(2)
                && live.check_material(after, scope, flags.revision, &mount, permit, &host).is_ok()
        });
        let outcome = if confirmed.is_some() { model::Outcome::Applied } else { model::Outcome::Uncertain };
        Ok(ModelLayerReceipt { before: stamp, after, scope, attempted: Some(claim.action), outcome, confirmed })
    }

    /// Bind a 2D inspector to this exact live session. No frame handle,
    /// cached UI row, or host-owned copy is accepted as a layer source.
    pub(crate) fn layer_snapshot(
        &mut self,
        stamp: Stamp,
        context: flat::Context,
        host: HostWork,
    ) -> Result<Arc<flat::Snapshot>, Error> {
        let live = self.get_mut(stamp.token)?;
        live.material = None;
        let prior = live.layers.take();
        live.check_layers(stamp, context, host)?;
        let mut panel = match prior {
            Some((issued, panel)) if issued == stamp => panel,
            _ => flat::Inspector::new(&live.session).map_err(Error::Layers)?,
        };
        if panel.refresh(context).map_err(Error::Layers)?.model_unsupported() {
            return Err(Error::Layers(flat::Disabled::ModelRequiresScope));
        }
        live.verify(stamp)?;
        let snapshot = panel.shared_snapshot().ok_or(Error::Layers(flat::Disabled::Stale))?;
        live.layers = Some((stamp, panel));
        Ok(snapshot)
    }

    /// Consume the inspector even on refusal. Its own execute method
    /// checks the sealed request key and rereads live core state before
    /// making exactly one call. Always publish a new view before another edit.
    pub(crate) fn layer_action(
        &mut self,
        stamp: Stamp,
        request: flat::Request,
        context: flat::Context,
        host: HostWork,
    ) -> Result<(Stamp, flat::Outcome), Error> {
        let live = self.get_mut(stamp.token)?;
        live.material = None;
        let prior = live.layers.take();
        live.check_layers(stamp, context, host)?;
        let Some((issued, mut panel)) = prior else {
            return Err(Error::Layers(flat::Disabled::Stale));
        };
        issued.verify(stamp)?;
        let next = live.next_sequence()?;
        let outcome = panel.execute(request, context);
        // Even a non-pixel change such as changing the current row
        // invalidates approvals. No parallel UI history step.
        if outcome == flat::Outcome::Applied {
            live.advance_sequence(next);
        }
        Ok((live.stamp(), outcome))
    }

    pub fn submit(&mut self, token: SessionToken, request: Request) -> Result<(), Refused> {
        let live = match self.get_mut(token) {
            Ok(live) => live,
            Err(reason) => return Err(Refused { reason, request }),
        };
        if live.phase == Phase::Active
            && matches!(&request, Request::Contact(crate::input_bridge::Command::Down { .. }))
            && !live.session.canvas_made()
        {
            return Err(Refused { reason: Reject::Busy, request });
        }
        live.owner.submit(token, request)?;
        // A tick or cancelled gesture can leave the edit count unchanged.
        live.layers = None;
        live.invalidate_study();
        Ok(())
    }

    pub fn advance(&mut self, token: SessionToken) -> Result<Progress, Reject> {
        let live = self.get_mut(token)?;
        if live.phase != Phase::Active || live.owner.queued().0 == 0 {
            return live.owner.advance(token);
        }
        // Retire even an unopened study request after execution of a tick
        // or hover that left revision and document edits unchanged. Check
        // capacity before the dispatcher can perform any work.
        let next = live.sequence.checked_add(1).ok_or(Reject::Exhausted)?;
        let progress = live.owner.advance(token)?;
        if progress == Progress::Executed {
            live.advance_sequence(next);
        }
        Ok(progress)
    }

    pub fn deadline(&self, token: SessionToken) -> Result<Option<f64>, Reject> {
        self.get(token)?.owner.deadline(token)
    }

    pub fn bind_actions<H: AppActionHost>(&self, token: SessionToken, host: H) -> Result<AppActionSink<H>, Reject> {
        let live = self.get(token)?;
        if live.phase == Phase::Reviewing {
            return Err(Reject::Transition);
        }
        Ok(AppActionSink::new(&live.session, host))
    }

    pub fn drain<H: AppActionHost>(
        &mut self,
        token: SessionToken,
        sink: &mut AppActionSink<H>,
        budget: usize,
    ) -> Result<Drain, Reject> {
        drain_actions(&mut self.get_mut(token)?.owner, token, sink, budget)
    }

    /// Menu/keyboard history only. Returned touch actions are handled by the
    /// bound host on their own batch, never by recursively entering here.
    pub fn history(&mut self, stamp: Stamp, action: History) -> Result<HistoryRequest, Error> {
        self.history_with_host(stamp, action, || None)
    }

    /// A direct session may have no installed action host. Preserve core
    /// editor routing and recheck an installed host after blocking reads.
    pub(crate) fn history_with_host(
        &mut self,
        stamp: Stamp,
        action: History,
        mut work: impl FnMut() -> Option<HostWork>,
    ) -> Result<HistoryRequest, Error> {
        let initial = work();
        if initial == Some(HostWork::Outstanding) {
            return Err(Error::Busy);
        }
        let live = self.get_mut(stamp.token)?;
        live.verify(stamp)?;
        if live.phase != Phase::Active {
            return Err(Reject::Transition.into());
        }
        let info = live.session.info();
        let busy = live.busy(info.error);
        if busy.input_busy() || !busy.export_stage.is_empty() || busy.canvas_error.is_some() {
            return Err(Error::Busy);
        }
        let next = live.next_sequence()?;
        if work() != initial {
            return Err(Error::Busy);
        }
        let name = match action {
            History::Undo if info.can_undo => live.session.undo(),
            History::Redo if info.can_redo => live.session.redo(),
            _ => return Err(Error::HistoryUnavailable),
        };
        live.advance_sequence(next);
        Ok(HistoryRequest { before: stamp, action, name, after: live.stamp() })
    }

    /// A cancellation performs no write, allocation of a destination or close.
    /// In review, pass the returned saved stamp to commit with OnlyIfClean.
    pub fn save(&mut self, stamp: Stamp, target: Save, host: HostWork) -> Result<SaveResult, Error> {
        let live = self.get(stamp.token)?;
        live.verify(stamp)?;
        let destination = match target {
            Save::Cancel => return Ok(SaveResult::Cancelled),
            Save::As(destination) => Some(destination),
            Save::Current => None,
        };
        if live.phase == Phase::Draining {
            return Err(Reject::Transition.into());
        }
        live.busy(live.session.info().error).check_handoff(host)?;
        let next = live.next_sequence()?;
        let result = self.gallery.publish(live, stamp, destination);
        let live = self.get_mut(stamp.token)?;
        // Even a failed write may have published bytes. Never replay a dialog.
        live.advance_sequence(next);
        let binding = result?;
        let directory = binding.directory();
        if live.source.as_ref().is_some_and(|s| Arc::ptr_eq(&s.lease, &binding.lease)) {
            live.source = Some(binding.clone());
        }
        live.binding = Some(binding);
        Ok(SaveResult::Saved { directory, stamp: Stamp { sequence: next, ..stamp } })
    }

    /// Save an explicitly chosen compatible copy. None is picker cancellation.
    /// On success the caller may offer this file for later revalidation.
    /// No package action can discharge the native Gallery dirty gate.
    pub fn save_package(
        &mut self,
        stamp: Stamp,
        choice: Option<PackageCopy>,
        host: HostWork,
    ) -> Result<Option<PackageReceipt>, Error> {
        let live = self.get(stamp.token)?;
        live.verify(stamp)?;
        let Some(copy) = choice else { return Ok(None) };
        if live.phase == Phase::Draining {
            return Err(Reject::Transition.into());
        }
        live.busy(live.session.info().error).check_handoff(host)?;
        if !copy.material_copy_confirmed && live.session.has_private_oil_material_for_export() {
            return Err(Error::MaterialConfirmationRequired);
        }
        if !live.session.canvas_made() {
            return Err(Error::CanvasNotReady);
        }
        let (path, exists) = match copy.target {
            PackageTarget::Create(path) => (path, false),
            PackageTarget::ReplaceConfirmed(path) => (path, true),
        };
        let file = package_path(&path, Path::new(&self.gallery.store.root()), exists)?;
        let live = self.get_mut(stamp.token)?;
        live.verify(stamp)?;
        live.advance_sequence(live.next_sequence()?);
        live.session.export_package(file.clone(), copy.seed, copy.time_lapse)?;
        let after = live.stamp();
        if after.edits != stamp.edits || after.recovery != stamp.recovery {
            return Err(Error::Unconfirmed(file));
        }
        Ok(Some(PackageReceipt { path, stamp: after }))
    }

    /// Stop admission immediately. Continue bounded advance/drain on this
    /// token, poll deferred input when due, then ask for a fresh review.
    pub fn begin_retirement(&mut self, token: SessionToken) -> Result<(), Reject> {
        let live = self.get_mut(token)?;
        live.owner.begin_cancel(token, AfterCancel::Detach)?;
        live.layers = None;
        live.invalidate_study();
        live.phase = Phase::Draining;
        Ok(())
    }

    pub fn poll_cancel(&mut self, token: SessionToken, now_ms: f64) -> Result<Progress, Reject> {
        self.get_mut(token)?.owner.poll_cancel(token, now_ms)
    }

    /// No destructive permission is carried across the drain. This may have
    /// kept a final stroke. The post-drain stamp is the only close authority.
    pub fn finish_retirement(&mut self, token: SessionToken) -> Result<Stamp, Error> {
        let live = self.get_mut(token)?;
        if live.phase != Phase::Draining {
            return Err(Reject::Transition.into());
        }
        match live.owner.finish_cancel(token)? {
            Transition::Detached(old) if Arc::ptr_eq(&old, &live.session) => {
                live.phase = Phase::Reviewing;
                Ok(live.stamp())
            }
            _ => Err(Reject::Faulted.into()),
        }
    }

    /// A cancelled close keeps this exact Arc and its editor/history. A fresh
    /// input owner ensures that an old pointer or timer cannot reach it.
    pub fn resume(&mut self, token: SessionToken) -> Result<SessionToken, Error> {
        let (requests, weight) = self.gallery.limits;
        let live = self.get_mut(token)?;
        if live.phase != Phase::Reviewing {
            return Err(Reject::Transition.into());
        }
        let (owner, next) = CanvasInputOwner::new(Arc::clone(&live.session), requests, weight)?;
        live.owner = owner;
        live.invalidate_study();
        live.wand = wand::Binding::new(next, &live.session);
        live.token = next;
        live.phase = Phase::Active;
        Ok(next)
    }

    /// Prepare the entire replacement first. On any refusal the old session
    /// remains in review, with its own lease, and can be resumed.
    pub fn commit(
        &mut self,
        stamp: Stamp,
        leave: Leave,
        next: Next,
        host: HostWork,
    ) -> Result<Option<SessionToken>, Error> {
        self.commit_checked(stamp, leave, next, host, None, || Ok(()))
    }

    // The staged owner may take time to open. Recheck the original authority
    // after the old document's final blocking reads, before disposing of it.
    pub(crate) fn commit_checked(
        &mut self,
        stamp: Stamp,
        leave: Leave,
        next: Next,
        host: HostWork,
        original: Option<&Weak<CanvasSession>>,
        mut check: impl FnMut() -> Result<(), Error>,
    ) -> Result<Option<SessionToken>, Error> {
        let live = self.get(stamp.token)?;
        live.check_leave(stamp, &self.gallery.store, host, leave)?;
        if original.is_some_and(|source| !source.ptr_eq(&Arc::downgrade(&live.session))) {
            return Err(Error::StaleReview);
        }
        check()?;
        let replacement = match next {
            Next::Close => None,
            Next::Replace(start) => Some(self.gallery.prepare(start)?),
            Next::Reopen => Some(self.gallery.reopen(live.binding.as_ref().ok_or(Error::DestinationRequired)?)?),
        };
        live.check_leave(stamp, &self.gallery.store, host, leave)?;
        check()?;
        live.session.stop_autosave();
        live.session.detach_window();
        live.session.release_canvas();
        self.live = replacement;
        Ok(self.token())
    }
}

impl clipboard::Owner for DocumentSession {
    fn inspect_clipboard(&self, inspection: clipboard::Inspection) -> Result<clipboard::Witness, ClipboardError> {
        let (live, now) = self.clipboard_context(inspection.stamp())?;
        inspection.read(&live.session, &now)
    }

    fn apply_clipboard(&mut self, operator: clipboard::Operator) -> clipboard::Receipt {
        let stamp = operator.stamp();
        let now = match self.clipboard_context(stamp) {
            Ok((_, now)) => now,
            Err(error) => return operator.reject(error),
        };
        let Ok(live) = self.get_mut(stamp.token) else {
            return operator.reject(ClipboardError::Stale);
        };
        let Ok(next) = live.next_sequence() else {
            return operator.reject(ClipboardError::Stale);
        };
        // run checks the original weak identity, target and revocations.
        // Even a failed insertion may have changed the document. Preserve
        // the receipt so the worker can report the attempt without retry.
        let receipt = operator.run(&live.session, &now);
        if receipt.attempted_paste() {
            live.layers = None;
            live.advance_sequence(next);
        }
        receipt
    }
}

#[cfg(test)]
#[path = "document_session/tests.rs"]
mod tests;
