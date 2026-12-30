//! Bounded, single-consumer bridge for a Studio entity. Construct the non-Send
//! document owner, action sink and any render adapter on the final thread.
//! See DOCUMENT-WORKER.md for the close protocol and receipt obligations.

use std::{
    convert::Infallible,
    io,
    path::PathBuf,
    sync::{Arc, Weak},
};

use menrva_core::{ArtworkStore, CanvasSession};

use crate::{
    app_actions::{AppActionHost, AppActionSink, Blocked, DirectCoreOnly, Drain},
    dispatch::{Progress, Refused, Reject, Request, SessionToken},
    document_session::{
        DeselectOutcome, DeselectReceipt, DocumentSession, Error, History, HistoryRequest, HostWork, Leave,
        ModelLayerReceipt, Next, PackageCopy, PackageReceipt, Save, SaveResult, Snapshot, Stamp, Start,
        ViewStudyOutcome, ViewStudyReceipt, ViewStudyRequest,
    },
    layers_panel as flat, model_layers_panel as model, paint_study_worker as study,
    selection_tool_focus::worker as wand,
    selection_tool_view as selection,
};

#[cfg(feature = "native-viewport")]
use crate::native_viewport::{BindingWitness, NativeViewport, ViewError};
use queue::{Link, Mode};
pub use queue::{Outcome, Refusal};

pub type Ticket = queue::Ticket<Option<SessionToken>>;
pub type Reply<J, D> = queue::Reply<Option<SessionToken>, Command<J>, Result<Event<J, D>, Error>>;

pub struct Config {
    pub store: Arc<ArtworkStore>,
    pub locks: PathBuf,
    /// In-flight commands including unpolled replies, 1..=256. One additional
    /// place is reserved for the retirement barrier.
    pub capacity: usize,
    pub request_limit: usize,
    pub weight_limit: usize,
}

/// The factory can construct a non-Send host. One instance per artwork, kept
/// across cancelled closes and discarded only after a successful commit.
/// Never capture a GPUI entity. Use the supplied session only for rendering.
pub trait WorkerHost: AppActionHost {
    type Job: Send + 'static;
    type Delivery: Send + 'static;

    /// Return the real terminal result, including a producer failure. A job
    /// returned unstarted by the queue or by FrameRefused must be cancelled
    /// by its submitter instead.
    fn frame(&mut self, token: SessionToken, session: &Arc<CanvasSession>, job: Self::Job) -> Self::Delivery;

    /// Independent of the UI's own handoff declaration. Block while any
    /// worker-owned effect or render operation can still use this artwork.
    fn work(&self) -> HostWork;

    /// Only the owner of the current SelectTouch policy may opt in. Check
    /// both token and canvas. Neither ToolKind nor a visible panel qualifies.
    fn selection_mode(&self, _token: SessionToken, _session: &CanvasSession) -> selection::Mode {
        selection::Mode::Unknown
    }

    /// Only the lifecycle owner for this exact token and canvas may attest
    /// that Continue Fill, guide edits, feather and plugin work have settled.
    /// Generic work() and touch quiescence cannot establish this.
    fn deselect_lifecycle(&self, _token: SessionToken, _session: &CanvasSession) -> HostWork {
        HostWork::Outstanding
    }
}

/// A headless owner cannot accept render jobs. This synchronous host has no
/// deferred work of its own. It refuses all non-direct touch actions.
impl WorkerHost for DirectCoreOnly {
    type Job = Infallible;
    type Delivery = Infallible;

    fn frame(&mut self, _: SessionToken, _: &Arc<CanvasSession>, job: Infallible) -> Infallible {
        match job {}
    }

    fn work(&self) -> HostWork {
        HostWork::Settled
    }
}

/// UI-local proof of a successful viewport bind. Keep this only while both
/// the native viewport and the action host are attached. Drop on detach.
#[must_use]
pub struct PaintStage {
    token: SessionToken,
    source: Weak<CanvasSession>,
    lifetime: Arc<()>,
    #[cfg(feature = "native-viewport")]
    binding: std::sync::OnceLock<BindingWitness>,
}

/// Captured alongside one client request. A queued study cannot prolong
/// either the window lease or the underlying session.
pub struct PaintPermit {
    source: Weak<CanvasSession>,
    work: HostWork,
    origin: PublicationOrigin,
}

#[derive(Clone)]
struct PublicationOrigin {
    token: SessionToken,
    lifetime: Weak<()>,
    #[cfg(feature = "native-viewport")]
    witness: Option<BindingWitness>,
}

impl PublicationOrigin {
    fn live(&self, token: SessionToken) -> bool {
        if token != self.token || self.lifetime.strong_count() == 0 {
            return false;
        }
        #[cfg(feature = "native-viewport")]
        {
            self.witness.as_ref().is_some_and(|original| original.live(token))
        }
        #[cfg(not(feature = "native-viewport"))]
        {
            false
        }
    }
}

#[cfg(feature = "native-viewport")]
fn take_publication(
    issued: &mut Option<(Ticket, PublicationOrigin)>,
    ticket: Ticket,
    token: SessionToken,
    stage: &Arc<()>,
) -> Option<BindingWitness> {
    let (_, origin) = issued.take_if(|(original, _)| *original == ticket)?;
    if !origin.live(token) || !origin.lifetime.ptr_eq(&Arc::downgrade(stage)) {
        return None;
    }
    origin.witness
}

impl PaintPermit {
    pub(crate) fn current_for(&self, token: SessionToken, session: &Arc<CanvasSession>) -> bool {
        std::ptr::eq(self.source.as_ptr(), Arc::as_ptr(session))
            && self.work == HostWork::Settled
            && self.origin.live(token)
    }

    pub(crate) fn same_stage(&self, other: &Self) -> bool {
        self.origin.lifetime.ptr_eq(&other.origin.lifetime) && self.source.ptr_eq(&other.source)
    }

    pub(crate) fn check(&self, token: SessionToken, host: Option<HostWork>) -> Result<(), Reject> {
        paint_gate(self.origin.live(token), &self.origin.lifetime, self.work, host)
    }
}

impl PaintStage {
    /// Borrow the real bind receipt before the UI consumes its binding.
    /// A failed device check can leave canvas_made() true without a stage.
    #[cfg(feature = "native-viewport")]
    pub fn bound<D>(receipt: &crate::viewport_runtime::native::Receipt<D>) -> Option<Self> {
        let crate::viewport_runtime::native::Receipt::Bound { token, session, .. } = receipt else {
            return None;
        };
        Some(Self {
            token: *token,
            source: session.clone(),
            lifetime: Arc::new(()),
            binding: std::sync::OnceLock::new(),
        })
    }

    /// A dismissed close can reuse its original bound viewport. Consume the
    /// old lease even on failure. A restored binding gets its own bound().
    pub fn resumed(self, previous: SessionToken, next: SessionToken, source: &Weak<CanvasSession>) -> Option<Self> {
        if self.token != previous || previous == next || !self.source.ptr_eq(source) {
            return None;
        }
        Some(Self {
            token: next,
            source: self.source,
            lifetime: Arc::new(()),
            #[cfg(feature = "native-viewport")]
            binding: std::sync::OnceLock::new(),
        })
    }

    /// After the viewport and action owner attach, use this in place of
    /// view.publication_binding. Return the original for the UI and retain
    /// its weak twin for permits. A rebind cannot revive an old stage.
    #[cfg(feature = "native-viewport")]
    pub fn publication_binding(&self, view: &mut NativeViewport) -> Result<BindingWitness, ViewError> {
        if let Some(original) = self.binding.get() {
            if !view.accepts_publication(self.token, original)? {
                return Err(ViewError::Detached);
            }
            return Ok(original.clone());
        }
        let witness = view.publication_binding(self.token, &self.source)?;
        self.binding.set(witness.clone()).map_err(|_| ViewError::Detached)?;
        Ok(witness)
    }

    /// An unmounted stage issues no usable permit. Establish its original
    /// publication_binding once before sending any inspector request.
    pub fn permit(&self, work: HostWork) -> PaintPermit {
        PaintPermit {
            source: self.source.clone(),
            work,
            origin: PublicationOrigin {
                token: self.token,
                lifetime: Arc::downgrade(&self.lifetime),
                #[cfg(feature = "native-viewport")]
                witness: self.binding.get().cloned(),
            },
        }
    }
}

fn paint_gate(current: bool, lifetime: &Weak<()>, ui: HostWork, host: Option<HostWork>) -> Result<(), Reject> {
    if !current || lifetime.strong_count() == 0 {
        return Err(Reject::Stale);
    }
    let work = host.ok_or(Reject::Detached)?;
    if ui != HostWork::Settled || work != HostWork::Settled {
        return Err(Reject::Busy);
    }
    Ok(())
}

#[test]
fn paint_requires_a_live_stage_and_both_settled_hosts() {
    use HostWork::{Outstanding, Settled};
    let lease = Arc::new(());
    let permit = Arc::downgrade(&lease);
    assert_eq!(paint_gate(true, &permit, Settled, None), Err(Reject::Detached));
    for ui in [Outstanding, Settled] {
        for host in [Outstanding, Settled] {
            let expected = if ui == Settled && host == Settled { Ok(()) } else { Err(Reject::Busy) };
            assert_eq!(paint_gate(true, &permit, ui, Some(host)), expected);
            assert_eq!(paint_gate(false, &permit, ui, Some(host)), Err(Reject::Stale));
        }
    }
    drop(lease);
    assert_eq!(paint_gate(true, &permit, Settled, Some(Settled)), Err(Reject::Stale));
}

/// Forward only the real worker host's selection policy. The viewport lease
/// witnesses attachment, never selection mode or permission to write.
struct WandHost<'a, H> {
    host: &'a H,
    token: SessionToken,
    permit: &'a PaintPermit,
}

// select_hover_mark reports whether *any* SelectTouch is installed.
// It can veto an Automatic claim but never grant one.
fn checked_selection_mode(reported: selection::Mode, open: bool) -> selection::Mode {
    if reported == selection::Mode::Automatic && !open { selection::Mode::Unknown } else { reported }
}

#[test]
fn an_open_selection_is_insufficient_to_enable_automatic_options() {
    use selection::Mode::{Automatic, Closed, ContinueFill, OtherSelection, Unknown};
    assert_eq!(checked_selection_mode(Automatic, false), Unknown);
    assert_eq!(checked_selection_mode(Automatic, true), Automatic);
    for reported in [Unknown, OtherSelection, Closed, ContinueFill] {
        assert_eq!(checked_selection_mode(reported, true), reported);
        assert_eq!(checked_selection_mode(reported, false), reported);
    }
}

impl<H: WorkerHost> wand::Host for WandHost<'_, H> {
    fn mode(&self, owner: SessionToken, session: &CanvasSession) -> selection::Mode {
        if !self.permit.origin.live(owner) || !std::ptr::eq(self.permit.source.as_ptr(), session) {
            return selection::Mode::Unknown;
        }
        checked_selection_mode(self.host.selection_mode(owner, session), session.select_hover_mark())
    }

    fn work(&self) -> HostWork {
        if self.permit.check(self.token, Some(self.host.work())).is_ok() {
            HostWork::Settled
        } else {
            HostWork::Outstanding
        }
    }
}

fn wand_host<'a, H: WorkerHost>(
    sink: &'a mut Option<AppActionSink<H>>,
    token: SessionToken,
    permit: &'a PaintPermit,
) -> Result<WandHost<'a, H>, Reject> {
    let host = sink.as_mut().ok_or(Reject::Detached)?.host_mut();
    permit.check(token, Some(host.work()))?;
    Ok(WandHost { host, token, permit })
}

/// Consumed Gallery row, bound to the reviewing owner and the original
/// exclusive ticket. A cancelled command cannot be reticketed.
#[cfg(unix)]
pub struct GalleryReplacement {
    issued: Ticket,
    stamp: Stamp,
    row: crate::gallery_model::OpenRequest,
    work: HostWork,
}

pub enum Command<J> {
    Open(Start),
    /// Use submit_gallery_open for a clean document already in review.
    #[cfg(unix)]
    OpenReviewed(Arc<GalleryReplacement>),
    Snapshot,
    /// Context::Ready is supplied only after verifying UI work and editors.
    Layers(Stamp, flat::Context),
    /// For both commands, Settled must cover the original active model panel,
    /// including sliders, editors, plugin work, gestures and transitions.
    /// The only authorized calls are active material visibility and lock.
    ModelLayers(Stamp, PaintPermit),
    ModelLayerAction(Stamp, Box<model::Request>, PaintPermit),
    PaintStudy(Box<study::Request>, PaintPermit),
    /// Reviewed closed-tool selection.deselect. Neither a toggle nor a touch action.
    Deselect(Stamp, PaintPermit),
    SetViewStudy(Box<ViewStudyRequest>, PaintPermit),
    WandOptions(Stamp, PaintPermit),
    SetWandOptions(Box<selection::Accepted<Stamp>>, PaintPermit),
    LayerAction(Stamp, flat::Request, flat::Context),
    Input(Request),
    Advance,
    Deadline,
    Drain {
        budget: usize,
    },
    Frame(J),
    History(Stamp, History),
    Save(Stamp, Save, HostWork),
    SavePackage(Stamp, Option<Box<PackageCopy>>, HostWork),
    BeginRetirement,
    PollCancel {
        now_ms: f64,
    },
    FinishRetirement,
    Resume(Stamp),
    Commit(Stamp, Leave, Next, HostWork),
    Stop,
}

pub enum Event<J, D> {
    Opened(SessionToken),
    Snapshot(Box<Snapshot>),
    PaintStudy(Box<study::Reply>),
    Deselected(DeselectReceipt),
    ViewStudy(ViewStudyReceipt),
    WandOptions(selection::Observation<Stamp>),
    WandResult {
        terminal: wand::Terminal,
        after: Stamp,
    },
    Layers {
        stamp: Stamp,
        snapshot: Arc<flat::Snapshot>,
    },
    ModelLayers {
        stamp: Stamp,
        snapshot: Arc<model::Snapshot>,
    },
    ModelLayerAction(Box<ModelLayerReceipt>),
    LayerAction {
        stamp: Stamp,
        outcome: flat::Outcome,
    },
    /// Ok means accepted by the inner dispatcher, not executed.
    Input(Result<(), Refused>),
    Progress(Progress),
    Deadline(Option<f64>),
    Drained {
        drain: Drain,
        blocked: Option<Blocked>,
    },
    Frame(D),
    FrameRefused {
        reason: Reject,
        job: J,
    },
    History(HistoryRequest),
    Saved(SaveResult),
    Package(Option<PackageReceipt>),
    Draining,
    Reviewing(Stamp),
    Resumed {
        next: SessionToken,
        source: Weak<CanvasSession>,
    },
    Committed {
        stamp: Stamp,
        next: Option<SessionToken>,
    },
    Stopped,
}

struct Owner<H> {
    doc: Option<DocumentSession>,
    sink: Option<AppActionSink<H>>,
    retiring: Option<Weak<CanvasSession>>,
}

impl<H: WorkerHost> Owner<H> {
    fn current(&self) -> Option<SessionToken> {
        self.doc.as_ref().and_then(DocumentSession::token)
    }

