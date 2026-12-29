//! Staging/scene custody on the CPU, plus opt-in real headless renderer checks.
//! Neither suite certifies a GPUI window, physical device loss or compositor.
use menrva_gpui_experiment::{
    frame_publisher::{Captured, FramePublisher, REFERENCE, Wake},
    staging::{Encoding, InUse, ReadbackLayout, RenderEvidence, RenderReceipt, RowOrder, StageError, StagingPool},
    viewport::{Completion, FrameProducer, FrameRequest, Geometry, LogicalRect, ReadyFrame, TargetLimits},
};
use std::sync::Arc;

fn detail(error: impl std::fmt::Debug) -> String {
    format!("{error:?}")
}

// Deliberately synthetic receipt for the CPU transport test only.
struct Pixel(StagingPool);

impl FrameProducer<u8> for Pixel {
    type Frame = Captured;
    type Error = StageError;

    fn produce(&mut self, request: FrameRequest<u8>) -> Result<ReadyFrame<Captured>, StageError> {
        let job = self.0.begin(
            &request,
            ReadbackLayout {
                extent: request.geometry.extent(),
                stride: 4,
                format: REFERENCE.format,
                encoding: Encoding::SrgbEncoded,
                row_order: RowOrder::TopDown,
            },
        )?;
        let mut buffer = job.allocate()?;
        buffer.pixels_mut().copy_from_slice(&[*request.session, 34, 7, 255]);
        let frame = buffer.finish(RenderReceipt {
            ticket: request.ticket(),
            frames_before: 0,
            frames_after: 1,
            evidence: RenderEvidence::TargetRenderAndCopy,
            device_lost: false,
        })?;
        Ok(ReadyFrame {
            ticket: frame.ticket,
            extent: frame.extent,
            presentation: frame.presentation,
            payload: Captured { pixels: frame.payload, wake: Wake::default() },
        })
    }
}

#[test]
fn same_owner_rebind_and_layout_move_drop_old_scene_and_drain_one_reply() -> Result<(), String> {
    let mut view = FramePublisher::<u8, Vec<u8>>::new().map_err(detail)?;
    let session = Arc::new(221);
    let mut source = Pixel(StagingPool::new(2, 8));
    let layout = |left| {
        Geometry::new(
            LogicalRect { left, top: 0., width: 1., height: 1. },
            1.,
            TargetLimits { max_edge: 1, max_bytes: 4 },
        )
        .map_err(detail)
    };
    view.attach(Some(Arc::clone(&session))).map_err(detail)?;
    view.set_geometry(Some(layout(0.)?)).map_err(detail)?;
    let mut previous = None;
    for cycle in 0..128 {
        let job = view.begin().map_err(detail)?.ok_or("missing replacement")?;
        let ticket = job.ticket();
        assert_ne!(previous, Some(ticket));
        assert_eq!(view.publish(job.run(&mut source), |v, _| Ok::<_, ()>(v)).map_err(detail)?, Completion::Accepted);
        assert_eq!(view.acknowledged(), None);
        assert_eq!(
            view.paint(|pixels| {
                assert_eq!(pixels.as_slice(), [7, 34, 221, 255]);
                Ok::<_, String>(())
            })?,
            Some(ticket)
        );
        previous = view.acknowledged();
        view.request_redraw();
        let late = view.begin().map_err(detail)?.ok_or("missing second job")?.run(&mut source);
        assert_eq!(source.0.in_use(), InUse { frames: 2, bytes: 8 });
        assert_eq!(view.acknowledged(), Some(ticket));
        if cycle % 2 == 0 {
            view.attach(Some(Arc::clone(&session))).map_err(detail)?;
        } else {
            view.set_geometry(Some(layout(f64::from(cycle))?)).map_err(detail)?;
        }
        assert!(view.begin().map_err(detail)?.is_none());
        assert_eq!(view.acknowledged(), None);
        assert_eq!(view.paint(|_| Err("retired image reached paint"))?, None);
        assert_eq!(source.0.in_use(), InUse { frames: 1, bytes: 4 });
        let status = view.publish(late, |_, _| Err("stale bytes reached upload")).map_err(detail)?;
        assert_eq!(status, Completion::Stale);
        assert_eq!(source.0.in_use(), InUse { frames: 0, bytes: 0 });
    }
    let job = view.begin().map_err(detail)?.ok_or("credit was not returned")?;
    view.attach(None).map_err(detail)?;
    assert_eq!(view.publish(job.cancel(()), |_, _| Err("cancel reached upload")).map_err(detail)?, Completion::Stale);
    assert!(view.begin().map_err(detail)?.is_none());
    assert_eq!(Arc::strong_count(&session), 1);
    Ok(())
}

