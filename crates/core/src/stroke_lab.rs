//! Detached conformance of the real ordinary StrokeBuilder. Original synthetic
//! samples, neutral app-level settings and seeded finalized dabs. No document
//! operations, user-input recording, predicted points or material custody.
use crate::ThumbnailImage;
use menrva_engine::{
    brush::Brush,
    geom::Vec2,
    input::{Pointer, Sample},
    stroke::{InputSettings, Stamp, StrokeBuilder},
};

pub const SEED: u32 = 0x4c41_4231;
const MAX_DABS: usize = 24_576;
pub const PREVIEW_SIZE: (u32, u32) = (1060, 324);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scenario {
    Uniform,
    Sparse,
    Pressure,
    Speed,
    Corner,
    Reverse,
    Tap,
    Hold,
    Tilt,
    UnknownTilt,
}
impl Scenario {
    pub const ALL: [Self; 10] = [
        Self::Uniform,
        Self::Sparse,
        Self::Pressure,
        Self::Speed,
        Self::Corner,
        Self::Reverse,
        Self::Tap,
        Self::Hold,
        Self::Tilt,
        Self::UnknownTilt,
    ];
    pub fn name(self) -> &'static str {
        match self {
            Self::Uniform => "Uniform line",
            Self::Sparse => "Sparse line",
            Self::Pressure => "Pressure ramp",
            Self::Speed => "Slow to fast",
            Self::Corner => "Right-angle turn",
            Self::Reverse => "Path reversal",
            Self::Tap => "Single tap",
            Self::Hold => "Stationary hold",
            Self::Tilt => "Known tilt sweep",
            Self::UnknownTilt => "Unknown tilt",
        }
    }
    pub fn description(self) -> &'static str {
        match self {
            Self::Uniform => "33 evenly timed samples over 180 canvas pixels.",
            Self::Sparse => "9 samples along the same line and total time as Uniform.",
            Self::Pressure => "Fixed pace; 0.15 to 1 to 0.15 pressure.",
            Self::Speed => "Same line and pressure; long early intervals, short late ones.",
            Self::Corner => "A horizontal path followed by a right-angle rise.",
            Self::Reverse => "The path doubles back at the same pressure.",
            Self::Tap => "One contact sample and immediate lift.",
            Self::Hold => "Multiple input samples at the same point, then lift.",
            Self::Tilt => "Known angle and orientation over the same line and time.",
            Self::UnknownTilt => "Same path/time/pressure as Known tilt; no lean or azimuth reported.",
        }
    }
    pub fn tilt_known(self) -> bool {
        self == Self::Tilt
    }
    pub(crate) fn samples(self) -> Vec<Sample> {
        let n = match self {
            Self::Sparse => 9,
            Self::Tap => 1,
            Self::Hold => 16,
            _ => 33,
        };
        let mut time = 0.0f64;
        (0..n)
            .map(|i| {
                let t = if n == 1 { 0.0 } else { i as f32 / (n - 1) as f32 };
                if i > 0 {
                    time += match self {
                        Self::Sparse => 48.0,
                        Self::Speed if i <= 16 => 32.0,
                        Self::Speed => 2.0,
                        Self::Hold => 24.0,
                        _ => 12.0,
                    };
                }
                let pressure = if self == Self::Pressure { 0.15 + 0.85 * (1.0 - (2.0 * t - 1.0).abs()) } else { 0.7 };
                let pos = match self {
                    Self::Tap | Self::Hold => Vec2::new(530.0, 162.0),
                    Self::Corner if i <= 16 => Vec2::new(440.0 + 180.0 * t, 202.0),
                    Self::Corner => Vec2::new(530.0, 202.0 - 180.0 * (t - 0.5)),
                    Self::Reverse => Vec2::new(440.0 + 180.0 * (1.0 - (2.0 * t - 1.0).abs()), 162.0),
                    _ => Vec2::new(440.0 + 180.0 * t, 162.0),
                };
                let mut sample = Sample::at(pos, pressure, time);
                if self.tilt_known() {
                    sample.tilt = 0.1 + 1.1 * t;
                    const WRAPPED_AZIMUTH: f32 = -314.0 / 100.0;
                    sample.azimuth = if t < 0.5 { 2.9 + 0.48 * t } else { WRAPPED_AZIMUTH + 0.48 * (t - 0.5) };
                    sample.roll = 0.5 * t;
                }
                sample
            })
            .collect()
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Dab {
    pub center: [f32; 2],
    pub radius: f32,
    pub alpha: f32,
    pub angle: f32,
    pub roundness: f32,
    pub transfer: f32,
    pub distance: f32,
    pub time_ms: f64,
}
impl From<&Stamp> for Dab {
    fn from(s: &Stamp) -> Self {
        Self {
            center: [s.center.x, s.center.y],
            radius: s.radius,
            alpha: s.alpha,
            angle: s.angle,
            roundness: s.roundness,
            transfer: s.transfer,
            distance: s.distance,
            time_ms: s.time_ms,
        }
    }
}
#[derive(Clone, Debug, PartialEq)]
pub struct Summary {
    pub samples: usize,
    pub duration_ms: f64,
    pub path_px: f32,
    pub dabs: usize,
    pub radius: Option<[f32; 2]>,
    pub alpha: Option<[f32; 2]>,
    pub clipped_bounds: usize,
}
pub struct Side {
    pub summary: Summary,
    pub dabs: Vec<Dab>,
    pub image: ThumbnailImage,
}
pub struct Report {
    pub name: String,
    pub scenario: Scenario,
    pub diameter: u8,
    pub seed: u32,
    pub same_final_stamps: bool,
    pub original: Side,
    pub current: Side,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    NoStudio,
    Unsupported,
    Busy,
    OutsideBounds,
    InvalidTrace,
    PreviewUnavailable,
}
impl Error {
    pub fn message(self) -> &'static str {
        match self {
            Self::NoStudio => "No current Studio brush.",
            Self::Unsupported => {
                "The first lab supports ordinary single native brushes, not plugin, dual or live material engines."
            }
            Self::Busy => "A conformance comparison is already running.",
            Self::OutsideBounds => "Completed geometry exceeds the bounded lab. Try a smaller nominal diameter.",
            Self::InvalidTrace => "The native brush returned non-finite or invalid dab geometry.",
            Self::PreviewUnavailable => "The native preview device could not render a complete comparison.",
        }
    }
}
pub(crate) struct Trace {
    pub stamps: Vec<Stamp>,
    pub summary: Summary,
}

