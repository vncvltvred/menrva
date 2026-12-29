//! Qualification of the opt-in StudioActionHost on actual shared-core state
//! and the worker renderer's binding receipts, not the mounted GPUI shell.
// Independent synthetic source/expected byte oracle: 8 × 6 two uniform
// halves, one left blue and one deliberately replaced on the right.
fn two_colours(w: u32, h: u32, right: [u8; 4]) -> Vec<u8> {
    (0..h).flat_map(|_| (0..w).flat_map(move |x| if x < w / 2 { [0, 0, 255, 255] } else { right })).collect()
}

#[test]
fn independent_two_region_oracle_only_replaces_the_right_half() {
    let source = two_colours(8, 6, [255, 255, 0, 255]);
    let expected = two_colours(8, 6, [255, 0, 0, 255]);
    let (a, atail) = source.as_chunks::<4>();
    let (b, btail) = expected.as_chunks::<4>();
    assert!(atail.is_empty() && btail.is_empty());
    assert_eq!(a.len(), 48);
    assert_eq!(b.len(), 48);
    let mut changed = 0;
    for (i, (original, next)) in a.iter().zip(b).enumerate() {
        if i % 8 < 4 {
            assert_eq!(*original, [0, 0, 255, 255]);
            assert_eq!(*next, *original);
        } else {
            assert_eq!(*original, [255, 255, 0, 255]);
            assert_eq!(*next, [255, 0, 0, 255]);
            changed += 1;
        }
    }
    assert_eq!(changed, 24);
}

#[cfg(feature = "core-adapter")]
mod core_contract {
    #[cfg(feature = "native-viewport")]
    use super::two_colours;

    use menrva_core::{CanvasSession, ToolKind, TouchCommand};
    use menrva_gpui_experiment::{
        app_actions::{AppActionHost, AppActionSink, BlockReason, Route, Support, plan},
        canvas_adapter::CanvasInputOwner,
        dispatch::{ActionResult, ActionSink, AfterCancel, Progress, Reject, Transition},
        document_session::HostWork,
        document_worker::WorkerHost,
        studio_action_host::{CursorPolicy, channel},
    };
    use std::sync::Arc;

    type Check<T = ()> = Result<T, String>;

    fn detail(e: impl std::fmt::Debug) -> String {
        format!("{e:?}")
    }

    fn actions() -> [(TouchCommand, Route); 13] {
        use TouchCommand::*;
        [
            (Fit, Route::DirectCore),
            (RecolorMoved { x: 2.5, y: 3.5 }, Route::DirectCore),
            (RecolorTapped { x: 4.5, y: 5.5 }, Route::DirectCore),
            (Cursor { x: 8.5, y: 7.5 }, Route::Cursor),
            (PenHovers { x: 9.5, y: 6.5 }, Route::Cursor),
            (CursorGone, Route::Cursor),
            (StrokeEnded, Route::StrokeNotice),
            (StrokeTool { tool: Some(ToolKind::Erase) }, Route::FrameRead),
            (ViewMoved, Route::FrameRead),
            (ViewSettles, Route::FrameRead),
            (BrushChanged, Route::FrameRead),
            (FreehandChanged, Route::FrameRead),
            (PicturesArranged, Route::FrameRead),
        ]
    }

    fn contrast(scale: f32) -> CursorPolicy {
        CursorPolicy::Contrast { pixels_per_point: scale, painting: true, hovering: true, pressing_from_afar: false }
    }

