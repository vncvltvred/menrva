//! Source-shaped native pen reports through actual ingress and, when
//! explicitly enabled, the editable shared-core GPU canvas. No hardware
//! collection, OS hook, user document or GPUI presentation is involved.
use menrva_gpui_experiment::{
    input_bridge::{Command, ContactKey, Focus, Hit, Kind, Lean, Pressure, Rejection},
    native_input::{
        Device, NativeInput, Point, Reject, Route, Tool,
        platform_pen::{Axis, Pen},
    },
    viewport::{Geometry, LogicalRect, TargetLimits},
};
use std::{error::Error, time::Duration};

type ContractResult<T = ()> = Result<T, Box<dyn Error>>;
const SLOT: ContactKey = ContactKey { device: 11, contact: 29 };

#[derive(Clone, Copy)]
struct Report {
    pressure: u32,
    altitude: i32,
    roll: i32,
    eraser: bool,
}
impl Report {
    fn device(self) -> ContractResult<Device> {
        let report = Pen::wintab(
            self.eraser,
            Some(Axis { value: f64::from(self.pressure), min: 0.0, max: 1024.0 }),
            Some((0, self.altitude)),
            Some(self.roll),
        )
        .map_err(|e| format!("invalid synthetic WinTab report: {e:?}"))?;
        Ok(Device { slot: SLOT, tool: Tool::Pen(report) })
    }
    fn normalized(self) -> f32 {
        self.pressure as f32 / 1024.0
    }
    fn tilt(self) -> f32 {
        ((900 - self.altitude.abs()) as f32 / 10.0).to_radians()
    }
    fn roll(self) -> f32 {
        (self.roll.rem_euclid(3600) as f32 / 10.0).to_radians()
    }
}
fn checked<T, E: std::fmt::Debug>(result: Result<T, E>) -> ContractResult<T> {
    result.map_err(|e| format!("{e:?}").into())
}

#[test]
fn source_shaped_reports_preserve_axes_and_do_not_reuse_a_press_ticket() -> ContractResult {
    let mut input = checked(NativeInput::new(Route::NativeOnly))?;
    let geometry = checked(Geometry::new(
        LogicalRect { left: 10.0, top: 8.0, width: 48.0, height: 32.0 },
        2.0,
        TargetLimits { max_edge: 128, max_bytes: 65_536 },
    ))?;
    checked(input.set_geometry(Some(geometry)))?;
    checked(input.set_focus(Focus::Canvas))?;
    let report = Report { pressure: 256, altitude: 300, roll: 900, eraser: false };
    let device = report.device()?;
    let point = Point { x: 25.25, y: 15.5, time: Duration::from_millis(1250) };
    let epoch = input.epoch();
    let promoted = Device { slot: SLOT, tool: Tool::PromotedMouse };
    assert!(matches!(
        input.down(epoch, promoted, Hit::Canvas, point),
        Err(Reject::Admission(Rejection::CompatibilityMouse))
    ));
    let zero = Report { pressure: 0, ..report }.device()?;
    assert!(matches!(input.down(epoch, zero, Hit::Canvas, point), Err(Reject::Admission(Rejection::HoverOnly))));
    let (press, cmd) = checked(input.down(epoch, device, Hit::Canvas, point))?;
    let Command::Down { id, kind, sample, tilt_known } = cmd else {
        return Err("no down".into());
    };
    assert_eq!(kind, Kind::Stylus);
    assert!(tilt_known);
    assert_eq!(report.normalized(), 0.25);
    assert_eq!(sample.pressure, Pressure::Measured(report.normalized()));
    assert_eq!(sample.lean, Some(Lean { tilt: report.tilt(), orientation: 0.0 }));
    assert_eq!(sample.roll.map(f32::to_bits), Some(report.roll().to_bits()));
    assert_eq!((sample.x, sample.y, sample.time_ms), (30.5, 15.0, 1250.0));

    let finger = Device { slot: SLOT, tool: Tool::Finger { force: None } };
    assert_eq!(input.moved(press, finger, point), Err(Reject::WrongDevice));
    // A tool flip in a live contact cancels instead of retyping the stroke.
    let eraser = Report { eraser: true, ..report }.device()?;
    assert_eq!(checked(input.moved(press, eraser, point))?, Command::CancelOne { id });
    assert_eq!(input.count(), 0);
    let (next, cmd) = checked(input.down(epoch, eraser, Hit::Canvas, point))?;
    let Command::Down { id: next_id, kind, .. } = cmd else {
        return Err("no eraser down".into());
    };
    assert_eq!(kind, Kind::StylusEraser);
    assert_ne!(next, press);
    assert_ne!(next_id, id);
    assert_eq!(input.up(press, eraser, Some(point)), Err(Reject::Admission(Rejection::NoCapture)));
    assert_eq!(input.count(), 1);
    assert_eq!(checked(input.cancel(next))?, Command::CancelOne { id: next_id });
    assert_eq!(input.count(), 0);
    let capabilities = input.capabilities();
    assert!(!capabilities.native_pen_qualified);
    assert!(!capabilities.os_capture_qualified);
    assert!(!capabilities.gpui_hardware_time);
    Ok(())
}

