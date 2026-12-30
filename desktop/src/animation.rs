//! Animation Assist's bar, as the Android app's (ui/AnimationUi.kt): Play, Settings and Add Frame
//! over the timeline of frames, the current one in the middle; its settings (playback, frames a
//! second, onion skins, the onion skins' colours) or the current frame's options stand on it.
//! Page Assist shows the same bar with pages.

use menrva_core::tr;

use std::collections::HashMap;
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use egui::emath::TSTransform;
use egui::{Align2, Color32, Id, LayerId, Order, Pos2, Rect, Sense, Stroke, TextureHandle, Ui, pos2, vec2};
use menrva_core::{
    AnimationPlayback, AnimationSettings, CanvasSession, DesktopAnimationPlayedSlots, DesktopAnimationSlots,
    DesktopAnimationSnapshot, DesktopAnimationTopology, FramePicture, Palettes, ScrollMotion, animation_next_due,
    animation_next_step, scroll_drag, scroll_drag_velocity, scroll_motion_relative, scroll_motion_relative_at,
};

use crate::colours::HarmonyKind;
use crate::compact_colours::{self, CompactColours};
use crate::icons;
use crate::look::{Look, Press, Themed, Weight, argb, cubic_bezier, pc, tap_or_hold, text};
use crate::panel::{self, PANEL_TITLE};

/// The bar is 657 wide on a wide window, 446 upright; 96 tall, 25 over the bottom edge.
const WIDE_BAR: f32 = 657.0;
const UPRIGHT_BAR: f32 = 446.0;
const BAR_HEIGHT: f32 = 96.0;
const BAR_GAP: f32 = 25.0;
/// Play's and Add Frame's inset from the bar's ends.
const BAR_INSET: f32 = 26.0;
const FRAME_HEIGHT: f32 = 40.0;
const BAR_FILL: Themed = Themed(0xFF2A2A2A, 0xFFE4E4E4);
const TRACK_FILL: Themed = Themed(0xFF474747, 0xFFD0D0D0);
const TRACK_EDGE: Themed = Themed(0xFF5C5C5C, 0xFFBDBDBD);
const BAR_INK: Themed = Themed(0xFFC5C5C5, 0xFF393939);
const FRAME_EDGE: u32 = 0xFF9A9A9A;
const HELD_FRAME: u32 = 0xFFA3A3A3;
const POPOVER_FILL: Themed = Themed(0xFF383838, 0xFFE6E6E6);
const GROUP: Themed = Themed(0x420C0C0C, 0xFFE8E8E8);
const ROW_LINE: u32 = 0x09FFFFFF;
const SLIDE_LABEL: Themed = Themed(0xFFC1C1C1, 0xFF3D3D3D);
const SLIDE_VALUE: Themed = Themed(0xFFEDEDED, 0xFF3D3D3D);
const SLIDE_TRACK: Themed = Themed(0xFF414141, 0xFFBEBEBE);
const SWATCH_RIM: u32 = 0xFF969696;
const MAX_ONION: u32 = 12;
const MAX_HOLD: u32 = 60;
/// The frames' pictures on the timeline, this many pixels on their long side; read again at most
/// this often while the artwork changes.
const FRAME_THUMB_SIDE: u32 = 96;
const THUMBS_AGAIN: Duration = Duration::from_millis(250);
/// A frame slides into the middle in this long.
const SLIDE: f32 = 0.35;
/// A 23 pt title's line.
const TITLE_LINE: f32 = 28.0;
/// The compact picker on the colours page: drawn 260 wide, shown 282 wide, in a body this tall.
const PICKER_SHOWN: f32 = 282.0;
const PICKER_BODY: f32 = 365.0;

/// An exact integer slot plus local fractional displacement. Interior
/// positions keep fraction in [0,1); only a rubber-banded edge uses a
/// larger signed offset. No absolute f32 slot or absolute f32 pixel offset.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct TrackPosition {
    anchor: u64,
    fraction: f64,
}

impl TrackPosition {
    fn exact(anchor: u64) -> Self {
        Self { anchor, fraction: 0.0 }
    }

    fn local(anchor: u64, displacement: f64, last: u64) -> Self {
        let displacement = if displacement.is_finite() { displacement } else { 0.0 };
        let whole = displacement.floor();
        let at = i128::from(anchor).saturating_add(whole as i128);
        let bounded = at.clamp(0, i128::from(last));
        Self { anchor: bounded as u64, fraction: (at - bounded) as f64 + (displacement - whole) }
    }

    fn index(self, delta: i128, max: u64) -> u64 {
        i128::from(self.anchor).saturating_add(delta).clamp(0, i128::from(max)) as u64
    }

    fn nearest(self, last: u64) -> u64 {
        self.index((self.fraction + 0.5).floor() as i128, last)
    }

    /// This difference is formed in integer space before any float
    /// conversion. Adjacent visible cards stay distinct near 2^24 and above.
    fn distance_to(self, slot: u64) -> f64 {
        (i128::from(slot) - i128::from(self.anchor)) as f64 - self.fraction
    }

    fn points(self, pitch: f32) -> f32 {
        (self.fraction * f64::from(pitch)) as f32
    }

    fn bounds(self, last: u64, pitch: f32) -> (f32, f32) {
        let pitch = f64::from(pitch);
        (-(self.anchor as f64 * pitch) as f32, (last.saturating_sub(self.anchor) as f64 * pitch) as f32)
    }

    /// If a very long gesture actually reaches an edge, anchor to the
    /// exact endpoint before recovering its local rubber-band displacement.
    fn from_points(anchor: u64, points: f32, pitch: f32, last: u64) -> Self {
        let (min, max) = Self::exact(anchor).bounds(last, pitch);
        let pitch = f64::from(pitch);
        if points <= min {
            Self::local(0, f64::from(points - min) / pitch, last)
        } else if points >= max {
            Self::local(last, f64::from(points - max) / pitch, last)
        } else {
            Self::local(anchor, f64::from(points) / pitch, last)
        }
    }

    fn slide_towards(self, to: u64, progress: f32, last: u64) -> Self {
        if progress >= 1.0 {
            return Self::exact(to.min(last));
        }
        Self::local(self.anchor, self.fraction + self.distance_to(to) * f64::from(progress), last)
    }

    /// Card-center distance for a visible intersection. Keep an extra slot
    /// on both sides below so the unchanged f32 card clipping test has the
    /// final say (including a partially visible first/last card).
    fn visible(self, len: u64, frame_width: f32, pitch: f32, track_width: f32) -> std::ops::Range<u64> {
        let radius = f64::from(track_width + frame_width) / (2.0 * f64::from(pitch)) + 1.0;
        let start = self.index((self.fraction - radius).floor() as i128, len);
        let end = self.index((self.fraction + radius).ceil() as i128 + 1, len);
        start..end
    }
}

#[derive(Clone, Copy)]
struct TrackCoast {
    anchor: u64,
    last: u64,
    pitch: f32,
    motion: ScrollMotion,
    since: f64,
}

impl TrackCoast {
    fn at(self, now: f64) -> (TrackPosition, bool) {
        let step = scroll_motion_relative_at(self.motion, (now - self.since) as f32);
        let position = TrackPosition::from_points(self.anchor, step.position, self.pitch, self.last);
        // Exact integer landing even if the local point product used by the
        // physics solver rounds fractionally at its snapped destination.
        (if step.done { TrackPosition::exact(position.nearest(self.last)) } else { position }, step.done)
    }
}

/// The timeline's motion, independent of the absolute held-place count.
#[derive(Default)]
struct Track {
    at: TrackPosition,
    /// Dragged by the pointer; the frame shown last as it passed the middle.
    dragging: bool,
    shown: Option<u64>,
    /// A frame chosen by a click, or a timeline released by a drag.
    slide: Option<(TrackPosition, u64, Instant)>,
    coast: Option<TrackCoast>,
    /// The frame it last settled on.
    focus: Option<u64>,
}

/// Playing: the timeline's places that play, in order (a background or foreground frame's left
/// out: they show with each), each one's frame, the place in them, the way it goes, and when the
/// next frame is due (none once a single pass has ended, its last frame still showing).
struct Playing {
    owner: Weak<CanvasSession>,
    topology: DesktopAnimationTopology,
    slots: DesktopAnimationPlayedSlots,
    at: u64,
    step: i32,
    due: Option<Instant>,
}

/// A thumbnail read belongs to one artwork, edit number and exact ordered frame list. Only
/// the pictures which were not ready are retried while that owner is unchanged.
struct ThumbRead {
    owner: Weak<CanvasSession>,
    edits: u64,
    frames: Vec<u64>,
    pending: Vec<u64>,
    at: Instant,
}

#[derive(Default)]
pub struct AnimationBar {
    /// Whether a plugin draws in-betweens: the frame options offer In-between.
    pub tweens: bool,
    /// The plugins' actions for the frame options, and the one tapped there, to run (with that
    /// frame's layer current).
    pub frame_actions: Vec<menrva_core::PluginAction>,
    pub run_action: Option<String>,
    settings_open: bool,
    options_open: bool,
    /// The onion skins' colours page, editing the colour after the current frame (else before).
    colours: Option<(bool, CompactColours)>,
    playing: Option<Playing>,
    track: Track,
    /// The frames' pictures, and their read/retry owner.
    thumbs: HashMap<u64, TextureHandle>,
    thumbs_read: Option<ThumbRead>,
    /// The frame and how far into its hold the timeline was last left, and its hold's slider held.
    held: (usize, u64),
    holding: bool,
}

/// Where frame `current` is among the timeline's `slots` (each frame's index, again for each frame
/// it is held), `held` being the frame and held place left on.
fn slot_of(slots: &DesktopAnimationSlots, current: usize, held: (usize, u64)) -> Option<u64> {
    let (first, places) = slots.first_and_count(current)?;
    Some(first + if held.0 == current { held.1.min(places.saturating_sub(1)) } else { 0 })
}

/// The existing ordinary u32 playback semantics are the reference. A
/// desktop-only compact timeline can also represent larger positions.
fn next_desktop_step(playback: AnimationPlayback, len: u64, at: u64, step: i32) -> Option<(u64, i32)> {
    if let (Ok(len), Ok(at)) = (u32::try_from(len), u32::try_from(at)) {
        return animation_next_step(playback, len, at, step).map(|next| (u64::from(next.at), next.step));
    }
    let step = if step < 0 { -1 } else { 1 };
    let next = if step < 0 { at.checked_sub(1) } else { at.checked_add(1) };
    if let Some(next) = next.filter(|&n| n < len) {
        return Some((next, step));
    }
    match playback {
        AnimationPlayback::Loop if len > 0 => Some((0, step)),
        AnimationPlayback::PingPong if len > 1 => {
            let back = if step < 0 { at.checked_add(1) } else { at.checked_sub(1) }?;
            Some((back, -step))
        }
        _ => None,
    }
}