    #[test]
    fn real_unshown_admission_is_not_success_and_stale_foreign_owners_cannot_publish() -> Check {
        let (factory, mut view) = channel();
        let a = CanvasSession::new(31, 19);
        let b = CanvasSession::new(31, 19);
        let (mut owner, token) = CanvasInputOwner::new(a.clone(), 4, 16).map_err(detail)?;
        let (_other, foreign) = CanvasInputOwner::new(b.clone(), 4, 16).map_err(detail)?;
        let a_weak = Arc::downgrade(&a);
        assert!(!view.attach(token, &a_weak, CursorPolicy::Hidden), "no host yet");
        let mut host = factory.host();
        let duplicate = factory.host();
        assert_eq!(host.work(), HostWork::Settled);
        assert_eq!(duplicate.work(), HostWork::Outstanding);
        assert!(!view.attach(token, &a_weak, contrast(0.)));
        assert!(!view.attach(token, &a_weak, contrast(f32::NAN)));
        let expired = {
            let gone = CanvasSession::new(1, 1);
            Arc::downgrade(&gone)
        };
        assert!(!view.attach(token, &expired, CursorPolicy::Hidden));
        assert!(view.attach(token, &a_weak, CursorPolicy::Hidden));
        assert!(!view.attach(foreign, &Arc::downgrade(&b), CursorPolicy::Hidden));
        let revision = a.info().revision;
        let edits = a.edits();
        let layers = a.layers();

        for (command, route) in actions() {
            assert_eq!(plan(&command).route, route);
            assert_eq!(host.supports(plan(&command), &command), Support::Ready);
            assert_eq!(duplicate.supports(plan(&command), &command), Support::Unavailable);
            assert_eq!(host.apply(&b, plan(&command), &command, true), ActionResult::Refused);
            // Ready describes the route, not the absent editable canvas.
            assert_eq!(host.apply(&a, plan(&command), &command, true), ActionResult::Refused);
            assert!(view.snapshot(token).is_none());
        }
        assert_eq!(host.apply(&a, plan(&TouchCommand::Undo), &TouchCommand::Fit, true), ActionResult::Refused);
        let mut sink = AppActionSink::new(&a, host);
        for command in [
            TouchCommand::Undo,
            TouchCommand::Redo,
            TouchCommand::SelectionChanged,
            TouchCommand::ClearLayer,
            TouchCommand::ToolChanged,
            TouchCommand::GuideChanged,
            TouchCommand::Cursor { x: f32::NAN, y: 0. },
            TouchCommand::RecolorTapped { x: 0., y: f32::INFINITY },
        ] {
            assert_eq!(sink.handle(&a, &command, false), ActionResult::Refused);
            assert_eq!(sink.blocked().map(|b| b.reason), Some(BlockReason::Unavailable));
        }
        assert_eq!(sink.handle(&b, &TouchCommand::Fit, true), ActionResult::Refused);
        assert_eq!(sink.blocked().map(|b| b.reason), Some(BlockReason::ForeignSession));
        assert_eq!(sink.handle(&a, &TouchCommand::Fit, true), ActionResult::Refused);
        assert_eq!(sink.blocked().map(|b| b.reason), Some(BlockReason::Refused));
        assert_eq!(a.edits(), edits);
        assert_eq!(a.info().revision, revision);
        assert_eq!(a.layers(), layers);
        assert!(view.snapshot(token).is_none());

        // Genuine serialized cancellation and resume of this exact Arc, not a
        // synthetic generation value. A foreign source is never substituted.
        owner.begin_cancel(token, AfterCancel::ResumeSameSession).map_err(detail)?;
        assert_eq!(owner.advance(token), Ok(Progress::Executed));
        assert_eq!(owner.pending_actions(), 0);
        let Transition::Resumed(next) = owner.finish_cancel(token).map_err(detail)? else {
            return Err("missing genuine resume".into());
        };
        assert_ne!(next, token);
        assert_eq!(owner.advance(token), Err(Reject::Stale));
        assert!(!view.resumed(token, next, &Arc::downgrade(&b)));
        assert!(view.resumed(token, next, &a_weak));
        assert!(!view.set_cursor(token, CursorPolicy::Hidden));
        assert!(view.set_cursor(next, contrast(1.)));
        assert!(!view.resumed(token, next, &a_weak));
        assert!(view.snapshot(token).is_none());
        assert!(view.snapshot(next).is_none());

        // Dropping the original host invalidates its presentation. A fresh
        // host can attach a different Arc without borrowing the old token.
        drop(sink);
        assert!(view.snapshot(next).is_none());
        let mut fresh = factory.host();
        assert!(view.attach(foreign, &Arc::downgrade(&b), CursorPolicy::Hidden));
        assert_eq!(fresh.apply(&a, plan(&TouchCommand::Fit), &TouchCommand::Fit, true), ActionResult::Refused);
        drop(view);
        assert_eq!(fresh.supports(plan(&TouchCommand::Fit), &TouchCommand::Fit), Support::Unavailable);
        assert_eq!(fresh.work(), HostWork::Outstanding);
        Ok(())
    }

    #[cfg(feature = "native-viewport")]
    mod editable {
        use super::*;
        use menrva_core::{
            PenSample, PointerKind, SelectKind, SelectTouch, SelectionJoin, ThumbnailImage, read_upright,
        };
        use menrva_gpu::Gpu;
        use menrva_gpui_experiment::{
            app_actions::Stop,
            studio_action_host::{Snapshot as ActionSnapshot, StudioActionHost},
        };
        use std::{
            fs::{self, DirBuilder},
            io::ErrorKind,
            path::{Path, PathBuf},
            sync::atomic::{AtomicU64, Ordering},
            time::{SystemTime, UNIX_EPOCH},
        };
        struct Scratch(PathBuf);