    fn execute(
        &mut self,
        config: &Config,
        host: &mut impl FnMut() -> H,
        command: Command<H::Job>,
    ) -> Result<Event<H::Job, H::Delivery>, Error> {
        let token = self.current();
        let mut handoff = |declaration| {
            if self.sink.as_mut().is_some_and(|s| s.host_mut().work() == HostWork::Outstanding) {
                HostWork::Outstanding
            } else {
                declaration
            }
        };
        let attached = || token.ok_or(Reject::Detached);
        let doc = self.doc.as_mut();
        match command {
            Command::Open(start) => {
                if token.is_some() {
                    return Err(Error::Busy);
                }
                let doc = DocumentSession::new(
                    Arc::clone(&config.store),
                    config.locks.clone(),
                    config.request_limit,
                    config.weight_limit,
                    start,
                )?;
                let token = doc.token().ok_or(Reject::Detached)?;
                self.doc = Some(doc);
                Ok(Event::Opened(token))
            }
            #[cfg(unix)]
            Command::OpenReviewed(open) => {
                let doc = doc.ok_or(Reject::Detached)?;
                let original = self.retiring.as_ref().ok_or(Reject::Transition)?;
                let work = handoff(open.work);
                if work != HostWork::Settled {
                    return Err(Error::Busy);
                }
                // All filesystem checks and the one-shot native open belong
                // to this worker's store. Keep the pinned row, never a path.
                let start = Start::reviewed(&config.store, || open.row.reviewed_path())?;
                let stamp = open.stamp;
                let next =
                    doc.commit_checked(stamp, Leave::OnlyIfClean, Next::Replace(start), work, Some(original), || {
                        open.row.reviewed_path().ok_or(Error::LocationChanged)?;
                        if handoff(work) != HostWork::Settled {
                            return Err(Error::Busy);
                        }
                        Ok(())
                    })?;
                self.retiring = None;
                self.sink = None;
                Ok(Event::Committed { stamp, next })
            }
            Command::Stop if token.is_none() => Ok(Event::Stopped),
            Command::Stop => Err(Error::Busy),
            Command::Input(request) => {
                let result = match (doc, token) {
                    (Some(doc), Some(t)) => doc.submit(t, request),
                    _ => Err(Refused { reason: Reject::Detached, request }),
                };
                Ok(Event::Input(result))
            }
            Command::Frame(job) => {
                let sink_slot = &mut self.sink;
                let render = move || {
                    let t = attached()?;
                    let doc = doc.ok_or(Reject::Detached)?;
                    let session = doc.frame_source(t)?.upgrade().ok_or(Reject::Detached)?;
                    let sink = bind(sink_slot, doc, t, host)?;
                    Ok((t, session, sink))
                };
                match render() {
                    Ok((t, session, sink)) => Ok(Event::Frame(sink.host_mut().frame(t, &session, job))),
                    Err(reason) => Ok(Event::FrameRefused { reason, job }),
                }
            }
            Command::Snapshot => Ok(Event::Snapshot(Box::new(doc.ok_or(Reject::Detached)?.snapshot(attached()?)?))),
            Command::ModelLayers(stamp, permit) => {
                attached()?;
                let host = self.sink.as_mut().ok_or(Reject::Detached)?.host_mut();
                let snapshot = doc.ok_or(Reject::Detached)?.model_layers(stamp, permit, || host.work())?;
                Ok(Event::ModelLayers { stamp, snapshot })
            }
            Command::ModelLayerAction(stamp, request, permit) => {
                attached()?;
                let host = self.sink.as_mut().ok_or(Reject::Detached)?.host_mut();
                let receipt =
                    doc.ok_or(Reject::Detached)?.model_layer_action(stamp, *request, &permit, || host.work())?;
                Ok(Event::ModelLayerAction(Box::new(receipt)))
            }
            Command::SetViewStudy(request, permit) => {
                let token = attached()?;
                let host = self.sink.as_mut().ok_or(Reject::Detached)?.host_mut();
                let receipt = doc.ok_or(Reject::Detached)?.set_view_study(*request, &permit.source, || {
                    permit.check(token, Some(host.work()))?;
                    Ok(permit.work)
                })?;
                Ok(Event::ViewStudy(receipt))
            }
            Command::Deselect(stamp, permit) => {
                let token = attached()?;
                let host = self.sink.as_mut().ok_or(Reject::Detached)?.host_mut();
                let receipt = doc.ok_or(Reject::Detached)?.deselect(stamp, &permit.source, |session| {
                    let lifecycle = host.deselect_lifecycle(token, session);
                    let mode = host.selection_mode(token, session);
                    permit.check(token, Some(host.work()))?;
                    Ok((lifecycle, mode))
                })?;
                Ok(Event::Deselected(receipt))
            }
            Command::WandOptions(stamp, permit) => {
                let host = wand_host(&mut self.sink, attached()?, &permit)?;
                let observed = doc.ok_or(Reject::Detached)?.wand_options(stamp, &permit.source, &host)?;
                Ok(Event::WandOptions(observed))
            }
            Command::SetWandOptions(accepted, permit) => {
                let host = wand_host(&mut self.sink, attached()?, &permit)?;
                let (terminal, after) =
                    doc.ok_or(Reject::Detached)?.set_wand_options(*accepted, &permit.source, &host)?;
                Ok(Event::WandResult { terminal, after })
            }
            Command::PaintStudy(request, permit) => {
                let token = attached()?;
                let host = self.sink.as_mut().map(|sink| sink.host_mut().work());
                permit.check(token, host)?;
                let doc = doc.ok_or(Reject::Detached)?;
                let reply = doc.paint_study(token, &permit.source, *request, permit.work)?;
                // A read can complete while the UI drops the mounted pair.
                let host = self.sink.as_mut().map(|sink| sink.host_mut().work());
                permit.check(token, host)?;
                Ok(Event::PaintStudy(reply))
            }
            Command::Layers(stamp, context) => {
                let snapshot =
                    doc.ok_or(Reject::Detached)?.layer_snapshot(stamp, context, handoff(HostWork::Settled))?;
                Ok(Event::Layers { stamp, snapshot })
            }
            Command::LayerAction(stamp, request, context) => {
                let (stamp, outcome) =
                    doc.ok_or(Reject::Detached)?.layer_action(stamp, request, context, handoff(HostWork::Settled))?;
                Ok(Event::LayerAction { stamp, outcome })
            }
            Command::Advance => Ok(Event::Progress(doc.ok_or(Reject::Detached)?.advance(attached()?)?)),
            Command::Deadline => Ok(Event::Deadline(doc.ok_or(Reject::Detached)?.deadline(attached()?)?)),
            Command::Drain { budget } => {
                let token = attached()?;
                let doc = doc.ok_or(Reject::Detached)?;
                let sink = bind(&mut self.sink, doc, token, host)?;
                let drain = doc.drain(token, sink, budget)?;
                Ok(Event::Drained { drain, blocked: sink.blocked() })
            }
            Command::History(stamp, action) => {
                let doc = doc.ok_or(Reject::Detached)?;
                let work = || self.sink.as_mut().map(|sink| sink.host_mut().work());
                Ok(Event::History(doc.history_with_host(stamp, action, work)?))
            }
            Command::Save(stamp, target, work) => {
                Ok(Event::Saved(doc.ok_or(Reject::Detached)?.save(stamp, target, handoff(work))?))
            }
            Command::SavePackage(stamp, choice, work) => Ok(Event::Package(
                doc.ok_or(Reject::Detached)?.save_package(stamp, choice.map(|v| *v), handoff(work))?,
            )),
            Command::BeginRetirement => {
                let token = attached()?;
                let doc = doc.ok_or(Reject::Detached)?;
                let identity = doc.frame_source(token)?;
                doc.begin_retirement(token)?;
                self.retiring = Some(identity);
                Ok(Event::Draining)
            }
            Command::PollCancel { now_ms } => {
                Ok(Event::Progress(doc.ok_or(Reject::Detached)?.poll_cancel(attached()?, now_ms)?))
            }
            Command::FinishRetirement => {
                Ok(Event::Reviewing(doc.ok_or(Reject::Detached)?.finish_retirement(attached()?)?))
            }
            Command::Resume(stamp) => {
                let doc = doc.ok_or(Reject::Detached)?;
                let source = self.retiring.as_ref().ok_or(Reject::Transition)?.clone();
                if doc.snapshot(attached()?)?.stamp != stamp {
                    return Err(Error::StaleReview);
                }
                let next = doc.resume(attached()?)?;
                self.retiring = None;
                Ok(Event::Resumed { next, source })
            }
            Command::Commit(stamp, leave, next, work) => {
                let next = doc.ok_or(Reject::Detached)?.commit(stamp, leave, next, handoff(work))?;
                self.retiring = None;
                self.sink = None;
                if next.is_none() {
                    self.doc = None;
                }
                Ok(Event::Committed { stamp, next })
            }
        }
    }
}

fn bind<'a, H: WorkerHost>(
    slot: &'a mut Option<AppActionSink<H>>,
    doc: &DocumentSession,
    token: SessionToken,
    build: &mut impl FnMut() -> H,
) -> Result<&'a mut AppActionSink<H>, Reject> {
    if slot.is_none() {
        *slot = Some(doc.bind_actions(token, build())?);
    }
    slot.as_mut().ok_or(Reject::Detached)
}

impl<J> Command<J> {
    fn publication_origin(&self) -> Option<&PublicationOrigin> {
        match self {
            Self::Deselect(_, permit)
            | Self::ModelLayers(_, permit)
            | Self::ModelLayerAction(_, _, permit)
            | Self::SetViewStudy(_, permit)
            | Self::PaintStudy(_, permit)
            | Self::WandOptions(_, permit)
            | Self::SetWandOptions(_, permit) => Some(&permit.origin),
            _ => None,
        }
    }
}

type Channel<J, D> = Link<Option<SessionToken>, Command<J>, (Result<Event<J, D>, Error>, Option<PublicationOrigin>)>;

/// Keep a single handle in the GPUI host. No blocking send, receive or
/// document call is required on the UI thread. Drop is abnormal abandonment.
#[must_use]
pub struct DocumentWorker<J, D> {
    link: Channel<J, D>,
    // Hold the original row through receipt delivery, even after a late cancel.
    #[cfg(unix)]
    opening: Option<Arc<GalleryReplacement>>,
    // Exclusive commands cannot overlap. Keep just their weak custody
    // through polling and one synchronous publication on the issuing UI.
    publication: Option<(Ticket, PublicationOrigin)>,
    #[cfg(feature = "native-viewport")]
    scene_review: Option<scene::Review>,
    #[cfg(feature = "native-viewport")]
    scene_draw: Option<(Ticket, Arc<()>)>,
}

#[cfg(all(unix, feature = "native-viewport"))]
impl<J: crate::viewport_runtime::native::Job> crate::viewport_runtime::native::Worker<J> {
    /// After validating the original Gallery mount, use the worker ticket
    /// captured with that selection and this connection's retired viewport.
    /// Poll the same worker through cancellation. Only a matching Committed
    /// receipt with a new token permits binding a replacement viewport.
    pub fn submit_gallery_open(
        &mut self,
        issued: Ticket,
        review: &Snapshot,
        row: crate::gallery_model::OpenRequest,
        retired: &crate::viewport_runtime::native::Retired,
    ) -> Result<(), Refusal> {
        self.admit_gallery_open(issued, review, row, retired.work(self))
    }
}