/// What the bar did that the app shows (a message).
pub enum Said {
    NoRoom,
}

impl AnimationBar {
    /// The onion skins' colours have their hex keypad open: it takes the keys.
    pub fn takes_keys(&self) -> bool {
        self.colours.as_ref().is_some_and(|(_, c)| c.takes_keys())
    }

    /// Playing stops, menus close (Animation Assist went off, or a screen covers the bar).
    pub fn reset(&mut self, session: &CanvasSession) {
        self.stop(session);
        self.settings_open = false;
        self.options_open = false;
        self.colours = None;
    }

    fn stop(&mut self, session: &CanvasSession) {
        if let Some(playing) = self.playing.take() {
            if std::ptr::eq(playing.owner.as_ptr(), session) {
                session.set_play_frame(None);
            } else if let Some(previous) = playing.owner.upgrade() {
                previous.set_play_frame(None);
            }
        }
    }

    /// Shows the bar while Animation or Page Assist is on.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        look: &mut Look,
        session: &Arc<CanvasSession>,
        palettes: &Palettes,
        harmony: HarmonyKind,
    ) -> Option<Said> {
        let Some(snapshot) = session.desktop_animation_snapshot() else {
            if self.playing.is_some() || self.settings_open || self.options_open {
                self.reset(session);
            }
            return None;
        };
        let settings = &snapshot.settings;
        let frames = snapshot.topology.frames();
        let current = snapshot.current;
        let slots = &snapshot.slots;
        self.play_on(ctx, session, &snapshot);
        self.read_thumbs(ctx, session, frames);
        let screen = ctx.content_rect();
        let width = if screen.width() > screen.height() { WIDE_BAR } else { UPRIGHT_BAR };
        let bar = Rect::from_min_size(
            pos2(screen.center().x - width / 2.0, screen.bottom() - BAR_GAP - BAR_HEIGHT),
            vec2(width, BAR_HEIGHT),
        );
        let pages = settings.pages;
        let mut said = None;
        let mut settings_at = 0.0;
        egui::Area::new(Id::unique("animation bar")).fixed_pos(bar.min).order(Order::Middle).show(ctx, |ui| {
            // the whole bar takes its presses: none reach the canvas under it
            ui.allocate_rect(bar, Sense::click_and_drag());
            ui.painter().rect_filled(bar, 30, argb(BAR_FILL));
            let y = bar.top() + 8.0 + 15.0;
            let ink = argb(BAR_INK);
            let play = if pages {
                tr("Page Assist")
            } else if self.playing.is_some() {
                tr("Pause")
            } else {
                tr("Play")
            };
            let shown =
                text(ui.painter(), pos2(bar.left() + BAR_INSET, y), Align2::LEFT_CENTER, play, 17.0, Weight::Bold, ink);
            let tapped = |ui: &Ui, r: Rect, id: &str| {
                let row = Rect::from_min_max(pos2(r.left(), y - 15.0), pos2(r.right(), y + 15.0));
                ui.interact(row, ui.scope_id().with(id), Sense::click()).clicked()
            };
            if !pages && tapped(ui, shown, "play") {
                if self.playing.is_some() {
                    self.stop(session);
                } else {
                    self.play(ctx, session, &snapshot);
                }
            }
            let add = text(
                ui.painter(),
                pos2(bar.right() - BAR_INSET, y),
                Align2::RIGHT_CENTER,
                if pages { tr("New Page") } else { tr("Add Frame") },
                17.0,
                Weight::Regular,
                ink,
            );
            // tapped, a frame is added; held, the current one is duplicated
            let row = Rect::from_min_max(pos2(add.left(), y - 15.0), pos2(add.right(), y + 15.0));
            if let Some(press) = tap_or_hold(ui, row, ui.scope_id().with("add")) {
                self.stop(session);
                self.options_open = false;
                let made = match press {
                    Press::Tap => session.add_frame() != 0,
                    Press::Hold => current.and_then(|c| Some((c, *frames.get(c)?))).is_none_or(|(c, id)| {
                        // on a held place it splits there
                        let first = slots.first_and_count(c).map(|(first, _)| first);
                        match slot_of(slots, c, self.held).zip(first).map_or(0, |(at, first)| at - first) {
                            0 => session.duplicate_layer(id).is_some(),
                            place => {
                                u32::try_from(place).ok().and_then(|at| session.split_held_frame(id, at)).is_some()
                            }
                        }
                    }),
                };
                if !made {
                    said = Some(Said::NoRoom);
                }
            }
            if !pages {
                let at = pos2(add.left() - 23.0, y);
                let s = text(ui.painter(), at, Align2::RIGHT_CENTER, tr("Settings"), 17.0, Weight::Regular, ink);
                settings_at = s.center().x - bar.left();
                if tapped(ui, s, "settings") {
                    self.settings_open = !self.settings_open;
                    self.options_open = false;
                    self.colours = None;
                }
            }
            let track = Rect::from_min_size(bar.min + vec2(12.0, 42.0), vec2(width - 24.0, 44.0));
            self.timeline(ui, session, frames, slots, current, track);
        });
        // Escape closes the onion skins' colours, else the popover (the hex keypad takes it first)
        if (self.settings_open || self.options_open)
            && !self.colours.as_ref().is_some_and(|(_, c)| c.takes_escape())
            && crate::ui::escape(ctx)
            && self.colours.take().is_none()
        {
            self.settings_open = false;
            self.options_open = false;
        }
        if self.settings_open && !pages {
            let left = crate::panel::within(settings_at - 145.0, 0.0, width - 290.0);
            self.settings_popover(ctx, look, session, settings, bar, left, settings_at - left, palettes, harmony);
        } else if self.options_open
            && let Some(index) = current
        {
            let first = slots.first_and_count(index).map(|(first, _)| first);
            let place = slot_of(slots, index, self.held).zip(first).map_or(0, |(at, first)| at - first);
            self.options_popover(ctx, session, settings, frames, index, place, bar);
        }
        said
    }

    /// Playing goes on: the next frame shows when it is due.
    fn play_on(&mut self, ctx: &egui::Context, session: &Arc<CanvasSession>, snapshot: &DesktopAnimationSnapshot) {
        // Check before early due/one-shot exits: even a completed one-shot
        // retains its frame until stopped, so it cannot outlive its topology.
        if self.playing.as_ref().is_some_and(|p| {
            !std::ptr::eq(p.owner.as_ptr(), Arc::as_ptr(session))
                || p.topology != snapshot.topology
                || snapshot.settings.pages
        }) {
            self.stop(session);
            return;
        }
        let Some(p) = self.playing.as_mut() else { return };
        let Some(due) = p.due else { return };
        let settings = &snapshot.settings;
        let now = Instant::now();
        if now < due {
            ctx.request_repaint_after(due - now);
            return;
        }
        let len = p.slots.len();
        match next_desktop_step(settings.playback, len, p.at, p.step) {
            Some((at, step)) => {
                p.at = at;
                p.step = step;
                // on the beat, however late this frame came (#445)
                let late = now.saturating_duration_since(due).as_secs_f64() * 1000.0;
                let next_ms = animation_next_due(0.0, late, settings.fps).max(0.0);
                let next_due = due + Duration::from_secs_f64(next_ms / 1000.0);
                p.due = Some(next_due);
                ctx.request_repaint_after(next_due.saturating_duration_since(now));
            }
            // a single pass ends on its last frame, still shown
            None => p.due = None,
        }
        // The document may have changed since the snapshot while a plugin
        // or undo owned the session lock. Admission rechecks it atomically.
        if let Some((_, frame)) = p.slots.get(p.at)
            && !session.set_desktop_play_frame(&p.topology, frame)
        {
            self.stop(session);
        }
    }

    fn play(&mut self, ctx: &egui::Context, session: &Arc<CanvasSession>, snapshot: &DesktopAnimationSnapshot) {
        let settings = &snapshot.settings;
        if settings.pages {
            return;
        }
        let slots = snapshot.played_slots();
        let Some((_, first)) = slots.get(0) else { return };
        if !session.set_desktop_play_frame(&snapshot.topology, first) {
            return;
        }
        self.settings_open = false;
        self.options_open = false;
        self.colours = None;
        let due = Some(Instant::now() + frame_time(settings));
        self.playing = Some(Playing {
            owner: Arc::downgrade(session),
            topology: snapshot.topology.clone(),
            slots,
            at: 0,
            step: 1,
            due,
        });
        ctx.request_repaint_after(frame_time(settings));
    }

    /// The frames' pictures read again when the artwork changed (at most every so often).
    fn read_thumbs(&mut self, ctx: &egui::Context, session: &Arc<CanvasSession>, frames: &[u64]) {
        self.read_thumbs_with(ctx, session, frames, Instant::now, |id| session.frame_picture(id, FRAME_THUMB_SIDE));
    }

    fn read_thumbs_with(
        &mut self,
        ctx: &egui::Context,
        session: &Arc<CanvasSession>,
        frames: &[u64],
        mut clock: impl FnMut() -> Instant,
        mut picture: impl FnMut(u64) -> FramePicture,
    ) {
        let edits = session.edits();
        let now = clock();
        if self.thumbs_read.as_ref().is_some_and(|read| !std::ptr::eq(read.owner.as_ptr(), Arc::as_ptr(session))) {
            // Numeric layer IDs can recur in another artwork. Neither its pictures nor its
            // pending read timer belong to that new owner.
            self.thumbs.clear();
            self.thumbs_read = None;
        }
        let unchanged =
            self.thumbs_read.as_ref().is_some_and(|read| read.edits == edits && read.frames.as_slice() == frames);
        if let Some(read) = &self.thumbs_read {
            if unchanged && read.pending.is_empty() {
                return;
            }
            let wait = THUMBS_AGAIN.saturating_sub(now.saturating_duration_since(read.at));
            if !wait.is_zero() {
                ctx.request_repaint_after(wait);
                return;
            }
        }
        let read = self.thumbs_read.get_or_insert_with(|| ThumbRead {
            owner: Arc::downgrade(session),
            edits,
            frames: Vec::new(),
            pending: Vec::new(),
            at: now,
        });
        if !unchanged {
            self.thumbs.retain(|id, _| frames.contains(id));
            read.edits = edits;
            read.frames.clear();
            read.frames.extend_from_slice(frames);
            read.pending.clear();
            read.pending.extend_from_slice(frames);
        }
        // Retain only unresolved IDs, in frame order. Shown or definitely blank pictures need no
        // second render/readback/upload until the exact owner changes (#445).
        let thumbs = &mut self.thumbs;
        read.pending.retain(|&id| match picture(id) {
            FramePicture::Shown { picture: t } => {
                let image = egui::ColorImage::from_rgba_premultiplied([t.width as usize, t.height as usize], &t.rgba);
                thumbs.insert(id, ctx.load_texture(format!("frame {id}"), image, egui::TextureOptions::LINEAR));
                false
            }
            FramePicture::Blank => {
                thumbs.remove(&id);
                false
            }
            // none yet (the canvas not made, a stroke still laid): the one shown kept
            FramePicture::NotYet => true,
        });
        read.at = clock();
        if !read.pending.is_empty() {
            ctx.request_repaint_after(THUMBS_AGAIN);
        }
    }

    /// The frames in the rounded `track`, the current (or played) one in the middle with a blue
    /// line under it; each frame's card 40 tall and as wide as the canvas's shape makes it.
    /// Dragged, the track scrolls through the frames, each showing as it passes the middle; let
    /// go, it coasts and settles on a frame, which becomes the current one. A tap on a frame
    /// makes it current (on the current one, its options open).
    fn timeline(
        &mut self,
        ui: &Ui,
        session: &CanvasSession,
        frames: &[u64],
        slots: &DesktopAnimationSlots,
        current: Option<usize>,
        track: Rect,
    ) {
        let last = slots.len().saturating_sub(1);
        let slot = current.and_then(|c| slot_of(slots, c, self.held));
        let playing = self.playing.as_ref().and_then(|p| p.slots.get(p.at)).map(|(slot, _)| slot);
        let focus = playing.or(slot).unwrap_or(0);
        let info = session.info();
        let aspect = if info.width > 0 && info.height > 0 {
            (info.width as f32 / info.height as f32).clamp(0.25, 2.0)
        } else {
            0.66
        };
        let frame_width = FRAME_HEIGHT * aspect + 1.0;
        let pitch = frame_width + 1.0;
        let t = &mut self.track;
        // An old coast was admitted against its exact bounds. A changed
        // hold count cannot let its old endpoint overwrite the new selection.
        if t.coast.is_some_and(|coast| coast.last != last) {
            t.coast = None;
            t.focus = None;
            t.shown = None;
            session.set_play_frame(None);
        }
        if t.at.anchor > last {
            t.at = TrackPosition::exact(last);
        }
        // played frames step; a frame chosen or added slides into the middle (a drag takes over)
        if !t.dragging && t.coast.is_none() && t.focus != Some(focus) {
            if self.playing.is_some() || t.focus.is_none() {
                t.at = TrackPosition::exact(focus);
                t.slide = None;
            } else if t.slide.is_none_or(|(_, to, _)| to != focus) {
                t.slide = Some((t.at, focus, Instant::now()));
            }
            t.focus = Some(focus);
        }
        let response = ui.interact(track, ui.scope_id().with("timeline"), Sense::click_and_drag());
        let scrub = |t: &mut Track, to: TrackPosition| {
            t.at = to;
            let i = t.at.nearest(last);
            if t.shown != Some(i) {
                t.shown = Some(i);
                session.set_play_frame(slots.get(i).and_then(|f| u32::try_from(f).ok()));
            }
        };
        let mut settled = None;
        let now = ui.input(|input| input.time);
        let viewport = track.width();
        if slots.len() > 1 && response.drag_started() {
            // playing stops and the frame's options close
            if self.playing.take().is_some() {
                session.set_play_frame(None);
            }
            self.options_open = false;
            t.dragging = true;
            t.slide = None;
            t.coast = None;
            t.shown = Some(focus);
        }
        if t.dragging {
            if response.dragged() {
                let (min, max) = t.at.bounds(last, pitch);
                let points = scroll_drag(t.at.points(pitch), -response.drag_delta().x, min, max, viewport);
                let to = TrackPosition::from_points(t.at.anchor, points, pitch, last);
                scrub(t, to);
            }
            if response.drag_stopped() {
                let from = t.at.points(pitch);
                let (min, max) = t.at.bounds(last, pitch);
                let scale = ui.ctx().layer_transform_from_global(ui.layer_id()).map_or(1.0, |t| t.scaling);
                let speed = -ui.input(|i| i.pointer.velocity().x) * scale;
                let velocity = scroll_drag_velocity(from, speed, min, max, viewport);
                t.coast = Some(TrackCoast {
                    anchor: t.at.anchor,
                    last,
                    pitch,
                    motion: scroll_motion_relative(from, velocity, min, max, pitch),
                    since: now,
                });
                t.dragging = false;
            }
        }
        if let Some(coast) = t.coast {
            let (position, done) = coast.at(now);
            scrub(t, position);
            if done {
                t.coast = None;
                settled = Some(t.at.nearest(last));
            } else {
                ui.ctx().request_repaint();
            }
        }
        if let Some((from, to, since)) = t.slide {
            let k = (since.elapsed().as_secs_f32() / SLIDE).min(1.0);
            t.at = if k >= 1.0 {
                TrackPosition::exact(to.min(last))
            } else {
                from.slide_towards(to.min(last), cubic_bezier(0.2, 0.8, 0.5, 1.0, k), last)
            };
            if k >= 1.0 {
                t.slide = None;
            } else {
                ui.ctx().request_repaint();
            }
        }
        let painter = ui.painter_at(track);
        painter.rect_filled(track, 18, argb(TRACK_FILL));
        let mut tapped = None;
        let visible = t.at.visible(slots.len(), frame_width, pitch, track.width());
        // The immutable range cursor includes the actual predecessor
        // outside the window and advances through adjacent visible runs.
        // Keep the original fractional geometry and clip/hit tests below.
        for (i, frame, held) in slots.cards_in(visible) {
            let x = track.left() + track.width() / 2.0 - frame_width / 2.0 + pitch * t.at.distance_to(i) as f32;
            if x <= track.left() - frame_width || x >= track.right() {
                continue;
            }
            let card = Rect::from_min_size(pos2(x, track.top() + 2.0), vec2(frame_width, FRAME_HEIGHT));
            painter.rect_filled(card, 6, if held { argb(HELD_FRAME) } else { Color32::WHITE });
            if let Some(texture) = frames.get(frame).and_then(|id| self.thumbs.get(id)).filter(|_| !held) {
                let [w, h] = texture.size().map(|v| v.max(1) as f32);
                let room = card.shrink(2.0);
                let k = (room.width() / w).min(room.height() / h);
                let picture = Rect::from_center_size(room.center(), vec2(w * k, h * k));
                painter.image(
                    texture.id(),
                    picture,
                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                    Color32::WHITE,
                );
            }
            painter.rect_stroke(card, 6, Stroke::new(1.0, argb(FRAME_EDGE)), egui::StrokeKind::Inside);
            if response.clicked() && response.interact_pointer_pos().is_some_and(|p| card.contains(p)) {
                tapped = Some(i);
            }
        }
        painter.rect_stroke(track, 18, Stroke::new(1.0, argb(TRACK_EDGE)), egui::StrokeKind::Inside);
        let line = Rect::from_min_size(pos2(track.center().x - 12.0, track.bottom() + 3.0), vec2(24.0, 3.0));
        ui.painter().rect_filled(line, 1.5, argb(pc::ACCENT));
        if let Some(i) = settled {
            // let go: the frame in the middle becomes the current one
            self.go_to(session, frames, slots, i, current);
            self.track.shown = None;
            session.set_play_frame(None);
        }
        if let Some(i) = tapped {
            if self.track.coast.take().is_some() {
                session.set_play_frame(None);
                self.track.shown = None;
            }
            if self.playing.take().is_some() {
                session.set_play_frame(None);
            }
            if Some(i) == slot {
                self.options_open = !self.options_open;
                self.settings_open = false;
            } else {
                self.options_open = false;
                self.go_to(session, frames, slots, i, current);
            }
        }
    }

    /// Place `slot` of the timeline comes to the middle, its frame the current one.
    fn go_to(
        &mut self,
        session: &CanvasSession,
        frames: &[u64],
        slots: &DesktopAnimationSlots,
        slot: u64,
        current: Option<usize>,
    ) {
        let Some(frame) = slots.get(slot) else { return };
        self.held = (frame, slot - slots.first_and_count(frame).map_or(slot, |(first, _)| first));
        if Some(frame) != current
            && let Some(&id) = frames.get(frame)
        {
            session.select_layer(id);
        }
    }

    /// The settings (or the onion skins' colours), standing on the bar over Settings.
    #[allow(clippy::too_many_arguments)]
    fn settings_popover(
        &mut self,
        ctx: &egui::Context,
        look: &mut Look,
        session: &CanvasSession,
        a: &AnimationSettings,
        bar: Rect,
        left: f32,
        arrow_x: f32,
        palettes: &Palettes,
        harmony: HarmonyKind,
    ) {
        let colours_page = self.colours.is_some();
        let p3 = menrva_core::colours_in_p3(session.profile());
        let content = if colours_page {
            34.0 + 7.0 + 26.0 + 11.0 + PICKER_BODY + compact_colours::TABS
        } else {
            11.0 + TITLE_LINE + 21.0 + 3.0 * 40.0 + 2.0 * 2.0 + 10.0 + slider_group(3) + 9.0 + 44.5 * 2.0 + 2.0
        };
        let height = 8.0 + content + 8.0 + panel::ARROW_HEIGHT;
        let rect = Rect::from_min_size(pos2(bar.left() + left, bar.top() - 2.0 - height), vec2(290.0, height));
        let mut changed = a.clone();
        let mut keypad = Rect::NOTHING;
        egui::Area::new(Id::unique("animation settings")).fixed_pos(rect.min).order(Order::Foreground).show(
            ctx,
            |ui| {
                ui.allocate_rect(rect, Sense::click_and_drag());
                down_popover(ui, rect, arrow_x);
                let (left, right) = (rect.left() + 8.0, rect.right() - 8.0);
                let mut y = rect.top() + 8.0;
                if let Some((after, picker)) = self.colours.as_mut() {
                    // the back button at the panel's very edge, "Colors" and Reset
                    let back = Rect::from_min_size(pos2(rect.left(), y), vec2(44.0, 34.0));
                    look.icon(ui, &icons::CHEVRON_LEFT, back.center(), 34.0, argb(SLIDE_VALUE));
                    let title = pos2(back.right(), y + 17.0);
                    text(ui.painter(), title, Align2::LEFT_CENTER, tr("Colors"), 23.0, Weight::Bold, argb(PANEL_TITLE));
                    let reset = text(
                        ui.painter(),
                        pos2(right, y + 17.0),
                        Align2::RIGHT_CENTER,
                        tr("Reset"),
                        17.0,
                        Weight::Regular,
                        argb(SLIDE_VALUE),
                    );
                    if ui.interact(back, ui.scope_id().with("back"), Sense::click()).clicked() {
                        self.colours = None;
                        return;
                    }
                    if ui.interact(reset.expand(6.0), ui.scope_id().with("reset"), Sense::click()).clicked() {
                        changed.before = vec![0.0; 3];
                        changed.after = vec![0.0; 3];
                        *picker = CompactColours::new(0, 0.0);
                    }
                    y += 34.0 + 7.0;
                    // the two swatches: before the current frame, then after; a tap picks which
                    for (i, v) in [&changed.before, &changed.after].into_iter().enumerate() {
                        let swatch = Rect::from_min_size(pos2(left + 13.0 + 49.0 * i as f32, y), vec2(44.0, 26.0));
                        ui.painter().rect_filled(swatch, 7, argb(SWATCH_RIM));
                        ui.painter().rect_filled(swatch.shrink(1.0), 6, crate::colours::srgb(unit_rgb(v)));
                        if ui.interact(swatch, ui.scope_id().with(("swatch", i)), Sense::click()).clicked()
                            && (i == 1) != *after
                        {
                            *after = i == 1;
                            *picker = CompactColours::new(to_rgb(v), 0.0);
                        }
                    }
                    y += 26.0 + 11.0;
                    let before = picker.hsv;
                    // the 260-wide picker shown 282 wide, over its tabs
                    let at = pos2(left - 4.0, y);
                    let k = PICKER_SHOWN / 260.0;
                    let layer = Id::unique("onion picker");
                    let mut hex = Rect::NOTHING;
                    ui.ctx().set_transform_layer(
                        LayerId::new(Order::Tooltip, layer),
                        TSTransform::from_translation(at.to_vec2()) * TSTransform::from_scaling(k),
                    );
                    egui::Area::new(layer).fixed_pos(Pos2::ZERO).order(Order::Tooltip).show(ui.ctx(), |ui| {
                        hex = picker.picker(ui, 0.0, 0.0, palettes, harmony, p3);
                    });
                    keypad = Rect::from_min_size(at + hex.min.to_vec2() * k, hex.size() * k);
                    let tabs = Rect::from_min_size(
                        pos2(left - 4.0, y + PICKER_BODY),
                        vec2(PICKER_SHOWN, compact_colours::TABS),
                    );
                    picker.tabs(ui, look, tabs);
                    if picker.hsv != before {
                        let rgb = rgb_unit(picker.rgb());
                        if *after {
                            changed.after = rgb;
                        } else {
                            changed.before = rgb;
                        }
                    }
                    return;
                }
                text(
                    ui.painter(),
                    pos2(left + 14.0, y + 11.0),
                    Align2::LEFT_TOP,
                    tr("Settings"),
                    23.0,
                    Weight::Bold,
                    argb(PANEL_TITLE),
                );
                y += 11.0 + TITLE_LINE + 21.0;
                // the playback: Loop, Ping-Pong, One Shot, the chosen one blue
                let modes = [
                    (AnimationPlayback::Loop, tr("Loop")),
                    (AnimationPlayback::PingPong, tr("Ping-Pong")),
                    (AnimationPlayback::OneShot, tr("One Shot")),
                ];
                let group = Rect::from_min_max(pos2(left, y), pos2(right, y + 3.0 * 40.0 + 4.0));
                ui.painter().rect_filled(group, 18, argb(GROUP));
                for (i, (mode, label)) in modes.into_iter().enumerate() {
                    if i > 0 {
                        ui.painter().rect_filled(
                            Rect::from_min_max(pos2(left, y), pos2(right, y + 2.0)),
                            0,
                            argb(ROW_LINE),
                        );
                        y += 2.0;
                    }
                    let row = Rect::from_min_max(pos2(left, y), pos2(right, y + 40.0));
                    let chosen = a.playback == mode;
                    if chosen {
                        let corner = |at: bool| if at { 18 } else { 0 };
                        let corners = egui::CornerRadius {
                            nw: corner(i == 0),
                            ne: corner(i == 0),
                            sw: corner(i == 2),
                            se: corner(i == 2),
                        };
                        ui.painter().rect_filled(row, corners, argb(pc::ACCENT));
                        look.icon(
                            ui,
                            &icons::MENU_TICK,
                            pos2(row.right() - 16.0 - 11.0, row.center().y),
                            22.0,
                            Color32::WHITE,
                        );
                    }
                    let ink = if chosen { Color32::WHITE } else { argb(PANEL_TITLE) };
                    text(
                        ui.painter(),
                        pos2(row.left() + 16.0, row.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        17.0,
                        Weight::Regular,
                        ink,
                    );
                    if ui.interact(row, ui.scope_id().with(("playback", i)), Sense::click()).clicked() {
                        changed.playback = mode;
                    }
                    y += 40.0;
                }
                y += 10.0;
                let sliders = Rect::from_min_max(pos2(left, y), pos2(right, y + slider_group(3)));
                ui.painter().rect_filled(sliders, 18, argb(GROUP));
                y += 8.0;
                let onion = a.onion_frames;
                let onion_shown = match onion {
                    0 => tr("None").to_owned(),
                    MAX_ONION => tr("Max").to_owned(),
                    n => n.to_string(),
                };
                let rows: [(&str, String, f32); 3] = [
                    (tr("Frames Per Second"), a.fps.to_string(), (a.fps as f32 - 1.0) / 59.0),
                    (tr("Onion skin frames"), onion_shown, onion as f32 / MAX_ONION as f32),
                    (tr("Onion skin opacity"), format!("{} %", (a.onion_opacity * 100.0).round()), a.onion_opacity),
                ];
                for (i, (label, value, fraction)) in rows.into_iter().enumerate() {
                    let row = Rect::from_min_max(pos2(left, y), pos2(right, y + 55.0));
                    if let Some(v) = value_slider(ui, row, label, &value, fraction, ("animation", i)) {
                        match i {
                            0 => changed.fps = 1 + (v * 59.0).round() as u32,
                            1 => changed.onion_frames = (v * MAX_ONION as f32).round() as u32,
                            _ => changed.onion_opacity = v,
                        }
                    }
                    y += 55.0 + 11.5;
                }
                y += 9.0 - 11.5;
                let group = Rect::from_min_max(pos2(left, y), pos2(right, y + 44.5 * 2.0 + 2.0));
                ui.painter().rect_filled(group, 18, argb(GROUP));
                let blend = Rect::from_min_max(pos2(left, y), pos2(right, y + 44.5));
                if toggle_row(ui, blend, tr("Blend primary frame"), a.blend_primary) {
                    changed.blend_primary = !a.blend_primary;
                }
                y += 44.5;
                ui.painter().rect_filled(Rect::from_min_max(pos2(left, y), pos2(right, y + 2.0)), 0, argb(ROW_LINE));
                y += 2.0;
                let row = Rect::from_min_max(pos2(left, y), pos2(right, y + 44.5));
                let at = pos2(row.left() + 16.0, row.center().y);
                text(
                    ui.painter(),
                    at,
                    Align2::LEFT_CENTER,
                    tr("Onion skin colors"),
                    17.0,
                    Weight::Regular,
                    argb(PANEL_TITLE),
                );
                if ui.interact(row, ui.scope_id().with("onion colours"), Sense::click()).clicked() {
                    self.colours = Some((false, CompactColours::new(to_rgb(&a.before), 0.0)));
                }
            },
        );
        if let Some((_, picker)) = self.colours.as_mut() {
            picker.keypad(ctx, look, keypad);
        }
        if changed != *a {
            session.set_animation_settings(changed);
        }
    }

    /// The current frame's options, standing on the middle of the bar: how long it is held,
    /// Duplicate, Delete, and Foreground for the last frame and Background for the first (both
    /// for a lone frame). Pages: Duplicate, Delete, and Background for the first.
    fn options_popover(
        &mut self,
        ctx: &egui::Context,
        session: &CanvasSession,
        a: &AnimationSettings,
        frames: &[u64],
        index: usize,
        place: u64,
        bar: Rect,
    ) {
        let Some(&id) = frames.get(index) else { return };
        // (a held place has neither)
        let foreground = !a.pages && index + 1 == frames.len() && place == 0;
        let background = index == 0 && place == 0;
        let ends = match (foreground, background) {
            (true, true) => 10.0 + 44.0 * 2.0 + 2.0,
            (false, false) => 0.0,
            _ => 10.0 + 44.0,
        };
        let hold_rows = if a.pages { 0.0 } else { 4.0 + 55.0 + 10.0 };
        // a plugin's in-betweens: a frame drawn between this one and the next
        let inbetween = self.tweens && !a.pages && place == 0 && index + 1 < frames.len();
        let own: &[&str] = if inbetween {
            &[tr("Duplicate"), tr("Delete"), tr("In-between")]
        } else {
            &[tr("Duplicate"), tr("Delete")]
        };
        // a plugin's actions for the frame, after the app's own
        let mut actions: Vec<&str> = own.to_vec();
        actions.extend(self.frame_actions.iter().map(|a| a.label.as_str()));
        let rows = actions.len() as f32;
        let content = 11.0 + TITLE_LINE + 15.0 + hold_rows + 44.0 * rows + 2.0 * (rows - 1.0) + ends;
        let height = 8.0 + content + 8.0 + panel::ARROW_HEIGHT;
        let rect = Rect::from_min_size(pos2(bar.center().x - 130.0, bar.top() - 2.0 - height), vec2(260.0, height));
        let mut changed = a.clone();
        egui::Area::new(Id::unique("frame options")).fixed_pos(rect.min).order(Order::Foreground).show(ctx, |ui| {
            ui.allocate_rect(rect, Sense::click_and_drag());
            down_popover(ui, rect, 130.0);
            let (left, right) = (rect.left() + 8.0, rect.right() - 8.0);
            let mut y = rect.top() + 8.0;
            let title = if a.pages { tr("Page options") } else { tr("Frame options") };
            text(
                ui.painter(),
                pos2(left + 14.0, y + 11.0),
                Align2::LEFT_TOP,
                title,
                23.0,
                Weight::Bold,
                argb(PANEL_TITLE),
            );
            y += 11.0 + TITLE_LINE + 15.0;
            if !a.pages {
                let hold = session.frame_hold(id);
                let group = Rect::from_min_max(pos2(left, y), pos2(right, y + 4.0 + 55.0));
                ui.painter().rect_filled(group, 18, argb(GROUP));
                let row = Rect::from_min_max(pos2(left, y + 4.0), pos2(right, y + 4.0 + 55.0));
                let shown = if hold == 0 { tr("None").to_owned() } else { hold.to_string() };
                if let Some(v) =
                    value_slider(ui, row, tr("Hold duration"), &shown, hold as f32 / MAX_HOLD as f32, ("hold", 0))
                {
                    self.holding = true;
                    session.change_frame_hold(id, ((v * MAX_HOLD as f32).round() as u32).min(MAX_HOLD), false);
                } else if std::mem::take(&mut self.holding) {
                    // let go: the whole drag is one undo step
                    session.change_frame_hold(id, hold, true);
                }
                y += 4.0 + 55.0 + 10.0;
            }
            let group = Rect::from_min_max(pos2(left, y), pos2(right, y + 44.0 * rows + 2.0 * (rows - 1.0)));
            ui.painter().rect_filled(group, 18, argb(GROUP));
            for (i, &label) in actions.iter().enumerate() {
                let row = Rect::from_min_max(pos2(left, y), pos2(right, y + 44.0));
                let at = pos2(row.left() + 16.0, row.center().y);
                text(ui.painter(), at, Align2::LEFT_CENTER, label, 17.0, Weight::Regular, argb(PANEL_TITLE));
                if ui.interact(row, ui.scope_id().with(("frame", i)), Sense::click()).clicked() {
                    self.options_open = false;
                    // on a held place it splits there, or is held one frame less
                    match (i, place) {
                        // a plugin's, run with this frame's layer current
                        _ if i >= own.len() => {
                            let key = self.frame_actions.get(i - own.len()).map(|a| a.key.clone());
                            if key.is_some() && session.select_layer(id) {
                                self.run_action = key;
                            }
                        }
                        (2, _) => {
                            if session.add_inbetween(id).is_none() {
                                crate::files::say(tr(
                                    "An in-between goes between two frames of one layer each, with something drawn.",
                                ));
                            }
                        }
                        (0, 0) => _ = session.duplicate_layer(id),
                        (0, _) => _ = u32::try_from(place).ok().and_then(|at| session.split_held_frame(id, at)),
                        (_, 0) => _ = session.delete_layer(id),
                        _ => _ = session.drop_held_frame(id),
                    }
                }
                y += 44.0;
                if i + 1 < actions.len() {
                    ui.painter().rect_filled(
                        Rect::from_min_max(pos2(left, y), pos2(right, y + 2.0)),
                        0,
                        argb(ROW_LINE),
                    );
                    y += 2.0;
                }
            }
            if foreground || background {
                y += 10.0;
                let group = Rect::from_min_max(pos2(left, y), pos2(right, rect.bottom() - 8.0 - panel::ARROW_HEIGHT));
                ui.painter().rect_filled(group, 18, argb(GROUP));
                if foreground {
                    let row = Rect::from_min_max(pos2(left, y), pos2(right, y + 44.0));
                    if toggle_row(ui, row, tr("Foreground"), a.foreground) {
                        changed.foreground = !a.foreground;
                    }
                    y += 44.0;
                }
                if foreground && background {
                    ui.painter().rect_filled(
                        Rect::from_min_max(pos2(left, y), pos2(right, y + 2.0)),
                        0,
                        argb(ROW_LINE),
                    );
                    y += 2.0;
                }
                if background {
                    let row = Rect::from_min_max(pos2(left, y), pos2(right, y + 44.0));
                    if toggle_row(ui, row, tr("Background"), a.background) {
                        changed.background = !a.background;
                    }
                }
            }
        });
        if changed != *a {
            session.set_animation_settings(changed);
        }
    }
}