        impl Scratch {
            fn new() -> Check<Self> {
                static N: AtomicU64 = AtomicU64::new(0);
                let time = SystemTime::now().duration_since(UNIX_EPOCH).map_err(detail)?.as_nanos();
                for _ in 0..32 {
                    let path = std::env::temp_dir().join(format!(
                        "menrva-studio-action-contract-{}-{time}-{}",
                        std::process::id(),
                        N.fetch_add(1, Ordering::Relaxed)
                    ));
                    let mut dir = DirBuilder::new();
                    #[cfg(unix)]
                    {
                        use std::os::unix::fs::DirBuilderExt;
                        dir.mode(0o700);
                    }
                    match dir.create(&path) {
                        Ok(()) => return Ok(Self(path)),
                        Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                        Err(e) => return Err(detail(e)),
                    }
                }
                Err("exclusive fixture directory unavailable".into())
            }
            fn child(&self, name: &str) -> PathBuf {
                self.0.join(name)
            }
        }

        impl Drop for Scratch {
            fn drop(&mut self) {
                if let Err(e) = fs::remove_dir_all(&self.0) {
                    eprintln!("fixture cleanup: {e}");
                }
            }
        }

        struct Lease(Arc<CanvasSession>);

        impl Drop for Lease {
            fn drop(&mut self) {
                self.0.release_canvas();
            }
        }

        fn gpu() -> Check<Gpu> {
            Gpu::headless().map_err(|e| format!("required editable GPU unavailable: {e:?}"))
        }
        fn show(s: &CanvasSession, gpu: &Gpu, width: u32, height: u32) {
            s.use_gpu(gpu.clone());
            s.show_in(width, height);
            s.set_display_scale(1.);
            s.set_reduce_motion(true);
            s.fit_view();
            assert!(s.canvas_made(), "editable canvas not made");
            assert!(s.info().error.is_none());
        }

        fn applied(
            sink: &mut AppActionSink<StudioActionHost>,
            s: &Arc<CanvasSession>,
            view: &menrva_gpui_experiment::studio_action_host::ActionView,
            token: menrva_gpui_experiment::dispatch::SessionToken,
            action: &TouchCommand,
            last: bool,
        ) -> Check<Arc<ActionSnapshot>> {
            let previous = view.snapshot(token).map_or(0, |snapshot| snapshot.sequence);
            assert_eq!(sink.handle(s, action, last), ActionResult::Applied, "{action:?}");
            assert!(sink.blocked().is_none());
            let now = view.snapshot(token).ok_or("no synchronous action receipt")?;
            assert_eq!(now.sequence, previous + 1);
            assert_eq!(now.token, token);
            assert_eq!(now.last, plan(action));
            assert_eq!(now.last_in_batch, last);
            Ok(now)
        }

        fn apply_batch(
            sink: &mut AppActionSink<StudioActionHost>,
            s: &Arc<CanvasSession>,
            view: &menrva_gpui_experiment::studio_action_host::ActionView,
            token: menrva_gpui_experiment::dispatch::SessionToken,
            batch: &[TouchCommand],
        ) -> Check {
            for (index, action) in batch.iter().enumerate() {
                let _ = applied(sink, s, view, token, action, index + 1 == batch.len())?;
            }
            Ok(())
        }

        fn current(s: &CanvasSession) -> Check<u64> {
            s.layers().into_iter().find(|row| row.current).map(|row| row.id).ok_or("missing layer".into())
        }

        fn screen(s: &CanvasSession, x: f32, y: f32) -> Check<(f32, f32)> {
            let [a, b, c, d, e, f]: [f32; 6] = s.view_matrix().try_into().map_err(|_| "missing view matrix")?;
            assert!((a * d - b * c).abs() > 0.);
            Ok((a * x + c * y + e, b * x + d * y + f))
        }

        fn pen((x, y): (f32, f32), time_ms: f64) -> Vec<PenSample> {
            vec![PenSample { x, y, pressure: 1., tilt: 0., orientation: 0., time_ms, roll: 0. }]
        }

