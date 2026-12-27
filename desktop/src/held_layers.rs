//! Layers lifted out of the layers panel (a row dragged out past its side), held by the pointer
//! while it goes on, as the tablet's are held by a finger while the other hand opens another
//! artwork: held a moment over the top bar's Gallery, the gallery shows; held a moment over an
//! artwork there, it opens; let go over a canvas, they drop there (the core's `LayerBundle` keeps
//! them apart from the artwork they came from meanwhile). Let go over the gallery, or Escape, and
//! they go nowhere.

use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Align2, Color32, CornerRadius, Id, LayerId, Order, Pos2, Rect, TextureHandle, Vec2, pos2, vec2};
use menrva_core::LayerBundle;

use crate::look::{Weight, argb, pc, text};

/// How long held layers stay over the gallery's button, or an artwork, before it opens.
const SPRING: Duration = Duration::from_millis(700);
/// The row held, as a layer's row is: its size, corner and thumbnail.
const WIDTH: f32 = 360.0;
const HEIGHT: f32 = 69.0;
const CORNER: u8 = 8;
const THUMB: Vec2 = vec2(93.0, 61.0);
/// The badge saying letting go lands them (a copy), and the one counting several.
pub(crate) const LANDS: u32 = 0xFF30D158;
const COUNT: u32 = 0xFFFF3B30;

/// The actual initiating contact, never a later synthetic pointer produced
/// by a different finger. Primary covers mouse/pen adapters without raw touch.
#[derive(Clone, Copy)]
enum ContactOwner {
    Primary { since: f64 },
    Touch { device: egui::TouchDeviceId, id: egui::TouchId },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum PointerFrame {
    Holding { at: Option<Pos2>, interrupted: bool },
    Released(Pos2),
    Gone,
}

impl PointerFrame {
    pub(crate) fn at(self) -> Option<Pos2> {
        match self {
            Self::Holding { at, .. } => at,
            Self::Released(at) => Some(at),
            Self::Gone => None,
        }
    }

    pub(crate) fn holding(self) -> bool {
        matches!(self, Self::Holding { .. })
    }
}

fn finite(at: Pos2) -> bool {
    at.x.is_finite() && at.y.is_finite()
}

/// One contact and its once-per-frame observation. Transferred from the row
/// press into the held bundle, so a lift does not acquire a new pointer.
#[derive(Clone, Copy)]
pub(crate) struct Contact {
    owner: ContactOwner,
    frame: u64,
    sample: PointerFrame,
    last_at: Option<Pos2>,
}

impl Contact {
    pub(crate) fn begin(ctx: &egui::Context, at: Pos2) -> Option<Self> {
        if !finite(at) {
            return None;
        }
        let owner = ctx.input(|i| {
            if !i.focused || !i.pointer.primary_down() {
                return None;
            }
            if !i.any_touches() {
                return Some(ContactOwner::Primary { since: i.pointer.press_start_time()? });
            }
            // Native touch input reports the primary button with the same
            // window coordinates as its initiating raw Touch Start. Unknown
            // or ambiguous ownership is not permission to lift a bundle.
            let press = i.events.iter().find_map(|event| match event {
                egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed: true, .. } => {
                    Some(*pos)
                }
                _ => None,
            })?;
            let mut starts = i.events.iter().filter_map(|event| match event {
                egui::Event::Touch { device_id, id, phase: egui::TouchPhase::Start, pos, .. }
                    if pos.distance(press) <= 1.0 =>
                {
                    Some((*device_id, *id))
                }
                _ => None,
            });
            let (device, id) = starts.next()?;
            if starts.next().is_some() {
                return None;
            }
            Some(ContactOwner::Touch { device, id })
        })?;
        Some(Self {
            owner,
            frame: ctx.cumulative_frame_nr(),
            sample: PointerFrame::Holding { at: Some(at), interrupted: false },
            last_at: Some(at),
        })
    }

