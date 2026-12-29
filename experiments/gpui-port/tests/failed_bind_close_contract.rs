//! Real limited-device refusal and retained owner; no mounted GPUI window is implied.
//! cargo test --locked --features native-viewport --test failed_bind_close_contract -- --ignored --exact failed_canvas_close_refuses_twice_and_retains_the_same_session

#![cfg(all(unix, feature = "native-viewport"))]

use menrva_core::{ArtworkStore, CanvasSession};
use menrva_gpu::{Gpu, GpuError, wgpu};
use menrva_gpui_experiment::{
    app_actions::Stop,
    dispatch::Progress,
    document_session::{Error, HostWork, Leave, Next, Phase, Snapshot, Stamp, Start},
    document_worker::{Command, Config, Event, Outcome},
    frame_publisher::{FrameTask, Reply},
    native_viewport::SourceError,
    staging::{InUse, StagingPool},
    studio_action_host::channel,
    viewport::TargetLimits,
    viewport_runtime::native::{Receipt, Refused, Renderer, Request, Worker},
};
use std::{
    fs,
    os::unix::fs::DirBuilderExt,
    path::PathBuf,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

type Task = FrameTask<CanvasSession>;
type Response = Event<Request<Task>, Receipt<Reply<SourceError>>>;
type Check<T = ()> = Result<T, String>;

const WIDTH: u32 = 1500;
const HEIGHT: u32 = 64;
const DEVICE_EDGE: u32 = 1024;

fn detail(e: impl std::fmt::Debug) -> String {
    format!("{e:?}")
}

struct Scratch(PathBuf);

impl Scratch {
    fn new() -> Check<Self> {
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).map_err(detail)?.as_nanos();
        let path = std::env::temp_dir().join(format!("menrva-failed-bind-{}-{stamp}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&path).map_err(detail)?;
        Ok(Self(path))
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn call(worker: &mut Worker<Task>, command: Command<Request<Task>>) -> Check<Result<Response, Error>> {
    let ticket = worker.ticket();
    worker.submit(ticket, command).map_err(|(e, _)| detail(e))?;
    let limit = Instant::now() + Duration::from_secs(60);
    loop {
        if let Some(reply) = worker.poll().map_err(detail)? {
            assert_eq!(reply.ticket, ticket);
            assert_eq!(reply.current, worker.ticket().generation());
            assert_eq!(worker.pending(), 0);
            return match reply.outcome {
                Outcome::Ran(result) => Ok(result),
                Outcome::Returned(reason, _) => Err(detail(reason)),
            };
        }
        if Instant::now() >= limit {
            return Err("document receipt timeout".into());
        }
        thread::park_timeout(Duration::from_millis(1));
    }
}

fn send(worker: &mut Worker<Task>, command: Command<Request<Task>>) -> Check<Response> {
    call(worker, command)?.map_err(detail)
}

fn snapshot(worker: &mut Worker<Task>) -> Check<Box<Snapshot>> {
    let Event::Snapshot(value) = send(worker, Command::Snapshot)? else {
        return Err("missing snapshot".into());
    };
    Ok(value)
}

fn review(worker: &mut Worker<Task>) -> Check<Stamp> {
    assert!(matches!(send(worker, Command::BeginRetirement)?, Event::Draining));
    assert!(matches!(send(worker, Command::Advance)?, Event::Progress(Progress::Executed)));
    // No native pointer was admitted, so real touch cancellation returns no action.
    let Event::Drained { drain, blocked } = send(worker, Command::Drain { budget: 16 })? else {
        return Err("missing drain".into());
    };
    assert!(blocked.is_none());
    assert_eq!(drain.applied, 0);
    assert_eq!(drain.stop, Stop::Empty);
    assert!(matches!(send(worker, Command::Advance)?, Event::Progress(Progress::AwaitingQuiescence)));
    let Event::Reviewing(stamp) = send(worker, Command::FinishRetirement)? else {
        return Err("missing review".into());
    };
    Ok(stamp)
}

fn unchanged(expected: &Snapshot, actual: &Snapshot) {
    assert_eq!((actual.width, actual.height), (WIDTH, HEIGHT));
    assert_eq!(actual.title, expected.title);
    assert_eq!(actual.current_layer, expected.current_layer);
    assert_eq!(actual.stamp.edits(), expected.stamp.edits());
    assert_eq!(actual.stamp.recovery(), expected.stamp.recovery());
    assert_eq!(actual.directory, None);
    assert!(actual.dirty && !actual.canvas_made && !actual.can_undo && !actual.can_redo);
    assert_eq!(actual.busy.canvas_error, expected.busy.canvas_error);
}

#[test]
#[ignore = "requires a real limited native Vulkan/other qualified GPU; requested runs fail on missing device"]
fn failed_canvas_close_refuses_twice_and_retains_the_same_session() -> Check {
    // Shipping canvas_ahead::tests uses this same 1024-pixel GPU limit with
    // a 1500 x 64 document; Canvas::make refuses before allocating its textures.
    let scratch = Scratch::new()?;
    let locks = scratch.0.join("open");
    let gallery = scratch.0.join("gallery");
    fs::create_dir(&locks).map_err(detail)?;
    let config = Config {
        store: ArtworkStore::open(gallery.to_str().ok_or("Gallery path")?.to_owned()),
        locks,
        capacity: 2,
        request_limit: 8,
        weight_limit: 32,
    };
    let pool = StagingPool::new(2, 64 * 1024);
    let worker_pool = pool.clone();
    let limits = TargetLimits { max_edge: 128, max_bytes: 64 * 1024 };
    let (factory, actions) = channel();
    let mut worker = Worker::<Task>::spawn(config, move || {
        Renderer::<_, Task, _>::new(
            factory.host(),
            || {
                let gpu = Gpu::headless_limited(wgpu::Limits {
                    max_texture_dimension_2d: DEVICE_EDGE,
                    ..wgpu::Limits::downlevel_defaults()
                })?;
                if gpu.max_texture_size() != DEVICE_EDGE {
                    return Err(GpuError::Failed("qualification device did not honor the limit".into()));
                }
                Ok(gpu)
            },
            limits,
            worker_pool.clone(),
        )
    })
    .map_err(detail)?;
    let Event::Opened(mut token) = send(&mut worker, Command::Open(Start::New { width: WIDTH, height: HEIGHT }))?
    else {
        return Err("missing opening receipt".into());
    };
    let initial = snapshot(&mut worker)?;
    assert_eq!((initial.width, initial.height), (WIDTH, HEIGHT));
    assert!(initial.dirty && !initial.canvas_made);
    assert!(initial.busy.canvas_error.is_none());
    match send(&mut worker, Command::Frame(Request::bind(token)))? {
        Event::Frame(Receipt::BindFailed { token: actual, error: SourceError::CanvasUnavailable }) => {
            assert_eq!(actual, token);
        }
        Event::Frame(Receipt::BindFailed { error, .. }) => {
            return Err(format!("expected real canvas creation refusal, not device initialization failure: {error:?}"));
        }
        _ => return Err("expected failed bind receipt".into()),
    }
    assert!(actions.snapshot(token).is_none());
    let failed = snapshot(&mut worker)?;
    assert_eq!(failed.stamp.edits(), initial.stamp.edits());
    assert_eq!(failed.busy.canvas_error, Some(GpuError::TooLarge(WIDTH, HEIGHT, DEVICE_EDGE).to_string()));
    assert!(!failed.canvas_made);
    let mut identity: Option<std::sync::Weak<CanvasSession>> = None;
    for _ in 0..2 {
        assert!(matches!(
            send(&mut worker, Command::Frame(Request::bind(token)))?,
            Event::Frame(Receipt::Unstarted { token: actual, reason: Refused::PreviousBindFailed, cancelled: None }) if actual == token
        ));
        let stamp = review(&mut worker)?;
        let reviewed = snapshot(&mut worker)?;
        assert_eq!(reviewed.phase, Phase::Reviewing);
        assert_eq!(reviewed.stamp, stamp);
        unchanged(&failed, &reviewed);

        // Presentation was never bound; no pending frame or host action can
        // make this a successful commit. Only the reviewed core error blocks it.
        assert_eq!(pool.in_use(), InUse { frames: 0, bytes: 0 });
        assert_eq!(worker.ticket().generation(), Some(token));
        assert!(matches!(
            call(&mut worker, Command::Commit(stamp, Leave::DiscardReviewedChanges, Next::Close, HostWork::Settled))?,
            Err(Error::Busy)
        ));
        let retained = snapshot(&mut worker)?;
        assert_eq!(retained.stamp, stamp);
        assert_eq!(retained.phase, Phase::Reviewing);
        unchanged(&failed, &retained);
        assert_eq!(worker.ticket().generation(), Some(token));

        // Model the old shell's resume-on-refusal, not a recommended retry.
        // A generation change cannot recover this renderer or erase core error.
        let Event::Resumed { next, source } = send(&mut worker, Command::Resume(stamp))? else {
            return Err("refused close did not retain the session".into());
        };
        assert_ne!(next, token);
        assert!(source.strong_count() > 0);
        if let Some(old) = &identity {
            assert!(old.ptr_eq(&source), "same retained session Arc");
        }
        identity = Some(source);
        token = next;
        let resumed = snapshot(&mut worker)?;
        assert_eq!(resumed.phase, Phase::Active);
        unchanged(&failed, &resumed);
        assert!(actions.snapshot(token).is_none());
    }

    // Only synthetic test teardown: the real core never admitted the close.
    // Explicit production abandonment belongs to the shell consent owner.
    let identity = identity.ok_or("missing retained identity")?;
    drop(worker);
    let end = Instant::now() + Duration::from_secs(60);
    while identity.strong_count() != 0 && Instant::now() < end {
        thread::park_timeout(Duration::from_millis(1));
    }
    assert_eq!(identity.strong_count(), 0);
    Ok(())
}
