//! A borrowed GPUI handle identifies a surface. It is never permission to
//! replace the platform event callback or borrow a native connection.
//! See BACKEND-INPUT.md for the activation, dispatch and teardown contract.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unavailable {
    MissingHandle,
    UnsupportedPair,
    NoWaylandQueue,
    NoWindowsPointerDispatcher,
    NoAppKitTabletDispatcher,
    X11Disabled,
    MissingXDisplay,
    WrongWindow,
    Disconnected,
    MissingXi2,
    NoIdentifiedPen,
    SelectionFailed,
    DeviceChanged,
    CaptureLost,
    Stale,
    AlreadyActive,
    BadTime,
    BadReport,
    Exhausted,
}

/// Potential attachment only. Even an open stream does not prove OS
/// capture, hardware accuracy or absence of other promoted input routes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct XcbSurface {
    pub window: u32,
    pub screen: usize,
}

#[cfg(feature = "native-window-handle")]
use raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle};

/// Call with the current &gpui::Window on its foreground thread. Use the
/// traits explicitly because the inherent window_handle returns a GPUI id.
#[cfg(feature = "native-window-handle")]
pub fn inspect(window: &(impl HasWindowHandle + HasDisplayHandle)) -> Result<XcbSurface, Unavailable> {
    let w = HasWindowHandle::window_handle(window).map_err(|_| Unavailable::MissingHandle)?;
    let d = HasDisplayHandle::display_handle(window).map_err(|_| Unavailable::MissingHandle)?;
    classify(w.as_raw(), d.as_raw())
}

#[cfg(feature = "native-window-handle")]
fn classify(w: RawWindowHandle, d: RawDisplayHandle) -> Result<XcbSurface, Unavailable> {
    use Unavailable::*;
    match (w, d) {
        (RawWindowHandle::Xcb(w), RawDisplayHandle::Xcb(d)) => {
            let screen = usize::try_from(d.screen).map_err(|_| WrongWindow)?;
            if !cfg!(all(target_os = "linux", feature = "x11-tablet")) {
                return Err(X11Disabled);
            }
            Ok(XcbSurface { window: w.window.get(), screen })
        }
        (RawWindowHandle::Wayland(_), RawDisplayHandle::Wayland(_)) => Err(NoWaylandQueue),
        (RawWindowHandle::Win32(_), RawDisplayHandle::Windows(_)) => Err(NoWindowsPointerDispatcher),
        (RawWindowHandle::AppKit(_), RawDisplayHandle::AppKit(_)) => Err(NoAppKitTabletDispatcher),
        _ => Err(UnsupportedPair),
    }
}

#[cfg(any(test, all(target_os = "linux", feature = "x11-tablet")))]
mod ingress {
    use super::super::{
        Capture, Command, ContactKey, Device, Epoch, Focus, Geometry, Hit, NativeInput, Pen, Point, Reject, Rejection,
        Route, Tool,
    };
    use super::Unavailable::{self, *};
    use std::{collections::BTreeMap, ffi::OsString, time::Duration};

    pub(super) fn display(value: Option<OsString>) -> Result<String, Unavailable> {
        value.and_then(|v| v.into_string().ok()).filter(|s| !s.is_empty() && !s.contains('\0')).ok_or(MissingXDisplay)
    }

    /// XI2 is an ordered stream of wrapping millisecond ticks. Equal ticks
    /// stay in delivery order. A half-range gap cannot be disambiguated.
    #[derive(Default)]
    pub(super) struct Clock(Option<(u32, Duration, Duration)>);

    impl Clock {
        pub(super) fn stamp(&mut self, tick: u32, seen: Duration) -> Result<Duration, Unavailable> {
            let time = if let Some((last, observed, stamp)) = self.0 {
                let delta = tick.wrapping_sub(last);
                if delta >= 1 << 31 || seen.checked_sub(observed).ok_or(BadTime)? >= Duration::from_millis(1 << 31) {
                    return Err(BadTime);
                }
                stamp.checked_add(Duration::from_millis(delta.into())).ok_or(BadTime)?
            } else {
                seen
            };
            self.0 = Some((tick, seen, time));
            Ok(time)
        }
    }

    // XI1 supplies tool identity and XI2 supplies the valuators. Neither
    // snapshot may resolve a repeated device number by reply order.
    pub(super) fn unique_device_ids(ids: impl IntoIterator<Item = u16>) -> Result<(), Unavailable> {
        let mut seen = std::collections::BTreeSet::new();
        for id in ids {
            if !seen.insert(id) {
                return Err(DeviceChanged);
            }
        }
        Ok(())
    }

    pub(super) fn tool(atom: &[u8]) -> Option<bool> {
        match atom {
            b"STYLUS" => Some(false),
            b"ERASER" => Some(true),
            _ => None,
        }
    }

    pub(super) fn physical(device: u16, source: u16, sent: bool, emulated: bool) -> bool {
        device > 1 && device == source && !sent && !emulated
    }

    pub(super) fn primary_held(mask: &[u32]) -> bool {
        mask.first().is_some_and(|word| word & 2 != 0)
    }

