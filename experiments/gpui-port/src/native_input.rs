//! Window-thread adapter. Translate synchronously at ingress, before buffering commands.
//! The host retains the original dispatcher token through submission and explicit retry.
use crate::{
    input_bridge::{
        CaptureRouter, Command, ContactEvent, ContactKey, Epoch, EventResult, Exhausted, Focus, Hit, Kind,
        NativeSample, Rejection, Sample, Source,
    },
    viewport::Geometry,
};
use std::{marker::PhantomData, rc::Rc, time::Duration};

pub mod backend_contract;
pub mod platform_pen;
use platform_pen::Pen;

/// Immutable for the lifetime of a window input owner. In native mode the
/// platform must also supply genuine mice. GPUI cannot identify promotion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Route {
    NativeOnly,
    /// Only for an explicitly mouse-only source. No tablet qualification.
    GpuiMouseOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    pub route: Route,
    pub native_pen_qualified: bool,
    pub os_capture_qualified: bool,
    pub gpui_device_identity: bool,
    pub gpui_hardware_time: bool,
}

// Keep whole XI2 milliseconds exact on both sides of a deadline. Going
// through fractional seconds can turn a tied lift into a later sample.
fn elapsed_ms(time: Duration) -> f64 {
    time.as_secs() as f64 * 1000. + f64::from(time.subsec_nanos()) / 1_000_000.
}

/// Coordinates in logical window points. The host maps a real measurement
/// onto the same monotonic origin as touch_tick. Never a predicted position.
#[derive(Debug, Clone, Copy)]
pub struct Point {
    pub x: f64,
    pub y: f64,
    pub time: Duration,
}

#[derive(Debug, Clone, Copy)]
pub enum Tool {
    Pen(Pen),
    Finger { force: Option<f32> },
    PrimaryMouse,
    PromotedMouse,
    Unidentified,
}

impl Tool {
    fn kind(self) -> Result<Kind, Reject> {
        match self {
            Self::Pen(p) => Ok(if p.eraser { Kind::StylusEraser } else { Kind::Stylus }),
            Self::Finger { .. } => Ok(Kind::Finger),
            Self::PrimaryMouse => Ok(Kind::Mouse),
            Self::PromotedMouse => Err(Reject::Admission(Rejection::CompatibilityMouse)),
            Self::Unidentified => Err(Reject::Unidentified),
        }
    }

    fn sample(self, at: Point) -> NativeSample {
        let (pressure, lean, roll) = match self {
            Self::Pen(p) => (p.pressure, p.lean, p.roll),
            Self::Finger { force } => (force, None, None),
            _ => (None, None, None),
        };
        NativeSample { x: at.x, y: at.y, time_ms: elapsed_ms(at.time), pressure, lean, roll }
    }
}

/// A platform-assigned device instance and its physical pointer slot. The
/// same slot may be reused after lift. It is never a press capability.
#[derive(Debug, Clone, Copy)]
pub struct Device {
    pub slot: ContactKey,
    pub tool: Tool,
}

/// Minted once per admitted down. A late up cannot end another press in
/// the same slot, even at identical coordinates and millisecond timestamp.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capture {
    slot: ContactKey,
    event: ContactEvent,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reject {
    WrongRoute,
    WrongDevice,
    Unidentified,
    NotPrimary,
    Exhausted,
    Admission(Rejection),
}

fn command(result: EventResult) -> Result<Command, Reject> {
    match result {
        EventResult::Dispatch(cmd) => Ok(cmd),
        EventResult::Rejected(reason) => Err(Reject::Admission(reason)),
    }
}

/// The router owns geometry, limits, time checks and engine contact IDs.
/// This adapter retains only the physical-slot to press mapping and route.
pub struct NativeInput {
    route: Route,
    router: CaptureRouter,
    serial: u64,
    live: Vec<Capture>,
    mouse_release_pending: Option<Epoch>,
    _window_thread: PhantomData<Rc<()>>,
}

impl NativeInput {
    pub fn new(route: Route) -> Result<Self, Exhausted> {
        Ok(Self {
            route,
            router: CaptureRouter::new()?,
            serial: 0,
            live: Vec::new(),
            mouse_release_pending: None,
            _window_thread: PhantomData,
        })
    }

    pub fn capabilities(&self) -> Capabilities {
        Capabilities {
            route: self.route,
            native_pen_qualified: false,
            os_capture_qualified: false,
            gpui_device_identity: false,
            gpui_hardware_time: false,
        }
    }

    pub fn epoch(&self) -> Epoch {
        self.router.epoch()
    }
    pub fn count(&self) -> usize {
        self.router.count()
    }