/// How long a frame shows at the animation's frames a second.
fn frame_time(a: &AnimationSettings) -> Duration {
    Duration::from_millis(1000 / u64::from(a.fps.max(1)))
}

/// A slider group of `n` sliders: 8 above the first, 11.5 between.
fn slider_group(n: usize) -> f32 {
    8.0 + 55.0 * n as f32 + 11.5 * (n.saturating_sub(1)) as f32
}

/// A panel standing on the bar at `rect`, its arrow pointing down `arrow_x` from its left edge.
fn down_popover(ui: &Ui, rect: Rect, arrow_x: f32) {
    let h = panel::ARROW_HEIGHT;
    let body = Rect::from_min_max(rect.min, pos2(rect.right(), rect.bottom() - h));
    ui.painter().rect_filled(body, 24, argb(POPOVER_FILL));
    let tip = rect.left() + arrow_x;
    ui.painter().add(egui::Shape::convex_polygon(
        vec![pos2(tip - h, body.bottom() - 0.5), pos2(tip + h, body.bottom() - 0.5), pos2(tip, rect.bottom())],
        argb(POPOVER_FILL),
        Stroke::NONE,
    ));
}

/// A setting's name and value over a bar dragged or tapped along, in `row` (55 tall). Returns
/// where it was set (0..1), while held.
fn value_slider(ui: &Ui, row: Rect, label: &str, value: &str, fraction: f32, id: (&str, usize)) -> Option<f32> {
    let (left, right) = (row.left() + 16.0, row.right() - 16.0);
    text(ui.painter(), pos2(left, row.top() + 6.5), Align2::LEFT_TOP, label, 17.0, Weight::Regular, argb(SLIDE_LABEL));
    text(
        ui.painter(),
        pos2(right, row.top() + 6.5),
        Align2::RIGHT_TOP,
        value,
        17.0,
        Weight::Regular,
        argb(SLIDE_VALUE),
    );
    let bar = Rect::from_min_max(pos2(left, row.top() + 27.5), pos2(right, row.top() + 49.5));
    let response = ui.interact(bar, ui.scope_id().with(id), Sense::click_and_drag());
    let y = bar.center().y;
    let x = left + fraction.clamp(0.0, 1.0) * bar.width();
    ui.painter().rect_filled(Rect::from_min_max(pos2(left, y - 1.5), pos2(right, y + 1.5)), 0, argb(SLIDE_TRACK));
    ui.painter().rect_filled(Rect::from_min_max(pos2(left, y - 1.5), pos2(x, y + 1.5)), 0, argb(pc::ACCENT));
    let knob_x = crate::panel::within(x - 8.0, left, right - 16.0);
    ui.painter().rect_filled(Rect::from_min_size(pos2(knob_x, y - 5.0), vec2(16.0, 10.0)), 5, Color32::WHITE);
    (response.is_pointer_button_down_on() || response.clicked())
        .then(|| response.interact_pointer_pos())
        .flatten()
        .map(|p| ((p.x - left) / bar.width()).clamp(0.0, 1.0))
}