impl<J: Send + 'static, D: Send + 'static> DocumentWorker<J, D> {
    pub fn spawn<H: WorkerHost<Job = J, Delivery = D> + 'static>(
        config: Config,
        mut host: impl FnMut() -> H + Send + 'static,
    ) -> io::Result<Self> {
        if config.request_limit == 0 || config.weight_limit == 0 {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        let link = Link::launch(None, config.capacity, move || {
            let mut owner = Owner { doc: None, sink: None, retiring: None };
            move |_, command: Command<J>| {
                // Echo the worker's original weak renderer, never a new
                // witness acquired by the UI when it receives the event.
                let origin = command.publication_origin().cloned();
                let result = owner.execute(&config, &mut host, command);
                (owner.current(), (result, origin))
            }
        })?;
        Ok(Self {
            link,
            #[cfg(unix)]
            opening: None,
            publication: None,
            #[cfg(feature = "native-viewport")]
            scene_review: None,
            #[cfg(feature = "native-viewport")]
            scene_draw: None,
        })
    }

    /// Capture at ingress. Check generation() against the originating
    /// session. Do not stamp a delayed event with a replacement's ticket.
    pub fn ticket(&self) -> Ticket {
        self.link.ticket()
    }

    pub fn pending(&self) -> usize {
        self.link.pending()
    }

    #[cfg(all(unix, any(test, feature = "native-viewport")))]
    fn admit_gallery_open(
        &mut self,
        issued: Ticket,
        review: &Snapshot,
        row: crate::gallery_model::OpenRequest,
        work: HostWork,
    ) -> Result<(), Refusal> {
        if self.ticket() != issued || issued.generation() != Some(review.stamp.token()) {
            return Err(Refusal::Stale);
        }
        if review.phase != crate::document_session::Phase::Reviewing || review.dirty || work != HostWork::Settled {
            return Err(Refusal::Busy);
        }
        let open = Arc::new(GalleryReplacement { issued, stamp: review.stamp, row, work });
        self.submit(issued, Command::OpenReviewed(open)).map_err(|(why, _)| why)
    }

    pub fn submit(&mut self, ticket: Ticket, mut command: Command<J>) -> Result<(), (Refusal, Command<J>)> {
        if ticket != self.ticket() {
            return Err((Refusal::Stale, command));
        }
        let reviewed = match &command {
            #[cfg(unix)]
            Command::OpenReviewed(open) => {
                if open.issued != ticket {
                    return Err((Refusal::Stale, command));
                }
                Some(open.stamp)
            }
            Command::Deselect(stamp, _)
            | Command::History(stamp, _)
            | Command::Save(stamp, ..)
            | Command::SavePackage(stamp, ..)
            | Command::Resume(stamp)
            | Command::Commit(stamp, ..)
            | Command::Layers(stamp, _)
            | Command::LayerAction(stamp, ..)
            | Command::ModelLayers(stamp, _)
            | Command::ModelLayerAction(stamp, _, _) => Some(*stamp),
            Command::SetViewStudy(request, _) => Some(request.stamp),
            _ => None,
        };
        if reviewed.is_some_and(|stamp| ticket.generation() != Some(stamp.token())) {
            return Err((Refusal::Stale, command));
        }
        let attached = ticket.generation().is_some();
        let needs_document = !matches!(command, Command::Open(_) | Command::Stop);
        if attached != needs_document {
            return Err((Refusal::Busy, command));
        }
        let mode = match &mut command {
            Command::Input(input) => {
                // Mirror the dispatcher's contact cap before crossing threads.
                // A small batch may have been cut from a very large input log.
                match input {
                    Request::Reconcile(v) if v.len() <= 32 => v.shrink_to_fit(),
                    Request::Simultaneous(v) if v.len() <= 32 => v.shrink_to_fit(),
                    Request::Reconcile(_) | Request::Simultaneous(_) => return Err((Refusal::Invalid, command)),
                    _ => {}
                }
                Mode::Input
            }
            Command::Frame(_) => Mode::Frame,
            Command::BeginRetirement => Mode::Barrier,
            Command::Stop => Mode::Stop,
            #[cfg(unix)]
            Command::OpenReviewed(_) => Mode::Exclusive,
            Command::Open(_)
            | Command::Layers(..)
            | Command::ModelLayers(..)
            | Command::ModelLayerAction(..)
            | Command::PaintStudy(..)
            | Command::Deselect(..)
            | Command::SetViewStudy(..)
            | Command::WandOptions(..)
            | Command::SetWandOptions(..)
            | Command::LayerAction(..)
            | Command::History(..)
            | Command::Save(..)
            | Command::SavePackage(..)
            | Command::Resume(_)
            | Command::FinishRetirement
            | Command::Commit(..) => Mode::Exclusive,
            Command::Snapshot
            | Command::Advance
            | Command::Deadline
            | Command::Drain { .. }
            | Command::PollCancel { .. } => Mode::Ordinary,
        };
        if let Some(origin) = command.publication_origin()
            && !ticket.generation().is_some_and(|token| origin.live(token))
        {
            return Err((Refusal::Stale, command));
        }
        // Only an accepted command can supersede an unspent receipt.
        #[cfg(unix)]
        let opening = match &command {
            Command::OpenReviewed(open) => Some(Arc::clone(open)),
            _ => None,
        };
        self.link.submit(ticket, mode, command)?;
        #[cfg(unix)]
        {
            self.opening = opening;
        }
        #[cfg(feature = "native-viewport")]
        {
            self.scene_review = None;
            // Until the scene is acknowledged, only its immediately following frame
            // submission may keep the original setter turn alive.
            if mode != Mode::Frame || !self.scene_draw.as_ref().is_some_and(|(expected, _)| *expected == ticket) {
                self.scene_draw = None;
            }
        }
        self.publication = None;
        Ok(())
    }

    /// True wins the claim. Still poll for the returned command. A false
    /// result gives no permission to retry or discard a receipt.
    pub fn cancel(&self, ticket: Ticket) -> bool {
        self.link.cancel(ticket)
    }

    pub fn poll(&mut self) -> Result<Option<Reply<J, D>>, Refusal> {
        let Some(queue::Reply { ticket, current, outcome }) = self.link.poll().inspect_err(|_| {
            self.publication = None;
            #[cfg(feature = "native-viewport")]
            {
                self.scene_review = None;
                self.scene_draw = None;
            }
        })?
        else {
            return Ok(None);
        };
        let outcome = match outcome {
            Outcome::Returned(reason, command) => Outcome::Returned(reason, command),
            Outcome::Ran((mut result, origin)) => {
                if let (Ok(event), Some(origin)) = (&mut result, origin) {
                    // The queue sealed this exclusive turn until poll. Recheck
                    // the generation even if the event sat unread after work.
                    if current.is_some_and(|token| origin.live(token)) {
                        #[cfg(feature = "native-viewport")]
                        {
                            self.scene_review = scene::Review::capture(ticket, event);
                        }
                        self.publication = Some((ticket, origin));
                    } else {
                        match event {
                            Event::PaintStudy(_) | Event::WandOptions(_) | Event::ModelLayers { .. } => {
                                result = Err(Reject::Stale.into())
                            }
                            Event::ModelLayerAction(receipt) => {
                                if receipt.outcome == model::Outcome::Applied {
                                    receipt.confirmed = None;
                                    receipt.outcome = model::Outcome::Uncertain;
                                }
                            }
                            Event::ViewStudy(receipt) => {
                                receipt.outcome = ViewStudyOutcome::Unconfirmed;
                            }
                            Event::Deselected(receipt) => {
                                receipt.outcome = DeselectOutcome::Unconfirmed;
                            }
                            Event::WandResult { terminal, .. } => {
                                // A setter which ran cannot become an unstarted refusal.
                                if matches!(terminal.outcome, wand::Outcome::OptionsConfirmed(_)) {
                                    terminal.outcome = wand::Outcome::Unconfirmed;
                                }
                            }
                            _ => return Err(Refusal::Protocol),
                        }
                    }
                }
                Outcome::Ran(result)
            }
        };
        #[cfg(feature = "native-viewport")]
        if self.scene_draw.as_ref().is_some_and(|(expected, _)| *expected == ticket)
            && !matches!(&outcome, Outcome::Ran(Ok(Event::Frame(_))))
        {
            self.scene_draw = None;
        }
        #[cfg(unix)]
        if let Some(open) = self.opening.take() {
            let old = Some(open.stamp.token());
            let valid = match &outcome {
                Outcome::Ran(Ok(Event::Committed { stamp, next: Some(next) })) => {
                    *stamp == open.stamp && current == Some(*next) && current != old
                }
                Outcome::Ran(Err(_)) => current == old,
                Outcome::Returned(_, Command::OpenReviewed(returned)) => current == old && Arc::ptr_eq(returned, &open),
                _ => false,
            };
            if ticket != open.issued || !valid {
                return Err(Refusal::Protocol);
            }
        }
        Ok(Some(Reply { ticket, current, outcome }))
    }

    /// Consume one matching exclusive receipt before any later submission.
    /// Call from the connected UI turn. Verify the active connection, focus
    /// and scene first, then redeem the study client inside publish. No other
    /// worker command can start while the synchronous callback borrows us.
    #[cfg(feature = "native-viewport")]
    pub fn publish_for_stage<R>(
        &mut self,
        ticket: Ticket,
        stage: &PaintStage,
        view: &mut NativeViewport,
        publish: impl FnOnce(&mut NativeViewport) -> R,
    ) -> Result<Option<R>, ViewError> {
        if self.pending() != 0 || self.ticket().generation() != Some(stage.token) {
            return Ok(None);
        }
        let Some(witness) = take_publication(&mut self.publication, ticket, stage.token, &stage.lifetime) else {
            return Ok(None);
        };
        if !view.accepts_publication(stage.token, &witness)? {
            return Ok(None);
        }
        Ok(Some(publish(view)))
    }

    pub fn try_join(&mut self) -> Result<bool, Refusal> {
        self.link.try_join()
    }
}

#[cfg(feature = "native-viewport")]
pub use scene::{StudyScene, ViewStudyFrame, ViewStudyReadback};

#[cfg(feature = "native-viewport")]
mod scene {
    use super::{
        DocumentWorker, Event, NativeViewport, PaintStage, PublicationOrigin, Stamp, Ticket, ViewError,
        ViewStudyOutcome,
    };
    use crate::{
        document_session::ViewStudyState,
        frame_publisher::{Captured, FrameTask, Reply},
        native_viewport::{SessionSource, SourceError},
        viewport::{FrameProducer, FrameRequest, FrameTicket, ReadyFrame},
    };
    use menrva_core::CanvasSession;
    use std::sync::{Arc, Weak};

    /// Captured on the owner reply path, before a consumer can change the receipt.
    pub(super) struct Review {
        issued: Ticket,
        stamp: Stamp,
        state: ViewStudyState,
        sequence: Weak<()>,
    }

    impl Review {
        pub(super) fn capture<J, D>(issued: Ticket, event: &Event<J, D>) -> Option<Self> {
            let Event::ViewStudy(receipt) = event else { return None };
            let ViewStudyOutcome::Requested(state) = receipt.outcome else { return None };
            if !state.can_observe_scene(receipt.target) || issued.generation() != Some(receipt.after.token()) {
                return None;
            }
            Some(Self { issued, stamp: receipt.after, state, sequence: receipt.scene_epoch.clone() })
        }
    }

    struct Claim {
        review: Review,
        origin: PublicationOrigin,
        source: Weak<CanvasSession>,
        turn: Weak<()>,
    }

    impl Claim {
        fn live(&self) -> bool {
            self.review.sequence.strong_count() != 0
                && self.turn.strong_count() != 0
                && self.origin.live(self.review.stamp.token())
        }

        fn observes(&self, session: &Arc<CanvasSession>) -> bool {
            let stamp = self.review.stamp;
            self.live()
                && self.source.ptr_eq(&Arc::downgrade(session))
                && session.canvas_made()
                && session.info().error.is_none()
                && ViewStudyState::read(session) == self.review.state
                && session.edits() == stamp.edits()
                && session.reopened_after_loss() == stamp.recovery()
                && self.live()
        }
    }

    /// The existing one-shot native frame task. Always drain run or cancel through the publisher.
    #[must_use]
    pub struct ViewStudyFrame {
        task: FrameTask<CanvasSession>,
        claim: Box<Claim>,
    }

    /// A successful source readback. This does not mean that GPUI accepted a scene.
    #[must_use]
    pub struct ViewStudyReadback {
        ticket: FrameTicket,
        claim: Box<Claim>,
    }

    /// Point-in-time GPUI paint acknowledgement only. No compositor or display guarantee.
    #[derive(Debug)]
    #[non_exhaustive]
    pub struct StudyScene {
        pub ticket: FrameTicket,
        pub stamp: Stamp,
        pub state: ViewStudyState,
    }

    impl<J: Send + 'static, D: Send + 'static> DocumentWorker<J, D> {
        /// Redeem the original exclusive setter receipt instead of publish_for_stage.
        /// The shell must have a free frame slot and submit the result as its next draw.
        pub fn begin_view_study_frame(
            &mut self,
            issued: Ticket,
            stage: &PaintStage,
            view: &mut NativeViewport,
        ) -> Result<Option<ViewStudyFrame>, ViewError> {
            let Some(review) = self.scene_review.take_if(|review| review.issued == issued) else { return Ok(None) };
            let Some((_, origin)) = self.publication.as_ref() else { return Ok(None) };
            let lease = Arc::new(());
            let claim = Box::new(Claim {
                review,
                origin: origin.clone(),
                source: stage.source.clone(),
                turn: Arc::downgrade(&lease),
            });
            if !claim.live() {
                return Ok(None);
            }
            let Some(task) = self
                .publish_for_stage(issued, stage, view, |viewport| {
                    viewport.request_redraw();
                    viewport.begin()
                })?
                .transpose()?
                .flatten()
            else {
                return Ok(None);
            };
            self.scene_draw = Some((self.ticket(), lease));
            Ok(Some(ViewStudyFrame { task, claim }))
        }
    }

    impl crate::viewport_runtime::native::Job for ViewStudyFrame {
        type Delivery = (Reply<SourceError>, Option<ViewStudyReadback>);

        fn run(self, source: &mut SessionSource) -> Self::Delivery {
            ViewStudyFrame::run(self, source)
        }

        fn cancel(self, reason: SourceError) -> Self::Delivery {
            (ViewStudyFrame::cancel(self, reason), None)
        }
    }

    impl ViewStudyFrame {
        pub fn ticket(&self) -> FrameTicket {
            self.task.ticket()
        }

        pub fn cancel(self, reason: SourceError) -> Reply<SourceError> {
            self.task.cancel(reason)
        }

        /// Keep the native terminal reply even if observation became stale.
        pub fn run(self, source: &mut SessionSource) -> (Reply<SourceError>, Option<ViewStudyReadback>) {
            let ticket = self.ticket();
            let mut observing = Observe { claim: &self.claim, source, matched: false };
            let reply = self.task.run(&mut observing);
            let proof = observing.matched.then_some(ViewStudyReadback { ticket, claim: self.claim });
            (reply, proof)
        }
    }

    struct Observe<'a> {
        claim: &'a Claim,
        source: &'a mut SessionSource,
        matched: bool,
    }

    impl FrameProducer<CanvasSession> for Observe<'_> {
        type Frame = Captured;
        type Error = SourceError;

        fn produce(&mut self, request: FrameRequest<CanvasSession>) -> Result<ReadyFrame<Captured>, SourceError> {
            let ticket = request.ticket();
            let session = Arc::clone(&request.session);
            let before = self.claim.observes(&session);
            // SessionSource itself validates session identity, draw count, device and target copy.
            let ready = self.source.produce(request)?;
            self.matched = before && ready.ticket == ticket && self.claim.observes(&session);
            Ok(ready)
        }
    }

    fn matches_paint(expected: FrameTicket, painted: FrameTicket, acknowledged: Option<FrameTicket>) -> bool {
        painted == expected && acknowledged == Some(expected)
    }

    #[test]
    fn study_scene_requires_the_exact_paint_and_acknowledgement() -> Result<(), String> {
        use crate::viewport::{Geometry, LogicalRect, TargetLimits, Viewport};
        let geometry = Geometry::new(
            LogicalRect { left: 0., top: 0., width: 12., height: 8. },
            1.,
            TargetLimits { max_edge: 12, max_bytes: 12 * 8 * 4 },
        )
        .map_err(|e| format!("{e:?}"))?;
        let mut view = Viewport::<(), ()>::new(crate::frame_publisher::REFERENCE).map_err(|e| format!("{e:?}"))?;
        view.attach(Some(Arc::new(()))).map_err(|e| format!("{e:?}"))?;
        view.set_geometry(Some(geometry)).map_err(|e| format!("{e:?}"))?;
        let mut next = || -> Result<FrameTicket, String> {
            view.request_redraw();
            let ticket = view.begin().map_err(|e| format!("{e:?}"))?.ok_or("no frame")?.ticket();
            assert_eq!(view.fail(ticket), crate::viewport::Completion::Failed);
            Ok(ticket)
        };
        // Only the identity predicate is under test. No paint or GPU work is simulated.
        let prior = next()?;
        let current = next()?;
        assert_ne!(prior, current);
        assert!(!matches_paint(current, prior, Some(prior)));
        assert!(!matches_paint(current, prior, Some(current)));
        assert!(!matches_paint(current, current, None));
        assert!(!matches_paint(current, current, Some(prior)));
        assert!(matches_paint(current, current, Some(current)));
        Ok(())
    }

    impl ViewStudyReadback {
        pub fn ticket(&self) -> FrameTicket {
            self.ticket
        }

        /// Keep this only for Completion::Accepted. Consume after successful NativeViewport::paint.
        pub fn acknowledge(
            self,
            painted: FrameTicket,
            stage: &PaintStage,
            view: &mut NativeViewport,
        ) -> Result<Option<StudyScene>, ViewError> {
            let Some(witness) = &self.claim.origin.witness else { return Ok(None) };
            if !matches_paint(self.ticket, painted, view.acknowledged())
                || !self.claim.origin.lifetime.ptr_eq(&Arc::downgrade(&stage.lifetime))
                || !self.claim.live()
                || !view.accepts_publication(stage.token, witness)?
                || !self.claim.live()
            {
                return Ok(None);
            }
            Ok(Some(StudyScene { ticket: self.ticket, stamp: self.claim.review.stamp, state: self.claim.review.state }))
        }
    }
}