        #[test]
        #[ignore = "requires a real native-viewport editable GPU, no silent skip"]
        fn actual_cursor_fit_notifications_and_refusals_keep_history_on_the_canvas() -> Check {
            let device = gpu()?;
            let lease = Lease(CanvasSession::new(32, 24));
            let s = &lease.0;
            show(s, &device, 256, 192);
            let (factory, mut view) = channel();
            let host = factory.host();
            let (_owner, token) = CanvasInputOwner::new(s.clone(), 4, 16).map_err(detail)?;
            assert!(view.attach(token, &Arc::downgrade(s), contrast(1.)));
            let mut sink = AppActionSink::new(s, host);
            let id = current(s)?;
            s.set_tool(ToolKind::Paint);
            s.set_brush_size(0.65);
            s.set_brush_opacity(0.42);
            let before = s.edits();
            let own = s.info();
            let (x, y) = screen(s, 16., 12.)?;

            let snapshot = applied(&mut sink, s, &view, token, &TouchCommand::PenHovers { x, y }, false)?;
            assert!(snapshot.cursor_visible);
            assert_eq!(snapshot.info.size.to_bits(), own.size.to_bits());
            assert_eq!(snapshot.info.opacity.to_bits(), own.opacity.to_bits());
            assert_eq!(sink.host_mut().work(), HostWork::Outstanding);
            assert!(!view.set_cursor(token, CursorPolicy::Hidden));
            let snapshot = applied(&mut sink, s, &view, token, &TouchCommand::CursorGone, true)?;
            assert!(!snapshot.cursor_visible);
            assert!(view.set_cursor(token, CursorPolicy::Hidden));
            let hidden = applied(&mut sink, s, &view, token, &TouchCommand::Cursor { x, y }, true)?;
            assert!(!hidden.cursor_visible);
            assert_eq!(sink.host_mut().work(), HostWork::Settled);

            let borrow =
                applied(&mut sink, s, &view, token, &TouchCommand::StrokeTool { tool: Some(ToolKind::Erase) }, true)?;
            assert_eq!(borrow.borrowed_tool, Some(ToolKind::Erase));
            assert_eq!(s.info().tool, ToolKind::Paint, "notice is not a tool setter");
            let reset = applied(&mut sink, s, &view, token, &TouchCommand::StrokeTool { tool: None }, true)?;
            assert_eq!(reset.borrowed_tool, None);
            let brush = applied(&mut sink, s, &view, token, &TouchCommand::BrushChanged, true)?;
            assert_eq!(
                (brush.info.size.to_bits(), brush.info.opacity.to_bits()),
                (own.size.to_bits(), own.opacity.to_bits())
            );

            // Fit is the actual core transition; notifications only reread
            // where it is now. Assert no new document or independent view.
            let _ = applied(&mut sink, s, &view, token, &TouchCommand::Fit, true)?;
            assert!(s.view_moving());
            let moved = applied(&mut sink, s, &view, token, &TouchCommand::ViewMoved, false)?;
            let v = moved.view.ok_or("missing view")?;
            assert_eq!(v.matrix.as_slice(), s.view_matrix());
            assert_eq!(v.moving, s.view_moving());
            s.fit_view();
            let settled = applied(&mut sink, s, &view, token, &TouchCommand::ViewSettles, true)?;
            assert!(!settled.view.ok_or("missing settled view")?.moving);
            let picture_notice = applied(&mut sink, s, &view, token, &TouchCommand::PicturesArranged, true)?;
            assert_eq!(picture_notice.info.revision, s.info().revision);
            assert_eq!(s.edits(), before);

            // FreehandChanged is a read of actual in-progress points, not a
            // SelectionChanged acknowledgement. A full tool close is not
            // implied by consuming this one supported route.
            s.set_touch_selecting(Some(SelectTouch {
                kind: SelectKind::Freehand,
                join: SelectionJoin::Add,
                threshold: 0.5,
            }));
            let p0 = screen(s, 8., 6.)?;
            let p1 = screen(s, 16., 6.)?;
            let p2 = screen(s, 16., 14.)?;
            let mut count = 0;
            // Advance one real core call, then synchronously consume its
            // complete eligible command batch before the next input call.
            let mut observe = |batch: &[TouchCommand]| -> Check {
                let path = s.freehand_path();
                for (index, action) in batch.iter().enumerate() {
                    let read = applied(&mut sink, s, &view, token, action, index + 1 == batch.len())?;
                    if matches!(action, TouchCommand::FreehandChanged) {
                        count += 1;
                        let freehand = read.freehand.as_ref().ok_or("missing freehand path")?;
                        assert_eq!(freehand.path, path);
                        assert_eq!(freehand.selected, s.has_selection());
                    }
                }
                Ok(())
            };
            observe(&s.touch_down(19, PointerKind::Mouse, pen(p0, 1000.0)))?;
            observe(&s.touch_move(19, pen(p1, 1030.0)))?;
            observe(&s.touch_move(19, pen(p2, 1060.0)))?;
            assert!(count > 0, "actual core must have emitted the freehand notice");
            let paths = s.freehand_path();
            assert!(paths.len() >= 4 && paths.len().is_multiple_of(2));
            // The complete selection-close route is intentionally unsupported.
            // On private fixture cancellation, refuse an unimplemented
            // terminal notification instead of acknowledging or replaying it.
            let cancelled = s.touch_cancel();
            for (index, action) in cancelled.iter().enumerate() {
                if sink.host_mut().supports(plan(action), action) == Support::Ready {
                    let _ = applied(&mut sink, s, &view, token, action, index + 1 == cancelled.len())?;
                } else {
                    assert_eq!(sink.handle(s, action, index + 1 == cancelled.len()), ActionResult::Refused);
                    break;
                }
            }
            s.set_touch_selecting(None);
            let before_locked = s.edits();
            assert!(s.set_layer_locked(id, true));
            assert!(s.why_unpainted().is_some());
            let n = view.snapshot(token).ok_or("missing pre-refusal snapshot")?.sequence;
            assert_eq!(sink.handle(s, &TouchCommand::StrokeEnded, true), ActionResult::Refused);
            assert_eq!(sink.blocked().map(|b| b.reason), Some(BlockReason::Refused));
            assert_eq!(view.snapshot(token).ok_or("lost snapshot")?.sequence, n);
            assert!(s.edits() > before_locked);
            let locked = s.edits();
            assert_eq!(sink.handle(s, &TouchCommand::RecolorMoved { x, y }, true), ActionResult::Refused);
            assert_eq!(sink.handle(s, &TouchCommand::SelectionChanged, true), ActionResult::Refused);
            assert_eq!(s.edits(), locked);
            assert_eq!(device.errors(), 0);
            Ok(())
        }