    pub(crate) fn sample(&mut self, ctx: &egui::Context) -> PointerFrame {
        let frame = ctx.cumulative_frame_nr();
        if frame == self.frame {
            return self.sample;
        }
        let consecutive = self.frame.checked_add(1) == Some(frame);
        self.frame = frame;
        if !consecutive || !self.sample.holding() {
            self.sample = PointerFrame::Gone;
            self.last_at = None;
            return self.sample;
        }
        let sample = ctx.input(|i| {
            if !i.focused
                || i.key_pressed(egui::Key::Escape)
                || i.events.iter().any(|event| matches!(event, egui::Event::WindowFocused(false)))
            {
                return PointerFrame::Gone;
            }
            let interrupted = i.events.iter().any(|event| matches!(event, egui::Event::PointerGone));
            match self.owner {
                ContactOwner::Primary { since } => {
                    // A real final primary release wins over PointerGone. A
                    // new primary press is instead a different gesture.
                    for event in &i.events {
                        if let egui::Event::PointerButton {
                            pos, button: egui::PointerButton::Primary, pressed, ..
                        } = event
                        {
                            return if !*pressed && finite(*pos) {
                                PointerFrame::Released(*pos)
                            } else {
                                PointerFrame::Gone
                            };
                        }
                    }
                    if !i.pointer.primary_down() || i.pointer.press_start_time() != Some(since) {
                        return PointerFrame::Gone;
                    }
                    let at = i.pointer.latest_pos().filter(|at| finite(*at));
                    PointerFrame::Holding { at, interrupted: interrupted || at.is_none() }
                }
                ContactOwner::Touch { device, id } => {
                    let mut moved = None;
                    for event in &i.events {
                        if let egui::Event::Touch { device_id, id: contact, phase, pos, .. } = event
                            && *device_id == device
                            && *contact == id
                        {
                            match phase {
                                egui::TouchPhase::Start | egui::TouchPhase::Cancel => return PointerFrame::Gone,
                                egui::TouchPhase::End => {
                                    return if finite(*pos) {
                                        PointerFrame::Released(*pos)
                                    } else {
                                        PointerFrame::Gone
                                    };
                                }
                                egui::TouchPhase::Move => {
                                    if !finite(*pos) {
                                        return PointerFrame::Gone;
                                    }
                                    moved = Some(*pos);
                                }
                            }
                        }
                    }
                    if !i.any_touches() {
                        return PointerFrame::Gone;
                    }
                    // With no owned move, another finger's pointer must not
                    // replace this one. If the primary pointer vanished,
                    // wait for the real contact to reappear before dwelling.
                    let at =
                        moved.or_else(|| (!interrupted && i.pointer.primary_down()).then_some(self.last_at).flatten());
                    PointerFrame::Holding { at, interrupted: interrupted || at.is_none() }
                }
            }
        });
        self.last_at = match sample {
            PointerFrame::Holding { at, .. } => at,
            _ => None,
        };
        self.sample = sample;
        sample
    }

    // Older direct drop_held tests exercise the bundle insertion, not input.
    #[cfg(test)]
    pub(crate) fn unused_insertion_fixture() -> Self {
        Self { owner: ContactOwner::Primary { since: 0.0 }, frame: 0, sample: PointerFrame::Gone, last_at: None }
    }
}

/// What held layers stay over that opens if they stay long enough.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Spring {
    /// The top bar's Gallery.
    Gallery,
    /// Exact visible Gallery entry revision and listing generation.
    Artwork { dir: String, modified_ms: i64, refresh: u64 },
}

struct Hover {
    target: Spring,
    since: Instant,
    owner: Option<crate::gallery::PreviewOwner>,
    refused: bool,
}