// The transport has no access to canvas or toolkit APIs. The same implementation
// is exercised under controlled schedules without starting a GPU or a window.
mod queue {
    use std::{
        collections::VecDeque,
        io,
        sync::{
            Arc,
            atomic::{AtomicBool, Ordering},
            mpsc::{self, Receiver, SyncSender, TryRecvError, TrySendError},
        },
        thread::{self, JoinHandle, ThreadId},
    };

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Refusal {
        Stale,
        Full,
        Busy,
        Invalid,
        Cancelled,
        Stopped,
        Exhausted,
        /// No receipt. An in-progress effect may already have happened.
        Disconnected,
        Protocol,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub struct Ticket<G> {
        thread: ThreadId,
        serial: u64,
        generation: G,
    }

    impl<G: Copy> Ticket<G> {
        pub fn generation(self) -> G {
            self.generation
        }
    }

    /// Only Returned guarantees that the handler did not start. In particular
    /// an error inside Ran must never trigger automatic retry of a write.
    #[must_use]
    pub enum Outcome<C, R> {
        Returned(Refusal, C),
        Ran(R),
    }

    #[must_use]
    pub struct Reply<G, C, R> {
        pub ticket: Ticket<G>,
        pub current: G,
        pub outcome: Outcome<C, R>,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub(super) enum Mode {
        Ordinary,
        Frame,
        Input,
        Barrier,
        Exclusive,
        Stop,
    }

    impl Mode {
        fn seals(self) -> bool {
            matches!(self, Self::Barrier | Self::Exclusive | Self::Stop)
        }
    }

    struct Pending<G> {
        ticket: Ticket<G>,
        mode: Mode,
        unclaimed: Arc<AtomicBool>,
    }

    impl<G> Pending<G> {
        fn cancel(&self) -> bool {
            self.unclaimed.swap(false, Ordering::AcqRel)
        }
    }

    // A test can stop exactly one delivery before the normal claim, then
    // wait until its real reply is queued without consuming or copying it.
    #[cfg(test)]
    type Step = (Receiver<()>, SyncSender<()>);

    struct Message<G, C> {
        #[cfg(test)]
        step: Option<Step>,
        ticket: Ticket<G>,
        mode: Mode,
        unclaimed: Arc<AtomicBool>,
        command: C,
    }

    pub(super) struct Link<G, C, R> {
        #[cfg(test)]
        step: Option<Step>,
        tx: SyncSender<Message<G, C>>,
        rx: Receiver<Reply<G, C, R>>,
        thread: Option<JoinHandle<()>>,
        pending: VecDeque<Pending<G>>,
        limit: usize,
        next: Ticket<G>,
        terminal: Option<Refusal>,
    }

    impl<G: Copy + Eq + Send + 'static, C: Send + 'static, R: Send + 'static> Link<G, C, R> {
        pub fn launch<F: FnMut(G, C) -> (G, R) + 'static>(
            initial: G,
            limit: usize,
            factory: impl FnOnce() -> F + Send + 'static,
        ) -> io::Result<Self> {
            // One extra place in BOTH channels for retirement behind a full queue.
            if !(1..=256).contains(&limit) {
                return Err(io::Error::from(io::ErrorKind::InvalidInput));
            }
            let (tx, work) = mpsc::sync_channel::<Message<G, C>>(limit + 1);
            let (replies, rx) = mpsc::sync_channel(limit + 1);
            let thread = thread::Builder::new().name("menrva-document".into()).spawn(move || {
                let mut execute = factory();
                let mut current = initial;
                for Message {
                    ticket,
                    mode,
                    unclaimed,
                    command,
                    #[cfg(test)]
                    step,
                } in work
                {
                    #[cfg(test)]
                    let sent = if let Some((gate, sent)) = step {
                        if gate.recv_timeout(std::time::Duration::from_secs(15)).is_err() {
                            break;
                        }
                        Some(sent)
                    } else {
                        None
                    };
                    // Just one winner, before any side effect. A successful cancellation
                    // still occupies its credit until the UI receives the command back.
                    let outcome = if !unclaimed.swap(false, Ordering::AcqRel) {
                        Outcome::Returned(Refusal::Cancelled, command)
                    } else if current != ticket.generation {
                        Outcome::Returned(Refusal::Stale, command)
                    } else {
                        let (after, result) = execute(current, command);
                        current = after;
                        Outcome::Ran(result)
                    };
                    let stop = mode == Mode::Stop && matches!(outcome, Outcome::Ran(_));
                    if replies.send(Reply { ticket, current, outcome }).is_err() || stop {
                        break;
                    }
                    #[cfg(test)]
                    if let Some(sent) = sent {
                        let _ = sent.send(());
                    }
                }
            })?;
            let next = Ticket { thread: thread.thread().id(), serial: 0, generation: initial };
            Ok(Self {
                tx,
                rx,
                thread: Some(thread),
                pending: VecDeque::new(),
                limit,
                next,
                terminal: None,
                #[cfg(test)]
                step: None,
            })
        }

        #[cfg(test)]
        pub(super) fn hold_next(&mut self) -> impl FnOnce() -> Result<(), String> + use<G, C, R> {
            assert!(self.pending.is_empty() && self.step.is_none());
            let (release, gate) = mpsc::sync_channel(1);
            let (sent, unread) = mpsc::sync_channel(1);
            self.step = Some((gate, sent));
            move || {
                release.send(()).map_err(|e| e.to_string())?;
                unread.recv_timeout(std::time::Duration::from_secs(15)).map_err(|e| e.to_string())
            }
        }

        pub fn ticket(&self) -> Ticket<G> {
            self.next
        }

        pub fn pending(&self) -> usize {
            self.pending.len()
        }

        pub fn cancel(&self, ticket: Ticket<G>) -> bool {
            self.pending.iter().find(|p| p.ticket == ticket).is_some_and(Pending::cancel)
        }

        pub fn submit(&mut self, ticket: Ticket<G>, mode: Mode, command: C) -> Result<(), (Refusal, C)> {
            let check = || {
                if let Some(reason) = self.terminal {
                    return Err(reason);
                }
                if ticket != self.next {
                    return Err(Refusal::Stale);
                }
                if self.pending.back().is_some_and(|p| p.mode.seals())
                    || (matches!(mode, Mode::Exclusive | Mode::Stop) && !self.pending.is_empty())
                    || (matches!(mode, Mode::Frame | Mode::Input) && self.pending.iter().any(|p| p.mode == mode))
                {
                    return Err(Refusal::Busy);
                }
                if self.pending.len() >= self.limit && mode != Mode::Barrier {
                    return Err(Refusal::Full);
                }
                ticket.serial.checked_add(1).ok_or(Refusal::Exhausted)
            };
            let serial = match check() {
                Ok(serial) => serial,
                Err(reason) => return Err((reason, command)),
            };
            let unclaimed = Arc::new(AtomicBool::new(true));
            let msg = Message {
                ticket,
                mode,
                unclaimed: Arc::clone(&unclaimed),
                command,
                #[cfg(test)]
                step: self.step.take(),
            };
            match self.tx.try_send(msg) {
                Ok(()) => {
                    self.next.serial = serial;
                    self.pending.push_back(Pending { ticket, mode, unclaimed });
                    Ok(())
                }
                Err(TrySendError::Full(m)) => Err((Refusal::Full, m.command)),
                Err(TrySendError::Disconnected(m)) => {
                    // Earlier completed receipts may still be readable. Drain them
                    // before poll reports disconnect for the missing suffix.
                    Err((Refusal::Disconnected, m.command))
                }
            }
        }

        fn accept(&mut self, reply: &Reply<G, C, R>) -> Result<(), Refusal> {
            let Some(head) = self.pending.front().filter(|p| p.ticket == reply.ticket) else {
                return Err(Refusal::Protocol);
            };
            if self.next.generation != reply.ticket.generation
                || (reply.current != self.next.generation
                    && (head.mode != Mode::Exclusive || !matches!(reply.outcome, Outcome::Ran(_))))
            {
                return Err(Refusal::Protocol);
            }
            if head.mode == Mode::Stop && matches!(reply.outcome, Outcome::Ran(_)) {
                self.terminal = Some(Refusal::Stopped);
            }
            self.next.generation = reply.current;
            self.pending.pop_front();
            Ok(())
        }

        pub fn poll(&mut self) -> Result<Option<Reply<G, C, R>>, Refusal> {
            if let Some(reason) = self.terminal {
                return Err(reason);
            }
            match self.rx.try_recv() {
                Ok(reply) => {
                    self.accept(&reply).inspect_err(|reason| self.terminal = Some(*reason))?;
                    Ok(Some(reply))
                }
                Err(TryRecvError::Empty) => Ok(None),
                Err(TryRecvError::Disconnected) => {
                    self.terminal = Some(Refusal::Disconnected);
                    Err(Refusal::Disconnected)
                }
            }
        }

        pub fn try_join(&mut self) -> Result<bool, Refusal> {
            if self.terminal != Some(Refusal::Stopped) {
                return Err(self.terminal.unwrap_or(Refusal::Busy));
            }
            if self.thread.as_ref().is_some_and(|h| !h.is_finished()) {
                return Ok(false);
            }
            if let Some(handle) = self.thread.take()
                && handle.join().is_err()
            {
                self.terminal = Some(Refusal::Disconnected);
                return Err(Refusal::Disconnected);
            }
            Ok(true)
        }
    }

    impl<G, C, R> Drop for Link<G, C, R> {
        fn drop(&mut self) {
            // Abnormal channel loss is not an approved close. Never block a
            // destructor on core, and don't start orphaned requests.
            for entry in &self.pending {
                entry.cancel();
            }
        }
    }
    #[cfg(test)]
    mod tests {
        use super::*;
        use std::{cell::Cell, rc::Rc, time::Duration};

        type Queue = Link<u32, u32, u32>;
        type Result = std::result::Result<(), String>;

        fn take(q: &mut Queue) -> std::result::Result<Reply<u32, u32, u32>, String> {
            let end = std::time::Instant::now() + Duration::from_secs(5);
            loop {
                if let Some(reply) = q.poll().map_err(|e| format!("{e:?}"))? {
                    return Ok(reply);
                }
                if std::time::Instant::now() >= end {
                    return Err("missing queue receipt".into());
                }
                thread::park_timeout(Duration::from_millis(1));
            }
        }

        fn launch(n: usize) -> std::result::Result<Queue, String> {
            Queue::launch(0, n, || {
                let calls = Rc::new(Cell::new(0));
                move |g, _| {
                    calls.set(calls.get() + 1);
                    (g, calls.get())
                }
            })
            .map_err(|e| e.to_string())
        }

        #[test]
        fn stalled_consumer_keeps_credit_and_barrier_is_reserved() -> Result {
            let (done, wait) = mpsc::sync_channel(2);
            let mut q = Queue::launch(0, 1, move || {
                move |g, c| {
                    let _ = done.send(c);
                    (g, c)
                }
            })
            .map_err(|e| e.to_string())?;
            let first = q.ticket();
            assert_eq!(q.submit(first, Mode::Ordinary, 1), Ok(()));
            assert_eq!(q.submit(first, Mode::Ordinary, 2), Err((Refusal::Stale, 2)));
            assert_eq!(wait.recv_timeout(Duration::from_secs(5)), Ok(1));
            assert_eq!(q.submit(q.ticket(), Mode::Ordinary, 2), Err((Refusal::Full, 2)));
            assert_eq!(q.submit(q.ticket(), Mode::Barrier, 3), Ok(()));
            assert_eq!(wait.recv_timeout(Duration::from_secs(5)), Ok(3));
            assert_eq!(q.pending(), 2);
            assert_eq!(q.submit(q.ticket(), Mode::Ordinary, 4), Err((Refusal::Busy, 4)));
            assert!(matches!(take(&mut q)?.outcome, Outcome::Ran(1)));
            assert!(matches!(take(&mut q)?.outcome, Outcome::Ran(3)));
            assert_eq!(q.pending(), 0);
            Ok(())
        }

        #[test]
        fn cancellation_claims_only_unstarted_work_and_returns_exact_payload() -> Result {
            let (started, ready) = mpsc::sync_channel(1);
            let (release, gate) = mpsc::sync_channel(1);
            let mut q = Queue::launch(0, 2, move || {
                move |g, c| {
                    if c == 1 {
                        let _ = started.send(thread::current().id());
                        let _ = gate.recv();
                    }
                    (g, c)
                }
            })
            .map_err(|e| e.to_string())?;
            let first = q.ticket();
            assert_eq!(q.submit(first, Mode::Ordinary, 1), Ok(()));
            assert_eq!(ready.recv_timeout(Duration::from_secs(5)), Ok(first.thread));
            assert_ne!(first.thread, thread::current().id());
            assert!(!q.cancel(first));
            let second = q.ticket();
            assert_eq!(q.submit(second, Mode::Frame, 22), Ok(()));
            assert!(q.cancel(second));
            assert!(!q.cancel(second));
            assert_eq!(q.submit(q.ticket(), Mode::Frame, 23), Err((Refusal::Busy, 23)));
            assert_eq!(q.submit(q.ticket(), Mode::Ordinary, 24), Err((Refusal::Full, 24)));
            assert_eq!(q.submit(q.ticket(), Mode::Stop, 25), Err((Refusal::Busy, 25)));
            assert!(matches!(q.poll(), Ok(None)));
            release.send(()).map_err(|e| e.to_string())?;
            assert!(matches!(take(&mut q)?.outcome, Outcome::Ran(1)));
            assert!(matches!(take(&mut q)?.outcome, Outcome::Returned(Refusal::Cancelled, 22)));
            assert_eq!(q.pending(), 0);
            Ok(())
        }

        #[test]
        fn exclusive_cancellation_and_failure_stay_sealed_through_the_unread_reply() -> Result {
            let calls = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let count = Arc::clone(&calls);
            let mut q = Link::launch(7, 1, move || {
                move |generation, row: Arc<()>| {
                    count.fetch_add(1, Ordering::SeqCst);
                    (generation, Err::<(), _>(row))
                }
            })
            .map_err(|e| e.to_string())?;
            for cancel in [true, false] {
                let issued = q.ticket();
                let row = Arc::new(());
                let deliver = q.hold_next();
                assert_eq!(q.submit(issued, Mode::Exclusive, Arc::clone(&row)), Ok(()));
                if cancel {
                    assert!(q.cancel(issued));
                }
                assert!(matches!(q.poll(), Ok(None)));
                deliver()?;
                assert!(!q.cancel(issued));
                assert_eq!(q.pending(), 1);
                assert_eq!(q.ticket().generation(), 7);
                for mode in [Mode::Exclusive, Mode::Barrier, Mode::Ordinary] {
                    assert!(matches!(q.submit(q.ticket(), mode, Arc::new(())), Err((Refusal::Busy, _))));
                }
                let reply = q.poll().map_err(|e| format!("{e:?}"))?.ok_or("missing terminal reply")?;
                assert_eq!((reply.ticket, reply.current), (issued, 7));
                let original = match (cancel, reply.outcome) {
                    (true, Outcome::Returned(Refusal::Cancelled, original)) | (false, Outcome::Ran(Err(original))) => {
                        original
                    }
                    _ => return Err("wrong exclusive outcome".into()),
                };
                assert!(Arc::ptr_eq(&row, &original));
                assert!(matches!(q.submit(issued, Mode::Exclusive, original), Err((Refusal::Stale, _))));
                assert_eq!(q.pending(), 0);
                assert!(matches!(q.poll(), Ok(None)));
                assert_eq!(calls.load(Ordering::SeqCst), usize::from(!cancel));
            }
            Ok(())
        }

        #[test]
        fn review_rotates_generation_and_rejects_forged_or_duplicate_reply() -> Result {
            let mut q = Queue::launch(0, 2, || |_, v| (v, v)).map_err(|e| e.to_string())?;
            let old = q.ticket();
            assert_eq!(q.submit(old, Mode::Exclusive, 1), Ok(()));
            let before_poll = q.ticket();
            assert_eq!(q.submit(before_poll, Mode::Ordinary, 2), Err((Refusal::Busy, 2)));
            let first = take(&mut q)?;
            assert_eq!(first.current, 1);
            assert_eq!(q.ticket().generation(), 1);
            assert_eq!(q.submit(before_poll, Mode::Ordinary, 3), Err((Refusal::Stale, 3)));
            assert_eq!(q.submit(q.ticket(), Mode::Exclusive, 0), Ok(()));
            assert_eq!(q.accept(&first), Err(Refusal::Protocol));
            assert_eq!(q.pending(), 1);
            assert_eq!(take(&mut q)?.current, 0);
            assert_eq!(q.submit(old, Mode::Exclusive, 4), Err((Refusal::Stale, 4)));
            Ok(())
        }

        #[test]
        fn stop_seals_until_acknowledged_and_epoch_is_not_recycled() -> Result {
            let mut q = launch(1)?;
            let previous = q.ticket();
            assert_eq!(q.try_join(), Err(Refusal::Busy));
            assert_eq!(q.submit(previous, Mode::Stop, 1), Ok(()));
            assert_eq!(q.submit(q.ticket(), Mode::Ordinary, 2), Err((Refusal::Busy, 2)));
            assert!(matches!(take(&mut q)?.outcome, Outcome::Ran(1)));
            assert_eq!(q.submit(q.ticket(), Mode::Ordinary, 3), Err((Refusal::Stopped, 3)));
            let handle = q.thread.as_ref().ok_or("missing thread")?;
            let until = std::time::Instant::now() + Duration::from_secs(5);
            while !handle.is_finished() && std::time::Instant::now() < until {
                thread::park_timeout(Duration::from_millis(1));
            }
            assert_eq!(q.try_join(), Ok(true));
            let mut other = launch(1)?;
            assert_eq!(other.submit(previous, Mode::Ordinary, 4), Err((Refusal::Stale, 4)));
            Ok(())
        }

