//! Original discrete Munsell color-tree, horizontal section and opposing
//! hue section, drawn from the exact admitted renotation topology. Not an
//! HSV sphere, continuous gamut surface, historic plate reproduction, or
//! claim of physical sample appearance.
mod range;
use super::{FOOTER, MunsellPicker, control, describe, of_hex, srgb};
use crate::look::{Weight, argb, text_in};
use crate::panel::PANEL_TITLE;
use egui::{Align2, Color32, Id, Key, Modifiers, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};
use procraft_core::{
    munsell::{
        MunsellChip, chips, hue_label, notation,
        solid::{self, Filter, Solid},
    },
    tr,
};
use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum View {
    #[default]
    Tree,
    Slice,
    Section,
    Range,
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct Camera {
    yaw: f32,
    tilt: f32,
}
impl Default for Camera {
    fn default() -> Self {
        Self { yaw: 0.43, tilt: 0.48 }
    }
}
impl Camera {
    fn rotate(&mut self, horizontal: f32, vertical: f32) {
        if horizontal.is_finite() && vertical.is_finite() {
            self.yaw = (self.yaw + horizontal).rem_euclid(TAU);
            self.tilt = (self.tilt + vertical).clamp(-1.12, 1.12);
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
struct ViewKey {
    plot: Rect,
    view: View,
    filter: Filter,
    all_hues: bool,
    active: Option<u8>,
    slice: u8,
    meridian: u8,
    camera: Camera,
}

const MAJORS: [u8; 10] = [1, 5, 9, 13, 17, 21, 25, 29, 33, 37];
const VALUE_STEP: u8 = 10;
fn major(h: u8) -> bool {
    h % 4 == 1
}
fn theta(h: u8) -> f32 {
    ((solid::hue_units(h).unwrap_or(5.) as f32) - 5.) * TAU / 100.
}
fn polar(h: u8, c: f32) -> (f32, f32) {
    let (s, co) = theta(h).sin_cos();
    (c * co, c * s)
}
fn admitted(source: &Solid, index: usize, filter: Filter) -> bool {
    chips().get(index).and_then(|c| source.cell(c.hue, c.value_tenths, c.chroma)).is_some_and(|v| v.matches(filter))
}
fn neutral(source: &Solid, v: u8) -> Option<usize> {
    source.cell(None, v, 0)?.index()
}
fn max_chroma(source: &Solid) -> u8 {
    source.landscape().into_iter().filter_map(|(_, _, r)| r.source_max).max().unwrap_or(1).max(1)
}
fn slice_max(source: &Solid, v: u8) -> u8 {
    (0..40).filter_map(|h| source.ray(h, v)?.source_max).max().unwrap_or(1).max(1)
}
fn section_max(source: &Solid, hue: u8) -> u8 {
    [hue, (hue + 20) % 40]
        .into_iter()
        .flat_map(|h| (0..=100).step_by(10).filter_map(move |v| source.ray(h, v)?.source_max))
        .max()
        .unwrap_or(1)
        .max(1)
}
fn fmt_value(v: u8) -> String {
    if v % 10 == 0 { (v / 10).to_string() } else { format!("{}.{}", v / 10, v % 10) }
}

#[derive(Clone, Copy)]
struct Line {
    a: Pos2,
    b: Pos2,
    weight: f32,
    strong: bool,
}
struct Legend {
    at: Pos2,
    text: String,
}
struct Mark {
    index: usize,
    center: Pos2,
    corners: [Pos2; 4],
    depth: f32,
}
fn bbox(corners: &[Pos2; 4]) -> Rect {
    let (min, max) = corners
        .iter()
        .fold((pos2(f32::INFINITY, f32::INFINITY), pos2(f32::NEG_INFINITY, f32::NEG_INFINITY)), |(lo, hi), p| {
            (pos2(lo.x.min(p.x), lo.y.min(p.y)), pos2(hi.x.max(p.x), hi.y.max(p.y)))
        });
    Rect::from_min_max(min, max)
}
fn square(index: usize, p: Pos2, size: f32, depth: f32) -> Mark {
    let r = Rect::from_center_size(p, vec2(size, size));
    Mark { index, center: p, corners: [r.left_top(), r.right_top(), r.right_bottom(), r.left_bottom()], depth }
}
impl Mark {
    fn hit(&self, p: Pos2) -> bool {
        // Degenerate edge-on projection still has a small explicit sample
        // point; no picking from a filled surface or nearest missing cell.
        let b = bbox(&self.corners);
        if b.width() < 1.1 || b.height() < 1.1 {
            return self.center.distance(p) <= 2.5;
        }
        if !b.contains(p) {
            return false;
        }
        let mut positive = false;
        let mut negative = false;
        for (a, b) in self.corners.iter().zip(self.corners.iter().cycle().skip(1)).take(4) {
            let u = *b - *a;
            let v = p - *a;
            let z = u.x * v.y - u.y * v.x;
            positive |= z > 1e-5;
            negative |= z < -1e-5;
        }
        !(positive && negative)
    }
}
#[derive(Default)]
struct Geometry {
    marks: Vec<Mark>,
    lines: Vec<Line>,
    labels: Vec<Legend>,
    rings: Vec<(Pos2, f32)>,
    max_c: u8,
}
impl Geometry {
    fn line(&mut self, a: Pos2, b: Pos2, weight: f32, strong: bool) {
        self.lines.push(Line { a, b, weight, strong });
    }
    fn label(&mut self, at: Pos2, text: impl Into<String>) {
        self.labels.push(Legend { at, text: text.into() });
    }
    fn hit(&self, p: Pos2) -> Option<usize> {
        // Match visible paint order. A transparent out-of-gamut cell must
        // not steal a click on a filled sample visible through its interior.
        // Its own outline/cross remains selectable; its interior is a
        // fallback only where there is no visible filled mark behind it.
        let mut hollow = None;
        for m in self.marks.iter().rev().filter(|m| m.hit(p)) {
            let Some(chip) = chips().get(m.index) else {
                continue;
            };
            if chip.in_gamut {
                return Some(m.index);
            }
            if hollow.is_none() {
                hollow = Some(m.index);
            }
            let b = bbox(&m.corners);
            let distance = |a: Pos2, b: Pos2| {
                let d = b - a;
                let t = if d.length_sq() > 1e-9 { ((p - a).dot(d) / d.length_sq()).clamp(0., 1.) } else { 0. };
                p.distance(a + d * t)
            };
            let [a, b0, c, d] = m.corners;
            if b.width().min(b.height()) < 3.5
                || [(a, b0), (b0, c), (c, d), (d, a)].into_iter().any(|(x, y)| distance(x, y) <= 0.8)
                || (b.width().min(b.height()) > 5.5
                    && [(a, c), (b0, d)].into_iter().any(|(x, y)| distance(x, y) <= 0.7))
            {
                return Some(m.index);
            }
        }
        hollow
    }
    fn contains(&self, index: usize) -> bool {
        self.marks.iter().any(|m| m.index == index)
    }
}
struct TreeProjection {
    center: Pos2,
    scale: f32,
    radial: f32,
    camera: Camera,
}
impl TreeProjection {
    fn new(plot: Rect, camera: Camera, max: u8, source: &Solid, hues: &[u8]) -> Self {
        // Fit the actual projected source extents, not a hypothetical
        // cylinder extending maximum chroma to every value. Always use
        // the unfiltered source so a gamut toggle never distorts scale.
        let mut projector = Self { center: Pos2::ZERO, scale: 1., radial: 1. / f32::from(max.max(1)), camera };
        let mut lo = pos2(f32::INFINITY, f32::INFINITY);
        let mut hi = pos2(f32::NEG_INFINITY, f32::NEG_INFINITY);
        let mut include = |p: Pos2| {
            lo = pos2(lo.x.min(p.x), lo.y.min(p.y));
            hi = pos2(hi.x.max(p.x), hi.y.max(p.y));
        };
        let (sp, cp) = camera.tilt.sin_cos();
        // Bound each actual value tier across every yaw, not the entire
        // theoretical cylinder or the camera's momentary projected width.
        // The neutral axis stays stationary when rotating around it.
        let mut tier = |v: f32, c: f32| {
            let y = -cp * (v - 50.) / 50. * 0.72;
            let r = c * projector.radial;
            include(pos2(-r, y - sp.abs() * r));
            include(pos2(r, y + sp.abs() * r));
        };
        for v in [0., 100.] {
            tier(v, 0.);
        }
        for v in (10..100).step_by(10) {
            if let Some(c) = hues.iter().filter_map(|&h| source.ray(h, v)?.source_max).max() {
                for dv in [-3.35, 3.35] {
                    tier(f32::from(v) + dv, f32::from(c) + 0.76);
                }
            }
        }
        // The schematic hue labels also have a fixed yaw-independent extent.
        tier(50., f32::from(max) * 1.04);
        let span = hi - lo;
        let sx = (plot.width() - 40.).max(8.) / span.x.max(0.1);
        let sy = (plot.height() - 18.).max(8.) / span.y.max(0.1);
        projector.scale = sx.min(sy);
        projector.center = plot.center() - (lo.to_vec2() + hi.to_vec2()) * (0.5 * projector.scale);
        projector
    }
    fn point(&self, hue: Option<u8>, c: f32, v: f32) -> (Pos2, f32) {
        let (x, z) = hue.map_or((0., 0.), |h| polar(h, c * self.radial));
        let y = (v - 50.) / 50. * 0.72;
        let (sy, cy) = self.camera.yaw.sin_cos();
        let (sp, cp) = self.camera.tilt.sin_cos();
        let u = cy * x + sy * z;
        let d = -sy * x + cy * z;
        (self.center + vec2(u, -cp * y + sp * d) * self.scale, cp * d + sp * y)
    }
}
fn tree(source: &Solid, k: ViewKey) -> Geometry {
    let max = max_chroma(source);
    let mut hues: Vec<u8> = if k.all_hues { (0..40).collect() } else { MAJORS.to_vec() };
    if let Some(h) = k.active
        && !hues.contains(&h)
    {
        hues.push(h);
    }
    hues.sort_unstable();
    let proj = TreeProjection::new(k.plot, k.camera, max, source, &hues);
    let mut g = Geometry { max_c: max, ..Default::default() };
    let axis = |v: f32| proj.point(None, 0., v).0;
    g.line(axis(0.), axis(100.), 1.65, true);
    for v in (0..=100).step_by(10) {
        let y = f32::from(v);
        let p = axis(y);
        g.line(p - vec2(4., 0.), p + vec2(4., 0.), 0.8, true);
        if v % 50 == 0 || k.plot.height() >= 200. {
            g.label(pos2(k.plot.left() + 13., p.y), format!("N{}", fmt_value(v)));
        }
        if let Some(id) = neutral(source, v)
            && admitted(source, id, k.filter)
        {
            g.marks.push(square(id, p, (proj.scale * 0.07).clamp(3., 8.), proj.point(None, 0., y).1));
        }
    }
    // Unequal branch lengths come from every real ray boundary. No
    // extrapolation across absent rays or swatch value levels.
    for &h in &hues {
        for v in (10..100).step_by(10) {
            if let Some(ray) = source.ray(h, v)
                && let Some(mc) = ray.source_max
            {
                let p = proj.point(Some(h), f32::from(mc), f32::from(v)).0;
                g.line(axis(f32::from(v)), p, if k.active == Some(h) { 1.0 } else { 0.5 }, k.active == Some(h));
            }
        }
        // Label the ten canonical major axes, and the actual selected
        // intermediate leaf. Attach label to an actual outer sample at V5.
        if (major(h) || k.active == Some(h))
            && let Some(ray) = source.ray(h, 50)
            && let Some(mc) = ray.source_max
        {
            let _actual_extent = mc;
            // Labels sit on a schematic outer hue-direction guide radius,
            // not on a fictitious sample or interpolated surface.
            let p = proj.point(Some(h), f32::from(max) * 1.04, 50.).0;
            g.label(p, hue_label(h));
        }
        for id in source.leaf(h, k.filter) {
            let Some(c) = chips().get(id) else {
                continue;
            };
            if c.hue != Some(h) {
                continue;
            }
            let v = f32::from(c.value_tenths);
            let ch = f32::from(c.chroma);
            let point = |dc: f32, dv: f32| proj.point(Some(h), ch + dc, v + dv).0;
            let (center, depth) = proj.point(Some(h), ch, v);
            let corners = [point(-0.76, -3.35), point(0.76, -3.35), point(0.76, 3.35), point(-0.76, 3.35)];
            g.marks.push(Mark { index: id, center, corners, depth });
        }
    }
    // Depth order is deterministic; exact frontmost painted mark wins.
    g.marks.sort_by(|a, b| a.depth.total_cmp(&b.depth).then_with(|| a.index.cmp(&b.index)));
    g
}
fn slice(source: &Solid, k: ViewKey) -> Geometry {
    // Fit to the exact source extent of this slice, independent of the
    // display filter. The current numeric C extent always accompanies it.
    let max = slice_max(source, k.slice);
    let center = k.plot.center();
    let radius = (k.plot.width().min(k.plot.height()) * 0.5 - 15.).max(5.);
    let scale = radius / f32::from(max);
    let point = |angle: f32, chroma: f32| center + vec2(angle.cos(), -angle.sin()) * (chroma * scale);
    let mut g = Geometry { max_c: max, ..Default::default() };
    if max > 1 {
        let step = if max > 24 { 8 } else { 4 };
        for c in (step..=max).step_by(usize::from(step)) {
            g.rings.push((center, f32::from(c) * scale));
            g.label(center + vec2(0., -(f32::from(c) * scale)), c.to_string());
        }
    }
    for h in 0..40 {
        let ang = theta(h);
        if let Some(ray) = source.ray(h, k.slice)
            && let Some(mc) = ray.source_max
        {
            g.line(center, point(ang, f32::from(mc)), if major(h) { 0.9 } else { 0.35 }, major(h));
        }
        if major(h) {
            g.label(point(ang, f32::from(max) + 9. / scale), hue_label(h));
        }
    }
    for id in source.slice(k.slice, k.filter) {
        let Some(c) = chips().get(id) else {
            continue;
        };
        let Some(h) = c.hue else {
            g.marks.push(square(id, center, (scale * 1.15).clamp(6., 14.), 1.));
            continue;
        };
        let ang = theta(h);
        let ch = f32::from(c.chroma);
        let lo = ch - 0.81;
        let hi = ch + 0.81;
        // Distinct discrete angular/radial sample cells and intentional
        // gutters, not a filled, interpolated polar color field.
        let half = TAU / 40. * 0.43;
        let corners = [point(ang - half, lo), point(ang - half, hi), point(ang + half, hi), point(ang + half, lo)];
        g.marks.push(Mark { index: id, center: point(ang, ch), corners, depth: 0. });
    }
    g
}
fn section(source: &Solid, k: ViewKey) -> Geometry {
    let max = section_max(source, k.meridian);
    let plot = k.plot.shrink2(vec2(17., 12.));
    let (sx, sy) = (plot.width().max(1.) / (2. * f32::from(max)), plot.height().max(1.) / 100.);
    let center = plot.center();
    let p = |c: f32, v: f32| center + vec2(c * sx, (50. - v) * sy);
    let opposite = (k.meridian + 20) % 40;
    let mut g = Geometry { max_c: max, ..Default::default() };
    g.line(p(0., 0.), p(0., 100.), 1.5, true);
    g.label(pos2(plot.left(), k.plot.top() + 5.), hue_label(opposite));
    g.label(pos2(plot.right(), k.plot.top() + 5.), hue_label(k.meridian));
    for v in (0..=100).step_by(10) {
        let vv = f32::from(v);
        if v % 20 == 0 || k.plot.height() >= 190. {
            g.label(p(0., vv) + vec2(-9., 0.), fmt_value(v));
        }
        for (h, sign) in [(opposite, -1.), (k.meridian, 1.)] {
            if let Some(ray) = source.ray(h, v)
                && let Some(mc) = ray.source_max
            {
                g.line(p(0., vv), p(f32::from(mc) * sign, vv), 0.55, false);
            }
        }
    }
    for id in source.meridian(k.meridian, k.filter) {
        let Some(c) = chips().get(id) else {
            continue;
        };
        let v = f32::from(c.value_tenths);
        let ch = f32::from(c.chroma) * if c.hue == Some(opposite) { -1. } else { 1. };
        let at = p(ch, v);
        if c.hue.is_none() {
            g.marks.push(square(id, at, (sx * 1.7).min(sy * 7.).clamp(3., 12.), 1.));
        } else {
            let corners = [p(ch - 0.82, v - 3.8), p(ch + 0.82, v - 3.8), p(ch + 0.82, v + 3.8), p(ch - 0.82, v + 3.8)];
            g.marks.push(Mark { index: id, center: at, corners, depth: 0. });
        }
    }
    g
}

pub(super) struct SolidState {
    pub(super) open: bool,
    view: View,
    filter: Filter,
    all_hues: bool,
    slice: u8,
    meridian: u8,
    camera: Camera,
    key: Option<ViewKey>,
    geometry: Geometry,
    range: range::RangeState,
    #[cfg(test)]
    plot: Rect,
}
impl Default for SolidState {
    fn default() -> Self {
        Self {
            open: false,
            view: View::Tree,
            filter: Filter::All,
            all_hues: false,
            slice: 50,
            meridian: 1,
            camera: Camera::default(),
            key: None,
            geometry: Geometry::default(),
            range: Default::default(),
            #[cfg(test)]
            plot: Rect::NOTHING,
        }
    }
}
enum Action {
    None,
    Atlas,
    Study,
    Nearest,
    Pick(usize),
    UseExact,
}
impl SolidState {
    fn begin(&mut self, candidate: Option<usize>) {
        self.open = true;
        self.location(candidate);
    }
    pub(super) fn location(&mut self, candidate: Option<usize>) {
        self.range.location(candidate);
        if let Some(c) = candidate.and_then(|i| chips().get(i)) {
            self.slice = c.value_tenths;
            if let Some(h) = c.hue {
                self.meridian = h;
            }
        }
    }
    fn step_slice(&mut self, up: bool) {
        self.slice =
            if up { self.slice.saturating_add(VALUE_STEP).min(100) } else { self.slice.saturating_sub(VALUE_STEP) };
    }
    fn step_meridian(&mut self, right: bool) {
        self.meridian = (self.meridian + if right { 1 } else { 39 }) % 40;
    }
    fn show(
        &mut self,
        ui: &mut Ui,
        rect: Rect,
        base: Id,
        candidate: Option<usize>,
        palettes: &procraft_core::Palettes,
    ) -> Action {
        let Some(source) = solid::solid() else {
            let back = Rect::from_min_size(rect.min, vec2(rect.width(), 26.));
            if control(ui, back, base.with("solid unavailable"), tr("Atlas · solid unavailable"), false, true).clicked()
            {
                return Action::Atlas;
            }
            return Action::None;
        };
        let ink = argb(PANEL_TITLE);
        let button = |col: usize, y: f32| {
            let row = rect.width() / if y == 0. { 6. } else { 5. };
            Rect::from_min_size(pos2(rect.left() + col as f32 * row, rect.top() + y), vec2((row - 1.).max(1.), 25.))
        };
        let mut answer = Action::None;
        if control(ui, button(0, 0.), base.with("back"), tr("Atlas"), false, true).clicked() {
            return Action::Atlas;
        }
        for (i, view, label) in [
            (1, View::Tree, tr("Tree")),
            (2, View::Slice, tr("Slice")),
            (3, View::Section, tr("Section")),
            (4, View::Range, tr("Range")),
        ] {
            if control(ui, button(i, 0.), base.with(("view", i)), label, self.view == view, true).clicked()
                && self.view != view
            {
                self.view = view;
                if view == View::Range {
                    self.range.location(candidate);
                }
                if let Some(c) = candidate.and_then(|i| chips().get(i)) {
                    if view == View::Slice {
                        self.slice = c.value_tenths;
                    }
                    if view == View::Section
                        && let Some(h) = c.hue
                    {
                        self.meridian = h;
                    }
                }
            }
        }
        if control(ui, button(5, 0.), base.with("study"), tr("Study"), false, candidate.is_some()).clicked() {
            return Action::Study;
        }
        if self.view == View::Range {
            return self.range.show(ui, rect, base.with("range study"), candidate, palettes);
        }
        for (i, flag, label) in
            [(0, Filter::All, tr("All")), (1, Filter::Displayable, tr("sRGB")), (2, Filter::Outside, tr("Outside"))]
        {
            if control(ui, button(i, 27.), base.with(("filter", i)), label, self.filter == flag, true).clicked() {
                self.filter = flag;
            }
        }
        match self.view {
            View::Tree => {
                let label = if self.all_hues { tr("40 hues") } else { tr("10 hues") };
                if control(ui, button(3, 27.), base.with("density"), label, self.all_hues, true)
                    .on_hover_text(tr("Toggle all forty hue leaves / ten major hues plus the staged leaf."))
                    .clicked()
                {
                    self.all_hues = !self.all_hues;
                }
                if control(ui, button(4, 27.), base.with("reset"), tr("Reset"), false, true).clicked() {
                    self.camera = Camera::default();
                }
            }
            View::Slice => {
                if control(ui, button(3, 27.), base.with("lower V"), "V−", false, self.slice > 0).clicked() {
                    self.step_slice(false);
                }
                if control(ui, button(4, 27.), base.with("higher V"), "V+", false, self.slice < 100).clicked() {
                    self.step_slice(true);
                }
            }
            View::Section => {
                if control(ui, button(3, 27.), base.with("lower H"), "H−", false, true).clicked() {
                    self.step_meridian(false);
                }
                if control(ui, button(4, 27.), base.with("higher H"), "H+", false, true).clicked() {
                    self.step_meridian(true);
                }
            }
            View::Range => return Action::None,
        }
        // Same old picker footprint. Three more explicit views; the
        // established original footer owns Copy/Use and clipped consent.
        let plot = Rect::from_min_max(
            pos2(rect.left() + 2., rect.top() + 54.),
            pos2(rect.right() - 2., (rect.bottom() - FOOTER - 31.).max(rect.top() + 55.)),
        );
        #[cfg(test)]
        {
            self.plot = plot;
        }
        let response = ui.interact(plot, base.with("plot"), Sense::click_and_drag());
        response.widget_info(|| {
            egui::WidgetInfo::selected(
                egui::Role::Button,
                true,
                false,
                tr("Munsell exact sample plot; arrows navigate, Shift+arrows rotate tree"),
            )
        });
        if self.view == View::Tree && response.dragged() {
            let d = response.drag_delta();
            self.camera.rotate(d.x * 0.012, d.y * 0.009);
            ui.ctx().request_repaint();
        }
        if response.has_focus() {
            let motion = ui.input_mut(|i| {
                [
                    (Key::ArrowLeft, -1., 0.),
                    (Key::ArrowRight, 1., 0.),
                    (Key::ArrowUp, 0., -1.),
                    (Key::ArrowDown, 0., 1.),
                ]
                .into_iter()
                .find_map(|(key, x, y)| i.consume_key(Modifiers::SHIFT, key).then_some((x, y)))
            });
            if let Some((x, y)) = motion {
                if self.view == View::Tree {
                    self.camera.rotate(x * TAU / 40., y * 0.10);
                }
            }
            if self.view == View::Slice {
                if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::PageUp)) {
                    self.step_slice(true);
                }
                if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::PageDown)) {
                    self.step_slice(false);
                }
            }
            if self.view == View::Section {
                if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::PageUp)) {
                    self.step_meridian(true);
                }
                if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::PageDown)) {
                    self.step_meridian(false);
                }
            }
        }
        let active = candidate.and_then(|i| chips().get(i)).and_then(|c| c.hue);
        let key = ViewKey {
            plot,
            view: self.view,
            filter: self.filter,
            all_hues: self.all_hues,
            active,
            slice: self.slice,
            meridian: self.meridian,
            camera: self.camera,
        };
        if self.key != Some(key) {
            self.geometry = match key.view {
                View::Tree => tree(source, key),
                View::Slice => slice(source, key),
                View::Section => section(source, key),
                View::Range => Geometry::default(),
            };
            self.key = Some(key);
        }
        if response.clicked() {
            response.request_focus();
            if let Some(p) = response.interact_pointer_pos()
                && let Some(i) = self.geometry.hit(p)
            {
                answer = Action::Pick(i);
            }
        }
        if response.has_focus() {
            let dir = ui.input_mut(|i| {
                [
                    (Key::ArrowLeft, Nav::Left),
                    (Key::ArrowRight, Nav::Right),
                    (Key::ArrowUp, Nav::Up),
                    (Key::ArrowDown, Nav::Down),
                ]
                .into_iter()
                .find_map(|(key, n)| i.consume_key(Modifiers::NONE, key).then_some(n))
            });
            if let Some(dir) = dir
                && let Some(i) = self.neighbor(candidate, dir)
            {
                answer = Action::Pick(i);
            }
            if self.view == View::Tree {
                let page = ui.input_mut(|i| {
                    [(Key::PageUp, Nav::Outer), (Key::PageDown, Nav::Inner)]
                        .into_iter()
                        .find_map(|(key, n)| i.consume_key(Modifiers::NONE, key).then_some(n))
                });
                if let Some(n) = page
                    && let Some(i) = self.neighbor(candidate, n)
                {
                    answer = Action::Pick(i);
                }
            }
            if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Enter))
                && matches!(answer, Action::None)
                && candidate.is_some_and(|id| self.geometry.contains(id))
            {
                answer = Action::UseExact;
            }
        }
        let p = ui.painter().with_clip_rect(plot.intersect(ui.clip_rect()));
        p.rect_filled(plot, 3., ui.visuals().extreme_bg_color);
        for (at, r) in &self.geometry.rings {
            p.circle_stroke(*at, *r, Stroke::new(0.5, ink.gamma_multiply(0.40)));
        }
        for line in &self.geometry.lines {
            p.line_segment(
                [line.a, line.b],
                Stroke::new(line.weight, ink.gamma_multiply(if line.strong { 0.65 } else { 0.30 })),
            );
        }
        for m in &self.geometry.marks {
            let Some(chip) = chips().get(m.index) else {
                continue;
            };
            let col = srgb(of_hex(chip.rgb));
            let bounds = bbox(&m.corners);
            let tiny = bounds.width() < 1.1 || bounds.height() < 1.1;
            if chip.in_gamut {
                if tiny {
                    p.circle_filled(m.center, 1.6, col);
                } else {
                    p.add(egui::Shape::convex_polygon(m.corners.to_vec(), col, Stroke::NONE));
                }
            } else {
                // Explicitly hollow source cells: the clipped RGB is a
                // border cue only, not a solid paint-sample match. On tiny
                // projected marks, a hollow ring replaces an illegible X.
                if tiny || bounds.width().min(bounds.height()) < 3.5 {
                    p.circle_stroke(m.center, 1.5, Stroke::new(0.85, col));
                } else {
                    p.add(egui::Shape::convex_polygon(m.corners.to_vec(), Color32::TRANSPARENT, Stroke::new(0.7, col)));
                    let [a, b, c, d] = m.corners;
                    if bounds.width().min(bounds.height()) > 5.5 {
                        p.line_segment([a, c], Stroke::new(0.55, Color32::WHITE.gamma_multiply(0.45)));
                        p.line_segment([b, d], Stroke::new(0.55, Color32::WHITE.gamma_multiply(0.45)));
                    }
                }
            }
        }
        if let Some(id) = candidate
            && let Some(m) = self.geometry.marks.iter().find(|m| m.index == id)
        {
            p.circle_stroke(m.center, 4.0, Stroke::new(3., Color32::BLACK));
            p.circle_stroke(m.center, 4.0, Stroke::new(1.2, Color32::WHITE));
        }
        let mut occupied: Vec<Rect> = Vec::new();
        for l in &self.geometry.labels {
            // Guide labels are not chips. In compact or edge-on views
            // suppress overlap instead of scribbling over the color tree.
            let at = pos2(
                l.at.x.clamp(plot.left() + 12., (plot.right() - 12.).max(plot.left() + 12.)),
                l.at.y.clamp(plot.top() + 5., (plot.bottom() - 5.).max(plot.top() + 5.)),
            );
            let bounds = Rect::from_center_size(at, vec2((l.text.chars().count() as f32 * 5.8 + 3.).min(32.), 11.5));
            if occupied.iter().any(|prior| prior.intersects(bounds)) {
                continue;
            }
            occupied.push(bounds);
            text_in(&p, at, Align2::CENTER_CENTER, &l.text, 9.0, Weight::Medium, ink, 32.);
        }
        if response.has_focus() {
            p.rect_stroke(plot, 3., Stroke::new(1., ink), StrokeKind::Inside);
        }
        if let Some(point) = ui.input(|i| i.pointer.hover_pos()).filter(|_| response.hovered())
            && let Some(i) = self.geometry.hit(point)
            && let Some(c) = chips().get(i)
        {
            response.on_hover_text(describe(c, &notation(c)));
        } else {
            response.on_hover_text(match self.view{
                View::Tree=>tr("Drag to rotate. Arrows: hue/value; Page Up/Down: chroma. Shift+arrows rotate. Enter uses displayable selected chip."),
                View::Slice=>tr("Click an actual sector. Arrows: hue/chroma; Page Up/Down: value slice. Enter uses displayable selected chip."),
                View::Section=>tr("Click an actual cell. Arrows: signed chroma/value; Page Up/Down: hue section. Enter uses displayable selected chip."),
                View::Range=>tr("Exact range map"),
            });
        }
        let desc = match self.view {
            View::Tree => format!("{} C0–{} · {}", tr("V0–10"), self.geometry.max_c, tr("drag to rotate")),
            View::Slice => {
                if self.geometry.max_c == 1 {
                    format!("V{} · {}", fmt_value(self.slice), tr("neutral only"))
                } else {
                    format!("V{} · C0–{} · {}", fmt_value(self.slice), self.geometry.max_c, tr("fixed V"))
                }
            }
            View::Section => format!(
                "{} / {} · C0–{}",
                hue_label((self.meridian + 20) % 40),
                hue_label(self.meridian),
                self.geometry.max_c
            ),
            View::Range => String::new(),
        };
        text_in(
            ui.painter(),
            pos2(rect.left() + 4., plot.bottom() + 8.),
            Align2::LEFT_CENTER,
            &desc,
            10.0,
            Weight::Medium,
            ink,
            rect.width() - 8.,
        );
        let status = if candidate.is_some_and(|id| !self.geometry.contains(id)) {
            tr("Staged sample outside view · hollow = outside sRGB")
        } else {
            tr("Exact chips · hollow = outside sRGB")
        };
        let near = Rect::from_min_size(pos2(rect.right() - 48., plot.bottom() + 14.), vec2(48., 16.));
        text_in(
            ui.painter(),
            pos2(rect.left() + 4., plot.bottom() + 22.),
            Align2::LEFT_CENTER,
            status,
            9.3,
            Weight::Regular,
            ink,
            rect.width() - 54.,
        );
        if control(ui, near, base.with("nearest"), tr("Nearest"), false, true).clicked() {
            answer = Action::Nearest;
        }
        answer
    }
    fn neighbor(&self, current: Option<usize>, nav: Nav) -> Option<usize> {
        let old = current.filter(|i| self.geometry.contains(*i)).and_then(|i| chips().get(i));
        let Some(old) = old else {
            return self.geometry.marks.iter().map(|m| m.index).min();
        };
        self.geometry
            .marks
            .iter()
            .filter_map(|m| {
                let c = chips().get(m.index)?;
                let cost = match self.view {
                    View::Tree => match nav {
                        Nav::Left | Nav::Right => hue_cost(old, c, nav == Nav::Right),
                        Nav::Up | Nav::Down => value_cost(old, c, nav == Nav::Up),
                        Nav::Outer | Nav::Inner => chroma_cost(old, c, nav == Nav::Outer, self.meridian),
                    },
                    View::Slice => match nav {
                        Nav::Left | Nav::Right => hue_cost(old, c, nav == Nav::Right),
                        Nav::Up | Nav::Down => chroma_cost(old, c, nav == Nav::Up, self.meridian),
                        _ => None,
                    },
                    View::Section => match nav {
                        Nav::Left | Nav::Right => {
                            if old.value_tenths != c.value_tenths {
                                return None;
                            }
                            signed_step(signed(old, self.meridian), signed(c, self.meridian), nav == Nav::Right)
                        }
                        Nav::Up | Nav::Down => value_cost(old, c, nav == Nav::Up),
                        _ => None,
                    },
                    View::Range => None,
                }?;
                Some((cost, m.index))
            })
            .min()
            .map(|(_, i)| i)
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Nav {
    Left,
    Right,
    Up,
    Down,
    Outer,
    Inner,
}
fn signed(c: &MunsellChip, h: u8) -> i16 {
    i16::from(c.chroma) * if c.hue == Some((h + 20) % 40) { -1 } else { 1 }
}
fn signed_step(a: i16, b: i16, up: bool) -> Option<u16> {
    ((up && b > a) || (!up && b < a)).then_some(a.abs_diff(b))
}
fn value_cost(a: &MunsellChip, b: &MunsellChip, up: bool) -> Option<u16> {
    if a.hue != b.hue || a.chroma != b.chroma {
        return None;
    }
    signed_step(i16::from(a.value_tenths), i16::from(b.value_tenths), up)
}
fn hue_cost(a: &MunsellChip, b: &MunsellChip, right: bool) -> Option<u16> {
    if a.value_tenths != b.value_tenths {
        return None;
    }
    let h = b.hue?;
    if let Some(old) = a.hue {
        if a.chroma != b.chroma || old == h {
            return None;
        }
        Some(u16::from(if right { (h + 40 - old) % 40 } else { (old + 40 - h) % 40 }))
    } else {
        // At a neutral axis there is no hue. Select one actual first
        // chromatic ring member, ordered from canonical beginning/end.
        Some(u16::from(b.chroma) * 40 + u16::from(if right { h } else { 39 - h }))
    }
}
fn chroma_cost(a: &MunsellChip, b: &MunsellChip, outer: bool, meridian: u8) -> Option<u16> {
    if a.value_tenths != b.value_tenths {
        return None;
    }
    if a.hue != b.hue && b.hue.is_some() && !(a.hue.is_none() && b.hue == Some(meridian)) {
        return None;
    }
    signed_step(i16::from(a.chroma), i16::from(b.chroma), outer)
}
pub(super) fn entry_rect(rect: Rect) -> Rect {
    Rect::from_min_size(pos2(rect.right() - 108., rect.top() + 54.), vec2(50., 27.))
}
impl MunsellPicker {
    pub(super) fn open_solid(&mut self) {
        self.solid.begin(self.candidate);
    }
    pub(super) fn show_solid(&mut self, ui: &mut Ui, rect: Rect, palettes: &procraft_core::Palettes) -> Option<u32> {
        let base = ui.scope_id().with("munsell solid");
        let mut result = None;
        match self.solid.show(ui, rect, base, self.candidate, palettes) {
            Action::None => {}
            Action::Atlas => {
                self.solid.open = false;
                self.reveal = true;
                return None;
            }
            Action::Study => {
                self.solid.open = false;
                self.open_study();
                return None;
            }
            Action::Nearest => self.center_nearest(),
            Action::Pick(id) => {
                if let Some(c) = chips().get(id) {
                    self.page(c.hue);
                    self.select(id);
                    // In a section the opposite leaf remains part of the
                    // exact same view; don't reverse its meridian on click.
                    self.reveal = true;
                }
            }
            Action::UseExact => {
                result = self.apply(false);
            }
        }
        self.footer(ui, rect, base).or(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Context, Event, PointerButton, RawInput};
    use procraft_core::Palettes;
    #[test]
    fn munsell_solid_hollow_marks_do_not_hide_visible_color_and_extent_is_filter_independent() {
        let in_id = chips().iter().position(|c| c.hue.is_some() && c.in_gamut).unwrap();
        let out_id = chips().iter().position(|c| !c.in_gamut).unwrap();
        let center = pos2(50., 50.);
        let geometry = Geometry {
            marks: vec![square(in_id, center, 20., 0.), square(out_id, center, 20., 1.)],
            ..Default::default()
        };
        assert_eq!(geometry.hit(pos2(53., 50.)), Some(in_id), "unpainted hollow interior reveals the filled mark");
        assert_eq!(geometry.hit(pos2(59.8, 50.)), Some(out_id), "visible hollow outline remains selectable");
        let source = solid::solid().unwrap();
        let plot = Rect::from_min_size(Pos2::ZERO, vec2(350., 280.));
        let mut k = ViewKey {
            plot,
            view: View::Tree,
            filter: Filter::All,
            all_hues: false,
            active: Some(1),
            slice: 50,
            meridian: 1,
            camera: Camera::default(),
        };
        let all = tree(source, k);
        k.filter = Filter::Displayable;
        let visible = tree(source, k);
        for m in &visible.marks {
            let old = all.marks.iter().find(|a| a.index == m.index).unwrap();
            assert_eq!(old.center, m.center, "source-fit projection is filter independent");
        }
        assert!(all.marks.iter().all(|m| plot.expand(1.).contains(m.center)));
    }
    #[test]
    fn munsell_solid_geometry_owns_all_exact_cells_without_interpolation() {
        let source = solid::solid().unwrap();
        let plot = Rect::from_min_size(pos2(10., 60.), vec2(320., 280.));
        let mut k = ViewKey {
            plot,
            view: View::Tree,
            filter: Filter::All,
            all_hues: true,
            active: Some(30),
            slice: 50,
            meridian: 30,
            camera: Camera::default(),
        };
        let tree_a = tree(source, k);
        let ids: std::collections::BTreeSet<_> = tree_a.marks.iter().map(|m| m.index).collect();
        assert_eq!(ids.len(), chips().len());
        assert_eq!(tree_a.marks.len(), chips().len(), "neutral axis not duplicated across 40 leaves");
        assert_eq!(tree_a.max_c, 38);
        assert!(tree_a.marks.iter().all(|m| plot.contains(m.center)));
        let far = procraft_core::munsell::lookup_notation("7.5PB 1/38").unwrap();
        assert!(ids.contains(&far));
        k.camera.rotate(0.7, 0.);
        let tree_b = tree(source, k);
        let at = |g: &Geometry, id: usize| g.marks.iter().find(|m| m.index == id).unwrap().center;
        assert_ne!(at(&tree_a, far), at(&tree_b, far));
        let n = neutral(source, 50).unwrap();
        assert_eq!(at(&tree_a, n), at(&tree_b, n), "yaw does not move neutral axis");
        k.view = View::Slice;
        for v in (0..=100).step_by(10) {
            k.slice = v;
            let actual = slice(source, k);
            let ids: std::collections::BTreeSet<_> = actual.marks.iter().map(|m| m.index).collect();
            assert_eq!(ids, source.slice(v, Filter::All).into_iter().collect());
            if v == 0 || v == 100 {
                assert_eq!(actual.marks.len(), 1, "endpoints are neutral only");
            }
            assert!(actual.marks.iter().all(|m| chips()[m.index].value_tenths == v));
        }
        k.view = View::Section;
        let actual = section(source, k);
        assert_eq!(
            actual.marks.iter().map(|m| m.index).collect::<std::collections::BTreeSet<_>>(),
            source.meridian(30, Filter::All).into_iter().collect()
        );
        assert!(actual.marks.iter().all(|m| matches!(chips()[m.index].hue, None | Some(30 | 10))));
        k.filter = Filter::Outside;
        let actual = section(source, k);
        assert!(actual.marks.iter().all(|m| !chips()[m.index].in_gamut));
        assert_eq!(actual.max_c, section_max(source, 30), "filter never changes source section scale");
    }
    #[test]
    fn munsell_native_solid_tree_slice_section_stage_rotate_filter_and_commit() {
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let file = std::env::temp_dir().join(format!("procraft-solid-ui-{}.json", std::process::id()));
        let palettes = Palettes::open(file.to_string_lossy().into_owned());
        let rgb = 0x35547B;
        let rect = Rect::from_min_size(pos2(16., 16.), vec2(350., 440.));
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(500., 550.));
        let mut p = MunsellPicker::default();
        let mut time = 0.;
        let mut run = |p: &mut MunsellPicker, events: Vec<Event>| {
            time += 1. / 60.;
            let mut selected = None;
            let mut out = ctx
                .run_ui(RawInput { screen_rect: Some(screen), time: Some(time), events, ..Default::default() }, |ui| {
                    selected = p.show(ui, rect, rgb, palettes.as_ref())
                });
            let shapes_present = !out.shapes.is_empty();
            out.textures_delta.clear();
            assert!(shapes_present);
            selected
        };
        let ptr = |pos: Pos2, pressed: bool| {
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: Modifiers::NONE },
            ]
        };
        let key = |key, pressed| {
            vec![Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers: Modifiers::NONE }]
        };
        for _ in 0..3 {
            assert_eq!(run(&mut p, vec![]), None);
        }
        let entry = entry_rect(rect).center();
        assert_eq!(run(&mut p, ptr(entry, true)), None);
        assert_eq!(run(&mut p, ptr(entry, false)), None);
        assert_eq!(run(&mut p, vec![]), None);
        assert!(p.solid.open);
        assert_eq!(p.solid.view, View::Tree);
        let choose = |p: &MunsellPicker, outside: bool| {
            p.solid
                .geometry
                .marks
                .iter()
                .find(|m| {
                    let c = &chips()[m.index];
                    c.hue.is_some()
                        && c.in_gamut != outside
                        && c.rgb != rgb
                        && p.solid.geometry.hit(m.center) == Some(m.index)
                        && p.solid.plot.contains(m.center)
                })
                .map(|m| (m.index, m.center))
                .expect("actual visible distinct atlas mark")
        };
        let (i, pos) = choose(&p, false);
        assert_eq!(run(&mut p, ptr(pos, true)), None);
        assert_eq!(run(&mut p, ptr(pos, false)), None);
        assert_eq!(p.candidate, Some(i));
        assert_eq!(p.current, Some(rgb));
        let camera = p.solid.camera;
        let start = p.solid.plot.center();
        let end = start + vec2(30., 11.);
        assert_eq!(run(&mut p, ptr(start, true)), None);
        assert_eq!(run(&mut p, vec![Event::PointerMoved(end)]), None);
        assert_eq!(run(&mut p, ptr(end, false)), None);
        assert_ne!(p.solid.camera, camera);
        assert_eq!(p.candidate, Some(i));
        let row = |col: usize, y: f32| {
            pos2(rect.left() + (col as f32 + 0.5) * rect.width() / if y == 0. { 6. } else { 5. }, rect.top() + y + 12.5)
        };
        let slice_button = row(2, 0.);
        assert_eq!(run(&mut p, ptr(slice_button, true)), None);
        assert_eq!(run(&mut p, ptr(slice_button, false)), None);
        assert_eq!(run(&mut p, vec![]), None);
        assert_eq!(p.solid.view, View::Slice);
        assert_eq!(p.solid.slice, chips()[i].value_tenths);
        assert!(p.solid.geometry.marks.iter().all(|m| chips()[m.index].value_tenths == p.solid.slice));
        let next = row(4, 27.);
        let old = p.solid.slice;
        assert_eq!(run(&mut p, ptr(next, true)), None);
        assert_eq!(run(&mut p, ptr(next, false)), None);
        assert_eq!(p.solid.slice, old + 10);
        assert_eq!(p.candidate, Some(i), "moving slice is a view only");
        let section = row(3, 0.);
        assert_eq!(run(&mut p, ptr(section, true)), None);
        assert_eq!(run(&mut p, ptr(section, false)), None);
        assert_eq!(run(&mut p, vec![]), None);
        assert_eq!(p.solid.view, View::Section);
        let h = p.solid.meridian;
        assert!(
            p.solid.geometry.marks.iter().all(|m| chips()[m.index].hue.is_none_or(|v| v == h || v == (h + 20) % 40))
        );
        let tree_button = row(1, 0.);
        assert_eq!(run(&mut p, ptr(tree_button, true)), None);
        assert_eq!(run(&mut p, ptr(tree_button, false)), None);
        let dense = row(3, 27.);
        assert_eq!(run(&mut p, ptr(dense, true)), None);
        assert_eq!(run(&mut p, ptr(dense, false)), None);
        let outside = row(2, 27.);
        assert_eq!(run(&mut p, ptr(outside, true)), None);
        assert_eq!(run(&mut p, ptr(outside, false)), None);
        assert_eq!(run(&mut p, vec![]), None);
        assert_eq!(p.solid.filter, Filter::Outside);
        assert!(p.solid.all_hues);
        assert!(p.solid.geometry.marks.iter().all(|m| !chips()[m.index].in_gamut));
        let (id, pos) = choose(&p, true);
        assert_eq!(run(&mut p, ptr(pos, true)), None);
        assert_eq!(run(&mut p, ptr(pos, false)), None);
        assert_eq!(p.candidate, Some(id));
        assert_eq!(p.current, Some(rgb));
        assert_eq!(run(&mut p, key(Key::Enter, true)), None, "never silently apply an out-of-gamut preview");
        assert_eq!(run(&mut p, key(Key::Enter, false)), None);
        let use_at = p.use_rect.unwrap().center();
        assert_eq!(run(&mut p, ptr(use_at, true)), None);
        assert_eq!(
            run(&mut p, ptr(use_at, false)),
            Some(chips()[id].rgb),
            "same explicit legacy clipped-approximation owner"
        );
        let _ = std::fs::remove_file(file);
    }
    /// Actual egui-wgpu headless rendering, not a reconstruction or a claim
    /// about physical color-chip accuracy. Like the existing optional app
    /// screenshot tests, emits only with an explicit output folder.
    #[test]
    #[ignore]
    fn dump_munsell_solid_native_widgets() {
        use procraft_gpu::{Gpu, wgpu};
        let Some(dir) = std::env::var_os("PROCRAFT_DUMP") else {
            return;
        };
        let output = std::path::PathBuf::from(dir);
        let gpu = match Gpu::headless_software().or_else(|_| Gpu::headless()) {
            Ok(gpu) => gpu,
            Err(e) => {
                eprintln!("NO_NATIVE_CAPTURE: {e}");
                return;
            }
        };
        let adapter = gpu.adapter.get_info();
        println!(
            "Munsell native egui-wgpu adapter: {} · {:?} · {:?}",
            adapter.name, adapter.backend, adapter.device_type
        );
        std::fs::create_dir_all(&output).unwrap();
        let file = std::env::temp_dir().join(format!("procraft-solid-dump-{}.json", std::process::id()));
        let palettes = Palettes::open(file.to_string_lossy().into_owned());
        let current = 0x35547B;
        let cases = [("5R 5/8", View::Tree), ("5Y 5/4", View::Slice), ("7.5PB 1/38", View::Section)];
        for (filename, w, h) in
            [("munsell-solid-native-docked.png", 350., 440.), ("munsell-solid-native-compact.png", 248., 290.)]
        {
            let gap = 20.;
            let width = w * 3. + gap * 4.;
            let height = h + gap * 2.;
            let scale = 2.0_f32;
            let size = [(width * scale) as u32, (height * scale) as u32];
            let format = wgpu::TextureFormat::Rgba8Unorm;
            let target = gpu.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("native Munsell widgets"),
                size: wgpu::Extent3d { width: size[0], height: size[1], depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let mut renderer = egui_wgpu::Renderer::new(&gpu.device, format, egui_wgpu::RendererOptions::default());
            let ctx = Context::default();
            crate::look::install_fonts_now(&ctx);
            ctx.set_theme(egui::Theme::Dark);
            ctx.set_pixels_per_point(scale);
            let mut pickers = cases.map(|(name, view)| {
                let mut p = MunsellPicker::default();
                p.sync(current);
                let id = procraft_core::munsell::lookup_notation(name).unwrap();
                p.page(chips()[id].hue);
                p.select(id);
                p.open_solid();
                p.solid.view = view;
                p
            });
            let pane = |i: usize| Rect::from_min_size(pos2(gap + i as f32 * (w + gap), gap), vec2(w, h));
            for frame in 0..4 {
                let mut commit = false;
                let mut out = ctx.run_ui(
                    RawInput {
                        screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(width, height))),
                        time: Some(f64::from(frame) / 60.),
                        ..Default::default()
                    },
                    |ui| {
                        for (i, p) in pickers.iter_mut().enumerate() {
                            let rect = pane(i);
                            // Same neutral dark popover shell used by the app;
                            // the actual widget supplies all content, controls,
                            // samples, labels, and explicit use/approx footer.
                            ui.painter().rect_filled(rect.expand(7.), 8., Color32::from_rgb(0x28, 0x2a, 0x2d));
                            ui.scope_builder(
                                egui::UiBuilder::new().id_salt(("native solid pane", i)).max_rect(rect),
                                |ui| {
                                    ui.set_clip_rect(rect.intersect(ui.clip_rect()));
                                    commit |= p.show(ui, rect, current, palettes.as_ref()).is_some();
                                },
                            );
                        }
                    },
                );
                for (id, deltas) in std::mem::take(&mut out.textures_delta.set) {
                    for delta in &deltas {
                        crate::interface_pass::upload(&mut renderer, &gpu, id, delta);
                    }
                }
                for id in std::mem::take(&mut out.textures_delta.free) {
                    renderer.free_texture(&id);
                }
                out.textures_delta.clear();
                assert!(!commit);
                assert!(!out.shapes.is_empty());
                assert!(pickers.iter().all(|p| p.current == Some(current) && !p.solid.geometry.marks.is_empty()));
                let jobs = ctx.tessellate(out.shapes, scale);
                let screen = egui_wgpu::ScreenDescriptor { size_in_pixels: size, pixels_per_point: scale };
                let view = target.create_view(&Default::default());
                let mut encoder = gpu
                    .device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: Some("native Munsell widgets") });
                let uploads = crate::interface_pass::record(
                    &mut renderer,
                    &gpu,
                    &mut encoder,
                    &view,
                    wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                    &jobs,
                    &screen,
                )
                .expect("actual interface GPU render");
                gpu.queue.submit(uploads.into_iter().chain([encoder.finish()]));
            }
            let pixels =
                procraft_gpu::read_texture(&gpu, &target, size[0], size[1]).expect("actual native RGBA readback");
            let picture = image::RgbaImage::from_raw(size[0], size[1], pixels).unwrap();
            for i in 0..3 {
                let r = pane(i);
                let crop = image::imageops::crop_imm(
                    &picture,
                    (r.left() * scale) as u32,
                    (r.top() * scale) as u32,
                    (w * scale) as u32,
                    (h * scale) as u32,
                );
                // Nonblank actual painted chromatic content in each owned
                // widget, not just a rendered shell or a successful read.
                let colored = crop
                    .to_image()
                    .pixels()
                    .filter(|p| {
                        let [r, g, b, a] = p.0;
                        a > 0 && r.max(g).max(b).saturating_sub(r.min(g).min(b)) > 20
                    })
                    .count();
                assert!(colored > 1000, "native pane {i} has no substantive color output: {colored}");
            }
            let path = output.join(filename);
            picture.save(&path).unwrap();
            println!("native widget capture {} · {}×{}", path.display(), size[0], size[1]);
        }
        let _ = std::fs::remove_file(file);
    }
    #[test]
    fn munsell_native_solid_compact_bounds_and_axis_source() {
        let ctx = Context::default();
        crate::look::install_fonts(&ctx);
        let file = std::env::temp_dir().join(format!("procraft-solid-compact-{}.json", std::process::id()));
        let palettes = Palettes::open(file.to_string_lossy().into_owned());
        let rgb = 0x9A3458;
        let rect = Rect::from_min_size(pos2(6., 6.), vec2(248., 290.));
        let mut p = MunsellPicker::default();
        p.sync(rgb);
        p.open_solid();
        for view in [View::Tree, View::Slice, View::Section] {
            p.solid.view = view;
            let mut selected = None;
            let mut output = ctx.run_ui(
                RawInput { screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(270., 320.))), ..Default::default() },
                |ui| selected = p.show(ui, rect, rgb, palettes.as_ref()),
            );
            let shapes_present = !output.shapes.is_empty();
            output.textures_delta.clear();
            assert_eq!(selected, None);
            assert!(shapes_present);
            assert!(rect.contains(p.solid.plot.min) && rect.contains(p.solid.plot.max));
            assert!(p.solid.plot.height() > 100.);
            assert!(p.solid.geometry.marks.iter().all(|m| p.solid.plot.contains(m.center)));
            assert_eq!(p.current, Some(rgb));
        }
        let _ = std::fs::remove_file(file);
    }
}