fn hover_step(hover: &mut Option<Hover>, under: Option<Spring>, now: Instant) -> Option<Spring> {
    let same = hover.as_ref().zip(under.as_ref()).is_some_and(|(h, target)| &h.target == target);
    if !same {
        *hover = under.map(|target| {
            let owner = match &target {
                Spring::Gallery => None,
                Spring::Artwork { dir, modified_ms, .. } => crate::gallery::PreviewOwner::observe(dir, *modified_ms),
            };
            let refused = matches!(&target, Spring::Artwork { .. }) && owner.is_none();
            Hover { target, since: now, owner, refused }
        });
        return None;
    }
    let h = hover.as_mut()?;
    if h.refused || now.saturating_duration_since(h.since) < SPRING {
        return None;
    }
    let current = match &h.target {
        Spring::Gallery => true,
        Spring::Artwork { dir, modified_ms, .. } => {
            h.owner.as_ref().is_some_and(|owner| owner.still_current(dir, *modified_ms))
        }
    };
    if !current {
        // Do not silently re-admit a replacement while the same stale
        // displayed cell remains under the pointer. A new target/refresh
        // must begin its own dwell.
        h.refused = true;
        return None;
    }
    hover.take().map(|h| h.target)
}

/// What became of held layers this frame.
pub enum Outcome {
    Holding,
    /// They stayed over what opens long enough.
    Open(Spring),
    /// Let go there (window points).
    Dropped(Pos2),
    /// Let go nowhere (Escape).
    Gone,
}

pub struct Held {
    pub bundle: Arc<LayerBundle>,
    /// The row lifted, and the artwork it came from (its folder in the gallery).
    pub layer: u64,
    pub from: Option<String>,
    /// How many layers and groups they are (a group with what is in it counting once).
    pub items: u32,
    name: String,
    thumbnail: Option<TextureHandle>,
    /// Where the pointer holds the row, from its corner.
    grab: Vec2,
    /// What they stay over, and since when.
    hover: Option<Hover>,
    contact: Contact,
}

impl Held {
    pub fn new(
        bundle: Arc<LayerBundle>,
        layer: u64,
        from: Option<String>,
        thumbnail: Option<TextureHandle>,
        grab: Vec2,
        contact: Contact,
    ) -> Held {
        let (items, name) = (bundle.items(), bundle.name());
        Held { bundle, layer, from, items, name, thumbnail, grab, hover: None, contact }
    }

    pub(crate) fn sample(&mut self, ctx: &egui::Context) -> PointerFrame {
        self.contact.sample(ctx)
    }

    /// A covering editor does not accept drops or dwell, but its frames
    /// still observe the contact so a hidden release cannot be replayed.
    pub(crate) fn suspend(&mut self, ctx: &egui::Context) -> bool {
        self.hover = None;
        self.sample(ctx).holding()
    }

    /// Both target eligibility and this dispatch consume the caller's same
    /// initiating-contact observation, including its real release point.
    pub(crate) fn frame(
        &mut self,
        ctx: &egui::Context,
        sample: PointerFrame,
        under: Option<Spring>,
        lands: bool,
    ) -> Outcome {
        let at = match sample {
            PointerFrame::Gone => {
                self.hover = None;
                return Outcome::Gone;
            }
            PointerFrame::Released(at) => {
                self.hover = None;
                return Outcome::Dropped(at);
            }
            PointerFrame::Holding { at: None, .. } => {
                self.hover = None;
                return Outcome::Holding;
            }
            PointerFrame::Holding { at: Some(at), interrupted } => {
                if interrupted {
                    self.hover = None;
                }
                at
            }
        };
        self.draw(ctx, at, lands);
        ctx.request_repaint();
        hover_step(&mut self.hover, under, Instant::now()).map_or(Outcome::Holding, Outcome::Open)
    }