        #[test]
        fn input_cannot_overtake_an_unread_receipt_and_frames_stay_single_flight() -> Result {
            let mut q = launch(3)?;
            let input = q.ticket();
            assert_eq!(q.submit(input, Mode::Input, 1), Ok(()));
            assert_eq!(q.submit(q.ticket(), Mode::Input, 2), Err((Refusal::Busy, 2)));
            assert_eq!(q.submit(q.ticket(), Mode::Frame, 3), Ok(()));
            assert_eq!(q.submit(q.ticket(), Mode::Frame, 4), Err((Refusal::Busy, 4)));
            assert_eq!(q.submit(q.ticket(), Mode::Exclusive, 5), Err((Refusal::Busy, 5)));
            assert_eq!(take(&mut q)?.ticket, input);
            assert_eq!(q.submit(q.ticket(), Mode::Input, 6), Ok(()));
            assert!(matches!(take(&mut q)?.outcome, Outcome::Ran(2)));
            assert!(matches!(take(&mut q)?.outcome, Outcome::Ran(3)));
            Ok(())
        }

        #[test]
        fn cancelled_stop_does_not_terminate_the_owner() -> Result {
            // Delay construction so cancellation wins deterministically.
            let (go, gate) = mpsc::sync_channel(1);
            let mut q = Queue::launch(0, 1, move || {
                let _ = gate.recv();
                |g, c| (g, c)
            })
            .map_err(|e| e.to_string())?;
            let stop = q.ticket();
            assert_eq!(q.submit(stop, Mode::Stop, 1), Ok(()));
            assert!(q.cancel(stop));
            go.send(()).map_err(|e| e.to_string())?;
            assert!(matches!(take(&mut q)?.outcome, Outcome::Returned(Refusal::Cancelled, 1)));
            assert_eq!(q.submit(q.ticket(), Mode::Ordinary, 2), Ok(()));
            assert!(matches!(take(&mut q)?.outcome, Outcome::Ran(2)));
            assert_eq!(q.submit(q.ticket(), Mode::Stop, 3), Ok(()));
            assert!(matches!(take(&mut q)?.outcome, Outcome::Ran(3)));
            Ok(())
        }

        #[test]
        fn drop_cancels_unclaimed_requests_without_joining_the_waiting_worker() -> Result {
            let (go, gate) = mpsc::sync_channel(1);
            let (observed, signals) = mpsc::sync_channel(1);
            let mut q = Queue::launch(0, 1, move || {
                let _ = gate.recv();
                move |g, c| {
                    let _ = observed.send(c);
                    (g, c)
                }
            })
            .map_err(|e| e.to_string())?;
            assert_eq!(q.submit(q.ticket(), Mode::Ordinary, 8), Ok(()));
            drop(q);
            go.send(()).map_err(|e| e.to_string())?;
            assert_eq!(signals.recv_timeout(Duration::from_secs(5)), Err(mpsc::RecvTimeoutError::Disconnected));
            Ok(())
        }

        #[test]
        fn limits_are_checked_before_allocation_and_sequence_cannot_wrap() -> Result {
            assert!(launch(0).is_err());
            assert!(launch(257).is_err());
            assert!(launch(usize::MAX).is_err());
            let mut q = launch(1)?;
            q.next.serial = u64::MAX;
            assert_eq!(q.submit(q.ticket(), Mode::Ordinary, 8), Err((Refusal::Exhausted, 8)));
            assert_eq!(q.pending(), 0);
            Ok(())
        }
    }
}
// Integrated document tests exercise the public, asynchronous API. They require
// the linked core but no GPU, shell, OS picker or native input device.
#[cfg(test)]
mod document_tests {
    use super::*;
    use std::{
        fs,
        sync::atomic::{AtomicU64, Ordering},
        time::{Duration, Instant},
    };

    type Worker = DocumentWorker<Infallible, Infallible>;
    type Response<J, D> = Result<Event<J, D>, Error>;

    struct Scratch(PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn scratch_config() -> Result<(Scratch, Config), String> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "menrva-document-worker-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).map_err(|e| e.to_string())?;
        let scratch = Scratch(path);
        let locks = scratch.0.join("open");
        fs::create_dir(&locks).map_err(|e| e.to_string())?;
        let gallery = scratch.0.join("gallery").into_os_string().into_string().map_err(|_| "non-UTF8 scratch")?;
        let config =
            Config { store: ArtworkStore::open(gallery), locks, capacity: 2, request_limit: 1, weight_limit: 2 };
        Ok((scratch, config))
    }

    fn fixture() -> Result<(Scratch, Worker), String> {
        let (scratch, config) = scratch_config()?;
        let worker = DocumentWorker::spawn(config, || DirectCoreOnly).map_err(|e| e.to_string())?;
        Ok((scratch, worker))
    }

    fn call<J: Send + 'static, D: Send + 'static>(
        worker: &mut DocumentWorker<J, D>,
        command: Command<J>,
    ) -> Result<Response<J, D>, String> {
        let ticket = worker.ticket();
        worker.submit(ticket, command).map_err(|(e, _)| format!("{e:?}"))?;
        receive(worker, ticket)
    }

    fn receive<J: Send + 'static, D: Send + 'static>(
        worker: &mut DocumentWorker<J, D>,
        ticket: Ticket,
    ) -> Result<Response<J, D>, String> {
        let end = Instant::now() + Duration::from_secs(15);
        loop {
            if let Some(reply) = worker.poll().map_err(|e| format!("{e:?}"))? {
                assert_eq!(reply.ticket, ticket);
                assert_eq!(reply.current, worker.ticket().generation());
                return match reply.outcome {
                    Outcome::Ran(result) => Ok(result),
                    Outcome::Returned(e, _) => Err(format!("{e:?}")),
                };
            }
            if Instant::now() >= end {
                return Err("timed out waiting for owner".into());
            }
            std::thread::park_timeout(Duration::from_millis(1));
        }
    }

    fn open<J: Send + 'static, D: Send + 'static>(worker: &mut DocumentWorker<J, D>) -> Result<SessionToken, String> {
        match call(worker, Command::Open(Start::New { width: 24, height: 18 }))? {
            Ok(Event::Opened(token)) => Ok(token),
            _ => Err("expected opened document".into()),
        }
    }

    fn review<J: Send + 'static, D: Send + 'static>(worker: &mut DocumentWorker<J, D>) -> Result<Stamp, String> {
        assert!(matches!(call(worker, Command::BeginRetirement)?, Ok(Event::Draining)));
        assert!(matches!(call(worker, Command::Advance)?, Ok(Event::Progress(Progress::Executed))));
        match call(worker, Command::FinishRetirement)? {
            Ok(Event::Reviewing(stamp)) => Ok(stamp),
            _ => Err("expected review".into()),
        }
    }

    fn close<J: Send + 'static, D: Send + 'static>(
        worker: &mut DocumentWorker<J, D>,
        stamp: Stamp,
    ) -> Result<(), String> {
        let command = Command::Commit(stamp, Leave::DiscardReviewedChanges, Next::Close, HostWork::Settled);
        assert!(matches!(call(worker, command)?, Ok(Event::Committed { stamp: got, next: None }) if got == stamp));
        stop(worker)
    }

    fn stop<J: Send + 'static, D: Send + 'static>(worker: &mut DocumentWorker<J, D>) -> Result<(), String> {
        assert!(matches!(call(worker, Command::Stop)?, Ok(Event::Stopped)));
        let end = Instant::now() + Duration::from_secs(5);
        while !worker.try_join().map_err(|e| format!("{e:?}"))? {
            if Instant::now() >= end {
                return Err("timed out waiting for stop".into());
            }
            std::thread::park_timeout(Duration::from_millis(1));
        }
        Ok(())
    }

    #[cfg(feature = "native-viewport")]
    #[test]
    #[ignore = "requires an editable GPU and the serial native qualification slot"]
    fn active_material_flags_use_one_bound_review_and_real_history() -> Result<(), String> {
        use crate::{
            native_viewport::NativeViewport,
            staging::StagingPool,
            studio_action_host::{self, CursorPolicy},
            viewport::TargetLimits,
            viewport_runtime::native::{Receipt, Renderer, Request as Frame, Worker as NativeWorker},
        };
        use HostWork::Settled;
        use model::{MaterialAction, Outcome as Effect};
        type Task = ViewStudyFrame;
        let (scratch, config) = scratch_config()?;
        let file = scratch.0.join("material.procraft").into_os_string().into_string().map_err(|_| "path")?;
        let source = scratch.0.join("model-source").into_os_string().into_string().map_err(|_| "path")?;
        let gpu = menrva_gpu::Gpu::headless().map_err(|e| format!("{e:?}"))?;
        {
            let obj = b"v 0 0 0\nv 1 0 0\nv 0 1 0\nv 2 0 0\nv 3 0 0\nv 2 1 0\n\
                vt 0 0\nvt 1 0\nvt 0 1\no Twin\nusemtl Shared\nf 1/1 2/2 3/3\n\
                o Twin\nusemtl Separate\nf 4/1 5/2 6/3\n";
            let fixture = CanvasSession::open_model(obj.to_vec(), "flags.obj".into(), Vec::new(), "Flags".into(), 64)
                .map_err(|e| format!("{e:?}"))?;
            fixture.use_gpu(gpu.clone());
            fixture.show_in(65, 37);
            fixture.export_model_artwork(source, file.clone()).map_err(|e| format!("{e:?}"))?;
            fixture.release_canvas();
        }
        assert_eq!(menrva_core::zip_file_kind(file.clone()), menrva_core::ZipKind::ModelArtwork);
        let destination = config.store.capture_new_artwork_destination(None).ok_or("no model import destination")?;
        let reservation = config.store.reserve_new_artwork_for_import(destination).map_err(|e| format!("{e:?}"))?;
        let directory =
            config.store.reserved_new_artwork_path(Arc::clone(&reservation)).ok_or("missing reservation")?;
        assert!(config.store.unpack_reserved_model_artwork(Arc::clone(&reservation), file));
        let review = config.store.capture_reserved_import_open(reservation).ok_or("model import not published")?;
        assert_eq!(review.artwork().dir, directory);
        let limits = TargetLimits { max_edge: 65, max_bytes: 65 * 37 * 4 };
        let pool = StagingPool::new(2, 2 * 65 * 37 * 4);
        let (factory, mut actions) = studio_action_host::channel();
        let mut worker = NativeWorker::<Task>::spawn(config, move || {
            let gpu = gpu.clone();
            Renderer::<_, Task, _>::new(factory.host(), move || Ok(gpu), limits, pool.clone())
        })
        .map_err(|e| e.to_string())?;
        let Ok(Event::Opened(token)) = call(&mut worker, Command::Open(Start::Open(review)))? else {
            return Err("model import failed".into());
        };
        let Ok(Event::Frame(bound)) = call(&mut worker, Command::Frame(Frame::bind(token)))? else {
            return Err("bind failed".into());
        };
        let stage = PaintStage::bound(&bound).ok_or("missing live stage")?;
        let other = PaintStage::bound(&bound).ok_or("missing other stage")?;
        let Receipt::Bound { session, binding, .. } = bound else {
            return Err("renderer unavailable".into());
        };
        let mut view = NativeViewport::new().map_err(|e| format!("{e:?}"))?;
        view.attach(Some(*binding)).map_err(|e| format!("{e:?}"))?;
        assert!(actions.attach(token, &session, CursorPolicy::Hidden));
        for mounted in [&stage, &other] {
            mounted.publication_binding(&mut view).map_err(|e| format!("{e:?}"))?;
        }
        let Ok(Event::Snapshot(initial)) = call(&mut worker, Command::Snapshot)? else {
            return Err("no initial snapshot".into());
        };
        assert_eq!(initial.directory.as_deref(), Some(directory.as_str()));
        assert!(!initial.dirty);
        let stamp = initial.stamp;
        let read = |worker: &mut NativeWorker<Task>,
                    view: &mut NativeViewport,
                    stamp|
         -> Result<Arc<model::Snapshot>, String> {
            let ticket = worker.ticket();
            let Ok(Event::ModelLayers { stamp: got, snapshot }) =
                call(worker, Command::ModelLayers(stamp, stage.permit(Settled)))?
            else {
                return Err("no model snapshot".into());
            };
            assert_eq!(got, stamp);
            worker
                .publish_for_stage(ticket, &stage, view, |_| snapshot)
                .map_err(|e| format!("{e:?}"))?
                .ok_or("snapshot revoked".into())
        };
        let hide = |s: &model::Snapshot, active: bool| -> Result<_, String> {
            let key = s.materials().find(|m| m.active == active).ok_or("missing material")?.key;
            Ok(Box::new(s.material_request(key, MaterialAction::SetHidden(true)).map_err(|e| format!("{e:?}"))?))
        };
        let first = read(&mut worker, &mut view, stamp)?;
        assert_eq!(first.materials().count(), 2);
        let wrong = Command::ModelLayerAction(stamp, hide(&first, false)?, stage.permit(Settled));
        let Ok(Event::ModelLayerAction(refused)) = call(&mut worker, wrong)? else {
            return Err("missing foreign material refusal".into());
        };
        assert_eq!(refused.outcome, Effect::Refused(model::Refusal::WrongScope));
        assert_eq!(refused.after, stamp);
        assert!(refused.attempted.is_none());
        let next = read(&mut worker, &mut view, stamp)?;
        let swapped = Command::ModelLayerAction(stamp, hide(&next, true)?, other.permit(Settled));
        assert!(matches!(call(&mut worker, swapped)?, Err(Error::Dispatch(Reject::Stale))));
        let source = read(&mut worker, &mut view, stamp)?;
        let ticket = worker.ticket();
        let command = || -> Result<_, String> {
            Ok(Command::ModelLayerAction(stamp, hide(&source, true)?, stage.permit(Settled)))
        };
        let Ok(Event::ModelLayerAction(result)) = call(&mut worker, command()?)? else {
            return Err("missing flags receipt".into());
        };
        let result = worker
            .publish_for_stage(ticket, &stage, &mut view, |_| result)
            .map_err(|e| format!("{e:?}"))?
            .ok_or("receipt revoked")?;
        assert_eq!(result.scope, source.scope());
        assert_eq!(result.outcome, Effect::Applied);
        assert_eq!(result.attempted, Some(MaterialAction::SetHidden(true)));
        assert!(result.confirmed.is_some_and(|flags| flags.hidden && flags.can_undo && !flags.can_redo));
        assert!(matches!(call(&mut worker, command()?)?, Err(Error::Model(model::Refusal::Stale))));
        let mut current = result.after;
        for (action, hidden) in [(History::Undo, false), (History::Redo, true)] {
            let Ok(Event::History(h)) = call(&mut worker, Command::History(current, action))? else {
                return Err("history request failed".into());
            };
            current = h.after;
            let fresh = read(&mut worker, &mut view, current)?;
            assert_eq!(fresh.scope(), source.scope());
            assert!(fresh.materials().all(|m| m.part.hidden == (m.active && hidden)));
        }
        view.attach(None).map_err(|e| format!("{e:?}"))?;
        drop(stage);
        drop(other);
        assert!(matches!(call(&mut worker, Command::BeginRetirement)?, Ok(Event::Draining)));
        assert!(matches!(call(&mut worker, Command::Advance)?, Ok(Event::Progress(Progress::Executed))));
        let Ok(Event::Reviewing(final_stamp)) = call(&mut worker, Command::FinishRetirement)? else {
            return Err("missing review".into());
        };
        close(&mut worker, final_stamp)
    }