        // Deterministic fault injection *outside* the real host, after its
        // synchronous effect completed. Only its receipt is lost; no mocked
        // core mutation or unsupported action acknowledgement is introduced.
        struct LostReceipt {
            actual: StudioActionHost,
            calls: usize,
        }
        impl AppActionHost for LostReceipt {
            fn supports(&self, p: menrva_gpui_experiment::app_actions::Plan, a: &TouchCommand) -> Support {
                self.actual.supports(p, a)
            }
            fn apply(
                &mut self,
                s: &CanvasSession,
                p: menrva_gpui_experiment::app_actions::Plan,
                a: &TouchCommand,
                last: bool,
            ) -> ActionResult {
                self.calls += 1;
                let result = self.actual.apply(s, p, a, last);
                if result == ActionResult::Applied { ActionResult::Uncertain } else { result }
            }
        }

        #[test]
        #[ignore = "requires a real native-viewport editable GPU, no silent skip"]
        fn injected_lost_receipt_after_real_fit_latches_sink_without_repeating_the_effect() -> Check {
            let device = gpu()?;
            let lease = Lease(CanvasSession::new(32, 24));
            let s = &lease.0;
            show(s, &device, 256, 192);
            let (factory, mut view) = channel();
            let actual = factory.host();
            let (_owner, token) = CanvasInputOwner::new(s.clone(), 4, 16).map_err(detail)?;
            assert!(view.attach(token, &Arc::downgrade(s), CursorPolicy::Hidden));
            let mut sink = AppActionSink::new(s, LostReceipt { actual, calls: 0 });
            let before = s.edits();
            assert_eq!(sink.handle(s, &TouchCommand::Fit, true), ActionResult::Uncertain);
            assert_eq!(sink.blocked().map(|b| b.reason), Some(BlockReason::Uncertain));
            assert!(s.view_moving(), "the actual first Fit completed");
            let first = view.snapshot(token).ok_or("missing real host effect")?;
            assert_eq!(first.sequence, 1);
            assert_eq!(sink.host_mut().calls, 1);
            // The uncertain latch is not cleared by host access, nor does a
            // second delivery or unrelated command invoke the actual host.
            assert_eq!(sink.handle(s, &TouchCommand::Fit, true), ActionResult::Uncertain);
            assert_eq!(sink.handle(s, &TouchCommand::BrushChanged, true), ActionResult::Uncertain);
            assert_eq!(sink.host_mut().calls, 1);
            assert_eq!(view.snapshot(token).ok_or("lost real effect")?.sequence, 1);
            assert_eq!(s.edits(), before);
            assert_eq!(device.errors(), 0);
            Ok(())
        }

        fn save_pixels(s: &CanvasSession, dir: &Path, id: u64, w: u32, h: u32) -> Check<Vec<u8>> {
            s.save(dir.to_str().ok_or("non-UTF8 fixture path")?.to_owned()).map_err(detail)?;
            let bytes = fs::read(dir.join("layers").join(format!("{id}.png"))).map_err(detail)?;
            let rgba = read_upright(&bytes).map_err(detail)?.to_rgba8();
            assert_eq!((rgba.width(), rgba.height()), (w, h));
            Ok(rgba.into_raw())
        }

