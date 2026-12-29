//! Independent region expectations and real shared-core selection/fill/
//! transform qualification. These fixtures never implement or acknowledge
//! missing native UI-host effects.
const W: u32 = 11;
const H: u32 = 9;
const SEED: (u32, u32) = (4, 4);
const EDGE: [u8; 4] = [0, 0, 0, 255];
const CLEAR: [u8; 4] = [0, 0, 0, 0];
const ANCHOR: [u8; 4] = [15, 99, 232, 255];

fn pixels(width: u32, height: u32, mut pixel: impl FnMut(u32, u32) -> [u8; 4]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            bytes.extend(pixel(x, y));
        }
    }
    bytes
}

fn ring(opening: u32, alpha: u8) -> Vec<u8> {
    pixels(W, H, |x, y| {
        if (x, y) == (W - 1, H - 1) {
            return ANCHOR;
        }
        let edge = (2..=7).contains(&x) && (2..=6).contains(&y) && (x == 2 || x == 7 || y == 2 || y == 6);
        if y == 2 && (4..4 + opening).contains(&x) {
            [0, 0, 0, alpha]
        } else if edge {
            EDGE
        } else {
            CLEAR
        }
    })
}
// Independent topological expectation for this fixture specifically.
// Interior is a 4×3 rectangle inside the closed virtual boundary.
fn closed_mask() -> Vec<u8> {
    (0..H)
        .flat_map(|y| (0..W).map(move |x| if (3..=6).contains(&x) && (3..=5).contains(&y) { 255 } else { 0 }))
        .collect()
}
fn at(mask: &[u8], x: u32, y: u32) -> Option<u8> {
    mask.get((y * W + x) as usize).copied()
}

// Independent four-neighbour fixture flood, not the product implementation.
// Here alpha<=127 is sufficient for the transparent seed against black
// boundaries and the fully opaque anchor. No generic color-distance or
// virtual morphology implementation is substituted for the native wand.
fn open_expected(source: &[u8]) -> Vec<u8> {
    use std::collections::VecDeque;
    let mut mask = vec![0; (W * H) as usize];
    let mut todo = VecDeque::from([SEED]);
    while let Some((x, y)) = todo.pop_front() {
        let i = (y * W + x) as usize;
        if mask.get(i).copied() != Some(0) || source.get(i * 4 + 3).copied().is_none_or(|a| a > 127) {
            continue;
        }
        let Some(value) = mask.get_mut(i) else {
            continue;
        };
        *value = 255;
        if x > 0 {
            todo.push_back((x - 1, y));
        }
        if x + 1 < W {
            todo.push_back((x + 1, y));
        }
        if y > 0 {
            todo.push_back((x, y - 1));
        }
        if y + 1 < H {
            todo.push_back((x, y + 1));
        }
    }
    mask
}
#[test]
fn independent_asymmetric_translucent_boundary_fixture_has_expected_topology() {
    let faint = ring(1, 96);
    let open = open_expected(&faint);
    assert_eq!(at(&open, 0, 0), Some(255));
    assert_eq!(at(&open, SEED.0, SEED.1), Some(255));
    assert_eq!(at(&open, 4, 2), Some(255));
    assert_eq!(at(&open, W - 1, H - 1), Some(0));
    assert_eq!(open.iter().filter(|&&x| x == 255).count(), 81);
    let closed = closed_mask();
    assert_eq!(closed.iter().filter(|&&x| x == 255).count(), 12);
    assert_eq!(at(&closed, 0, 0), Some(0));
    assert_eq!(at(&closed, 4, 2), Some(0));
    assert_eq!(open_expected(&ring(0, 0)), closed);
    assert_eq!(at(&open_expected(&ring(2, 0)), 0, 0), Some(255));
    assert_ne!(faint, ring(1, 0));
}

#[cfg(feature = "core-adapter")]
mod shared {
    use menrva_core::{CanvasSession, Fill, SelectionJoin, TouchCommand, TransformHandle, WandOptions, WandSource};
    use menrva_gpui_experiment::{
        app_actions::{AppActionHost, AppActionSink, BlockReason, DirectCoreOnly, Route, Support, plan},
        dispatch::{ActionResult, ActionSink},
    };