#[cfg(all(feature = "core-adapter", feature = "native-viewport"))]
mod editable_gpu {
    use super::*;
    use menrva_core::{
        CanvasSession, PenSample, PointerKind, ThumbnailImage, ToolKind, TouchCommand, TouchSettings, read_upright,
    };
    use menrva_gpu::Gpu;
    use menrva_gpui_experiment::{
        app_actions::{AppActionHost, AppActionSink, Drain, Plan, Stop, Support, drain_actions},
        canvas_adapter::CanvasInputOwner,
        dispatch::{ActionResult, AfterCancel, CoreSample, Progress, Request, SessionToken, Transition},
    };
    use std::{
        fs::{self, DirBuilder},
        io::ErrorKind,
        path::{Path, PathBuf},
        sync::{
            Arc,
            atomic::{AtomicU64, Ordering},
        },
        time::{SystemTime, UNIX_EPOCH},
    };

    const W: u32 = 176;
    const H: u32 = 160;
    const LOW: u32 = 24;
    const HIGH: u32 = 60;
    const UPRIGHT: u32 = 96;
    const LEANED: u32 = 132;
    const ANCHOR_A: [u8; 4] = [211, 19, 127, 255];
    const ANCHOR_B: [u8; 4] = [13, 203, 71, 255];