    fn check(&self, epoch: Epoch, route: Route) -> Result<(), Reject> {
        if epoch != self.epoch() {
            return Err(Reject::Admission(Rejection::StaleEpoch));
        }
        if route != self.route {
            return Err(Reject::WrongRoute);
        }
        Ok(())
    }

    pub fn set_focus(&mut self, focus: Focus) -> Result<Option<Command>, Exhausted> {
        let cmd = self.router.set_focus(focus)?;
        if cmd.is_some() {
            self.live.clear();
        }
        Ok(cmd)
    }

    pub fn set_geometry(&mut self, geometry: Option<Geometry>) -> Result<Option<Command>, Exhausted> {
        let cmd = self.router.set_geometry(geometry)?;
        if cmd.is_some() {
            self.live.clear();
        }
        Ok(cmd)
    }

    /// Session replacement, uncertain capture or device loss. Retire the epoch
    /// even if idle. Restore geometry and focus only after the old owner drains.
    pub fn invalidate(&mut self) -> Result<Option<Command>, Exhausted> {
        let cmd = self.router.invalidate_session()?;
        self.live.clear();
        Ok(cmd)
    }

    fn begin(&mut self, device: Device, hit: Hit, point: Point) -> Result<(Capture, Command), Reject> {
        let kind = device.tool.kind()?;
        if self.live.iter().any(|c| c.slot == device.slot) {
            return Err(Reject::Admission(Rejection::DuplicateContact));
        }
        let serial = self.serial.checked_add(1).ok_or(Reject::Exhausted)?;
        let event = ContactEvent {
            epoch: self.epoch(),
            key: ContactKey { device: device.slot.device, contact: serial },
            source: Source::Native(kind),
        };
        let cmd = command(self.router.down(event, hit, device.tool.sample(point)))?;
        self.serial = serial;
        let capture = Capture { slot: device.slot, event };
        self.live.push(capture);
        Ok((capture, cmd))
    }

    /// Call only on actual contact. Missing/zero landing pressure does not
    /// acquire the slot. Hover and guessed contact are never down events.
    pub fn down(&mut self, epoch: Epoch, device: Device, hit: Hit, point: Point) -> Result<(Capture, Command), Reject> {
        self.check(epoch, Route::NativeOnly)?;
        self.begin(device, hit, point)
    }

    fn identify(&self, cap: Capture, device: Device) -> Result<ContactEvent, Reject> {
        self.check(cap.event.epoch, Route::NativeOnly)?;
        let kind = device.tool.kind()?;
        if cap.slot != device.slot {
            return Err(Reject::WrongDevice);
        }
        if !self.live.contains(&cap) {
            return Err(Reject::Admission(Rejection::NoCapture));
        }
        match (cap.event.source, kind) {
            (Source::Native(Kind::Stylus | Kind::StylusEraser), Kind::Stylus | Kind::StylusEraser) => (),
            (Source::Native(was), now) if was == now => (),
            _ => return Err(Reject::WrongDevice),
        }
        Ok(ContactEvent { source: Source::Native(kind), ..cap.event })
    }

    pub fn moved(&mut self, cap: Capture, device: Device, point: Point) -> Result<Command, Reject> {
        let event = self.identify(cap, device)?;
        if event.source != cap.event.source {
            return self.finish(cap, None);
        }
        command(self.router.moved(event, device.tool.sample(point)))
    }

    /// Preserve simultaneous contacts in one dispatcher Request::Simultaneous.
    pub fn move_together(&mut self, reports: &[(Capture, Device, Point)]) -> Result<Vec<(u64, Sample)>, Reject> {
        if reports.is_empty() || reports.len() > self.live.len() {
            return Err(Reject::Admission(Rejection::Capacity));
        }
        let mut inputs = Vec::with_capacity(reports.len());
        for &(cap, device, point) in reports {
            inputs.push((self.identify(cap, device)?, device.tool.sample(point)));
        }
        self.router.move_together(&inputs).map_err(Reject::Admission)
    }

    fn finish(&mut self, cap: Capture, up: Option<(ContactEvent, Option<NativeSample>)>) -> Result<Command, Reject> {
        let cmd = match up {
            Some((event, sample)) => self.router.up(event, sample),
            None => self.router.cancel(cap.event),
        };
        let cmd = command(cmd)?;
        self.live.retain(|c| *c != cap);
        Ok(cmd)
    }

    pub fn up(&mut self, cap: Capture, device: Device, point: Option<Point>) -> Result<Command, Reject> {
        let event = self.identify(cap, device)?;
        self.finish(cap, Some((event, point.map(|p| device.tool.sample(p)))))
    }