    #[test]
    fn actual_wand_preferences_and_host_owned_routes_fail_closed_without_a_gpu() {
        let session = CanvasSession::new(11, 9);
        let foreign = CanvasSession::new(11, 9);
        let before = session.layers();
        let revision = session.info().revision;
        assert_eq!(session.wand_options(), WandOptions { source: WandSource::Automatic, gap: 0 });
        assert!(!session.wand_has_reference());
        session.set_wand_options(WandSource::ReferenceLayer, u32::MAX);
        assert_eq!(session.wand_options(), WandOptions { source: WandSource::ReferenceLayer, gap: 8 });
        session.set_wand_options(WandSource::ReferenceLayer, 8);
        assert_eq!(session.info().revision, revision);
        assert_eq!(session.layers(), before);
        assert!(!session.has_selection());
        assert!(!session.load_selection(u32::MAX));

        let cases = [
            (
                TouchCommand::PourAt { x: 1.0, y: 2.0, fill: Fill { r: 0.2, g: 0.4, b: 0.8, threshold: 0.5 } },
                Route::Fill,
            ),
            (TouchCommand::FillThreshold { threshold: 0.4 }, Route::Fill),
            (TouchCommand::PourEnd { keep: false }, Route::Fill),
            (TouchCommand::Filled, Route::Fill),
            (TouchCommand::SelectionDrag { x0: 1.0, y0: 2.0, x1: 8.0, y1: 9.0 }, Route::Selection),
            (TouchCommand::SelectionThreshold { x: 3.0, y: 4.0, threshold: 0.6, done: false }, Route::Selection),
            (TouchCommand::SelectionThreshold { x: 3.0, y: 4.0, threshold: 0.6, done: true }, Route::Selection),
            (TouchCommand::SelectionChanged, Route::Selection),
            (TouchCommand::TransformTouched, Route::Transform),
            (TouchCommand::TransformMoved { transform: None }, Route::Transform),
            (TouchCommand::TransformHeld { handle: TransformHandle::Move, x: 2.0, y: 1.0 }, Route::Transform),
            (TouchCommand::TransformLetGo { handle: TransformHandle::Move, x: 4.0, y: 3.0 }, Route::Transform),
            (TouchCommand::TransformNumeric { angle: false, x: 1.0, y: 2.0, right: true }, Route::Transform),
        ];
        let mut sink = AppActionSink::new(&session, DirectCoreOnly);
        for (action, route) in cases {
            assert_eq!(plan(&action).route, route);
            assert_eq!(DirectCoreOnly.supports(plan(&action), &action), Support::Unavailable);
            assert_eq!(sink.handle(&foreign, &action, true), ActionResult::Refused);
            assert_eq!(sink.blocked().map(|b| b.reason), Some(BlockReason::ForeignSession));
            assert_eq!(sink.handle(&session, &action, true), ActionResult::Refused);
            assert_eq!(sink.blocked().map(|b| b.reason), Some(BlockReason::Unavailable));
        }
        session.select_by_colour(-10.0, -10.0, 0.5, SelectionJoin::Add, false);
        assert_eq!(session.info().revision, revision);
        assert_eq!(session.layers(), before);
        assert!(!session.has_selection());
        assert!(!session.transform_open());
        assert!(!session.pour_finishing());
    }
}