/// A row with its switch; true when tapped.
fn toggle_row(ui: &Ui, row: Rect, label: &str, on: bool) -> bool {
    let at = pos2(row.left() + 16.0, row.center().y);
    text(ui.painter(), at, Align2::LEFT_CENTER, label, 17.0, Weight::Regular, argb(PANEL_TITLE));
    crate::transform::switch(ui, pos2(row.right() - 6.0 - 63.0, row.center().y - 14.0), on, label);
    ui.interact(row, ui.scope_id().with(("toggle", label)), Sense::click()).clicked()
}

/// An sRGB 0..1 triple as 0xRRGGBB, and back.
fn to_rgb(v: &[f32]) -> u32 {
    v.iter().take(3).fold(0, |acc, x| (acc << 8) | (x.clamp(0.0, 1.0) * 255.0).round() as u32)
}

fn rgb_unit(rgb: u32) -> Vec<f32> {
    [16, 8, 0].iter().map(|s| ((rgb >> s) & 0xFF) as f32 / 255.0).collect()
}

fn unit_rgb(v: &[f32]) -> [f32; 3] {
    let at = |i: usize| v.get(i).copied().unwrap_or(0.0).clamp(0.0, 1.0);
    [at(0), at(1), at(2)]
}

#[cfg(test)]
mod tests {
    use super::*;

