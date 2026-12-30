//! Actual shared-core 2D layer actions and the public GPUI inspector route.
//! No test-only core mutation, mock LayerSource or user artwork.
#![cfg(feature = "core-adapter")]

use menrva_core::{CanvasSession, LayerInfo, LayerType, ThumbnailImage, read_upright};
use menrva_gpui_experiment::layers_panel::{
    Context, Disabled, HostRoute, Inspector, LayerSource, Outcome, PanelAction, Request, RowAction, RowKey,
};
use std::{
    error::Error,
    fs::{self, DirBuilder},
    io::ErrorKind,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

type ContractResult<T = ()> = Result<T, Box<dyn Error>>;
const W: u32 = 3;
const H: u32 = 2;
// Non-symmetric, full painted extent, includes a transparent interior pixel.
// Opaque edge pixels keep the thumbnail/full-layer bounds identical.
const STRAIGHT: [u8; 24] =
    [80, 120, 200, 255, 19, 41, 83, 0, 240, 30, 120, 128, 16, 230, 77, 255, 200, 100, 50, 64, 63, 91, 178, 255];
const PREMULTIPLIED: [u8; 24] =
    [80, 120, 200, 255, 0, 0, 0, 0, 120, 15, 60, 128, 16, 230, 77, 255, 50, 25, 13, 64, 63, 91, 178, 255];

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> ContractResult<Self> {
        static SERIAL: AtomicU64 = AtomicU64::new(0);
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        for _ in 0..32 {
            let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("menrva-gpui-layer-contract-{}-{stamp}-{serial}", std::process::id()));
            let mut builder = DirBuilder::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::DirBuilderExt;
                builder.mode(0o700);
            }
            match builder.create(&path) {
                Ok(()) => return Ok(Self(path)),
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                Err(e) => return Err(e.into()),
            }
        }
        Err("could not create exclusive fixture directory".into())
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            eprintln!("fixture cleanup failed for {}: {error}", self.0.display());
        }
    }
}