fn span(stamps: &[Stamp], at: impl Fn(&Stamp) -> f32) -> Option<[f32; 2]> {
    let first = at(stamps.first()?);
    Some(stamps.iter().map(at).fold([first, first], |[lo, hi], v| [lo.min(v), hi.max(v)]))
}
pub(crate) fn admitted(brush: &Brush) -> bool {
    brush.engine.is_none() && brush.secondary.is_none()
}
pub(crate) fn trace(brush: Brush, scenario: Scenario, diameter: u8, seed: u32) -> Result<Trace, Error> {
    if !admitted(&brush) {
        return Err(Error::Unsupported);
    }
    if !(8..=96).contains(&diameter) {
        return Err(Error::OutsideBounds);
    }
    let samples = scenario.samples();
    let duration_ms = samples.last().map_or(0.0, |s| s.time_ms);
    let input = InputSettings { tilt_known: scenario.tilt_known(), ..InputSettings::default() };
    let mut builder = StrokeBuilder::with_seed(brush, f32::from(diameter), Pointer::Stylus, seed).with_input(input);
    if !scenario.tilt_known() {
        builder = builder.without_azimuth();
    }
    // No steady/exact_path/on_pad shortcuts. Preserve real native dynamics.
    for sample in samples.chunks(1) {
        builder.add_quietly(sample);
        if builder.stamp_count() > MAX_DABS {
            return Err(Error::OutsideBounds);
        }
    }
    let stamps = builder.finish();
    if stamps.len() > MAX_DABS || builder.length() > 800.0 {
        return Err(Error::OutsideBounds);
    }
    if !builder.length().is_finite() {
        return Err(Error::InvalidTrace);
    }
    for s in &stamps {
        if !s.center.is_finite()
            || !s.grain_offset.is_finite()
            || !s.time_ms.is_finite()
            || ![
                s.radius,
                s.alpha,
                s.angle,
                s.roundness,
                s.grain_turn,
                s.grain_press,
                s.grain_bleed,
                s.secondary,
                s.grain_depth,
                s.grain_size,
                s.gradation,
                s.taper,
                s.transfer,
                s.attack,
                s.distance,
                s.overlap,
                s.lightness,
                s.tint.hue,
            ]
            .iter()
            .chain(&s.wet)
            .chain(&s.threshold)
            .chain(&s.tint.saturation)
            .chain(&s.tint.brightness)
            .all(|v| v.is_finite())
            || s.radius < 0.0
        {
            return Err(Error::InvalidTrace);
        }
        if s.radius > 256.0 || s.center.x.abs() > 2048.0 || s.center.y.abs() > 2048.0 {
            return Err(Error::OutsideBounds);
        }
    }
    let clipped_bounds = stamps
        .iter()
        .filter(|s| {
            let b = s.bounds();
            b.x0 < 0 || b.y0 < 0 || b.x1 > PREVIEW_SIZE.0 as i32 || b.y1 > PREVIEW_SIZE.1 as i32
        })
        .count();
    let summary = Summary {
        samples: samples.len(),
        duration_ms,
        path_px: builder.length(),
        dabs: stamps.len(),
        radius: span(&stamps, |s| s.radius),
        alpha: span(&stamps, |s| s.alpha),
        clipped_bounds,
    };
    Ok(Trace { stamps, summary })
}
impl Trace {
    pub(crate) fn complete(self, image: ThumbnailImage) -> Side {
        Side { summary: self.summary, dabs: self.stamps.iter().map(Dab::from).collect(), image }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use menrva_engine::brush::Taper;
    fn plain() -> Brush {
        let mut b = Brush::round_pen();
        b.streamline = 0.0;
        b.pressure_smoothing = 0.0;
        b.pen_taper = Taper::NONE;
        b.shape.count = 1;
        b.pressure_size = 1.0;
        b
    }
    #[test]
    fn stroke_lab_actual_native_seeded_complete_traces_and_scenarios() {
        let b = plain();
        for scenario in Scenario::ALL {
            let a = trace(b.clone(), scenario, 32, SEED).unwrap();
            let z = trace(b.clone(), scenario, 32, SEED).unwrap();
            assert_eq!(a.stamps, z.stamps);
            assert_eq!(a.summary, z.summary);
            assert!(!a.stamps.is_empty());
            assert_eq!(a.summary.clipped_bounds, 0);
        }
        let a = trace(b.clone(), Scenario::Uniform, 32, SEED).unwrap();
        let sparse = trace(b.clone(), Scenario::Sparse, 32, SEED).unwrap();
        assert_eq!((a.summary.samples, sparse.summary.samples), (33, 9));
        assert_eq!(a.summary.duration_ms, sparse.summary.duration_ms);
        assert!((a.summary.path_px - sparse.summary.path_px).abs() < 1.0);
        let pressure = trace(b.clone(), Scenario::Pressure, 32, SEED).unwrap();
        let [lo, hi] = pressure.summary.radius.unwrap();
        assert!(hi > lo * 2.0, "actual pressure response {lo}..{hi}");
        assert!(trace(b.clone(), Scenario::Reverse, 32, SEED).unwrap().summary.path_px > a.summary.path_px * 1.5);
        assert_eq!(trace(b.clone(), Scenario::Tap, 32, SEED).unwrap().summary.dabs, 1);
        assert_eq!(trace(b.clone(), Scenario::Hold, 32, SEED).unwrap().summary.path_px, 0.0);
        let mut jitter = b.clone();
        jitter.shape.scatter = 1.0;
        jitter.shape.randomise = true;
        let a = trace(jitter.clone(), Scenario::Uniform, 32, SEED).unwrap();
        let z = trace(jitter, Scenario::Uniform, 32, SEED ^ 0x163).unwrap();
        assert_ne!(
            a.stamps.iter().map(|s| s.angle).collect::<Vec<_>>(),
            z.stamps.iter().map(|s| s.angle).collect::<Vec<_>>()
        );
        assert!(matches!(trace(b.clone(), Scenario::Tap, 0, SEED), Err(Error::OutsideBounds)));
        let mut dual = b.clone();
        dual.secondary = Some(Box::new(b));
        assert!(matches!(trace(dual, Scenario::Tap, 32, SEED), Err(Error::Unsupported)));
    }
    #[test]
    fn stroke_lab_actual_speed_and_missing_tilt_change_native_dab_response() {
        let mut b = plain();
        b.set_setting("speed_size", 1.0);
        let a = trace(b.clone(), Scenario::Uniform, 32, SEED).unwrap();
        let speed = trace(b.clone(), Scenario::Speed, 32, SEED).unwrap();
        assert_ne!(a.summary.duration_ms, speed.summary.duration_ms);
        assert_ne!(a.summary.radius, speed.summary.radius);
        b.set_setting("speed_size", 0.0);
        b.tilt.opacity = 0.8;
        b.tilt.angle = 1.0;
        let known = trace(b.clone(), Scenario::Tilt, 32, SEED).unwrap();
        let missing = trace(b, Scenario::UnknownTilt, 32, SEED).unwrap();
        assert_ne!(known.summary.alpha, missing.summary.alpha);
        assert_eq!(known.summary.samples, missing.summary.samples);
        assert_eq!(known.summary.duration_ms, missing.summary.duration_ms);
    }
}
