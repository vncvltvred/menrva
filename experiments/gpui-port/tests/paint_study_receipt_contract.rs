//! Actual document worker, renderer binding and detached paint/study client
//! receipt custody. No mocked frame, reply, snapshot, palette or material.
#![cfg(all(unix, feature = "native-viewport"))]

use menrva_core::{ArtworkStore, CanvasSession};
use menrva_gpui_experiment::{
    dispatch::Progress,
    document_session::{Error, HostWork, Leave, Next, Snapshot, Start},
    document_worker::{Command, Config, Event, Outcome, PaintStage},
    frame_publisher::FrameTask,
    native_viewport::{BindingWitness, NativeViewport},
    paint_controls::Pane,
    paint_study_worker::{Client, Delivery, Focus, Panel, Refusal},
    science_studio::{Port, Study},
    staging::StagingPool,
    studio_action_host::{self, CursorPolicy},
    viewport::TargetLimits,
    viewport_runtime::native::{Job, Receipt, Renderer, Request, Worker},
};
use std::{
    fs,
    path::PathBuf,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};

type Check<T = ()> = Result<T, String>;
type Task = FrameTask<CanvasSession>;
type FrameRequest = Request<Task>;
type Response = Event<FrameRequest, Receipt<<Task as Job>::Delivery>>;
type NativeWorker = Worker<Task>;

fn detail(error: impl std::fmt::Debug) -> String {
    format!("{error:?}")
}

// Every call captures and checks its actual worker ticket, preserving the
// serial command path. A negative result is never substituted for a reply.
fn call(worker: &mut NativeWorker, command: Command<FrameRequest>) -> Check<Result<Response, Error>> {
    let ticket = worker.ticket();
    worker.submit(ticket, command).map_err(|(error, _)| detail(error))?;
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        if let Some(reply) = worker.poll().map_err(detail)? {
            assert_eq!(reply.ticket, ticket);
            assert_eq!(reply.current, worker.ticket().generation());
            return match reply.outcome {
                Outcome::Ran(result) => Ok(result),
                Outcome::Returned(error, _) => Err(format!("Worker did not run the command: {error:?}")),
            };
        }
        if Instant::now() >= end {
            return Err("Timed out waiting for the actual terminal worker reply".into());
        }
        std::thread::park_timeout(Duration::from_millis(1));
    }
}

fn snapshot(worker: &mut NativeWorker) -> Check<Box<Snapshot>> {
    match call(worker, Command::Snapshot)? {
        Ok(Event::Snapshot(snapshot)) => Ok(snapshot),
        _ => Err("Missing active document snapshot".into()),
    }
}

struct Scratch(PathBuf);