        #[test]
        #[ignore = "requires a real native-viewport editable GPU, no silent skip"]
        fn actual_recolor_returned_move_and_tap_keep_one_native_region_and_history_step() -> Check {
            let device = gpu()?;
            let scratch = Scratch::new()?;
            let (w, h) = (8, 6);
            let initial = two_colours(w, h, [255, 255, 0, 255]);
            let expected = two_colours(w, h, [255, 0, 0, 255]);
            let lease = Lease(CanvasSession::from_image(
                ThumbnailImage { width: w, height: h, rgba: initial.clone() },
                "Synthetic two-region recolor".into(),
            ));
            let s = &lease.0;
            show(s, &device, 256, 192);
            let id = current(s)?;
            let dir = scratch.child("recolor");
            let (factory, mut view) = channel();
            let (_owner, token) = CanvasInputOwner::new(s.clone(), 4, 16).map_err(detail)?;
            let host = factory.host();
            assert!(view.attach(token, &Arc::downgrade(s), CursorPolicy::Hidden));
            let mut sink = AppActionSink::new(s, host);
            assert!(!s.info().can_undo);
            let left = screen(s, 1.5, 2.5)?;
            let right = screen(s, 6.5, 2.5)?;
            assert!(!s.recolor_on());
            assert_eq!(
                sink.handle(s, &TouchCommand::RecolorTapped { x: right.0, y: right.1 }, true),
                ActionResult::Refused
            );
            assert_eq!(save_pixels(s, &dir, id, w, h)?, initial);

            // Ordinary real core Recolor starts a preview, then the actual
            // touch API generates the move. The undo witness below proves
            // that earlier preview did not become a second artwork edit.
            s.recolor_start(left.0, left.1, 1., 0., 0., 0.);
            assert!(s.recolor_on());
            let down = s.touch_down(1, PointerKind::Finger, pen(left, 1000.0));
            apply_batch(&mut sink, s, &view, token, &down)?;
            let motion = s.touch_move(1, pen(right, 1030.0));
            apply_batch(&mut sink, s, &view, token, &motion)?;
            let up = s.touch_up(1, pen(right, 1060.0));
            apply_batch(&mut sink, s, &view, token, &up)?;
            let all: Vec<_> = down.into_iter().chain(motion).chain(up).collect();
            assert!(all.iter().any(|a| matches!(a, TouchCommand::RecolorMoved { .. })));
            assert!(!all.contains(&TouchCommand::StrokeEnded));
            let reticle = s.recolor_point().ok_or("missing moved reticle")?;
            let [rx, ry]: [f32; 2] = reticle.try_into().map_err(|_| "malformed reticle")?;
            assert!((rx - right.0).abs() < 0.05 && (ry - right.1).abs() < 0.05);

            // Tap outside the canvas: keep the preceding real fill without
            // starting a second fill. Deliver actual returned command once.
            let outside = screen(s, -3., -3.)?;
            let tap = s.touch_down(2, PointerKind::Finger, pen(outside, 2000.0));
            apply_batch(&mut sink, s, &view, token, &tap)?;
            let up = s.touch_up(2, pen(outside, 2020.0));
            apply_batch(&mut sink, s, &view, token, &up)?;
            let all: Vec<_> = tap.into_iter().chain(up).collect();
            assert!(all.iter().any(|a| matches!(a, TouchCommand::RecolorTapped { .. })));
            s.recolor_end();
            assert!(!s.recolor_on());
            assert!(!s.pour_finishing());
            assert_eq!(save_pixels(s, &dir, id, w, h)?, expected);
            assert!(s.info().can_undo);
            let _ = s.undo();
            assert!(!s.info().can_undo);
            assert_eq!(save_pixels(s, &dir, id, w, h)?, initial);
            let _ = s.redo();
            assert!(!s.info().can_redo);
            assert_eq!(save_pixels(s, &dir, id, w, h)?, expected);
            assert_eq!(device.errors(), 0);
            Ok(())
        }

        mod worker {
            use super::*;
            use gpui::{Bounds, point, px, size};
            use menrva_core::ArtworkStore;
            use menrva_gpui_experiment::{
                dispatch::Request as Input,
                document_session::{Error, History, HostWork, Leave, Next, Stamp, Start},
                document_worker::{Command, Config, Event, Outcome, Refusal, Ticket},
                frame_publisher::{FrameTask, Reply},
                input_bridge::{Command as Contact, Kind, Pressure, Sample},
                native_viewport::{NativeViewport, SourceError},
                staging::StagingPool,
                viewport::{Completion, TargetLimits},
                viewport_runtime::native::{Receipt, Renderer, Request, Worker},
            };
            use std::{
                thread,
                time::{Duration, Instant},
            };
            type Task = FrameTask<CanvasSession>;
            type Response = Event<Request<Task>, Receipt<Reply<SourceError>>>;

            fn wait(worker: &mut Worker<Task>, ticket: Ticket) -> Check<Result<Response, Error>> {
                let limit = Instant::now() + Duration::from_secs(60);
                loop {
                    if let Some(reply) = worker.poll().map_err(detail)? {
                        assert_eq!(reply.ticket, ticket);
                        assert_eq!(reply.current, worker.ticket().generation());
                        return match reply.outcome {
                            Outcome::Ran(result) => Ok(result),
                            Outcome::Returned(reason, _) => Err(detail(reason)),
                        };
                    }
                    if Instant::now() >= limit {
                        return Err("document owner receipt timeout".into());
                    }
                    thread::park_timeout(Duration::from_millis(1));
                }
            }