fn path_text(path: &Path) -> ContractResult<String> {
    path.to_str().map(str::to_owned).ok_or_else(|| "test path is not UTF-8".into())
}
fn checked<T>(result: Result<T, Disabled>) -> ContractResult<T> {
    result.map_err(|reason| format!("layer inspector refused: {reason:?}").into())
}
fn fixture() -> ContractResult<(Arc<CanvasSession>, u64)> {
    let session = CanvasSession::from_image(
        ThumbnailImage { width: W, height: H, rgba: STRAIGHT.to_vec() },
        "Synthetic layer history".into(),
    );
    session.set_shown(false);
    let rows = session.layers();
    assert_eq!(rows.len(), 1);
    let base = rows.into_iter().find(|r| r.current).ok_or("missing base layer")?;
    assert_ne!(base.id, 0);
    assert_eq!(base.kind, LayerType::Paint);
    Ok((session, base.id))
}
fn ids(session: &CanvasSession) -> Vec<u64> {
    session.layers().into_iter().map(|r| r.id).collect()
}
fn row(session: &CanvasSession, id: u64) -> ContractResult<LayerInfo> {
    session.layers().into_iter().find(|r| r.id == id).ok_or_else(|| format!("layer {id} absent").into())
}
fn current(session: &CanvasSession) -> ContractResult<u64> {
    session.layers().into_iter().find(|r| r.current).map(|r| r.id).ok_or_else(|| "missing current row".into())
}
fn row_key(inspector: &mut Inspector<CanvasSession>, id: u64) -> ContractResult<RowKey> {
    let snapshot = checked(inspector.refresh(Context::Ready))?;
    assert!(!snapshot.model_unsupported());
    snapshot.rows().find_map(|r| (r.data.id == id).then_some(r.key)).ok_or_else(|| format!("missing row {id}").into())
}
fn row_request(inspector: &mut Inspector<CanvasSession>, id: u64, action: RowAction) -> ContractResult<Request> {
    let key = row_key(inspector, id)?;
    let snapshot = inspector.snapshot().ok_or("missing refreshed snapshot")?;
    checked(snapshot.row_request(key, action))
}
fn apply_row(inspector: &mut Inspector<CanvasSession>, id: u64, action: RowAction) -> ContractResult {
    let request = row_request(inspector, id, action)?;
    assert_eq!(inspector.execute(request, Context::Ready), Outcome::Applied);
    assert!(inspector.snapshot().is_none(), "successful mutation invalidates old presentation");
    Ok(())
}
fn add_paint(inspector: &mut Inspector<CanvasSession>, session: &CanvasSession) -> ContractResult<u64> {
    let issued = {
        let snapshot = checked(inspector.refresh(Context::Ready))?;
        checked(snapshot.panel_request(PanelAction::AddPaint))?
    };
    let before = ids(session);
    assert_eq!(inspector.execute(issued, Context::Ready), Outcome::Applied);
    let fresh = current(session)?;
    assert_ne!(fresh, 0);
    assert!(!before.contains(&fresh));
    assert_eq!(ids(session).len(), before.len() + 1);
    Ok(fresh)
}
fn expect_host(inspector: &mut Inspector<CanvasSession>, id: u64, route: HostRoute) -> ContractResult {
    let key = row_key(inspector, id)?;
    let snapshot = inspector.snapshot().ok_or("missing snapshot")?;
    assert!(matches!(
        snapshot.row_request(key, RowAction::Host(route)),
        Err(Disabled::HostRequired(got)) if got == route
    ));
    Ok(())
}
fn duplicate_external(
    inspector: &mut Inspector<CanvasSession>,
    session: &CanvasSession,
    id: u64,
) -> ContractResult<u64> {
    // A qualified application host must own duplication. This direct call
    // in the fixture is not a demonstration that the GPUI host is implemented.
    expect_host(inspector, id, HostRoute::Duplicate)?;
    inspector.invalidate();
    let old = ids(session);
    let copy = session.duplicate_layer(id).ok_or("actual core refused duplicate")?;
    assert!(!old.contains(&copy));
    assert_eq!(current(session)?, copy);
    Ok(copy)
}
fn move_external(
    inspector: &mut Inspector<CanvasSession>,
    session: &CanvasSession,
    id: u64,
    bottom_position: u32,
) -> ContractResult {
    expect_host(inspector, id, HostRoute::DragReorder)?;
    inspector.invalidate();
    assert!(session.move_layer(id, bottom_position));
    Ok(())
}
fn check_projection(inspector: &mut Inspector<CanvasSession>, session: &CanvasSession) -> ContractResult {
    let expected = session.layers();
    let snapshot = checked(inspector.refresh(Context::Ready))?;
    assert_eq!(snapshot.revision(), session.info().revision);
    assert!(!snapshot.model_unsupported());
    let actual: Vec<_> = snapshot.rows().collect();
    assert_eq!(actual.len(), expected.len());
    for (shown, real) in actual.iter().zip(expected) {
        assert_eq!(shown.key.layer(), real.id);
        assert_eq!(shown.data.name, real.name);
        assert_eq!(shown.data.current, real.current);
        assert_eq!(shown.data.locked, real.locked);
        assert_eq!(shown.data.visible, real.visible);
        assert_eq!(shown.data.opacity.to_bits(), real.opacity.to_bits());
        assert_eq!(shown.checked, real.visible && !real.soloed_out);
        assert_eq!(shown.selected, real.current || real.picked);
    }
    Ok(())
}
fn decode_layer(dir: &Path, id: u64) -> ContractResult<(u32, u32, Vec<u8>)> {
    let bytes = fs::read(dir.join("layers").join(format!("{id}.png")))?;
    assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    let image = read_upright(&bytes)?.to_rgba8();
    Ok((image.width(), image.height(), image.into_raw()))
}
fn check_pixels(dir: &Path, base: u64, duplicate: u64, blank: u64) -> ContractResult {
    // Separate public desktop PNG decoder; expected bytes not generated by
    // the save encoder, layer copy implementation or its readback verifier.
    assert_eq!(decode_layer(dir, base)?, (W, H, PREMULTIPLIED.to_vec()));
    assert_eq!(decode_layer(dir, duplicate)?, (W, H, PREMULTIPLIED.to_vec()));
    // Actual native persistence compacts a completely clear layer to 1×1.
    assert_eq!(decode_layer(dir, blank)?, (1, 1, vec![0, 0, 0, 0]));
    Ok(())
}