    #[cfg(feature = "native-viewport")]
    #[test]
    #[ignore = "requires a working GPU and the serial native qualification slot"]
    fn mounted_paint_studies_expire_on_input_and_detach() -> Result<(), String> {
        use crate::{
            native_viewport::NativeViewport,
            staging::StagingPool,
            studio_action_host::{self, CursorPolicy},
            viewport::TargetLimits,
            viewport_runtime::native::{Receipt, Renderer, Request as Frame, Worker as NativeWorker},
        };
        use HostWork::Settled;
        use study::{Client, Delivery, Focus, Panel};
        type Task = ViewStudyFrame;
        let (_scratch, config) = scratch_config()?;
        let limits = TargetLimits { max_edge: 65, max_bytes: 65 * 37 * 4 };
        let pool = StagingPool::new(2, 2 * 65 * 37 * 4);
        let (factory, mut actions) = studio_action_host::channel();
        let mut worker = NativeWorker::<Task>::spawn(config, move || {
            Renderer::<_, Task, _>::new(factory.host(), menrva_gpu::Gpu::headless, limits, pool.clone())
        })
        .map_err(|e| e.to_string())?;
        let Ok(Event::Opened(token)) = call(&mut worker, Command::Open(Start::New { width: 24, height: 18 }))? else {
            return Err("no document".into());
        };
        let Ok(Event::Frame(receipt)) = call(&mut worker, Command::Frame(Frame::bind(token)))? else {
            return Err("no bind receipt".into());
        };
        let stage = PaintStage::bound(&receipt).ok_or("missing live stage")?;
        let Receipt::Bound { token: bound, session, binding } = receipt else {
            return Err("bind failed".into());
        };
        assert_eq!(bound, token);
        let mut view = NativeViewport::new().map_err(|e| format!("{e:?}"))?;
        view.attach(Some(*binding)).map_err(|e| format!("{e:?}"))?;
        assert!(actions.attach(token, &session, CursorPolicy::Hidden));
        let unmounted = stage.permit(Settled);
        let witness = stage.publication_binding(&mut view).map_err(|e| format!("{e:?}"))?;
        assert!(witness.live(token));
        assert!(!unmounted.origin.live(token));
        // A setter receipt confirms storage only, never scene visibility.
        let Ok(Event::Snapshot(original)) = call(&mut worker, Command::Snapshot)? else {
            return Err("missing initial view study".into());
        };
        let target = menrva_core::ViewStudy::Value5;
        let request = || Box::new(original.request_view_study(target));
        assert!(matches!(
            call(&mut worker, Command::SetViewStudy(request(), stage.permit(HostWork::Outstanding)))?,
            Err(Error::Dispatch(Reject::Busy))
        ));
        assert!(matches!(
            call(&mut worker, Command::ModelLayers(original.stamp, stage.permit(Settled)))?,
            Err(Error::Model(model::Refusal::NoModel))
        ));
        let issued = worker.ticket();
        let Ok(Event::ViewStudy(receipt)) = call(&mut worker, Command::SetViewStudy(request(), stage.permit(Settled)))?
        else {
            return Err("missing view study receipt".into());
        };
        assert_eq!(receipt.before, original.stamp);
        assert_ne!(receipt.before, receipt.after);
        assert_eq!(receipt.after.edits(), original.stamp.edits());
        let outcome =
            worker.publish_for_stage(issued, &stage, &mut view, |_| receipt.outcome).map_err(|e| format!("{e:?}"))?;
        assert!(
            matches!(outcome, Some(ViewStudyOutcome::Requested(state)) if state.requested == target && !state.grey)
        );
        assert!(worker.publish_for_stage(issued, &stage, &mut view, |_| ()).map_err(|e| format!("{e:?}"))?.is_none());
        assert!(matches!(
            call(&mut worker, Command::SetViewStudy(request(), stage.permit(Settled)))?,
            Err(Error::StaleReview)
        ));
        let Ok(Event::Snapshot(changed)) = call(&mut worker, Command::Snapshot)? else {
            return Err("missing requested study".into());
        };
        assert_eq!(changed.view_study.requested, target);
        assert_eq!(changed.revision, original.revision);
        assert_eq!((changed.can_undo, changed.can_redo), (original.can_undo, original.can_redo));
        // Only the actual worker, GPU-backed producer and publisher can supply
        // the readback. A headless publication still has no GPUI paint acknowledgement.
        let bounds =
            gpui::Bounds::new(gpui::point(gpui::px(0.), gpui::px(0.)), gpui::size(gpui::px(37.), gpui::px(23.)));
        view.resize(bounds, 1.).map_err(|e| format!("{e:?}"))?.ok_or("missing layout")?;
        let mut reviewed = changed;
        let mut previous_ticket = None;
        for mode in [menrva_core::ViewStudy::Value3, menrva_core::ViewStudy::Off] {
            let issued = worker.ticket();
            let requested = Box::new(reviewed.request_view_study(mode));
            assert!(matches!(
                call(&mut worker, Command::SetViewStudy(requested, stage.permit(Settled)))?,
                Ok(Event::ViewStudy(ViewStudyReceipt { outcome: ViewStudyOutcome::Requested(state), .. }))
                    if state.requested == mode && !state.grey
            ));
            let wrong = worker.ticket();
            assert!(worker.begin_view_study_frame(wrong, &stage, &mut view).map_err(|e| format!("{e:?}"))?.is_none());
            let draw = worker
                .begin_view_study_frame(issued, &stage, &mut view)
                .map_err(|e| format!("{e:?}"))?
                .ok_or("missing fresh frame")?;
            let expected = draw.ticket();
            assert_ne!(previous_ticket, Some(expected));
            previous_ticket = Some(expected);
            assert!(worker.begin_view_study_frame(issued, &stage, &mut view).map_err(|e| format!("{e:?}"))?.is_none());
            let Ok(Event::Frame(Receipt::Finished { token: returned, delivery: (reply, Some(proof)) })) =
                call(&mut worker, Command::Frame(Frame::draw(token, draw)))?
            else {
                return Err("missing study frame readback".into());
            };
            assert_eq!(returned, token);
            assert_eq!(proof.ticket(), expected);
            assert_eq!(view.publish(reply).map_err(|e| format!("{e:?}"))?, crate::viewport::Completion::Accepted);
            assert_eq!(view.acknowledged(), None);
            assert!(proof.acknowledge(expected, &stage, &mut view).map_err(|e| format!("{e:?}"))?.is_none());
            let Ok(Event::Snapshot(fresh)) = call(&mut worker, Command::Snapshot)? else {
                return Err("missing post-frame snapshot".into());
            };
            assert_eq!(fresh.view_study.requested, mode);
            assert_eq!(fresh.stamp.edits(), reviewed.stamp.edits());
            assert_eq!(fresh.revision, reviewed.revision);
            reviewed = fresh;
        }
        let Ok(Event::Snapshot(first)) = call(&mut worker, Command::Snapshot)? else {
            return Err("no initial snapshot".into());
        };
        // Even a bound viewport and settled UI lack a selection lifecycle
        // owner here. Deselect must refuse before checking the mask.
        assert!(matches!(
            call(&mut worker, Command::Deselect(first.stamp, stage.permit(HostWork::Outstanding)))?,
            Err(Error::Dispatch(Reject::Busy))
        ));
        assert!(matches!(call(&mut worker, Command::Deselect(first.stamp, stage.permit(Settled)))?, Err(Error::Busy)));
        // The viewport and real paint host are bound, but the shell has
        // not installed an Automatic selection policy.
        let Ok(Event::WandOptions(observed)) =
            call(&mut worker, Command::WandOptions(first.stamp, stage.permit(Settled)))?
        else {
            return Err("missing selection options".into());
        };
        assert_eq!(observed.owner, first.stamp);
        assert_eq!(observed.mode, selection::Mode::Unknown);
        assert!(!observed.ready);
        let Ok(Event::WandOptions(again)) =
            call(&mut worker, Command::WandOptions(first.stamp, stage.permit(Settled)))?
        else {
            return Err("missing refreshed selection options".into());
        };
        assert!(again.sequence > observed.sequence);
        let open_panel = |panel| {
            Client::open(&first, Settled, Focus { panel, reference_index: 0, chosen_pixel: None })
                .map_err(|e| format!("{e:?}"))
        };
        let (blocked, request) = open_panel(Panel::Brush)?;
        assert!(matches!(
            call(&mut worker, Command::PaintStudy(request, stage.permit(HostWork::Outstanding)))?,
            Err(Error::Dispatch(Reject::Busy))
        ));
        blocked.cancel();
        for panel in [Panel::Colour, Panel::Brush] {
            let (mut client, request) = open_panel(panel)?;
            let issued = worker.ticket();
            let Ok(Event::PaintStudy(reply)) = call(&mut worker, Command::PaintStudy(request, stage.permit(Settled)))?
            else {
                return Err("missing paint reply".into());
            };
            let delivery = worker
                .publish_for_stage(issued, &stage, &mut view, |viewport| {
                    assert!(matches!(viewport.accepts_publication(token, &witness), Ok(true)));
                    client.accept(*reply, &first, Settled)
                })
                .map_err(|e| format!("{e:?}"))?;
            assert!(matches!(delivery, Some(Ok(Delivery::Opened { .. }))));
            assert!(
                worker.publish_for_stage(issued, &stage, &mut view, |_| ()).map_err(|e| format!("{e:?}"))?.is_none()
            );
            let Ok(Event::Snapshot(current)) = call(&mut worker, Command::Snapshot)? else {
                return Err("missing post-read snapshot".into());
            };
            assert_eq!(first.stamp, current.stamp);
            client.cancel();
        }
        let (mut late, request) = open_panel(Panel::Brush)?;
        assert!(matches!(call(&mut worker, Command::Input(Request::Tick(1.)))?, Ok(Event::Input(Ok(())))));
        assert!(matches!(call(&mut worker, Command::Advance)?, Ok(Event::Progress(Progress::Executed))));
        let issued = worker.ticket();
        let Ok(Event::PaintStudy(reply)) = call(&mut worker, Command::PaintStudy(request, stage.permit(Settled)))?
        else {
            return Err("missing stale reply".into());
        };
        let rejection = worker
            .publish_for_stage(issued, &stage, &mut view, |_| late.accept(*reply, &first, Settled))
            .map_err(|e| format!("{e:?}"))?;
        assert!(matches!(rejection, Some(Err(study::Refusal::Stale))));
        assert!(matches!(
            call(&mut worker, Command::WandOptions(first.stamp, stage.permit(Settled)))?,
            Err(Error::StaleReview)
        ));
        assert!(matches!(
            call(&mut worker, Command::Deselect(first.stamp, stage.permit(Settled)))?,
            Err(Error::StaleReview)
        ));
        late.cancel();
        let Ok(Event::Snapshot(fresh)) = call(&mut worker, Command::Snapshot)? else {
            return Err("missing post-input snapshot".into());
        };
        let focus = Focus { panel: Panel::Colour, reference_index: 0, chosen_pixel: None };
        let (client, request) = Client::open(&fresh, Settled, focus).map_err(|e| format!("{e:?}"))?;
        let issue = worker.ticket();
        let Ok(Event::PaintStudy(delayed)) = call(&mut worker, Command::PaintStudy(request, stage.permit(Settled)))?
        else {
            return Err("missing deferred publication".into());
        };
        // Even an observation that changes no pixels ends this receipt turn.
        assert!(matches!(call(&mut worker, Command::Snapshot)?, Ok(Event::Snapshot(_))));
        assert!(witness.live(token));
        assert!(worker.publish_for_stage(issue, &stage, &mut view, |_| ()).map_err(|e| format!("{e:?}"))?.is_none());
        drop(delayed);
        client.cancel();
        let (client, request) = Client::open(&fresh, Settled, focus).map_err(|e| format!("{e:?}"))?;
        // Detach with a real exclusive turn in flight or waiting unread.
        let unread = worker.ticket();
        worker
            .submit(unread, Command::PaintStudy(request, stage.permit(Settled)))
            .map_err(|(e, _)| format!("{e:?}"))?;
        let before_detach = stage.permit(Settled);
        view.attach(None).map_err(|e| format!("{e:?}"))?;
        assert!(!witness.live(token));
        assert!(!before_detach.origin.live(token));
        assert!(matches!(receive(&mut worker, unread)?, Err(Error::Dispatch(Reject::Stale))));
        assert!(worker.publish_for_stage(unread, &stage, &mut view, |_| ()).map_err(|e| format!("{e:?}"))?.is_none());
        client.cancel();
        let (client, request) = Client::open(&fresh, Settled, focus).map_err(|e| format!("{e:?}"))?;
        let pending = Command::PaintStudy(request, before_detach);
        assert!(matches!(worker.submit(worker.ticket(), pending), Err((Refusal::Stale, Command::PaintStudy(..)))));
        client.cancel();
        drop(stage);
        assert!(matches!(call(&mut worker, Command::BeginRetirement)?, Ok(Event::Draining)));
        assert!(matches!(call(&mut worker, Command::Advance)?, Ok(Event::Progress(Progress::Executed))));
        let Ok(Event::Reviewing(stamp)) = call(&mut worker, Command::FinishRetirement)? else {
            return Err("missing review".into());
        };
        close(&mut worker, stamp)?;
        assert!(session.upgrade().is_none());
        Ok(())
    }

    fn assert_expired_review_refused(worker: &mut Worker, stamp: Stamp) {
        let ticket = worker.ticket();
        assert_ne!(ticket.generation(), Some(stamp.token()));
        assert!(matches!(
            worker.submit(ticket, Command::Resume(stamp)),
            Err((Refusal::Stale, Command::Resume(returned))) if returned == stamp
        ));
        let reopen = Command::Commit(stamp, Leave::OnlyIfClean, Next::Reopen, HostWork::Settled);
        assert!(matches!(
            worker.submit(ticket, reopen),
            Err((Refusal::Stale, Command::Commit(returned, Leave::OnlyIfClean, Next::Reopen, HostWork::Settled)))
                if returned == stamp
        ));
        assert_eq!(worker.ticket(), ticket);
        assert_eq!(worker.pending(), 0);
    }

    #[test]
    fn resumed_owner_rejects_obsolete_history_before_spending_a_fresh_ticket() -> Result<(), String> {
        let (_scratch, mut worker) = fixture()?;
        let original = open(&mut worker)?;
        let Ok(Event::Snapshot(before)) = call(&mut worker, Command::Snapshot)? else {
            return Err("missing original snapshot".into());
        };
        let review_stamp = review(&mut worker)?;
        let Ok(Event::Resumed { next, .. }) = call(&mut worker, Command::Resume(review_stamp))? else {
            return Err("missing resumed owner".into());
        };
        assert_ne!(original, next);
        assert_expired_review_refused(&mut worker, review_stamp);
        let ticket = worker.ticket();
        for action in [History::Undo, History::Redo] {
            assert!(matches!(
                worker.submit(ticket, Command::History(before.stamp, action)),
                Err((Refusal::Stale, Command::History(returned, direction)))
                    if returned == before.stamp && direction == action
            ));
            assert_eq!(worker.pending(), 0);
            assert_eq!(worker.ticket(), ticket);
        }
        let Ok(Event::Snapshot(current)) = call(&mut worker, Command::Snapshot)? else {
            return Err("fresh ticket unavailable".into());
        };
        assert_eq!(current.stamp.token(), next);
        let stamp = review(&mut worker)?;
        close(&mut worker, stamp)
    }