            fn call(worker: &mut Worker<Task>, command: Command<Request<Task>>) -> Check<Result<Response, Error>> {
                let ticket = worker.ticket();
                worker.submit(ticket, command).map_err(|(e, _)| detail(e))?;
                wait(worker, ticket)
            }

            fn send(worker: &mut Worker<Task>, command: Command<Request<Task>>) -> Check<Response> {
                call(worker, command)?.map_err(detail)
            }

            fn drain(worker: &mut Worker<Task>) -> Check {
                for _ in 0..16 {
                    let Event::Drained { drain, blocked } = send(worker, Command::Drain { budget: 1 })? else {
                        return Err("missing drain receipt".into());
                    };
                    assert!(blocked.is_none(), "studio host refused actual worker command: {blocked:?}");
                    match drain.stop {
                        Stop::Empty => return Ok(()),
                        Stop::Budget => assert_eq!(drain.applied, 1),
                        _ => return Err(format!("unexpected drain state {:?}", drain.stop)),
                    }
                }
                Err("bounded drain exhausted".into())
            }

            fn stroke(worker: &mut Worker<Task>, id: u64, now: f64, y: f32) -> Check {
                let sample = |x, y, time_ms| Sample {
                    x,
                    y,
                    time_ms,
                    pressure: Pressure::MouseConvention,
                    lean: None,
                    roll: None,
                };
                for contact in [
                    Contact::Down { id, kind: Kind::Mouse, sample: sample(44., y, now), tilt_known: false },
                    Contact::Move { id, sample: sample(58., y + 4., now + 25.) },
                    Contact::Up { id, sample: Some(sample(61., y + 5., now + 50.)) },
                ] {
                    assert!(matches!(send(worker, Command::Input(Input::Contact(contact)))?, Event::Input(Ok(()))));
                    let result = send(worker, Command::Advance)?;
                    assert!(matches!(result, Event::Progress(Progress::Executed | Progress::ActionsPending)));
                    drain(worker)?;
                }
                Ok(())
            }

            fn review(worker: &mut Worker<Task>) -> Check<Stamp> {
                assert!(matches!(send(worker, Command::BeginRetirement)?, Event::Draining));
                let first = send(worker, Command::Advance)?;
                assert!(matches!(
                    first,
                    Event::Progress(Progress::Executed | Progress::ActionsPending | Progress::AwaitingQuiescence)
                ));
                drain(worker)?;
                let Event::Reviewing(stamp) = send(worker, Command::FinishRetirement)? else {
                    return Err("retirement review unavailable".into());
                };
                Ok(stamp)
            }

