//! Synthetic platform-boundary fixtures. No OS clipboard, native picker,
//! user artwork, preferences or application window is accessed.
use gpui::{App, ClipboardEntry, ClipboardItem, Image, ImageFormat, Window};
use menrva_gpui_experiment::platform_services::{
    Document, Error, Pending, Services,
    admission::{Gate, Held, Revision, Stale, selected},
    exit::{Exit, confirmed},
    lifecycle::Clearance,
    paths::{Asset, Destination},
    png::Png,
    transfer::Incoming,
};
use std::{
    cell::{Cell, RefCell},
    fs,
    future::Future,
    io,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        mpsc,
    },
};

type Check<T = ()> = Result<T, Error>;

// Public signature constraint only. A task retained by the host must own
// its receiver after the window, app, picker suggestion and handler borrows end.
fn owned<T>(_: impl Future<Output = Check<T>> + 'static) {}
const _: fn(&mut Services, &mut Window, &mut App, Document, &Path, &str) -> Check =
    |services, window, app, now, dir, name| {
        owned::<Pending<Asset>>(services.open(window, app, now)?);
        owned::<Pending<Destination>>(services.save_as(window, app, now, dir, name)?);
        owned::<Incoming>(services.clipboard(window, app, now)?);
        owned::<Pending<Clearance>>(services.request_exit(window, app, now, Exit::Quit)?);
        Ok(())
    };

fn io_error(e: io::Error) -> Error {
    Error::Storage(e.to_string())
}

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Check<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let base = std::env::temp_dir().canonicalize().map_err(io_error)?;
        for _ in 0..32 {
            let serial = NEXT.fetch_add(1, Ordering::Relaxed);
            let root = base.join(format!("menrva-platform-contract-{}-{serial}", std::process::id()));
            let mut builder = fs::DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt as _;
                builder.mode(0o700);
            }
            match builder.create(&root) {
                Ok(()) => return Ok(Self(root)),
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(io_error(e)),
            }
        }
        Err(Error::Busy)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        // Only a directory exclusively created above is ever adopted.
        let _ = fs::remove_dir_all(&self.0);
    }
}

// Valid 2 x 1 RGBA8, pixels [252,128,16,128] and [1,207,77,255].
const PNG: &[u8] = &[
    137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 1, 8, 6, 0, 0, 0, 244, 34, 127,
    138, 0, 0, 0, 17, 73, 68, 65, 84, 120, 156, 99, 248, 211, 32, 208, 192, 120, 222, 247, 63, 0, 18, 83, 4, 41, 34,
    56, 151, 132, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
];

/// Persist and reread an actual synthetic transfer. Mutate both the original
/// image and the source file after GPUI has taken its own copy.
fn clipboard_payload(root: &Scratch) -> Check<Png> {
    let path = root.0.join("clipboard.png");
    fs::write(&path, PNG).map_err(io_error)?;
    let mut original = Image { format: ImageFormat::Png, bytes: fs::read(&path).map_err(io_error)?, id: 37 };
    let mut item = ClipboardItem::new_image(&original);
    original.bytes.clear();
    fs::write(&path, b"replaced after copy").map_err(io_error)?;
    let Some(ClipboardEntry::Image(owned)) = item.entries.pop() else { return Err(Error::NoImage) };
    assert!(item.entries.is_empty());
    assert_eq!(owned.format, ImageFormat::Png);
    let png = Png::new(owned.bytes)?;
    assert_eq!(png.static_bytes()?, PNG);
    Ok(png)
}

fn bind<K: Copy + Eq, T>(gate: &mut Gate<K>, now: Revision<K>, value: T) -> Check<Held<K, T>> {
    gate.begin(now).ok_or(Error::Busy)?.process(&now, |()| Ok(value))
}