#[test]
fn real_unshown_layer_edit_routes_and_external_copy_reorder_preserve_native_pixels() -> ContractResult {
    fn port<S: LayerSource>() {}
    port::<CanvasSession>();
    let _: fn(&CanvasSession) -> u64 = CanvasSession::add_layer;
    let _: fn(&CanvasSession, u64) -> Option<u64> = CanvasSession::duplicate_layer;
    let _: fn(&CanvasSession, u64, u32) -> bool = CanvasSession::move_layer;
    let _: fn(&CanvasSession, u64, bool) -> bool = CanvasSession::set_layer_visible;
    let _: fn(&CanvasSession, u64, bool) -> bool = CanvasSession::set_layer_locked;
    let _: fn(&CanvasSession, u64, f32, bool) -> bool = CanvasSession::set_layer_opacity;
    let _: fn(&CanvasSession) -> Option<String> = CanvasSession::undo;
    let _: fn(&CanvasSession) -> Option<String> = CanvasSession::redo;

    let root = Scratch::new()?;
    let dir = root.path("artwork");
    let (session, base) = fixture()?;
    let original_base = row(&session, base)?;
    let mut inspector = checked(Inspector::new(&session))?;
    let blank = add_paint(&mut inspector, &session)?;
    assert_eq!(ids(&session), [blank, base]);
    assert_eq!(current(&session)?, blank);
    // Duplicate names must not make row identity ambiguous.
    apply_row(&mut inspector, blank, RowAction::Rename("Same name".into()))?;
    apply_row(&mut inspector, base, RowAction::Rename("Same name".into()))?;
    let base_key = row_key(&mut inspector, base)?;
    let blank_key = row_key(&mut inspector, blank)?;
    assert_ne!(base_key, blank_key);
    assert_ne!(base_key.element_id(), blank_key.element_id());
    apply_row(&mut inspector, blank, RowAction::TapVisibility)?;
    assert!(!row(&session, blank)?.visible);
    assert!(row(&session, base)?.visible);
    apply_row(&mut inspector, blank, RowAction::ToggleLock)?;
    assert!(row(&session, blank)?.locked);
    let locked_snapshot = checked(inspector.refresh(Context::Ready))?;
    let locked_rev = session.info().revision;
    assert!(matches!(locked_snapshot.row_request(blank_key, RowAction::Rename("no".into())), Err(Disabled::Locked)));
    assert_eq!(session.info().revision, locked_rev);
    apply_row(&mut inspector, blank, RowAction::ToggleLock)?;
    apply_row(&mut inspector, blank, RowAction::Opacity(0.625))?;
    assert!(!row(&session, blank)?.locked);
    assert_eq!(row(&session, blank)?.opacity.to_bits(), 0.625_f32.to_bits());
    apply_row(&mut inspector, blank, RowAction::TapVisibility)?;
    assert!(row(&session, blank)?.visible);
    assert_eq!(row(&session, base)?.opacity.to_bits(), original_base.opacity.to_bits());
    assert_eq!(row(&session, base)?.locked, original_base.locked);

    let copy = duplicate_external(&mut inspector, &session, base)?;
    assert_eq!(ids(&session), [blank, copy, base]);
    apply_row(&mut inspector, copy, RowAction::Rename("Copied pixels".into()))?;
    // The direct core move uses bottom-first position after removing the
    // moving layer. The public panel is intentionally top-first.
    move_external(&mut inspector, &session, blank, 0)?;
    assert_eq!(ids(&session), [copy, base, blank]);
    assert_eq!(current(&session)?, copy);
    check_projection(&mut inspector, &session)?;
    let expected = session.layers();

    // A committed inspector opacity must not leave an unfinished live
    // slider transaction preventing the normal idle save.
    assert!(session.save_if_idle(path_text(&dir)?)?);
    assert_eq!(session.edits_saved(), Some(session.edits()));
    check_pixels(&dir, base, copy, blank)?;
    drop(inspector);
    drop(session);
    let reopened = CanvasSession::open(path_text(&dir)?)?;
    assert_eq!(reopened.layers(), expected);
    assert_eq!(ids(&reopened), [copy, base, blank]);
    assert_eq!(current(&reopened)?, copy);
    check_pixels(&dir, base, copy, blank)?;
    let mut reopened_panel = checked(Inspector::new(&reopened))?;
    check_projection(&mut reopened_panel, &reopened)?;
    Ok(())
}