    type Texels = ([usize; 2], Vec<Color32>);

    // A test observes egui's real texture uploads and frees, without a screen painter.
    // Own both sets of commands before assertions (also on unwind); never let the
    // integration's TexturesDelta Drop mask the first failing assertion.
    struct ObservedTextureDelta {
        set: HashMap<egui::TextureId, Vec<egui::epaint::ImageDelta>>,
        free: std::collections::HashSet<egui::TextureId>,
    }

    struct FrameObservation {
        textures_delta: ObservedTextureDelta,
    }

    fn read_at(
        bar: &mut AnimationBar,
        ctx: &egui::Context,
        session: &Arc<CanvasSession>,
        frames: &[u64],
        at: Instant,
        mut source: impl FnMut(u64) -> FramePicture,
    ) -> (Vec<u64>, FrameObservation) {
        let mut calls = Vec::new();
        let mut output = ctx.clone().run_ui(egui::RawInput::default(), |ui| {
            bar.read_thumbs_with(
                ui.ctx(),
                session,
                frames,
                || at,
                |id| {
                    calls.push(id);
                    source(id)
                },
            );
        });
        let set = std::mem::take(&mut output.textures_delta.set)
            .into_iter()
            .map(|(id, deltas)| (id, deltas.into_iter().collect()))
            .collect();
        let free = std::mem::take(&mut output.textures_delta.free).into_iter().collect();
        assert!(output.textures_delta.is_empty());
        (calls, FrameObservation { textures_delta: ObservedTextureDelta { set, free } })
    }