#[test]
fn one_owned_clipboard_transfer_survives_source_replacement() -> Check {
    let scratch = Scratch::new()?;
    let mut gate = Gate::default();
    let now = Revision::Canvas { session: 1_u8, edits: 10, saved: Some(8) };
    let held = bind(&mut gate, now, clipboard_payload(&scratch)?)?;
    drop(scratch);
    let worker = std::thread::spawn(move || {
        held.process(&now, |png| {
            png.static_bytes()?;
            Ok::<_, Error>(png.into_bytes())
        })
    });
    let result = worker.join().map_err(|_| Error::Disconnected)??;
    assert!(gate.begin(now).is_none());
    let mut deliveries = 0;
    result.finish(&gate, &now, |bytes| {
        assert!(gate.busy());
        assert_eq!(bytes, PNG);
        deliveries += 1;
    })?;
    assert_eq!(deliveries, 1);
    assert!(!gate.busy());
    let mut invalid = PNG.to_vec();
    invalid.pop();
    let rejected = bind(&mut gate, now, Png::new(invalid)?)?.process(&now, |png| png.static_bytes().map(|_| ()));
    assert!(matches!(rejected, Err(Error::Unsupported)));
    assert!(!gate.busy());
    Ok(())
}

#[test]
fn cancel_during_worker_processing_cannot_release_a_new_owners_ticket() -> Check {
    let mut old = Gate::default();
    let mut new = Gate::default();
    let now = Revision::<u8>::Gallery(1);
    let held = old.begin(now).ok_or(Error::Busy)?;
    let (started, ready) = mpsc::channel();
    let (resume, wait) = mpsc::channel();
    let worker = std::thread::spawn(move || {
        held.process(&now, |()| {
            started.send(()).map_err(|_| Error::Disconnected)?;
            wait.recv().map_err(|_| Error::Disconnected)?;
            Ok::<_, Error>(41_u8)
        })
    });
    ready.recv().map_err(|_| Error::Disconnected)?;
    old.cancel();
    assert!(old.begin(now).is_none());
    let current = bind(&mut new, now, 42_u8)?;
    resume.send(()).map_err(|_| Error::Disconnected)?;
    let late = worker.join().map_err(|_| Error::Disconnected)??;
    assert_eq!(late.check(&now), Err(Stale));
    let mut delivered = Vec::new();
    assert_eq!(late.finish(&new, &now, |value| delivered.push(value)), Err(Stale));
    assert!(!old.busy());
    drop(old);
    assert!(new.begin(now).is_none());
    current.finish(&new, &now, |value| delivered.push(value))?;
    assert_eq!(delivered, [42]);
    Ok(())
}

#[test]
fn cancelled_cleanup_cannot_admit_reentrant_work() -> Check {
    struct Cleanup<'a> {
        gate: &'a RefCell<Gate<u8>>,
        reentered: &'a Cell<Option<bool>>,
        file: PathBuf,
    }
    impl Drop for Cleanup<'_> {
        fn drop(&mut self) {
            self.reentered
                .set(self.gate.try_borrow_mut().ok().map(|mut gate| gate.begin(Revision::Gallery(2)).is_some()));
            let _ = fs::remove_file(&self.file);
        }
    }
    let root = Scratch::new()?;
    let file = root.0.join("unpublished.part");
    fs::write(&file, PNG).map_err(io_error)?;
    let gate = RefCell::new(Gate::default());
    let observed = Cell::new(None);
    let payload = Cleanup { gate: &gate, reentered: &observed, file: file.clone() };
    let task = bind(&mut gate.borrow_mut(), Revision::Gallery(1), payload)?;
    gate.borrow().cancel();
    drop(task);
    assert_eq!(observed.get(), Some(false));
    assert!(!file.try_exists().map_err(io_error)?);
    assert!(gate.borrow_mut().begin(Revision::Gallery(2)).is_some());
    Ok(())
}

#[test]
fn dirty_discard_is_scoped_to_the_current_revision_and_window_set() -> Check {
    let mut gate = Gate::default();
    let before = Revision::Canvas { session: 1, edits: 8, saved: Some(7) };
    let mut accepted = 0;
    let mut tried = 0;
    for action in [Exit::CloseWindow, Exit::Quit] {
        action.check_scope(true)?;
        for answer in [None, Some(0), Some(1), Some(usize::MAX)] {
            for cancelled in [false, true] {
                for sole in [false, true] {
                    for now in [
                        before,
                        Revision::Canvas { session: 1, edits: 9, saved: Some(7) },
                        Revision::Canvas { session: 2, edits: 8, saved: Some(7) },
                        Revision::Canvas { session: 1, edits: 8, saved: Some(8) },
                        Revision::Gallery(2),
                    ] {
                        let held = gate.begin(before).ok_or(Error::Busy)?;
                        if cancelled {
                            gate.cancel();
                        }
                        let result = held
                            .process(&before, |()| confirmed(before.dirty(), answer))
                            .and_then(|receipt| receipt.finish(&gate, &now, |()| action.check_scope(sole))?);
                        let expected =
                            answer == Some(1) && !cancelled && now == before && (sole || action == Exit::CloseWindow);
                        assert_eq!(result.is_ok(), expected, "{action:?} {answer:?} {cancelled} {sole} {now:?}");
                        assert!(!gate.busy());
                        tried += 1;
                        accepted += usize::from(result.is_ok());
                    }
                }
            }
        }
    }
    assert_eq!((tried, accepted), (160, 3));
    Ok(())
}

