//! Explicit virtual contact from the native original Paper tile. Not
//! absorption, porosity, a pigment lookup or an optical color transform.
use crate::oil_transport::ONE;
use crate::oil_transport_planes::{Error, RasterContact, Rect, Tip};
use menrva_gpu::CanvasPaper;
const SIDE: usize = 256;

pub(crate) struct PaperContact {
    paper: CanvasPaper,
    mips: Vec<Vec<u8>>,
    level: f64,
    /// Original source peak, only present for the explicitly admitted reach mode.
    /// No extra tile or per-pixel state; the original mip pyramid remains authoritative.
    reach_peak: Option<f64>,
}
impl PaperContact {
    pub(crate) fn valid(p: &CanvasPaper) -> bool {
        p.tile.len() == SIDE * SIDE
            && p.scale.is_finite()
            && (0.25..=16.).contains(&p.scale)
            && [p.strength, p.tooth].into_iter().all(|x| x.is_finite() && (0.0..=1.).contains(&x))
    }
    pub(crate) fn new(p: &CanvasPaper) -> Option<Self> {
        if !Self::valid(p) {
            return None;
        }
        let mut mips = vec![p.tile.clone()];
        let mut n = SIDE;
        while n > 1 {
            let prev = mips.last()?;
            let mut down = Vec::with_capacity(n * n / 4);
            for y in (0..n).step_by(2) {
                for x in (0..n).step_by(2) {
                    let i = y * n + x;
                    let mut sum = 0u32;
                    for j in [i, i + 1, i + n, i + n + 1] {
                        sum += u32::from(*prev.get(j)?);
                    }
                    down.push(((sum + 2) / 4) as u8);
                }
            }
            mips.push(down);
            n /= 2;
        }
        let level = (1. / f64::from(p.scale)).log2().max(0.).min(8.);
        Some(Self { paper: p.clone(), mips, level, reach_peak: None })
    }
    pub(crate) fn with_pressure_reach(mut self, enabled: bool) -> Self {
        // The original tile was admitted at exactly 256² bytes. Only the new mode
        // scans its peak; disabled/static contact never does this extra work.
        self.reach_peak = enabled.then(|| f64::from(self.paper.tile.iter().copied().fold(0, u8::max)) / 255.);
        self
    }
    /// The exact frozen source must still be current at the commit boundary.
    pub(crate) fn matches(&self, p: Option<&CanvasPaper>) -> bool {
        p == Some(&self.paper)
    }
    fn sample(&self, level: usize, uv: [f64; 2]) -> f64 {
        let n = SIDE >> level;
        let [x, y] = uv.map(|u| u * n as f64 - 0.5);
        let [ix, iy] = [x.floor() as i64, y.floor() as i64];
        let [fx, fy] = [x - x.floor(), y - y.floor()];
        let at = |i: i64, j: i64| {
            let index = j.rem_euclid(n as i64) as usize * n + i.rem_euclid(n as i64) as usize;
            f64::from(self.mips.get(level).and_then(|m| m.get(index)).copied().unwrap_or(0)) / 255.
        };
        let lo = at(ix, iy) * (1. - fx) + at(ix + 1, iy) * fx;
        let hi = at(ix, iy + 1) * (1. - fx) + at(ix + 1, iy + 1) * fx;
        lo * (1. - fy) + hi * fy
    }
    #[inline]
    fn height(&self, x: u32, y: u32) -> f64 {
        let scale = f64::from(self.paper.scale) * SIDE as f64;
        let uv = [(f64::from(x) + 0.5) / scale, (f64::from(y) + 0.5) / scale];
        let a = self.level.floor() as usize;
        let b = (a + 1).min(8);
        let t = self.level - a as f64;
        self.sample(a, uv) * (1. - t) + self.sample(b, uv) * t
    }
    pub(crate) fn gate(&self, x: u32, y: u32) -> u16 {
        let strength = f64::from(self.paper.strength);
        if strength == 0. {
            return ONE;
        }
        let h = self.height(x, y);
        let soft = 1. - strength * (1. - h);
        let u = ((h - (strength - 0.08)) / 0.08).clamp(0., 1.);
        let sharp = u * u * (3. - 2. * u);
        let tooth = f64::from(self.paper.tooth);
        ((soft * (1. - tooth) + sharp * tooth) * f64::from(ONE)).round().clamp(0., f64::from(ONE)) as u16
    }
    /// Load increases permitted reach below the *original paper peak*. This is a
    /// dimensionless contact threshold, not force in Newtons, depth in microns,
    /// absorption or a solver of wet material indentation. The legacy soft grain
    /// remains exactly the same; only the tooth branch has a different threshold.
    fn reach_gate(&self, x: u32, y: u32, peak: f64, load: f64) -> u16 {
        let strength = f64::from(self.paper.strength);
        let tooth = f64::from(self.paper.tooth);
        if strength == 0. || tooth == 0. {
            return self.gate(x, y);
        }
        let h = self.height(x, y);
        let soft = 1. - strength * (1. - h);
        let drop = (peak - h).clamp(0., 1.);
        let reach = (1. - strength) + strength * load;
        // Same authored 0.08 transition width as the static tooth.
        let u = ((reach - drop + 0.08) / 0.08).clamp(0., 1.);
        let sharp = u * u * (3. - 2. * u);
        ((soft * (1. - tooth) + sharp * tooth) * f64::from(ONE)).round().clamp(0., f64::from(ONE)) as u16
    }
    fn load_for_tip(tip: Tip<'_>) -> Result<f64, Error> {
        tip.normal_load().filter(|v| v.is_finite() && (0.0..=1.0).contains(v)).ok_or(Error::Contact)
    }
    #[cfg(test)]
    pub(crate) fn gate_for_tip(&self, x: u32, y: u32, tip: Tip<'_>) -> Result<u16, Error> {
        Ok(match self.reach_peak {
            Some(peak) => self.reach_gate(x, y, peak, Self::load_for_tip(tip)?),
            None => self.gate(x, y),
        })
    }
    pub(crate) fn apply(&self, rect: Rect, contact: &mut RasterContact) -> Result<(), Error> {
        contact.modulate_touch(rect, |x, y| self.gate(x, y))
    }
    pub(crate) fn apply_for_tip(&self, rect: Rect, contact: &mut RasterContact, tip: Tip<'_>) -> Result<(), Error> {
        let Some(peak) = self.reach_peak else { return self.apply(rect, contact) };
        // Validate the actual settled footprint's load before touching the raster.
        // It is independent of alpha/opacity (already applied by raster_contact).
        let load = Self::load_for_tip(tip)?;
        contact.modulate_touch(rect, |x, y| self.reach_gate(x, y, peak, load))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use crate::oil_transport::Motion;
    use crate::oil_transport_planes::{self as p, Dab, Extent, Tip};
    fn paper(tile: Vec<u8>, scale: f32, strength: f32, tooth: f32) -> CanvasPaper {
        CanvasPaper { tile, scale, strength, tooth, depth: 0., colour: None }
    }
    /// Real settled analytic brush footprints, with an admitted load separate from alpha.
    fn footprint(pressure: f64) -> menrva_engine::oil_bristle_continuous::Footprint {
        use menrva_engine::{
            oil_bristle::{BrushContact, Layout, Parameters, Pose},
            oil_bristle_continuous::ContinuousBrush,
        };
        let mut brush = BrushContact::new(Parameters { layout: Layout::Flat, ..Parameters::default() }).unwrap();
        let pose = Pose {
            position: [128., 80.],
            radius_px: 10.,
            pressure,
            tilt: 0.55,
            azimuth: 0.3,
            ferrule_angle: 0.18,
            time_ms: 0.,
            break_before: false,
        };
        ContinuousBrush::default().advance(brush.advance(pose).unwrap()).unwrap()
    }
    #[test]
    fn pressure_paper_reach_gate_is_monotone_bounded_and_not_an_extra_opacity() {
        // A broad original middle-height plateau, separated from the true peak and hollow.
        let tile = (0..SIDE * SIDE)
            .map(|i| match i % SIDE {
                0..=47 => 0,
                48..=207 => 128,
                _ => 255,
            })
            .collect::<Vec<_>>();
        let src = paper(tile.clone(), 1., 1., 1.);
        let old = PaperContact::new(&src).unwrap();
        let reach = PaperContact::new(&src).unwrap().with_pressure_reach(true);
        assert!(reach.matches(Some(&src)));
        let low = footprint(0.2);
        let high = footprint(0.9);
        let zero = footprint(0.);
        let low = Tip::continuous(&low);
        let high = Tip::continuous(&high);
        let zero = Tip::continuous(&zero);
        assert_eq!((low.normal_load(), high.normal_load(), zero.normal_load()), (Some(0.2), Some(0.9), Some(0.)));
        assert_eq!(old.gate(128, 80), 0);
        assert_eq!((reach.gate_for_tip(128, 80, low), reach.gate_for_tip(128, 80, high)), (Ok(0), Ok(ONE)));
        assert_eq!(reach.gate_for_tip(235, 80, low), Ok(ONE));
        assert_eq!(reach.gate_for_tip(128 + 256, 80 + 256, high), Ok(ONE));
        for x in 0..256 {
            let mut previous = 0;
            for step in 0..=100 {
                let q = reach.reach_gate(x, 80, reach.reach_peak.unwrap(), f64::from(step) / 100.);
                assert!(q >= previous && q <= ONE);
                previous = q;
            }
        }

        // Actual analytic raster alpha=.5, opacity=.5; full eligibility must give
        // precisely the same native touch bytes, never scale by .9 a second time.
        let e = Extent::new(256, 256).unwrap();
        let d = Dab {
            center: [128., 80.],
            radius: 25.,
            roundness: 1.,
            angle: 0.,
            alpha: 0.5,
            opacity: 0.5,
            flip: [false; 2],
        };
        let r = p::dab_roi(e, d).unwrap().unwrap();
        let mask = vec![true; r.pixels()];
        let raster = |tip| p::raster_contact(e, r, d, tip, &mask, Motion::default()).unwrap();
        let lo = raster(low);
        let mut inhibited = lo.clone();
        assert!(lo.touch().iter().any(|&v| v > 0));
        reach.apply_for_tip(r, &mut inhibited, low).unwrap();
        assert!(inhibited.touch().iter().all(|&v| v == 0));
        assert_eq!(inhibited.writable(), lo.writable());
        let hi = raster(high);
        let mut engaged = hi.clone();
        assert!(hi.touch().iter().any(|&v| v > 0));
        reach.apply_for_tip(r, &mut engaged, high).unwrap();
        assert_eq!(engaged, hi);
        let mut none = raster(zero);
        reach.apply_for_tip(r, &mut none, zero).unwrap();
        assert!(none.touch().iter().all(|&v| v == 0));

        // Flat support contacts equally at both loads; tooth=0/strength=0 retain
        // the exact preceding grain arithmetic for all coordinates.
        let flat = PaperContact::new(&paper(vec![128; SIDE * SIDE], 1., 1., 1.)).unwrap().with_pressure_reach(true);
        assert_eq!((flat.gate_for_tip(128, 80, low), flat.gate_for_tip(128, 80, high)), (Ok(ONE), Ok(ONE)));
        for (strength, tooth) in [(1., 0.), (0., 1.)] {
            let src = paper(tile.clone(), 0.75, strength, tooth);
            let legacy = PaperContact::new(&src).unwrap();
            let new = PaperContact::new(&src).unwrap().with_pressure_reach(true);
            for x in 0..256 {
                assert_eq!(new.gate_for_tip(x, 80, low), Ok(legacy.gate(x, 80)));
                assert_eq!(new.gate_for_tip(x, 80, high), Ok(legacy.gate(x, 80)));
            }
        }
        // No actual continuous load, no pressure-reach operation. Preserve
        // the supplied raster on refusal (no cached tip or fabricated alpha fallback).
        let bytes = [255u8; 64];
        let cached = Tip::new(8, &bytes).unwrap();
        let mut refused = hi.clone();
        assert_eq!(reach.apply_for_tip(r, &mut refused, cached), Err(Error::Contact));
        assert_eq!(refused, hi);
        assert!(PaperContact::new(&paper(vec![1; 1], 1., 1., 1.)).is_none());
    }

    #[test]
    fn native_paper_contact_original_mips_periodic_coordinates_and_single_touch() {
        let tile = (0..SIDE * SIDE).map(|i| if i % SIDE < 128 { 0 } else { 255 }).collect::<Vec<_>>();
        let p = paper(tile.clone(), 1., 1., 1.);
        let gate = PaperContact::new(&p).unwrap();
        assert_eq!(gate.mips.iter().map(Vec::len).sum::<usize>(), 87381);
        assert_eq!(gate.mips.last().unwrap(), &[128]);
        assert_eq!((gate.gate(50, 20), gate.gate(180, 20)), (0, ONE));
        assert_eq!(gate.gate(180, 20), gate.gate(436, 276));
        assert!(gate.matches(Some(&p)));
        assert!(!gate.matches(Some(&paper(tile.clone(), 0.5, 1., 1.))));
        let repeat = PaperContact::new(&paper(tile.clone(), 0.5, 1., 1.)).unwrap();
        assert_eq!((repeat.gate(20, 20), repeat.gate(90, 20)), (0, ONE));
        assert_eq!(repeat.gate(90, 20), repeat.gate(218, 148));
        let unity = PaperContact::new(&paper(tile, 0.75, 0., 1.)).unwrap();
        let e = Extent::new(256, 256).unwrap();
        let d = Dab {
            center: [128., 50.],
            radius: 10.,
            roundness: 1.,
            angle: 0.,
            alpha: 0.5,
            opacity: 0.5,
            flip: [false; 2],
        };
        let r = p::dab_roi(e, d).unwrap().unwrap();
        let tip = [255; 64];
        let tip = Tip::new(8, &tip).unwrap();
        let mask = vec![true; r.pixels()];
        let old = p::raster_contact(e, r, d, tip, &mask, Motion::default()).unwrap();
        let mut no_change = old.clone();
        unity.apply(r, &mut no_change).unwrap();
        assert_eq!(no_change, old);
        let mut changed = old.clone();
        gate.apply(r, &mut changed).unwrap();
        let (x, y, w, _) = r.xywh();
        assert_eq!(changed.writable(), old.writable());
        for (i, (&before, &after)) in old.touch().iter().zip(changed.touch()).enumerate() {
            let g = gate.gate(x + i as u32 % w, y + i as u32 / w);
            assert_eq!(after, ((u32::from(before) * u32::from(g) + u32::from(ONE) / 2) / u32::from(ONE)) as u16);
        }
        assert_ne!(changed.touch(), old.touch());
        assert!(PaperContact::new(&paper(vec![0; 1], 1., 1., 1.)).is_none());
    }
}