#[cfg(all(feature = "core-adapter", feature = "native-viewport"))]
mod editable {
    use super::*;
    use menrva_core::{
        CanvasSession, Fill, GuideSettings, Interpolation, PenSample, PointerKind, SelectKind, SelectTouch,
        SelectionJoin, ThumbnailImage, TouchCommand, TransformHandle, WandOptions, WandSource, read_upright,
    };
    use menrva_gpu::Gpu;
    use menrva_gpui_experiment::{
        app_actions::{AppActionHost, AppActionSink, BlockReason, DirectCoreOnly, Route, Support, plan},
        dispatch::{ActionResult, ActionSink},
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
    struct Scratch(PathBuf);
    impl Scratch {
        fn new() -> ContractResult<Self> {
            static SERIAL: AtomicU64 = AtomicU64::new(0);
            let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
            for _ in 0..32 {
                let n = SERIAL.fetch_add(1, Ordering::Relaxed);
                let path =
                    std::env::temp_dir().join(format!("menrva-selection-contract-{}-{stamp}-{n}", std::process::id()));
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
            Err("exclusive test root unavailable".into())
        }
        fn path(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            if let Err(e) = fs::remove_dir_all(&self.0) {
                eprintln!("fixture cleanup {}: {e}", self.0.display());
            }
        }
    }
    struct Lease(Arc<CanvasSession>);
    impl Drop for Lease {
        fn drop(&mut self) {
            self.0.release_canvas();
        }
    }
    fn fixture(gpu: &Gpu, w: u32, h: u32, rgba: Vec<u8>) -> ContractResult<(Lease, u64)> {
        let session =
            CanvasSession::from_image(ThumbnailImage { width: w, height: h, rgba }, "Synthetic selection".into());
        let lease = Lease(Arc::clone(&session));
        session.use_gpu(gpu.clone()); // editable host path, not export-only.
        session.show_in(w * 24, h * 24);
        session.set_display_scale(1.0);
        session.fit_view();
        assert!(session.info().error.is_none());
        assert!(session.canvas_thumbnail(w.max(h)).is_some(), "editable canvas unavailable");
        assert!(!session.info().can_undo);
        let id = session.layers().into_iter().find(|r| r.current).map(|r| r.id).ok_or("source row missing")?;
        Ok((lease, id))
    }
    fn gpu() -> ContractResult<Gpu> {
        Gpu::headless().map_err(|e| format!("editable GPU unavailable: {e:?}").into())
    }
    fn screen(session: &CanvasSession, x: f32, y: f32) -> ContractResult<(f32, f32)> {
        let [a, b, c, d, e, f]: [f32; 6] = session.view_matrix().try_into().map_err(|_| "wrong view matrix length")?;
        assert!((a * d - b * c).abs() > 0.0);
        Ok((a * x + c * y + e, b * x + d * y + f))
    }
    fn sample(point: (f32, f32), time_ms: f64) -> PenSample {
        PenSample { x: point.0, y: point.1, pressure: 1.0, tilt: 0.0, orientation: 0.0, time_ms, roll: 0.0 }
    }
    fn save(session: &CanvasSession, dir: &Path) -> ContractResult {
        session.save(dir.to_str().ok_or("fixture path not UTF-8")?.to_owned())?;
        assert_eq!(session.edits_saved(), Some(session.edits()));
        Ok(())
    }
    fn decoded(dir: &Path, id: u64, w: u32, h: u32) -> ContractResult<Vec<u8>> {
        let png = fs::read(dir.join("layers").join(format!("{id}.png")))?;
        assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));
        let rgba = read_upright(&png)?.to_rgba8();
        let (rw, rh) = (rgba.width(), rgba.height());
        assert!(rw <= w && rh <= h && rw > 0 && rh > 0);
        let bytes = rgba.into_raw();
        let mut full = Vec::with_capacity((w * h * 4) as usize);
        // The native format compacts trailing clear right/bottom pixels.
        // Expand independently at the documented top-left origin.
        for y in 0..h {
            for x in 0..w {
                if x < rw && y < rh {
                    let i = ((y * rw + x) * 4) as usize;
                    full.extend_from_slice(bytes.get(i..i + 4).ok_or("truncated decoded RGBA")?);
                } else {
                    full.extend(CLEAR);
                }
            }
        }
        Ok(full)
    }
    fn mask_picture(session: &CanvasSession, w: u32, h: u32) -> ContractResult<Vec<u8>> {
        assert!(session.has_selection());
        let index = session.saved_selection_count();
        let revision = session.edits();
        assert_eq!(session.save_selection(), index + 1);
        let picture = session.saved_selection_thumbnail(index, w, h).ok_or("actual saved mask thumbnail missing")?;
        assert_eq!((picture.width, picture.height), (w, h));
        let (quads, remainder) = picture.rgba.as_chunks::<4>();
        assert!(remainder.is_empty());
        let mut values = Vec::with_capacity(quads.len());
        for &[r, g, b, a] in quads {
            assert_eq!((r, g, b, a), (r, r, r, 255));
            values.push(r);
        }
        assert_eq!(session.edits(), revision, "observing/saving settled coverage must not invent history");
        Ok(values)
    }
    fn wand(session: &CanvasSession, source: WandSource, gap: u32, threshold: f32) -> ContractResult {
        session.set_wand_options(source, gap);
        let point = screen(session, SEED.0 as f32 + 0.5, SEED.1 as f32 + 0.5)?;
        session.select_by_colour(point.0, point.1, threshold, SelectionJoin::Add, false);
        Ok(())
    }
    fn refusal(session: &Arc<CanvasSession>, action: &TouchCommand, route: Route) {
        assert_eq!(plan(action).route, route);
        assert_eq!(DirectCoreOnly.supports(plan(action), action), Support::Unavailable);
        let mut sink = AppActionSink::new(session, DirectCoreOnly);
        let revision = session.info().revision;
        let selected = session.has_selection();
        assert_eq!(sink.handle(session, action, true), ActionResult::Refused);
        assert_eq!(sink.blocked().map(|b| b.reason), Some(BlockReason::Unavailable));
        assert_eq!(session.info().revision, revision);
        assert_eq!(session.has_selection(), selected);
    }