#[cfg(feature = "native-viewport")]
mod native {
    use super::{Arc, Completion, InUse, StagingPool, TargetLimits, detail};
    use gpui::{Bounds, point, px, size};
    use menrva_core::{CanvasSession, ScientificSnapshotError, ScientificSource};
    use menrva_gpu::Gpu;
    use menrva_gpui_experiment::{
        app_actions::DirectCoreOnly,
        canvas_adapter::CanvasInputOwner,
        dispatch::{AfterCancel, Progress, Transition},
        document_worker::WorkerHost,
        frame_publisher::FrameTask,
        native_viewport::{NativeViewport, SessionSource, SourceError, ViewError},
        science_studio::{Areas, Ground, Host, Inputs, Study},
        viewport_runtime::native::{Receipt, Refused, Renderer, Request, retire_presentation},
    };
    use std::{sync::Weak, time::Instant};

    const LIMITS: TargetLimits = TargetLimits { max_edge: 65, max_bytes: 65 * 37 * 4 };

    fn layout(view: &mut NativeViewport) -> Result<(), String> {
        let bounds = Bounds::new(point(px(0.), px(0.)), size(px(65.), px(37.)));
        view.resize(bounds, 1.).map_err(detail)?.ok_or("no layout")?;
        Ok(())
    }

    // One serialized owner. No UI thread is allowed to inspect the live core.
    #[test]
    #[ignore = "requires a qualified headless Menrva device and a serial GPU slot"]
    fn unchanged_document_cannot_publish_a_study_from_a_replaced_binding() -> Result<(), String> {
        let session = CanvasSession::new(65, 37);
        let (_owner, token) = CanvasInputOwner::new(Arc::clone(&session), 4, 32).map_err(detail)?;
        let identity = Arc::downgrade(&session);
        let pool = StagingPool::new(2, 65 * 37 * 8);
        let mut source = SessionSource::bind_unshown(
            Arc::clone(&session),
            Gpu::headless().map_err(detail)?,
            LIMITS,
            pool.clone(),
            Instant::now(),
        )
        .map_err(detail)?;
        let mut view = NativeViewport::new().map_err(detail)?;
        view.attach(Some(source.binding())).map_err(detail)?;
        layout(&mut view)?;
        let draw = |view: &mut NativeViewport, source: &mut SessionSource| -> Result<(), String> {
            for _ in 0..2 {
                view.request_redraw();
                let job = view.begin().map_err(detail)?.ok_or("missing draw")?;
                assert_eq!(view.publish(job.run(source)).map_err(detail)?, Completion::Accepted);
                assert!(view.acknowledged().is_none());
            }
            Ok(())
        };
        draw(&mut view, &mut source)?;
        // A first snapshot can settle the reference cache. Allow one bounded retry.
        match session.scientific_snapshot(ScientificSource::Canvas) {
            Ok(_) => {}
            Err(ScientificSnapshotError::Changed) => {
                draw(&mut view, &mut source)?;
                session.scientific_snapshot(ScientificSource::Canvas).map_err(detail)?;
            }
            Err(error) => return Err(detail(error)),
        }
        assert!(matches!(
            view.publication_binding(token, &Weak::new()),
            Err(ViewError::Source(SourceError::WrongOwner))
        ));
        let witness = view.publication_binding(token, &identity).map_err(detail)?;
        let mut other = NativeViewport::new().map_err(detail)?;
        other.attach(Some(source.binding())).map_err(detail)?;
        assert!(!other.accepts_publication(token, &witness).map_err(detail)?);
        other.attach(None).map_err(detail)?;
        assert!(witness.live(token));
        assert!(view.accepts_publication(token, &witness).map_err(detail)?);
        let inputs = Inputs { session: &session, token, colour: None, reference_index: 0, chosen_pixel: None };
        let (mut host, mut port) = Host::open(inputs);
        let study = Study::Regions { source: ScientificSource::Canvas, areas: Areas::Full, ground: Ground::White };
        port.request(study)?;
        let first = host.poll(inputs, true).map_err(detail)?.ok_or("missing current study")?;
        first.result().ok_or("empty first study")??;
        assert!(host.current(inputs, &first) && view.accepts_publication(token, &witness).map_err(detail)?);
        assert!(port.acknowledge(first));
        let prior = port.published().number();
        port.request(study)?;
        let result = host.poll(inputs, true).map_err(detail)?.ok_or("missing study")?;
        result.result().ok_or("empty study")??;
        assert!(host.current(inputs, &result));
        // No document edit, token rotation or new GPU. Only the renderer binding changes.
        view.attach(Some(source.binding())).map_err(detail)?;
        assert_eq!(pool.in_use(), InUse { frames: 0, bytes: 0 });
        assert!(host.current(inputs, &result));
        assert!(!witness.live(token));
        if host.current(inputs, &result) && view.accepts_publication(token, &witness).map_err(detail)? {
            assert!(port.acknowledge(result));
        }
        assert_eq!(port.published().number(), prior);
        assert!(port.pending());
        drop(port);
        let fresh = view.publication_binding(token, &identity).map_err(detail)?;
        assert!(view.accepts_publication(token, &fresh).map_err(detail)?);
        layout(&mut view)?;
        // Inject only a terminal reply on an unstarted job. No claim of physical loss.
        let lost = view.begin().map_err(detail)?.ok_or("no loss job")?.cancel(SourceError::DeviceLost);
        assert!(matches!(view.publish(lost), Err(ViewError::Source(SourceError::DeviceLost))));
        assert!(!fresh.live(token));
        assert!(!view.accepts_publication(token, &fresh).map_err(detail)?);
        assert!(matches!(view.publication_binding(token, &identity), Err(ViewError::Detached)));
        Ok(())
    }

