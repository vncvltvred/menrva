//! Contact admission and capture for a physical-pixel CanvasSession viewport.
//! Platform event collection, native tablet devices, and actual engine dispatch
//! are deliberately outside this standard-library-only module.

use crate::viewport::Geometry;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Mouse,
    Finger,
    Stylus,
    StylusEraser,
}

impl Kind {
    fn is_pen(self) -> bool {
        matches!(self, Self::Stylus | Self::StylusEraser)
    }
}

/// Platform adapters must qualify real device/contact identity and distinguish
/// driver-generated compatibility mouse events from real mouse events.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Native(Kind),
    CompatibilityMouse,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContactKey {
    pub device: u64,
    pub contact: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    Canvas,
    Interface,
    Inactive,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Canvas,
    Interface,
    FocusOnly,
}

/// The host stamps the capture epoch at event ingress; buffered old events
/// cannot be relabeled after changing geometry, focus, or session.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Epoch {
    owner: u64,
    generation: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ContactEvent {
    pub epoch: Epoch,
    pub key: ContactKey,
    pub source: Source,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lean {
    /// Radians from upright, 0..=pi/2.
    pub tilt: f32,
    /// Radians in the direction of the pen lean.
    pub orientation: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct NativeSample {
    pub x: f64,
    pub y: f64,
    pub time_ms: f64,
    pub pressure: Option<f32>,
    pub lean: Option<Lean>,
    pub roll: Option<f32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pressure {
    Measured(f32),
    /// The existing desktop mouse convention (1.0), not measured pressure.
    MouseConvention,
    /// The core ignores finger pressure. Keep absence explicit until dispatch.
    UnmeasuredFinger,
}

impl Pressure {
    pub fn core_value(self) -> f32 {
        match self {
            Self::Measured(pressure) => pressure,
            Self::MouseConvention | Self::UnmeasuredFinger => 1.0,
        }
    }
}

/// Still distinguishes physical observations from missing axes, despite the
/// shared PenSample requiring numeric fields. x/y are target window pixels.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub x: f32,
    pub y: f32,
    pub time_ms: f64,
    pub pressure: Pressure,
    pub lean: Option<Lean>,
    pub roll: Option<f32>,
}

/// Commands to dispatch in order through the existing CanvasSession touch
/// API; no second stroke or gesture model is implemented here.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Command {
    Down { id: u64, kind: Kind, sample: Sample, tilt_known: bool },
    Move { id: u64, sample: Sample },
    Up { id: u64, sample: Option<Sample> },
    CancelOne { id: u64 },
    CancelAll,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rejection {
    StaleEpoch,
    CompatibilityMouse,
    NotCanvas,
    NoGeometry,
    NoCapture,
    DuplicateContact,
    Capacity,
    InvalidSample,
    MissingPenPressure,
    HoverOnly,
    MissingKnownLean,
    KindChanged,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum EventResult {
    Dispatch(Command),
    Rejected(Rejection),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Exhausted;

#[derive(Clone, Copy, Debug, PartialEq)]
struct Contact {
    key: ContactKey,
    id: u64,
    kind: Kind,
    last_ms: f64,
    tilt_known: bool,
}

const MAX_CAPTURES: usize = 32;

/// One router per attached session/window, retained across session changes.
/// Contact IDs are never reused within it. Call invalidate_session() before
/// replacing the Arc session and dispatch its cancellation to the OLD session.
pub struct CaptureRouter {
    epoch: Epoch,
    next_id: u64,
    geometry: Option<Geometry>,
    focus: Focus,
    active: Vec<Contact>,
}

impl CaptureRouter {
    pub fn new() -> Result<Self, Exhausted> {
        static NEXT_OWNER: AtomicU64 = AtomicU64::new(1);
        let mut owner = NEXT_OWNER.load(Ordering::Relaxed);
        loop {
            let next = owner.checked_add(1).ok_or(Exhausted)?;
            match NEXT_OWNER.compare_exchange_weak(owner, next, Ordering::Relaxed, Ordering::Relaxed) {
                Ok(_) => break,
                Err(current) => owner = current,
            }
        }
        Ok(Self {
            epoch: Epoch { owner, generation: 0 },
            next_id: 0,
            geometry: None,
            focus: Focus::Inactive,
            active: Vec::new(),
        })
    }
    pub fn epoch(&self) -> Epoch {
        self.epoch
    }

    pub fn count(&self) -> usize {
        self.active.len()
    }

    /// Changes are transactional even at counter exhaustion. The host must
    /// dispatch cancellation before changing the actual session or viewport.
    fn invalidate(&mut self) -> Result<Option<Command>, Exhausted> {
        self.epoch.generation = self.epoch.generation.checked_add(1).ok_or(Exhausted)?;
        let had_contacts = !self.active.is_empty();
        self.active.clear();
        Ok(had_contacts.then_some(Command::CancelAll))
    }

    pub fn invalidate_session(&mut self) -> Result<Option<Command>, Exhausted> {
        let cancellation = self.invalidate()?;
        // The replacement session has not accepted geometry or focus yet.
        self.geometry = None;
        self.focus = Focus::Inactive;
        Ok(cancellation)
    }

    /// Geometry changes end old capture instead of remapping an active stroke
    /// through a new DPI/rectangle. Host flushes already-admitted old events first.
    pub fn set_geometry(&mut self, geometry: Option<Geometry>) -> Result<Option<Command>, Exhausted> {
        if self.geometry == geometry {
            return Ok(None);
        }
        let cancellation = self.invalidate()?;
        self.geometry = geometry;
        Ok(cancellation)
    }

    /// Only canvas focus can initiate a contact. A move/up keeps the admitted
    /// capture even over panels; an explicit focus transfer/loss cancels it.
    pub fn set_focus(&mut self, focus: Focus) -> Result<Option<Command>, Exhausted> {
        if self.focus == focus {
            return Ok(None);
        }
        let cancellation = self.invalidate()?;
        self.focus = focus;
        Ok(cancellation)
    }

    fn kind(&self, event: ContactEvent) -> Result<Kind, Rejection> {
        if event.epoch != self.epoch {
            return Err(Rejection::StaleEpoch);
        }
        match event.source {
            Source::CompatibilityMouse => Err(Rejection::CompatibilityMouse),
            Source::Native(kind) => Ok(kind),
        }
    }

    fn sample(&self, kind: Kind, input: NativeSample, new: bool) -> Result<Sample, Rejection> {
        let geometry = self.geometry.ok_or(Rejection::NoGeometry)?;
        if !input.time_ms.is_finite() || input.time_ms < 0.0 {
            return Err(Rejection::InvalidSample);
        }
        let at = if new { geometry.hit(input.x, input.y) } else { geometry.captured(input.x, input.y) };
        let (x, y) = at.ok_or(Rejection::InvalidSample)?;
        let (lean, roll) = if kind.is_pen() {
            if input.lean.is_some_and(|l| {
                !l.tilt.is_finite()
                    || !(0.0..=std::f32::consts::FRAC_PI_2).contains(&l.tilt)
                    || !l.orientation.is_finite()
            }) || input.roll.is_some_and(|roll| !roll.is_finite())
            {
                return Err(Rejection::InvalidSample);
            }
            (input.lean, input.roll)
        } else {
            (None, None)
        };
        let measured = |pressure: f32| {
            (pressure.is_finite() && (0.0..=1.0).contains(&pressure))
                .then_some(Pressure::Measured(pressure))
                .ok_or(Rejection::InvalidSample)
        };
        let pressure = match kind {
            Kind::Mouse => Pressure::MouseConvention,
            Kind::Finger => input.pressure.map(measured).transpose()?.unwrap_or(Pressure::UnmeasuredFinger),
            Kind::Stylus | Kind::StylusEraser => {
                let p = input.pressure.ok_or(Rejection::MissingPenPressure)?;
                let pressure = measured(p)?;
                if new && p == 0.0 {
                    // Core may synthesize full pressure after an unpressed
                    // pen landing. Await an actually pressed hardware sample.
                    return Err(Rejection::HoverOnly);
                }
                pressure
            }
        };
        Ok(Sample { x, y, time_ms: input.time_ms, pressure, lean, roll })
    }

    /// Called for an actual primary mouse press or native physical contact.
    /// The caller has already applied the window's hit and focus policy.
    pub fn down(&mut self, event: ContactEvent, hit: Hit, input: NativeSample) -> EventResult {
        let kind = match self.kind(event) {
            Ok(kind) => kind,
            Err(reason) => return EventResult::Rejected(reason),
        };
        if self.focus != Focus::Canvas || hit != Hit::Canvas {
            return EventResult::Rejected(Rejection::NotCanvas);
        }
        if self.active.iter().any(|contact| contact.key == event.key) {
            return EventResult::Rejected(Rejection::DuplicateContact);
        }
        if self.active.len() >= MAX_CAPTURES {
            return EventResult::Rejected(Rejection::Capacity);
        }
        let sample = match self.sample(kind, input, true) {
            Ok(sample) => sample,
            Err(reason) => return EventResult::Rejected(reason),
        };
        let Some(id) = self.next_id.checked_add(1) else { return EventResult::Rejected(Rejection::Capacity) };
        self.next_id = id;
        let tilt_known = kind.is_pen() && sample.lean.is_some();
        self.active.push(Contact { key: event.key, id, kind, last_ms: sample.time_ms, tilt_known });
        EventResult::Dispatch(Command::Down { id, kind, sample, tilt_known })
    }

    fn locate(&self, event: ContactEvent) -> Result<(usize, Contact), Rejection> {
        let kind = self.kind(event)?;
        let (index, contact) = self
            .active
            .iter()
            .copied()
            .enumerate()
            .find(|(_, contact)| contact.key == event.key)
            .ok_or(Rejection::NoCapture)?;
        if contact.kind != kind {
            return Err(Rejection::KindChanged);
        }
        Ok((index, contact))
    }

    fn mapped_move(&self, event: ContactEvent, input: NativeSample) -> Result<(usize, Contact, Sample), Rejection> {
        let (index, contact) = self.locate(event)?;
        let sample = self.sample(contact.kind, input, false)?;
        if sample.time_ms < contact.last_ms {
            return Err(Rejection::InvalidSample);
        }
        if contact.tilt_known && sample.lean.is_none() {
            // Do not invent neutral tilt for a formerly measured-axis stroke.
            return Err(Rejection::MissingKnownLean);
        }
        Ok((index, contact, sample))
    }

    pub fn moved(&mut self, event: ContactEvent, input: NativeSample) -> EventResult {
        let (index, contact, sample) = match self.mapped_move(event, input) {
            Ok(mapped) => mapped,
            Err(reason) => return EventResult::Rejected(reason),
        };
        let Some(active) = self.active.get_mut(index) else {
            return EventResult::Rejected(Rejection::NoCapture);
        };
        active.last_ms = sample.time_ms;
        EventResult::Dispatch(Command::Move { id: contact.id, sample })
    }

    /// Admit one simultaneous native movement report across multiple contacts
    /// atomically, without applying one finger's move before the others.
    /// Dispatch the returned pairs in a single CanvasSession::touch_moves
    /// call, not one touch_move per pair. Ordered historical reports may be
    /// admitted sequentially by the caller; never discard coalesced points.
    pub fn move_together(&mut self, inputs: &[(ContactEvent, NativeSample)]) -> Result<Vec<(u64, Sample)>, Rejection> {
        if inputs.is_empty() || inputs.len() > MAX_CAPTURES {
            return Err(Rejection::Capacity);
        }
        let mut pending = Vec::with_capacity(inputs.len());
        for &(event, input) in inputs {
            let mapped = self.mapped_move(event, input)?;
            if pending.iter().any(|(index, _, _)| *index == mapped.0) {
                return Err(Rejection::DuplicateContact);
            }
            pending.push(mapped);
        }
        // The active indices came from this unchanged router; complete the
        // timestamp updates only after every sample was admitted.
        let mut result = Vec::with_capacity(pending.len());
        for (index, contact, sample) in pending {
            if let Some(active) = self.active.get_mut(index) {
                active.last_ms = sample.time_ms;
                result.push((contact.id, sample));
            }
        }
        Ok(result)
    }

    /// A native release can lack a final sampled point. Keep the end event
    /// without fabricating another pressure/coordinate (touch_up with no
    /// samples). A present but malformed/out-of-order sample cancels instead.
    pub fn up(&mut self, event: ContactEvent, input: Option<NativeSample>) -> EventResult {
        let (index, contact) = match self.locate(event) {
            Ok(found) => found,
            Err(Rejection::KindChanged) => return self.cancel(event),
            Err(reason) => return EventResult::Rejected(reason),
        };
        self.active.remove(index);
        if let Some(input) = input {
            match self.sample(contact.kind, input, false) {
                Ok(sample) if sample.time_ms >= contact.last_ms && (!contact.tilt_known || sample.lean.is_some()) => {
                    EventResult::Dispatch(Command::Up { id: contact.id, sample: Some(sample) })
                }
                // A proved release with absent pressure ends the last known
                // point; no extra sample is made. Invalid time/axes/position
                // or missing previously known tilt cancels the contact.
                Err(Rejection::MissingPenPressure)
                    if input.time_ms.is_finite()
                        && input.time_ms >= contact.last_ms
                        && self.geometry.and_then(|g| g.captured(input.x, input.y)).is_some() =>
                {
                    EventResult::Dispatch(Command::Up { id: contact.id, sample: None })
                }
                _ => EventResult::Dispatch(Command::CancelOne { id: contact.id }),
            }
        } else {
            EventResult::Dispatch(Command::Up { id: contact.id, sample: None })
        }
    }

    /// A genuine native cancellation terminates the identity even if the
    /// hardware now classifies it as an eraser or a pen of another kind.
    pub fn cancel(&mut self, event: ContactEvent) -> EventResult {
        if let Err(reason) = self.kind(event) {
            return EventResult::Rejected(reason);
        }
        let Some(index) = self.active.iter().position(|contact| contact.key == event.key) else {
            return EventResult::Rejected(Rejection::NoCapture);
        };
        let contact = self.active.remove(index);
        EventResult::Dispatch(Command::CancelOne { id: contact.id })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::viewport::{LogicalRect, TargetLimits};

    type Check<T = ()> = Result<T, String>;

    fn detail(error: impl std::fmt::Debug) -> String {
        format!("{error:?}")
    }

    fn geometry(scale: f64) -> Check<Geometry> {
        Geometry::new(
            LogicalRect { left: 100.0, top: 50.0, width: 200.0, height: 100.0 },
            scale,
            TargetLimits { max_edge: 1024, max_bytes: 4 * 1024 * 1024 },
        )
        .map_err(detail)
    }

    fn router() -> Check<CaptureRouter> {
        let mut r = CaptureRouter::new().map_err(detail)?;
        assert_eq!(r.set_geometry(Some(geometry(1.5)?)), Ok(None));
        assert_eq!(r.set_focus(Focus::Canvas), Ok(None));
        Ok(r)
    }

    fn event(router: &CaptureRouter, kind: Kind, contact: u64) -> ContactEvent {
        ContactEvent { epoch: router.epoch(), key: ContactKey { device: 1, contact }, source: Source::Native(kind) }
    }

    fn pen() -> NativeSample {
        NativeSample {
            x: 120.0,
            y: 70.0,
            time_ms: 5.0,
            pressure: Some(0.37),
            lean: Some(Lean { tilt: 0.6, orientation: -0.7 }),
            roll: Some(0.3),
        }
    }

    #[test]
    fn measured_pen_axes_and_pressure_survive_pixel_mapping() -> Check {
        let mut r = router()?;
        let event = event(&r, Kind::StylusEraser, 1);
        let input = pen();
        let EventResult::Dispatch(Command::Down { id, kind, sample, tilt_known }) = r.down(event, Hit::Canvas, input)
        else {
            return Err("expected an eraser down".into());
        };
        assert_eq!(kind, Kind::StylusEraser);
        assert!(tilt_known);
        assert_eq!((sample.x, sample.y), (30.0, 30.0));
        assert_eq!(sample.pressure, Pressure::Measured(0.37));
        assert_eq!(sample.lean, input.lean);
        assert_eq!(sample.roll, input.roll);
        assert_eq!(sample.time_ms, 5.0);
        let EventResult::Dispatch(Command::Move { id: moved, sample }) =
            r.moved(event, NativeSample { x: 310.0, y: 151.0, time_ms: 6.5, pressure: Some(0.0), ..input })
        else {
            return Err("expected captured move outside bounds".into());
        };
        assert_eq!(moved, id);
        assert_eq!((sample.x, sample.y), (315.0, 151.5));
        assert_eq!(sample.pressure, Pressure::Measured(0.0));
        assert!(matches!(r.up(event, None), EventResult::Dispatch(Command::Up { sample: None, .. })));
        assert_eq!(r.count(), 0);
        Ok(())
    }

    #[test]
    fn unknown_pen_pressure_and_hover_do_not_create_mouse_strokes() -> Check {
        let mut r = router()?;
        let event = event(&r, Kind::Stylus, 1);
        assert_eq!(
            r.down(event, Hit::Canvas, NativeSample { pressure: None, ..pen() }),
            EventResult::Rejected(Rejection::MissingPenPressure),
        );
        assert_eq!(
            r.down(event, Hit::Canvas, NativeSample { pressure: Some(0.0), ..pen() }),
            EventResult::Rejected(Rejection::HoverOnly),
        );
        assert_eq!(r.count(), 0);
        let EventResult::Dispatch(Command::Down { tilt_known, sample, .. }) =
            r.down(event, Hit::Canvas, NativeSample { lean: None, roll: None, ..pen() })
        else {
            return Err("expected measured pressure without optional axes".into());
        };
        assert!(!tilt_known);
        assert!(sample.lean.is_none() && sample.roll.is_none());
        assert!(matches!(
            r.moved(event, NativeSample { pressure: None, ..pen() }),
            EventResult::Rejected(Rejection::MissingPenPressure)
        ));
        assert_eq!(r.count(), 1);
        assert!(matches!(
            r.up(event, Some(NativeSample { pressure: None, time_ms: 8.0, ..pen() })),
            EventResult::Dispatch(Command::Up { sample: None, .. })
        ));
        Ok(())
    }

    #[test]
    fn compatibility_mouse_and_focus_only_click_are_never_admitted() -> Check {
        let mut r = router()?;
        let mouse = event(&r, Kind::Mouse, 1);
        let compatibility = ContactEvent { source: Source::CompatibilityMouse, ..mouse };
        assert_eq!(r.down(compatibility, Hit::Canvas, pen()), EventResult::Rejected(Rejection::CompatibilityMouse));
        assert_eq!(r.down(mouse, Hit::FocusOnly, pen()), EventResult::Rejected(Rejection::NotCanvas));
        assert_eq!(r.down(mouse, Hit::Interface, pen()), EventResult::Rejected(Rejection::NotCanvas));
        let EventResult::Dispatch(Command::Down { sample, kind, tilt_known, .. }) = r.down(mouse, Hit::Canvas, pen())
        else {
            return Err("expected a genuine mouse".into());
        };
        assert_eq!(kind, Kind::Mouse);
        assert_eq!(sample.pressure, Pressure::MouseConvention);
        assert_eq!(sample.pressure.core_value(), 1.0);
        assert!(sample.lean.is_none() && sample.roll.is_none() && !tilt_known);
        assert_eq!(r.up(compatibility, None), EventResult::Rejected(Rejection::CompatibilityMouse));
        assert_eq!(r.count(), 1);
        Ok(())
    }

    #[test]
    fn invalid_and_reordered_samples_never_make_a_new_dab() -> Check {
        let mut r = router()?;
        let p = event(&r, Kind::Stylus, 1);
        assert!(matches!(r.down(p, Hit::Canvas, pen()), EventResult::Dispatch(Command::Down { .. })));
        for invalid in [
            NativeSample { pressure: Some(f32::NAN), ..pen() },
            NativeSample { pressure: Some(1.1), ..pen() },
            NativeSample { x: f64::NAN, ..pen() },
            NativeSample { time_ms: f64::INFINITY, ..pen() },
            NativeSample { time_ms: 4.0, ..pen() },
            NativeSample { roll: Some(f32::NAN), ..pen() },
        ] {
            assert_eq!(r.moved(p, invalid), EventResult::Rejected(Rejection::InvalidSample));
        }
        assert_eq!(
            r.moved(p, NativeSample { lean: None, ..pen() }),
            EventResult::Rejected(Rejection::MissingKnownLean)
        );
        assert!(matches!(
            r.up(p, Some(NativeSample { time_ms: 4.0, ..pen() })),
            EventResult::Dispatch(Command::CancelOne { .. })
        ));
        assert_eq!(r.count(), 0);
        Ok(())
    }

    #[test]
    fn focus_resize_and_session_epochs_cancel_before_reuse() -> Check {
        let mut r = router()?;
        let old = event(&r, Kind::Mouse, 1);
        assert!(matches!(r.down(old, Hit::Canvas, pen()), EventResult::Dispatch(Command::Down { .. })));
        assert_eq!(r.set_focus(Focus::Interface), Ok(Some(Command::CancelAll)));
        assert_eq!(r.count(), 0);
        assert_eq!(r.up(old, None), EventResult::Rejected(Rejection::StaleEpoch));
        assert_eq!(r.set_focus(Focus::Canvas), Ok(None));
        let next = event(&r, Kind::Mouse, 1);
        assert!(matches!(r.down(next, Hit::Canvas, pen()), EventResult::Dispatch(Command::Down { .. })));
        assert_eq!(r.set_geometry(Some(geometry(2.0)?)), Ok(Some(Command::CancelAll)));
        assert_eq!(r.moved(next, pen()), EventResult::Rejected(Rejection::StaleEpoch));
        let third = event(&r, Kind::Mouse, 1);
        assert!(matches!(r.down(third, Hit::Canvas, pen()), EventResult::Dispatch(Command::Down { .. })));
        assert_eq!(r.invalidate_session(), Ok(Some(Command::CancelAll)));
        assert_eq!(r.up(third, None), EventResult::Rejected(Rejection::StaleEpoch));
        let fresh = event(&r, Kind::Mouse, 1);
        assert_eq!(r.down(fresh, Hit::Canvas, pen()), EventResult::Rejected(Rejection::NotCanvas));
        assert_eq!(r.set_focus(Focus::Canvas), Ok(None));
        let fresh = event(&r, Kind::Mouse, 1);
        assert_eq!(r.down(fresh, Hit::Canvas, pen()), EventResult::Rejected(Rejection::NoGeometry));
        assert_eq!(r.count(), 0);
        Ok(())
    }

    #[test]
    fn touch_contacts_are_distinct_cancellable_and_bounded() -> Check {
        let mut r = router()?;
        let a = event(&r, Kind::Finger, 1);
        let mut b = a;
        b.key.device = 2;
        let no_force = NativeSample { pressure: None, ..pen() };
        let EventResult::Dispatch(Command::Down { id: id_a, sample, .. }) = r.down(a, Hit::Canvas, no_force) else {
            return Err("finger contact missing".into());
        };
        assert_eq!(sample.pressure, Pressure::UnmeasuredFinger);
        let EventResult::Dispatch(Command::Down { id: id_b, .. }) = r.down(b, Hit::Canvas, no_force) else {
            return Err("second device contact missing".into());
        };
        assert_ne!(id_a, id_b);
        assert_eq!(r.down(a, Hit::Canvas, no_force), EventResult::Rejected(Rejection::DuplicateContact));
        assert_eq!(r.cancel(a), EventResult::Dispatch(Command::CancelOne { id: id_a }));
        assert_eq!(r.count(), 1);
        for i in 2..=MAX_CAPTURES as u64 {
            let p = event(&r, Kind::Finger, i);
            assert!(matches!(r.down(p, Hit::Canvas, no_force), EventResult::Dispatch(Command::Down { .. })));
        }
        assert_eq!(r.count(), MAX_CAPTURES);
        let excess = event(&r, Kind::Finger, 99);
        assert_eq!(r.down(excess, Hit::Canvas, no_force), EventResult::Rejected(Rejection::Capacity));
        Ok(())
    }

    #[test]
    fn simultaneous_move_rejects_bad_group_atomically_and_preserves_order() -> Check {
        let mut r = router()?;
        let e1 = event(&r, Kind::Finger, 11);
        let e2 = event(&r, Kind::Finger, 12);
        let EventResult::Dispatch(Command::Down { id: a, .. }) = r.down(e1, Hit::Canvas, pen()) else {
            return Err("finger missing".into());
        };
        let EventResult::Dispatch(Command::Down { id: b, .. }) = r.down(e2, Hit::Canvas, pen()) else {
            return Err("finger missing".into());
        };
        let newer = NativeSample { time_ms: 8.0, ..pen() };
        let invalid = NativeSample { time_ms: 2.0, ..pen() };
        assert_eq!(r.move_together(&[(e1, newer), (e2, invalid)]), Err(Rejection::InvalidSample));
        let earlier = NativeSample { time_ms: 7.0, ..pen() };
        let moved = r.move_together(&[(e2, earlier), (e1, earlier)]).map_err(detail)?;
        assert_eq!(moved.iter().map(|(id, _)| *id).collect::<Vec<_>>(), [b, a]);
        assert_eq!(r.move_together(&[(e1, newer), (e1, newer)]), Err(Rejection::DuplicateContact));
        Ok(())
    }

    #[test]
    fn another_window_epoch_cannot_terminate_capture() -> Check {
        let mut a = router()?;
        let b = router()?;
        let old = event(&a, Kind::Mouse, 1);
        assert!(matches!(a.down(old, Hit::Canvas, pen()), EventResult::Dispatch(Command::Down { .. })));
        let foreign = event(&b, Kind::Mouse, 1);
        assert_eq!(a.up(foreign, None), EventResult::Rejected(Rejection::StaleEpoch));
        assert_eq!(a.count(), 1);
        Ok(())
    }

    #[test]
    fn changed_kind_release_cancels_without_retyping_stroke() -> Check {
        let mut r = router()?;
        let p = event(&r, Kind::Stylus, 1);
        let EventResult::Dispatch(Command::Down { id, .. }) = r.down(p, Hit::Canvas, pen()) else {
            return Err("pen contact missing".into());
        };
        let flipped = ContactEvent { source: Source::Native(Kind::StylusEraser), ..p };
        assert_eq!(r.moved(flipped, pen()), EventResult::Rejected(Rejection::KindChanged));
        assert_eq!(r.up(flipped, Some(pen())), EventResult::Dispatch(Command::CancelOne { id }));
        assert_eq!(r.count(), 0);
        Ok(())
    }
}