    #[test]
    #[ignore = "requires actual native-viewport editable GPU; explicit gate, no silent skip"]
    fn virtual_gap_exact_mask_history_and_cancelled_preview_are_native() -> ContractResult {
        let root = Scratch::new()?;
        let dir = root.path("wand");
        let device = gpu()?;
        let source = ring(1, 96);
        let (lease, id) = fixture(&device, W, H, source.clone())?;
        let s = &lease.0;
        assert_eq!(s.wand_options(), WandOptions { source: WandSource::Automatic, gap: 0 });
        assert!(!s.wand_has_reference());
        let clean = s.edits();
        wand(s, WandSource::ReferenceLayer, 1, 0.5)?;
        assert!(!s.has_selection(), "explicit missing reference must not fall back");
        assert_eq!(s.edits(), clean);

        // Actual native core's closed virtual boundary: exact independent
        // interior rectangle, not just a count of selected pixels.
        wand(s, WandSource::ActiveLayer, 1, 0.5)?;
        assert_eq!(mask_picture(s, W, H)?, closed_mask());
        assert!(s.info().can_undo);
        let _ = s.undo();
        assert!(!s.has_selection());
        assert!(!s.info().can_undo, "one committed Automatic selection is one history step");
        let _ = s.redo();
        assert_eq!(mask_picture(s, W, H)?, closed_mask());
        assert!(!s.info().can_redo);
        s.select_none();
        wand(s, WandSource::ActiveLayer, 0, 0.5)?;
        assert_eq!(mask_picture(s, W, H)?, open_expected(&source));
        s.select_none();

        // A settings change during a genuine unfinished threshold
        // preview restores the prior no-selection state without committing.
        let baseline = s.edits();
        let start = screen(s, 4.5, 4.5)?;
        s.select_by_colour(start.0, start.1, 0.5, SelectionJoin::Add, true);
        assert!(s.has_selection());
        s.set_wand_options(WandSource::ReferenceLayer, 1);
        assert!(!s.has_selection());
        assert_eq!(s.edits(), baseline);
        // Real touch-generated threshold payload and genuine core preview.
        s.set_wand_options(WandSource::ActiveLayer, 1);
        s.set_touch_selecting(Some(SelectTouch {
            kind: SelectKind::Automatic,
            join: SelectionJoin::Add,
            threshold: 0.5,
        }));
        let _ = s.touch_down(1, PointerKind::Mouse, vec![sample(start, 1000.0)]);
        let moved = screen(s, 5.25, 4.5)?;
        let actions = s.touch_move(1, vec![sample(moved, 1125.0)]);
        let preview = actions
            .iter()
            .find_map(|a| match a {
                TouchCommand::SelectionThreshold { x, y, threshold, done: false } => Some((*x, *y, *threshold)),
                _ => None,
            })
            .ok_or("actual touch did not request a live color selection")?;
        for action in &actions {
            if matches!(action, TouchCommand::SelectionThreshold { .. }) {
                refusal(s, action, Route::Selection);
            }
        }
        // Existing desktop shared-core effect for a live threshold, invoked
        // directly by this fixture; no GPUI UI-host receipt asserted.
        s.show_colour_selection(preview.0, preview.1, preview.2);
        assert!(s.has_selection());
        let cancelled = s.touch_cancel();
        assert!(cancelled.iter().any(|a| matches!(a, TouchCommand::SelectionChanged)));
        assert!(!s.has_selection());
        s.show_colour_selection(preview.0, preview.1, preview.2); // deliberately stale
        assert!(!s.has_selection());
        assert_eq!(s.edits(), baseline);
        assert!(s.touch_input_quiescent());
        s.set_touch_selecting(None);
        save(s, &dir)?;
        assert_eq!(
            decoded(&dir, id, W, H)?,
            source,
            "virtual closing and cancelled preview must not alter source pixels"
        );
        drop(lease);

        // Two missing pixels are deliberately wider than a one-gap setting.
        let (wide, wide_id) = fixture(&device, W, H, ring(2, 0))?;
        wand(&wide.0, WandSource::ActiveLayer, 1, 0.5)?;
        assert_eq!(at(&mask_picture(&wide.0, W, H)?, 0, 0), Some(255));
        wide.0.select_none();
        wand(&wide.0, WandSource::ActiveLayer, 2, 0.5)?;
        assert_eq!(mask_picture(&wide.0, W, H)?, closed_mask());
        let wide_dir = root.path("wide");
        wide.0.select_none();
        save(&wide.0, &wide_dir)?;
        assert_eq!(decoded(&wide_dir, wide_id, W, H)?, ring(2, 0));
        assert_eq!(device.errors(), 0);
        Ok(())
    }

