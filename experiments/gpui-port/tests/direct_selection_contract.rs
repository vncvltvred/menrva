//! Settled, closed-tool Deselect contract against the real Menrva core.
//! This is not native frame, worker-route, or GPUI control qualification.
#![cfg(all(feature = "core-adapter", feature = "native-viewport"))]

use menrva_core::{CanvasSession, SelectionDisplay, ThumbnailImage};
use menrva_gpu::Gpu;
use std::{
    error::Error,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

type Check<T = ()> = Result<T, Box<dyn Error>>;

const W: u32 = 11;
const H: u32 = 9;

struct Lease(Arc<CanvasSession>);

impl Drop for Lease {
    fn drop(&mut self) {
        self.0.release_canvas();
    }
}

fn fixture() -> Vec<u8> {
    let mut rgba = Vec::with_capacity((W * H * 4) as usize);
    for y in 0..H {
        for x in 0..W {
            let coverage = if (2..=5).contains(&x) && (3..=6).contains(&y) {
                255
            } else if (x, y) == (8, 1) {
                96
            } else {
                0
            };
            rgba.extend([0, 0, 0, coverage]);
        }
    }
    rgba
}

fn read_layer(session: &CanvasSession, id: u64) -> Check<Vec<u8>> {
    let image = session.copy_layer_contents(id).ok_or("missing actual layer readback")?;
    assert_eq!((image.width, image.height), (W, H));
    assert_eq!(image.rgba.len(), (W * H * 4) as usize);
    Ok(image.rgba)
}

// A saved coverage readback is a test-only witness; it is not used by the
// proposed production Deselect route, which never alters the saved list.
fn mask_picture(session: &CanvasSession) -> Check<Vec<u8>> {
    let i = session.saved_selection_count();
    let before = session.edits();
    let next = i.checked_add(1).ok_or("fixture selection count overflow")?;
    assert_eq!(session.save_selection(), next);
    let mask = session.saved_selection_thumbnail(i, W, H).ok_or("missing actual coverage readback")?;
    assert_eq!((mask.width, mask.height), (W, H));
    let (pixels, rest) = mask.rgba.as_chunks::<4>();
    assert!(rest.is_empty());
    let mut coverage = Vec::with_capacity(pixels.len());
    for &[r, g, b, a] in pixels {
        assert_eq!((r, g, b, a), (r, r, r, 255));
        coverage.push(r);
    }
    assert_eq!(session.edits(), before, "test-only saved coverage did not add a history edit");
    Ok(coverage)
}

fn check_closed(session: &CanvasSession) -> Check {
    assert!(session.canvas_made());
    assert!(!session.select_hover_mark(), "never claim an open mode is closed");
    assert!(session.freehand_path().is_empty());
    assert!(session.selection_outlines().is_empty());
    assert!(session.touch_deadline().is_none());
    assert!(session.info().error.is_none());
    assert!(session.model_info().is_none());
    // The core uses try-locks; a renderer may briefly hold the state.
    // Test fails on a sustained non-quiescent owner; never force a tick.
    let limit = Instant::now() + Duration::from_secs(2);
    while !session.touch_input_quiescent() {
        if Instant::now() >= limit {
            return Err("fixture core did not reach touch quiescence".into());
        }
        thread::sleep(Duration::from_millis(2));
    }
    Ok(())
}

/// Synthetic source with exact asymmetric coverage from actual layer pixels.
/// Setup uses the genuine non-gesture select_layer_contents operation, not an
/// Automatic path or SelectionThreshold simulation.
#[test]
#[ignore = "requires actual editable GPU; run explicitly, no silent capability skip"]
fn closed_tool_deselect_has_one_undo_step_and_preserves_exact_layer_bytes() -> Check {
    let gpu = Gpu::headless().map_err(|error| format!("editable GPU unavailable: {error:?}"))?;
    let source = fixture();
    let expected: Vec<u8> = source.as_chunks::<4>().0.iter().map(|&[_, _, _, a]| a).collect();
    let session = CanvasSession::from_image(
        ThumbnailImage { width: W, height: H, rgba: source.clone() },
        "Synthetic closed-tool deselect".into(),
    );
    let lease = Lease(Arc::clone(&session));
    session.use_gpu(gpu);
    session.show_in(W * 24, H * 24);
    session.set_display_scale(1.0);
    session.fit_view();
    assert!(session.canvas_thumbnail(W.max(H)).is_some(), "editable canvas unavailable");
    check_closed(&session)?;
    let layer = session.layers().into_iter().find(|l| l.current).ok_or("fixture current layer missing")?.id;
    let original = read_layer(&session, layer)?;
    assert_eq!(original, source);
    assert!(!session.info().can_undo);
    assert!(!session.has_selection());
    assert!(session.select_layer_contents(layer));
    check_closed(&session)?;
    assert_eq!(mask_picture(&session)?, expected);
    assert_eq!(read_layer(&session, layer)?, original);
    let before = session.info().revision;
    let saved_count = session.saved_selection_count();

    // Exactly the shipping desktop Selection::clear operations when the
    // tool is closed: no touches() setter or threshold callback is needed.
    session.close_freehand();
    session.select_none();
    session.set_selection_display(SelectionDisplay::Stripes);

    check_closed(&session)?;
    assert!(!session.has_selection());
    assert_eq!(session.saved_selection_count(), saved_count);
    assert_eq!(session.info().revision, before.checked_add(1).ok_or("fixture revision overflow")?);
    assert!(session.info().can_undo);
    assert_eq!(read_layer(&session, layer)?, original);
    let _ = session.undo();
    assert!(session.has_selection());
    assert_eq!(mask_picture(&session)?, expected);
    assert_eq!(read_layer(&session, layer)?, original);
    assert!(session.info().can_redo);
    let _ = session.undo();
    assert!(!session.has_selection());
    assert!(!session.info().can_undo, "selection then deselect were exactly two history steps");
    let _ = session.redo();
    assert_eq!(mask_picture(&session)?, expected);
    let _ = session.redo();
    assert!(!session.has_selection());
    assert!(!session.info().can_redo);
    assert_eq!(read_layer(&session, layer)?, original);
    drop(lease);
    Ok(())
}
