//! Qualification of the worker-to-UI layer property receipt, not a second
//! document. The feature-gated tests use the actual serialized DocumentWorker.
//! The small transport witness uses the actual Inspector with read-only supplied
//! metadata and a call recorder, not a simulated core or native GPUI window.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::indexing_slicing)]

use menrva_gpui_experiment::{layer_inspector_view as view, layer_property_editor as property, layers_panel as flat};
use std::{
    sync::{Arc, Mutex, mpsc},
    thread,
    time::Duration,
};

fn artwork(ticket: view::Ticket) -> flat::Request {
    match ticket {
        view::Ticket::Artwork(request) => request,
        view::Ticket::Material(_) => panic!("material action must not enter the artwork worker"),
    }
}

#[cfg(feature = "core-adapter")]
fn detached(snap: Arc<flat::Snapshot>) -> property::DetachedPropertyPlan {
    // This worker-owned snapshot can be moved to an off-UI presentation
    // preparer. Neither the thread-affine Inspector nor a core session leaves
    // its owner; only the immutable receipt and its original sealed tickets.
    thread::spawn(move || property::artwork_detached("worker-property", &snap).unwrap()).join().unwrap()
}

fn bounds() -> property::TrackBounds {
    property::TrackBounds { left: 0.0, top: 0.0, width: 100.0, height: 24.0 }
}

fn choose(plan: &property::PropertyPlan, value: u8) -> flat::Request {
    artwork(plan.handle.set_percent(property::Percent::new(value).unwrap()).unwrap())
}

fn send_contract<T: Send>() {}
fn sync_contract<T: Send + Sync>() {}

#[test]
fn exact_snapshot_and_detached_tickets_are_transferable() {
    sync_contract::<Arc<flat::Snapshot>>();
    send_contract::<flat::Request>();
    send_contract::<view::Ticket>();
    send_contract::<property::DetachedPropertyPlan>();
}

struct ReadOnlyRecorder {
    supplied: flat::ReadState,
    calls: Mutex<Vec<flat::CoreCall>>,
}

impl flat::LayerSource for ReadOnlyRecorder {
    fn read_layers(&self) -> Result<flat::ReadState, flat::Disabled> {
        Ok(self.supplied.clone())
    }
    fn apply(&self, call: flat::CoreCall) -> Result<(), flat::Disabled> {
        self.calls.lock().unwrap().push(call);
        Ok(())
    }
}