    /// Use the exact press ticket stamped at loss/removal, even when the
    /// device disappeared and the current axis report no longer exists.
    pub fn cancel(&mut self, cap: Capture) -> Result<Command, Reject> {
        self.check(cap.event.epoch, Route::NativeOnly)?;
        self.finish(cap, None)
    }

    /// Synchronous GPUI callback path. The mouse-only seat is logical, with
    /// no hardware ID. Its serial is renewed for each admitted primary press.
    /// An overlapping primary down returns a cancellation for the old press.
    /// Do not admit another until primary up or an epoch change.
    pub fn mouse(&mut self, epoch: Epoch, event: Mouse, hit: Hit) -> Result<Command, Reject> {
        self.check(epoch, Route::GpuiMouseOnly)?;
        let seat = Device { slot: ContactKey { device: 0, contact: 0 }, tool: Tool::PrimaryMouse };
        let primary = self.live.first().copied().ok_or(Reject::Admission(Rejection::NoCapture));
        match event {
            Mouse::Down { at, first_mouse } => {
                if self.mouse_release_pending == Some(epoch) {
                    return Err(Reject::Admission(Rejection::DuplicateContact));
                }
                if let Ok(cap) = primary {
                    // GPUI cannot tell which press a subsequent release belongs to.
                    let cancel = self.finish(cap, None)?;
                    self.mouse_release_pending = Some(epoch);
                    return Ok(cancel);
                }
                let hit = if first_mouse { Hit::FocusOnly } else { hit };
                self.begin(seat, hit, at).map(|(_, cmd)| cmd)
            }
            Mouse::Drag(at) => command(self.router.moved(primary?.event, seat.tool.sample(at))),
            Mouse::Up(at) => {
                self.mouse_release_pending = None;
                let cap = primary?;
                self.finish(cap, Some((cap.event, Some(seat.tool.sample(at)))))
            }
            Mouse::Lost => self.finish(primary?, None),
        }
    }

    /// Enter directly from a GPUI paint listener on the window thread. Supply
    /// real callback elapsed time, not a purported hardware timestamp.
    #[cfg(feature = "gpui-input")]
    pub fn gpui(
        &mut self,
        epoch: Epoch,
        input: &gpui::PlatformInput,
        hit: Hit,
        elapsed: Duration,
    ) -> Result<Command, Reject> {
        use gpui::{MouseButton::Left, PlatformInput as E};
        self.check(epoch, Route::GpuiMouseOnly)?;
        let point = |p: gpui::Point<gpui::Pixels>| Point { x: p.x.into(), y: p.y.into(), time: elapsed };
        let event = match input {
            E::MouseDown(e) if e.button == Left => Mouse::Down { at: point(e.position), first_mouse: e.first_mouse },
            E::MouseMove(e) if e.pressed_button == Some(Left) => Mouse::Drag(point(e.position)),
            E::MouseUp(e) if e.button == Left => Mouse::Up(point(e.position)),
            E::MouseExited(_) | E::MouseMove(_) => Mouse::Lost,
            E::MouseDown(_) | E::MouseUp(_) => return Err(Reject::NotPrimary),
            // Force Touch is trackpad pressure. Raw touch lacks a device/tool
            // classification. Neither is evidence of an identified pen.
            _ => return Err(Reject::Unidentified),
        };
        self.mouse(epoch, event, hit)
    }
}

#[derive(Debug, Clone, Copy)]
pub enum Mouse {
    Down { at: Point, first_mouse: bool },
    Drag(Point),
    Up(Point),
    Lost,
}