#[test]
fn real_inspector_cancellation_stale_busy_and_cross_session_requests_refuse_without_mutation() -> ContractResult {
    let (session, base) = fixture()?;
    let (foreign, foreign_base) = fixture()?;
    let mut panel = checked(Inspector::new(&session))?;
    let mut other = checked(Inspector::new(&foreign))?;
    let before = session.layers();
    let original_revision = session.info().revision;
    let foreign_before = foreign.layers();
    let foreign_revision = foreign.info().revision;

    let cancelled = row_request(&mut panel, base, RowAction::Rename("Discard draft".into()))?;
    assert_eq!(cancelled.cancel(), Outcome::Cancelled);
    assert_eq!(session.layers(), before);
    assert_eq!(session.info().revision, original_revision);

    let duplicate = row_request(&mut panel, base, RowAction::ToggleLock)?;
    let still_pending = row_request(&mut panel, base, RowAction::Rename("obsolete".into()))?;
    assert_eq!(panel.execute(duplicate, Context::Busy), Outcome::Refused(Disabled::Busy));
    assert!(panel.snapshot().is_none());
    assert_eq!(panel.execute(still_pending, Context::Ready), Outcome::Refused(Disabled::Stale));
    assert_eq!(session.layers(), before);
    assert_eq!(session.info().revision, original_revision);

    // Real core changes can happen before a UI refresh. Do not invalidate in
    // this deliberate negative control; the live reread must catch it.
    let stale = row_request(&mut panel, base, RowAction::ToggleLock)?;
    assert!(session.set_layer_visible(base, false));
    let externally_changed = session.layers();
    let revision_after_outside = session.info().revision;
    assert_eq!(panel.execute(stale, Context::Ready), Outcome::Refused(Disabled::Stale));
    assert_eq!(session.layers(), externally_changed);
    assert_eq!(session.info().revision, revision_after_outside);
    assert!(!row(&session, base)?.visible);
    assert!(!row(&session, base)?.locked);

    let cross = row_request(&mut panel, base, RowAction::Rename("wrong owner".into()))?;
    let foreign_key = row_key(&mut other, foreign_base)?;
    assert_eq!(other.execute(cross, Context::Ready), Outcome::Refused(Disabled::Stale));
    let foreign_snapshot = other.snapshot().ok_or("missing foreign snapshot")?;
    let local_key = row_key(&mut panel, base)?;
    assert_ne!(local_key, foreign_key, "row identity belongs to the inspector, even for equal layer IDs");
    assert!(matches!(foreign_snapshot.row_request(local_key, RowAction::Select), Err(Disabled::Stale)));
    assert_eq!(foreign.layers(), foreign_before);
    assert_eq!(foreign.info().revision, foreign_revision);
    assert_eq!(session.layers(), externally_changed);

    let snap = checked(panel.refresh(Context::Ready))?;
    assert!(matches!(snap.row_request(local_key, RowAction::Opacity(f32::NAN)), Err(Disabled::InvalidValue)));
    assert!(matches!(snap.row_request(local_key, RowAction::Opacity(1.1)), Err(Disabled::InvalidValue)));
    assert!(matches!(snap.row_request(local_key, RowAction::Rename("  ".into())), Err(Disabled::InvalidValue)));
    assert!(matches!(snap.row_request(local_key, RowAction::Pick), Err(Disabled::AlreadyCurrent)));
    assert_eq!(session.info().revision, revision_after_outside);
    Ok(())
}