    #[test]
    #[ignore = "requires actual native-viewport editable GPU; explicit gate, no silent skip"]
    fn reference_wand_selects_source_not_active_and_fill_is_one_actual_undo_step() -> ContractResult {
        let root = Scratch::new()?;
        let dir = root.path("reference");
        let device = gpu()?;
        let source = ring(1, 96);
        let (lease, reference) = fixture(&device, W, H, source.clone())?;
        let s = &lease.0;
        assert!(s.set_layer_reference(reference, true));
        assert!(s.wand_has_reference());
        let active = s.add_layer();
        assert_ne!(active, 0);
        assert_ne!(active, reference);
        assert!(s.layers().iter().any(|row| row.id == active && row.current));
        wand(s, WandSource::ActiveLayer, 1, 0.5)?;
        assert_eq!(mask_picture(s, W, H)?, vec![255; (W * H) as usize]);
        s.select_none();
        wand(s, WandSource::ReferenceLayer, 1, 0.5)?;
        assert_eq!(mask_picture(s, W, H)?, closed_mask());
        s.select_none();
        wand(s, WandSource::Automatic, 1, 0.5)?;
        assert_eq!(mask_picture(s, W, H)?, closed_mask());

        save(s, &dir)?;
        assert_eq!(decoded(&dir, reference, W, H)?, source);
        assert_eq!(decoded(&dir, active, W, H)?, vec![0; (W * H * 4) as usize]);
        let expected =
            pixels(W, H, |x, y| if (3..=6).contains(&x) && (3..=5).contains(&y) { [255, 0, 255, 255] } else { CLEAR });
        s.set_color(1.0, 0.0, 1.0);
        s.fill_selection();
        save(s, &dir)?;
        assert_eq!(decoded(&dir, active, W, H)?, expected);
        assert_eq!(decoded(&dir, reference, W, H)?, source);
        assert_eq!(mask_picture(s, W, H)?, closed_mask());
        let _ = s.undo();
        save(s, &dir)?;
        assert_eq!(decoded(&dir, active, W, H)?, vec![0; (W * H * 4) as usize]);
        assert_eq!(decoded(&dir, reference, W, H)?, source);
        assert_eq!(mask_picture(s, W, H)?, closed_mask(), "one fill undo is not a selection undo");
        let _ = s.redo();
        save(s, &dir)?;
        assert_eq!(decoded(&dir, active, W, H)?, expected);
        assert_eq!(decoded(&dir, reference, W, H)?, source);
        assert!(!s.info().can_redo);
        assert_eq!(device.errors(), 0);
        Ok(())
    }