#[test]
fn rejected_picker_and_dropped_owner_cannot_consume_a_second_selection() -> Check {
    let root = Scratch::new()?;
    let mut owner = Gate::default();
    let state = Revision::<u8>::Gallery(3);
    let select = selected::<PathBuf, (), &str>;
    for (reply, error) in [
        (Ok(Ok(None)), Error::Cancelled),
        (Err(()), Error::Disconnected),
        (Ok(Err("portal unavailable")), Error::Platform("portal unavailable".into())),
    ] {
        let outcome = owner.begin(state).ok_or(Error::Busy)?.process(&state, |()| select(reply));
        assert_eq!(outcome.err(), Some(error));
        assert!(!owner.busy());
    }
    let target = root.0.join("keep.procraft");
    fs::write(&target, b"durable").map_err(io_error)?;
    let obsolete = bind(&mut owner, state, Destination::new(target.clone())?)?;
    drop(owner);
    let mut replacement = Gate::default();
    let fresh = bind(&mut replacement, state, Destination::new(target.clone())?)?;
    let mut called = false;
    let outcome = obsolete.commit(&state, |_| {
        called = true;
        Ok::<_, Error>(())
    });
    assert_eq!(outcome, Err(Error::Stale));
    assert!(!called);
    assert!(replacement.busy());
    assert_eq!(fresh.finish(&replacement, &state, |dest| dest.path().to_path_buf())?, target);
    assert_eq!(fs::read(target).map_err(io_error)?, b"durable");
    Ok(())
}

#[cfg(feature = "core-adapter")]
mod core_boundary {
    use super::*;
    use menrva_core::{CanvasSession, read_upright};
    use menrva_gpui_experiment::{
        canvas_adapter::CanvasInputOwner,
        dispatch::{AfterCancel, Progress, Reject, SessionToken, Transition},
        platform_services::{
            artwork::{self, Candidate, Canvas, Opened, Placement},
            transfer::CopySource,
        },
    };
    use std::sync::Arc;

    const _: fn(&Services, &mut Window, &mut App, Document, Pending<Candidate>) -> Check =
        |services, window, app, doc, candidate| {
            owned::<Pending<Opened>>(services.confirm_replacement(window, app, doc, candidate)?);
            Ok(())
        };

    fn rejected(e: Reject) -> Error {
        Error::Core(format!("{e:?}"))
    }

    fn barrier(
        owner: &mut CanvasInputOwner,
        token: SessionToken,
        after: AfterCancel,
    ) -> Check<Transition<CanvasSession>> {
        owner.begin_cancel(token, after).map_err(rejected)?;
        assert_eq!(owner.advance(token).map_err(rejected)?, Progress::Executed);
        // No contacts, ticks or commands were submitted to this test session.
        assert_eq!(owner.pending_actions(), 0);
        owner.finish_cancel(token).map_err(rejected)
    }

    fn detach(owner: &mut CanvasInputOwner, token: SessionToken, session: &Arc<CanvasSession>) -> Check {
        let Transition::Detached(previous) = barrier(owner, token, AfterCancel::Detach)? else {
            return Err(Error::Stale);
        };
        assert!(Arc::ptr_eq(&previous, session));
        Ok(())
    }