    fn uploaded(bar: &AnimationBar, out: &FrameObservation, id: u64) -> Option<Texels> {
        let texture = bar.thumbs.get(&id)?;
        let deltas = out.textures_delta.set.get(&texture.id())?;
        assert_eq!(deltas.len(), 1);
        assert!(deltas[0].is_whole());
        assert_eq!(deltas[0].options, egui::TextureOptions::LINEAR);
        let egui::ImageData::Color(image) = &deltas[0].image;
        Some((image.size, image.pixels.clone()))
    }

    fn actual_texels(session: &CanvasSession, id: u64) -> Texels {
        let FramePicture::Shown { picture } = session.frame_picture(id, FRAME_THUMB_SIDE) else {
            panic!("native frame picture did not resolve: {id}");
        };
        let image =
            egui::ColorImage::from_rgba_premultiplied([picture.width as usize, picture.height as usize], &picture.rgba);
        (image.size, image.pixels)
    }

    #[test]
    fn native_animation_track_local_coordinate_adjacent_slots_and_coast_at_large_anchor() {
        let pitch = 42.0;
        let high = (1_u64 << 24) + 1;
        let last = (1_u64 << 32) + 80;
        assert_eq!((high as f32), ((high - 1) as f32), "the old adjacent positions collide");
        let at = TrackPosition::exact(high);
        assert_eq!(at.distance_to(high - 1), -1.0);
        assert_eq!(at.distance_to(high), 0.0);
        assert_eq!(at.distance_to(high + 1), 1.0);
        let shifted = TrackPosition::local(high, -0.375, last);
        assert_eq!(shifted.anchor, high - 1);
        assert_eq!(shifted.fraction, 0.625);
        assert_eq!(shifted.nearest(last), high);
        assert_eq!(shifted.distance_to(high), 0.375);
        assert_eq!(TrackPosition::local(high, -0.5, last).nearest(last), high);
        assert_eq!(TrackPosition::local(high, 0.5, last).nearest(last), high + 1);
        assert_eq!(at.slide_towards(high + 1, 0.5, last).distance_to(high), -0.5);
        assert_eq!(at.slide_towards(last, 1.0, last), TrackPosition::exact(last));
        let (far_min, far_max) = at.bounds(last, pitch);
        assert_eq!(TrackPosition::from_points(high, far_min, pitch, last), TrackPosition::exact(0));
        assert_eq!(TrackPosition::from_points(high, far_max, pitch, last), TrackPosition::exact(last));
        let farther = TrackPosition::exact((1_u64 << 54) + 1);
        assert_eq!(farther.distance_to(farther.anchor - 1), -1.0);
        assert_eq!(farther.distance_to(farther.anchor + 1), 1.0);
        let (min, max) = shifted.bounds(last, pitch);
        let to = scroll_drag(shifted.points(pitch), pitch * 0.75, min, max, 633.0);
        let dragged = TrackPosition::from_points(shifted.anchor, to, pitch, last);
        assert_eq!(dragged.nearest(last), high);
        let (min, max) = dragged.bounds(last, pitch);
        let coast = TrackCoast {
            anchor: dragged.anchor,
            last,
            pitch,
            motion: scroll_motion_relative(dragged.points(pitch), pitch * 4.0, min, max, pitch),
            since: 0.0,
        };
        let (landed, done) = coast.at(20.0);
        assert!(done && landed.anchor > high && landed.fraction == 0.0);
        for position in [TrackPosition::exact(0), at, shifted, landed, TrackPosition::exact(last)] {
            let range = position.visible(last + 1, 41.0, pitch, 633.0);
            assert!(range.end - range.start <= 22);
            assert!(range.contains(&position.nearest(last)));
        }
        for playback in [AnimationPlayback::Loop, AnimationPlayback::PingPong, AnimationPlayback::OneShot] {
            for len in 1..=12_u32 {
                for at in 0..len {
                    for step in [-1, 1] {
                        let old = animation_next_step(playback, len, at, step).map(|n| (u64::from(n.at), n.step));
                        assert_eq!(next_desktop_step(playback, u64::from(len), u64::from(at), step), old);
                    }
                }
            }
        }
        assert_eq!(next_desktop_step(AnimationPlayback::Loop, last + 1, last, 1), Some((0, 1)));
        assert_eq!(next_desktop_step(AnimationPlayback::PingPong, last + 1, last, 1), Some((last - 1, -1)));
        assert_eq!(next_desktop_step(AnimationPlayback::OneShot, last + 1, last, 1), None);
    }

