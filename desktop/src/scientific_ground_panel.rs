//! Actual bounded RGBA backing proof, read-only and separate from hypothetical
//! optical exercises. Explicit mathematical source-over, never a document
//! background/paint edit or prediction of paper, pigment, or illumination.
use egui::{
    Color32, ColorImage, Mesh, Pos2, Rect, Sense, TextureHandle, TextureOptions, Ui, emath::TSTransform, pos2, vec2,
};
use menrva_core::{
    ScientificSnapshot, ScientificStamp,
    scientific_analysis::{
        Region,
        ground::{self, Change, Counts, Options, Proof},
    },
    tr,
};
use std::{
    sync::{Arc, mpsc},
    time::Duration,
};

#[derive(Clone, Debug, PartialEq)]
struct Key {
    stamp: ScientificStamp,
    options: Options,
}
struct Reading {
    key: Key,
    recv: mpsc::Receiver<Result<Proof, String>>,
    retired: bool,
}
struct Ready {
    key: Key,
    proof: Proof,
    textures: [TextureHandle; 5],
}
pub(crate) struct GroundPanel {
    grounds: [u8; 2],
    threshold: f64,
    read: Option<Reading>,
    ready: Option<Ready>,
    error: Option<(Key, String)>,
    #[cfg(test)]
    calculate: Option<egui::Rect>,
}
impl Default for GroundPanel {
    fn default() -> Self {
        Self {
            grounds: [0, 255],
            threshold: 0.05,
            read: None,
            ready: None,
            error: None,
            #[cfg(test)]
            calculate: None,
        }
    }
}
fn calculate(snapshot: &ScientificSnapshot, key: &Key) -> Result<Proof, String> {
    if key.stamp != snapshot.stamp {
        return Err(tr("Foreign backing proof source.").into());
    }
    ground::prove(snapshot.pixels.width, snapshot.pixels.height, &snapshot.pixels.rgba, snapshot.encoding, key.options)
        .map_err(|e| e.to_string())
}
fn ink(c: Change) -> Color32 {
    match c {
        Change::Absent => Color32::from_gray(32),
        Change::StableQuiet => Color32::from_gray(70),
        Change::StableEdge => Color32::from_gray(170),
        Change::Lost => Color32::from_rgb(242, 143, 62),
        Change::Gained => Color32::from_rgb(62, 181, 230),
        Change::Reversed => Color32::from_rgb(219, 72, 155),
    }
}
fn textures(ctx: &egui::Context, p: &Proof) -> [TextureHandle; 5] {
    let dims = [p.options.roi.width as usize, p.options.roi.height as usize];
    let tex = |name: &str, pixels: Vec<Color32>| {
        ctx.load_texture(name, ColorImage::new(dims, pixels), TextureOptions::NEAREST)
    };
    let a = tex("Backing A exact preview", p.previews[0].iter().map(|&[r, g, b]| Color32::from_rgb(r, g, b)).collect());
    let b = tex("Backing B exact preview", p.previews[1].iter().map(|&[r, g, b]| Color32::from_rgb(r, g, b)).collect());
    let alpha = tex("Source exact alpha", p.alpha.iter().map(|&v| Color32::from_gray(v)).collect());
    let x = tex("Backing sensitivity right edge", p.right.iter().copied().map(ink).collect());
    let y = tex("Backing sensitivity down edge", p.down.iter().copied().map(ink).collect());
    [a, b, alpha, x, y]
}
/// One display-only extent for every derivative of the same actual
/// source. Quantize the fitted aspect to device pixels, never resample
/// the proof arrays or change the analytical source/edge counts.
#[derive(Clone, Copy, Debug)]
struct PreviewPlan {
    source: [usize; 2],
    extent: [i32; 2],
    slot_width: f32,
    image_height: f32,
    label_height: f32,
    gap: f32,
    ppp: f32,
    transform: TSTransform,
    thin_rounded: bool,
}
impl PreviewPlan {
    fn new(
        source: [usize; 2],
        width: f32,
        view_height: f32,
        label_height: f32,
        gap: f32,
        ppp: f32,
        transform: TSTransform,
    ) -> Option<Self> {
        let density = ppp * transform.scaling;
        if source.iter().any(|&n| n == 0 || n > menrva_core::scientific_analysis::MAX_ROI_SIDE as usize)
            || !width.is_finite()
            || width <= 0.
            || !view_height.is_finite()
            || !label_height.is_finite()
            || label_height <= 0.
            || !gap.is_finite()
            || gap < 0.
            || !ppp.is_finite()
            || ppp <= 0.
            || !transform.scaling.is_finite()
            || transform.scaling <= 0.
            || !transform.translation.is_finite()
            || !density.is_finite()
            || density <= 0.
        {
            return None;
        }
        // Equal letterbox columns, with genuine native layout gap and
        // room for whole-pixel placement even at a fractional origin.
        let slot_width = ((width - gap) / 2.).min(360.);
        let room_w = (slot_width * density).floor() - 6.;
        let room_h = ((view_height - label_height - 4.) * density).floor().min((slot_width * density).floor()) - 6.;
        if !room_w.is_finite()
            || !room_h.is_finite()
            || room_w < 1.
            || room_h < 1.
            || room_w > 8_388_608.
            || room_h > 8_388_608.
        {
            return None;
        }
        // Keep the existing no-enlargement-in-logical-points policy
        // other than the unavoidable one-pixel floor for a slim source.
        let scale =
            f64::from(density).min(f64::from(room_w) / source[0] as f64).min(f64::from(room_h) / source[1] as f64);
        let exact = source.map(|n| n as f64 * scale);
        let extent = [
            exact[0].round().clamp(1., f64::from(room_w)) as i32,
            exact[1].round().clamp(1., f64::from(room_h)) as i32,
        ];
        Some(Self {
            source,
            extent,
            slot_width,
            image_height: (extent[1] as f32 + 6.) / density,
            label_height,
            gap,
            ppp,
            transform,
            thin_rounded: exact.into_iter().any(|n| n < 1.),
        })
    }
    fn for_ui(source: [usize; 2], ui: &Ui) -> Option<Self> {
        let transform = ui.ctx().layer_transform_to_global(ui.layer_id()).unwrap_or_default();
        let width = ui.available_width().min(ui.clip_rect().width());
        Self::new(
            source,
            width,
            ui.clip_rect().height(),
            ui.text_style_height(&egui::TextStyle::Body) + 2.,
            ui.spacing().item_spacing.x.max(4.),
            ui.ctx().pixels_per_point(),
            transform,
        )
    }

    fn placement(self, slot: Rect) -> Option<Placement> {
        let transformed = self.transform.mul_rect(slot);
        let px = Rect::from_min_max(transformed.min * self.ppp, transformed.max * self.ppp);
        if !px.is_finite() || !px.is_positive() {
            return None;
        }
        let (ox, x) = aligned_axis(
            px.left(),
            px.right(),
            self.extent[0],
            self.transform.scaling,
            self.transform.translation.x,
            self.ppp,
        )?;
        let (oy, y) = aligned_axis(
            px.top(),
            px.bottom(),
            self.extent[1],
            self.transform.scaling,
            self.transform.translation.y,
            self.ppp,
        )?;
        let rect = Rect::from_min_max(pos2(x[0], y[0]), pos2(x[1], y[1]));
        if !slot.contains_rect(rect) || !rect.is_positive() {
            return None;
        }
        Some(Placement { origin: [ox, oy], rect })
    }