    #[test]
    fn history_refuses_a_lost_action_host_before_querying_or_moving_history() -> Result<(), String> {
        let (_scratch, config) = scratch_config()?;
        let (factory, view) = crate::studio_action_host::channel();
        let mut host = || factory.host();
        let mut owner = Owner { doc: None, sink: None, retiring: None };
        let mut issue = |command| owner.execute(&config, &mut host, command);
        let Ok(Event::Opened(_)) = issue(Command::Open(Start::New { width: 24, height: 18 })) else {
            return Err("open failed".into());
        };
        let Ok(Event::Snapshot(before)) = issue(Command::Snapshot) else {
            return Err("missing snapshot".into());
        };
        let undo = || Command::History(before.stamp, History::Undo);
        assert!(matches!(issue(undo()), Err(Error::HistoryUnavailable)));
        // Drain binds the real action host even on an empty input stream.
        assert!(matches!(issue(Command::Drain { budget: 1 }), Ok(Event::Drained { .. })));
        assert!(matches!(issue(undo()), Err(Error::HistoryUnavailable)));
        drop(view);
        for action in [History::Undo, History::Redo] {
            assert!(matches!(issue(Command::History(before.stamp, action)), Err(Error::Busy)));
        }
        let Ok(Event::Snapshot(after)) = issue(Command::Snapshot) else {
            return Err("missing post-refusal snapshot".into());
        };
        assert_eq!(before.stamp, after.stamp);
        Ok(())
    }

    #[test]
    fn replacement_refuses_old_layer_read_and_selection_before_spending_a_fresh_ticket() -> Result<(), String> {
        use flat::{Context::Ready, RowAction};
        let (_scratch, mut worker) = fixture()?;
        let original = open(&mut worker)?;
        let Ok(Event::Snapshot(before)) = call(&mut worker, Command::Snapshot)? else {
            return Err("missing original document".into());
        };
        let Ok(Event::Layers { stamp, snapshot }) = call(&mut worker, Command::Layers(before.stamp, Ready))? else {
            return Err("missing original layer view".into());
        };
        let row = snapshot.rows().next().ok_or("missing original layer")?.key;
        let select = snapshot.row_request(row, RowAction::Select).map_err(|e| format!("{e:?}"))?;
        let reviewed = review(&mut worker)?;
        let next = Next::Replace(Start::New { width: 24, height: 18 });
        let replace = Command::Commit(reviewed, Leave::DiscardReviewedChanges, next, HostWork::Settled);
        let Ok(Event::Committed { next: Some(token), .. }) = call(&mut worker, replace)? else {
            return Err("missing replacement".into());
        };
        assert_ne!(original, token);
        let ticket = worker.ticket();
        assert_eq!(ticket.generation(), Some(token));
        assert!(matches!(
            worker.submit(ticket, Command::Layers(stamp, Ready)),
            Err((Refusal::Stale, Command::Layers(old, Ready))) if old == stamp
        ));
        assert!(matches!(
            worker.submit(ticket, Command::LayerAction(stamp, select, Ready)),
            Err((Refusal::Stale, Command::LayerAction(old, _, Ready))) if old == stamp
        ));
        assert_eq!(worker.ticket(), ticket);
        assert_eq!(worker.pending(), 0);
        let stamp = review(&mut worker)?;
        close(&mut worker, stamp)
    }

    #[test]
    fn layers_are_issued_on_the_owner_and_one_request_spends_the_view() -> Result<(), String> {
        use flat::{Context::Ready, Disabled, HostRoute, Outcome, PanelAction};
        let (_scratch, mut worker) = fixture()?;
        let token = open(&mut worker)?;
        let Ok(Event::Snapshot(first)) = call(&mut worker, Command::Snapshot)? else {
            return Err("missing document receipt".into());
        };
        let stamp = first.stamp;
        assert_eq!(stamp.token(), token);
        assert!(matches!(
            call(&mut worker, Command::Layers(stamp, flat::Context::Unknown))?,
            Err(Error::Layers(Disabled::Busy))
        ));
        let Ok(Event::Layers { stamp: issued, snapshot }) = call(&mut worker, Command::Layers(stamp, Ready))? else {
            return Err("missing layer view".into());
        };
        assert_eq!(issued, stamp);
        assert!(matches!(
            snapshot.panel_request(PanelAction::Host(HostRoute::History)),
            Err(Disabled::HostRequired(HostRoute::History))
        ));
        let before = snapshot.rows().count();
        let add = || snapshot.panel_request(PanelAction::AddPaint).map_err(|e| format!("{e:?}"));
        let command = Command::LayerAction(stamp, add()?, Ready);
        let Ok(Event::LayerAction { stamp: after, outcome: Outcome::Applied }) = call(&mut worker, command)? else {
            return Err("core did not apply add".into());
        };
        assert_ne!(stamp, after);
        assert_eq!(snapshot.rows().count(), before);
        assert!(matches!(call(&mut worker, Command::LayerAction(stamp, add()?, Ready))?, Err(Error::StaleReview)));
        let Ok(Event::Layers { snapshot: fresh, .. }) = call(&mut worker, Command::Layers(after, Ready))? else {
            return Err("missing replacement view".into());
        };
        assert_eq!(fresh.rows().count(), before + 1);
        // A caller cannot revive the spent request by handing it a fresh stamp.
        assert!(matches!(
            call(&mut worker, Command::LayerAction(after, add()?, Ready))?,
            Ok(Event::LayerAction { outcome: Outcome::Refused(Disabled::Stale), .. })
        ));
        let stamp = review(&mut worker)?;
        assert!(matches!(call(&mut worker, Command::Layers(stamp, Ready))?, Err(Error::Dispatch(Reject::Transition))));
        close(&mut worker, stamp)
    }

    #[test]
    fn queued_input_revokes_layer_tickets_even_when_no_pixel_changed() -> Result<(), String> {
        use flat::{Context::Ready, Disabled, PanelAction};
        let (_scratch, mut worker) = fixture()?;
        open(&mut worker)?;
        let Ok(Event::Snapshot(s)) = call(&mut worker, Command::Snapshot)? else {
            return Err("missing document snapshot".into());
        };
        let Ok(Event::Layers { stamp, snapshot }) = call(&mut worker, Command::Layers(s.stamp, Ready))? else {
            return Err("missing layer snapshot".into());
        };
        let request = || snapshot.panel_request(PanelAction::BackgroundVisibility).map_err(|e| format!("{e:?}"));
        let old = request()?;
        let retagged = request()?;
        assert!(matches!(call(&mut worker, Command::Input(Request::Tick(1.)))?, Ok(Event::Input(Ok(())))));
        assert!(matches!(call(&mut worker, Command::Layers(stamp, Ready))?, Err(Error::Busy)));
        assert!(matches!(call(&mut worker, Command::Advance)?, Ok(Event::Progress(Progress::Executed))));
        assert!(matches!(call(&mut worker, Command::LayerAction(stamp, old, Ready))?, Err(Error::StaleReview)));
        let Ok(Event::Snapshot(current)) = call(&mut worker, Command::Snapshot)? else {
            return Err("missing post-input snapshot".into());
        };
        assert_eq!(current.stamp.edits(), stamp.edits());
        assert_ne!(current.stamp, stamp);
        assert!(matches!(
            call(&mut worker, Command::LayerAction(current.stamp, retagged, Ready))?,
            Err(Error::Layers(Disabled::Stale))
        ));
        let stamp = review(&mut worker)?;
        close(&mut worker, stamp)
    }

    #[test]
    fn stop_cannot_discard_and_cancelled_review_keeps_the_exact_session() -> Result<(), String> {
        let (_scratch, config) = scratch_config()?;
        let destination = config.store.capture_new_artwork_destination(None).ok_or("missing destination")?;
        let mut worker = DocumentWorker::spawn(config, || DirectCoreOnly).map_err(|e| e.to_string())?;
        let token = open(&mut worker)?;
        let old = worker.ticket();
        assert!(matches!(worker.submit(old, Command::Stop), Err((Refusal::Busy, Command::Stop))));
        let stamp = review(&mut worker)?;
        let clean_only = Command::Commit(stamp, Leave::OnlyIfClean, Next::Close, HostWork::Settled);
        assert!(matches!(call(&mut worker, clean_only)?, Err(Error::Dirty)));
        let cancel = Command::Save(stamp, Save::Cancel, HostWork::Outstanding);
        assert!(matches!(call(&mut worker, cancel)?, Ok(Event::Saved(SaveResult::Cancelled))));
        let Ok(Event::Resumed { next, source }) = call(&mut worker, Command::Resume(stamp))? else {
            return Err("expected resume".into());
        };
        assert_ne!(next, token);
        assert_eq!(worker.ticket().generation(), Some(next));
        assert!(matches!(worker.submit(old, Command::Advance), Err((Refusal::Stale, Command::Advance))));
        // A fresh ticket cannot revive a picker from the previous input generation.
        let fresh = worker.ticket();
        let save_as = Command::Save(stamp, Save::As(Arc::clone(&destination)), HostWork::Settled);
        assert!(matches!(
            worker.submit(fresh, save_as),
            Err((Refusal::Stale, Command::Save(returned, Save::As(held), HostWork::Settled)))
                if returned == stamp && Arc::ptr_eq(&destination, &held)
        ));
        let current = Command::Save(stamp, Save::Current, HostWork::Settled);
        assert!(matches!(
            worker.submit(fresh, current),
            Err((Refusal::Stale, Command::Save(returned, Save::Current, HostWork::Settled))) if returned == stamp
        ));
        let cancelled = Command::SavePackage(stamp, None, HostWork::Outstanding);
        assert!(matches!(
            worker.submit(fresh, cancelled),
            Err((Refusal::Stale, Command::SavePackage(returned, None, HostWork::Outstanding))) if returned == stamp
        ));
        assert_eq!(worker.ticket(), fresh);
        assert_eq!(worker.pending(), 0);
        assert!(matches!(call(&mut worker, Command::Snapshot)?, Ok(Event::Snapshot(s)) if s.dirty));
        let stamp = review(&mut worker)?;
        assert!(
            matches!(call(&mut worker, Command::Resume(stamp))?, Ok(Event::Resumed { source: again, .. }) if again.ptr_eq(&source))
        );
        let stamp = review(&mut worker)?;
        close(&mut worker, stamp)?;
        assert!(source.upgrade().is_none());
        Ok(())
    }

    #[cfg(all(unix, feature = "native-viewport"))]
    #[test]
    #[ignore = "requires an editable GPU and the serial native qualification slot"]
    fn reviewed_gallery_replacement_waits_for_staging_and_worker_credit() -> Result<(), String> {
        use crate::{
            frame_publisher::FrameTask,
            gallery_view::GalleryView,
            staging::{InUse, StagingPool},
            studio_action_host::{self, CursorPolicy},
            viewport::{Completion, TargetLimits},
            viewport_runtime::{
                FrameWake,
                native::{Receipt, Renderer, Request as Frame, Worker as NativeWorker, retire_presentation},
            },
        };
        use HostWork::{Outstanding, Settled};
        type Task = FrameTask<CanvasSession>;
        type OwnerWorker = NativeWorker<Task>;
        let (_scratch, config) = scratch_config()?;
        let store = Arc::clone(&config.store);
        let limits = TargetLimits { max_edge: 65, max_bytes: 65 * 37 * 4 };
        let pool = StagingPool::new(1, 65 * 37 * 4);
        let budget = pool.clone();
        let (factory, mut actions) = studio_action_host::channel();
        let gpu = menrva_gpu::Gpu::headless().map_err(|e| format!("{e:?}"))?;
        let mut worker = OwnerWorker::spawn(config, move || {
            let gpu = gpu.clone();
            Renderer::<_, Task, _>::new(factory.host(), move || Ok(gpu), limits, budget.clone())
        })
        .map_err(|e| e.to_string())?;
        let snapshot = |worker: &mut OwnerWorker| match call(worker, Command::Snapshot)? {
            Ok(Event::Snapshot(s)) => Ok(s),
            _ => Err("missing worker snapshot".to_string()),
        };
        let save = |worker: &mut OwnerWorker, stamp| {
            let dest = store.capture_new_artwork_destination(None).ok_or("no scratch destination")?;
            match call(worker, Command::Save(stamp, Save::As(dest), Settled))? {
                Ok(Event::Saved(SaveResult::Saved { directory, stamp })) => Ok((directory, stamp)),
                _ => Err("scratch save failed".to_string()),
            }
        };
        // Prepare a distinct target through the same owner, before binding the current document.
        let first = open(&mut worker)?;
        let initial = review(&mut worker)?;
        let (target, saved) = save(&mut worker, initial)?;
        let other = Next::Replace(Start::New { width: 16, height: 12 });
        let Ok(Event::Committed { stamp, next: Some(old) }) =
            call(&mut worker, Command::Commit(saved, Leave::OnlyIfClean, other, Settled))?
        else {
            return Err("no current document".into());
        };
        assert_eq!(stamp, saved);
        assert_ne!(first, old);
        let choose = || -> Result<_, String> {
            let mut gallery = GalleryView::reviewed_rows(store.root());
            let listing = gallery.refresh().read();
            assert!(gallery.publish(listing));
            while let Some(job) = gallery.next_thumbnail() {
                assert!(gallery.publish_thumbnail(job.read()));
            }
            let key = gallery.rows().find(|row| row.artwork.dimensions() == (24, 18)).ok_or("missing target")?.token;
            assert!(gallery.select(&key));
            let row = gallery.take_open(&key).map_err(|_| "missing row review")?;
            assert_eq!(row.reviewed_path(), Some(target.as_str()));
            Ok(row)
        };
        let mut view = NativeViewport::new().map_err(|e| format!("{e:?}"))?;
        let mut bind = |worker: &mut OwnerWorker, view: &mut NativeViewport, token| -> Result<_, String> {
            let Ok(Event::Frame(Receipt::Bound { token: bound, session, binding })) =
                call(worker, Command::Frame(Frame::bind(token)))?
            else {
                return Err("native bind failed".into());
            };
            assert_eq!(bound, token);
            assert!(actions.attach(token, &session, CursorPolicy::Hidden));
            view.attach(Some(*binding)).map_err(|e| format!("{e:?}"))?;
            let witness = view.publication_binding(token, &session).map_err(|e| format!("{e:?}"))?;
            assert!(witness.live(token));
            Ok((session, witness))
        };
        let draw = |worker: &mut OwnerWorker, view: &mut NativeViewport, token| -> Result<_, String> {
            let bounds =
                gpui::Bounds::new(gpui::point(gpui::px(0.), gpui::px(0.)), gpui::size(gpui::px(37.), gpui::px(23.)));
            view.resize(bounds, 1.).map_err(|e| format!("{e:?}"))?.ok_or("missing layout")?;
            let job = view.begin().map_err(|e| format!("{e:?}"))?.ok_or("missing draw")?;
            let ticket = job.ticket();
            let Ok(Event::Frame(Receipt::Finished { token: got, delivery })) =
                call(worker, Command::Frame(Frame::draw(token, job)))?
            else {
                return Err("missing renderer delivery".into());
            };
            assert_eq!(got, token);
            assert_eq!(pool.in_use(), InUse { frames: 1, bytes: 37 * 23 * 4 });
            Ok((ticket, delivery))
        };

        let (original, witness) = bind(&mut worker, &mut view, old)?;
        let active = snapshot(&mut worker)?;
        let (current, _) = save(&mut worker, active.stamp)?;
        assert_ne!(current, target);
        // The worker receipt has returned, but its real readback still owns the only staging lease.
        let (prior, late) = draw(&mut worker, &mut view, old)?;
        let stamp = review(&mut worker)?;
        let before = snapshot(&mut worker)?;
        assert_eq!(before.stamp, stamp);
        assert_eq!(stamp.token(), old);
        assert!(view.accepts_publication(old, &witness).map_err(|e| format!("{e:?}"))?);
        assert_eq!(before.directory.as_deref(), Some(current.as_str()));
        assert!(!before.dirty);
        let retired = retire_presentation(&mut view, &pool, old, &original).map_err(|e| format!("{e:?}"))?;
        assert!(!witness.live(old));
        assert_eq!(worker.pending(), 0);
        assert_eq!(pool.in_use(), InUse { frames: 1, bytes: 37 * 23 * 4 });
        assert_eq!(retired.work(&worker), Outstanding);
        let blocked = worker.ticket();
        assert_eq!(worker.submit_gallery_open(blocked, &before, choose()?, &retired), Err(Refusal::Busy));
        assert_eq!(worker.ticket(), blocked);
        assert_eq!(view.publish(late).map_err(|e| format!("{e:?}"))?, Completion::Stale);
        assert_eq!(pool.in_use(), InUse { frames: 0, bytes: 0 });
        assert_eq!(retired.work(&worker), Settled);

        // Separately, an unread reply blocks handoff with a completely empty pool.
        let deliver = worker.link.hold_next();
        let pending = worker.ticket();
        worker.submit(pending, Command::Snapshot).map_err(|(e, _)| format!("{e:?}"))?;
        deliver()?;
        assert_eq!(worker.pending(), 1);
        assert_eq!(retired.work(&worker), Outstanding);
        let blocked = worker.ticket();
        assert_eq!(worker.submit_gallery_open(blocked, &before, choose()?, &retired), Err(Refusal::Busy));
        assert_eq!(worker.ticket(), blocked);
        let Ok(Event::Snapshot(reviewed)) = receive(&mut worker, pending)? else {
            return Err("lost the original pending reply".into());
        };
        assert_eq!(reviewed.stamp, stamp);
        assert!(original.strong_count() > 0);
        assert_eq!(retired.work(&worker), Settled);
        let issued = worker.ticket();
        worker.submit_gallery_open(issued, &reviewed, choose()?, &retired).map_err(|e| format!("{e:?}"))?;
        let Ok(Event::Committed { stamp: accepted, next: Some(next) }) = receive(&mut worker, issued)? else {
            return Err("missing reviewed replacement".into());
        };
        assert_eq!(accepted, stamp);
        assert_ne!(next, old);
        assert_ne!(next, first);
        assert_eq!(worker.ticket().generation(), Some(next));
        assert_eq!(retired.work(&worker), Outstanding);
        assert_eq!(original.strong_count(), 0);
        drop(retired);
        let fresh = worker.ticket();
        assert!(matches!(
            Frame::bind(old).submit(&mut worker, fresh, &mut FrameWake::new(next)),
            Err((Refusal::Stale, _))
        ));
        assert_eq!(worker.ticket(), fresh);
        let (source, new_binding) = bind(&mut worker, &mut view, next)?;
        assert!(!source.ptr_eq(&original));
        let loaded = snapshot(&mut worker)?;
        assert_eq!(loaded.stamp.token(), next);
        assert_eq!(loaded.directory.as_deref(), Some(target.as_str()));
        assert_eq!((loaded.width, loaded.height), (24, 18));
        assert!(!loaded.dirty);
        let (ticket, reply) = draw(&mut worker, &mut view, next)?;
        assert_ne!(ticket, prior);
        assert_eq!(view.publish(reply).map_err(|e| format!("{e:?}"))?, Completion::Accepted);
        assert!(view.acknowledged_receipt().is_none());
        let stamp = review(&mut worker)?;
        let done = retire_presentation(&mut view, &pool, next, &source).map_err(|e| format!("{e:?}"))?;
        assert!(!new_binding.live(next));
        assert_eq!(done.work(&worker), Settled);
        let close = Command::Commit(stamp, Leave::OnlyIfClean, Next::Close, done.work(&worker));
        assert!(matches!(call(&mut worker, close)?, Ok(Event::Committed { stamp: got, next: None }) if got == stamp));
        stop(&mut worker)
    }