    /// The row held, its corner `grab` from `at`: blue as the current row, its thumbnail and name,
    /// a count if they are several, and a green plus where letting go lands them.
    fn draw(&self, ctx: &egui::Context, at: Pos2, lands: bool) {
        let painter = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("held layers")));
        let row = Rect::from_min_size(at - self.grab, vec2(WIDTH, HEIGHT));
        painter.rect_filled(
            row.translate(vec2(0.0, 4.0)).expand(2.0),
            CornerRadius::same(CORNER),
            Color32::from_black_alpha(60),
        );
        painter.rect_filled(row, CornerRadius::same(CORNER), argb(pc::ACCENT));
        let thumb = Rect::from_min_size(pos2(row.left() + 4.0, row.center().y - THUMB.y / 2.0), THUMB);
        painter.rect_filled(thumb, CornerRadius::same(4), argb(crate::layers::THUMB_BACKGROUND));
        if let Some(t) = &self.thumbnail {
            let size = t.size_vec2();
            let fit = (thumb.width() / size.x.max(1.0)).min(thumb.height() / size.y.max(1.0));
            let shown = Rect::from_center_size(thumb.center(), size * fit);
            painter.image(t.id(), shown, Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        let name_at = pos2(thumb.right() + 12.0, row.center().y);
        let clip = Rect::from_min_max(pos2(name_at.x, row.top()), pos2(row.right() - 12.0, row.bottom()));
        text(
            &painter.with_clip_rect(clip),
            name_at,
            Align2::LEFT_CENTER,
            &self.name,
            17.0,
            Weight::Regular,
            Color32::WHITE,
        );
        let badge = |centre: Pos2, fill: u32, label: &str| {
            painter.circle_filled(centre, 12.0, argb(fill));
            text(&painter, centre, Align2::CENTER_CENTER, label, 15.0, Weight::Medium, Color32::WHITE);
        };
        if self.items > 1 {
            badge(row.left_top() + vec2(4.0, 4.0), COUNT, &self.items.to_string());
        }
        if lands {
            badge(row.right_top() + vec2(-4.0, 4.0), LANDS, "+");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, PointerButton, RawInput, TouchDeviceId, TouchId, TouchPhase};

    fn input<T>(ctx: &egui::Context, events: Vec<Event>, mut f: impl FnMut(&egui::Context) -> T) -> T {
        let mut result = None;
        let mut output = ctx.clone().run_ui(RawInput { events, ..Default::default() }, |ui| {
            result = Some(f(ui.ctx()));
        });
        output.textures_delta.clear();
        result.unwrap()
    }

    fn button(pos: Pos2, pressed: bool) -> Event {
        Event::PointerButton { pos, button: PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }
    }
    fn touch(id: u64, phase: TouchPhase, pos: Pos2) -> Event {
        Event::Touch { device_id: TouchDeviceId(1), id: TouchId(id), phase, pos, force: None }
    }

    #[test]
    fn native_held_pointer_final_release_and_cancel_belong_only_to_initiating_contact() {
        let ctx = egui::Context::default();
        let start = pos2(23.0, 47.0);
        let final_at = pos2(460.0, 180.0);
        let mut mouse = input(&ctx, vec![Event::PointerMoved(start), button(start, true)], |ctx| {
            Contact::begin(ctx, start).unwrap()
        });
        let released = input(&ctx, vec![button(final_at, false), Event::PointerGone], |ctx| {
            let sample = mouse.sample(ctx);
            assert_eq!(mouse.sample(ctx), sample, "one frame observation");
            sample
        });
        assert_eq!(released, PointerFrame::Released(final_at));
        assert_eq!(input(&ctx, vec![], |ctx| mouse.sample(ctx)), PointerFrame::Gone);

        let mut touch_owner = input(
            &ctx,
            vec![touch(1, TouchPhase::Start, start), Event::PointerMoved(start), button(start, true)],
            |ctx| Contact::begin(ctx, start).unwrap(),
        );
        let other = pos2(11.0, 12.0);
        assert_eq!(
            input(&ctx, vec![touch(2, TouchPhase::Start, other)], |ctx| touch_owner.sample(ctx)),
            PointerFrame::Holding { at: Some(start), interrupted: false }
        );
        let moved = pos2(200.0, 230.0);
        assert_eq!(
            input(
                &ctx,
                vec![
                    touch(1, TouchPhase::Move, moved),
                    Event::PointerMoved(moved),
                    touch(2, TouchPhase::Move, other + vec2(50.0, 60.0))
                ],
                |ctx| touch_owner.sample(ctx)
            ),
            PointerFrame::Holding { at: Some(moved), interrupted: false }
        );
        assert_eq!(
            input(&ctx, vec![touch(2, TouchPhase::End, other)], |ctx| touch_owner.sample(ctx)),
            PointerFrame::Holding { at: Some(moved), interrupted: false }
        );
        assert_eq!(
            input(
                &ctx,
                vec![touch(1, TouchPhase::End, final_at), button(final_at, false), Event::PointerGone],
                |ctx| touch_owner.sample(ctx)
            ),
            PointerFrame::Released(final_at)
        );

        let mut cancelled = input(
            &ctx,
            vec![touch(3, TouchPhase::Start, start), Event::PointerMoved(start), button(start, true)],
            |ctx| Contact::begin(ctx, start).unwrap(),
        );
        assert_eq!(
            input(&ctx, vec![touch(3, TouchPhase::Cancel, final_at), Event::PointerGone], |ctx| cancelled.sample(ctx)),
            PointerFrame::Gone
        );
        assert_eq!(input(&ctx, vec![button(final_at, false)], |ctx| cancelled.sample(ctx)), PointerFrame::Gone);

        let mut lost = input(&ctx, vec![Event::PointerMoved(start), button(start, true)], |ctx| {
            Contact::begin(ctx, start).unwrap()
        });
        assert_eq!(
            input(
                &ctx,
                vec![Event::WindowFocused(false), button(final_at, false), Event::WindowFocused(true)],
                |ctx| lost.sample(ctx)
            ),
            PointerFrame::Gone
        );
        let mut skipped = input(&ctx, vec![Event::PointerMoved(start), button(start, true)], |ctx| {
            Contact::begin(ctx, start).unwrap()
        });
        input(&ctx, vec![], |_| ());
        assert_eq!(input(&ctx, vec![button(final_at, false)], |ctx| skipped.sample(ctx)), PointerFrame::Gone);
    }

    #[test]
    fn native_held_spring_resets_dwell_after_gap_and_refuses_same_path_replacement() {
        let now = Instant::now();
        let mut hover = None;
        assert!(hover_step(&mut hover, Some(Spring::Gallery), now).is_none());
        assert!(hover_step(&mut hover, None, now + SPRING).is_none());
        assert!(hover_step(&mut hover, Some(Spring::Gallery), now + SPRING * 2).is_none());
        assert_eq!(hover_step(&mut hover, Some(Spring::Gallery), now + SPRING * 3), Some(Spring::Gallery));

        let root = std::env::temp_dir().join(format!("menrva-held-dwell-owner-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("art");
        std::fs::create_dir_all(&dir).unwrap();
        let doc = dir.join("artwork.json");
        let bytes = b"{\"name\":\"A\"}";
        std::fs::write(&doc, bytes).unwrap();
        let stamp = std::fs::metadata(&doc).unwrap().modified().unwrap();
        let modified_ms = stamp.duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as i64;
        let spring = Spring::Artwork { dir: dir.to_string_lossy().into_owned(), modified_ms, refresh: 1 };
        assert!(hover_step(&mut hover, Some(spring.clone()), now).is_none());
        assert!(!hover.as_ref().unwrap().refused);
        let aside = root.join("retained");
        std::fs::rename(&dir, &aside).unwrap();
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(&doc, bytes).unwrap();
        std::fs::File::options().write(true).open(&doc).unwrap().set_modified(stamp).unwrap();
        assert!(hover_step(&mut hover, Some(spring.clone()), now + SPRING).is_none());
        assert!(hover.as_ref().unwrap().refused);
        assert!(hover_step(&mut hover, Some(spring.clone()), now + SPRING * 2).is_none());
        assert_eq!(std::fs::read(aside.join("artwork.json")).unwrap(), bytes.as_slice());
        let Spring::Artwork { dir, modified_ms, .. } = spring else { unreachable!() };
        let refreshed = Spring::Artwork { dir, modified_ms, refresh: 2 };
        assert!(hover_step(&mut hover, Some(refreshed.clone()), now + SPRING * 3).is_none());
        assert_eq!(hover_step(&mut hover, Some(refreshed.clone()), now + SPRING * 4), Some(refreshed));
        std::fs::remove_dir_all(root).unwrap();
    }
}