#[cfg(test)]
mod tests {
    use super::platform_pen::{Axis, Change, Delivery, FrameError, WaylandTool};
    use super::*;
    use crate::{
        input_bridge::Pressure,
        viewport::{LogicalRect, TargetLimits},
    };
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4, PI};

    fn geometry(scale: f64) -> Geometry {
        Geometry::new(
            LogicalRect { left: 10., top: 20., width: 200., height: 100. },
            scale,
            TargetLimits { max_edge: 2048, max_bytes: 16 * 1024 * 1024 },
        )
        .unwrap()
    }

    fn window(route: Route) -> NativeInput {
        let mut input = NativeInput::new(route).unwrap();
        input.set_geometry(Some(geometry(1.5))).unwrap();
        input.set_focus(Focus::Canvas).unwrap();
        input
    }

    fn slot(device: u64) -> ContactKey {
        ContactKey { device, contact: 7 }
    }
    fn at(us: u64) -> Point {
        Point { x: 30., y: 60., time: Duration::from_micros(us) }
    }
    fn ink(flags: u32, p: u32) -> Device {
        Device { slot: slot(1), tool: Tool::Pen(Pen::ink(flags, 15, p, (45, 0), 180).unwrap()) }
    }
    fn frame(ms: u64) -> Change {
        Change::Frame(Some(Duration::from_millis(ms)))
    }

    #[test]
    fn measured_ink_and_eraser_keep_angles_position_and_clock() {
        for (flags, kind) in [(0, Kind::Stylus), (2, Kind::StylusEraser), (4, Kind::StylusEraser)] {
            let mut input = window(Route::NativeOnly);
            let (cap, cmd) = input.down(input.epoch(), ink(flags, 384), Hit::Canvas, at(1250)).unwrap();
            let Command::Down { id, kind: admitted, sample, tilt_known } = cmd else { panic!() };
            assert_eq!(admitted, kind);
            assert!(tilt_known);
            assert_eq!((sample.x, sample.y, sample.time_ms), (30., 60., 1.25));
            assert_eq!(sample.pressure, Pressure::Measured(0.375));
            assert_eq!(sample.roll, Some(PI));
            let lean = sample.lean.unwrap();
            assert!((lean.tilt - FRAC_PI_4).abs() < 1e-6);
            assert_eq!(lean.orientation, FRAC_PI_2);
            let outside = Point { x: -10., ..at(2000) };
            let Command::Move { sample, .. } = input.moved(cap, ink(flags, 0), outside).unwrap() else { panic!() };
            assert_eq!((sample.x, sample.pressure), (-30., Pressure::Measured(0.)));
            assert_eq!(input.up(cap, ink(flags, 0), None), Ok(Command::Up { id, sample: None }));
        }
    }

    #[test]
    fn no_unknown_axes_or_invented_down_pressure() {
        let mut input = window(Route::NativeOnly);
        let p = Pen::ink(0, 4, 900, (25, 70), 180).unwrap();
        assert_eq!((p.pressure, p.lean, p.roll), (None, None, None));
        let no_data = Device { slot: slot(1), tool: Tool::Pen(p) };
        for (device, why) in [(no_data, Rejection::MissingPenPressure), (ink(0, 0), Rejection::HoverOnly)] {
            assert_eq!(input.down(input.epoch(), device, Hit::Canvas, at(0)), Err(Reject::Admission(why)));
        }
        let (cap, Command::Down { id, .. }) = input.down(input.epoch(), ink(0, 5), Hit::Canvas, at(20)).unwrap() else {
            panic!()
        };
        assert_eq!(input.moved(cap, no_data, at(30)), Err(Reject::Admission(Rejection::MissingPenPressure)));
        assert_eq!(input.up(cap, no_data, Some(at(30))), Ok(Command::Up { id, sample: None }));
        assert!(Pen::ink(0, 1, 1025, (0, 0), 0).is_err());
        assert!(Pen::ink(0, 12, 0, (91, 0), 0).is_err());
        assert!(Pen::ink(0, 2, 0, (0, 0), 360).is_err());
        assert!(!input.capabilities().native_pen_qualified);
        assert!(!input.capabilities().os_capture_qualified);
    }

    #[test]
    fn measured_desktop_sources_keep_units_and_missing_fields() {
        let pressure = Axis { min: 40., max: 140., value: 65. };
        let tilt = Axis { min: -64., max: 63., value: -45. };
        let x = Pen::xinput(true, Some(pressure), Some((Axis { value: 0., ..tilt }, tilt))).unwrap();
        assert_eq!(x.pressure, Some(0.25));
        assert_eq!(x.lean.unwrap().orientation, 0.);
        assert_eq!(x.roll, None);
        assert!(Pen::xinput(false, Some(Axis { min: 140., ..pressure }), None).is_err());
        let mac = Pen::appkit(false, Some(0.125), Some((0., 0.75))).unwrap();
        assert_eq!(mac.lean, x.lean);
        assert!(Pen::appkit(false, Some(f32::NAN), None).is_err());
        let wt = Pen::wintab(true, Some(pressure), Some((900, 450)), Some(-900)).unwrap();
        assert_eq!(wt.pressure, Some(0.25));
        assert_eq!(wt.lean.unwrap().orientation, FRAC_PI_2);
        assert_eq!(wt.lean.unwrap().tilt, FRAC_PI_4);
        assert!((wt.roll.unwrap() - 1.5 * PI).abs() < 1e-6);
    }

    #[test]
    fn promoted_mouse_never_starts_or_finishes_and_genuine_peer_survives() {
        let mut input = window(Route::NativeOnly);
        let epoch = input.epoch();
        let promoted = Device { slot: slot(1), tool: Tool::PromotedMouse };
        let wrong = Err(Reject::Admission(Rejection::CompatibilityMouse));
        let press = Mouse::Down { at: at(1), first_mouse: false };
        assert_eq!(input.mouse(epoch, press, Hit::Canvas), Err(Reject::WrongRoute));
        assert_eq!(input.down(epoch, promoted, Hit::Canvas, at(1)), wrong);
        let (pen, _) = input.down(epoch, ink(0, 520), Hit::Canvas, at(1)).unwrap();
        let peer = Device { slot: slot(2), tool: Tool::PrimaryMouse };
        let (mouse, cmd) = input.down(epoch, peer, Hit::Canvas, at(1)).unwrap();
        assert!(matches!(cmd, Command::Down { kind: Kind::Mouse, .. }));
        for event in [Mouse::Drag(at(2)), Mouse::Lost, Mouse::Up(at(3))] {
            assert_eq!(input.mouse(epoch, event, Hit::Canvas), Err(Reject::WrongRoute));
        }
        assert_eq!(input.up(pen, promoted, None), Err(Reject::Admission(Rejection::CompatibilityMouse)));
        assert_eq!(input.up(pen, peer, None), Err(Reject::WrongDevice));
        assert_eq!(input.up(pen, Device { slot: slot(1), ..peer }, None), Err(Reject::WrongDevice));
        assert_eq!(input.count(), 2);
        input.up(pen, ink(0, 0), None).unwrap();
        assert_eq!(input.down(epoch, promoted, Hit::Canvas, at(4)), wrong);
        input.up(mouse, peer, None).unwrap();
        assert_eq!(input.count(), 0);
    }

    #[test]
    fn recycled_slot_old_up_and_kind_flip_never_commit_new_tip() {
        let mut input = window(Route::NativeOnly);
        let epoch = input.epoch();
        let (old, _) = input.down(epoch, ink(0, 512), Hit::Canvas, at(0)).unwrap();
        assert_eq!(
            input.down(epoch, ink(0, 512), Hit::Canvas, at(0)),
            Err(Reject::Admission(Rejection::DuplicateContact))
        );
        input.cancel(old).unwrap();
        let (new, Command::Down { id, .. }) = input.down(epoch, ink(0, 512), Hit::Canvas, at(0)).unwrap() else {
            panic!()
        };
        assert_ne!(old, new);
        assert_eq!(input.up(old, ink(0, 0), None), Err(Reject::Admission(Rejection::NoCapture)));
        assert!(input.cancel(old).is_err());
        assert_eq!(input.up(new, ink(4, 0), Some(at(4))), Ok(Command::CancelOne { id }));
        let (eraser, Command::Down { id, .. }) = input.down(epoch, ink(4, 512), Hit::Canvas, at(5)).unwrap() else {
            panic!()
        };
        assert_eq!(input.moved(eraser, ink(0, 430), at(6)), Ok(Command::CancelOne { id }));
        assert_eq!(input.count(), 0);
    }

    #[test]
    fn focus_geometry_capture_and_old_session_invalidation() {
        let mut input = window(Route::NativeOnly);
        for cause in 0..3 {
            let epoch = input.epoch();
            let (cap, _) = input.down(epoch, ink(0, 10), Hit::Canvas, at(0)).unwrap();
            assert_eq!(input.set_focus(Focus::Canvas), Ok(None));
            let cmd = match cause {
                0 => input.set_focus(Focus::Interface),
                1 => input.set_geometry(Some(geometry(2.))),
                _ => input.invalidate(),
            };
            assert_eq!(cmd, Ok(Some(Command::CancelAll)));
            input.set_geometry(Some(geometry(1.5))).unwrap();
            input.set_focus(Focus::Canvas).unwrap();
            assert_eq!(input.down(epoch, ink(0, 5), Hit::Canvas, at(0)), Err(Reject::Admission(Rejection::StaleEpoch)));
            assert_eq!(input.up(cap, ink(0, 0), None), Err(Reject::Admission(Rejection::StaleEpoch)));
        }
        let other = window(Route::NativeOnly);
        assert_eq!(
            input.down(other.epoch(), ink(0, 5), Hit::Canvas, at(0)),
            Err(Reject::Admission(Rejection::StaleEpoch))
        );
    }

    #[test]
    fn overlapping_mouse_press_cancels_once_and_cannot_commit_the_older_stroke() {
        let mut input = window(Route::GpuiMouseOnly);
        let epoch = input.epoch();
        let down = Mouse::Down { at: at(0), first_mouse: false };
        let other = Point { x: 125., y: 90., ..at(5000) };
        let second = Mouse::Down { at: other, first_mouse: false };
        let Command::Down { id, .. } = input.mouse(epoch, down, Hit::Canvas).unwrap() else { panic!() };
        assert_eq!(input.mouse(epoch, second, Hit::Interface), Ok(Command::CancelOne { id }));
        assert_eq!(input.count(), 0);
        assert_eq!(input.mouse(epoch, second, Hit::Canvas), Err(Reject::Admission(Rejection::DuplicateContact)));
        for event in [Mouse::Drag(other), Mouse::Lost, Mouse::Up(other)] {
            assert_eq!(input.mouse(epoch, event, Hit::Canvas), Err(Reject::Admission(Rejection::NoCapture)));
        }
        let Command::Down { id: next, kind: Kind::Mouse, sample, tilt_known } =
            input.mouse(epoch, second, Hit::Canvas).unwrap()
        else {
            panic!()
        };
        assert_ne!(next, id);
        assert_eq!(
            (sample.pressure, sample.lean, sample.roll, tilt_known),
            (Pressure::MouseConvention, None, None, false)
        );
        assert_eq!(
            input.mouse(epoch, Mouse::Up(other), Hit::Interface),
            Ok(Command::Up { id: next, sample: Some(sample) })
        );
    }

    #[test]
    fn overlapping_mouse_release_is_scoped_to_the_current_epoch() {
        let mut input = window(Route::GpuiMouseOnly);
        let down = Mouse::Down { at: at(1), first_mouse: false };
        let old = input.epoch();
        for scale in [2., 1.] {
            let epoch = input.epoch();
            let Command::Down { id, .. } = input.mouse(epoch, down, Hit::Canvas).unwrap() else { panic!() };
            assert_eq!(input.mouse(epoch, down, Hit::Canvas), Ok(Command::CancelOne { id }));
            if old != epoch {
                assert_eq!(
                    input.mouse(old, Mouse::Up(at(2)), Hit::Canvas),
                    Err(Reject::Admission(Rejection::StaleEpoch))
                );
                assert_eq!(input.mouse(epoch, down, Hit::Canvas), Err(Reject::Admission(Rejection::DuplicateContact)));
            }
            assert_eq!(input.set_geometry(Some(geometry(scale))).unwrap(), None);
        }
    }

    #[test]
    fn mouse_focus_only_lost_button_and_exit_do_not_commit() {
        let mut input = window(Route::GpuiMouseOnly);
        let epoch = input.epoch();
        assert_eq!(input.down(epoch, ink(0, 5), Hit::Canvas, at(0)), Err(Reject::WrongRoute));
        let press = |first_mouse| Mouse::Down { at: at(0), first_mouse };
        assert_eq!(input.mouse(epoch, press(true), Hit::Canvas), Err(Reject::Admission(Rejection::NotCanvas)));
        assert!(input.mouse(epoch, press(false), Hit::Interface).is_err());
        let Command::Down { id, sample, .. } = input.mouse(epoch, press(false), Hit::Canvas).unwrap() else { panic!() };
        assert_eq!(sample.pressure, Pressure::MouseConvention);
        assert!(matches!(input.mouse(epoch, Mouse::Drag(at(7)), Hit::Interface), Ok(Command::Move { .. })));
        assert_eq!(input.mouse(epoch, Mouse::Lost, Hit::Interface), Ok(Command::CancelOne { id }));
        assert!(input.mouse(epoch, Mouse::Up(at(9)), Hit::Canvas).is_err());
    }

    #[test]
    fn simultaneous_fingers_keep_pressure_and_reject_reordered_reports_atomically() {
        let mut input = window(Route::NativeOnly);
        let a = Device { slot: slot(1), tool: Tool::Finger { force: Some(0.2) } };
        let b = Device { slot: slot(2), tool: Tool::Finger { force: None } };
        let (first, _) = input.down(input.epoch(), a, Hit::Canvas, at(5)).unwrap();
        let (second, _) = input.down(input.epoch(), b, Hit::Canvas, at(5)).unwrap();
        assert!(input.move_together(&[(first, a, at(20)), (second, b, at(4))]).is_err());
        let accepted = input.move_together(&[(first, a, at(6)), (second, b, at(6))]).unwrap();
        assert_eq!(
            accepted.iter().map(|(_, s)| s.pressure).collect::<Vec<_>>(),
            [Pressure::Measured(0.2), Pressure::UnmeasuredFinger]
        );
        assert!(matches!(input.up(first, a, Some(at(2))), Ok(Command::CancelOne { .. })));
        input.cancel(second).unwrap();
    }

    #[test]
    fn wayland_waits_for_a_real_pressure_frame_and_drops_hover_history() {
        let mut input = window(Route::NativeOnly);
        let mut tool = WaylandTool::new(input.epoch(), slot(9), true);
        let mut feed = |change| tool.change(&mut input, Hit::Canvas, change).unwrap();
        for event in [
            Change::Motion(30., 60.),
            Change::Pressure(60000),
            frame(1),
            Change::Down,
            frame(2),
            Change::Pressure(0),
            frame(3),
            Change::Tilt(0., -45.),
            Change::Rotation(90.),
            Change::Pressure(32768),
        ] {
            assert_eq!(feed(event), Delivery::Empty);
        }
        let Delivery::One(Command::Down { id, kind: Kind::StylusEraser, sample, tilt_known: true }) = feed(frame(4))
        else {
            panic!()
        };
        assert_eq!(sample.pressure, Pressure::Measured(32768. / 65535.));
        assert_eq!(sample.roll, Some(FRAC_PI_2));
        assert_eq!(sample.lean.unwrap().orientation, 0.);
        assert_eq!(sample.time_ms, 4.);
        assert_eq!(feed(Change::Motion(40., 61.)), Delivery::Empty);
        assert!(
            matches!(feed(frame(5)),Delivery::One(Command::Move{sample,..}) if sample.pressure==Pressure::Measured(32768./65535.))
        );
        assert_eq!(feed(Change::Up), Delivery::Empty);
        assert_eq!(feed(frame(6)), Delivery::One(Command::Up { id, sample: None }));
        assert_eq!(feed(Change::Down), Delivery::Empty);
        assert_eq!(feed(frame(7)), Delivery::Empty);
        assert_eq!(feed(Change::Removed), Delivery::Empty);
        assert_eq!(input.count(), 0);
    }

    #[test]
    fn malformed_wayland_data_retirement_and_stale_proximity() {
        for fault in [
            Change::Removed,
            Change::ProximityOut,
            Change::Pressure(65536),
            Change::Tilt(1., 91.),
            Change::Rotation(f64::NAN),
            Change::Down,
        ] {
            let mut input = window(Route::NativeOnly);
            let mut tool = WaylandTool::new(input.epoch(), slot(7), false);
            for event in [Change::Motion(32., 44.), Change::Pressure(1000), Change::Down, frame(1)] {
                let _delivered = tool.change(&mut input, Hit::Canvas, event).unwrap();
            }
            assert_eq!(input.count(), 1);
            assert!(matches!(
                tool.change(&mut input, Hit::Canvas, fault),
                Ok(Delivery::One(Command::CancelOne { .. }))
            ));
            assert_eq!(tool.change(&mut input, Hit::Canvas, frame(2)), Err(FrameError::Retired));
        }
        let mut input = window(Route::NativeOnly);
        let mut tool = WaylandTool::new(input.epoch(), slot(7), false);
        assert_eq!(tool.change(&mut input, Hit::Canvas, Change::Down).unwrap(), Delivery::Empty);
        assert_eq!(tool.change(&mut input, Hit::Canvas, Change::Frame(None)), Err(FrameError::MissingPointOrTime));
        let mut stale = WaylandTool::new(input.epoch(), slot(7), false);
        input.invalidate().unwrap();
        assert_eq!(
            stale.change(&mut input, Hit::Canvas, Change::Down),
            Err(FrameError::Input(Reject::Admission(Rejection::StaleEpoch)))
        );
    }

    #[cfg(feature = "gpui-input")]
    #[test]
    fn gpui_button_provenance_force_and_exit() {
        use gpui::{
            MouseButton, MouseDownEvent, MouseExitEvent, MouseMoveEvent, MousePressureEvent, MouseUpEvent,
            PlatformInput as E, TouchEvent, px,
        };
        let mut input = window(Route::GpuiMouseOnly);
        let epoch = input.epoch();
        let position = gpui::Point { x: px(32.), y: px(45.) };
        let clock = Duration::from_millis(4);
        let down = |first_mouse| {
            E::MouseDown(MouseDownEvent { button: MouseButton::Left, position, first_mouse, ..Default::default() })
        };
        let mut native = window(Route::NativeOnly);
        assert_eq!(native.gpui(native.epoch(), &down(false), Hit::Canvas, clock), Err(Reject::WrongRoute));
        let mut submit = |e| input.gpui(epoch, &e, Hit::Canvas, clock);
        assert_eq!(submit(down(true)), Err(Reject::Admission(Rejection::NotCanvas)));
        let Command::Down { id, kind: Kind::Mouse, sample, .. } = submit(down(false)).unwrap() else { panic!() };
        assert_eq!((sample.pressure, sample.time_ms, sample.x, sample.y), (Pressure::MouseConvention, 4., 33., 37.5));
        assert_eq!(
            submit(E::MousePressure(MousePressureEvent { pressure: 0.8, ..Default::default() })),
            Err(Reject::Unidentified)
        );
        assert_eq!(
            submit(E::Touch(TouchEvent { force: Some(0.8), predicted_position: Some(position), ..Default::default() })),
            Err(Reject::Unidentified)
        );
        let up = |button| E::MouseUp(MouseUpEvent { button, position, ..Default::default() });
        assert_eq!(submit(up(MouseButton::Right)), Err(Reject::NotPrimary));
        assert!(matches!(
            submit(E::MouseMove(MouseMoveEvent {
                position,
                pressed_button: Some(MouseButton::Left),
                ..Default::default()
            })),
            Ok(Command::Move { .. })
        ));
        assert!(matches!(submit(up(MouseButton::Left)),Ok(Command::Up{id:finished,..}) if finished==id));
        submit(down(false)).unwrap();
        assert!(matches!(submit(E::MouseExited(MouseExitEvent::default())), Ok(Command::CancelOne { .. })));
        submit(down(false)).unwrap();
        assert!(matches!(submit(E::MouseMove(MouseMoveEvent::default())), Ok(Command::CancelOne { .. })));
    }

    #[cfg(all(target_os = "linux", feature = "wayland-tablet"))]
    #[test]
    fn wayland_protocol_surface_tool_and_clock_mapping() {
        use wayland_protocols::wp::tablet::zv2::client::zwp_tablet_tool_v2::{Event as E, Type};
        let mut input = window(Route::NativeOnly);
        assert!(matches!(WaylandTool::for_tool(input.epoch(), slot(9), Type::Mouse), Err(Reject::Unidentified)));
        let mut pen = WaylandTool::for_tool(input.epoch(), slot(9), Type::Eraser).unwrap();
        let mut feed = |event| {
            pen.protocol_event(&mut input, Hit::Canvas, &event, |t| Some(Duration::from_millis(u64::from(t) + 50)))
                .unwrap()
        };
        for event in [
            E::Motion { x: 44., y: 41. },
            E::Down { serial: 58 },
            E::Pressure { pressure: 65535 },
            E::Tilt { tilt_x: 45., tilt_y: 0. },
            E::Rotation { degrees: 90. },
        ] {
            assert_eq!(feed(event), Delivery::Empty);
        }
        let Delivery::One(Command::Down { kind: Kind::StylusEraser, sample, tilt_known: true, .. }) =
            feed(E::Frame { time: 50 })
        else {
            panic!()
        };
        assert_eq!((sample.time_ms, sample.pressure, sample.roll), (100., Pressure::Measured(1.), Some(FRAC_PI_2)));
        assert_eq!(feed(E::Up), Delivery::Empty);
        assert!(matches!(feed(E::ProximityOut), Delivery::One(Command::Up { sample: None, .. })));
    }

    #[test]
    fn same_frame_wayland_tap_requires_real_pressure_and_keeps_both_edges() {
        for leave in [false, true] {
            for pressure in [0, 34000] {
                let mut input = window(Route::NativeOnly);
                let mut tool = WaylandTool::new(input.epoch(), slot(2), true);
                let mut queue = Vec::new();
                for change in [
                    Change::Motion(25., 50.),
                    Change::Down,
                    Change::Pressure(pressure),
                    Change::Pressure(0),
                    Change::Up,
                ]
                .into_iter()
                .chain(leave.then_some(Change::ProximityOut))
                .chain([frame(9)])
                {
                    queue.extend(tool.change(&mut input, Hit::Canvas, change).unwrap());
                }
                assert_eq!(input.count(), 0);
                if pressure == 0 {
                    assert!(queue.is_empty());
                    continue;
                }
                let [Command::Down { id, kind: Kind::StylusEraser, sample, .. }, Command::Up { id: end, sample: None }] =
                    queue.as_slice()
                else {
                    panic!()
                };
                assert_eq!(id, end);
                assert_eq!(sample.pressure, Pressure::Measured(34000. / 65535.));
                assert_eq!(sample.time_ms, 9.);
            }
        }
    }
}