            #[test]
            #[ignore = "requires a real native-viewport editable GPU, no silent skip"]
            fn renderer_worker_binds_exact_action_view_retires_resumes_and_undoes_each_stroke_once() -> Check {
                let scratch = Scratch::new()?;
                fs::create_dir(scratch.child("open")).map_err(detail)?;
                let config = Config {
                    store: ArtworkStore::open(scratch.child("gallery").to_str().ok_or("gallery path")?.to_owned()),
                    locks: scratch.child("open"),
                    capacity: 2,
                    request_limit: 8,
                    weight_limit: 32,
                };
                let pool = StagingPool::new(2, 2 * 128 * 96 * 4);
                let limits = TargetLimits { max_edge: 128, max_bytes: 128 * 96 * 4 };
                let worker_pool = pool.clone();
                let (factory, mut actions) = channel();
                let mut worker = Worker::<Task>::spawn(config, move || {
                    Renderer::<_, Task, _>::new(factory.host(), Gpu::headless, limits, worker_pool.clone())
                })
                .map_err(detail)?;
                let Event::Opened(first) = send(&mut worker, Command::Open(Start::New { width: 64, height: 48 }))?
                else {
                    return Err("missing document token".into());
                };
                let Event::Frame(Receipt::Bound { token, session, binding }) =
                    send(&mut worker, Command::Frame(Request::bind(first)))?
                else {
                    return Err("actual editable viewport bind failed".into());
                };
                assert_eq!(first, token);
                assert!(actions.attach(first, &session, CursorPolicy::Hidden));
                let mut viewport = NativeViewport::new().map_err(detail)?;
                viewport.attach(Some(*binding)).map_err(detail)?;
                viewport
                    .resize(Bounds::new(point(px(0.), px(0.)), size(px(128.), px(96.))), 1.)
                    .map_err(detail)?
                    .ok_or("no geometry")?;
                let job = viewport.begin().map_err(detail)?.ok_or("no initial frame")?;
                let Event::Frame(Receipt::Finished { token, delivery }) =
                    send(&mut worker, Command::Frame(Request::draw(first, job)))?
                else {
                    return Err("missing actual first renderer frame".into());
                };
                assert_eq!(token, first);
                assert_eq!(viewport.publish(delivery).map_err(detail)?, Completion::Accepted);
                let Event::Snapshot(initial) = send(&mut worker, Command::Snapshot)? else {
                    return Err("snapshot".into());
                };
                assert!(!initial.can_undo && initial.canvas_made);
                stroke(&mut worker, 31, 1000., 24.)?;
                let old = actions.snapshot(first).ok_or("missing real Studio action receipt")?;
                assert_eq!(old.stroke_ends, 1);
                assert!(!old.cursor_visible);
                let Event::Snapshot(painted) = send(&mut worker, Command::Snapshot)? else {
                    return Err("snapshot".into());
                };
                assert!(painted.can_undo && !painted.can_redo && !painted.busy.input_unsettled);
                assert!(painted.stamp.edits() > initial.stamp.edits());

                // A stale ticket is rejected before any worker mutation. A
                // cancelled close rotates generation while retaining this Arc.
                let stale = worker.ticket();
                let stamp = review(&mut worker)?;
                let Event::Resumed { next, source } = send(&mut worker, Command::Resume(stamp))? else {
                    return Err("resume unavailable".into());
                };
                assert_ne!(next, first);
                assert!(source.ptr_eq(&session));
                assert!(actions.resumed(first, next, &source));
                assert!(actions.snapshot(first).is_none() && actions.snapshot(next).is_none());
                assert!(!actions.set_cursor(first, CursorPolicy::Hidden));
                assert!(matches!(worker.submit(stale, Command::Input(Input::Tick(1500.))), Err((Refusal::Stale, _))));
                assert_eq!(worker.pending(), 0);
                stroke(&mut worker, 32, 2000., 67.)?;
                let current = actions.snapshot(next).ok_or("missing resumed action receipt")?;
                assert_eq!(current.stroke_ends, 2);
                assert!(current.sequence > old.sequence);
                assert_eq!(old.token, first, "retained old snapshot is never relabelled");
                assert_eq!(old.stroke_ends, 1);
                let Event::Snapshot(two) = send(&mut worker, Command::Snapshot)? else { return Err("snapshot".into()) };
                assert!(two.can_undo && !two.can_redo);

                // History actions go through the document owner, not a
                // second acknowledgement of StrokeEnded or TouchCommand::Undo.
                let Event::History(one_undone) = send(&mut worker, Command::History(two.stamp, History::Undo))? else {
                    return Err("first undo".into());
                };
                let Event::Snapshot(one) = send(&mut worker, Command::Snapshot)? else { return Err("snapshot".into()) };
                assert_eq!(one.stamp, one_undone.after);
                assert!(one.can_undo && one.can_redo);
                let _ = send(&mut worker, Command::History(one.stamp, History::Undo))?;
                let Event::Snapshot(zero) = send(&mut worker, Command::Snapshot)? else {
                    return Err("snapshot".into());
                };
                assert!(!zero.can_undo && zero.can_redo, "two physical synthetic lifts, two history steps");
                let Event::History(redone) = send(&mut worker, Command::History(zero.stamp, History::Redo))? else {
                    return Err("redo".into());
                };
                let _ = send(&mut worker, Command::History(redone.after, History::Redo))?;
                let Event::Snapshot(restored) = send(&mut worker, Command::Snapshot)? else {
                    return Err("snapshot".into());
                };
                assert!(restored.can_undo && !restored.can_redo);
                assert_eq!(actions.snapshot(next).ok_or("missing receipt")?.stroke_ends, 2);

                viewport.attach(None).map_err(detail)?;
                let stamp = review(&mut worker)?;
                // Outstanding host/consumer declarations cannot be laundered
                // by a close review, and a genuine reviewed discard is allowed.
                assert!(matches!(
                    call(
                        &mut worker,
                        Command::Commit(stamp, Leave::DiscardReviewedChanges, Next::Close, HostWork::Outstanding)
                    )?,
                    Err(Error::Busy)
                ));
                assert!(matches!(
                    send(
                        &mut worker,
                        Command::Commit(stamp, Leave::DiscardReviewedChanges, Next::Close, HostWork::Settled)
                    )?,
                    Event::Committed { next: None, .. }
                ));
                assert!(session.upgrade().is_none());
                assert!(actions.snapshot(next).is_none());
                assert!(matches!(send(&mut worker, Command::Stop)?, Event::Stopped));
                let end = Instant::now() + Duration::from_secs(5);
                while !worker.try_join().map_err(detail)? {
                    if Instant::now() >= end {
                        return Err("owner join timed out".into());
                    }
                    thread::park_timeout(Duration::from_millis(1));
                }
                Ok(())
            }
        }
    }
}
