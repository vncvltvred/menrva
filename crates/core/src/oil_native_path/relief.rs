//! Optional contact with the admitted PRE-STROKE native material relief.
//! This is a virtual scumbling/skim gate, not a paper tile, opacity curve,
//! contact force in SI, pigment selection, or an evolving collision solver.
use crate::oil_transport::{CELL_CAP, Film, ONE};
use crate::oil_transport_planes::{self as planes, Error, Extent, RasterContact, Rect, Region, Tip};

/// Minimum virtual relief range that prevents infinitesimal height changes
/// from becoming arbitrarily strong contact differences.
const MIN_RELIEF_SPAN: u32 = 2048;
/// The actual pre-stroke compact native owner, reduced to exact total mobile
/// and fixed height quanta. No RGB inference, no extra material reservoir.
/// Allocation is bounded by the already admitted capture, only when enabled.
pub(super) struct Surface {
    captured: Rect,
    heights: Vec<u16>,
    strength: u16,
}
impl Surface {
    pub(super) fn from_film(captured: Rect, film: &Film, strength: u16) -> Result<Option<Self>, Error> {
        if strength > ONE {
            return Err(Error::Contact);
        }
        if strength == 0 {
            return Ok(None);
        }
        let (_, _, w, h) = captured.xywh();
        if film.size() != (w as usize, h as usize) {
            return Err(Error::Contact);
        }
        let heights = film.cells().iter().map(|c| c.height() as u16).collect();
        Ok(Some(Self { captured, heights, strength }))
    }
    pub(super) fn from_region(raw: &Region, strength: u16) -> Result<Option<Self>, Error> {
        if strength > ONE {
            return Err(Error::Contact);
        }
        if strength == 0 {
            return Ok(None);
        }
        let captured = raw.rect();
        let (_, _, w, h) = captured.xywh();
        // Native chronological projection is already exact-admitted. Use
        // its common streaming decoder and retain only u16 heights,
        // not a second full five-channel decoded field or per-dab copy.
        let local = Extent::new(w, h)?;
        let heights = planes::full_cells(local, raw.planes())?
            .map(|cell| cell.map(|c| c.height() as u16))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Some(Self { captured, heights, strength }))
    }
    pub(super) fn apply(&self, roi: Rect, contact: &mut RasterContact, tip: Tip<'_>) -> Result<(), Error> {
        let load = tip.normal_load().filter(|v| v.is_finite() && (0.0..=1.0).contains(v)).ok_or(Error::Contact)?;
        let (bx, by, bw, bh) = self.captured.xywh();
        let (x, y, w, h) = roi.xywh();
        if x < bx
            || y < by
            || x + w > bx + bw
            || y + h > by + bh
            || self.heights.len() != self.captured.pixels()
            || contact.touch().len() != roi.pixels()
            || contact.writable().len() != roi.pixels()
        {
            return Err(Error::Contact);
        }
        // A real continuous lift has no contact. An inconsistent analytic
        // adapter must not deposit through a positive raster at zero load.
        if load == 0. {
            return if contact.has_effective_touch() { Err(Error::Contact) } else { Ok(()) };
        }
        let height = |cx: u32, cy: u32| self.heights.get(((cy - by) * bw + (cx - bx)) as usize).copied().map(u32::from);
        let load = (load * f64::from(ONE)).round().clamp(0., f64::from(ONE)) as u16;
        if load == ONE {
            return Ok(()); // exact original raster at full reach
        }
        let (mut peak, mut low) = (0, CELL_CAP);
        let mut engaged = false;
        // Membership is actual integer touch AFTER the original tip/opacity
        // and optional native paper gate. A tall unowned or paper-inhibited
        // cell must never become a fake supporting ridge.
        for (i, (&q, &writable)) in contact.touch().iter().zip(contact.writable()).enumerate() {
            if q == 0 || !writable {
                continue;
            }
            let z = height(x + i as u32 % w, y + i as u32 / w).ok_or(Error::Contact)?;
            low = low.min(z);
            peak = peak.max(z);
            engaged = true;
        }
        if !engaged || peak == low {
            return Ok(());
        }
        let span = (peak - low).max(MIN_RELIEF_SPAN);
        let reach = reach(span, self.strength, load);
        if reach >= peak - low {
            return Ok(());
        }
        let feather = (span / 16).max(1);
        // Apply exactly one additional support gate to effective touch and,
        // if admitted, its separate pressure sidecar. No paper or alpha
        // multiplication a second time; owner/write mask is never changed.
        contact.modulate_touch(roi, |cx, cy| {
            // modulate_touch rejects a gate above ONE as Error::Contact.
            height(cx, cy).map_or(ONE + 1, |z| gate(peak.saturating_sub(z), reach, feather))
        })
    }
}
/// Q10 strength and independently carried settled normalized pen load.
/// At strength 0 or full load, reach is the entire local relief span.
/// All products fit u32 (height <= CELL_CAP, Q10 <= 1024).
fn reach(span: u32, strength: u16, load: u16) -> u32 {
    let q = u32::from(ONE);
    let reduced = u32::from(strength) * (q - u32::from(load)) / q;
    span * (q - reduced) / q
}
/// Bounded descending linear feather, in model height quanta, not microns.
fn gate(drop: u32, reach: u32, feather: u32) -> u16 {
    if drop <= reach {
        ONE
    } else {
        let remaining = (reach + feather).saturating_sub(drop);
        ((remaining * u32::from(ONE) + feather / 2) / feather) as u16
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_gate_pressure_strength_flat_floor_and_bounds() {
        let span = MIN_RELIEF_SPAN;
        let a = reach(span, ONE, 205);
        assert_eq!(a, 410);
        assert_eq!(gate(0, a, 128), ONE);
        assert_eq!(gate(410, a, 128), ONE);
        assert_eq!(gate(474, a, 128), ONE / 2);
        assert_eq!(gate(538, a, 128), 0);
        assert_eq!(gate(1024, a, 128), 0);
        assert_eq!(reach(span, ONE, 922), 1844);
        assert_eq!(gate(1024, reach(span, ONE, 922), 128), ONE);
        for span in [MIN_RELIEF_SPAN, 3000, CELL_CAP] {
            for drop in [0, 1, 1024, 2048, 4096, CELL_CAP] {
                let mut old = 0;
                for load in 0..=ONE {
                    let q = gate(drop, reach(span, ONE, load), (span / 16).max(1));
                    assert!(q >= old && q <= ONE);
                    old = q;
                }
                let mut old = ONE;
                for st in 0..=ONE {
                    let q = gate(drop, reach(span, st, ONE / 4), (span / 16).max(1));
                    assert!(q <= old && q <= ONE);
                    old = q;
                }
            }
        }
    }
}