    // Explicit test fixture of only the shared-core portion of the current
    // shipping desktop fill command handler. Does NOT implement AppActionHost
    // or claim to apply Filled/overlays/threshold widget/native UI effects.
    // Coalesce threshold movement, and flush the latest value before Keep.
    fn core_fill_effects(
        s: &Arc<CanvasSession>,
        actions: &[TouchCommand],
        slid: &mut Option<f32>,
    ) -> ContractResult<(usize, Vec<bool>)> {
        let mut starts = 0;
        let mut ends = Vec::new();
        for action in actions {
            match *action {
                TouchCommand::PourAt { x, y, fill } => {
                    refusal(s, action, Route::Fill);
                    assert!(s.pour_begin(x, y, fill.r, fill.g, fill.b, fill.threshold));
                    starts += 1;
                }
                TouchCommand::FillThreshold { threshold } => {
                    refusal(s, action, Route::Fill);
                    *slid = Some(threshold);
                }
                TouchCommand::PourEnd { keep } => {
                    refusal(s, action, Route::Fill);
                    if let Some(threshold) = slid.take().filter(|_| keep) {
                        s.pour_threshold(threshold);
                    }
                    s.pour_end(keep, None);
                    ends.push(keep);
                }
                TouchCommand::Filled => {
                    refusal(s, action, Route::Fill);
                    *slid = None;
                }
                // Cursor retirement and any other UI command is only
                // observed, not claimed to have run in this fixture.
                TouchCommand::CursorGone => {}
                _ => return Err(format!("unexpected fill gesture command: {action:?}").into()),
            }
        }
        Ok((starts, ends))
    }