    #[test]
    #[ignore = "requires a qualified headless Menrva device and a serial GPU slot"]
    fn renderer_receipts_retire_restore_and_return_the_refused_job_once() -> Result<(), String> {
        let session = CanvasSession::new(65, 37);
        let (mut owner, token) = CanvasInputOwner::new(Arc::clone(&session), 4, 32).map_err(detail)?;
        let pool = StagingPool::new(2, 65 * 37 * 8);
        let mut renderer =
            Renderer::<_, FrameTask<CanvasSession>, _>::new(DirectCoreOnly, Gpu::headless, LIMITS, pool.clone());
        let Receipt::Bound { token: first, session: identity, binding } =
            renderer.frame(token, &session, Request::bind(token))
        else {
            return Err("bind refused".into());
        };
        assert_eq!(first, token);
        assert!(identity.ptr_eq(&Arc::downgrade(&session)));
        let mut view = NativeViewport::new().map_err(detail)?;
        view.attach(Some(*binding)).map_err(detail)?;
        let old = view.publication_binding(token, &identity).map_err(detail)?;
        layout(&mut view)?;
        let job = view.begin().map_err(detail)?.ok_or("missing first job")?;
        let Receipt::Finished { token: drawn, delivery } = renderer.frame(token, &session, Request::draw(token, job))
        else {
            return Err("draw refused".into());
        };
        assert_eq!(drawn, token);
        assert_eq!(view.publish(delivery).map_err(detail)?, Completion::Accepted);
        assert_eq!(pool.in_use().frames, 1);
        assert!(view.accepts_publication(token, &old).map_err(detail)?);
        owner.begin_cancel(token, AfterCancel::ResumeSameSession).map_err(detail)?;
        assert!(matches!(owner.advance(token), Ok(Progress::Executed)));
        let retired = retire_presentation(&mut view, &pool, token, &identity).map_err(detail)?;
        assert_eq!(pool.in_use(), InUse { frames: 0, bytes: 0 });
        assert!(!old.live(token));
        let Transition::Resumed(next) = owner.finish_cancel(token).map_err(detail)? else {
            return Err("unexpected detach".into());
        };
        assert_ne!(token, next);
        let Receipt::Bound { token: restored, session: same, binding } =
            renderer.frame(next, &session, retired.restore(next))
        else {
            return Err("restore refused".into());
        };
        assert_eq!(restored, next);
        assert!(same.ptr_eq(&identity));
        view.attach(Some(*binding)).map_err(detail)?;
        let current = view.publication_binding(next, &same).map_err(detail)?;
        assert!(!view.accepts_publication(next, &old).map_err(detail)?);
        assert!(!view.accepts_publication(token, &current).map_err(detail)?);
        assert!(view.accepts_publication(next, &current).map_err(detail)?);
        assert!(view.begin().map_err(detail)?.is_none());
        layout(&mut view)?;
        let job = view.begin().map_err(detail)?.ok_or("restore lost credit")?;
        let Receipt::Unstarted { token: stale, reason: Refused::WrongSession, cancelled: Some(reply) } =
            renderer.frame(next, &session, Request::draw(token, job))
        else {
            return Err("old request did not return its slot".into());
        };
        assert_eq!(stale, token);
        assert!(matches!(view.publish(reply), Err(ViewError::Source(SourceError::NoDraw))));
        assert!(current.live(next));
        view.request_redraw();
        let job = view.begin().map_err(detail)?.ok_or("refused job did not drain")?;
        let Receipt::Finished { token: drawn, delivery } = renderer.frame(next, &session, Request::draw(next, job))
        else {
            return Err("recovery draw refused".into());
        };
        assert_eq!(drawn, next);
        assert_eq!(view.publish(delivery).map_err(detail)?, Completion::Accepted);
        view.attach(None).map_err(detail)?;
        assert_eq!(pool.in_use(), InUse { frames: 0, bytes: 0 });
        drop((renderer, owner, session));
        assert!(!current.live(next));
        assert!(same.upgrade().is_none());
        Ok(())
    }
}
