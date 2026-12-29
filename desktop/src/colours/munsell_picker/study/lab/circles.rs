//! Geometry for the original Context Lab circular comparison. Keep its
//! native antialiasing, but put both fields on the same device-pixel
//! sample phase and admit only two complete, non-overlapping stimuli.
use egui::{Pos2, Rect, Ui, emath::TSTransform, pos2, vec2};
use menrva_core::tr;

use super::{label, row};
use crate::look::Weight;

#[derive(Clone, Copy, Debug)]
pub(super) struct Pair {
    pub(super) centers: [Pos2; 2],
    pub(super) radius: f32,
    padded_radius: f32,
    #[cfg(test)]
    pub(super) row: Rect,
}
impl Pair {
    fn complete(self, clip: Rect) -> bool {
        self.centers.into_iter().all(|c| {
            clip.contains_rect(Rect::from_center_size(c, vec2(self.padded_radius * 2., self.padded_radius * 2.)))
        })
    }
}

/// The standard epaint circle feathers at most half the configured
/// feather width on either side. Its prepared-disc texture has extra
/// transparent padding; current pinned epaint's radii [.5,8] and chosen
/// cutoff need less than two device pixels extra. Reserve at least two.
fn edge_room(ui: &Ui) -> Option<f32> {
    ui.ctx().tessellation_options(|o| {
        let feather = if o.feathering { o.feathering_size_in_pixels * 0.5 } else { 0. };
        (feather.is_finite() && feather >= 0.).then_some(feather.max(2.))
    })
}

/// Desired local radius and reserved row, including a complete viewport
/// margin. The former fixed 112pt row could never be fully visible in the
/// compact 104pt Study viewport, and the 26pt minimum overlapped at 100pt.
fn layout(width: f32, view_height: f32, density: f32, edge: f32) -> Option<(f32, f32)> {
    if !width.is_finite()
        || width <= 0.
        || view_height.is_nan()
        || view_height <= 0.
        || !density.is_finite()
        || density <= 0.
        || !edge.is_finite()
        || edge < 0.
    {
        return None;
    }
    let pad = 6.0_f32.max(2. * (edge + 0.5) / density);
    let radius =
        (width * 0.2).clamp(26., 53.).min(width * 0.25 - (edge + 0.5) / density).min((view_height - 4. - pad) * 0.5);
    if !radius.is_finite() || radius <= 0. || radius * density < 4. {
        return None;
    }
    Some((radius, 2. * radius + pad))
}

/// Snap a real local coordinate to the nearest feasible *exact* physical
/// pixel center. Some f32 local→global transforms cannot round-trip a
/// particular half integer, so inspect neighboring local representations
/// and the next closest device centers rather than silently leave
/// unequal subpixel phases. No replacement of the native AA path.
fn pixel_center(desired: f32, scale: f32, offset: f32, ppp: f32) -> Option<(f32, f32)> {
    if !desired.is_finite() || desired.abs() >= 4_194_304. {
        return None;
    }
    let center = (desired - 0.5).round() + 0.5;
    let mut candidates = [0., -1., 1., -2., 2.].map(|d| center + d);
    candidates.sort_by(|a, b| (a - desired).abs().total_cmp(&(b - desired).abs()));
    for wanted in candidates {
        if wanted.abs() >= 4_194_304. {
            continue;
        }
        let guess = (wanted / ppp - offset) / scale;
        if !guess.is_finite() {
            continue;
        }
        let (mut low, mut high) = (guess, guess);
        for _ in 0..=8 {
            // Same arithmetic/order as TSTransform::mul_pos, followed
            // by the interface's logical-to-device pixel conversion.
            for local in [low, high] {
                if (scale * local + offset) * ppp == wanted {
                    return Some((local, wanted));
                }
            }
            low = low.next_down();
            high = high.next_up();
        }
    }
    None
}

/// Exact common device phase, same local radius, and sufficient space for
/// both complete antialiased shapes. Keep radius continuous: the existing
/// user's Small/Medium/Large center-to-ground ratio is untouched.
fn fit(plate: Rect, requested: f32, ppp: f32, transform: TSTransform, edge: f32) -> Option<Pair> {
    let scale = transform.scaling;
    let density = scale * ppp;
    if !plate.is_positive()
        || !plate.is_finite()
        || !requested.is_finite()
        || requested <= 0.
        || !ppp.is_finite()
        || ppp <= 0.
        || !scale.is_finite()
        || scale <= 0.
        || !transform.translation.is_finite()
        || !density.is_finite()
        || density <= 0.
        || !edge.is_finite()
        || edge < 0.
    {
        return None;
    }
    let global = transform.mul_rect(plate);
    let px = Rect::from_min_max(global.min * ppp, global.max * ppp);
    if !px.is_finite() || !px.is_positive() {
        return None;
    }
    let (ay, py) = pixel_center(px.center().y, scale, transform.translation.y, ppp)?;
    let (ax, pa) = pixel_center(px.left() + px.width() * 0.25, scale, transform.translation.x, ppp)?;
    let (bx, pb) = pixel_center(px.left() + px.width() * 0.75, scale, transform.translation.x, ppp)?;
    let centers = [pos2(ax, ay), pos2(bx, ay)];
    let physical = [pos2(pa, py), pos2(pb, py)];
    if pa.partial_cmp(&pb) != Some(std::cmp::Ordering::Less)
        || centers.into_iter().zip(physical).any(|(local, expected)| (transform * local) * ppp != expected)
    {
        return None;
    }
    let mid = px.center().x;
    let clearance = [pa - px.left(), mid - pa, pb - mid, px.right() - pb, py - px.top(), px.bottom() - py]
        .into_iter()
        .fold(f32::INFINITY, f32::min);
    // Leave the configured AA margin, plus a tiny arithmetic guard for
    // the common radius as it traverses local→global→device.
    let radius = requested.min((clearance - edge - 0.01) / density);
    let actual_radius = radius * scale * ppp;
    // At least a one-device-pixel-radius Small center (radius ratio .25);
    // this is representability of the stimulus, not a visibility threshold.
    if !radius.is_finite() || actual_radius < 4. || actual_radius + edge > clearance {
        return None;
    }
    Some(Pair {
        centers,
        radius,
        padded_radius: radius + edge / density,
        #[cfg(test)]
        row: plate,
    })
}