    #[test]
    fn native_animation_virtual_timeline_large_imported_hold_keeps_actual_cards_and_tap_identity() {
        // Real native metadata, not an enormous synthetic expanded Vec.
        let dir = std::env::temp_dir().join(format!("menrva-animation-virtual-{}", std::process::id()));
        let s = CanvasSession::new(24, 24);
        assert!(s.set_animation_assist(true));
        let first = s.animation_frames()[0];
        let second = s.add_frame();
        let third = s.add_frame();
        let fourth = s.add_frame();
        assert!(second != 0 && third != 0 && fourth != 0);
        assert!(s.select_layer(second));
        s.save(dir.to_string_lossy().into_owned()).unwrap();
        drop(s);
        let manifest = dir.join("artwork.json");
        let mut raw: serde_json::Value = serde_json::from_slice(&std::fs::read(&manifest).unwrap()).unwrap();
        let boundary = 1_u64 << 24;
        // Second and third are adjacent distinct first cards above 2^24;
        // the first visible card at the left can be a held predecessor.
        raw["document"]["animation"]["holds"] = serde_json::json!([[first, boundary], [fourth, u32::MAX]]);
        std::fs::write(&manifest, serde_json::to_vec(&raw).unwrap()).unwrap();
        let original = std::fs::read(&manifest).unwrap();
        let session = CanvasSession::open(dir.to_string_lossy().into_owned()).unwrap();
        assert_eq!(session.frame_hold(first), boundary as u32);
        assert_eq!(session.frame_hold(fourth), u32::MAX);
        let snapshot = session.desktop_animation_snapshot().unwrap();
        assert_eq!(snapshot.topology.frames(), [first, second, third, fourth]);
        assert_eq!(snapshot.slots.len(), boundary + 4 + u64::from(u32::MAX));
        assert_eq!(snapshot.current, Some(1));
        let ctx = egui::Context::default();
        let mut bar = AnimationBar::default();
        let track = Rect::from_min_size(pos2(20., 40.), vec2(422., 44.));
        let mut time = 0.0;
        let mut frame = |bar: &mut AnimationBar, events: Vec<egui::Event>| {
            time += 1.0 / 60.0;
            let mut out = ctx.clone().run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480., 140.))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let snapshot = session.desktop_animation_snapshot().unwrap();
                    bar.timeline(ui, &session, snapshot.topology.frames(), &snapshot.slots, snapshot.current, track);
                },
            );
            let cards = out
                .shapes
                .iter()
                .filter_map(|item| match &item.shape {
                    egui::Shape::Rect(shape)
                        if shape.rect.height() == FRAME_HEIGHT
                            && shape.stroke.is_empty()
                            && (shape.fill == argb(HELD_FRAME) || shape.fill == Color32::WHITE) =>
                    {
                        Some((shape.rect, shape.fill))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            out.textures_delta.clear();
            cards
        };
        frame(&mut bar, vec![]);
        let cards = frame(&mut bar, vec![]);
        assert_eq!(bar.track.at, TrackPosition::exact(boundary + 1));
        assert!(cards.len() > 3 && cards.len() <= 13);
        assert_eq!(cards[0].1, argb(HELD_FRAME), "predecessor outside virtual card range is held");
        assert!(cards.windows(2).all(|pair| pair[1].0.left() > pair[0].0.left()));
        let center = cards.iter().find(|(r, _)| r.contains(track.center())).unwrap();
        assert_eq!(center.1, Color32::WHITE);
        assert_eq!(center.0.center().x, track.center().x);
        let next = cards.iter().find(|(r, _)| r.center().x == track.center().x + 42.0).unwrap();
        assert_eq!(next.1, Color32::WHITE, "adjacent first card must be distinct");
        let at = next.0.center();
        frame(&mut bar, vec![egui::Event::PointerMoved(at)]);
        for pressed in [true, false] {
            frame(
                &mut bar,
                vec![egui::Event::PointerButton {
                    pos: at,
                    button: egui::PointerButton::Primary,
                    pressed,
                    modifiers: egui::Modifiers::NONE,
                }],
            );
        }
        assert_eq!(session.desktop_animation_snapshot().unwrap().current, Some(2));
        assert_eq!(bar.held, (2, 0));
        // Playback is exact beyond u32 place count too; step and guard use
        // original frame identity, not a truncated absolute index.
        let snapshot = session.desktop_animation_snapshot().unwrap();
        bar.play(&ctx, &session, &snapshot);
        let played = bar.playing.as_mut().unwrap();
        played.at = snapshot.slots.len() - 2;
        played.due = Some(Instant::now() - Duration::from_millis(1));
        bar.play_on(&ctx, &session, &snapshot);
        assert_eq!(bar.playing.as_ref().unwrap().at, snapshot.slots.len() - 1);
        assert_eq!(
            bar.playing.as_ref().unwrap().slots.get(snapshot.slots.len() - 1),
            Some((snapshot.slots.len() - 1, 3))
        );
        assert_eq!(std::fs::read(&manifest).unwrap(), original);
        drop(session);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn native_animation_fractional_visible_run_cursor_keeps_old_card_geometry_and_hit_owner() {
        let dir = std::env::temp_dir().join(format!("menrva-animation-fractional-cards-{}", std::process::id()));
        let s = CanvasSession::new(31, 47);
        assert!(s.set_animation_assist(true));
        let first = s.animation_frames()[0];
        let second = s.add_frame();
        let third = s.add_frame();
        let fourth = s.add_frame();
        assert!(second != 0 && third != 0 && fourth != 0);
        assert!(s.select_layer(second));
        s.save(dir.to_string_lossy().into_owned()).unwrap();
        drop(s);
        let manifest = dir.join("artwork.json");
        let mut raw: serde_json::Value = serde_json::from_slice(&std::fs::read(&manifest).unwrap()).unwrap();
        let boundary = 1_u64 << 24;
        raw["document"]["animation"]["holds"] = serde_json::json!([[first, boundary], [second, 2], [fourth, u32::MAX]]);
        std::fs::write(&manifest, serde_json::to_vec(&raw).unwrap()).unwrap();
        let original = std::fs::read(&manifest).unwrap();
        let session = CanvasSession::open(dir.to_string_lossy().into_owned()).unwrap();
        let snapshot = session.desktop_animation_snapshot().unwrap();
        assert_eq!(snapshot.current, Some(1));
        let focus = boundary + 1;
        let last = snapshot.slots.len() - 1;
        assert_eq!(snapshot.slots.get(focus), Some(1));
        assert_eq!(snapshot.slots.get(focus + 3), Some(2));
        let ctx = egui::Context::default();
        let mut bar = AnimationBar::default();
        let track = Rect::from_min_size(pos2(19.375, 41.25), vec2(317.625, 44.0));
        let frame_width = FRAME_HEIGHT * (31.0_f32 / 47.0).clamp(0.25, 2.0) + 1.0;
        let pitch = frame_width + 1.0;
        assert_ne!(pitch, pitch.floor());
        let base_x = track.left() + track.width() / 2.0 - frame_width / 2.0;
        let mut time = 0.0;
        let mut frame = |bar: &mut AnimationBar, events: Vec<egui::Event>| {
            time += 1.0 / 60.0;
            let mut out = ctx.clone().run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(480.0, 140.0))),
                    time: Some(time),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let snapshot = session.desktop_animation_snapshot().unwrap();
                    bar.timeline(ui, &session, snapshot.topology.frames(), &snapshot.slots, snapshot.current, track);
                },
            );
            let cards = out
                .shapes
                .iter()
                .filter_map(|item| match &item.shape {
                    egui::Shape::Rect(shape)
                        if shape.rect.height() == FRAME_HEIGHT
                            && shape.stroke.is_empty()
                            && (shape.fill == argb(HELD_FRAME) || shape.fill == Color32::WHITE) =>
                    {
                        Some((shape.rect, shape.fill))
                    }
                    _ => None,
                })
                .collect::<Vec<_>>();
            out.textures_delta.clear();
            cards
        };
        // Literal former lookup/held equality, not the new cursor or its
        // virtual window. For this actual viewport, +/-32 slots covers
        // each possible fractional edge with ample margin.
        let reference = |slots: &DesktopAnimationSlots, at: TrackPosition| {
            (at.anchor.saturating_sub(32)..(at.anchor + 32).min(slots.len()))
                .filter_map(|i| {
                    let frame = slots.get(i)?;
                    let held = i.checked_sub(1).and_then(|prev| slots.get(prev)) == Some(frame);
                    let distance = ((i128::from(i) - i128::from(at.anchor)) as f64 - at.fraction) as f32;
                    let x = base_x + pitch * distance;
                    if x <= track.left() - frame_width || x >= track.right() {
                        return None;
                    }
                    Some((
                        i,
                        Rect::from_min_size(pos2(x, track.top() + 2.0), vec2(frame_width, FRAME_HEIGHT)),
                        if held { argb(HELD_FRAME) } else { Color32::WHITE },
                    ))
                })
                .collect::<Vec<_>>()
        };
        let compare = |got: &[(Rect, Color32)], wanted: &[(u64, Rect, Color32)]| {
            assert_eq!(got, wanted.iter().map(|&(_, rect, fill)| (rect, fill)).collect::<Vec<_>>());
            assert!(got.windows(2).all(|pair| pair[0].0.right() < pair[1].0.left()));
        };
        frame(&mut bar, vec![]);
        let edits = session.edits();
        // Positions immediately either side of the left/right clip edges
        // and ordinary subpixel centers around the huge run boundary.
        let left = -6.0 - f64::from((track.left() - frame_width - base_x) / pitch);
        let right = 6.0 - f64::from((track.right() - base_x) / pitch);
        let mut partial = [false; 2];
        for shift in [
            0.0,
            -0.5,
            -0.375,
            -0.0001,
            0.0001,
            0.125,
            0.4999,
            left - 0.0001,
            left,
            left + 0.0001,
            right - 0.0001,
            right,
            right + 0.0001,
        ] {
            let at = TrackPosition::local(focus, shift, last);
            bar.track.at = at;
            bar.track.focus = Some(focus);
            let wanted = reference(&snapshot.slots, at);
            let got = frame(&mut bar, vec![]);
            compare(&got, &wanted);
            assert!(got.len() < 20);
            partial[0] |= got.iter().any(|(r, _)| r.left() < track.left() && r.right() > track.left());
            partial[1] |= got.iter().any(|(r, _)| r.left() < track.right() && r.right() > track.right());
            assert_eq!(bar.track.at, at);
        }
        assert_eq!(partial, [true, true]);
        assert_eq!(session.edits(), edits);

        // Reassign one held place without changing the total length. The
        // very next drawing uses the replacement immutable runs, not an
        // iterator saved against the old same-length topology.
        session.set_frame_hold(second, 1);
        session.set_frame_hold(third, 1);
        let changed = session.desktop_animation_snapshot().unwrap();
        assert_eq!(changed.slots.len(), snapshot.slots.len());
        assert_ne!(changed.topology, snapshot.topology);
        assert_eq!(snapshot.slots.get(focus + 2), Some(1));
        assert_eq!(changed.slots.get(focus + 2), Some(2));
        let at = TrackPosition::local(focus, 0.375, last);
        bar.track.at = at;
        bar.track.focus = Some(focus);
        let wanted = reference(&changed.slots, at);
        let got = frame(&mut bar, vec![]);
        compare(&got, &wanted);
        assert_ne!(got, reference(&snapshot.slots, at).iter().map(|&(_, rect, fill)| (rect, fill)).collect::<Vec<_>>());

        // Actual pointer events in a fractional gap, then just inside the
        // adjacent held card and first card; ordinary hit/identity behavior
        // remains the same regardless of the different lookup enumeration.
        let card = |slot| wanted.iter().find(|r| r.0 == slot).unwrap().1;
        let left = card(focus);
        let gap = pos2(left.right() + 0.5, left.center().y);
        let mut click = |bar: &mut AnimationBar, p: Pos2| {
            let _ = frame(bar, vec![egui::Event::PointerMoved(p)]);
            for pressed in [true, false] {
                let _ = frame(
                    bar,
                    vec![egui::Event::PointerButton {
                        pos: p,
                        button: egui::PointerButton::Primary,
                        pressed,
                        modifiers: egui::Modifiers::NONE,
                    }],
                );
            }
        };
        click(&mut bar, gap);
        assert_eq!(session.desktop_animation_snapshot().unwrap().current, Some(1));
        assert_eq!(bar.held, (0, 0));
        let held = card(focus + 1);
        click(&mut bar, pos2(held.right() - 0.125, held.center().y));
        assert_eq!(bar.held, (1, 1));
        assert_eq!(session.desktop_animation_snapshot().unwrap().current, Some(1));
        bar.track.at = at;
        bar.track.focus = Some(focus + 1);
        bar.track.slide = None;
        let third_card = card(focus + 2);
        click(&mut bar, pos2(third_card.left() + 0.125, third_card.center().y));
        assert_eq!(bar.held, (2, 0));
        assert_eq!(session.desktop_animation_snapshot().unwrap().current, Some(2));
        assert_eq!(std::fs::read(&manifest).unwrap(), original);
        drop(session);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn native_animation_playback_stops_on_held_undo_but_not_pixel_undo_or_completed_one_shot() {
        let gpu = menrva_gpu::Gpu::headless().expect("native animation playback GPU");
        let session = CanvasSession::new(24, 24);
        session.use_gpu(gpu.clone());
        session.show_in(120, 120);
        assert!(session.set_animation_assist(true));
        let first = session.animation_frames()[0];
        assert_ne!(session.add_frame(), 0);
        let second = session.animation_frames().into_iter().find(|&id| id != first).unwrap();
        assert!(session.change_frame_hold(first, 2, false));
        assert!(session.change_frame_hold(first, 3, true));
        assert!(session.select_layer(first));
        session.set_color(0.8, 0.2, 0.1);
        assert!(session.fill_layer(first));
        gpu.flush();
        let ctx = egui::Context::default();
        let mut bar = AnimationBar::default();
        let snapshot = session.desktop_animation_snapshot().unwrap();
        assert_eq!(
            (0..snapshot.slots.len()).map(|i| snapshot.slots.get(i).unwrap()).collect::<Vec<_>>(),
            [0, 0, 0, 0, 1]
        );
        let strong = Arc::strong_count(&session);
        bar.play(&ctx, &session, &snapshot);
        assert!(bar.playing.is_some());
        assert_eq!(Arc::strong_count(&session), strong);
        // Undo a real pixel edit while playing, not the hold. The exact
        // topology remains the same and playback must not abruptly stop.
        session.undo();
        let after_pixels = session.desktop_animation_snapshot().unwrap();
        assert_eq!(after_pixels.topology, snapshot.topology);
        bar.play_on(&ctx, &session, &after_pixels);
        assert!(bar.playing.is_some());

        // Choosing the first layer after changing its hold is itself a real undo step.
        // Check that undoing only this choice changes the current frame, not playback.
        let current_id =
            |s: &DesktopAnimationSnapshot| s.current.and_then(|index| s.topology.frames().get(index).copied());
        assert_eq!(current_id(&after_pixels), Some(first));
        session.undo();
        let after_choice = session.desktop_animation_snapshot().unwrap();
        assert_eq!(current_id(&after_choice), Some(second));
        assert_eq!(after_choice.topology, snapshot.topology);
        assert_eq!(after_choice.slots, snapshot.slots);
        bar.play_on(&ctx, &session, &after_choice);
        assert!(bar.playing.is_some());

        // Actual hold undo changes the sequence but the frame IDs survive.
        session.undo();
        let after_hold = session.desktop_animation_snapshot().unwrap();
        assert_eq!(after_hold.topology.frames(), snapshot.topology.frames());
        assert_ne!(after_hold.slots, snapshot.slots);
        bar.play_on(&ctx, &session, &after_hold);
        assert!(bar.playing.is_none());

        // A finished one-shot stays on its complete last frame while the
        // topology is unchanged, but cannot survive a changed hold.
        let mut settings = session.animation_settings().unwrap();
        settings.playback = AnimationPlayback::OneShot;
        session.set_animation_settings(settings);
        let snapshot = session.desktop_animation_snapshot().unwrap();
        bar.play(&ctx, &session, &snapshot);
        let playing = bar.playing.as_mut().unwrap();
        playing.at = playing.slots.len() - 1;
        playing.due = Some(Instant::now() - Duration::from_millis(1));
        bar.play_on(&ctx, &session, &snapshot);
        assert!(bar.playing.as_ref().is_some_and(|p| p.due.is_none()));
        bar.play_on(&ctx, &session, &snapshot);
        assert!(bar.playing.is_some());
        session.set_frame_hold(first, 1);
        let changed = session.desktop_animation_snapshot().unwrap();
        bar.play_on(&ctx, &session, &changed);
        assert!(bar.playing.is_none());

        // Same numeric IDs and topology in another actual session still
        // do not own this Playing: never let its old indices reach that owner.
        let other = CanvasSession::new(24, 24);
        assert!(other.set_animation_assist(true));
        assert_ne!(other.add_frame(), 0);
        let other_first = other.animation_frames()[0];
        other.set_frame_hold(other_first, 1);
        let same_ids = other.desktop_animation_snapshot().unwrap();
        assert_eq!(same_ids.topology, changed.topology);
        bar.play(&ctx, &session, &changed);
        assert!(bar.playing.is_some());
        bar.play_on(&ctx, &other, &same_ids);
        assert!(bar.playing.is_none());
    }

    #[test]
    fn native_animation_thumbnail_retry_keeps_exact_resolved_textures_and_blank_frames() {
        let gpu = menrva_gpu::Gpu::headless().expect("native animation thumbnail GPU required");
        let session = CanvasSession::new(40, 24);
        session.use_gpu(gpu.clone());
        session.show_in(200, 200);
        assert!(session.set_animation_assist(true));
        let held = session.animation_frames()[0];
        let mut plain = vec![held];
        for (k, (r, g, b)) in [(1.0, 0.0, 0.0), (0.0, 1.0, 0.0), (0.0, 0.0, 1.0)].into_iter().enumerate() {
            let id = if k == 0 {
                held
            } else {
                let id = session.add_frame();
                assert_ne!(id, 0);
                plain.push(id);
                id
            };
            assert!(session.select_layer(id));
            session.set_color(r, g, b);
            assert!(session.fill_layer(id));
        }
        // An actually visible group becomes distinctly Blank when both of its children are hidden.
        let a = session.add_frame();
        assert_ne!(a, 0);
        session.set_color(0.5, 0.3, 0.9);
        assert!(session.fill_layer(a));
        let b = session.add_frame();
        assert_ne!(b, 0);
        assert!(session.pick_layer(a));
        let group = session.group_picked();
        assert_ne!(group, 0);
        let frames = session.animation_frames();
        assert_eq!(frames.len(), 4);
        assert!(frames.contains(&group));
        gpu.flush();

        let ctx = egui::Context::default();
        let mut bar = AnimationBar::default();
        let begin = Instant::now();
        let native = |id| session.frame_picture(id, FRAME_THUMB_SIDE);
        let (calls, first) = read_at(&mut bar, &ctx, &session, &frames, begin, native);
        assert_eq!(calls, frames);
        assert!(bar.thumbs_read.as_ref().unwrap().pending.is_empty());
        for &id in &frames {
            assert_eq!(uploaded(&bar, &first, id), Some(actual_texels(&session, id)));
        }
        let prior = bar.thumbs[&held].id();
        let old_group = bar.thumbs[&group].id();
        let prior_pixels = actual_texels(&session, held);

        let before = session.edits();
        assert!(session.select_layer(held));
        session.set_color(0.1, 0.7, 0.8);
        assert!(session.fill_layer(held));
        assert!(session.set_layer_visible(a, false));
        assert!(session.set_layer_visible(b, false));
        gpu.flush();
        assert_ne!(session.edits(), before);
        assert_eq!(session.animation_frames(), frames);
        assert_eq!(native(group), FramePicture::Blank);
        assert_ne!(actual_texels(&session, held), prior_pixels);
        // These native reads have now laid the explicitly queued select, fill and
        // visibility steps. gpu.flush() only waits for submitted device work;
        // take the retry's unchanged edit owner after the history steps are laid.
        let edits = session.edits();
        assert_eq!(native(group), FramePicture::Blank);
        assert_ne!(actual_texels(&session, held), prior_pixels);
        assert_eq!(session.edits(), edits);

        // Deterministically hold precisely one delivery at NotYet while every other actual
        // native picture (including Blank) runs through the production adapter.
        let waiting = |id| if id == held { FramePicture::NotYet } else { native(id) };
        let due = begin + THUMBS_AGAIN;
        let (early, _) = read_at(&mut bar, &ctx, &session, &frames, due - Duration::from_millis(1), waiting);
        assert!(early.is_empty());
        let (fresh, refreshed) = read_at(&mut bar, &ctx, &session, &frames, due, waiting);
        assert_eq!(fresh, frames);
        assert_eq!(bar.thumbs_read.as_ref().unwrap().pending, [held]);
        assert_eq!(bar.thumbs[&held].id(), prior);
        assert!(uploaded(&bar, &refreshed, held).is_none());
        assert!(!bar.thumbs.contains_key(&group));
        assert!(refreshed.textures_delta.free.contains(&old_group));
        let stable: Vec<_> =
            plain.iter().copied().filter(|id| *id != held).map(|id| (id, bar.thumbs[&id].id())).collect();
        for &(id, _) in &stable {
            assert_eq!(uploaded(&bar, &refreshed, id), Some(actual_texels(&session, id)));
        }

        for n in 2..=4 {
            let at = begin + THUMBS_AGAIN * n;
            let (early, _) = read_at(&mut bar, &ctx, &session, &frames, at - Duration::from_millis(1), waiting);
            assert!(early.is_empty(), "the 250 ms throttle is still enforced");
            let (again, out) = read_at(&mut bar, &ctx, &session, &frames, at, waiting);
            assert_eq!(again, [held], "no other frame is rendered/read back again");
            assert_eq!(bar.thumbs_read.as_ref().unwrap().pending, [held]);
            assert_eq!(bar.thumbs[&held].id(), prior);
            for &(id, texture) in &stable {
                assert_eq!(bar.thumbs[&id].id(), texture);
                assert!(uploaded(&bar, &out, id).is_none());
            }
            assert!(uploaded(&bar, &out, held).is_none());
            assert!(!bar.thumbs.contains_key(&group));
        }
        let (resolved, out) = read_at(&mut bar, &ctx, &session, &frames, begin + THUMBS_AGAIN * 5, native);
        assert_eq!(resolved, [held]);
        assert_eq!(uploaded(&bar, &out, held), Some(actual_texels(&session, held)));
        assert_ne!(bar.thumbs[&held].id(), prior);
        assert!(out.textures_delta.free.contains(&prior));
        assert!(bar.thumbs_read.as_ref().unwrap().pending.is_empty());
        assert_eq!(session.edits(), edits);
        assert_eq!(session.animation_frames(), frames);
        for &(id, texture) in &stable {
            assert_eq!(bar.thumbs[&id].id(), texture);
            assert!(uploaded(&bar, &out, id).is_none());
        }
        let (idle, _) = read_at(&mut bar, &ctx, &session, &frames, begin + THUMBS_AGAIN * 6, native);
        assert!(idle.is_empty());

        // Real reorder and removal both require a full fresh admission, even if a retry was
        // pending in the preceding owner. The still-current artwork's old pictures can wait
        // during the throttle, as before.
        let mut reordered = frames.clone();
        // Isolate the exact order comparison from the edit-number comparison as well.
        reordered.swap(0, 1);
        let (all, _) = read_at(&mut bar, &ctx, &session, &reordered, begin + THUMBS_AGAIN * 6, waiting);
        assert_eq!(all, reordered);
        assert_eq!(bar.thumbs_read.as_ref().unwrap().pending, [held]);
        let before = session.edits();
        assert!(session.move_layer(held, 1));
        let order = session.animation_frames();
        assert_ne!(order, frames);
        assert_ne!(session.edits(), before);
        gpu.flush();
        let (all, _) = read_at(&mut bar, &ctx, &session, &order, begin + THUMBS_AGAIN * 7, native);
        assert_eq!(all, order);
        assert!(bar.thumbs_read.as_ref().unwrap().pending.is_empty());
        assert!(session.delete_layer(held));
        let remaining = session.animation_frames();
        let (all, _) = read_at(&mut bar, &ctx, &session, &remaining, begin + THUMBS_AGAIN * 8, native);
        assert_eq!(all, remaining);
        assert!(!bar.thumbs.contains_key(&held));
        // N=4, 3 held retries plus one resolution: four calls rather than sixteen at the
        // preceding unchanged revision, and eight redundant uploads of the two ready frames avoided.
        eprintln!("animation thumbnail stable retry native source: 4 reads vs former 16 (4 frames × 4 retries)");
    }

    #[test]
    fn native_animation_thumbnail_retry_refuses_same_ids_from_replacement_owner() {
        let make = || {
            let s = CanvasSession::new(24, 24);
            assert!(s.set_page_assist(true));
            assert_ne!(s.add_frame(), 0);
            s
        };
        let first = make();
        let second = make();
        let ids = first.animation_frames();
        assert_eq!(ids, second.animation_frames());
        assert_eq!(first.edits(), second.edits());
        let held = ids[1];
        let picture = |id| {
            if id == held {
                FramePicture::NotYet
            } else {
                FramePicture::Shown {
                    picture: menrva_core::ThumbnailImage { width: 1, height: 1, rgba: vec![255, 0, 0, 255] },
                }
            }
        };
        let ctx = egui::Context::default();
        let mut bar = AnimationBar::default();
        let now = Instant::now();
        let strong = Arc::strong_count(&first);
        let (calls, _) = read_at(&mut bar, &ctx, &first, &ids, now, picture);
        assert_eq!(calls, ids);
        let old = bar.thumbs[&ids[0]].id();
        let weak = Arc::downgrade(&first);
        assert_eq!(Arc::strong_count(&first), strong, "thumbnail owner does not retain the artwork");
        drop(first);
        assert!(weak.upgrade().is_none());

        // Same numeric IDs, same edit number, within the prior owner's throttle. The new
        // native unopened document gives NotYet for both, never displaying the old texture.
        let (calls, out) = read_at(&mut bar, &ctx, &second, &ids, now + Duration::from_millis(1), |id| {
            second.frame_picture(id, FRAME_THUMB_SIDE)
        });
        assert_eq!(calls, ids);
        assert!(bar.thumbs.is_empty());
        assert!(out.textures_delta.free.contains(&old));
        let read = bar.thumbs_read.as_ref().unwrap();
        assert!(std::ptr::eq(read.owner.as_ptr(), Arc::as_ptr(&second)));
        assert_eq!(read.pending, ids);
    }
}