impl Scratch {
    fn config() -> Check<(Self, Config)> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "menrva-paint-study-receipt-contract-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).map_err(|e| e.to_string())?;
        let scratch = Self(path);
        let locks = scratch.0.join("locks");
        fs::create_dir(&locks).map_err(|e| e.to_string())?;
        let gallery = scratch.0.join("gallery").into_os_string().into_string().map_err(|_| "Non-UTF8 scratch")?;
        let config =
            Config { store: ArtworkStore::open(gallery), locks, capacity: 2, request_limit: 8, weight_limit: 16 };
        Ok((scratch, config))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn issue_open(
    worker: &mut NativeWorker,
    stage: &PaintStage,
    snapshot: &Snapshot,
    panel: Panel,
) -> Check<(Client, Box<menrva_gpui_experiment::paint_study_worker::Reply>)> {
    let focus = Focus { panel, reference_index: 0, chosen_pixel: None };
    let (client, request) = Client::open(snapshot, HostWork::Settled, focus).map_err(detail)?;
    let Ok(Event::PaintStudy(reply)) = call(worker, Command::PaintStudy(request, stage.permit(HostWork::Settled)))?
    else {
        return Err("Missing real paint/study open receipt".into());
    };
    Ok((client, reply))
}

fn stage_study(
    client: &mut Client,
    port: &mut Port,
    worker: &mut NativeWorker,
    stage: &PaintStage,
    snapshot: &Snapshot,
) -> Check<Box<menrva_gpui_experiment::paint_study_worker::Reply>> {
    // The active document is empty ordinary paint. A study of a material
    // cell is intentionally refused by its actual core owner, but that
    // refusal must still be delivered only to the client who requested it.
    port.request(Study::Cell([0, 0]))?;
    let request = client.study(snapshot, HostWork::Settled).map_err(detail)?;
    assert!(client.pending());
    assert!(port.pending());
    assert!(matches!(client.study(snapshot, HostWork::Settled), Err(Refusal::Busy)));
    assert!(matches!(client.inspector(snapshot, HostWork::Settled), Err(Refusal::Busy)));
    let Ok(Event::PaintStudy(reply)) = call(worker, Command::PaintStudy(request, stage.permit(HostWork::Settled)))?
    else {
        return Err("Missing real study publication receipt".into());
    };
    Ok(reply)
}

fn current_binding(view: &mut NativeViewport, snapshot: &Snapshot, witness: &BindingWitness) -> Check {
    let token = snapshot.stamp.token();
    assert!(witness.live(token));
    assert!(view.accepts_publication(token, witness).map_err(detail)?);
    Ok(())
}

#[test]
#[ignore = "requires actual native worker offscreen GPU and serial GPU slot"]
fn cross_panel_same_stamp_and_turn_cannot_deliver_a_previous_client_receipt() -> Check {
    let (_scratch, config) = Scratch::config()?;
    let limits = TargetLimits { max_edge: 65, max_bytes: 65 * 37 * 4 };
    let pool = StagingPool::new(2, 2 * 65 * 37 * 4);
    let (factory, mut actions) = studio_action_host::channel();
    let mut worker = NativeWorker::spawn(config, move || {
        Renderer::<_, Task, _>::new(factory.host(), menrva_gpu::Gpu::headless, limits, pool.clone())
    })
    .map_err(|e| e.to_string())?;
    let Ok(Event::Opened(token)) = call(&mut worker, Command::Open(Start::New { width: 24, height: 18 }))? else {
        return Err("Missing actual new artwork".into());
    };
    let Ok(Event::Frame(receipt)) = call(&mut worker, Command::Frame(Request::bind(token)))? else {
        return Err("Missing actual native renderer receipt".into());
    };
    let stage = PaintStage::bound(&receipt).ok_or("Missing actual paint permit stage")?;
    let Receipt::Bound { token: bound, session, binding } = receipt else {
        return Err("Actual renderer bind failed".into());
    };
    assert_eq!(bound, token);
    let mut view = NativeViewport::new().map_err(detail)?;
    view.attach(Some(*binding)).map_err(detail)?;
    assert!(actions.attach(token, &session, CursorPolicy::Hidden));
    let witness = view.publication_binding(token, &session).map_err(detail)?;
    let first = snapshot(&mut worker)?;
    assert!(first.canvas_made);
    assert!(!first.private_material);

    // A Colour client opens, queues its actual read-only science turn,
    // and the worker genuinely returns a receipt. Keep the reply delayed.
    let (mut colour, opened) = issue_open(&mut worker, &stage, &first, Panel::Colour)?;
    current_binding(&mut view, &first, &witness)?;
    let Delivery::Opened { inspector, submit, mut studio } =
        colour.accept(*opened, &first, HostWork::Settled).map_err(detail)?
    else {
        return Err("Expected Colour inspector".into());
    };
    assert!(matches!(inspector.pane, Pane::Colour(_)));
    assert!(colour.inspector(&first, HostWork::Settled).map_err(detail)?.is_none());
    let old = stage_study(&mut colour, &mut studio, &mut worker, &stage, &first)?;
    assert!(colour.pending() && studio.pending());
    colour.cancel();
    drop(studio);
    drop(submit);

    // No edits or replacement document: mount different panel, same
    // actual snapshot, same token. Its second turn also has a real worker
    // receipt. Deliver the former Colour receipt instead of the Brush one.
    let unchanged = snapshot(&mut worker)?;
    assert_eq!(unchanged.stamp, first.stamp);
    let (mut brush, opened) = issue_open(&mut worker, &stage, &unchanged, Panel::Brush)?;
    current_binding(&mut view, &unchanged, &witness)?;
    let Delivery::Opened { inspector, submit, mut studio } =
        brush.accept(*opened, &unchanged, HostWork::Settled).map_err(detail)?
    else {
        return Err("Expected Brush inspector".into());
    };
    assert!(matches!(inspector.pane, Pane::Brush(_)));
    let correct_but_pending = stage_study(&mut brush, &mut studio, &mut worker, &stage, &unchanged)?;
    assert!(brush.pending() && studio.pending());
    current_binding(&mut view, &unchanged, &witness)?;
    assert!(matches!(brush.accept(*old, &unchanged, HostWork::Settled), Err(Refusal::Stale)));
    // The mismatched receipt must not unblock either current channel.
    assert!(brush.pending() && studio.pending());
    assert!(matches!(brush.inspector(&unchanged, HostWork::Settled), Err(Refusal::Busy)));
    assert!(matches!(brush.study(&unchanged, HostWork::Settled), Err(Refusal::Busy)));
    brush.cancel();
    drop(studio);
    drop(submit);
    drop(correct_but_pending);

    // A fresh mounted client can still receive its OWN real refusal, with
    // the same session and no document mutation. Matching delivery alone
    // acknowledges that the requested study was unavailable.
    let fresh = snapshot(&mut worker)?;
    assert_eq!(first.stamp, fresh.stamp);
    let (mut current, opened) = issue_open(&mut worker, &stage, &fresh, Panel::Brush)?;
    let Delivery::Opened { inspector, submit, mut studio } =
        current.accept(*opened, &fresh, HostWork::Settled).map_err(detail)?
    else {
        return Err("Missing replacement Brush inspector".into());
    };
    assert!(matches!(inspector.pane, Pane::Brush(_)));
    let next = stage_study(&mut current, &mut studio, &mut worker, &stage, &fresh)?;
    current_binding(&mut view, &fresh, &witness)?;
    let Delivery::Studied(publication) = current.accept(*next, &fresh, HostWork::Settled).map_err(detail)? else {
        return Err("Expected actual studied reply".into());
    };
    assert!(matches!(publication.result(), Some(Err(_))));
    assert!(studio.acknowledge(*publication));
    assert!(!current.pending() && !studio.pending());
    assert!(current.inspector(&fresh, HostWork::Settled).map_err(detail)?.is_none());

    // Genuine already-completed worker receipt, followed by actual
    // presentation detach. Do not use an old PaintStage as a renderer fact:
    // the binding witness is now revoked even if the document/token survives.
    let delayed = stage_study(&mut current, &mut studio, &mut worker, &stage, &fresh)?;
    let pre_detach = snapshot(&mut worker)?;
    assert_eq!(pre_detach.stamp, first.stamp);
    let old_edition = studio.published().number();
    view.attach(None).map_err(detail)?;
    assert!(!witness.live(token));
    assert!(!view.accepts_publication(token, &witness).map_err(detail)?);
    // Deliberately discard instead of handing off late current.accept.
    drop(delayed);
    assert_eq!(studio.published().number(), old_edition);
    assert!(current.pending() && studio.pending());
    current.cancel();
    drop(studio);
    drop(submit);
    drop(stage);

    assert!(matches!(call(&mut worker, Command::BeginRetirement)?, Ok(Event::Draining)));
    assert!(matches!(call(&mut worker, Command::Advance)?, Ok(Event::Progress(Progress::Executed))));
    let Ok(Event::Reviewing(stamp)) = call(&mut worker, Command::FinishRetirement)? else {
        return Err("Missing reviewed retirement stamp".into());
    };
    let close = Command::Commit(stamp, Leave::DiscardReviewedChanges, Next::Close, HostWork::Settled);
    assert!(matches!(call(&mut worker, close)?, Ok(Event::Committed { stamp: got, next: None }) if got == stamp));
    assert!(matches!(call(&mut worker, Command::Stop)?, Ok(Event::Stopped)));
    let end = Instant::now() + Duration::from_secs(15);
    while !worker.try_join().map_err(detail)? {
        if Instant::now() >= end {
            return Err("Timed out joining stopped document worker".into());
        }
        std::thread::park_timeout(Duration::from_millis(1));
    }
    assert!(session.upgrade().is_none());
    Ok(())
}