pub(super) fn paired(ui: &mut Ui, width: f32) -> Option<Pair> {
    let ppp = ui.ctx().pixels_per_point();
    let transform = ui.ctx().layer_transform_to_global(ui.layer_id()).unwrap_or_default();
    let ready = edge_room(ui).and_then(|edge| {
        layout(width, ui.clip_rect().height(), transform.scaling * ppp, edge)
            .map(|(radius, height)| (radius, height, edge))
    });
    let Some((radius, height, edge)) = ready else {
        let plate = row(ui, width, 17.);
        label(ui, plate, tr("Enlarge the panel to show both complete circular fields."), 10.5, Weight::Regular);
        return None;
    };
    let plate = row(ui, width, height);
    match fit(plate, radius, ppp, transform, edge) {
        Some(pair) if pair.complete(ui.clip_rect()) => Some(pair),
        Some(_) => {
            label(ui, plate, tr("Scroll both complete circular fields into view."), 10.5, Weight::Regular);
            None
        }
        None => {
            label(ui, plate, tr("Enlarge the panel to show both complete circular fields."), 10.5, Weight::Regular);
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{
        Color32, Mesh, Stroke,
        epaint::{CircleShape, TessellationOptions, Tessellator},
    };

    /// Independently count pixel centers in epaint's exact opaque inner
    /// polygon, not its ideal analytic disc nor an alpha threshold cut.
    fn opaque_samples(at: Pos2, radius: f32) -> usize {
        let mut tess = Tessellator::new(1., TessellationOptions::default(), [1024, 1024], Vec::new());
        let mut mesh = Mesh::default();
        tess.tessellate_circle(
            CircleShape { center: at, radius, fill: Color32::WHITE, stroke: Stroke::NONE },
            &mut mesh,
        );
        let inside: Vec<Pos2> = mesh.vertices.iter().filter(|v| v.color == Color32::WHITE).map(|v| v.pos).collect();
        assert_eq!(inside.len(), 129); // pinned 128-segment closed circle
        let mut result = 0;
        for y in (at.y - radius).floor() as i32..(at.y + radius).ceil() as i32 {
            for x in (at.x - radius).floor() as i32..(at.x + radius).ceil() as i32 {
                let p = pos2(x as f32 + 0.5, y as f32 + 0.5);
                if inside.iter().zip(inside.iter().cycle().skip(1)).all(|(a, b)| {
                    let u = *b - *a;
                    let v = p - *a;
                    u.x * v.y - u.y * v.x >= 0.
                }) {
                    result += 1;
                }
            }
        }
        result
    }
    #[test]
    fn context_circle_legacy_pixel_phase_unequal_and_complete_fit() {
        // Actual old ordinary radius53 at odd width/offset.
        let row = Rect::from_min_size(pos2(0.125, 44.5), vec2(301., 112.));
        let old = [
            pos2(row.left() + row.width() * 0.25, row.center().y),
            pos2(row.left() + row.width() * 0.75, row.center().y),
        ];
        assert_eq!(old.map(|p| opaque_samples(p, 53.)), [8665, 8649]);
        let pair = fit(row, 53., 1., TSTransform::IDENTITY, 2.).unwrap();
        assert_eq!(pair.centers, [pos2(75.5, 100.5), pos2(225.5, 100.5)]);
        assert_eq!(pair.radius, 53.);
        assert_eq!(pair.centers.map(|p| opaque_samples(p, pair.radius)), [8669, 8669]);
        let (radius, height) = layout(100., 104., 1., 2.).unwrap();
        let compact =
            fit(Rect::from_min_size(Pos2::ZERO, vec2(100., height)), radius, 1., TSTransform::IDENTITY, 2.).unwrap();
        assert!(26. * 2. > compact.centers[1].x - compact.centers[0].x); // old minimum radius overlaps
        assert!(compact.centers[1].x - compact.centers[0].x > 2. * compact.padded_radius);
        let (_, height) = layout(301., 104., 1., 2.).unwrap();
        assert!(112. > 104. && height <= 100.);
        assert!(layout(12., 104., 1., 2.).is_none());
        assert!(layout(300., 8., 1., 2.).is_none());
        assert!(fit(row, 53., 0., TSTransform::IDENTITY, 2.).is_none());
        for (ppp, transform) in
            [(1.25, TSTransform::new(vec2(13.375, 7.44), 0.9)), (2., TSTransform::new(vec2(2.25, 8.125), 1.15))]
        {
            let pair = fit(row, 53., ppp, transform, 2.).unwrap();
            let [a, b] = pair.centers.map(|p| (transform * p) * ppp);
            assert_eq!(a.y, b.y);
            assert_eq!((b.x - a.x).fract(), 0.);
            assert_eq!(a.x.fract(), 0.5);
            assert_eq!(b.x.fract(), 0.5);
            assert_eq!(a.y.fract(), 0.5);
        }
        eprintln!("NATIVE CONTEXT CIRCLE LEGACY OPAQUE PIXEL MISMATCH AND COMPLETE FIT EXECUTED");
    }
}