    /// Draw the original texture with its genuine UVs at the shared
    /// physical extent. A one-axis source (or one-axis displayed extent)
    /// uses original-texel-center spans: no infinitesimal UV tie can
    /// select different neighbours between A, B, alpha, or edge maps.
    fn mesh(self, t: &TextureHandle, p: Placement) -> Option<Mesh> {
        if t.size() != self.source {
            return None;
        }
        let mut mesh = Mesh::with_texture(t.id());
        let axis = if self.source[0] == 1 || self.extent[0] == 1 {
            Some(1)
        } else if self.source[1] == 1 || self.extent[1] == 1 {
            Some(0)
        } else {
            None
        };
        let Some(axis) = axis else {
            mesh.add_rect_with_uv(p.rect, Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)), Color32::WHITE);
            return Some(mesh);
        };
        let other = 1 - axis;
        let dest = *self.extent.get(axis)? as u64;
        let count = *self.source.get(axis)? as u64;
        // A downscaled run selects a distinct texel per output pixel; an
        // upscaled run reaches every source texel. Neither depends on the
        // screen's enlarged extent. Reserve only the actual strip count.
        let strips = dest.min(count) as usize;
        mesh.reserve_vertices(4 * strips);
        mesh.reserve_triangles(2 * strips);
        let other_index = nearest_index(0, *self.extent.get(other)? as u64, *self.source.get(other)? as u64);
        let mut i = 0;
        let mut low = self.strip_edge(p, axis, 0)?;
        while i < dest {
            // Pixel-center nearest-neighbour, using the higher texel at
            // an exact tie. Compute the end of this run in integer
            // arithmetic; no loop proportional to an upscaled extent.
            let source_index = nearest_index(i, dest, count);
            let end = (2 * dest * (source_index + 1)).saturating_sub(count).div_ceil(2 * count).min(dest);
            if end <= i {
                return None;
            }
            let high = self.strip_edge(p, axis, end as i32)?;
            let mut r = p.rect;
            if axis == 0 {
                r.min.x = low;
                r.max.x = high;
            } else {
                r.min.y = low;
                r.max.y = high;
            }
            let mut texel = [0_u64; 2];
            *texel.get_mut(axis)? = source_index;
            *texel.get_mut(other)? = other_index;
            let uv =
                pos2((texel[0] as f32 + 0.5) / self.source[0] as f32, (texel[1] as f32 + 0.5) / self.source[1] as f32);
            mesh.add_rect_with_uv(r, Rect::from_min_max(uv, uv), Color32::WHITE);
            // The next run shares this exact admitted local edge, including
            // its f32 rounding. Do not re-evaluate it against the transform.
            low = high;
            i = end;
        }
        Some(mesh)
    }
    fn strip_edge(self, p: Placement, axis: usize, i: i32) -> Option<f32> {
        #[cfg(test)]
        STRIP_EDGE_CALLS.with(|n| n.set(n.get() + 1));
        let choose = |v: Pos2| if axis == 0 { v.x } else { v.y };
        if i == 0 {
            return Some(choose(p.rect.min));
        }
        if i == *self.extent.get(axis)? {
            return Some(choose(p.rect.max));
        }
        let wanted = (*p.origin.get(axis)? + i) as f32;
        let offset = if axis == 0 { self.transform.translation.x } else { self.transform.translation.y };
        let scale = self.transform.scaling;
        let local = (wanted / self.ppp - offset) / scale;
        let got = (scale * local + offset) * self.ppp;
        // All neighbouring strips derive the same boundary. The nearest
        // pixel center is half a pixel away; reject an unfaithful edge.
        (local.is_finite() && (got - wanted).abs() < 0.25).then_some(local)
    }

    fn show<const N: usize>(self, ui: &mut Ui, items: [(&TextureHandle, &str); N]) {
        let width = self.slot_width * N as f32 + self.gap * (N - 1) as f32;
        let (row, response) =
            ui.allocate_exact_size(vec2(width, self.label_height + self.image_height), Sense::hover());
        let slots: [Rect; N] = std::array::from_fn(|i| {
            let x = row.left() + i as f32 * (self.slot_width + self.gap);
            let label = Rect::from_min_size(pos2(x, row.top()), vec2(self.slot_width, self.label_height));
            // The row already owns its space. A normal Ui::put advances
            // the parent's vertical cursor back into the label rectangle.
            // Use an actual child widget without changing that cursor.
            let clip = ui.clip_rect().intersect(label);
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(response.id.with(i))
                    .max_rect(label)
                    .layout(egui::Layout::centered_and_justified(egui::Direction::TopDown)),
            );
            child.set_clip_rect(clip);
            if let Some((_, text)) = items.get(i) {
                child.add(egui::Label::new(*text).truncate()).on_hover_text(*text);
            }
            Rect::from_min_size(pos2(x, label.bottom()), vec2(self.slot_width, self.image_height))
        });
        let note = |ui: &mut Ui, text: &str| {
            let r = Rect::from_min_max(pos2(row.left(), row.top() + self.label_height), row.max);
            let clip = ui.clip_rect().intersect(r);
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .id_salt(response.id.with("complete preview guidance")) // i18n: literal — stable widget identity.
                    .max_rect(r)
                    .layout(egui::Layout::centered_and_justified(egui::Direction::TopDown)),
            );
            child.set_clip_rect(clip);
            child.add(egui::Label::new(text).truncate()).on_hover_text(text);
        };
        // Never leave A visible while B is cropped, or show half a map
        // as the whole ROI. A complete row fits the scroll viewport.
        if !ui.clip_rect().contains_rect(row) {
            note(ui, tr("Scroll the complete preview row into view."));
            return;
        }
        let meshes: [Option<Mesh>; N] = std::array::from_fn(|i| {
            let p = self.placement(*slots.get(i)?)?;
            if !ui.clip_rect().contains_rect(p.rect) {
                return None;
            }
            self.mesh(items.get(i)?.0, p)
        });
        if meshes.iter().any(Option::is_none) {
            note(ui, tr("Enlarge the panel to display the complete aligned preview."));
            return;
        }
        for (slot, mesh) in slots.into_iter().zip(meshes.into_iter().flatten()) {
            ui.painter().rect_filled(slot, 0., ui.visuals().extreme_bg_color);
            ui.painter().add(egui::Shape::mesh(mesh));
        }
    }
}
#[cfg(test)]
thread_local! {
    static STRIP_EDGE_CALLS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

#[derive(Clone, Copy, Debug)]
struct Placement {
    origin: [i32; 2],
    rect: Rect,
}
/// Exact same nearest source sample at any translated output origin.
fn nearest_index(i: u64, dest: u64, source: u64) -> u64 {
    ((2 * i + 1) * source / (2 * dest)).min(source - 1)
}

/// Find an f32 local coordinate whose actual forward layer transform
/// recovers this exact integer device edge. Bounded search around the
/// inverse avoids rejecting ordinary fractional monitor/panel scales.
fn local_edge(wanted: f32, scale: f32, offset: f32, ppp: f32) -> Option<f32> {
    let guess = (wanted / ppp - offset) / scale;
    if !guess.is_finite() {
        return None;
    }
    let (mut low, mut high) = (guess, guess);
    for _ in 0..=8 {
        for x in [low, high] {
            if (scale * x + offset) * ppp == wanted {
                return Some(x);
            }
        }
        low = low.next_down();
        high = high.next_up();
    }
    None
}
fn aligned_axis(min: f32, max: f32, extent: i32, scale: f32, offset: f32, ppp: f32) -> Option<(i32, [f32; 2])> {
    if !min.is_finite() || !max.is_finite() || min.abs() > 8_388_608. || max.abs() > 8_388_608. {
        return None;
    }
    let start = min.ceil() as i32;
    let end = max.floor() as i32 - extent;
    if extent < 1 || end < start {
        return None;
    }
    let center = (start + end).div_euclid(2);
    for delta in [0, -1, 1, -2, 2, -3, 3, -4, 4, -5, 5, -6, 6, -7, 7, -8, 8] {
        let o = center + delta;
        if !(start..=end).contains(&o) {
            continue;
        }
        if let (Some(a), Some(b)) =
            (local_edge(o as f32, scale, offset, ppp), local_edge((o + extent) as f32, scale, offset, ppp))
            && a < b
        {
            return Some((o, [a, b]));
        }
    }
    None
}
fn counts(ui: &mut Ui, label: &str, c: Counts) {
    ui.label(format!(
        "{label}: {} · {} {} · {} {} · {} {} · {} {} · {} {}",
        c.total,
        tr("quiet"),
        c.quiet,
        tr("stable"),
        c.stable,
        tr("lost"),
        c.lost,
        tr("gained"),
        c.gained,
        tr("reversed"),
        c.reversed
    ));
}
impl GroundPanel {
    pub(crate) fn retire_source(&mut self) {
        self.ready = None;
        self.error = None;
        if let Some(read) = &mut self.read {
            read.retired = true;
        }
        self.reap_retired();
    }
    /// A revoked receiver still owns this panel's one worker slot until
    /// success, failure or disconnect. Never install its answer.
    pub(crate) fn reap_retired(&mut self) -> bool {
        if self
            .read
            .as_ref()
            .is_some_and(|read| read.retired && !matches!(read.recv.try_recv(), Err(mpsc::TryRecvError::Empty)))
        {
            self.read = None;
        }
        self.read.as_ref().is_some_and(|read| read.retired)
    }
    #[cfg(test)]
    pub(crate) fn fixture_texture_ids(&self) -> Vec<egui::TextureId> {
        self.ready.as_ref().map_or_else(Vec::new, |r| r.textures.iter().map(TextureHandle::id).collect())
    }
    #[cfg(test)]
    pub(crate) fn fixture_worker_state(&self) -> (bool, bool, bool) {
        (self.read.is_some(), self.read.as_ref().is_some_and(|r| r.retired), self.error.is_some())
    }
    #[cfg(test)]
    pub(crate) fn fixture_hold_native_answer(
        &mut self,
        snapshot: &Arc<ScientificSnapshot>,
    ) -> impl FnOnce(bool) + use<> {
        assert!(self.read.is_none());
        let key = self.ready.take().unwrap().key;
        self.error = None;
        let result = calculate(snapshot, &key);
        assert!(result.is_ok());
        let (send, recv) = mpsc::channel();
        self.read = Some(Reading { key, recv, retired: false });
        move |deliver| {
            if deliver {
                assert!(send.send(result).is_ok());
            }
        }
    }

    pub(crate) fn show(&mut self, ui: &mut Ui, snapshot: &Arc<ScientificSnapshot>) {
        ui.heading(tr("Paired backing proof"));
        ui.small(tr("One exact source; two opaque neutral display grounds. Linear-light source-over, independent of the editor blend mode. No physical paper or pigment prediction."));
        ui.horizontal_wrapped(|ui| {
            for (i, neutral) in self.grounds.iter_mut().enumerate() {
                ui.label(if i == 0 { "A" } else { "B" });
                ui.add(egui::DragValue::new(neutral).range(0..=255));
                let (r, _) = ui.allocate_exact_size(vec2(22., 16.), Sense::hover());
                ui.painter().rect_filled(r, 0., Color32::from_gray(*neutral));
            }
            ui.label(tr("Minimum edge |ΔY|"));
            ui.add(egui::DragValue::new(&mut self.threshold).range(0.001..=1.).speed(0.005).max_decimals(4));
        });
        ui.small(tr("Ground values are encoded sRGB bytes. Edge threshold is relative linear luminance (0–1), not a visibility or clinical threshold."));
        let options = Options {
            roi: Region { x: 0, y: 0, width: snapshot.pixels.width, height: snapshot.pixels.height },
            grounds: self.grounds,
            threshold: self.threshold,
        };
        let key = Key { stamp: snapshot.stamp.clone(), options };
        if let Some(read) = &mut self.read {
            // Independent direct panel use must also revoke a changed source,
            // not merely compare a key that could become equal again later.
            if read.key.stamp != key.stamp {
                read.retired = true;
            }
        }
        if self.ready.as_ref().is_some_and(|r| r.key != key) {
            self.ready = None;
        }
        if self.error.as_ref().is_some_and(|(k, _)| *k != key) {
            self.error = None;
        }
        if let Some(read) = &self.read {
            match read.recv.try_recv() {
                Ok(answer) => {
                    let current = !read.retired && read.key == key;
                    self.read = None;
                    if current {
                        match answer {
                            Ok(proof) => {
                                let textures = textures(ui.ctx(), &proof);
                                self.ready = Some(Ready { key: key.clone(), proof, textures });
                            }
                            Err(e) => self.error = Some((key.clone(), e)),
                        }
                    }
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    let current = !read.retired && read.key == key;
                    self.read = None;
                    if current {
                        self.error = Some((key.clone(), tr("Backing worker stopped.").into()));
                    }
                }
                Err(mpsc::TryRecvError::Empty) => ui.ctx().request_repaint_after(Duration::from_millis(50)),
            }
        }
        let response = ui.add_enabled(self.read.is_none(), egui::Button::new(tr("Compute backing proof")));
        #[cfg(test)]
        {
            self.calculate = Some(response.rect);
        }
        if response.clicked() {
            self.ready = None;
            self.error = None;
            let source = snapshot.clone();
            let copy = key.clone();
            let (send, recv) = mpsc::channel();
            if std::thread::Builder::new()
                .name("procraft-backing-proof".into())
                .spawn(move || {
                    let _ = send.send(calculate(&source, &copy));
                })
                .is_ok()
            {
                self.read = Some(Reading { key: key.clone(), recv, retired: false });
                ui.ctx().request_repaint_after(Duration::from_millis(50));
            } else {
                self.error = Some((key.clone(), tr("Could not start backing proof.").into()));
            }
        }
        if self.read.is_some() {
            ui.label(tr("Calculating actual snapshot proof…"));
        }
        if let Some((_, e)) = &self.error {
            ui.label(e);
        }
        let Some(r) = &self.ready else {
            ui.small(tr("Compute explicitly. Changed source or controls invalidate earlier results."));
            return;
        };
        let p = &r.proof;
        ui.separator();
        ui.label(format!(
            "{}×{} · {} {} · {} {} · {} {}",
            options.roi.width,
            options.roi.height,
            tr("transparent"),
            p.empty,
            tr("partial"),
            p.partial,
            tr("opaque"),
            p.opaque
        ));
        ui.label(format!(
            "{} {} · {} {:.6} / {:.6}",
            tr("Original alpha-byte sum"),
            p.alpha_sum,
            tr("Ground Y"),
            p.ground_y[0],
            p.ground_y[1]
        ));
        ui.label(format!(
            "{} {:.6} / {:.6} · {} {:+.6} · {} {:.6}",
            tr("Mean preview Y"),
            p.mean_y[0],
            p.mean_y[1],
            tr("B − A"),
            p.mean_delta_y,
            tr("Mean |ΔY|"),
            p.mean_abs_delta_y
        ));
        let plan = PreviewPlan::for_ui([options.roi.width as usize, options.roi.height as usize], ui);
        if let Some(plan) = plan {
            ui.small(tr("Fitted preview uses nearest original texels; source counts and values are unchanged."));
            if plan.thin_rounded {
                ui.small(tr(
                    "Slim source shown with a minimum one-device-pixel short axis; only the preview aspect is rounded.",
                ));
            }
            plan.show(ui, [(&r.textures[0], tr("A · opaque preview")), (&r.textures[1], tr("B · opaque preview"))]);
            plan.show(ui, [(&r.textures[2], tr("Original alpha · white opaque, black transparent"))]);
        } else {
            ui.small(tr("Enlarge the panel to display the complete aligned previews."));
        }
        counts(ui, tr("Right pairs"), p.x);
        counts(ui, tr("Down pairs"), p.y);
        ui.small(tr("Pair map (not an edge tangent or gaze model): gray stable above cutoff; dark quiet; orange lost; cyan gained; pink reverses light/dark polarity. Boundary slots are not counted. Gaps contribute the explicitly chosen ground."));
        if let Some(plan) = plan {
            plan.show(ui, [(&r.textures[3], tr("Right comparison")), (&r.textures[4], tr("Down comparison"))]);
        }
        ui.small(tr("The artwork's original alpha, color, history and export are unchanged."));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, Modifiers, PointerButton, RawInput};
    use menrva_core::{CanvasSession, ScientificSource};
    fn former_strip_mesh(plan: PreviewPlan, t: &TextureHandle, p: Placement) -> Option<Mesh> {
        if t.size() != plan.source {
            return None;
        }
        let mut mesh = Mesh::with_texture(t.id());
        let axis = if plan.source[0] == 1 || plan.extent[0] == 1 {
            Some(1)
        } else if plan.source[1] == 1 || plan.extent[1] == 1 {
            Some(0)
        } else {
            None
        };
        let Some(axis) = axis else {
            mesh.add_rect_with_uv(p.rect, Rect::from_min_max(Pos2::ZERO, pos2(1., 1.)), Color32::WHITE);
            return Some(mesh);
        };
        let other = 1 - axis;
        let dest = plan.extent[axis] as u64;
        let count = plan.source[axis] as u64;
        let mut i = 0;
        while i < dest {
            // Pixel-center nearest-neighbour, using the higher texel at
            // an exact tie. Compute the end of this run in integer
            // arithmetic; no loop proportional to an upscaled extent.
            let source_index = nearest_index(i, dest, count);
            let end = (2 * dest * (source_index + 1)).saturating_sub(count).div_ceil(2 * count).min(dest);
            if end <= i {
                return None;
            }
            let low = plan.strip_edge(p, axis, i as i32)?;
            let high = plan.strip_edge(p, axis, end as i32)?;
            let mut r = p.rect;
            if axis == 0 {
                r.min.x = low;
                r.max.x = high;
            } else {
                r.min.y = low;
                r.max.y = high;
            }
            let mut texel = [0_u64; 2];
            texel[axis] = source_index;
            texel[other] = nearest_index(0, plan.extent[other] as u64, plan.source[other] as u64);
            let uv =
                pos2((texel[0] as f32 + 0.5) / plan.source[0] as f32, (texel[1] as f32 + 0.5) / plan.source[1] as f32);
            mesh.add_rect_with_uv(r, Rect::from_min_max(uv, uv), Color32::WHITE);
            i = end;
        }
        Some(mesh)
    }

    fn assert_mesh_bits(current: &Mesh, former: &Mesh) {
        assert_eq!(current, former);
        for (a, b) in current.vertices.iter().zip(&former.vertices) {
            let bits =
                |v: &egui::epaint::Vertex| [v.pos.x.to_bits(), v.pos.y.to_bits(), v.uv.x.to_bits(), v.uv.y.to_bits()];
            assert_eq!(bits(a), bits(b));
        }
    }

    #[test]
    fn native_ground_mesh_shared_edges_and_exact_capacity_preserve_texel_ties_and_refusal() {
        let ctx = Context::default();
        for (source, width, height) in [([2, 512], 600., 284.), ([512, 2], 532., 800.)] {
            let plan = PreviewPlan::new(source, width, height, 18., 8., 1., TSTransform::IDENTITY).unwrap();
            let axis = usize::from(source[0] < source[1]);
            assert_eq!(plan.extent[axis], 256);
            assert_eq!(plan.extent[1 - axis], 1);
            let slot = Rect::from_min_size(pos2(2.125, 7.25), vec2(plan.slot_width, plan.image_height));
            let p = plan.placement(slot).unwrap();
            let t = ctx.load_texture(
                "native ground strip texels",
                ColorImage::new(
                    source,
                    (0..source[0] * source[1]).map(|i| Color32::from_rgb(i as u8, (i >> 8) as u8, 41)).collect(),
                ),
                TextureOptions::NEAREST,
            );
            STRIP_EDGE_CALLS.with(|n| n.set(0));
            let former = former_strip_mesh(plan, &t, p).unwrap();
            assert_eq!(STRIP_EDGE_CALLS.with(std::cell::Cell::get), 512);
            STRIP_EDGE_CALLS.with(|n| n.set(0));
            let current = plan.mesh(&t, p).unwrap();
            assert_eq!(STRIP_EDGE_CALLS.with(std::cell::Cell::get), 257);
            assert_mesh_bits(&current, &former);
            assert_eq!(current.texture_id, t.id());
            assert_eq!(current.vertices.len(), 1024);
            assert_eq!(current.indices.len(), 1536);
            assert!(current.is_valid());
            assert_eq!(current.vertices.capacity(), 1024);
            assert_eq!(current.indices.capacity(), 1536);
            for (i, q) in current.vertices.as_chunks::<4>().0.iter().enumerate() {
                let mut texel = [1., 1.];
                texel[axis] = (2 * i + 1) as f32;
                let uv = pos2((texel[0] + 0.5) / source[0] as f32, (texel[1] + 0.5) / source[1] as f32);
                assert!(q.iter().all(|v| v.uv == uv && v.color == Color32::WHITE));
            }
            // A real fractional layer transform; exact local vertices and
            // UVs must remain identical, whether intermediate runs merge or
            // a source texel has no displayed sample.
            let target = 262.5 / (1.25 * 0.9);
            let (w, h) = if axis == 1 { (720., 22. + target) } else { (2. * target + 8., 620.) };
            let transformed =
                PreviewPlan::new(source, w, h, 18., 8., 1.25, TSTransform::new(vec2(13.375, 7.44), 0.9)).unwrap();
            assert_eq!(transformed.extent, plan.extent);
            let slot = Rect::from_min_size(pos2(0.125, 20.55), vec2(transformed.slot_width, transformed.image_height));
            let p = transformed.placement(slot).unwrap();
            assert_mesh_bits(&transformed.mesh(&t, p).unwrap(), &former_strip_mesh(transformed, &t, p).unwrap());
        }

        // Enlargement does not reserve per device pixel, and each source
        // texel's multiple output samples still form one genuine UV strip.
        let plan = PreviewPlan::new([7, 1], 600., 600., 18., 8., 2., TSTransform::IDENTITY).unwrap();
        assert_eq!(plan.extent, [14, 2]);
        let p =
            plan.placement(Rect::from_min_size(pos2(2.125, 7.25), vec2(plan.slot_width, plan.image_height))).unwrap();
        let t = ctx.load_texture(
            "native ground enlarged source",
            ColorImage::filled([7, 1], Color32::WHITE),
            TextureOptions::NEAREST,
        );
        STRIP_EDGE_CALLS.with(|n| n.set(0));
        let former = former_strip_mesh(plan, &t, p).unwrap();
        assert_eq!(STRIP_EDGE_CALLS.with(std::cell::Cell::get), 14);
        STRIP_EDGE_CALLS.with(|n| n.set(0));
        let mesh = plan.mesh(&t, p).unwrap();
        assert_eq!(STRIP_EDGE_CALLS.with(std::cell::Cell::get), 8);
        assert_mesh_bits(&mesh, &former);
        assert_eq!((mesh.vertices.len(), mesh.vertices.capacity()), (28, 28));
        assert_eq!((mesh.indices.len(), mesh.indices.capacity()), (42, 42));
        for (i, q) in mesh.vertices.as_chunks::<4>().0.iter().enumerate() {
            assert!(q.iter().all(|v| v.uv == pos2((i as f32 + 0.5) / 7., 0.5)));
        }

        // At a valid pair of exact outer edges, an intermediate inverse
        // transform can miss a physical boundary by precisely 1/4 pixel.
        let ppp = f32::from_bits(0x400788d7);
        let scale = f32::from_bits(0x3fc5d4f0);
        let offset = f32::from_bits(0x4a6bb6f3);
        let transform = TSTransform::new(vec2(0., offset), scale);
        let plan = PreviewPlan::new([2, 512], 600., 22. + 262.5 / (ppp * scale), 18., 8., ppp, transform).unwrap();
        assert_eq!(plan.extent, [1, 256]);
        let origin = [0, 3_989_609];
        let a = local_edge(origin[1] as f32, scale, offset, ppp).unwrap();
        let b = local_edge((origin[1] + 256) as f32, scale, offset, ppp).unwrap();
        let right = local_edge(1., scale, 0., ppp).unwrap();
        let placement = Placement { origin, rect: Rect::from_min_max(pos2(0., a), pos2(right, b)) };
        assert!(placement.rect.is_positive());
        assert_eq!(plan.strip_edge(placement, 1, 0), Some(a));
        assert_eq!(plan.strip_edge(placement, 1, 256), Some(b));
        assert!(plan.strip_edge(placement, 1, 1).is_some());
        let wanted = (origin[1] + 2) as f32;
        let local = (wanted / ppp - offset) / scale;
        assert_eq!(((scale * local + offset) * ppp - wanted).abs(), 0.25);
        assert!(plan.strip_edge(placement, 1, 2).is_none());
        let t = ctx.load_texture(
            "native ground failed quarter-pixel edge",
            ColorImage::filled([2, 512], Color32::WHITE),
            TextureOptions::NEAREST,
        );
        assert!(former_strip_mesh(plan, &t, placement).is_none());
        assert!(plan.mesh(&t, placement).is_none());
        let wrong = ctx.load_texture(
            "native ground foreign extent",
            ColorImage::filled([2, 511], Color32::WHITE),
            TextureOptions::NEAREST,
        );
        assert!(plan.mesh(&wrong, placement).is_none());

        // Ordinary 2D keeps the same four genuine full-UV vertices.
        let plan = PreviewPlan::new([4, 3], 300., 300., 18., 8., 1., TSTransform::IDENTITY).unwrap();
        let p =
            plan.placement(Rect::from_min_size(pos2(2.125, 7.25), vec2(plan.slot_width, plan.image_height))).unwrap();
        let t = ctx.load_texture(
            "native ground ordinary source",
            ColorImage::filled([4, 3], Color32::WHITE),
            TextureOptions::NEAREST,
        );
        STRIP_EDGE_CALLS.with(|n| n.set(0));
        assert_mesh_bits(&plan.mesh(&t, p).unwrap(), &former_strip_mesh(plan, &t, p).unwrap());
        assert_eq!(STRIP_EDGE_CALLS.with(std::cell::Cell::get), 0);
        ctx.run_ui(RawInput::default(), |_| {}).textures_delta.clear();
        eprintln!("NATIVE GROUND STRIP EXACT MESH, TIE, CAPACITY, SHARED EDGE AND QUARTER-PIXEL REFUSAL EXECUTED");
    }

    #[test]
    fn native_ground_shared_strip_edges_preserve_complete_visible_pair_and_native_clipped_layout() {
        fn find_mesh(shape: &egui::Shape, id: egui::TextureId) -> Option<&Mesh> {
            match shape {
                egui::Shape::Mesh(mesh) if mesh.texture_id == id => Some(mesh.as_ref()),
                egui::Shape::Vec(shapes) => shapes.iter().find_map(|shape| find_mesh(shape, id)),
                _ => None,
            }
        }
        let ctx = Context::default();
        crate::look::install_fonts_now(&ctx);
        let source = [2, 512];
        let options = Options { roi: Region { x: 0, y: 0, width: 2, height: 512 }, grounds: [0, 255], threshold: 0.05 };
        let bytes = (0..1024).flat_map(|i| [i as u8, (i >> 8) as u8, 31, (3 * i) as u8]).collect::<Vec<_>>();
        let proof =
            ground::prove(2, 512, &bytes, menrva_core::scientific_analysis::Encoding::SrgbStraightRgba8, options)
                .unwrap();
        let handles = textures(&ctx, &proof);
        let ids = handles.each_ref().map(TextureHandle::id);
        let plan = PreviewPlan::new(source, 600., 284., 18., 8., 1., TSTransform::IDENTITY).unwrap();
        let full = Rect::from_min_size(Pos2::ZERO, vec2(740., 800.));
        let mut time = 0.;
        let mut frame = |clip: Option<Rect>| {
            time += 1. / 60.;
            let mut height = 0.;
            let mut raw = RawInput { screen_rect: Some(full), time: Some(time), ..Default::default() };
            raw.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point = Some(1.);
            let out = ctx.run_ui(raw, |ui| {
                if let Some(clip) = clip {
                    ui.set_clip_rect(clip);
                }
                let before = ui.next_widget_position().y;
                STRIP_EDGE_CALLS.with(|n| n.set(0));
                plan.show(ui, [(&handles[0], "A"), (&handles[1], "B")]);
                height = ui.next_widget_position().y - before;
            });
            (out, height, STRIP_EDGE_CALLS.with(std::cell::Cell::get))
        };
        let (mut out, height, calls) = frame(None);
        assert_eq!(calls, 514);
        let bounds = texture_rects(&out, ids);
        let bounds = [bounds[0].unwrap(), bounds[1].unwrap()];
        for (i, rect) in bounds.into_iter().enumerate() {
            assert_eq!(rect.size(), vec2(1., 256.));
            let placement = Placement { origin: [rect.left() as i32, rect.top() as i32], rect };
            let former = former_strip_mesh(plan, &handles[i], placement).unwrap();
            let actual = out.shapes.iter().find_map(|s| find_mesh(&s.shape, ids[i])).unwrap();
            assert_mesh_bits(actual, &former);
            let uploads = out.textures_delta.set.get(&ids[i]).unwrap();
            assert_eq!(uploads.first().unwrap().options, TextureOptions::NEAREST);
            let egui::ImageData::Color(image) = &uploads.first().unwrap().image;
            assert_eq!(image.size, source);
            let expected = proof.previews[i].iter().map(|&[r, g, b]| Color32::from_rgb(r, g, b)).collect::<Vec<_>>();
            assert_eq!(image.pixels, expected);
        }
        out.textures_delta.clear();
        let partial = Rect::from_min_max(pos2(0., bounds[0].center().y), full.max);
        let (mut cut, clipped_height, calls) = frame(Some(partial));
        assert_eq!(calls, 0);
        assert_eq!(clipped_height, height);
        assert_eq!(texture_rects(&cut, ids), [None; 5]);
        cut.textures_delta.clear();
        let (mut restored, restored_height, calls) = frame(None);
        assert_eq!(calls, 514);
        assert_eq!(restored_height, height);
        let recovered = texture_rects(&restored, ids);
        assert_eq!([recovered[0].unwrap(), recovered[1].unwrap()], bounds);
        for &id in ids.iter().take(2) {
            let actual = restored.shapes.iter().find_map(|s| find_mesh(&s.shape, id)).unwrap();
            let before = out.shapes.iter().find_map(|s| find_mesh(&s.shape, id)).unwrap();
            assert_mesh_bits(actual, before);
            assert!(!restored.textures_delta.set.contains_key(&id));
        }
        restored.textures_delta.clear();
        eprintln!(
            "NATIVE GROUND STRIP ACTUAL COMPLETE PAIR, SOURCE TEXTURES AND CLIPPED ZERO-GEOMETRY LAYOUT EXECUTED"
        );
    }

    #[test]
    fn paired_backing_slim_legacy_subpixel_disappearance_and_aligned_extent() {
        // Actual old 512×1 fit at 360pt, ordinary 1px/pt. At this
        // admissible fractional local position it hits no device sample.
        let old_height = 360. / 512.;
        let old_top = 20.55_f32;
        assert!(!(old_top..old_top + old_height).contains(&20.5));
        assert!(!(old_top..old_top + old_height).contains(&21.5));
        let old_small = 50. / 512.;
        assert!(old_small < 0.1 && old_height < 1.);
        for (dims, want) in [([512, 1], [354, 1]), ([1, 512], [1, 354])] {
            let plan = PreviewPlan::new(dims, 740., 800., 18., 8., 1., TSTransform::IDENTITY).unwrap();
            assert_eq!(plan.extent, want);
            assert!(plan.thin_rounded);
            for (ppp, transform) in [
                (1., TSTransform::IDENTITY),
                (1.25, TSTransform::new(vec2(13.375, 7.44), 0.9)),
                (2., TSTransform::new(vec2(2.25, 8.125), 1.15)),
            ] {
                let plan = PreviewPlan::new(dims, 600., 420., 18., 8., ppp, transform).unwrap();
                let placements = [0.125, 0.125 + plan.slot_width + plan.gap].map(|x| {
                    plan.placement(Rect::from_min_size(pos2(x, 20.55), vec2(plan.slot_width, plan.image_height)))
                        .unwrap()
                });
                for p in placements {
                    let r = transform.mul_rect(p.rect);
                    let [x, y, w, h] = [r.left() * ppp, r.top() * ppp, r.width() * ppp, r.height() * ppp];
                    assert_eq!(x, p.origin[0] as f32);
                    assert_eq!(y, p.origin[1] as f32);
                    assert!((w - plan.extent[0] as f32).abs() < 0.001 && (h - plan.extent[1] as f32).abs() < 0.001);
                    assert_eq!(r.right() * ppp, (p.origin[0] + plan.extent[0]) as f32);
                    assert_eq!(r.bottom() * ppp, (p.origin[1] + plan.extent[1]) as f32);
                }
                assert!(plan.extent.into_iter().all(|n| n >= 1));
            }
        }
        // The exact sample-centre rule chooses the larger texel at the
        // old ambiguous boundary and covers the final edge.
        assert_eq!(
            (0..256).map(|i| nearest_index(i, 256, 512)).collect::<Vec<_>>(),
            (1_u64..512).step_by(2).collect::<Vec<_>>()
        );

        // Verify the bounded run end against the independent pixel-center
        // definition for downscale, enlargement and exact ties.
        for count in [1_u64, 2, 7, 512] {
            for dest in [1_u64, 17, 255, 256, 327, 674, 1023] {
                let mut i = 0;
                let mut covered = 0;
                let mut spans = 0;
                while i < dest {
                    let value = nearest_index(i, dest, count);
                    let end = (2 * dest * (value + 1)).saturating_sub(count).div_ceil(2 * count).min(dest);
                    assert!(end > i);
                    for at in i..end {
                        let independent = (((at as f64 + 0.5) / dest as f64) * count as f64).floor() as u64;
                        // For nonrepresentable rational exact ties, use the
                        // integer inequality rather than floating floor.
                        let numerator = (2 * at + 1) * count;
                        let exact = numerator / (2 * dest);
                        if numerator % (2 * dest) != 0 {
                            assert_eq!(independent, exact);
                        }
                        assert_eq!(value, exact);
                    }
                    covered += end - i;
                    spans += 1;
                    i = end;
                }
                assert_eq!(covered, dest);
                assert!(spans <= count);
            }
        }
        assert!(PreviewPlan::new([0, 1], 740., 800., 18., 8., 1., TSTransform::IDENTITY).is_none());
        assert!(PreviewPlan::new([512, 1], 3., 800., 18., 8., 1., TSTransform::IDENTITY).is_none());
        assert!(PreviewPlan::new([512, 1], 740., 18., 18., 8., 1., TSTransform::IDENTITY).is_none());
        eprintln!("NATIVE PAIRED BACKING SLIM FORMER NO-SAMPLE AND EXACT COMMON EXTENT EXECUTED");
    }

    #[test]
    fn paired_backing_ordinary_two_dimensional_preview_keeps_full_nearest_uv_mesh() {
        let ctx = Context::default();
        let options = Options { roi: Region { x: 0, y: 0, width: 4, height: 3 }, grounds: [0, 255], threshold: 0.05 };
        let source = [128, 128, 128, 255].repeat(12);
        let proof =
            ground::prove(4, 3, &source, menrva_core::scientific_analysis::Encoding::SrgbStraightRgba8, options)
                .unwrap();
        let handles = textures(&ctx, &proof);
        let plan = PreviewPlan::new([4, 3], 300., 300., 18., 8., 1., TSTransform::IDENTITY).unwrap();
        assert_eq!(plan.extent, [4, 3]);
        let slot = Rect::from_min_size(pos2(2.125, 7.25), vec2(plan.slot_width, plan.image_height));
        let p = plan.placement(slot).unwrap();
        for t in &handles {
            let mesh = plan.mesh(t, p).unwrap();
            assert_eq!(mesh.texture_id, t.id());
            assert_eq!(mesh.vertices.len(), 4);
            assert_eq!(
                mesh.vertices.iter().map(|v| v.uv).collect::<Vec<_>>(),
                [pos2(0., 0.), pos2(1., 0.), pos2(0., 1.), pos2(1., 1.)]
            );
        }
        let mut out = ctx.run_ui(RawInput::default(), |_| {});
        out.textures_delta.clear();
        eprintln!("NATIVE PAIRED BACKING ORDINARY EXACT SOURCE NEAREST IMAGE MESH EXECUTED");
    }

    fn texture_rects(out: &egui::FullOutput, ids: [egui::TextureId; 5]) -> [Option<Rect>; 5] {
        fn collect(shape: &egui::Shape, ids: [egui::TextureId; 5], rects: &mut [Option<Rect>; 5]) {
            match shape {
                egui::Shape::Mesh(m) => {
                    let Some(i) = ids.iter().position(|id| *id == m.texture_id) else {
                        return;
                    };
                    assert!(rects[i].is_none(), "one mesh per source derivative");
                    let mut min = pos2(f32::INFINITY, f32::INFINITY);
                    let mut max = pos2(f32::NEG_INFINITY, f32::NEG_INFINITY);
                    for v in &m.vertices {
                        min.x = min.x.min(v.pos.x);
                        min.y = min.y.min(v.pos.y);
                        max.x = max.x.max(v.pos.x);
                        max.y = max.y.max(v.pos.y);
                    }
                    assert_eq!(m.vertices.len() % 4, 0);
                    assert!(
                        m.vertices
                            .as_chunks::<4>()
                            .0
                            .iter()
                            .all(|q| q.iter().all(|v| v.uv == q[0].uv && v.color == Color32::WHITE)),
                        "slim map uses the actual texture and same original texel center in each span"
                    );
                    rects[i] = Some(Rect::from_min_max(min, max));
                }
                egui::Shape::Vec(children) => children.iter().for_each(|s| collect(s, ids, rects)),
                _ => {}
            }
        }
        let mut rects = [None; 5];
        for s in &out.shapes {
            collect(&s.shape, ids, &mut rects);
        }
        rects
    }
    fn gpu_pixels(
        gpu: &menrva_gpu::Gpu,
        ctx: &Context,
        mut out: egui::FullOutput,
        size_points: egui::Vec2,
    ) -> ([u32; 2], Vec<u8>) {
        use menrva_gpu::wgpu;
        let ppp = out.pixels_per_point;
        let size = [(size_points.x * ppp).round() as u32, (size_points.y * ppp).round() as u32];
        let format = wgpu::TextureFormat::Rgba8Unorm;
        let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("native paired backing slim preview pixels"), // i18n: literal — internal GPU label.
            size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let mut renderer = egui_wgpu::Renderer::new(&gpu.device, format, egui_wgpu::RendererOptions::default());
        for (id, deltas) in std::mem::take(&mut out.textures_delta.set) {
            for d in &deltas {
                crate::interface_pass::upload(&mut renderer, gpu, id, d);
            }
        }
        out.textures_delta.clear();
        let jobs = ctx.tessellate(out.shapes, ppp);
        let screen = egui_wgpu::ScreenDescriptor { size_in_pixels: size, pixels_per_point: ppp };
        let view = target.create_view(&Default::default());
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        let uploads = crate::interface_pass::record(
            &mut renderer,
            gpu,
            &mut encoder,
            &view,
            wgpu::LoadOp::Clear(wgpu::Color::BLACK),
            &jobs,
            &screen,
        )
        .expect("native paired backing interface readback"); // i18n: literal — native test diagnostic.
        gpu.queue.submit(uploads.into_iter().chain([encoder.finish()]));
        (size, menrva_gpu::read_texture(gpu, &target, size[0], size[1]).unwrap())
    }
    #[test]
    fn scientific_ground_native_slim_actual_worker_textures_aligned_pixels_and_partial_refusal() {
        use menrva_gpu::Gpu;
        let gpu = Gpu::headless().expect("actual native GPU for paired backing textures");
        let screen = vec2(560., 1440.);
        let full = Rect::from_min_size(Pos2::ZERO, screen);
        let ppp = 1.25;
        let transform = TSTransform::new(vec2(13.375, 7.44), 0.9);
        for dims in [[512_u32, 1_u32], [1, 512]] {
            let session = CanvasSession::new(4, 4);
            let bytes = (0..512)
                .flat_map(|i| match i % 5 {
                    0 => [128, 128, 128, 255],
                    1 => [99, 240, 72, 0],
                    2 => [255, 0, 0, 128],
                    3 => [0, 0, 0, 255],
                    _ => [255, 255, 255, 255],
                })
                .collect::<Vec<_>>();
            let image = image::RgbaImage::from_raw(dims[0], dims[1], bytes.clone()).unwrap();
            let mut png = std::io::Cursor::new(Vec::new());
            image.write_to(&mut png, image::ImageFormat::Png).unwrap();
            session.set_reference_picture(png.into_inner());
            let source = Arc::new(session.scientific_snapshot(ScientificSource::Reference(0)).unwrap());
            assert_eq!([source.pixels.width, source.pixels.height], dims);
            assert_eq!(source.pixels.rgba, bytes);
            let before = (session.color(), session.profile(), session.edits(), session.info().revision);
            let ctx = Context::default();
            crate::look::install_fonts_now(&ctx);
            let mut state = GroundPanel::default();
            let mut time = 0.;
            let mut frame = |state: &mut GroundPanel, events, transform, clip: Option<Rect>| {
                time += 1. / 60.;
                let mut raw = RawInput { screen_rect: Some(full), time: Some(time), events, ..Default::default() };
                raw.viewports.get_mut(&egui::ViewportId::ROOT).unwrap().native_pixels_per_point = Some(ppp);
                ctx.run_ui(raw, |ui| {
                    ui.ctx().set_transform_layer(ui.layer_id(), transform);
                    if let Some(clip) = clip {
                        ui.set_clip_rect(clip);
                    }
                    state.show(ui, &source);
                })
            };
            let mut delta = egui::TexturesDelta::default();
            let mut out = frame(&mut state, vec![], TSTransform::IDENTITY, None);
            delta.append(std::mem::take(&mut out.textures_delta));
            let mut out = frame(&mut state, vec![], TSTransform::IDENTITY, None);
            delta.append(std::mem::take(&mut out.textures_delta));
            let at = state.calculate.unwrap().center();
            for pressed in [true, false] {
                let mut out = frame(
                    &mut state,
                    vec![
                        Event::PointerMoved(at),
                        Event::PointerButton {
                            pos: at,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers: Modifiers::NONE,
                        },
                    ],
                    TSTransform::IDENTITY,
                    None,
                );
                delta.append(std::mem::take(&mut out.textures_delta));
            }
            assert!(state.read.is_some() || state.ready.is_some());
            for _ in 0..100 {
                let mut out = frame(&mut state, vec![], TSTransform::IDENTITY, None);
                delta.append(std::mem::take(&mut out.textures_delta));
                if state.ready.is_some() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            let ready = state.ready.as_ref().expect("real native backing proof worker");
            let proof = ready.proof.clone();
            assert_eq!(proof.alpha, bytes.as_chunks::<4>().0.iter().map(|p| p[3]).collect::<Vec<_>>());
            assert_eq!(proof.x.total, (dims[0] - 1) * dims[1]);
            assert_eq!(proof.y.total, (dims[1] - 1) * dims[0]);
            assert_eq!(proof.empty + proof.partial + proof.opaque, 512);
            let codes = [
                proof.previews[0].iter().map(|&[r, g, b]| Color32::from_rgb(r, g, b)).collect::<Vec<_>>(),
                proof.previews[1].iter().map(|&[r, g, b]| Color32::from_rgb(r, g, b)).collect(),
                proof.alpha.iter().map(|&a| Color32::from_gray(a)).collect(),
                proof.right.iter().copied().map(ink).collect(),
                proof.down.iter().copied().map(ink).collect(),
            ];
            let ids = ready.textures.each_ref().map(TextureHandle::id);
            for (i, id) in ids.into_iter().enumerate() {
                let upload = delta.set.get(&id).unwrap().first().unwrap();
                let egui::ImageData::Color(image) = &upload.image;
                assert_eq!(image.size, dims.map(|v| v as usize));
                assert_eq!(image.pixels, codes[i]);
                assert_eq!(upload.options, TextureOptions::NEAREST);
            }
            let mut out = frame(&mut state, vec![], transform, None);
            delta.append(std::mem::take(&mut out.textures_delta));
            out.textures_delta = delta;
            let rects = texture_rects(&out, ids).map(|r| r.expect("complete full source preview texture"));
            let physical = rects.map(|r| {
                [r.left(), r.top(), r.right(), r.bottom()].map(|v| {
                    let p = v * ppp;
                    assert_eq!(p, p.round());
                    p as usize
                })
            });
            let extent = [physical[0][2] - physical[0][0], physical[0][3] - physical[0][1]];
            assert!(extent.into_iter().all(|n| n >= 1));
            assert_eq!(extent[usize::from(dims[0] != 1)], 1); // actual slim axis
            assert_eq!(physical[0][1], physical[1][1]);
            assert_eq!(physical[3][1], physical[4][1]);
            assert!(physical[0][2] < physical[1][0] && physical[3][2] < physical[4][0]);
            assert!(physical[0][3] < physical[2][1] && physical[2][3] < physical[3][1]);
            let (size, pixels) = gpu_pixels(&gpu, &ctx, out, screen);
            for (i, [l, t, r, b]) in physical.into_iter().enumerate() {
                assert_eq!([r - l, b - t], extent);
                assert!(r <= size[0] as usize && b <= size[1] as usize);
                for y in 0..extent[1] {
                    for x in 0..extent[0] {
                        // Independent integer center-to-source nearest mapping
                        // for each actual output pixel, including exact ties.
                        let sx = ((2 * x + 1) * dims[0] as usize) / (2 * extent[0]);
                        let sy = ((2 * y + 1) * dims[1] as usize) / (2 * extent[1]);
                        let expected = codes[i][sy * dims[0] as usize + sx].to_array();
                        let at = ((t + y) * size[0] as usize + l + x) * 4;
                        let actual = &pixels[at..at + 4];
                        assert_eq!(actual[3], 255);
                        assert!(
                            actual[..3].iter().zip(&expected[..3]).all(|(a, b)| a.abs_diff(*b) <= 1),
                            "source {dims:?} map {i} pixel {x},{y}: native {actual:?}, expected {expected:?}"
                        );
                    }
                }
            }
            // Clip across the original A/B row. Keep the same source and
            // analytical proof, but no partial derivative presentation.
            let local = transform.inverse().mul_rect(rects[0]);
            let clip = Rect::from_min_size(pos2(0., local.center().y), vec2(screen.x, 600.));
            let mut cut = frame(&mut state, vec![], transform, Some(clip));
            let shown = texture_rects(&cut, ids);
            cut.textures_delta.clear();
            assert!(shown[0].is_none() && shown[1].is_none());
            assert_eq!(state.ready.as_ref().unwrap().proof, proof);
            let mut restored = frame(&mut state, vec![], transform, None);
            assert_eq!(texture_rects(&restored, ids), rects.map(Some));
            restored.textures_delta.clear();
            assert_eq!(state.ready.as_ref().unwrap().proof, proof);
            assert_eq!((session.color(), session.profile(), session.edits(), session.info().revision), before);
            assert_eq!(
                session.scientific_snapshot(ScientificSource::Reference(0)).unwrap().pixels.rgba,
                source.pixels.rgba
            );
        }
        assert_eq!(gpu.errors(), 0);
        eprintln!("NATIVE PAIRED BACKING 512X1 AND 1X512 REAL DERIVATIVES AND WGPU ALIGNED PIXEL READBACK EXECUTED");
    }

    #[test]
    fn scientific_ground_native_real_reference_compute_and_stale_nonmutation() {
        let session = CanvasSession::new(4, 4);
        let image = image::RgbaImage::from_raw(3, 1, vec![128, 128, 128, 255, 99, 240, 72, 0, 255, 0, 0, 128]).unwrap();
        let mut png = std::io::Cursor::new(Vec::new());
        image.write_to(&mut png, image::ImageFormat::Png).unwrap();
        session.set_reference_picture(png.into_inner());
        let source = Arc::new(session.scientific_snapshot(ScientificSource::Reference(0)).unwrap());
        let before = session.info();
        let edits = session.edits();
        let layers = session.layers();
        let color = session.color();
        let profile = session.profile();
        let brush = session.current_brush();
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let mut state = GroundPanel::default();
        let mut time = 0.;
        let mut frame = |s: &mut GroundPanel, events: Vec<Event>| {
            time += 1. / 60.;
            ctx.run_ui(
                RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(960., 880.))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| s.show(ui, &source),
            )
        };
        frame(&mut state, vec![]).textures_delta.clear();
        frame(&mut state, vec![]).textures_delta.clear();
        let pos = state.calculate.unwrap().center();
        frame(&mut state, vec![Event::PointerMoved(pos)]).textures_delta.clear();
        let button = |pressed| {
            vec![Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE }]
        };
        frame(&mut state, button(true)).textures_delta.clear();
        frame(&mut state, button(false)).textures_delta.clear();
        assert!(state.read.is_some(), "actual native Compute control must start the worker");
        let mut witnessed = false;
        for _ in 0..100 {
            let mut output = frame(&mut state, vec![]);
            if let Some(r) = &state.ready {
                assert_eq!(r.proof.alpha, [255, 0, 128]);
                assert_eq!(r.proof.x.reversed, 2);
                let target = r.textures[1].id();
                let (_, delta) = output
                    .textures_delta
                    .set
                    .iter()
                    .find(|(i, _)| **i == target)
                    .expect("actual proof texture must upload");
                let egui::ImageData::Color(p) = &delta.first().unwrap().image;
                let expected =
                    r.proof.previews[1].iter().map(|&[r, g, b]| Color32::from_rgb(r, g, b)).collect::<Vec<_>>();
                assert_eq!(p.pixels, expected);
                output.textures_delta.clear();
                witnessed = true;
                break;
            }
            output.textures_delta.clear();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(witnessed, "worker must finish bounded actual real-reference proof");
        state.grounds[0] = 128;
        frame(&mut state, vec![]).textures_delta.clear();
        assert!(state.ready.is_none());
        assert_eq!(
            session.scientific_snapshot(ScientificSource::Reference(0)).unwrap().pixels.rgba,
            source.pixels.rgba
        );
        let after = session.info();
        assert_eq!(
            (after.revision, after.opacity, after.can_undo, after.can_redo),
            (before.revision, before.opacity, before.can_undo, before.can_redo)
        );
        assert_eq!(session.edits(), edits);
        assert_eq!(session.layers(), layers);
        assert_eq!(session.color(), color);
        assert_eq!(session.profile(), profile);
        assert_eq!(session.current_brush(), brush);
    }
}