    #[test]
    fn decoded_png_stays_a_private_candidate_until_review() -> Check {
        let root = Scratch::new()?;
        let png = clipboard_payload(&root)?;
        let pixels = read_upright(png.static_bytes()?).map_err(|e| Error::Core(e.to_string()))?.into_rgba8();
        assert_eq!(pixels.into_raw(), [252, 128, 16, 128, 1, 207, 77, 255]);
        let file = root.0.join("candidate.png");
        fs::write(&file, png.into_bytes()).map_err(io_error)?;
        let mut gate = Gate::default();
        let before = Document::Gallery(42);
        let input = bind(&mut gate, before, Asset::single(std::slice::from_ref(&file))?)?;
        let candidate: Pending<Candidate> = artwork::open(input, before)?;
        assert!(gate.owns(&candidate));
        assert!(gate.begin(before).is_none());
        assert_eq!(candidate.finish(&gate, &Document::Gallery(43), |_| true), Err(Stale));
        assert!(!gate.busy());
        assert_eq!(fs::read(&file).map_err(io_error)?, PNG);
        assert_eq!(fs::read_dir(&root.0).map_err(io_error)?.count(), 2);
        Ok(())
    }

    #[test]
    fn unshown_canvas_cleans_up_and_resumed_token_refuses_the_old_destination() -> Check {
        let root = Scratch::new()?;
        let private = root.0.join("private");
        let target = root.0.join("preserve.procraft");
        fs::create_dir(&private).map_err(io_error)?;
        fs::write(&target, b"previous").map_err(io_error)?;
        let session = CanvasSession::new(64, 64);
        let (mut owner, token) = CanvasInputOwner::new(Arc::clone(&session), 2, 2).map_err(rejected)?;
        let mut gate = Gate::default();
        let canvas = Canvas { session: &session, token, saved: None };
        let before = canvas.document();
        assert!(before.dirty());
        assert!(!session.canvas_made());
        let save = bind(&mut gate, before, Destination::new(target.clone())?)?;
        assert!(matches!(canvas.stage(save, &private, 42, None), Err(Error::Busy)));
        assert!(!gate.busy());
        assert!(fs::read_dir(&private).map_err(io_error)?.next().is_none());

        let blocked = bind(&mut gate, before, Destination::new(private.join("collision.procraft"))?)?;
        assert!(matches!(canvas.stage(blocked, &private, 43, None), Err(Error::Unsupported)));
        let pending = bind(&mut gate, before, Destination::new(target.clone())?)?;
        let Transition::Resumed(next) = barrier(&mut owner, token, AfterCancel::ResumeSameSession)? else {
            return Err(Error::Stale);
        };
        assert_ne!(token, next);
        let resumed = Canvas { session: &session, token: next, saved: None };
        // A stale request cannot even start validating a missing private directory.
        let missing = private.join("missing");
        assert!(matches!(resumed.stage(pending, &missing, 44, None), Err(Error::Stale)));
        assert!(fs::read_dir(&private).map_err(io_error)?.next().is_none());
        assert_eq!(fs::read(&target).map_err(io_error)?, b"previous");
        assert!(resumed.document().dirty());
        assert!(!gate.busy());
        detach(&mut owner, next, &session)
    }