#[test]
fn unshown_history_is_not_advertised_and_real_noops_preserve_content() -> ContractResult {
    let root = Scratch::new()?;
    let dir = root.path("artwork");
    let (session, base) = fixture()?;
    session.save(path_text(&dir)?)?;
    let native_before = fs::read(dir.join("layers").join(format!("{base}.png")))?;
    let rows = session.layers();
    let edits = session.edits();
    assert!(session.duplicate_layer(u64::MAX).is_none());
    assert!(!session.move_layer(u64::MAX, 0));
    assert!(!session.move_layer(base, 0));
    assert!(!session.set_layer_visible(base, true));
    assert!(!session.set_layer_visible(u64::MAX, false));
    assert!(!session.set_layer_locked(base, false));
    assert!(!session.set_layer_locked(u64::MAX, true));
    assert!(!session.set_layer_opacity(base, f32::NAN, true));
    assert!(!session.set_layer_opacity(u64::MAX, 0.5, true));
    assert!(!session.rename_layer(base, row(&session, base)?.name));
    assert_eq!(session.layers(), rows);
    assert_eq!(session.edits(), edits);

    // An unshown pending-pixel document genuinely has no canvas-backed
    // layer undo/redo steps. The panel must not manufacture history support.
    let mut panel = checked(Inspector::new(&session))?;
    let snap = checked(panel.refresh(Context::Ready))?;
    assert!(!session.info().can_undo);
    assert!(!session.info().can_redo);
    assert!(matches!(snap.panel_request(PanelAction::Undo), Err(Disabled::NoHistory)));
    assert!(matches!(snap.panel_request(PanelAction::Redo), Err(Disabled::NoHistory)));
    assert_eq!(session.edits(), edits);
    // Direct unsupported core calls may advance an internal revision; check
    // the actual content and receipt, not a fictional stronger no-op rule.
    panel.invalidate();
    assert!(session.undo().is_none());
    assert!(session.redo().is_none());
    assert_eq!(session.layers(), rows);
    assert_eq!(session.edits_saved(), Some(edits));
    assert_eq!(fs::read(dir.join("layers").join(format!("{base}.png")))?, native_before);
    assert_eq!(decode_layer(&dir, base)?, (W, H, PREMULTIPLIED.to_vec()));
    Ok(())
}

#[cfg(feature = "native-viewport")]
fn assert_history_host(inspector: &mut Inspector<CanvasSession>, action: PanelAction) -> ContractResult {
    let snap = checked(inspector.refresh(Context::Ready))?;
    assert!(matches!(snap.panel_request(action), Err(Disabled::HostRequired(HostRoute::History))));
    Ok(())
}