fn supplied() -> flat::ReadState {
    flat::ReadState {
        revision: 31,
        model: false,
        rows: vec![flat::LayerRow {
            id: 11,
            name: "Read-only fixture".into(),
            kind: flat::Kind::Paint,
            parent: None,
            depth: 0,
            collapsed: false,
            current: true,
            picked: false,
            visible: true,
            soloed_out: false,
            locked: false,
            opacity: 0.75,
            blend: 21,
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
        modes: vec![flat::BlendChoice { id: 21, label: "Normal".into() }],
        solo: None,
        background_visible: true,
        can_add: true,
        can_undo: false,
        can_redo: false,
    }
}

// The thread creates and retains the exact real Inspector. This small
// transport witness does not reproduce DocumentWorker's sequencing or model
// mutations; those are tested by the actual feature-gated command route below.
enum Instruction {
    Publish,
    Revoke,
    Apply(flat::Request),
    Stop,
}
enum Observation {
    Snapshot(Arc<flat::Snapshot>, Box<property::DetachedPropertyPlan>),
    Revoked,
    Applied(flat::Outcome),
}

#[test]
fn owner_thread_revalidates_original_ui_local_property_ticket() {
    let (tx, rx) = mpsc::sync_channel(1);
    let (out, received) = mpsc::sync_channel(1);
    let owner = thread::spawn(move || {
        let source = Arc::new(ReadOnlyRecorder { supplied: supplied(), calls: Mutex::new(Vec::new()) });
        let mut inspector = flat::Inspector::new(&source).unwrap();
        while let Ok(command) = rx.recv() {
            let observation = match command {
                Instruction::Publish => {
                    inspector.refresh(flat::Context::Ready).unwrap();
                    let snap = inspector.shared_snapshot().unwrap();
                    let detached = property::artwork_detached("wire", &snap).unwrap();
                    Observation::Snapshot(snap, Box::new(detached))
                }
                Instruction::Revoke => {
                    inspector.invalidate();
                    Observation::Revoked
                }
                Instruction::Apply(request) => Observation::Applied(inspector.execute(request, flat::Context::Ready)),
                Instruction::Stop => break,
            };
            out.send(observation).unwrap();
        }
        source.calls.lock().unwrap().clone()
    });
    let recv = || received.recv_timeout(Duration::from_secs(2)).unwrap();
    tx.send(Instruction::Publish).unwrap();
    let Observation::Snapshot(before, delivery) = recv() else { panic!("missing publication") };
    let plan = delivery.attach();
    assert!(plan.follow_artwork(&before));
    let mut rows = view::artwork_view("wire", view::Geometry::new(310.0), &before);
    assert_eq!(property::suppress_inline_properties(&mut rows, plan.target), 5);
    plan.handle.begin_opacity(bounds(), 20.0, 8.0).unwrap();
    // Accepted input may revoke a snapshot even without a changed revision.
    tx.send(Instruction::Revoke).unwrap();
    assert!(matches!(recv(), Observation::Revoked));
    tx.send(Instruction::Publish).unwrap();
    let Observation::Snapshot(after, delivery) = recv() else { panic!("missing new publication") };
    assert_eq!(before.revision(), after.revision());
    assert_ne!(before.key(), after.key());
    assert!(!plan.follow_artwork(&after));
    assert!(matches!(plan.handle.release_opacity(bounds(), 30.0, 8.0), Err(property::Refusal::Cancelled)));

    // Independently submit a stale ticket if a delayed UI callback missed
    // cancellation. A replacement publication must never retarget it.
    let stale = before.panel_request(flat::PanelAction::AddPaint).unwrap();
    tx.send(Instruction::Apply(stale)).unwrap();
    assert!(matches!(recv(), Observation::Applied(flat::Outcome::Refused(flat::Disabled::Stale))));
    let plan = delivery.attach();
    let request = choose(&plan, 37);
    tx.send(Instruction::Apply(request)).unwrap();
    assert!(matches!(recv(), Observation::Applied(flat::Outcome::Applied)));
    assert!(matches!(plan.handle.step(1), Err(property::Refusal::AlreadySubmitted)));
    assert_eq!(after.rows().next().unwrap().data.opacity, 0.75);
    tx.send(Instruction::Stop).unwrap();
    assert_eq!(owner.join().unwrap(), vec![flat::CoreCall::Opacity(11, 0.37)]);
}

#[test]
fn model_scope_refuses_flat_property_and_history_routes() {
    let mut state = supplied();
    state.model = true;
    state.rows.clear();
    let owner = Arc::new(ReadOnlyRecorder { supplied: state, calls: Mutex::new(Vec::new()) });
    let mut inspector = flat::Inspector::new(&owner).unwrap();
    inspector.refresh(flat::Context::Ready).unwrap();
    let snap = inspector.shared_snapshot().unwrap();
    assert!(snap.model_unsupported());
    assert!(matches!(
        snap.panel_request(flat::PanelAction::Host(flat::HostRoute::History)),
        Err(flat::Disabled::ModelRequiresScope)
    ));
    assert!(matches!(property::artwork_detached("flat", &snap), Err(property::Refusal::NoCurrentRow)));
    assert!(owner.calls.lock().unwrap().is_empty());
}

#[cfg(feature = "core-adapter")]
mod worker {
    use super::*;
    use menrva_core::{ArtworkStore, CanvasSession, TouchCommand};
    use menrva_gpui_experiment::{
        app_actions::{AppActionHost, Plan, Support},
        dispatch::{ActionResult, Progress, Reject, Request, SessionToken},
        document_session::{Error, HostWork, Leave, Next, Stamp, Start},
        document_worker::{Command, Config, DocumentWorker, Event, Outcome, Refusal, WorkerHost},
    };
    use std::{
        fs,
        path::PathBuf,
        sync::atomic::{AtomicBool, AtomicU64, Ordering},
        time::Instant,
    };

    /// No real frame or pixel claim: a render-route probe reads actual core
    /// state on its owner, without sending a live session back to the UI.
    #[derive(Debug, PartialEq)]
    struct Readback {
        token: SessionToken,
        layer: Option<(u64, f32)>,
    }
    struct ProbeHost(Arc<AtomicBool>);
    impl AppActionHost for ProbeHost {
        fn supports(&self, _: Plan, _: &TouchCommand) -> Support {
            Support::Unavailable
        }
        fn apply(&mut self, _: &CanvasSession, _: Plan, _: &TouchCommand, _: bool) -> ActionResult {
            ActionResult::Refused
        }
    }
    impl WorkerHost for ProbeHost {
        type Job = ();
        type Delivery = Readback;
        fn frame(&mut self, token: SessionToken, session: &Arc<CanvasSession>, _: ()) -> Readback {
            Readback {
                token,
                layer: session.layers().into_iter().find(|row| row.current).map(|row| (row.id, row.opacity)),
            }
        }
        fn work(&self) -> HostWork {
            if self.0.load(Ordering::Acquire) { HostWork::Outstanding } else { HostWork::Settled }
        }
    }

    type Worker = DocumentWorker<(), Readback>;
    type Response = Result<Event<(), Readback>, Error>;
    struct Scratch(PathBuf);
    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn make() -> (Scratch, Worker, Arc<AtomicBool>) {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "menrva-worker-layer-contract-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        let scratch = Scratch(path);
        let locks = scratch.0.join("open");
        fs::create_dir(&locks).unwrap();
        let gallery = scratch.0.join("gallery").into_os_string().into_string().unwrap();
        let config =
            Config { store: ArtworkStore::open(gallery), locks, capacity: 2, request_limit: 2, weight_limit: 8 };
        let outstanding = Arc::new(AtomicBool::new(false));
        let work = Arc::clone(&outstanding);
        let worker = DocumentWorker::spawn(config, move || ProbeHost(Arc::clone(&work))).unwrap();
        (scratch, worker, outstanding)
    }
    fn call(worker: &mut Worker, command: Command<()>) -> Response {
        let ticket = worker.ticket();
        worker.submit(ticket, command).unwrap_or_else(|(e, _)| panic!("worker refused submission: {e:?}"));
        let end = Instant::now() + Duration::from_secs(15);
        loop {
            if let Some(reply) = worker.poll().unwrap() {
                assert_eq!(reply.ticket, ticket);
                assert_eq!(reply.current, worker.ticket().generation());
                match reply.outcome {
                    Outcome::Ran(result) => return result,
                    Outcome::Returned(reason, _) => panic!("command did not run: {reason:?}"),
                }
            }
            assert!(Instant::now() < end, "missing worker reply");
            thread::park_timeout(Duration::from_millis(1));
        }
    }
    fn open(worker: &mut Worker) -> SessionToken {
        let Ok(Event::Opened(token)) = call(worker, Command::Open(Start::New { width: 27, height: 19 })) else {
            panic!("open failed")
        };
        token
    }
    fn stamp(worker: &mut Worker) -> Stamp {
        let Ok(Event::Snapshot(snapshot)) = call(worker, Command::Snapshot) else { panic!("missing document stamp") };
        snapshot.stamp
    }
    fn read(worker: &mut Worker, at: Stamp) -> Arc<flat::Snapshot> {
        let Ok(Event::Layers { stamp, snapshot }) = call(worker, Command::Layers(at, flat::Context::Ready)) else {
            panic!("missing actual layer snapshot")
        };
        assert_eq!(stamp, at);
        snapshot
    }
    fn frame(worker: &mut Worker) -> Readback {
        let Ok(Event::Frame(readback)) = call(worker, Command::Frame(())) else {
            panic!("missing separate owner readback")
        };
        readback
    }
    fn review(worker: &mut Worker) -> Stamp {
        assert!(matches!(call(worker, Command::BeginRetirement), Ok(Event::Draining)));
        assert!(matches!(call(worker, Command::Advance), Ok(Event::Progress(Progress::Executed))));
        let Ok(Event::Reviewing(stamp)) = call(worker, Command::FinishRetirement) else {
            panic!("missing retirement review")
        };
        stamp
    }
    fn close(worker: &mut Worker, review: Stamp) {
        assert!(
            matches!(call(worker, Command::Commit(review, Leave::DiscardReviewedChanges, Next::Close, HostWork::Settled)), Ok(Event::Committed { stamp, next: None }) if stamp == review)
        );
        assert!(matches!(call(worker, Command::Stop), Ok(Event::Stopped)));
        let end = Instant::now() + Duration::from_secs(5);
        while !worker.try_join().unwrap() {
            assert!(Instant::now() < end, "owner did not stop");
            thread::park_timeout(Duration::from_millis(1));
        }
    }
    fn route(worker: &mut Worker, at: Stamp, request: flat::Request) -> Response {
        call(worker, Command::LayerAction(at, request, flat::Context::Ready))
    }

    #[test]
    fn actual_worker_accepts_one_original_property_and_separate_frame_reads_it() {
        let (_scratch, mut worker, outstanding) = make();
        let token = open(&mut worker);
        let before = stamp(&mut worker);
        assert_eq!(before.token(), token);
        let snap = read(&mut worker, before);
        let original = frame(&mut worker);
        assert_eq!(original.token, token);
        let (id, opacity) = original.layer.unwrap();
        assert_ne!(opacity, 0.37);
        let current = snap.rows().find(|row| row.data.current).unwrap();
        assert_eq!(current.key.layer(), id);
        assert_eq!(current.data.opacity, opacity);
        let plan = detached(Arc::clone(&snap)).attach();
        let saved = snap.row_request(current.key, flat::RowAction::Opacity(0.61)).unwrap();
        let mut rows = view::artwork_view("current", view::Geometry::new(310.0), &snap);
        assert_eq!(property::suppress_inline_properties(&mut rows, plan.target), 5);
        plan.handle.begin_opacity(bounds(), 92.0, 8.0).unwrap();
        // Pointer-down is UI-local: an independent future worker Frame
        // still reads the unchanged actual core row and document stamp.
        assert_eq!(frame(&mut worker).layer, Some((id, opacity)));
        assert_eq!(stamp(&mut worker), before);
        let request = artwork(plan.handle.release_opacity(bounds(), 37.0, 8.0).unwrap());
        let Ok(Event::LayerAction { stamp: after, outcome: flat::Outcome::Applied }) =
            route(&mut worker, before, request)
        else {
            panic!("actual opacity commit refused")
        };
        assert_ne!(after, before);
        assert_eq!(after.token(), token);
        assert!(matches!(plan.handle.step(1), Err(property::Refusal::AlreadySubmitted)));
        assert_eq!(frame(&mut worker).layer, Some((id, 0.37)));
        assert_eq!(snap.rows().find(|row| row.data.current).unwrap().data.opacity, opacity);
        let fresh = read(&mut worker, after);
        assert_eq!(fresh.rows().find(|row| row.data.current).unwrap().data.opacity, 0.37);
        assert!(!plan.follow_artwork(&fresh));
        // Having a new stamp must not retarget the old sealed property.
        assert!(matches!(
            route(&mut worker, after, saved),
            Ok(Event::LayerAction { outcome: flat::Outcome::Refused(flat::Disabled::Stale), .. })
        ));
        assert_eq!(frame(&mut worker).layer, Some((id, 0.37)));
        let fresh = read(&mut worker, after);
        assert!(matches!(
            fresh.panel_request(flat::PanelAction::Host(flat::HostRoute::History)),
            Err(flat::Disabled::HostRequired(flat::HostRoute::History))
        ));
        // The renderer's independent host work is also checked. Even a
        // refused command spends the original worker-specific inspector.
        let pending = choose(&detached(Arc::clone(&fresh)).attach(), 19);
        let spare = fresh
            .row_request(fresh.rows().find(|row| row.data.current).unwrap().key, flat::RowAction::Opacity(0.29))
            .unwrap();
        outstanding.store(true, Ordering::Release);
        assert!(matches!(route(&mut worker, after, pending), Err(Error::Busy)));
        outstanding.store(false, Ordering::Release);
        assert!(matches!(route(&mut worker, after, spare), Err(Error::Layers(flat::Disabled::Stale))));
        assert_eq!(frame(&mut worker).layer, Some((id, 0.37)));
        let retired = review(&mut worker);
        close(&mut worker, retired);
    }

    #[test]
    fn actual_input_and_retirement_revoke_ui_property_without_retargeting() {
        let (_scratch, mut worker, _) = make();
        let token = open(&mut worker);
        let before = stamp(&mut worker);
        let snap = read(&mut worker, before);
        let original = frame(&mut worker).layer;
        let plan = detached(Arc::clone(&snap)).attach();
        plan.handle.begin_opacity(bounds(), 12.0, 8.0).unwrap();
        let spare = snap.panel_request(flat::PanelAction::BackgroundVisibility).unwrap();
        assert!(matches!(call(&mut worker, Command::Input(Request::Tick(1.0))), Ok(Event::Input(Ok(())))));
        assert!(matches!(call(&mut worker, Command::Layers(before, flat::Context::Ready)), Err(Error::Busy)));
        assert!(matches!(call(&mut worker, Command::Advance), Ok(Event::Progress(Progress::Executed))));
        // First layer read after a no-pixel input has its own sealed epoch,
        // even when the document stamp has not changed.
        let now = stamp(&mut worker);
        let refreshed = read(&mut worker, now);
        assert_ne!(snap.key(), refreshed.key());
        assert!(!plan.follow_artwork(&refreshed));
        assert!(matches!(plan.handle.release_opacity(bounds(), 25.0, 8.0), Err(property::Refusal::Cancelled)));
        assert!(matches!(
            route(&mut worker, now, spare),
            Ok(Event::LayerAction { outcome: flat::Outcome::Refused(flat::Disabled::Stale), .. })
        ));
        assert_eq!(frame(&mut worker).layer, original);
        let last = read(&mut worker, now);
        let delayed = choose(&detached(Arc::clone(&last)).attach(), 27);
        let old_ticket = worker.ticket();
        let retired = review(&mut worker);
        assert!(matches!(
            call(&mut worker, Command::Layers(retired, flat::Context::Ready)),
            Err(Error::Dispatch(Reject::Transition))
        ));
        let Ok(Event::Resumed { next, .. }) = call(&mut worker, Command::Resume(retired)) else {
            panic!("resume failed")
        };
        assert_ne!(next, token);
        let Err((Refusal::Stale, Command::LayerAction(at, request, context))) =
            worker.submit(old_ticket, Command::LayerAction(now, delayed, flat::Context::Ready))
        else {
            panic!("old transport ticket admitted")
        };
        assert_eq!(at, now);
        assert_eq!(context, flat::Context::Ready);
        assert!(matches!(route(&mut worker, at, request), Err(Error::Dispatch(Reject::Stale))));
        let new_stamp = stamp(&mut worker);
        assert_eq!(new_stamp.token(), next);
        let new_view = read(&mut worker, new_stamp);
        assert_ne!(new_view.key(), last.key());
        assert_eq!(frame(&mut worker).layer, original);
        let retired = review(&mut worker);
        close(&mut worker, retired);
    }
}