    pub(super) fn logical(v: i32, scale: f64) -> f64 {
        f64::from(v) / 65536. / scale
    }

    /// Values are packed in the order of set bits, not indexed by axis id.
    pub(super) fn rank(mask: &[u32], number: u16) -> Option<usize> {
        let word = usize::from(number / 32);
        let bit = 1_u32 << (number % 32);
        let here = *mask.get(word)?;
        if here & bit == 0 {
            return None;
        }
        Some(count(mask.get(..word)?) + (here & (bit - 1)).count_ones() as usize)
    }

    pub(super) fn count(mask: &[u32]) -> usize {
        mask.iter().map(|word| word.count_ones() as usize).sum()
    }

    /// Keep the same router across focus, geometry and document switches.
    /// A new connection must never reset its monotonic contact ids.
    pub(super) struct Session {
        pub input: NativeInput,
        pub active: Option<Epoch>,
        pub clock: Clock,
        // Exact physical id and eraser identity of a canvas primary press
        // awaiting pressure. No capture, point or sensor history yet.
        waiting: BTreeMap<u16, bool>,
    }

    impl Session {
        pub fn new() -> Result<Self, Unavailable> {
            let input = NativeInput::new(Route::NativeOnly).map_err(|_| Exhausted)?;
            Ok(Self { input, active: None, clock: Clock::default(), waiting: BTreeMap::new() })
        }

        pub fn arm(&mut self, geometry: Geometry) -> Result<Epoch, Unavailable> {
            if self.active.is_some() {
                return Err(AlreadyActive);
            }
            self.input.set_geometry(Some(geometry)).map_err(|_| Exhausted)?;
            self.input.set_focus(Focus::Canvas).map_err(|_| Exhausted)?;
            let epoch = self.input.epoch();
            self.active = Some(epoch);
            self.clock = Clock::default();
            Ok(epoch)
        }

        pub fn check(&self, epoch: Epoch) -> Result<(), Unavailable> {
            (Some(epoch) == self.active && epoch == self.input.epoch()).then_some(()).ok_or(Stale)
        }

        pub fn slot(device: u16) -> ContactKey {
            ContactKey { device: device.into(), contact: 1 }
        }

        pub fn capture(&self, device: u16) -> Option<Capture> {
            self.input.live.iter().find(|c| c.slot == Self::slot(device)).copied()
        }

        pub fn leave(&mut self, id: u16) -> Result<(), Unavailable> {
            self.waiting.remove(&id);
            if self.capture(id).is_some() {
                return Err(CaptureLost);
            }
            Ok(())
        }

        /// Only for an uncaptured physical pen. A button report may precede
        /// measured pressure. Recheck the current canvas hit on every attempt.
        pub fn land(
            &mut self,
            id: u16,
            press: bool,
            held_motion: bool,
            report: impl FnOnce() -> Result<(Pen, Point), Unavailable>,
            hit: impl FnOnce(Point) -> Hit,
        ) -> Result<Option<Command>, Unavailable> {
            let previous = self.waiting.remove(&id);
            if !press && (!held_motion || previous.is_none()) {
                return Ok(None);
            }
            let (pen, at) = report()?;
            if !press && previous != Some(pen.eraser) {
                return Err(DeviceChanged);
            }
            // Seat::poll can be used without the host's dispatcher guard.
            // Only one physical tip may own the core pen stroke.
            if self.input.count() != 0 {
                return Ok(None);
            }
            let device = Device { slot: Self::slot(id), tool: Tool::Pen(pen) };
            match self.input.down(self.active.ok_or(Stale)?, device, hit(at), at) {
                Ok((_, cmd)) => {
                    // A competing tip may stay still until after lift. Require
                    // a fresh press even if it sent no motion during capture.
                    self.waiting.clear();
                    Ok(Some(cmd))
                }
                Err(Reject::Admission(Rejection::HoverOnly | Rejection::MissingPenPressure)) => {
                    self.waiting.insert(id, pen.eraser);
                    Ok(None)
                }
                Err(Reject::Admission(Rejection::NotCanvas)) => Ok(None),
                Err(_) => Err(BadReport),
            }
        }

        pub fn detach(&mut self) -> Result<Option<Command>, Unavailable> {
            self.waiting.clear();
            if self.active.is_none() {
                return Ok(None);
            }
            let cancel = self.input.invalidate().map_err(|_| Exhausted)?;
            self.active = None;
            Ok(cancel)
        }
    }
}

/// Independent X11 client. No reads from GPUI's connection, global grabs,
/// event injection, private platform callbacks or unsafe handle conversion.
#[cfg(all(target_os = "linux", feature = "x11-tablet"))]
pub mod x11 {
    use super::super::{
        Command, Device, Epoch, Geometry, Hit, Point, Tool,
        platform_pen::{Axis, Pen},
    };
    use super::{
        HasDisplayHandle, HasWindowHandle,
        Unavailable::{self, *},
        XcbSurface,
        ingress::*,
        inspect,
    };
    use std::{collections::BTreeMap, ffi::OsString, time::Duration};
    use x11rb::{
        connection::Connection,
        protocol::{
            Event,
            xinput::{self as xi, ConnectionExt as _, DeviceClassData, XIEventMask as Mask},
            xproto::{self as x, ConnectionExt as _},
        },
        rust_connection::RustConnection,
    };