#[cfg(feature = "native-viewport")]
#[test]
#[ignore = "requires a qualified actual editable offscreen GPU device; run explicitly, no silent skip"]
fn offscreen_real_history_undo_redo_round_trips_layer_stack_and_pixel_members() -> ContractResult {
    let root = Scratch::new()?;
    let dir = root.path("offscreen");
    let (session, base) = fixture()?;
    // prepare_offscreen() enables the export/preview picture-only canvas,
    // not an editable host target. Use the actual native host entry point.
    let gpu = menrva_gpu::Gpu::headless().map_err(|e| format!("editable offscreen device unavailable: {e:?}"))?;
    session.use_gpu(gpu.clone());
    session.show_in(W, H);
    session.fit_view();
    assert!(session.info().error.is_none(), "core canvas creation failed");
    assert!(session.canvas_thumbnail(16).is_some(), "editable canvas is unavailable");
    // Ensure release on early return or panic, before the fixture directory
    // disappears. Offscreen state is this test's own disposable artwork.
    struct Release(Arc<CanvasSession>);
    impl Drop for Release {
        fn drop(&mut self) {
            self.0.release_canvas();
        }
    }
    let release = Release(Arc::clone(&session));
    assert!(!session.info().can_undo);
    assert!(!session.info().can_redo);
    let mut panel = checked(Inspector::new(&session))?;
    let mut states = vec![session.layers()];
    let blank = add_paint(&mut panel, &session)?;
    assert_eq!(ids(&session), [blank, base]);
    states.push(session.layers());
    let copy = duplicate_external(&mut panel, &session, base)?;
    assert_eq!(ids(&session), [blank, copy, base]);
    states.push(session.layers());
    move_external(&mut panel, &session, blank, 0)?;
    assert_eq!(ids(&session), [copy, base, blank]);
    states.push(session.layers());
    apply_row(&mut panel, copy, RowAction::TapVisibility)?;
    assert!(!row(&session, copy)?.visible);
    states.push(session.layers());
    apply_row(&mut panel, copy, RowAction::ToggleLock)?;
    assert!(row(&session, copy)?.locked);
    states.push(session.layers());
    apply_row(&mut panel, base, RowAction::Opacity(0.375))?;
    assert_eq!(row(&session, base)?.opacity.to_bits(), 0.375_f32.to_bits());
    assert_eq!(row(&session, copy)?.opacity.to_bits(), 1.0_f32.to_bits());
    states.push(session.layers());
    check_projection(&mut panel, &session)?;
    assert_eq!(states.len(), 7);
    session.save(path_text(&dir)?)?;
    check_pixels(&dir, base, copy, blank)?;

    for expected in states.iter().rev().skip(1) {
        assert!(session.info().can_undo);
        assert_history_host(&mut panel, PanelAction::Undo)?;
        panel.invalidate();
        // Shipping history may name a step in the current locale. Verify
        // the actual step's state, not translator-dependent strings.
        let _ = session.undo();
        assert_eq!(&session.layers(), expected);
        check_projection(&mut panel, &session)?;
    }
    assert_eq!(ids(&session), [base]);
    assert!(!session.info().can_undo, "each meaningful action must own exactly one history step");
    assert!(session.info().can_redo);
    session.save(path_text(&dir)?)?;
    assert_eq!(decode_layer(&dir, base)?, (W, H, PREMULTIPLIED.to_vec()));
    assert!(!dir.join("layers").join(format!("{copy}.png")).exists());
    assert!(!dir.join("layers").join(format!("{blank}.png")).exists());

    for expected in states.iter().skip(1) {
        assert!(session.info().can_redo);
        assert_history_host(&mut panel, PanelAction::Redo)?;
        panel.invalidate();
        let _ = session.redo();
        assert_eq!(&session.layers(), expected);
        check_projection(&mut panel, &session)?;
    }
    assert!(!session.info().can_redo);
    assert_eq!(ids(&session), [copy, base, blank]);
    assert!(row(&session, copy)?.locked);
    assert!(!row(&session, copy)?.visible);
    assert_eq!(row(&session, base)?.opacity.to_bits(), 0.375_f32.to_bits());
    session.save(path_text(&dir)?)?;
    assert_eq!(session.edits_saved(), Some(session.edits()));
    check_pixels(&dir, base, copy, blank)?;
    let final_rows = session.layers();
    assert_eq!(gpu.errors(), 0, "GPU errors during editable history qualification");
    drop(panel);
    drop(release);
    drop(session);
    let reopened = CanvasSession::open(path_text(&dir)?)?;
    assert_eq!(reopened.layers(), final_rows);
    check_pixels(&dir, base, copy, blank)?;
    Ok(())
}