    #[cfg(unix)]
    fn gallery_turn(
        worker: &mut Worker,
        review: &Snapshot,
        row: crate::gallery_model::OpenRequest,
        cancel: bool,
    ) -> Result<Option<Response<Infallible, Infallible>>, String> {
        let ticket = worker.ticket();
        let deliver = worker.link.hold_next();
        worker.admit_gallery_open(ticket, review, row, HostWork::Settled).map_err(|e| format!("{e:?}"))?;
        let pinned = Arc::downgrade(worker.opening.as_ref().ok_or("unretained selection")?);
        if cancel {
            assert!(worker.cancel(ticket));
        }
        assert!(matches!(worker.poll(), Ok(None)));
        deliver()?;
        // The result is already queued. Even a successful replacement cannot
        // authorize the next generation before its matching poll.
        assert!(!worker.cancel(ticket));
        assert_eq!(worker.pending(), 1);
        assert_eq!(worker.ticket().generation(), Some(review.stamp.token()));
        assert!(matches!(worker.submit(worker.ticket(), Command::Snapshot), Err((Refusal::Busy, _))));
        assert!(matches!(worker.submit(worker.ticket(), Command::Resume(review.stamp)), Err((Refusal::Busy, _))));
        assert!(matches!(worker.submit(worker.ticket(), Command::BeginRetirement), Err((Refusal::Busy, _))));
        assert!(pinned.upgrade().is_some());
        let reply = worker.poll().map_err(|e| format!("{e:?}"))?.ok_or("missing reviewed reply")?;
        assert_eq!(reply.ticket, ticket);
        assert_eq!(reply.current, worker.ticket().generation());
        assert!(worker.opening.is_none());
        assert_eq!(worker.pending(), 0);
        assert!(matches!(worker.poll(), Ok(None)));
        let result = match (cancel, reply.outcome) {
            (true, Outcome::Returned(Refusal::Cancelled, Command::OpenReviewed(open))) => {
                assert!(pinned.ptr_eq(&Arc::downgrade(&open)));
                assert_eq!(reply.current, ticket.generation());
                assert!(matches!(
                    worker.submit(worker.ticket(), Command::OpenReviewed(open)),
                    Err((Refusal::Stale, _))
                ));
                None
            }
            (false, Outcome::Ran(result)) => Some(result),
            _ => return Err("unexpected reviewed outcome".into()),
        };
        assert!(pinned.upgrade().is_none());
        Ok(result)
    }

    // The normal Gallery view issues one reviewed row. No construction of
    // document markers, synthetic history or renderer-side document access.
    #[cfg(unix)]
    #[test]
    fn reviewed_gallery_open_replaces_only_the_clean_retired_owner() -> Result<(), String> {
        use crate::gallery_view::GalleryView;
        let (_scratch, config) = scratch_config()?;
        let store = Arc::clone(&config.store);
        let mut worker = DocumentWorker::spawn(config, || DirectCoreOnly).map_err(|e| e.to_string())?;
        let snapshot = |worker: &mut Worker| -> Result<Box<Snapshot>, String> {
            match call(worker, Command::Snapshot)? {
                Ok(Event::Snapshot(s)) => Ok(s),
                _ => Err("expected a snapshot".into()),
            }
        };
        let save = |worker: &mut Worker, stamp| -> Result<String, String> {
            let dest = store.capture_new_artwork_destination(None).ok_or("missing destination")?;
            match call(worker, Command::Save(stamp, Save::As(dest), HostWork::Settled))? {
                Ok(Event::Saved(SaveResult::Saved { directory, .. })) => Ok(directory),
                _ => Err("expected a native save".into()),
            }
        };
        let choose_for = |size| -> Result<crate::gallery_model::OpenRequest, String> {
            let mut view = GalleryView::new(store.root());
            let listing = view.refresh().read();
            assert!(view.publish(listing));
            while let Some(job) = view.next_thumbnail() {
                assert!(view.publish_thumbnail(job.read()));
            }
            let token = view.rows().find(|row| row.artwork.dimensions() == size).ok_or("missing row")?.token;
            assert!(view.select(&token));
            let row = view.take_open(&token).map_err(|_| "missing review")?;
            assert!(view.take_open(&token).is_err());
            Ok(row)
        };
        let choose = || choose_for((24, 18));
        let first = open(&mut worker)?;
        let initial = snapshot(&mut worker)?.stamp;
        let file = save(&mut worker, initial)?;
        let first_review = review(&mut worker)?;
        let other = Next::Replace(Start::New { width: 16, height: 12 });
        let Ok(Event::Committed { next: Some(second), .. }) =
            call(&mut worker, Command::Commit(first_review, Leave::OnlyIfClean, other, HostWork::Settled))?
        else {
            return Err("failed to switch to the second document".into());
        };
        assert_ne!(first, second);
        let active = snapshot(&mut worker)?;
        let issued = worker.ticket();
        assert_eq!(worker.admit_gallery_open(issued, &active, choose()?, HostWork::Settled), Err(Refusal::Busy));
        assert_eq!(worker.ticket(), issued);
        let stamp = review(&mut worker)?;
        let dirty = snapshot(&mut worker)?;
        assert!(dirty.dirty);
        assert_eq!(
            worker.admit_gallery_open(worker.ticket(), &dirty, choose()?, HostWork::Settled),
            Err(Refusal::Busy)
        );
        let saved = save(&mut worker, stamp)?;
        let clean = snapshot(&mut worker)?;
        assert!(!clean.dirty);
        let stale = worker.ticket();
        let current = snapshot(&mut worker)?;
        assert_eq!(worker.admit_gallery_open(stale, &clean, choose()?, HostWork::Settled), Err(Refusal::Stale));
        let ticket = worker.ticket();
        assert_eq!(worker.admit_gallery_open(ticket, &current, choose()?, HostWork::Outstanding), Err(Refusal::Busy));
        assert_eq!(worker.ticket(), ticket);

        assert_eq!(worker.ticket().generation(), Some(second));
        // Capture only the original weak identity, never an upgraded session.
        let Ok(Event::Resumed { source, .. }) = call(&mut worker, Command::Resume(current.stamp))? else {
            return Err("missing original owner".into());
        };
        for cancel in [true, false] {
            let stamp = review(&mut worker)?;
            let before = snapshot(&mut worker)?;
            assert_eq!(stamp, before.stamp);
            if cancel {
                assert!(gallery_turn(&mut worker, &before, choose()?, true)?.is_none());
            } else {
                // Claim a fresh review of the already leased current member.
                // The actual strict opener must refuse it during preparation.
                let held = choose_for((16, 12))?;
                assert_eq!(held.reviewed_path(), Some(saved.as_str()));
                assert!(matches!(gallery_turn(&mut worker, &before, held, false)?, Some(Err(Error::InUse))));
            }
            let after = snapshot(&mut worker)?;
            assert_eq!(after.stamp, stamp);
            assert_eq!(after.directory, before.directory);
            assert_eq!(after.phase, crate::document_session::Phase::Reviewing);
            assert_eq!(
                (after.revision, after.can_undo, after.can_redo),
                (before.revision, before.can_undo, before.can_redo)
            );
            assert!(!after.dirty);
            let Ok(Event::Resumed { source: same, next }) = call(&mut worker, Command::Resume(stamp))? else {
                return Err("failed to resume original owner".into());
            };
            assert!(same.ptr_eq(&source));
            assert_ne!(next, stamp.token());
            assert_expired_review_refused(&mut worker, stamp);
            assert!(matches!(
                worker.submit(worker.ticket(), Command::History(stamp, History::Redo)),
                Err((Refusal::Stale, _))
            ));
        }

        // A prior clean review cannot discard an artwork whose binding
        // changed since publication. Re-save explicitly to a new member.
        let stamp = review(&mut worker)?;
        let before = snapshot(&mut worker)?;
        let target = choose()?;
        let edited = PathBuf::from(&saved).join("artwork.json");
        let held = edited.with_extension("held");
        fs::rename(&edited, &held).map_err(|e| e.to_string())?;
        fs::copy(&held, &edited).map_err(|e| e.to_string())?;
        assert_eq!(target.reviewed_path(), Some(file.as_str()));
        assert!(matches!(gallery_turn(&mut worker, &before, target, false)?, Some(Err(Error::Dirty))));
        let dirty = snapshot(&mut worker)?;
        assert!(dirty.dirty && dirty.stamp == stamp && dirty.directory == before.directory);
        let saved = save(&mut worker, dirty.stamp)?;
        let current = snapshot(&mut worker)?;
        let token = current.stamp.token();

        // Replace the marker with identical bytes under a new identity.
        let stale_row = choose()?;
        let marker = PathBuf::from(&file).join("artwork.json");
        let old = marker.with_extension("held");
        fs::rename(&marker, &old).map_err(|e| e.to_string())?;
        fs::copy(&old, &marker).map_err(|e| e.to_string())?;
        assert!(matches!(gallery_turn(&mut worker, &current, stale_row, false)?, Some(Err(Error::LocationChanged))));
        let retained = snapshot(&mut worker)?;
        assert_eq!(retained.stamp, current.stamp);
        assert_eq!(retained.directory.as_deref(), Some(saved.as_str()));
        assert_eq!(worker.ticket().generation(), Some(token));
        assert!(source.strong_count() > 0);

        let ticket = worker.ticket();
        let Some(Ok(Event::Committed { stamp: accepted, next: Some(third) })) =
            gallery_turn(&mut worker, &retained, choose()?, false)?
        else {
            return Err("missing replacement receipt".into());
        };
        assert_eq!(accepted, retained.stamp);
        assert_ne!(third, first);
        assert_ne!(third, second);
        assert_ne!(third, token);
        assert_eq!(source.strong_count(), 0);
        assert_eq!(worker.ticket().generation(), Some(third));
        assert!(matches!(worker.submit(ticket, Command::Snapshot), Err((Refusal::Stale, _))));
        assert_expired_review_refused(&mut worker, retained.stamp);
        assert!(matches!(
            worker.submit(worker.ticket(), Command::History(retained.stamp, History::Undo)),
            Err((Refusal::Stale, _))
        ));
        let now = snapshot(&mut worker)?;
        assert_eq!(now.directory.as_deref(), Some(file.as_str()));
        assert_eq!((now.width, now.height), (24, 18));
        assert_eq!(now.phase, crate::document_session::Phase::Active);
        assert!(!now.dirty);
        let stamp = review(&mut worker)?;
        let close = Command::Commit(stamp, Leave::OnlyIfClean, Next::Close, HostWork::Settled);
        assert!(matches!(call(&mut worker, close)?, Ok(Event::Committed { stamp: got, next: None }) if got == stamp));
        stop(&mut worker)
    }

    #[test]
    fn refusal_preserves_input_and_bad_replacement_preserves_review() -> Result<(), String> {
        let (_scratch, mut worker) = fixture()?;
        let token = open(&mut worker)?;
        let big = Command::Input(Request::Reconcile(vec![1; 33]));
        assert!(
            matches!(worker.submit(worker.ticket(), big), Err((Refusal::Invalid, Command::Input(Request::Reconcile(v)))) if v.len() == 33)
        );
        assert!(matches!(call(&mut worker, Command::Input(Request::Tick(1.)))?, Ok(Event::Input(Ok(())))));
        let second = Request::Tick(2.);
        assert!(matches!(call(&mut worker, Command::Input(second.clone()))?,
            Ok(Event::Input(Err(Refused { reason: Reject::Busy, request }))) if request == second));
        assert!(matches!(call(&mut worker, Command::Advance)?, Ok(Event::Progress(Progress::Executed))));
        assert!(matches!(
            call(&mut worker, Command::Drain { budget: 1 })?,
            Ok(Event::Drained { drain: Drain { applied: 0, stop: crate::app_actions::Stop::Empty }, blocked: None })
        ));
        let stamp = review(&mut worker)?;
        let replace = |width| {
            Command::Commit(
                stamp,
                Leave::DiscardReviewedChanges,
                Next::Replace(Start::New { width, height: 24 }),
                HostWork::Settled,
            )
        };
        assert!(matches!(call(&mut worker, replace(0))?, Err(Error::Dimensions)));
        assert_eq!(worker.ticket().generation(), Some(token));
        assert!(
            matches!(call(&mut worker, replace(16))?, Ok(Event::Committed { next: Some(new), .. }) if new != token)
        );
        let stamp = review(&mut worker)?;
        close(&mut worker, stamp)
    }
}