    /// Only integer metadata and the active session's display name cross
    /// to the worker. A request can be opened once and has no public constructor.
    pub struct Request {
        target: XcbSurface,
        display: String,
        scale: f64,
        epoch: Epoch,
    }

    /// Even a failed open is tied to the original epoch. An old failure
    /// cannot retire a newer source while its worker is still in flight.
    pub struct Completion {
        epoch: Epoch,
        result: Result<Opened, Unavailable>,
    }

    struct Opened {
        request: Request,
        conn: RustConnection,
        root: u32,
        pid_atom: u32,
        devices: BTreeMap<u16, Axes>,
    }

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum State {
        Detached,
        Opening,
        Listening,
    }

    #[cfg(feature = "gpui-input")]
    pub mod host {
        include!("x11_host.rs");
    }

    pub struct Seat {
        session: Session,
        source: Option<Opened>,
    }

    #[derive(Debug)]
    #[must_use = "submit each command, including cancellation, before reading the next event"]
    pub enum Step {
        Idle,
        Ignored,
        Dispatch(Command),
        Detached { reason: Unavailable, cancel: Option<Command> },
    }

    impl Seat {
        /// Retain one seat on the foreground thread for the window lifetime.
        pub fn new() -> Result<Self, Unavailable> {
            Ok(Self { session: Session::new()?, source: None })
        }

        /// Only after confirmed active canvas focus and the previous dispatcher
        /// barrier. Pass cx.graphical_environment().and_then(|g| g.x11_display).
        pub fn prepare(
            &mut self,
            window: &(impl HasWindowHandle + HasDisplayHandle),
            active_display: Option<OsString>,
            geometry: Geometry,
        ) -> Result<Request, Unavailable> {
            let target = inspect(window)?;
            let display = display(active_display)?;
            let epoch = self.session.arm(geometry)?;
            Ok(Request { target, display, epoch, scale: geometry.display_scale().into() })
        }

        /// Foreground. Re-read both the active display and the window handles.
        pub fn attach(
            &mut self,
            window: &(impl HasWindowHandle + HasDisplayHandle),
            active_display: Option<OsString>,
            completion: Completion,
        ) -> Result<(), Unavailable> {
            self.session.check(completion.epoch)?;
            if self.source.is_some() {
                return Err(AlreadyActive);
            }
            let checked = completion.result.and_then(|opened| {
                if inspect(window)? != opened.request.target || display(active_display)? != opened.request.display {
                    return Err(WrongWindow);
                }
                Ok(opened)
            });
            match checked {
                Ok(opened) => {
                    self.source = Some(opened);
                    Ok(())
                }
                Err(reason) => {
                    // No source has been installed. No press can have landed.
                    self.session.detach()?;
                    Err(reason)
                }
            }
        }

        pub fn state(&self) -> State {
            if self.source.is_some() {
                State::Listening
            } else if self.session.active.is_some() {
                State::Opening
            } else {
                State::Detached
            }
        }

        /// XI2 physical id, eraser, paired tilt capability. Empty before
        /// attach and after detach. Does not claim hardware qualification.
        pub fn devices(&self) -> impl Iterator<Item = (u16, bool, bool)> + '_ {
            self.source
                .iter()
                .flat_map(|s| s.devices.iter().map(|(&id, a)| (id, a.eraser, a.tilt_x.is_some() && a.tilt_y.is_some())))
        }

        /// Call on loss of focus, surface, capture, geometry or session,
        /// including while the worker is still opening the source.
        #[must_use = "dispatch the returned cancellation before replacing the seat"]
        pub fn detach(&mut self) -> Result<Option<Command>, Unavailable> {
            self.source = None;
            self.session.detach()
        }

