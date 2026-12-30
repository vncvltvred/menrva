use super::*;
use menrva_core::GuideType;
use std::{
    fs,
    sync::atomic::{AtomicU64, Ordering},
};

struct Scratch(PathBuf);

impl Scratch {
    fn create() -> Result<Self, Error> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "menrva-doc-session-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).map_err(Error::Lock)?;
        let scratch = Self(path);
        fs::create_dir(scratch.0.join("open")).map_err(Error::Lock)?;
        Ok(scratch)
    }

    fn fixture(&self) -> Result<DocumentSession, Error> {
        let path = self.0.join("gallery");
        let store = ArtworkStore::open(path.to_str().ok_or(Error::LocationChanged)?.to_owned());
        DocumentSession::new(store, self.0.join("open"), 2, 2, Start::New { width: 24, height: 18 })
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn retire(d: &mut DocumentSession, token: SessionToken) -> Result<Stamp, Error> {
    d.begin_retirement(token)?;
    assert_eq!(d.advance(token)?, Progress::Executed);
    d.finish_retirement(token)
}

fn publish(d: &mut DocumentSession, stamp: Stamp) -> Result<(String, Stamp), Error> {
    let dest = d.gallery.store.capture_new_artwork_destination(None).ok_or(Error::DestinationRequired)?;
    match d.save(stamp, Save::As(dest), HostWork::Settled)? {
        SaveResult::Saved { directory, stamp } => Ok((directory, stamp)),
        SaveResult::Cancelled => Err(Error::DestinationRequired),
    }
}

#[test]
fn desktop_lease_is_exclusive_and_non_truncating() -> Result<(), Error> {
    let scratch = Scratch::create()?;
    let locks = scratch.0.join("open");
    let file = locks.join("My_Stack-papier_3.lock");
    fs::write(&file, b"preserve").map_err(Error::Lock)?;
    let owner = acquire(&locks, "/a/My Stack/papier.3")?;
    assert!(matches!(acquire(&locks, r"B:\My Stack\papier.3"), Err(Error::InUse)));
    assert_eq!(fs::read(file).map_err(Error::Lock)?, b"preserve");
    drop(owner);
    let _owner = acquire(&locks, "/a/My Stack/papier.3")?;
    assert!(matches!(acquire(&scratch.0.join("absent"), "/a/gallery/doc"), Err(Error::Lock(_))));
    Ok(())
}

#[test]
fn cancellation_drains_before_review_and_rejects_old_timers() -> Result<(), Error> {
    let scratch = Scratch::create()?;
    let mut d = scratch.fixture()?;
    let token = d.token().ok_or(Reject::Detached)?;
    let original = d.frame_source(token)?;
    let first = d.snapshot(token)?;
    assert_eq!((first.width, first.height), (24, 18));
    assert_eq!(first.title, d.get(token)?.session.display_name());
    assert_eq!(first.tool, d.get(token)?.session.info().tool);
    assert_eq!(
        first.current_layer,
        d.get(token)?.session.layers().into_iter().find(|l| l.current).map(|l| (l.id, l.name))
    );
    assert!(first.dirty && first.directory.is_none());
    d.submit(token, Request::Tick(1.)).map_err(|r| r.reason)?;
    assert_eq!(d.snapshot(token)?.busy.queued, (1, 1));
    assert!(matches!(d.history(first.stamp, History::Undo), Err(Error::Busy)));
    d.begin_retirement(token)?;
    assert!(matches!(d.submit(token, Request::Tick(2.)), Err(Refused { reason: Reject::Transition, .. })));
    assert_eq!(d.advance(token)?, Progress::Executed);
    assert!(matches!(d.finish_retirement(token), Err(Error::Dispatch(Reject::Transition))));
    assert_eq!(d.advance(token)?, Progress::Executed);
    let reviewed = d.finish_retirement(token)?;
    assert!(matches!(
        d.commit(first.stamp, Leave::DiscardReviewedChanges, Next::Close, HostWork::Settled),
        Err(Error::StaleReview)
    ));
    assert!(matches!(d.commit(reviewed, Leave::OnlyIfClean, Next::Close, HostWork::Settled), Err(Error::Dirty)));
    assert_eq!(d.save(reviewed, Save::Cancel, HostWork::Settled)?, SaveResult::Cancelled);
    let resumed = d.resume(token)?;
    assert_ne!(resumed, token);
    assert!(original.ptr_eq(&d.frame_source(resumed)?));
    assert!(matches!(d.snapshot(token), Err(Error::Dispatch(Reject::Stale))));
    let late = Request::Tick(3.);
    assert_eq!(d.submit(token, late.clone()), Err(Refused { reason: Reject::Stale, request: late }));
    assert!(matches!(d.save(reviewed, Save::Current, HostWork::Settled), Err(Error::Dispatch(Reject::Stale))));
    assert!(d.snapshot(resumed)?.dirty);
    Ok(())
}

#[test]
fn replacement_requires_fresh_consent_and_preserves_old_session_on_failure() -> Result<(), Error> {
    let scratch = Scratch::create()?;
    let mut d = scratch.fixture()?;
    let token = d.token().ok_or(Reject::Detached)?;
    let old = d.frame_source(token)?;
    let reviewed = retire(&mut d, token)?;
    let discard = Leave::DiscardReviewedChanges;
    assert!(matches!(d.commit(reviewed, discard, Next::Close, HostWork::Outstanding), Err(Error::Busy)));
    let bad = Next::Replace(Start::New { width: 0, height: 1 });
    assert!(matches!(d.commit(reviewed, discard, bad, HostWork::Settled), Err(Error::Dimensions)));
    assert!(old.upgrade().is_some());
    assert!(d.get(token)?.session.set_name("Later edit".to_owned()));
    assert!(matches!(d.commit(reviewed, discard, Next::Close, HostWork::Settled), Err(Error::StaleReview)));
    let next = Next::Replace(Start::New { width: 12, height: 17 });
    let fresh = d.snapshot(token)?;
    assert_eq!(fresh.title, "Later edit");
    let current = d.commit(fresh.stamp, discard, next, HostWork::Settled)?.ok_or(Reject::Detached)?;
    assert_ne!(current, token);
    assert!(old.upgrade().is_none());
    let state = d.snapshot(current)?;
    assert_eq!((state.width, state.height), (12, 17));
    assert!(state.dirty && state.directory.is_none());
    let close = retire(&mut d, current)?;
    assert_eq!(d.commit(close, discard, Next::Close, HostWork::Settled)?, None);
    assert_eq!(d.token(), None);
    assert_eq!(d.advance(current), Err(Reject::Detached));
    Ok(())
}

#[test]
fn real_gallery_save_as_reopen_and_checked_close() -> Result<(), Error> {
    let scratch = Scratch::create()?;
    let mut d = scratch.fixture()?;
    let token = d.token().ok_or(Reject::Detached)?;
    let session = &d.get(token)?.session;
    assert!(session.set_name("Study A".to_owned()));
    let blank = d.snapshot(token)?.stamp;
    assert!(matches!(d.save(blank, Save::Current, HostWork::Settled), Err(Error::DestinationRequired)));
    let initial = d.snapshot(token)?.stamp;
    let (first, saved) = publish(&mut d, initial)?;
    assert!(!d.snapshot(token)?.dirty);
    assert!(matches!(d.save(initial, Save::Current, HostWork::Settled), Err(Error::StaleReview)));
    assert!(d.get(token)?.session.set_name("Study B".to_owned()));
    assert!(matches!(d.save(saved, Save::Current, HostWork::Settled), Err(Error::StaleReview)));
    let changed = d.snapshot(token)?;
    assert!(changed.dirty);
    let (second, saved) = publish(&mut d, changed.stamp)?;
    assert_ne!(first, second);
    assert_eq!(d.snapshot(token)?.stamp, saved);
    let store = Arc::clone(&d.gallery.store);
    assert_eq!(store.capture_mobile_open_at(first.clone()).map(|r| r.artwork().name).as_deref(), Some("Study A"));
    let duplicate = Start::reviewed(&store, || Some(second.as_str()))?;
    assert!(matches!(d.gallery.prepare(duplicate), Err(Error::InUse)));
    assert!(d.get(token)?.session.set_name("Study C".to_owned()));
    let reviewed = retire(&mut d, token)?;
    let SaveResult::Saved { directory, stamp } = d.save(reviewed, Save::Current, HostWork::Settled)? else {
        return Err(Error::DestinationRequired);
    };
    assert_eq!(directory, second);
    assert!(matches!(d.commit(reviewed, Leave::OnlyIfClean, Next::Close, HostWork::Settled), Err(Error::StaleReview)));
    let opened = d.commit(stamp, Leave::OnlyIfClean, Next::Reopen, HostWork::Settled)?.ok_or(Reject::Detached)?;
    let state = d.snapshot(opened)?;
    assert_eq!(state.title, "Study C");
    assert!(!state.dirty);
    assert_eq!(d.get(opened)?.session.edits_saved(), None);
    assert!(matches!(d.history(stamp, History::Undo), Err(Error::Dispatch(Reject::Stale))));
    let review = retire(&mut d, opened)?;
    let next = Start::reviewed(&store, || Some(first.as_str()))?;
    let reopened =
        d.commit(review, Leave::OnlyIfClean, Next::Replace(next), HostWork::Settled)?.ok_or(Reject::Detached)?;
    assert_eq!(d.snapshot(reopened)?.title, "Study A");
    let clean = retire(&mut d, reopened)?;
    assert_eq!(d.commit(clean, Leave::OnlyIfClean, Next::Close, HostWork::Settled)?, None);
    Ok(())
}

#[test]
fn stale_gallery_request_and_failed_reservation_never_rebind() -> Result<(), Error> {
    let scratch = Scratch::create()?;
    let mut d = scratch.fixture()?;
    let token = d.token().ok_or(Reject::Detached)?;
    let fresh = d.snapshot(token)?;
    let (dir, _) = publish(&mut d, fresh.stamp)?;
    let store = &d.gallery.store;
    let calls = std::cell::Cell::new(0);
    let changed = Start::reviewed(store, || {
        calls.set(calls.get() + 1);
        (calls.get() == 1).then_some(dir.as_str())
    });
    assert!(matches!(changed, Err(Error::LocationChanged)));
    let other = Scratch::create()?;
    let foreign = other.fixture()?;
    let dest = foreign.gallery.store.capture_new_artwork_destination(None).ok_or(Error::DestinationRequired)?;
    assert!(d.get(token)?.session.set_name("Unsaved".to_owned()));
    let stamp = d.snapshot(token)?.stamp;
    assert!(d.save(stamp, Save::As(dest), HostWork::Settled).is_err());
    let still = d.snapshot(token)?;
    assert!(still.dirty);
    assert_eq!(still.directory, Some(dir));
    assert_eq!(still.title, "Unsaved");
    Ok(())
}

#[test]
fn lost_host_at_history_claim_preserves_guide_and_stamp_in_both_directions() -> Result<(), Error> {
    use crate::document_worker::WorkerHost;

    let scratch = Scratch::create()?;
    let mut doc = scratch.fixture()?;
    let token = doc.token().ok_or(Reject::Detached)?;
    let session = Arc::clone(&doc.get(token)?.session);
    let initial = session.guide_edit_begin().kind;
    let other = if initial == GuideType::Grid { GuideType::Isometric } else { GuideType::Grid };
    assert_eq!(session.set_guide_kind(other).kind, other);
    for (action, expected, changed) in [(History::Undo, other, initial), (History::Redo, initial, other)] {
        let before = doc.snapshot(token)?;
        let (factory, view) = crate::studio_action_host::channel();
        let host = factory.host();
        let mut view = Some(view);
        let mut checks = 0;
        let refused = doc.history_with_host(before.stamp, action, || {
            checks += 1;
            if checks == 2 {
                drop(view.take());
            }
            Some(host.work())
        });
        assert!(matches!(refused, Err(Error::Busy)));
        assert_eq!(checks, 2);
        assert_eq!(session.guide().kind, expected);
        let after = doc.snapshot(token)?;
        assert_eq!(before.stamp, after.stamp);
        assert_eq!((before.can_undo, before.can_redo), (after.can_undo, after.can_redo));
        // This is a new, explicit request after a proven pre-call refusal.
        let (factory, _view) = crate::studio_action_host::channel();
        let settled = factory.host();
        let result = doc.history_with_host(after.stamp, action, || Some(settled.work()))?;
        assert_ne!(result.before, result.after);
        assert_eq!(session.guide().kind, changed);
    }
    assert_eq!(session.guide().kind, other);
    session.guide_edit_end(false);
    Ok(())
}

#[test]
fn guide_history_is_owned_by_the_current_core_editor() -> Result<(), Error> {
    let scratch = Scratch::create()?;
    let mut d = scratch.fixture()?;
    let token = d.token().ok_or(Reject::Detached)?;
    let session = d.frame_source(token)?.upgrade().ok_or(Reject::Detached)?;
    let initial = session.guide_edit_begin().kind;
    let other = if initial == GuideType::Grid { GuideType::Isometric } else { GuideType::Grid };
    assert_eq!(session.set_guide_kind(other).kind, other);
    let state = d.snapshot(token)?;
    assert!(state.can_undo && !state.can_redo);
    let back = d.history(state.stamp, History::Undo)?;
    assert_eq!(session.guide().kind, initial);
    assert!(d.snapshot(token)?.can_redo);
    assert!(matches!(d.history(state.stamp, History::Undo), Err(Error::StaleReview)));
    let forward = d.history(back.after, History::Redo)?;
    assert_eq!(session.guide().kind, other);
    assert!(matches!(d.history(forward.after, History::Redo), Err(Error::HistoryUnavailable)));
    session.guide_edit_end(false);
    assert_eq!(session.guide().kind, initial);
    Ok(())
}

#[test]
fn brush_studio_owns_the_session_until_explicit_end() -> Result<(), Error> {
    let scratch = Scratch::create()?;
    let mut d = scratch.fixture()?;
    let token = d.token().ok_or(Reject::Detached)?;
    let session = &d.get(token)?.session;
    let stock = session.current_brush();
    assert_ne!(stock.id, 0);
    assert_eq!(session.studio_brush_id(), None);
    assert!(!d.snapshot(token)?.busy.editor_open);
    session.studio_begin();
    assert_eq!(session.studio_brush_id(), Some(stock.id));
    let state = d.snapshot(token)?;
    assert!(state.busy.editor_open);

    let path = scratch.0.join("held.procraft");
    let copy = PackageCopy {
        target: PackageTarget::Create(path.clone()),
        seed: 1,
        time_lapse: None,
        material_copy_confirmed: false,
    };
    assert!(matches!(d.save_package(state.stamp, Some(copy), HostWork::Settled), Err(Error::Busy)));
    assert!(!path.exists());
    assert!(matches!(publish(&mut d, state.stamp), Err(Error::Busy)));
    assert_eq!(d.snapshot(token)?.stamp, state.stamp);
    assert_eq!(d.save(state.stamp, Save::Cancel, HostWork::Settled)?, SaveResult::Cancelled);
    let review = retire(&mut d, token)?;
    assert!(matches!(
        d.commit(review, Leave::DiscardReviewedChanges, Next::Close, HostWork::Settled),
        Err(Error::Busy)
    ));
    let session = &d.get(token)?.session;
    assert_eq!(session.studio_brush_id(), Some(stock.id));
    session.studio_end(false);
    assert_eq!(session.studio_brush_id(), None);
    let ready = d.snapshot(token)?;
    assert!(!ready.busy.editor_open);
    assert_eq!(d.commit(ready.stamp, Leave::DiscardReviewedChanges, Next::Close, HostWork::Settled)?, None);
    Ok(())
}

#[test]
fn view_study_keeps_request_suspension_and_colour_eligibility_distinct() {
    for target in ViewStudy::ALL {
        let flat = ViewStudyState::from_core(target, false, true, 0);
        assert_eq!(flat.surface, StudySurface::FlatColour);
        assert!(!flat.suspended());
        assert!(flat.confirms(target));
        #[cfg(feature = "native-viewport")]
        {
            assert!(flat.can_observe_scene(target));
            assert!(!ViewStudyState { grey: true, ..flat }.can_observe_scene(target));
        }
        assert!(!ViewStudyState { grey: true, ..flat }.confirms(target));
        for channel in [0, 1, 2, u32::MAX] {
            let scene = ViewStudyState::from_core(target, false, false, channel);
            assert_eq!(scene.requested, target);
            #[cfg(feature = "native-viewport")]
            assert!(!scene.can_observe_scene(target));
            assert_eq!(scene.surface, StudySurface::SceneOrSphere);
            assert_eq!(scene.suspended(), target != ViewStudy::Off);
            for other in ViewStudy::ALL {
                assert_eq!(scene.allows(other), other == ViewStudy::Off);
                assert_eq!(flat.confirms(other), target == other);
            }
            if channel != 0 {
                let map = ViewStudyState::from_core(target, false, true, channel);
                assert_eq!(map.surface, StudySurface::NonColour(channel));
                assert!(!map.suspended());
                #[cfg(feature = "native-viewport")]
                assert!(!map.can_observe_scene(target));
                assert_eq!(map.confirms(target), target == ViewStudy::Off);
            }
        }
    }
}

#[test]
fn view_study_foreign_or_unmounted_refusals_preserve_legacy_grey() -> Result<(), Error> {
    let scratch = Scratch::create()?;
    let mut doc = scratch.fixture()?;
    let token = doc.token().ok_or(Reject::Detached)?;
    doc.get(token)?.session.set_grey_view(true);
    let before = doc.snapshot(token)?;
    assert!(before.view_study.grey);
    let normal = || before.request_view_study(ViewStudy::Off);
    let ready = || Ok(HostWork::Settled);
    let other = CanvasSession::new(24, 18);
    assert!(matches!(
        doc.set_view_study(normal(), &Arc::downgrade(&other), ready),
        Err(Error::Dispatch(Reject::Stale))
    ));
    let source = doc.frame_source(token)?;
    assert!(matches!(doc.set_view_study(normal(), &source, ready), Err(Error::CanvasNotReady)));
    let fresh = doc.snapshot(token)?;
    assert_eq!(before.stamp, fresh.stamp);
    assert_eq!(before.view_study, fresh.view_study);
    Ok(())
}

#[cfg(feature = "native-viewport")]
#[test]
#[ignore = "requires an editable GPU and the serial qualification slot"]
fn view_study_normal_clears_legacy_grey_and_lost_readback_spends_review() -> Result<(), Error> {
    let scratch = Scratch::create()?;
    let mut doc = scratch.fixture()?;
    let token = doc.token().ok_or(Reject::Detached)?;
    let s = Arc::clone(&doc.get(token)?.session);
    let source = Arc::downgrade(&s);
    s.use_gpu(menrva_gpu::Gpu::headless().map_err(|_| Error::CanvasNotReady)?);
    s.show_in(240, 180);
    s.set_display_scale(1.);
    s.fit_view();
    assert!(s.canvas_thumbnail(24).is_some());
    let original = doc.snapshot(token)?;
    let ready = || Ok(HostWork::Settled);
    s.set_grey_view(true);
    let grey = doc.snapshot(token)?;
    assert_eq!(grey.stamp, original.stamp);
    assert!(matches!(
        doc.set_view_study(original.request_view_study(ViewStudy::Off), &source, ready),
        Err(Error::StaleReview)
    ));
    let normal = doc.set_view_study(grey.request_view_study(ViewStudy::Off), &source, ready)?;
    assert!(matches!(normal.outcome, ViewStudyOutcome::Requested(state) if state.confirms(ViewStudy::Off)));
    assert!(!s.grey_view());
    assert_eq!(normal.scene_epoch.strong_count(), 1);
    let previous = doc.snapshot(token)?;
    let request = || previous.request_view_study(ViewStudy::Value5);
    let lost = doc.set_view_study(request(), &source, || {
        if s.view_study() == ViewStudy::Value5 { Err(Reject::Stale) } else { ready() }
    })?;
    assert_eq!(lost.outcome, ViewStudyOutcome::Unconfirmed);
    assert_eq!(normal.scene_epoch.strong_count(), 0);
    assert_ne!(lost.before, lost.after);
    assert_eq!(lost.after.edits(), original.stamp.edits());
    assert!(matches!(doc.set_view_study(request(), &source, ready), Err(Error::StaleReview)));
    assert_eq!(s.view_study(), ViewStudy::Value5);
    drop(s);
    let reviewed = retire(&mut doc, token)?;
    assert_eq!(doc.commit(reviewed, Leave::DiscardReviewedChanges, Next::Close, HostWork::Settled)?, None);
    Ok(())
}

#[test]
fn settled_studio_work_does_not_attest_deselect_lifecycle() -> Result<(), Error> {
    use crate::document_worker::WorkerHost;
    let scratch = Scratch::create()?;
    let doc = scratch.fixture()?;
    let token = doc.token().ok_or(Reject::Detached)?;
    let session = &doc.get(token)?.session;
    let (factory, _actions) = crate::studio_action_host::channel();
    let host = factory.host();
    assert_eq!(host.work(), HostWork::Settled);
    assert_eq!(host.selection_mode(token, session), selection::Mode::Unknown);
    assert_eq!(host.deselect_lifecycle(token, session), HostWork::Outstanding);
    Ok(())
}

#[test]
fn deselect_rejects_foreign_sources_and_an_unbound_canvas() -> Result<(), Error> {
    let scratch = Scratch::create()?;
    let mut doc = scratch.fixture()?;
    let token = doc.token().ok_or(Reject::Detached)?;
    let stamp = doc.snapshot(token)?.stamp;
    let other = CanvasSession::new(24, 18);
    let ready = |_: &CanvasSession| Ok((HostWork::Settled, selection::Mode::Unknown));
    assert!(matches!(doc.deselect(stamp, &Arc::downgrade(&other), ready), Err(Error::Dispatch(Reject::Stale))));
    let source = doc.frame_source(token)?;
    assert!(matches!(doc.deselect(stamp, &source, ready), Err(Error::CanvasNotReady)));
    assert_eq!(doc.snapshot(token)?.stamp, stamp);
    Ok(())
}

#[cfg(feature = "native-viewport")]
#[test]
#[ignore = "requires an editable GPU and the serial qualification slot"]
fn deselect_spends_the_review_once_and_keeps_uncertain_writes_terminal() -> Result<(), Error> {
    use menrva_core::{SelectKind, SelectTouch, SelectionJoin};
    let scratch = Scratch::create()?;
    let mut doc = scratch.fixture()?;
    let token = doc.token().ok_or(Reject::Detached)?;
    let s = Arc::clone(&doc.get(token)?.session);
    let source = Arc::downgrade(&s);
    // Synthetic lifecycle owner for this isolated core fixture only.
    // The real Studio host has no such authority.
    let qualified = |_: &CanvasSession| Ok((HostWork::Settled, selection::Mode::Closed));
    s.use_gpu(menrva_gpu::Gpu::headless().map_err(|_| Error::CanvasNotReady)?);
    s.show_in(240, 180);
    s.set_display_scale(1.);
    s.fit_view();
    assert!(s.canvas_thumbnail(24).is_some());
    assert!(!s.has_selection());
    // Fixture setup only. N3's direct_selection_contract covers asymmetric
    // layer coverage, exact restored mask bytes and unchanged layer pixels.
    s.select_invert();
    assert!(s.has_selection());
    let before = doc.snapshot(token)?;
    assert!(matches!(
        doc.deselect(before.stamp, &source, |_| Ok((HostWork::Outstanding, selection::Mode::Closed))),
        Err(Error::Busy)
    ));
    s.set_touch_filling(Some(menrva_core::Fill { r: 0., g: 0., b: 0., threshold: 0.5 }));
    assert!(!s.select_hover_mark());
    for mode in [selection::Mode::Unknown, selection::Mode::ContinueFill] {
        assert!(matches!(doc.deselect(before.stamp, &source, |_| Ok((HostWork::Settled, mode))), Err(Error::Busy)));
        assert!(s.has_selection());
        assert_eq!(doc.snapshot(token)?.stamp, before.stamp);
    }
    s.set_touch_filling(None);
    s.set_touch_selecting(Some(SelectTouch { kind: SelectKind::Freehand, join: SelectionJoin::Add, threshold: 0.5 }));
    assert!(s.select_hover_mark());
    let open = doc.snapshot(token)?.stamp;
    assert!(matches!(doc.deselect(open, &source, qualified), Err(Error::Busy)));
    s.set_touch_selecting(None);
    assert!(!s.select_hover_mark());
    assert!(s.has_selection());
    let reviewed = doc.snapshot(token)?;
    // A lost stage at the last pre-write check must not spend the review.
    let checked = std::cell::Cell::new(false);
    let revoked = doc.deselect(reviewed.stamp, &source, |current| {
        if checked.replace(true) { Err(Reject::Stale) } else { qualified(current) }
    });
    assert!(matches!(revoked, Err(Error::Dispatch(Reject::Stale))));
    assert_eq!(doc.snapshot(token)?.stamp, reviewed.stamp);
    assert!(s.has_selection());
    let receipt = doc.deselect(reviewed.stamp, &source, qualified)?;
    assert_eq!(receipt.before, reviewed.stamp);
    let DeselectOutcome::Cleared(fresh) = receipt.outcome else { return Err(Error::HistoryUnavailable) };
    assert_eq!(receipt.after, fresh.stamp);
    assert_eq!(fresh.revision, reviewed.revision.checked_add(1).ok_or(Reject::Exhausted)?);
    assert!(!s.has_selection());
    assert!(matches!(doc.deselect(reviewed.stamp, &source, qualified), Err(Error::StaleReview)));
    assert!(matches!(doc.deselect(fresh.stamp, &source, qualified), Err(Error::NoSelection)));
    let undo = doc.history(fresh.stamp, History::Undo)?;
    assert!(s.has_selection());
    let redo = doc.history(undo.after, History::Redo)?;
    assert!(!s.has_selection());
    let restored = doc.history(redo.after, History::Undo)?;
    assert!(s.has_selection());
    // Withdraw readiness precisely after the core mask was changed.
    let lost = doc.deselect(restored.after, &source, |current| {
        if current.has_selection() { qualified(current) } else { Err(Reject::Stale) }
    })?;
    assert!(matches!(lost.outcome, DeselectOutcome::Unconfirmed));
    assert!(!s.has_selection());
    assert_ne!(lost.after, restored.after);
    assert!(matches!(doc.deselect(restored.after, &source, qualified), Err(Error::StaleReview)));
    drop(s);
    let reviewed = retire(&mut doc, token)?;
    assert_eq!(doc.commit(reviewed, Leave::DiscardReviewedChanges, Next::Close, HostWork::Settled)?, None);
    Ok(())
}

#[test]
fn clipboard_review_tracks_the_live_owner_through_tick_retirement_and_resume() -> Result<(), Error> {
    let scratch = Scratch::create()?;
    let mut doc = scratch.fixture()?;
    let other = scratch.fixture()?;
    let token = doc.token().ok_or(Reject::Detached)?;
    let original = Arc::downgrade(&doc.get(token)?.session);
    let first = doc.snapshot(token)?.stamp;
    let mut binding = clipboard::Binding::default();
    let mut inspect =
        |doc: &DocumentSession, stamp, work| binding.inspect(doc, stamp, clipboard::Intent::PasteExternal, work);
    assert!(matches!(inspect(&other, first, HostWork::Settled), Err(ClipboardError::Stale)));
    assert!(matches!(inspect(&doc, first, HostWork::Outstanding), Err(ClipboardError::Busy)));
    // The original live record resolves. Target admission still rejects an unshown canvas.
    let (live, now) = doc.clipboard_context(first).map_err(|_| Error::StaleReview)?;
    assert!(original.ptr_eq(&Arc::downgrade(&live.session)));
    assert_eq!(now.stamp, first);
    assert!(!now.canvas_made);
    assert!(matches!(inspect(&doc, first, HostWork::Settled), Err(ClipboardError::Busy)));

    doc.submit(token, Request::Tick(1.)).map_err(|r| r.reason)?;
    assert!(matches!(doc.clipboard_context(first), Err(ClipboardError::Busy)));
    assert_eq!(doc.advance(token)?, Progress::Executed);
    let current = doc.snapshot(token)?.stamp;
    assert_eq!(current.edits(), first.edits());
    assert_ne!(current, first);
    assert!(matches!(inspect(&doc, first, HostWork::Settled), Err(ClipboardError::Stale)));

    doc.begin_retirement(token)?;
    assert!(matches!(inspect(&doc, current, HostWork::Settled), Err(ClipboardError::Stale)));
    assert_eq!(doc.advance(token)?, Progress::Executed);
    let review = doc.finish_retirement(token)?;
    assert!(matches!(inspect(&doc, review, HostWork::Settled), Err(ClipboardError::Stale)));
    let resumed = doc.resume(token)?;
    assert!(original.ptr_eq(&Arc::downgrade(&doc.get(resumed)?.session)));
    assert!(matches!(inspect(&doc, current, HostWork::Settled), Err(ClipboardError::Stale)));
    let fresh = doc.snapshot(resumed)?.stamp;
    assert!(doc.clipboard_context(fresh).is_ok());
    let close = retire(&mut doc, resumed)?;
    assert_eq!(doc.commit(close, Leave::DiscardReviewedChanges, Next::Close, HostWork::Settled)?, None);
    assert!(matches!(inspect(&doc, fresh, HostWork::Settled), Err(ClipboardError::Stale)));
    Ok(())
}

#[cfg(feature = "native-viewport")]
#[test]
#[ignore = "requires an editable GPU and the serial qualification slot"]
fn clipboard_review_accepts_only_the_original_mounted_document() -> Result<(), Error> {
    let scratch = Scratch::create()?;
    let mut doc = scratch.fixture()?;
    let token = doc.token().ok_or(Reject::Detached)?;
    let session = Arc::clone(&doc.get(token)?.session);
    session.use_gpu(menrva_gpu::Gpu::headless().map_err(|_| Error::CanvasNotReady)?);
    session.show_in(240, 180);
    session.set_display_scale(1.);
    session.fit_view();
    assert!(session.canvas_thumbnail(24).is_some());
    let before = doc.snapshot(token)?;
    let mut binding = clipboard::Binding::default();
    let intent = clipboard::Intent::PasteExternal;
    // Inspection only. No window, system data, paste or publication.
    let inspected = binding.inspect(&doc, before.stamp, intent, HostWork::Settled);
    assert!(inspected.is_ok(), "initial inspection failed with {:?}", inspected.err());
    binding.invalidate();
    assert_eq!(doc.snapshot(token)?.stamp, before.stamp);
    retire(&mut doc, token)?;
    let resumed = doc.resume(token)?;
    assert!(Arc::ptr_eq(&session, &doc.get(resumed)?.session));
    assert!(matches!(binding.inspect(&doc, before.stamp, intent, HostWork::Settled), Err(ClipboardError::Stale)));
    let fresh = doc.snapshot(resumed)?.stamp;
    let inspected = binding.inspect(&doc, fresh, intent, HostWork::Settled);
    assert!(inspected.is_ok(), "resumed inspection failed with {:?}", inspected.err());
    Ok(())
}

#[test]
fn handoff_refuses_each_independent_busy_reason() -> Result<(), Error> {
    let ready = Busy {
        queued: (0, 0),
        returned_actions: 0,
        input_unsettled: false,
        editor_open: false,
        export_stage: String::new(),
        canvas_error: None,
    };
    ready.check_handoff(HostWork::Settled)?;
    assert!(matches!(ready.check_handoff(HostWork::Outstanding), Err(Error::Busy)));
    for blocked in [
        Busy { queued: (1, 1), ..ready.clone() },
        Busy { returned_actions: 1, ..ready.clone() },
        Busy { input_unsettled: true, ..ready.clone() },
        Busy { editor_open: true, ..ready.clone() },
        Busy { export_stage: "writing".into(), ..ready.clone() },
        Busy { canvas_error: Some("device lost".into()), ..ready },
    ] {
        assert!(matches!(blocked.check_handoff(HostWork::Settled), Err(Error::Busy)));
    }
    Ok(())
}

#[test]
fn package_admission_preserves_native_paths_and_exact_choice() -> Result<(), Error> {
    let scratch = Scratch::create()?;
    let gallery = scratch.0.join("gallery");
    fs::create_dir(&gallery).map_err(Error::Lock)?;
    let file = scratch.0.join("Etude.procraft");
    assert!(package_path(&gallery.join("bad.procraft"), &gallery, false).is_err());
    assert!(package_path(Path::new("relative.procraft"), &gallery, false).is_err());
    assert!(package_path(&scratch.0.join("wrong.png"), &gallery, false).is_err());
    assert_eq!(PathBuf::from(package_path(&file, &gallery, false)?), file);
    assert!(package_path(&file, &gallery, true).is_err());
    fs::write(&file, b"user bytes").map_err(Error::Lock)?;
    assert!(package_path(&file, &gallery, false).is_err());
    assert_eq!(PathBuf::from(package_path(&file, &gallery, true)?), file);
    #[cfg(unix)]
    {
        let link = scratch.0.join("alias.procraft");
        std::os::unix::fs::symlink(&file, &link).map_err(Error::Lock)?;
        assert!(package_path(&link, &gallery, true).is_err());
        assert!(package_path(&link, &gallery, false).is_err());
    }
    assert_eq!(fs::read(file).map_err(Error::Lock)?, b"user bytes");
    Ok(())
}

#[test]
fn cancelled_package_and_failed_import_retain_the_active_document() -> Result<(), Error> {
    let scratch = Scratch::create()?;
    let mut d = scratch.fixture()?;
    let token = d.token().ok_or(Reject::Detached)?;
    let stamp = d.snapshot(token)?.stamp;
    assert!(d.save_package(stamp, None, HostWork::Settled)?.is_none());
    let file = scratch.0.join("choice.procraft");
    let choice = PackageCopy {
        target: PackageTarget::Create(file.clone()),
        seed: 1,
        time_lapse: None,
        material_copy_confirmed: false,
    };
    assert!(matches!(d.save_package(stamp, Some(choice), HostWork::Settled), Err(Error::CanvasNotReady)));
    assert!(!file.exists());
    fs::write(&file, b"not a package").map_err(Error::Lock)?;
    let review = retire(&mut d, token)?;
    let target = Next::Replace(Start::ImportPackage(file));
    assert!(matches!(d.commit(review, Leave::DiscardReviewedChanges, target, HostWork::Settled), Err(Error::Core(_))));
    let current = d.resume(token)?;
    assert!(d.snapshot(current)?.dirty);
    Ok(())
}

#[cfg(feature = "native-viewport")]
#[test]
#[ignore = "requires an editable GPU and the serial native qualification slot"]
fn material_preclaim_loses_actual_studio_owner_with_live_renderer() -> Result<(), Error> {
    use crate::{
        document_worker::{ViewStudyFrame, WorkerHost},
        native_viewport::NativeViewport,
        staging::StagingPool,
        studio_action_host::{self, CursorPolicy},
        viewport::TargetLimits,
        viewport_runtime::native::{Receipt, Renderer, Request as Frame},
    };
    use std::cell::Cell;
    let scratch = Scratch::create()?;
    let gallery = Gallery {
        store: ArtworkStore::open(scratch.0.join("gallery").to_str().ok_or(Error::LocationChanged)?.to_owned()),
        locks: scratch.0.join("open"),
        limits: (2, 2),
    };
    let obj = b"v 0 0 0\nv 1 0 0\nv 0 1 0\nvt 0 0\nvt 1 0\nvt 0 1\no Flag\nusemtl Flag\nf 1/1 2/2 3/3\n";
    let s = CanvasSession::open_model(obj.to_vec(), "flag.obj".into(), Vec::new(), "Flag".into(), 64)?;
    let mut doc = DocumentSession { live: Some(gallery.attach(Arc::clone(&s), None)?), gallery };
    let token = doc.token().ok_or(Reject::Detached)?;
    let limits = TargetLimits { max_edge: 65, max_bytes: 65 * 37 * 4 };
    let (factory, mut actions) = studio_action_host::channel();
    let mut renderer = Renderer::<_, ViewStudyFrame, _>::new(
        factory.host(),
        menrva_gpu::Gpu::headless,
        limits,
        StagingPool::new(2, 2 * 65 * 37 * 4),
    );
    let bound = renderer.frame(token, &s, Frame::bind(token));
    let stage = crate::document_worker::PaintStage::bound(&bound).ok_or(Error::CanvasNotReady)?;
    let Receipt::Bound { session, binding, .. } = bound else { return Err(Error::CanvasNotReady) };
    let mut view = NativeViewport::new().map_err(|_| Error::CanvasNotReady)?;
    view.attach(Some(*binding)).map_err(|_| Error::CanvasNotReady)?;
    assert!(actions.attach(token, &session, CursorPolicy::Hidden));
    let witness = stage.publication_binding(&mut view).map_err(|_| Error::CanvasNotReady)?;
    let stamp = doc.snapshot(token)?.stamp;
    let permit = || stage.permit(HostWork::Settled);
    let review = doc.model_layers(stamp, permit(), || renderer.work())?;
    let key = review.materials().find(|m| m.active).ok_or(Error::Model(model::Refusal::Missing))?.key;
    let lock = || review.material_request(key, model::MaterialAction::SetLocked(true)).map_err(Error::Model);
    let original = s.texture_sets_locked();
    let owner = Cell::new(Some(actions));
    let queries = Cell::new(0_u32);
    let result = doc.model_layer_action(stamp, lock()?, &permit(), || {
        // Admission and layer handoff see the real settled host. Withdraw
        // the actual action owner on the post-reread, pre-setter query.
        queries.set(queries.get() + 1);
        if queries.get() == 3 {
            drop(owner.take());
        }
        renderer.work()
    });
    assert_eq!(queries.get(), 3);
    assert_eq!(renderer.work(), HostWork::Outstanding);
    assert!(witness.live(token));
    assert!(matches!(result, Err(Error::Busy)));
    assert_eq!(s.texture_sets_locked(), original);
    assert_eq!(doc.snapshot(token)?.stamp, stamp);
    assert!(matches!(
        doc.model_layer_action(stamp, lock()?, &permit(), || renderer.work()),
        Err(Error::Model(model::Refusal::Stale))
    ));
    Ok(())
}

#[test]
fn material_claim_requires_the_original_target_and_exact_change() -> Result<(), model::Refusal> {
    use model::{Channel, ModelCall::*, Part, ReadModel, Refusal, Scope};
    let part = Part { name: "same".into(), hidden: false, locked: false };
    let mut state = ReadModel {
        revision: 5,
        scope: Scope { part: 1, channel: Channel::Color },
        parts: vec![part.clone(), part],
        meshes: vec![],
        active_meshes: vec![],
        layers: vec![],
        blends: vec![],
        solo: None,
        tile_chosen: false,
        flat: false,
        placing: false,
        can_add: true,
        can_undo: false,
        can_redo: true,
    };
    let prepare = |read: &ReadModel, call| MaterialClaim::prepare(read, &call);
    for call in [MaterialHidden(0, true), MaterialLocked(0, true)] {
        assert!(matches!(prepare(&state, call), Err(Refusal::WrongScope)));
    }
    for call in [MeshHidden(1, true), PickMesh(1), ChooseCurrentTile(Channel::Color), LeaveCurrentTile] {
        assert!(matches!(prepare(&state, call), Err(Refusal::WrongKind)));
    }
    assert!(matches!(prepare(&state, MaterialHidden(1, false)), Err(Refusal::NoChange)));
    let hide = prepare(&state, MaterialHidden(1, true))?;
    assert_eq!(hide.action, model::MaterialAction::SetHidden(true));
    assert!(hide.confirm(&state).is_none());
    state.parts.last_mut().ok_or(Refusal::Missing)?.hidden = true;
    state.revision += 1;
    assert!(hide.confirm(&state).is_none());
    state.can_undo = true;
    state.can_redo = false;
    assert_eq!(
        hide.confirm(&state),
        Some(MaterialFlags { revision: 6, hidden: true, locked: false, can_undo: true, can_redo: false })
    );
    let lock = prepare(&state, MaterialLocked(1, true))?;
    state.parts.last_mut().ok_or(Refusal::Missing)?.locked = true;
    state.revision += 1;
    assert!(lock.confirm(&state).is_some());
    for call in [MaterialHidden(1, false), MaterialLocked(1, false)] {
        assert!(prepare(&state, call).is_ok());
    }
    let mut changed = state.clone();
    changed.parts.first_mut().ok_or(Refusal::Missing)?.locked = true;
    assert!(lock.confirm(&changed).is_none());
    for other in [
        ReadModel { scope: Scope { channel: Channel::Metallic, ..state.scope }, ..state.clone() },
        ReadModel { tile_chosen: true, ..state.clone() },
        ReadModel { flat: true, ..state.clone() },
        ReadModel { placing: true, ..state.clone() },
        ReadModel { revision: u64::MAX, ..state.clone() },
    ] {
        assert!(lock.confirm(&other).is_none());
        assert!(prepare(&other, MaterialLocked(1, false)).is_err());
    }
    Ok(())
}