    #[test]
    #[ignore = "requires a qualified offscreen GPU and a serial test slot"]
    fn real_gpu_stages_without_publication_and_inserts_one_external_image() -> Check {
        let root = Scratch::new()?;
        let private = root.0.join("private");
        fs::create_dir(&private).map_err(io_error)?;
        let target = root.0.join("preserve.procraft");
        fs::write(&target, b"previous").map_err(io_error)?;
        let session = CanvasSession::new(64, 64);
        assert!(session.prepare_offscreen(), "a real offscreen GPU is required");
        let (mut owner, token) = CanvasInputOwner::new(Arc::clone(&session), 2, 2).map_err(rejected)?;
        let canvas = Canvas { session: &session, token, saved: None };
        let mut gate = Gate::default();
        assert!(!session.info().can_undo);
        let picture = bind(&mut gate, canvas.document(), clipboard_payload(&root)?)?;
        let edits = session.edits();
        let placed = canvas.paste_external(picture)?;
        assert!(matches!(placed, Placement::Layer(_)));
        assert_ne!(session.edits(), edits);
        assert_eq!(session.layers().into_iter().find(|l| l.current).map(|l| Placement::Layer(l.id)), Some(placed));
        // The initial paste queues the write and its undo step. Reading the canvas
        // can lay that step, advancing edits even though copy does not add an edit.
        // Keep the original lease's revision check: no stale bytes are deliverable.
        let before_copy = canvas.document();
        let inserted_revision = session.info().revision;
        let first = canvas.copy_png(bind(&mut gate, before_copy, CopySource::Canvas)?)?;
        let settled = canvas.document();
        assert_eq!(session.info().revision, inserted_revision);
        assert_eq!(first.check(&settled), if before_copy == settled { Ok(()) } else { Err(Stale) });
        drop(first);
        assert!(!gate.busy());
        if before_copy != settled {
            let stale = bind(&mut gate, before_copy, CopySource::Canvas)?;
            assert!(matches!(canvas.copy_png(stale), Err(Error::Stale)));
            assert!(!gate.busy());
        }

        // A new admission and real encoding from the settled document, never
        // a stale payload with a replacement revision or an OS clipboard submission.
        let now = canvas.document();
        assert_eq!(now, settled);
        let copy = canvas.copy_png(bind(&mut gate, now, CopySource::Canvas)?)?;
        copy.check(&canvas.document())?;
        assert_eq!(canvas.document(), now);
        drop(copy); // No OS clipboard submission.
        assert!(!gate.busy());
        assert!(session.info().can_undo);

        // Also exercise the desktop placement path on the real pasted layer.
        // Cancel the transform without committing a separate move to history.
        assert!(session.transform_begin().is_some());
        assert!(session.transform_open());
        let _ = session.transform_end(false);
        assert!(!session.transform_open());
        for cancel in [true, false] {
            let now = canvas.document();
            let destination = bind(&mut gate, now, Destination::new(target.clone())?)?;
            let staged = canvas.stage(destination, &private, 67, None)?;
            let checked = staged.process(&canvas.document(), |package| {
                assert_eq!(package.destination(), target);
                assert!(package.file().starts_with(&private));
                let bytes = fs::read(package.file()).map_err(io_error)?;
                assert!(bytes.starts_with(b"PK\x03\x04"));
                assert_eq!(fs::read(&target).map_err(io_error)?, b"previous");
                Ok::<_, Error>(package)
            })?;
            if cancel {
                gate.cancel();
            }
            let mut transfers = 0;
            let decision = checked.finish(&gate, &canvas.document(), |package| {
                assert!(package.file().is_file());
                transfers += 1;
            });
            assert_eq!(decision, if cancel { Err(Stale) } else { Ok(()) });
            assert_eq!(transfers, usize::from(!cancel));
            assert!(fs::read_dir(&private).map_err(io_error)?.next().is_none());
            assert_eq!(fs::read(&target).map_err(io_error)?, b"previous");
            assert_eq!(canvas.document(), now);
            assert!(canvas.document().dirty());
        }
        // Staging and copying have not added a second undo step. Inspect real
        // layer pixels and undo the one external insertion after both stage cases.
        let layer = session.copy_layer().ok_or(Error::NoImage)?;
        let (painted, tail) = layer.rgba.as_chunks::<4>();
        assert!(tail.is_empty());
        assert_eq!((layer.width, layer.height, painted.len()), (64, 64, 64 * 64));
        assert!(painted.iter().any(|px| px[3] != 0));
        let before_undo = canvas.document();
        assert!(session.undo().is_some());
        let undone = session.copy_layer().ok_or(Error::NoImage)?;
        let (clear, tail) = undone.rgba.as_chunks::<4>();
        assert!(tail.is_empty());
        assert_eq!((undone.width, undone.height, clear.len()), (64, 64, 64 * 64));
        assert!(clear.iter().all(|px| *px == [0; 4]));
        assert!(!session.info().can_undo);
        assert!(session.info().can_redo);
        assert_ne!(canvas.document(), before_undo);
        let stale = bind(&mut gate, before_undo, CopySource::Canvas)?;
        assert!(matches!(canvas.copy_png(stale), Err(Error::Stale)));
        assert!(!gate.busy());
        assert!(session.redo().is_some());
        let redone = session.copy_layer().ok_or(Error::NoImage)?;
        assert_eq!((redone.width, redone.height), (layer.width, layer.height));
        assert_eq!(redone.rgba, layer.rgba);
        assert!(session.info().can_undo);
        assert!(!session.info().can_redo);
        detach(&mut owner, token, &session)?;
        session.release_canvas();
        Ok(())
    }
}