        /// One non-waiting read. No queue of unauthenticated packets and no
        /// lookahead across a rejected dispatch or an invalidated session.
        pub fn poll(&mut self, elapsed: Duration, hit: impl FnOnce(Point) -> Hit) -> Result<Step, Unavailable> {
            let source = self.source.as_ref().ok_or(Stale)?;
            self.session.check(source.request.epoch)?;
            match source.next(&mut self.session, elapsed, hit) {
                Ok(step) => Ok(step),
                Err(reason) => Ok(Step::Detached { reason, cancel: self.detach()? }),
            }
        }
    }

    fn read<T, E>(result: Result<T, E>) -> Result<T, Unavailable> {
        result.map_err(|_| Disconnected)
    }

    fn verify(conn: &RustConnection, root: u32, window: u32, pid: u32) -> Result<(), Unavailable> {
        let geometry = read(read(conn.get_geometry(window))?.reply())?;
        let attrs = read(read(conn.get_window_attributes(window))?.reply())?;
        let owner = read(read(conn.get_property(false, window, pid, x::AtomEnum::CARDINAL, 0, 1))?.reply())?;
        if root != geometry.root
            || window == root
            || attrs.map_state != x::MapState::VIEWABLE
            || owner.type_ != u32::from(x::AtomEnum::CARDINAL)
            || owner.format != 32
            || owner.bytes_after != 0
            || !owner
                .value32()
                .is_some_and(|mut values| values.next() == Some(std::process::id()) && values.next().is_none())
        {
            return Err(WrongWindow);
        }
        Ok(())
    }

    impl Request {
        /// Worker only. Every selection is scoped to this second connection
        /// and acknowledged. On any failure dropping it removes all selections.
        pub fn open(self) -> Completion {
            Completion { epoch: self.epoch, result: self.connect() }
        }

        fn connect(self) -> Result<Opened, Unavailable> {
            let (conn, _) = read(RustConnection::connect(Some(&self.display)))?;
            let root = conn.setup().roots.get(self.target.screen).ok_or(WrongWindow)?.root;
            let window = self.target.window;
            let version =
                conn.xinput_xi_query_version(2, 2).map_err(|_| MissingXi2)?.reply().map_err(|_| MissingXi2)?;
            if version.major_version != 2 || version.minor_version < 2 {
                return Err(MissingXi2);
            }
            let pid = read(read(conn.intern_atom(true, b"_NET_WM_PID"))?.reply())?.atom;
            if pid == 0 {
                return Err(WrongWindow);
            }
            verify(&conn, root, window, pid)?;
            let attrs = x::ChangeWindowAttributesAux::new().event_mask(
                x::EventMask::STRUCTURE_NOTIFY | x::EventMask::FOCUS_CHANGE | x::EventMask::PROPERTY_CHANGE,
            );
            read(conn.change_window_attributes(window, &attrs))?.check().map_err(|_| SelectionFailed)?;
            // Fence device id reuse before looking up the XI1 type and XI2 classes.
            let topology = xi::EventMask {
                deviceid: xi::Device::ALL.into(),
                mask: vec![Mask::HIERARCHY | Mask::DEVICE_CHANGED | Mask::PROPERTY],
            };
            read(conn.xinput_xi_select_events(root, &[topology]))?.check().map_err(|_| SelectionFailed)?;
            let devices = discover(&conn)?;
            let masks: Vec<_> = devices
                .keys()
                .map(|&deviceid| xi::EventMask {
                    deviceid,
                    mask: vec![Mask::BUTTON_PRESS | Mask::BUTTON_RELEASE | Mask::MOTION | Mask::LEAVE],
                })
                .collect();
            read(conn.xinput_xi_select_events(window, &masks))?.check().map_err(|_| SelectionFailed)?;
            verify(&conn, root, window, pid)?;
            Ok(Opened { request: self, conn, root, pid_atom: pid, devices })
        }
    }

    fn fixed(v: xi::Fp3232) -> f64 {
        f64::from(v.integral) + f64::from(v.frac) / 4_294_967_296.
    }

    #[derive(Clone, Copy)]
    struct Channel {
        number: u16,
        min: f64,
        max: f64,
    }

    impl Channel {
        fn get(self, e: &xi::ButtonPressEvent) -> Option<Axis> {
            let index = rank(&e.valuator_mask, self.number)?;
            Some(Axis { min: self.min, max: self.max, value: fixed(*e.axisvalues.get(index)?) })
        }
    }

    struct Axes {
        eraser: bool,
        pressure: Channel,
        tilt_x: Option<Channel>,
        tilt_y: Option<Channel>,
    }

    fn atom(conn: &RustConnection, id: u32) -> Result<Vec<u8>, Unavailable> {
        Ok(read(read(conn.get_atom_name(id))?.reply())?.name)
    }

    fn discover(conn: &RustConnection) -> Result<BTreeMap<u16, Axes>, Unavailable> {
        let legacy = read(read(conn.xinput_list_input_devices())?.reply())?;
        let info = read(read(conn.xinput_xi_query_device(xi::Device::ALL))?.reply())?;
        unique_device_ids(legacy.devices.iter().map(|device| u16::from(device.device_id)))?;
        unique_device_ids(info.infos.iter().map(|device| device.deviceid))?;
        let mut devices = BTreeMap::new();
        'device: for d in info.infos {
            let id = d.deviceid;
            if !d.enabled || d.type_ != xi::DeviceType::SLAVE_POINTER || id <= 1 || d.attachment <= 1 {
                continue;
            }
            let Some(t) = legacy.devices.iter().find(|t| u16::from(t.device_id) == id && t.device_type != 0) else {
                continue;
            };
            let Some(eraser) = tool(&atom(conn, t.device_type)?) else { continue };
            let (mut pressure, mut x, mut y) = (None, None, None);
            let mut numbers = std::collections::BTreeSet::new();
            for class in d.classes {
                let v = match class.data {
                    DeviceClassData::Touch(_) => continue 'device,
                    DeviceClassData::Valuator(v) => v,
                    _ => continue,
                };
                if class.sourceid != id || !numbers.insert(v.number) {
                    continue 'device;
                }
                if v.label == 0 {
                    continue;
                }
                let dest = match atom(conn, v.label)?.as_slice() {
                    b"Abs Pressure" => &mut pressure,
                    b"Abs Tilt X" => &mut x,
                    b"Abs Tilt Y" => &mut y,
                    _ => continue,
                };
                let (min, max) = (fixed(v.min), fixed(v.max));
                if v.mode != xi::ValuatorMode::ABSOLUTE || max <= min || dest.is_some() {
                    continue 'device;
                }
                *dest = Some(Channel { number: v.number, min, max });
            }
            if let Some(pressure) = pressure {
                devices.insert(id, Axes { eraser, pressure, tilt_x: x, tilt_y: y });
            }
        }
        if devices.is_empty() {
            return Err(NoIdentifiedPen);
        }
        Ok(devices)
    }

    impl Opened {
        fn next(
            &self,
            session: &mut Session,
            seen: Duration,
            hit: impl FnOnce(Point) -> Hit,
        ) -> Result<Step, Unavailable> {
            let Some(event) = read(self.conn.poll_for_event())? else { return Ok(Step::Idle) };
            let e = match event {
                Event::Error(_) => return Err(Disconnected),
                Event::DestroyNotify(_)
                | Event::UnmapNotify(_)
                | Event::ReparentNotify(_)
                | Event::ConfigureNotify(_)
                | Event::FocusOut(_) => return Err(CaptureLost),
                Event::PropertyNotify(e) if e.atom == self.pid_atom => return Err(WrongWindow),
                Event::XinputHierarchy(_) => return Err(DeviceChanged),
                Event::XinputDeviceChanged(e) if self.devices.contains_key(&e.deviceid) => return Err(DeviceChanged),
                Event::XinputProperty(e) if self.devices.contains_key(&e.deviceid) => return Err(DeviceChanged),
                Event::XinputLeave(e) => {
                    session.leave(e.sourceid)?;
                    return Ok(Step::Ignored);
                }
                Event::XinputButtonPress(e) | Event::XinputMotion(e) | Event::XinputButtonRelease(e) => e,
                _ => return Ok(Step::Ignored),
            };
            if e.event != self.request.target.window || e.root != self.root {
                return Err(WrongWindow);
            }
            let id = e.deviceid;
            if !physical(
                id,
                e.sourceid,
                e.response_type & 0x80 != 0,
                e.flags.contains(xi::PointerEventFlags::POINTER_EMULATED),
            ) || (e.event_type != xi::MOTION_EVENT && e.detail != 1)
            {
                return Ok(Step::Ignored);
            }
            let Some(axes) = self.devices.get(&id) else { return Ok(Step::Ignored) };
            let time = session.clock.stamp(e.time, seen)?;
            let report = || {
                if count(&e.valuator_mask) != e.axisvalues.len() {
                    return Err(BadReport);
                }
                let x = axes.tilt_x.and_then(|c| c.get(&e));
                let y = axes.tilt_y.and_then(|c| c.get(&e));
                let pen = Pen::xinput_channels(axes.eraser, axes.pressure.get(&e), x, y).map_err(|_| BadReport)?;
                let at = Point {
                    x: logical(e.event_x, self.request.scale),
                    y: logical(e.event_y, self.request.scale),
                    time,
                };
                Ok((pen, at))
            };
            let held = e.event_type == xi::MOTION_EVENT && primary_held(&e.button_mask);
            let Some(c) = session.capture(id) else {
                let command = session.land(id, e.event_type == xi::BUTTON_PRESS_EVENT, held, report, hit)?;
                return Ok(command.map_or(Step::Ignored, Step::Dispatch));
            };
            // A lost primary release must not turn subsequent hover into ink.
            if e.event_type == xi::MOTION_EVENT && !held {
                return Err(CaptureLost);
            }
            let (pen, at) = report()?;
            let device = Device { slot: Session::slot(id), tool: Tool::Pen(pen) };
            let command = match e.event_type {
                xi::MOTION_EVENT => session.input.moved(c, device, at).map_err(|_| BadReport)?,
                xi::BUTTON_RELEASE_EVENT => session.input.up(c, device, Some(at)).map_err(|_| BadReport)?,
                _ => return Err(BadReport),
            };
            Ok(Step::Dispatch(command))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::{Command, Device, Geometry, Hit, Point, Tool};
    use super::{Unavailable::*, ingress::*};
    use crate::viewport::{LogicalRect, TargetLimits};
    use std::time::Duration;

    fn geometry() -> Geometry {
        Geometry::new(
            LogicalRect { left: 0., top: 0., width: 32., height: 48. },
            2.,
            TargetLimits { max_edge: 512, max_bytes: 1_048_576 },
        )
        .unwrap()
    }

    #[test]
    fn display_must_come_from_the_active_session() {
        assert_eq!(display(None), Err(MissingXDisplay));
        assert_eq!(display(Some("".into())), Err(MissingXDisplay));
        assert_eq!(display(Some(":0\0".into())), Err(MissingXDisplay));
        assert_eq!(display(Some(":42.1".into())).unwrap(), ":42.1");
        if std::env::var_os("DISPLAY").is_none() {
            assert_eq!(display(std::env::var_os("DISPLAY")), Err(MissingXDisplay));
        }
    }

    #[test]
    fn device_identity_is_unique_within_each_discovery_reply() {
        // The join may reuse the same number across replies. Never narrow
        // a distinct XI2 id to the eight bits carried by XI1.
        assert_eq!(unique_device_ids([20, 21]), Ok(()));
        assert_eq!(unique_device_ids([276, 21, 20]), Ok(()));
        assert_eq!(unique_device_ids([20, 21, 20]), Err(DeviceChanged));
        assert_eq!(unique_device_ids([276, 276]), Err(DeviceChanged));
    }

    #[test]
    fn physical_source_and_tool_identity_are_both_required() {
        assert!(physical(512, 512, false, false));
        assert!(!physical(1, 1, false, false));
        assert!(!physical(3, 7, false, false));
        assert!(!physical(7, 7, true, false));
        assert!(!physical(7, 7, false, true));
        assert_eq!(tool(b"STYLUS"), Some(false));
        assert_eq!(tool(b"ERASER"), Some(true));
        for other in [b"Wacom stylus".as_slice(), b"MOUSE", b"TOUCH", b"stylus", b""] {
            assert_eq!(tool(other), None);
        }
    }

    #[test]
    fn motion_needs_primary_and_preserves_signed_fractional_position() {
        assert!(!primary_held(&[]));
        assert!(!primary_held(&[0, 2]));
        assert!(!primary_held(&[4]));
        assert!(primary_held(&[6]));
        assert_eq!(logical(-32768, 2.), -0.25);
        assert_eq!(logical(98304, 1.5), 1.);
    }

    #[test]
    fn sparse_channels_have_distinct_ranks_across_word_boundaries() {
        let mask = [0x8000_0001, 1, 0, 0x8000_0002];
        assert_eq!(count(&mask), 5);
        for (rank_expected, number) in [0, 31, 32, 97, 127].into_iter().enumerate() {
            assert_eq!(rank(&mask, number), Some(rank_expected));
        }
        for number in [2, 33, 64, 96, 128, u16::MAX] {
            assert_eq!(rank(&mask, number), None);
        }
    }

    #[test]
    fn wrapping_time_keeps_fifo_ties_and_refuses_backward_or_ambiguous_gaps() {
        let mut c = Clock::default();
        let t = Duration::from_secs(8);
        assert_eq!(c.stamp(u32::MAX - 1, t), Ok(t));
        let wrapped = t + Duration::from_millis(2);
        assert_eq!(c.stamp(0, t), Ok(wrapped));
        assert_eq!(c.stamp(0, t), Ok(wrapped));
        assert_eq!(c.stamp(u32::MAX, t), Err(BadTime));
        assert_eq!(c.stamp(1 << 31, t), Err(BadTime));
        assert_eq!(c.stamp(1, t + Duration::from_millis(1 << 31)), Err(BadTime));
        assert_eq!(c.stamp(1, Duration::ZERO), Err(BadTime));
        let mut overflow = Clock::default();
        assert_eq!(overflow.stamp(0, Duration::MAX), Ok(Duration::MAX));
        assert_eq!(overflow.stamp(1, Duration::MAX), Err(BadTime));
    }

    fn reading(eraser: bool, pressure: Option<f64>, tick: u64) -> (super::super::Pen, Point) {
        use super::super::platform_pen::{Axis, Pen};
        let pressure = pressure.map(|value| Axis { value, min: 0., max: 2048. });
        let tilt = |value| Axis { value, min: -64., max: 63. };
        let pose = pressure.is_some_and(|p| p.value > 0.).then(|| (tilt(30.), tilt(-15.)));
        let pen = Pen::xinput(eraser, pressure, pose).unwrap();
        (pen, Point { x: tick as f64, y: 4., time: Duration::from_millis(tick) })
    }

    #[test]
    fn held_pen_lands_at_the_first_real_pressure_and_lifts_once() {
        use crate::input_bridge::{Kind, Pressure};
        for (eraser, first, kind) in [(true, None, Kind::StylusEraser), (false, Some(0.), Kind::Stylus)] {
            let mut s = Session::new().unwrap();
            s.arm(geometry()).unwrap();
            for (press, pressure, tick) in [(true, first, 1), (false, Some(0.), 2), (false, None, 3)] {
                assert_eq!(s.land(7, press, !press, || Ok(reading(eraser, pressure, tick)), |_| Hit::Canvas), Ok(None));
                assert_eq!(s.input.count(), 0);
            }
            let (pen, at) = reading(eraser, Some(512.), 8);
            let down = s.land(7, false, true, || Ok((pen, at)), |_| Hit::Canvas).unwrap();
            let Some(Command::Down { id, kind: actual, sample, tilt_known: true }) = down else { panic!() };
            assert_eq!(
                (actual, sample.pressure, sample.lean, sample.roll),
                (kind, Pressure::Measured(0.25), pen.lean, None)
            );
            assert_eq!((sample.x, sample.y, sample.time_ms), (16., 8., 8.));
            let (lift, end) = reading(eraser, None, 9);
            let d = Device { slot: Session::slot(7), tool: Tool::Pen(lift) };
            let cap = s.capture(7).unwrap();
            assert_eq!(s.input.up(cap, d, Some(end)), Ok(Command::Up { id, sample: None }));
            assert_eq!(s.land(7, false, true, || Ok((pen, at)), |_| Hit::Canvas), Ok(None));
            assert_eq!(s.detach(), Ok(None));
        }
    }

    #[test]
    fn only_a_continuous_primary_press_on_the_same_canvas_can_wait() {
        let mut s = Session::new().unwrap();
        s.arm(geometry()).unwrap();
        let canvas = |_: Point| Hit::Canvas;
        let wait = || Ok(reading(false, None, 1));
        let ink = || Ok(reading(false, Some(512.), 2));
        assert_eq!(s.land(7, true, false, wait, |_| Hit::Interface), Ok(None));
        assert_eq!(s.land(7, false, true, ink, canvas), Ok(None));
        let mut interrupted = |end: fn(&mut Session)| {
            assert_eq!(s.land(7, true, false, wait, canvas), Ok(None));
            assert_eq!(s.land(8, false, true, ink, canvas), Ok(None));
            end(&mut s);
            assert_eq!(s.land(7, false, true, ink, canvas), Ok(None));
        };
        // Release or loss of primary discards the press without reading any axes.
        interrupted(|s| assert_eq!(s.land(7, false, false, || panic!(), |_| panic!()), Ok(None)));
        interrupted(|s| {
            assert_eq!(s.land(7, false, true, || Ok(reading(false, Some(512.), 2)), |_| Hit::Interface), Ok(None))
        });
        interrupted(|s| s.leave(7).unwrap());
        interrupted(|s| {
            assert_eq!(s.detach(), Ok(None));
            s.arm(geometry()).unwrap();
        });
        interrupted(|s| {
            assert_eq!(s.land(7, false, true, || Ok(reading(true, Some(512.), 2)), |_| Hit::Canvas), Err(DeviceChanged))
        });
        interrupted(|s| assert_eq!(s.land(7, false, true, || Err(BadReport), |_| Hit::Canvas), Err(BadReport)));
        assert!(matches!(s.land(7, true, false, ink, canvas), Ok(Some(Command::Down { .. }))));
        assert_eq!(s.leave(7), Err(CaptureLost));
        assert_eq!(s.detach(), Ok(Some(Command::CancelAll)));
    }

    #[test]
    fn winning_tip_retires_other_presses_waiting_for_pressure() {
        let mut s = Session::new().unwrap();
        s.arm(geometry()).unwrap();
        let canvas = |_: Point| Hit::Canvas;
        assert_eq!(s.land(7, true, false, || Ok(reading(true, None, 1)), canvas), Ok(None));
        assert_eq!(s.land(8, true, false, || Ok(reading(false, Some(0.), 2)), canvas), Ok(None));
        let down = s.land(7, false, true, || Ok(reading(true, Some(512.), 3)), canvas).unwrap();
        let Some(Command::Down { id, .. }) = down else { panic!() };
        let cap = s.capture(7).unwrap();
        let (lift, at) = reading(true, None, 4);
        let d = Device { slot: Session::slot(7), tool: Tool::Pen(lift) };
        assert_eq!(s.input.up(cap, d, Some(at)), Ok(Command::Up { id, sample: None }));

        // The second tip stayed still throughout the eraser stroke. Its
        // original press cannot start another stroke on a later held motion.
        assert_eq!(s.land(8, false, true, || Ok(reading(false, Some(512.), 5)), canvas), Ok(None));
        assert_eq!(s.land(8, false, false, || panic!(), canvas), Ok(None));
        let fresh = s.land(8, true, false, || Ok(reading(false, Some(512.), 6)), canvas);
        assert!(matches!(fresh, Ok(Some(Command::Down { id: next, .. })) if next > id));
    }

    #[test]
    fn seat_rejects_competing_tip_and_held_motion_after_rearm() {
        let mut s = Session::new().unwrap();
        let old = s.arm(geometry()).unwrap();
        let canvas = |_: Point| Hit::Canvas;
        let ink = || Ok(reading(false, Some(512.), 1));
        let down = s.land(7, true, false, ink, canvas).unwrap();
        let Some(Command::Down { id, .. }) = down else { panic!() };
        let owner = s.capture(7).unwrap();
        assert_eq!(s.land(8, true, false, || Ok(reading(true, Some(512.), 2)), canvas), Ok(None));
        assert_eq!(s.land(9, true, false, || Ok(reading(false, None, 3)), canvas), Ok(None));
        assert_eq!(s.input.count(), 1);
        assert_eq!(s.capture(7), Some(owner));
        assert_eq!(s.detach(), Ok(Some(Command::CancelAll)));
        assert_eq!(s.detach(), Ok(None));
        s.arm(geometry()).unwrap();
        assert_eq!(s.check(old), Err(Stale));
        for device in [7, 8, 9] {
            assert_eq!(s.land(device, false, true, || panic!(), canvas), Ok(None));
            assert_eq!(s.land(device, false, false, || panic!(), canvas), Ok(None));
        }
        let fresh = s.land(7, true, false, ink, canvas);
        assert!(matches!(fresh, Ok(Some(Command::Down { id: next, .. })) if next > id));
    }

    #[test]
    fn cancelled_open_cannot_attach_to_same_or_replacement_owner() {
        let mut old = Session::new().unwrap();
        let request = old.arm(geometry()).unwrap();
        assert_eq!(old.arm(geometry()), Err(AlreadyActive));
        assert_eq!(old.check(request), Ok(()));
        assert_eq!(old.detach(), Ok(None));
        assert_eq!(old.check(request), Err(Stale));
        let new = old.arm(geometry()).unwrap();
        assert_eq!(old.check(request), Err(Stale));
        assert_eq!(old.check(new), Ok(()));
        let mut other = Session::new().unwrap();
        other.arm(geometry()).unwrap();
        assert_eq!(other.check(new), Err(Stale));
    }

    #[test]
    fn detach_cancels_once_and_rejects_old_ticket_even_after_id_reuse() {
        // Exercise the existing router directly, without constructing an X event.
        let mut s = Session::new().unwrap();
        let epoch = s.arm(geometry()).unwrap();
        let at = Point { x: 3., y: 4., time: s.clock.stamp(7, Duration::ZERO).unwrap() };
        let d = Device { slot: Session::slot(259), tool: Tool::PrimaryMouse };
        let (cap, first) = s.input.down(epoch, d, Hit::Canvas, at).unwrap();
        assert_eq!(s.capture(259), Some(cap));
        assert_eq!(s.capture(3), None);
        assert_eq!(s.detach(), Ok(Some(Command::CancelAll)));
        assert_eq!(s.detach(), Ok(None));
        assert_eq!(s.capture(259), None);
        let newer = s.arm(geometry()).unwrap();
        let (new, second) = s.input.down(newer, d, Hit::Canvas, at).unwrap();
        assert!(matches!((first,second),(Command::Down { id:a,.. },Command::Down { id:b,.. }) if b > a));
        assert!(s.input.up(cap, d, None).is_err());
        assert_eq!(s.capture(259), Some(new));
    }

    #[cfg(feature = "native-window-handle")]
    #[test]
    fn borrowed_api_metadata_requires_matching_handle_kinds() {
        use super::classify;
        use raw_window_handle::{Win32WindowHandle, WindowsDisplayHandle, XcbDisplayHandle, XcbWindowHandle};
        let window = XcbWindowHandle::new(23.try_into().unwrap()).into();
        let display = XcbDisplayHandle::new(None, 1).into();
        if cfg!(all(target_os = "linux", feature = "x11-tablet")) {
            assert_eq!(classify(window, display), Ok(super::XcbSurface { window: 23, screen: 1 }));
        } else {
            assert_eq!(classify(window, display), Err(X11Disabled));
        }
        assert_eq!(classify(window, XcbDisplayHandle::new(None, -1).into()), Err(WrongWindow));
        let windows = WindowsDisplayHandle::new().into();
        let win32 = Win32WindowHandle::new(1.try_into().unwrap()).into();
        assert_eq!(classify(window, windows), Err(UnsupportedPair));
        assert_eq!(classify(win32, windows), Err(NoWindowsPointerDispatcher));
    }

    #[cfg(all(target_os = "linux", feature = "x11-tablet"))]
    #[test]
    fn opening_is_sendable_without_the_window_thread_owner() {
        fn is_send<T: Send>() {}
        is_send::<super::x11::Request>();
        is_send::<super::x11::Completion>();
        let mut seat = super::x11::Seat::new().unwrap();
        assert_eq!(seat.state(), super::x11::State::Detached);
        assert_eq!(seat.devices().count(), 0);
        assert!(matches!(seat.poll(Duration::ZERO, |_| Hit::Canvas), Err(Stale)));
        assert_eq!(seat.detach(), Ok(None));
    }

    #[cfg(all(target_os = "linux", feature = "x11-tablet", feature = "gpui-input"))]
    #[test]
    fn pinned_window_offers_the_required_public_metadata() {
        fn window_metadata<T: raw_window_handle::HasWindowHandle + raw_window_handle::HasDisplayHandle>() {}
        window_metadata::<gpui::Window>();
        let _: fn(&gpui::App) -> Option<std::ffi::OsString> =
            |cx| cx.graphical_environment().and_then(|env| env.x11_display);
        let _: fn(&gpui::Window) -> bool = gpui::Window::is_window_active;
        let _: fn(&gpui::Window) -> f32 = gpui::Window::scale_factor;
    }
}