    #[test]
    #[ignore = "requires actual native-viewport editable GPU; explicit gate, no silent skip"]
    fn continue_fill_routes_real_payload_and_cancel_keeps_one_native_history_item() -> ContractResult {
        let root = Scratch::new()?;
        let dir = root.path("fill");
        let device = gpu()?;
        let clear = vec![0; (W * H * 4) as usize];
        let (lease, id) = fixture(&device, W, H, clear.clone())?;
        let s = &lease.0;
        let red = Fill { r: 1.0, g: 0.0, b: 0.0, threshold: 0.0 };
        let green = Fill { r: 0.0, g: 1.0, b: 0.0, threshold: 0.0 };
        let start = screen(s, 5.5, 4.5)?;
        s.set_touch_filling(Some(red));
        let down = s.touch_down(7, PointerKind::Mouse, vec![sample(start, 1000.0)]);
        let up = s.touch_up(7, vec![sample(start, 1125.0)]);
        let commands: Vec<_> = down.into_iter().chain(up).collect();
        assert!(commands.contains(&TouchCommand::PourAt { x: start.0, y: start.1, fill: red }));
        assert!(commands.contains(&TouchCommand::PourEnd { keep: true }));
        assert!(commands.contains(&TouchCommand::Filled));
        // The ordinary shared core returns the requested application fill:
        // neither touch call nor a DirectCoreOnly sink paints this layer.
        save(s, &dir)?;
        assert_eq!(decoded(&dir, id, W, H)?, clear);
        assert!(!s.info().can_undo);
        let mut slid = None;
        assert_eq!(core_fill_effects(s, &commands, &mut slid)?, (1, vec![true]));
        assert!(slid.is_none());
        assert!(!s.pour_finishing());
        assert!(s.touch_input_quiescent());
        let painted = pixels(W, H, |_, _| [255, 0, 0, 255]);
        save(s, &dir)?;
        assert_eq!(decoded(&dir, id, W, H)?, painted);
        assert!(s.info().can_undo);
        assert!(!s.info().can_redo);

        // A real drag emits the begin/threshold commands before cancellation.
        // The fixture executes only their actual core effects, preserving
        // the shipping host coalescing policy for the terminal keep flag.
        s.set_touch_filling(Some(green));
        let down = s.touch_down(8, PointerKind::Mouse, vec![sample(start, 2000.0)]);
        let slid_at = screen(s, 7.5, 4.5)?;
        let moves = s.touch_move(8, vec![sample(slid_at, 2125.0)]);
        let dragging: Vec<_> = down.into_iter().chain(moves).collect();
        assert!(dragging.contains(&TouchCommand::PourAt { x: start.0, y: start.1, fill: green }));
        assert!(dragging.iter().any(|a| matches!(a, TouchCommand::FillThreshold { .. })));
        assert_eq!(core_fill_effects(s, &dragging, &mut slid)?, (1, vec![]));
        let cancelled = s.touch_cancel();
        assert!(cancelled.contains(&TouchCommand::PourEnd { keep: false }));
        assert_eq!(core_fill_effects(s, &cancelled, &mut slid)?, (0, vec![false]));
        assert!(slid.is_none());
        s.set_touch_filling(None);
        assert!(s.touch_input_quiescent());
        save(s, &dir)?;
        assert_eq!(decoded(&dir, id, W, H)?, painted);
        let _ = s.undo();
        save(s, &dir)?;
        assert_eq!(decoded(&dir, id, W, H)?, clear);
        assert!(!s.info().can_undo, "cancelled ColorDrop must not own a second history item");
        let _ = s.redo();
        save(s, &dir)?;
        assert_eq!(decoded(&dir, id, W, H)?, painted);
        assert!(!s.info().can_redo);

        // Real locked destination admission failure, not an app-side guess.
        assert!(s.set_layer_locked(id, true));
        assert!(!s.pour_begin(start.0, start.1, green.r, green.g, green.b, 0.0));
        save(s, &dir)?;
        assert_eq!(decoded(&dir, id, W, H)?, painted);
        assert_eq!(device.errors(), 0);
        Ok(())
    }

    const TW: u32 = 16;
    const TH: u32 = 12;
    fn old_patch(x: u32, y: u32) -> bool {
        (3..7).contains(&x) && (3..6).contains(&y)
    }
    fn patch_color(x: u32, y: u32) -> [u8; 4] {
        if (x, y) == (5, 4) { [210, 70, 110, 255] } else { [220, 60, 100, 255] }
    }
    fn transform_source() -> Vec<u8> {
        pixels(TW, TH, |x, y| {
            if old_patch(x, y) {
                patch_color(x, y)
            } else if (x, y) == (0, 0) {
                [17, 201, 84, 255]
            } else if (x, y) == (TW - 1, TH - 1) {
                ANCHOR
            } else {
                CLEAR
            }
        })
    }
    fn transform_expected() -> Vec<u8> {
        pixels(TW, TH, |x, y| {
            let shifted = x.checked_sub(2).zip(y.checked_sub(1));
            if let Some((sx, sy)) = shifted.filter(|&(sx, sy)| old_patch(sx, sy)) {
                patch_color(sx, sy)
            } else if (x, y) == (0, 0) {
                [17, 201, 84, 255]
            } else if (x, y) == (TW - 1, TH - 1) {
                ANCHOR
            } else {
                CLEAR
            }
        })
    }
    fn transform_mask() -> Vec<u8> {
        (0..TH).flat_map(|y| (0..TW).map(move |x| if old_patch(x, y) { 255 } else { 0 })).collect()
    }