    struct Scratch(PathBuf);
    impl Scratch {
        fn new() -> ContractResult<Self> {
            static SERIAL: AtomicU64 = AtomicU64::new(0);
            let stamp = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
            for _ in 0..32 {
                let serial = SERIAL.fetch_add(1, Ordering::Relaxed);
                let path = std::env::temp_dir()
                    .join(format!("menrva-gpui-pen-contract-{}-{stamp}-{serial}", std::process::id()));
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
            Err("exclusive fixture directory unavailable".into())
        }
        fn path(&self, name: &str) -> PathBuf {
            self.0.join(name)
        }
    }
    impl Drop for Scratch {
        fn drop(&mut self) {
            if let Err(error) = fs::remove_dir_all(&self.0) {
                eprintln!("test fixture cleanup failed for {}: {error}", self.0.display());
            }
        }
    }
    fn path_text(path: &Path) -> ContractResult<String> {
        path.to_str().map(str::to_owned).ok_or_else(|| "test path is not UTF-8".into())
    }
    struct Release(Arc<CanvasSession>);
    impl Drop for Release {
        fn drop(&mut self) {
            self.0.release_canvas();
        }
    }
    fn seed() -> Vec<u8> {
        let mut raw = vec![0; (W * H * 4) as usize];
        if let Some(first) = raw.get_mut(..4) {
            first.copy_from_slice(&ANCHOR_A);
        }
        let length = raw.len();
        if let Some(last) = raw.get_mut(length.saturating_sub(4)..) {
            last.copy_from_slice(&ANCHOR_B);
        }
        raw
    }
    fn current_layer(session: &CanvasSession) -> ContractResult<u64> {
        session.layers().into_iter().find(|l| l.current).map(|l| l.id).ok_or_else(|| "no active paint layer".into())
    }
    fn make_editable(session: &CanvasSession, gpu: &Gpu) -> ContractResult {
        // The core's prepare_offscreen() is for export/preview picture-only.
        // These are the real desktop editable host entry points with a
        // headless device. No native frame/thread or texture is required.
        session.use_gpu(gpu.clone());
        session.show_in(2 * W, 2 * H);
        session.set_display_scale(2.0);
        session.fit_view();
        assert!(session.info().error.is_none(), "editable core canvas failed");
        assert!(session.canvas_thumbnail(W).is_some(), "actual editable canvas unavailable");
        Ok(())
    }
    fn fixture(gpu: &Gpu) -> ContractResult<(Release, u64)> {
        let session = CanvasSession::from_image(
            ThumbnailImage { width: W, height: H, rgba: seed() },
            "Synthetic pen history".into(),
        );
        let lease = Release(Arc::clone(&session));
        make_editable(&session, gpu)?;
        configure_brushes(&session)?;
        assert!(!session.info().can_undo, "brush configuration must not add artwork history");
        assert!(!session.info().can_redo);
        Ok((lease, current_layer(&session)?))
    }
    fn brush_diameter(session: &CanvasSession, target: f32) -> ContractResult {
        let (mut lo, mut hi) = (0.0_f32, 1.0_f32);
        for _ in 0..22 {
            let mid = (lo + hi) * 0.5;
            session.set_brush_size(mid);
            let d = session.info().brush_diameter;
            if !d.is_finite() {
                return Err("nonfinite actual brush diameter".into());
            }
            if d < target {
                lo = mid;
            } else {
                hi = mid;
            }
        }
        let current = session.info().brush_diameter;
        assert!((current - target).abs() <= 1.0, "brush diameter unavailable: {current} vs {target}");
        Ok(())
    }
    fn configure_brushes(session: &CanvasSession) -> ContractResult {
        let settings = TouchSettings { draw_and_hold: false, hold: None, ..TouchSettings::default() };
        session.set_touch_settings(settings);
        session.set_input_settings(0.0, 0.0, 0.0, 0.0, false, vec![0.0, 0.0, 1.0, 1.0]);
        session.set_pen_pressure_scale(1.0);
        for (tool, diameter, pressure, tilt, flow) in
            [(ToolKind::Paint, 16.0, 1.0, 0.8, 0.55), (ToolKind::Erase, 22.0, 0.0, 0.0, 1.0)]
        {
            session.set_tool(tool);
            session.studio_begin();
            let settings = [
                ("pressure_size", pressure),
                ("pressure_opacity", 0.0),
                ("streamline", 0.0),
                ("streamline_pressure", 0.0),
                ("pen_taper_start", 0.0),
                ("pen_taper_end", 0.0),
                ("jitter_size", 0.0),
                ("jitter_opacity", 0.0),
                ("scatter", 0.0),
                ("input_style", 0.0),
                ("roundness", 1.0),
                ("tilt_opacity", tilt),
                ("tilt_size", 0.0),
                ("tilt_angle", 0.0),
                ("opacity_tilt_angle", 0.35),
                ("flow", flow),
            ];
            for (key, value) in settings {
                session.set_studio_setting(key.to_owned(), value);
            }
            session.set_studio_slider_curve("pressure_size".into(), Vec::new());
            session.set_studio_slider_curve("pressure_opacity".into(), Vec::new());
            let actual = session.studio_settings(settings.iter().map(|(key, _)| (*key).to_owned()).collect());
            assert_eq!(actual.len(), settings.len());
            for (&actual, (key, expected)) in actual.iter().zip(settings) {
                assert!((actual - expected).abs() < 1.0e-5, "actual brush setting {key}: {actual} != {expected}");
            }
            session.studio_end(true);
            brush_diameter(session, diameter)?;
            session.set_brush_opacity(1.0);
        }
        session.set_tool(ToolKind::Paint);
        session.set_color(0.04, 0.12, 0.18);
        Ok(())
    }
    // Actual native save files are decoded by the public desktop image
    // reader, not compared by hashes computed by the save implementation.
    fn snapshot(session: &CanvasSession, dir: &Path, id: u64) -> ContractResult<Vec<u8>> {
        session.save(path_text(dir)?)?;
        assert_eq!(session.edits_saved(), Some(session.edits()));
        let png = fs::read(dir.join("layers").join(format!("{id}.png")))?;
        let rgba = read_upright(&png)?.to_rgba8();
        assert_eq!((rgba.width(), rgba.height()), (W, H), "opaque corner anchors establish exact full extent");
        let pixels = rgba.into_raw();
        assert_eq!(pixels.get(..4), Some(ANCHOR_A.as_slice()));
        assert_eq!(pixels.get(pixels.len().saturating_sub(4)..), Some(ANCHOR_B.as_slice()));
        Ok(pixels)
    }
    fn alpha_band(pixels: &[u8], row: u32) -> u64 {
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                let y = i / (W as usize);
                (y.abs_diff(row as usize) <= 14).then(|| u64::from(p.last().copied().unwrap_or_default()))
            })
            .sum()
    }
    #[derive(Default)]
    struct RecordingHost {
        seen: Vec<(TouchCommand, bool)>,
    }
    impl AppActionHost for RecordingHost {
        fn supports(&self, _: Plan, _: &TouchCommand) -> Support {
            Support::Ready
        }
        fn apply(&mut self, _: &CanvasSession, _: Plan, a: &TouchCommand, last: bool) -> ActionResult {
            // Receipt for this test observer only. The real native host is
            // not implemented by discarding cursor/stroke notices.
            self.seen.push((a.clone(), last));
            ActionResult::Applied
        }
    }

    struct Driver {
        native: NativeInput,
        owner: CanvasInputOwner,
        token: SessionToken,
        sink: AppActionSink<RecordingHost>,
        matrix: [f32; 6],
    }
    impl Driver {
        fn new(session: &Arc<CanvasSession>, reference: &CanvasSession) -> ContractResult<Self> {
            let mut native = checked(NativeInput::new(Route::NativeOnly))?;
            checked(native.set_geometry(Some(checked(Geometry::new(
                LogicalRect { left: 10.0, top: 8.0, width: f64::from(W), height: f64::from(H) },
                2.0,
                TargetLimits { max_edge: 1024, max_bytes: 4 * 1024 * 1024 },
            ))?)))?;
            checked(native.set_focus(Focus::Canvas))?;
            let matrix: [f32; 6] =
                session.view_matrix().try_into().map_err(|_| "actual core view did not return six numbers")?;
            assert_eq!(matrix.as_slice(), reference.view_matrix().as_slice());
            let [a, b, c, d, _, _] = matrix;
            assert!((a * d - b * c).abs() > 0.0, "view matrix is singular");
            let (owner, token) = checked(CanvasInputOwner::new(Arc::clone(session), 16, 32))?;
            Ok(Self { native, owner, token, sink: AppActionSink::new(session, RecordingHost::default()), matrix })
        }
        fn point(&self, x: f32, y: f32, ms: u64, report: Report) -> (Point, PenSample) {
            let [a, b, c, d, e, f] = self.matrix;
            let sx = a * x + c * y + e;
            let sy = b * x + d * y + f;
            // Independent core-facing expected sample: transform with the
            // actual view matrix; do not reuse adapter-produced CoreSample.
            let sample = PenSample {
                x: sx,
                y: sy,
                time_ms: ms as f64,
                pressure: report.normalized(),
                tilt: report.tilt(),
                orientation: 0.0,
                roll: report.roll(),
            };
            let point =
                Point { x: f64::from(sx) * 0.5 + 10.0, y: f64::from(sy) * 0.5 + 8.0, time: Duration::from_millis(ms) };
            (point, sample)
        }
        fn collect(&mut self, expected: &[TouchCommand]) -> ContractResult {
            assert_eq!(self.owner.pending_actions(), expected.len());
            assert!(expected.len() < 32);
            self.sink.host_mut().seen.clear();
            assert_eq!(
                checked(drain_actions(&mut self.owner, self.token, &mut self.sink, 32))?,
                Drain { applied: expected.len(), stop: Stop::Empty }
            );
            let delivered: Vec<_> =
                expected.iter().enumerate().map(|(i, a)| (a.clone(), i + 1 == expected.len())).collect();
            assert_eq!(self.sink.host_mut().seen, delivered);
            assert_eq!(self.owner.pending_actions(), 0);
            Ok(())
        }
        fn execute(&mut self, command: Command, expected: &[TouchCommand]) -> ContractResult {
            checked(self.owner.submit(self.token, Request::Contact(command)))?;
            assert_eq!(checked(self.owner.advance(self.token))?, Progress::Executed);
            self.collect(expected)
        }
        fn down(
            &mut self,
            reference: &CanvasSession,
            report: Report,
            x: f32,
            y: f32,
            ms: u64,
        ) -> ContractResult<(menrva_gpui_experiment::native_input::Capture, u64)> {
            let (point, expect) = self.point(x, y, ms, report);
            let (cap, command) = checked(self.native.down(self.native.epoch(), report.device()?, Hit::Canvas, point))?;
            let Command::Down { id, kind, sample, tilt_known } = command else {
                return Err("no real Down request".into());
            };
            let expected_kind = if report.eraser { Kind::StylusEraser } else { Kind::Stylus };
            assert_eq!(kind, expected_kind);
            assert!(tilt_known);
            check_sample(CoreSample::from(sample), expect);
            reference.set_pen_tilt_known(true);
            let pointer = if report.eraser { PointerKind::StylusEraser } else { PointerKind::Stylus };
            let actions = reference.touch_down(id, pointer, vec![expect]);
            self.execute(command, &actions)?;
            Ok((cap, id))
        }
        fn moved(
            &mut self,
            reference: &CanvasSession,
            cap: menrva_gpui_experiment::native_input::Capture,
            id: u64,
            report: Report,
            position: (f32, f32),
            ms: u64,
        ) -> ContractResult {
            let (point, expect) = self.point(position.0, position.1, ms, report);
            let command = checked(self.native.moved(cap, report.device()?, point))?;
            let Command::Move { id: got, sample } = command else {
                return Err("no real Move request".into());
            };
            assert_eq!(got, id);
            check_sample(CoreSample::from(sample), expect);
            let actions = reference.touch_move(id, vec![expect]);
            self.execute(command, &actions)
        }
        fn stroke(
            &mut self,
            reference: &CanvasSession,
            session: &CanvasSession,
            row: u32,
            report: Report,
            start: u64,
        ) -> ContractResult {
            let (cap, id) = self.down(reference, report, 32.0, row as f32, start)?;
            for i in 1_u32..14 {
                self.moved(
                    reference,
                    cap,
                    id,
                    report,
                    (32.0 + i as f32 * 8.0, row as f32),
                    start + u64::from(i) * 125,
                )?;
            }
            let (point, expect) = self.point(144.0, row as f32, start + 1750, report);
            let command = checked(self.native.up(cap, report.device()?, Some(point)))?;
            let Command::Up { id: got, sample: Some(sample) } = command else {
                return Err("no real measured Up request".into());
            };
            assert_eq!(got, id);
            check_sample(CoreSample::from(sample), expect);
            let actions = reference.touch_up(id, vec![expect]);
            self.execute(command, &actions)?;
            assert_eq!(self.native.count(), 0);
            // No rendering thread on either editable host: the actual
            // shared-core completion receipt must already settle. Don't
            // save to force a missing contact or unreported lift closed.
            assert!(actions.contains(&TouchCommand::StrokeEnded), "core did not report the completed stroke");
            assert_eq!(checked(self.owner.deadline(self.token))?, None);
            assert_eq!(reference.touch_deadline(), None);
            assert!(session.touch_input_quiescent());
            assert!(reference.touch_input_quiescent());
            Ok(())
        }
    }
    fn check_sample(actual: CoreSample, expected: PenSample) {
        assert_eq!(
            [actual.x, actual.y, actual.pressure, actual.tilt, actual.orientation, actual.roll].map(f32::to_bits),
            [expected.x, expected.y, expected.pressure, expected.tilt, expected.orientation, expected.roll]
                .map(f32::to_bits),
        );
        // All reports use integer multiples of 125 ms, exactly representable
        // at both the seconds→milliseconds and direct event-clock boundary.
        assert_eq!(actual.time_ms.to_bits(), expected.time_ms.to_bits());
    }

    fn cancel_adversarial(
        driver: &mut Driver,
        reference: &CanvasSession,
        session: &Arc<CanvasSession>,
        report: Report,
    ) -> ContractResult {
        let (cap, id) = driver.down(reference, report, 44.0, 148.0, 60_000)?;
        driver.moved(reference, cap, id, report, (68.0, 148.0), 60_125)?;
        let (point, _) = driver.point(84.0, 148.0, 60_250, report);
        let promoted = Device { slot: SLOT, tool: Tool::PromotedMouse };
        assert!(matches!(
            driver.native.down(driver.native.epoch(), promoted, Hit::Canvas, point),
            Err(Reject::Admission(Rejection::CompatibilityMouse))
        ));
        let wrong_device =
            Device { slot: ContactKey { device: 99, contact: SLOT.contact }, tool: report.device()?.tool };
        assert_eq!(driver.native.moved(cap, wrong_device, point), Err(Reject::WrongDevice));
        let wrong_kind = Device { slot: SLOT, tool: Tool::PrimaryMouse };
        assert_eq!(driver.native.moved(cap, wrong_kind, point), Err(Reject::WrongDevice));

        // A separately identified real-shaped finger report is admitted as
        // its own contact, not converted to a pen. The actual core owns palm
        // policy; compare its direct result and cancel every physical ticket.
        let finger = Device { slot: ContactKey { device: 12, contact: 31 }, tool: Tool::Finger { force: None } };
        let (finger_cap, finger_cmd) = checked(driver.native.down(driver.native.epoch(), finger, Hit::Canvas, point))?;
        let Command::Down { id: finger_id, kind, sample, tilt_known } = finger_cmd else {
            return Err("missing distinct finger ticket".into());
        };
        assert_eq!(kind, Kind::Finger);
        assert!(!tilt_known);
        assert_eq!(sample.pressure, Pressure::UnmeasuredFinger);
        let (_, mut expected) = driver.point(84.0, 148.0, 60_250, report);
        expected.pressure = 1.0;
        expected.tilt = 0.0;
        expected.orientation = std::f32::consts::FRAC_PI_2;
        expected.roll = 0.0;
        check_sample(CoreSample::from(sample), expected);
        let actions = reference.touch_down(finger_id, PointerKind::Finger, vec![expected]);
        driver.execute(finger_cmd, &actions)?;

        let cancel = checked(driver.native.cancel(cap))?;
        assert_eq!(cancel, Command::CancelOne { id });
        driver.execute(cancel, &reference.touch_cancel_one(id))?;
        let finger_up = checked(driver.native.up(finger_cap, finger, None))?;
        assert_eq!(finger_up, Command::Up { id: finger_id, sample: None });
        driver.execute(finger_up, &reference.touch_up(finger_id, vec![]))?;
        assert_eq!(driver.native.count(), 0);
        assert!(session.touch_input_quiescent());
        assert!(reference.touch_input_quiescent());

        // A new press in the same physical slot has its own ticket. A
        // delayed old release cannot create or end a second real stroke.
        let (next, next_id) = driver.down(reference, report, 44.0, 148.0, 61_000)?;
        assert_ne!(cap, next);
        assert_ne!(id, next_id);
        assert_eq!(driver.native.up(cap, report.device()?, Some(point)), Err(Reject::Admission(Rejection::NoCapture)));
        assert_eq!(driver.native.count(), 1);
        driver.moved(reference, next, next_id, report, (60.0, 148.0), 61_125)?;
        assert_eq!(checked(driver.native.invalidate())?, Some(Command::CancelAll));
        assert_eq!(driver.native.up(next, report.device()?, None), Err(Reject::Admission(Rejection::StaleEpoch)));
        // Session retirement ends the old actual contact via the serialized
        // dispatcher barrier; no direct core cancellation on the owned Arc.
        checked(driver.owner.begin_cancel(driver.token, AfterCancel::Detach))?;
        let expected = reference.touch_cancel();
        assert_eq!(checked(driver.owner.advance(driver.token))?, Progress::Executed);
        driver.collect(&expected)?;
        assert_eq!(checked(driver.owner.deadline(driver.token))?, None);
        assert_eq!(reference.touch_deadline(), None);
        assert!(session.touch_input_quiescent());
        assert!(reference.touch_input_quiescent());
        let Transition::Detached(old) = checked(driver.owner.finish_cancel(driver.token))? else {
            return Err("old owner not detached".into());
        };
        assert!(Arc::ptr_eq(&old, session));
        assert!(matches!(driver.owner.advance(driver.token), Err(menrva_gpui_experiment::dispatch::Reject::Detached)));
        Ok(())
    }

    #[test]
    #[ignore = "requires qualified native-viewport editable headless GPU; run explicitly, fails if unavailable"]
    fn editable_pen_pressure_tilt_eraser_and_one_undo_per_press() -> ContractResult {
        let root = Scratch::new()?;
        let actual_dir = root.path("native-bridge");
        let direct_dir = root.path("direct-core");
        let gpu = Gpu::headless().map_err(|e| format!("editable offscreen GPU unavailable: {e:?}"))?;
        let (actual, actual_id) = fixture(&gpu)?;
        let (reference, reference_id) = fixture(&gpu)?;
        let mut driver = Driver::new(&actual.0, &reference.0)?;
        let first = snapshot(&actual.0, &actual_dir, actual_id)?;
        assert_eq!(first, seed());
        assert_eq!(snapshot(&reference.0, &direct_dir, reference_id)?, first);
        let mut expected_states = vec![first];
        let normal = Report { pressure: 896, altitude: 900, roll: 0, eraser: false };
        let actions = [
            (LOW, Report { pressure: 256, ..normal }),
            (HIGH, normal),
            (UPRIGHT, normal),
            (LEANED, Report { altitude: 300, roll: 900, ..normal }),
            (HIGH, Report { eraser: true, pressure: 1024, ..normal }),
        ];
        for (i, (row, report)) in actions.into_iter().enumerate() {
            let start = 10_000 + u64::try_from(i)? * 10_000;
            driver.stroke(&reference.0, &actual.0, row, report, start)?;
            let got = snapshot(&actual.0, &actual_dir, actual_id)?;
            let direct = snapshot(&reference.0, &direct_dir, reference_id)?;
            assert_eq!(got, direct, "native-admitted reports differ from direct real core at stroke {i}");
            assert_ne!(
                expected_states.last().ok_or("missing prior snapshot")?,
                &direct,
                "each completed physical press must paint/erase a nonzero change"
            );
            assert_eq!(actual.0.info().tool, ToolKind::Paint, "inverted pen must not replace selected paint tool");
            expected_states.push(direct);
        }
        // Rows are separated by >2x configured brush diameter. Compare
        // actual byte witnesses of pressure/lean and erasure, not merely
        // the existence of command receipts.
        let painted = expected_states.get(4).ok_or("painted witness missing")?;
        let erased = expected_states.last().ok_or("erased witness missing")?;
        let low = alpha_band(painted, LOW);
        let high = alpha_band(painted, HIGH);
        let upright = alpha_band(painted, UPRIGHT);
        let lean = alpha_band(painted, LEANED);
        assert!(low > 0 && high > low * 2, "low and high pressure did not visibly differ: {low} / {high}");
        assert!(
            upright > 0 && lean > 0 && lean < upright,
            "configured tilt opacity had no measured effect: {upright} / {lean}"
        );
        assert!(alpha_band(erased, HIGH) < high, "inverted stylus failed to reduce painted alpha");
        for y in [LOW, UPRIGHT, LEANED] {
            assert_eq!(alpha_band(erased, y), alpha_band(painted, y));
        }
        // Source exposes barrel-roll rotation for input_style >= 1.5 only.
        // This round fixture uses input_style=0, so the measured roll above
        // is checked at the bridge, not claimed as a rendered rotation.

        cancel_adversarial(&mut driver, &reference.0, &actual.0, normal)?;
        assert_eq!(
            snapshot(&actual.0, &actual_dir, actual_id)?,
            *erased,
            "promoted/mixed/stale/cancelled contacts must leave no committed pixels"
        );
        assert_eq!(snapshot(&reference.0, &direct_dir, reference_id)?, *erased);
        drop(driver);
        drop(reference);

        // Exact prior pixel states independently witnessed by direct core,
        // not an undo count from the adapter itself. Cancellations must not
        // insert a zero-effect history step.
        for previous in expected_states.iter().rev().skip(1) {
            assert!(actual.0.info().can_undo);
            let _ = actual.0.undo();
            assert_eq!(&snapshot(&actual.0, &actual_dir, actual_id)?, previous);
        }
        assert!(!actual.0.info().can_undo, "more than one undo item per completed press or a cancelled press was kept");
        assert!(actual.0.info().can_redo);
        for next in expected_states.iter().skip(1) {
            assert!(actual.0.info().can_redo);
            let _ = actual.0.redo();
            assert_eq!(&snapshot(&actual.0, &actual_dir, actual_id)?, next);
        }
        assert!(!actual.0.info().can_redo);
        assert_eq!(gpu.errors(), 0, "actual editable GPU recorded validation errors");
        drop(actual);

        // Open actual saved core, build an editable receiver, and verify
        // both its exact final pixels and a real persisted undo/redo step.
        let reopened = CanvasSession::open(path_text(&actual_dir)?)?;
        let reopened = Release(reopened);
        let reopened_id = current_layer(&reopened.0)?;
        assert_eq!(reopened_id, actual_id);
        assert_eq!(reopened.0.edits_saved(), None, "open is a baseline, not a save notification");
        make_editable(&reopened.0, &gpu)?;
        let _ = reopened.0.edits(); // allow the core's opened-history receipt to settle
        assert_eq!(snapshot(&reopened.0, &actual_dir, reopened_id)?, *erased);
        assert!(reopened.0.info().can_undo, "saved artwork did not restore last physical stroke history");
        let _ = reopened.0.undo();
        assert_eq!(snapshot(&reopened.0, &actual_dir, reopened_id)?, *painted);
        assert!(reopened.0.info().can_redo);
        let _ = reopened.0.redo();
        assert_eq!(snapshot(&reopened.0, &actual_dir, reopened_id)?, *erased);
        assert_eq!(gpu.errors(), 0);
        Ok(())
    }
}
