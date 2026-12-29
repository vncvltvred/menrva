//! Safe conversions after platform identity and surface ownership have been verified.
//! These functions never install hooks, ask for a raw handle, or infer a tool from force.
use super::{Capture, Command, ContactKey, Device, Epoch, Hit, NativeInput, Point, Reject, Rejection, Route, Tool};
use crate::input_bridge::Lean;
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pen {
    pub eraser: bool,
    pub pressure: Option<f32>,
    pub lean: Option<Lean>,
    pub roll: Option<f32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidAxis;

fn checked(v: f64, lo: f64, hi: f64) -> Result<f64, InvalidAxis> {
    if v.is_finite() && (lo..=hi).contains(&v) { Ok(v) } else { Err(InvalidAxis) }
}

/// Match desktop::pen::lean_of. Both axes must be measured. Angles are
/// clockwise from screen up and tilt is radians from the surface normal.
fn lean((x, y): (f64, f64)) -> Result<Lean, InvalidAxis> {
    let tangent = |v| checked(v, -90., 90.).map(|d| (d as f32).clamp(-89.9, 89.9).to_radians().tan());
    let (x, y) = (tangent(x)?, tangent(y)?);
    Ok(Lean { tilt: x.hypot(y).atan(), orientation: x.atan2(-y).rem_euclid(std::f32::consts::TAU) })
}

/// A measured XI2 or WinTab channel with its own declared range.
#[derive(Debug, Clone, Copy)]
pub struct Axis {
    pub value: f64,
    pub min: f64,
    pub max: f64,
}

impl Axis {
    fn checked_span(self) -> Result<f64, InvalidAxis> {
        let span = self.max - self.min;
        if !span.is_finite() || span <= 0. {
            return Err(InvalidAxis);
        }
        checked(self.value, self.min, self.max)?;
        Ok(span)
    }

    fn normalized(self) -> Result<f32, InvalidAxis> {
        let span = self.checked_span()?;
        Ok(((self.value - self.min) / span) as f32)
    }

    fn degrees(self) -> Result<f64, InvalidAxis> {
        let span = self.checked_span()?;
        if self.min >= -90. && self.max <= 90. {
            return Ok(self.value);
        }
        // Center the XI2 32.32 reading before narrowing to f32. Rounding
        // to a unit fraction first can erase the sign of a small lean.
        let mid = self.min.midpoint(self.max);
        Ok((self.value - mid) / (span / 2.) * 60.)
    }
}

impl Pen {
    /// Windows POINTER_PEN_INFO after a successful PT_PEN query. Ignore
    /// fields whose mask bits are absent, including a partial tilt pair.
    pub fn ink(flags: u32, mask: u32, pressure: u32, tilt: (i32, i32), rotation: u32) -> Result<Self, InvalidAxis> {
        const PRESSURE: u32 = 1;
        const ROTATION: u32 = 2;
        const TILT: u32 = 4 | 8;
        const INVERTED_OR_ERASER: u32 = 2 | 4;
        Ok(Self {
            eraser: flags & INVERTED_OR_ERASER != 0,
            pressure: (mask & PRESSURE != 0)
                .then(|| checked(f64::from(pressure), 0., 1024.).map(|p| p as f32 / 1024.))
                .transpose()?,
            lean: (mask & TILT == TILT).then(|| lean((tilt.0.into(), tilt.1.into()))).transpose()?,
            roll: (mask & ROTATION != 0)
                .then(|| checked(rotation.into(), 0., 359.).map(|r| (r as f32).to_radians()))
                .transpose()?,
        })
    }

    /// Only for a tablet-point event joined to a known AppKit proximity tool.
    pub fn appkit(eraser: bool, pressure: Option<f32>, tilt: Option<(f64, f64)>) -> Result<Self, InvalidAxis> {
        let lean = tilt.map(|(x, y)| lean((checked(x, -1., 1.)? * 60., checked(y, -1., 1.)? * -60.))).transpose()?;
        Ok(Self {
            eraser,
            pressure: pressure.map(|p| checked(p.into(), 0., 1.).map(|_| p)).transpose()?,
            lean,
            roll: None,
        })
    }

    /// Only values from this physical device and report. Never pair the
    /// nearest pointer coordinate with an unrelated device's pen readings.
    pub fn xinput(eraser: bool, pressure: Option<Axis>, tilt: Option<(Axis, Axis)>) -> Result<Self, InvalidAxis> {
        let (x, y) = tilt.unzip();
        Self::xinput_channels(eraser, pressure, x, y)
    }

    // A sparse report can contain just one tilt axis. Check every supplied
    // value before pairing so an invalid reading cannot look like an omission.
    pub(super) fn xinput_channels(
        eraser: bool,
        pressure: Option<Axis>,
        x: Option<Axis>,
        y: Option<Axis>,
    ) -> Result<Self, InvalidAxis> {
        let x = x.map(Axis::degrees).transpose()?;
        let y = y.map(Axis::degrees).transpose()?;
        Ok(Self {
            eraser,
            pressure: pressure.map(Axis::normalized).transpose()?,
            lean: x.zip(y).map(lean).transpose()?,
            roll: None,
        })
    }

    /// WinTab azimuth, altitude and optional barrel twist are tenths of a
    /// degree. The host must first establish that the cursor is pen or eraser.
    pub fn wintab(
        eraser: bool,
        pressure: Option<Axis>,
        pose: Option<(i32, i32)>,
        twist: Option<i32>,
    ) -> Result<Self, InvalidAxis> {
        let angle = |v: i32| (v.rem_euclid(3600) as f32 / 10.).to_radians();
        let lean = pose
            .map(|(azimuth, altitude)| {
                let elevation = checked(f64::from(altitude).abs(), 0., 900.)? as f32;
                Ok(Lean { tilt: ((900. - elevation) / 10.).to_radians(), orientation: angle(azimuth) })
            })
            .transpose()?;
        Ok(Self { eraser, pressure: pressure.map(Axis::normalized).transpose()?, lean, roll: twist.map(angle) })
    }
}

/// Changes within one zwp_tablet_tool_v2 proximity interval. Frame timestamps
/// must be mapped from the compositor clock into the dispatcher's time domain.
#[derive(Debug, Clone, Copy)]
pub enum Change {
    Motion(f64, f64),
    Pressure(u32),
    Tilt(f64, f64),
    Rotation(f64),
    Down,
    Up,
    Frame(Option<Duration>),
    ProximityOut,
    Removed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FrameError {
    Retired,
    MissingPointOrTime,
    InvalidAxis,
    Sequence,
    Input(Reject),
}

/// A down and lift can arrive in the same protocol frame. Preserve both
/// without allocating on every move or requiring a second frame to flush.
#[derive(Debug, Clone, Copy, PartialEq)]
#[must_use]
pub enum Delivery {
    Empty,
    One(Command),
    Tap { down: Command, up: Command },
}

impl IntoIterator for Delivery {
    type Item = Command;
    type IntoIter = std::iter::Flatten<std::array::IntoIter<Option<Command>, 2>>;

    fn into_iter(self) -> Self::IntoIter {
        match self {
            Self::Empty => [None, None],
            Self::One(cmd) => [Some(cmd), None],
            Self::Tap { down, up } => [Some(down), Some(up)],
        }
        .into_iter()
        .flatten()
    }
}

/// One tool on one verified target surface. Recreate after proximity-out.
/// Wayland sends changed state only. Never carry pressure into another press.
pub struct WaylandTool {
    epoch: Epoch,
    slot: ContactKey,
    pen: Pen,
    position: Option<(f64, f64)>,
    active: Option<Capture>,
    landing: bool,
    peak: Option<f32>,
    leaving: bool,
    lifting: bool,
    dirty: bool,
    retired: bool,
}

impl WaylandTool {
    pub fn new(epoch: Epoch, slot: ContactKey, eraser: bool) -> Self {
        Self {
            epoch,
            slot,
            pen: Pen { eraser, pressure: None, lean: None, roll: None },
            position: None,
            active: None,
            landing: false,
            peak: None,
            leaving: false,
            lifting: false,
            dirty: false,
            retired: false,
        }
    }

    fn device(&self) -> Device {
        Device { slot: self.slot, tool: Tool::Pen(self.pen) }
    }

    fn release(&mut self, input: &mut NativeInput, point: Option<Point>) -> Result<Delivery, FrameError> {
        let device = self.device();
        self.landing = false;
        self.lifting = false;
        self.pen.pressure = None;
        self.peak = None;
        self.active
            .take()
            .map(|c| input.up(c, device, point))
            .transpose()
            .map(|v| v.map_or(Delivery::Empty, Delivery::One))
            .map_err(FrameError::Input)
    }

    fn frame(&mut self, input: &mut NativeInput, hit: Hit, time: Option<Duration>) -> Result<Delivery, FrameError> {
        let changed = std::mem::take(&mut self.dirty);
        let point = self.position.zip(time).map(|((x, y), time)| Point { x, y, time });
        self.retired = self.leaving;
        if self.lifting {
            if self.landing {
                let pen = Pen { pressure: self.peak, ..self.pen };
                self.landing = false;
                self.lifting = false;
                self.pen.pressure = None;
                self.peak = None;
                if pen.pressure.is_none() {
                    return Ok(Delivery::Empty);
                }
                let device = Device { slot: self.slot, tool: Tool::Pen(pen) };
                let point = point.ok_or(FrameError::MissingPointOrTime)?;
                let (capture, down) = input.down(self.epoch, device, hit, point).map_err(FrameError::Input)?;
                let up = input.up(capture, device, None).map_err(FrameError::Input)?;
                return Ok(Delivery::Tap { down, up });
            }
            // A bare up needs no sample. A measured lift with an unmappable
            // frame time must cancel its ticket instead of committing a stale point.
            if changed && self.active.is_some() && point.is_none() {
                return Err(FrameError::MissingPointOrTime);
            }
            return self.release(input, point.filter(|_| changed));
        }
        if !changed && !self.landing {
            return Ok(Delivery::Empty);
        }
        if self.active.is_none() && !self.landing {
            // A previous hover frame is not a measured landing.
            self.pen.pressure = None;
            return Ok(Delivery::Empty);
        }
        let Some(point) = point else {
            self.landing = false;
            return Err(FrameError::MissingPointOrTime);
        };
        if let Some(cap) = self.active {
            return input.moved(cap, self.device(), point).map(Delivery::One).map_err(FrameError::Input);
        }
        self.peak = None;
        match input.down(self.epoch, self.device(), hit, point) {
            Ok((cap, cmd)) => {
                self.active = Some(cap);
                self.landing = false;
                Ok(Delivery::One(cmd))
            }
            Err(Reject::Admission(Rejection::MissingPenPressure | Rejection::HoverOnly)) => Ok(Delivery::Empty),
            Err(err) => {
                self.landing = false;
                Err(FrameError::Input(err))
            }
        }
    }

    /// Apply on the owning window thread. A broken sequence or bad axis
    /// retires this proximity interval and cancels its exact active ticket.
    pub fn change(&mut self, input: &mut NativeInput, hit: Hit, event: Change) -> Result<Delivery, FrameError> {
        if self.retired {
            return Err(FrameError::Retired);
        }
        input.check(self.epoch, Route::NativeOnly).map_err(FrameError::Input)?;
        match self.apply(input, hit, event) {
            Err(reason @ (FrameError::InvalidAxis | FrameError::Sequence | FrameError::MissingPointOrTime)) => {
                self.retired = true;
                if let Some(cap) = self.active.take() {
                    return input.cancel(cap).map(Delivery::One).map_err(FrameError::Input);
                }
                Err(reason)
            }
            other => other,
        }
    }

    fn apply(&mut self, input: &mut NativeInput, hit: Hit, event: Change) -> Result<Delivery, FrameError> {
        if self.leaving && !matches!(event, Change::Frame(_) | Change::Removed) {
            return Err(FrameError::Sequence);
        }
        match event {
            Change::Down if self.active.is_none() && !self.landing && !self.lifting => {
                self.landing = true;
                self.peak = self.pen.pressure.filter(|p| *p > 0.);
                return Ok(Delivery::Empty);
            }
            Change::Down => return Err(FrameError::Sequence),
            Change::Up => {
                self.lifting = true;
                return Ok(Delivery::Empty);
            }
            Change::Motion(x, y) if x.is_finite() && y.is_finite() => self.position = Some((x, y)),
            Change::Motion(_, _) => return Err(FrameError::InvalidAxis),
            Change::Pressure(raw) => {
                let raw = u16::try_from(raw).map_err(|_| FrameError::InvalidAxis)?;
                let pressure = f32::from(raw) / 65535.;
                self.pen.pressure = Some(pressure);
                if self.landing && !self.lifting && pressure > 0. && self.peak.is_none_or(|prior| pressure > prior) {
                    self.peak = Some(pressure);
                }
            }
            Change::Tilt(x, y) => self.pen.lean = Some(lean((x, y)).map_err(|_| FrameError::InvalidAxis)?),
            Change::Rotation(deg) => {
                self.pen.roll =
                    Some((checked(deg, 0., 360.).map_err(|_| FrameError::InvalidAxis)? as f32).to_radians());
            }
            Change::Frame(time) => return self.frame(input, hit, time),
            Change::ProximityOut if self.lifting && (self.landing || self.dirty) => {
                self.leaving = true;
                return Ok(Delivery::Empty);
            }
            Change::Removed | Change::ProximityOut => {
                self.retired = true;
                if self.lifting && matches!(event, Change::ProximityOut) {
                    return self.release(input, None);
                }
                return self
                    .active
                    .take()
                    .map(|c| input.cancel(c))
                    .transpose()
                    .map(|v| v.map_or(Delivery::Empty, Delivery::One))
                    .map_err(FrameError::Input);
            }
        }
        self.dirty = true;
        Ok(Delivery::Empty)
    }

    /// Construct only after matching ProximityIn to this window's surface.
    /// Cursor pucks and unrecognized tools cannot become pens.
    #[cfg(all(target_os = "linux", feature = "wayland-tablet"))]
    pub fn for_tool(
        epoch: Epoch,
        slot: ContactKey,
        kind: wayland_protocols::wp::tablet::zv2::client::zwp_tablet_tool_v2::Type,
    ) -> Result<Self, Reject> {
        use wayland_protocols::wp::tablet::zv2::client::zwp_tablet_tool_v2::Type;
        let eraser = match kind {
            Type::Pen | Type::Brush | Type::Pencil | Type::Airbrush => false,
            Type::Eraser => true,
            _ => return Err(Reject::Unidentified),
        };
        Ok(Self::new(epoch, slot, eraser))
    }

    /// Feed borrowed events for this verified tool from the Wayland dispatcher.
    /// Do not route the companion wl_pointer stream as a genuine mouse.
    #[cfg(all(target_os = "linux", feature = "wayland-tablet"))]
    pub fn protocol_event(
        &mut self,
        input: &mut NativeInput,
        hit: Hit,
        event: &wayland_protocols::wp::tablet::zv2::client::zwp_tablet_tool_v2::Event,
        map_time: impl FnOnce(u32) -> Option<Duration>,
    ) -> Result<Delivery, FrameError> {
        use wayland_protocols::wp::tablet::zv2::client::zwp_tablet_tool_v2::Event as E;
        let change = match *event {
            E::Motion { x, y } => Change::Motion(x, y),
            E::Pressure { pressure } => Change::Pressure(pressure),
            E::Tilt { tilt_x, tilt_y } => Change::Tilt(tilt_x, tilt_y),
            E::Rotation { degrees } => Change::Rotation(degrees),
            E::Down { .. } => Change::Down,
            E::Up => Change::Up,
            E::ProximityOut => Change::ProximityOut,
            // A new proximity or tool classification needs a fresh owner.
            E::Removed | E::ProximityIn { .. } | E::Type { .. } => Change::Removed,
            E::Frame { time } => Change::Frame(map_time(time)),
            _ => return Ok(Delivery::Empty),
        };
        self.change(input, hit, change)
    }
}

#[cfg(test)]
mod tests {
    use super::{Axis, InvalidAxis, Pen};

    #[test]
    fn xi2_validates_lone_tilt_even_on_a_pressureless_lift() {
        let pressure = Axis { value: 32768., min: 0., max: 65535. };
        let tilt = |value| Axis { value, min: -64., max: 63. };
        let step = 1. / 4_294_967_296.;
        for force in [None, Some(pressure)] {
            for x in [false, true] {
                let read = |v| Pen::xinput_channels(true, force, x.then_some(tilt(v)), (!x).then_some(tilt(v)));
                for v in [-64., 63.] {
                    let p = read(v).unwrap();
                    assert!(p.eraser && p.lean.is_none());
                    assert_eq!(p.pressure, force.map(|_| 32768. / 65535.));
                }
                assert_eq!(read(-64. - step), Err(InvalidAxis));
                assert_eq!(read(63. + step), Err(InvalidAxis));
            }
        }
    }

    #[test]
    fn xi2_raw_tilt_keeps_direction_on_both_sides_of_upright() {
        let center = Axis { min: 0., max: 1000., value: 500. };
        let raw = |value| Axis { value, ..center };
        // One unit in the fractional part of an XI2 32.32 valuator.
        let step = 1. / 4_294_967_296.;
        let above = raw(center.value - step);
        let below = raw(center.value + step);
        let pose = |y| Pen::xinput(true, None, Some((center, y))).unwrap().lean.unwrap();
        let up = pose(above);
        assert_eq!(up.orientation, 0.);
        assert!(up.tilt > 0.);
        assert_eq!(pose(below).orientation, std::f32::consts::PI);
        assert_eq!(pose(below).tilt, up.tilt);
        assert_eq!(pose(center).tilt, 0.);
        assert_eq!(raw(0.).degrees(), Ok(-60.));
        assert_eq!(raw(1000.).degrees(), Ok(60.));
        assert_eq!(raw(1001.).degrees(), Err(InvalidAxis));
    }

    #[test]
    fn wayland_measured_lift_requires_its_frame_time() {
        use super::{Change, Command, ContactKey, Delivery, FrameError, Hit, NativeInput, Route, WaylandTool};
        use crate::input_bridge::{Focus, Kind, Pressure};
        use crate::viewport::{Geometry, LogicalRect, TargetLimits};
        use std::time::Duration;

        for (eraser, kind) in [(false, Kind::Stylus), (true, Kind::StylusEraser)] {
            for leave in [false, true] {
                let mut input = NativeInput::new(Route::NativeOnly).unwrap();
                let geometry = Geometry::new(
                    LogicalRect { left: 0., top: 0., width: 64., height: 48. },
                    1.,
                    TargetLimits { max_edge: 256, max_bytes: 1 << 18 },
                )
                .unwrap();
                input.set_geometry(Some(geometry)).unwrap();
                input.set_focus(Focus::Canvas).unwrap();
                let slot = ContactKey { device: 7, contact: 1 };
                let mut tool = WaylandTool::new(input.epoch(), slot, eraser);
                let mut feed = |event| tool.change(&mut input, Hit::Canvas, event);
                let timed = |ms| Change::Frame(Some(Duration::from_millis(ms)));
                let press = [Change::Motion(5., 6.), Change::Down, Change::Pressure(32768)];
                for event in press {
                    assert_eq!(feed(event), Ok(Delivery::Empty));
                }
                let Ok(Delivery::One(Command::Down { id, kind: actual, .. })) = feed(timed(1)) else { panic!() };
                assert_eq!(actual, kind);

                // A mapped zero-pressure lift remains an actual final sample.
                assert_eq!(feed(Change::Pressure(0)), Ok(Delivery::Empty));
                assert_eq!(feed(Change::Up), Ok(Delivery::Empty));
                let Ok(Delivery::One(Command::Up { id: end, sample: Some(sample) })) = feed(timed(2)) else { panic!() };
                assert_eq!((end, sample.pressure, sample.time_ms), (id, Pressure::Measured(0.), 2.));

                for event in press {
                    assert_eq!(feed(event), Ok(Delivery::Empty));
                }
                let Ok(Delivery::One(Command::Down { id: next, .. })) = feed(timed(3)) else { panic!() };
                assert_ne!(next, id);
                let change = if eraser { Change::Motion(9., 10.) } else { Change::Pressure(0) };
                assert_eq!(feed(change), Ok(Delivery::Empty));
                assert_eq!(feed(Change::Up), Ok(Delivery::Empty));
                if leave {
                    assert_eq!(feed(Change::ProximityOut), Ok(Delivery::Empty));
                }
                assert_eq!(feed(Change::Frame(None)), Ok(Delivery::One(Command::CancelOne { id: next })));
                assert_eq!(feed(timed(4)), Err(FrameError::Retired));
                assert_eq!(input.count(), 0);
            }
        }
    }
}