    #[test]
    #[ignore = "requires actual native-viewport editable GPU; explicit gate, no silent skip"]
    fn transform_cancel_then_commit_exact_shift_and_fold_selection_into_history() -> ContractResult {
        let root = Scratch::new()?;
        let dir = root.path("transform");
        let device = gpu()?;
        let initial = transform_source();
        let translated = transform_expected();
        let (lease, id) = fixture(&device, TW, TH, initial.clone())?;
        let s = &lease.0;
        // Small same-color connected patch, with a nearby marker of a
        // different RGB value still inside threshold. Select by actual
        // wand rather than introducing subpixel rectangle rasterization.
        let seed = screen(s, 4.5, 4.5)?;
        s.set_wand_options(WandSource::ActiveLayer, 0);
        s.select_by_colour(seed.0, seed.1, 0.1, SelectionJoin::Add, false);
        assert_eq!(mask_picture(s, TW, TH)?, transform_mask());
        let start = screen(s, 5.0, 4.5)?;
        let to = screen(s, 7.0, 5.5)?;
        s.transform_set_guides(GuideSettings { magnetics: false, snapping: false, distance: 0.0, velocity: 0.0 });
        s.transform_set_interpolation(Interpolation::Nearest);
        let before = s.transform_begin().ok_or("actual transform refused selected pixels")?;
        assert!(s.transform_open());
        s.transform_grab(TransformHandle::Move, start.0, start.1);
        let moved = s.transform_drag(to.0, to.1).ok_or("actual transform failed to move")?;
        assert_ne!(before.corners, moved.corners);
        // Actual TransformBox payload, returned by the real shared-core
        // move API. The GPUI route remains UI-host-owned.
        refusal(s, &TouchCommand::TransformMoved { transform: Some(moved) }, Route::Transform);
        let restored = s.transform_cancel_drag().ok_or("actual drag cancellation unavailable")?;
        assert_eq!(restored.corners, before.corners);
        let _ = s.transform_end(false);
        assert!(!s.transform_open());
        assert!(s.transform_drag(to.0, to.1).is_none(), "stale transform update cannot reopen a retired tool");
        assert!(s.transform_release().is_none());
        save(s, &dir)?;
        assert_eq!(decoded(&dir, id, TW, TH)?, initial);
        assert_eq!(mask_picture(s, TW, TH)?, transform_mask());

        let _ = s.transform_begin().ok_or("actual transform restart refused")?;
        s.transform_grab(TransformHandle::Move, start.0, start.1);
        let _ = s.transform_drag(to.0, to.1).ok_or("actual transform restart movement failed")?;
        let _ = s.transform_release().ok_or("actual transform release failed")?;
        let _ = s.transform_end(true);
        assert!(!s.transform_open());
        assert!(!s.has_selection(), "committed transform folds the selection into its history step");
        save(s, &dir)?;
        assert_eq!(
            decoded(&dir, id, TW, TH)?,
            translated,
            "integer nearest-neighbor translation must preserve marker and unrelated anchors"
        );
        let _ = s.undo();
        save(s, &dir)?;
        assert_eq!(decoded(&dir, id, TW, TH)?, initial);
        assert_eq!(mask_picture(s, TW, TH)?, transform_mask());
        let _ = s.undo();
        assert!(!s.has_selection());
        assert!(!s.info().can_undo, "cancelled transform or internal drag must not create extra artwork steps");
        let _ = s.redo();
        assert_eq!(mask_picture(s, TW, TH)?, transform_mask());
        let _ = s.redo();
        assert!(!s.has_selection());
        assert!(!s.info().can_redo);
        save(s, &dir)?;
        assert_eq!(decoded(&dir, id, TW, TH)?, translated);
        assert_eq!(device.errors(), 0);
        Ok(())
    }
}
