//! The reference window, as the Android app's (ui/ReferenceUi.kt): the whole canvas as it is, or a
//! picture to work from, floating over the canvas. Its grab line drags it; the round button closes
//! it (Reference off); unseen handles over its bottom corners size it. Its bars lie over the
//! picture, and a click on it slides them away and back. Each artwork keeps its own window (the
//! core saves it with the artwork): shown, what it shows, its size and place, and its picture.

use menrva_core::tr;

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use egui::{Align2, Color32, Id, Order, Pos2, Rect, Sense, Stroke, TextureHandle, Vec2, pos2, vec2};
use menrva_core::{
    CanvasSession, ReferenceShows, ReferenceSizes, ReferenceView, ReferenceWindowState, ThumbnailImage,
    reference_canvas_side, reference_picture_point, reference_picture_rect, reference_view_pinched,
    reference_window_first_size, reference_window_fitted, reference_window_size,
};

use crate::icons;
use crate::look::{Look, Themed, Weight, argb, pc, text};

// the dark bars are glass, like the panels: what the picture has under them shows through, blurred
const BAR: Themed = Themed(0xDE1E1E1E, 0xFFEDEDED);
const PICTURE: Themed = Themed(0xFF333333, 0xFFF0F0F0);
const GRAB_LINE: Themed = Themed(0x80BFBFBF, 0xFF909090);
const TITLE: Themed = Themed(0xFFC5C5C5, 0xFF3A3A3A);
const CLOSE: Themed = Themed(0x94181818, 0xFFFAFAFA);
const CLOSE_EDGE: Themed = Themed(0x80515151, 0xFFE0E0E0);
const CLOSE_INK: Themed = Themed(0xFFA5A5A5, 0xFF595959);
const SEGMENT_TRACK: Themed = Themed(0x17FFFFFF, 0xFFD7D7D7);
const IMPORT: Themed = Themed(0xFF4D4D4D, 0xFFD7D7D7);
const MUTED: Themed = Themed(0xFFAAAAAA, 0xFF3B3B3B);
const TOP_BAR: f32 = 64.0;
const BOTTOM_BAR: f32 = 45.0;
const CORNER: f32 = 24.0;
const HANDLE: f32 = 60.0;
/// How far down from the window's top a drag moves it, the bars shown or not.
const GRAB: f32 = 16.0;
/// How long the bars take to slide away or back (seconds).
const BARS_SLIDE: f32 = 0.3;
/// How long a second click may take to make two (seconds).
const SECOND_CLICK: Duration = Duration::from_millis(300);
/// How many pixels a picture's longer side has as the bars' glass: drawn back up, that's its blur.
const GLASS_SIDE: usize = 24;
/// Its picture's size before an artwork gives it its first (see `reference_window_first_size`), and
/// how far above the screen's bottom its top first is, whatever the canvas's shape: where a
/// screen-shaped canvas's (532 tall with its bars) has it, 50 above the bottom.
const START: Vec2 = Vec2 { x: 350.0, y: 423.0 };
const FIRST_TOP: f32 = 50.0 + 532.0;
/// How far down and right of the window it is opened from another window opens (points).
const ANOTHER_STEP: f32 = 24.0;
/// The canvas is read again at most this often while it changes (at the size the window shows it:
/// the core's `reference_canvas_side`): twenty times a second, following a stroke as it is drawn.
const REFRESH: Duration = Duration::from_millis(50);
/// How often the window looks whether a read on its way has come.
const READ_LOOK: Duration = Duration::from_millis(16);
/// Held by a read of the windows' picture while it is made.
pub(crate) static READS: Mutex<()> = Mutex::new(());
/// The side of the picture of a model it shows.
const MODEL_PIXELS: u32 = 720;

/// How far a press may move and still be held still (points), for the eyedropper.
const STILL: f32 = 6.0;

/// A picture's pixels (RGBA), to pick colours from.
struct Pixels {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

/// Imported display proxies are straight sRGB; live canvas/model
/// readbacks retain their existing artwork-code interpretation and are
/// associated. They must not be treated as interchangeable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PickSpace {
    DisplaySrgb,
    ArtworkRgb,
}

struct ReferenceSample<'a> {
    pixels: &'a Pixels,
    x: usize,
    y: usize,
    per: f32,
    space: PickSpace,
    rgb: Option<u32>,
}
fn straight_sample(pixel: [u8; 4], space: PickSpace) -> [u8; 4] {
    if space == PickSpace::DisplaySrgb {
        return pixel;
    }
    let [r, g, b, a] = pixel;
    if a == 0 {
        return [0; 4];
    }
    let alpha = u32::from(a);
    let un = |v: u8| ((u32::from(v) * 255 + alpha / 2) / alpha).min(255) as u8;
    [un(r), un(g), un(b), a]
}
static NEXT_REFERENCE_PICK: AtomicU64 = AtomicU64::new(1);

/// The window's picture sized `size` (between the bars) as it shows on `screen`: within its least
/// and most, and no bigger than the screen.
fn shown_size(size: Vec2, screen: Rect) -> Vec2 {
    let fitted = reference_window_size(size.x, size.y, screen.width(), screen.height());
    vec2(fitted.width, fitted.height)
}

/// Where a window `size` big at `at` goes to be all on `screen` (its top left, if it is bigger).
fn on_screen(at: Pos2, size: Vec2, screen: Rect) -> Pos2 {
    let o = screen.min;
    let fitted = reference_window_fitted(at.x - o.x, at.y - o.y, size.x, size.y, screen.width(), screen.height());
    pos2(fitted.x + o.x, fitted.y + o.y)
}

/// The picture of `width` x `height` `rgba` pixels made a few pixels across, inside a clear pixel
/// so that its edge blurs too: the bars' glass.
fn glass_of(width: usize, height: usize, rgba: &[u8]) -> egui::ColorImage {
    let scale = GLASS_SIDE as f32 / width.max(height).max(1) as f32;
    let small = |v: usize| ((v as f32 * scale).round() as usize).max(1);
    let (w, h) = (small(width), small(height));
    let mut pixels = vec![Color32::TRANSPARENT; (w + 2) * (h + 2)];
    for y in 0..h {
        for x in 0..w {
            // the mean of the picture's pixels under this one
            let (x0, x1) = (x * width / w, ((x + 1) * width / w).max(x * width / w + 1));
            let (y0, y1) = (y * height / h, ((y + 1) * height / h).max(y * height / h + 1));
            let mut sum = [0u32; 4];
            for row in y0..y1.min(height) {
                let line = rgba.get((row * width + x0) * 4..(row * width + x1.min(width)) * 4).unwrap_or_default();
                for px in line.as_chunks::<4>().0 {
                    for (s, v) in sum.iter_mut().zip(px) {
                        *s += u32::from(*v);
                    }
                }
            }
            let n = ((x1 - x0) * (y1 - y0)).max(1) as u32;
            let [r, g, b, a] = sum.map(|v| (v / n) as u8);
            if let Some(p) = pixels.get_mut((y + 1) * (w + 2) + x + 1) {
                *p = Color32::from_rgba_premultiplied(r, g, b, a);
            }
        }
    }
    egui::ColorImage::new([w + 2, h + 2], pixels)
}

/// What the eyedropper on the window's picture did. A moving candidate
/// is not a brush change. Only its own actual release can commit the
/// final visible sample (no colour at fully transparent pixels).
pub enum Picked {
    Moving { owner: u64, space: PickSpace, at: Pos2, side: usize, rgba: Vec<u8>, rgb: Option<u32> },
    Done { owner: u64, space: PickSpace, rgb: Option<u32> },
    Unavailable { owner: u64, at: Pos2 },
    Invalid { owner: u64 },
}
impl Picked {
    fn owner(&self) -> u64 {
        match self {
            Self::Moving { owner, .. }
            | Self::Done { owner, .. }
            | Self::Unavailable { owner, .. }
            | Self::Invalid { owner } => *owner,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Canvas,
    Image,
    /// The model, turned by a finger or the mouse.
    Model,
}

/// A read of the canvas (or of the model, `model`) on its way from a thread of its own, made as the
/// artwork's edits were `edits`; `again` if the picture is wanted again once it has come.
struct Reading {
    edits: u64,
    model: bool,
    /// The side the canvas is read at (the model's, for the model).
    side: u32,
    again: bool,
    done: std::sync::mpsc::Receiver<Option<Read>>,
}

/// The canvas (or the model) as read, made ready to show on the thread that read it: its picture,
/// the same to show crisp when magnified if it is the canvas at its own size, that picture a few
/// pixels across for the bars' glass, and its pixels to pick colours from.
struct Read {
    picture: egui::ColorImage,
    crisp: Option<egui::ColorImage>,
    glass: egui::ColorImage,
    pixels: Pixels,
}

impl Read {
    /// `t` (premultiplied) of the canvas `session` shows.
    fn of(t: ThumbnailImage, session: &CanvasSession) -> Read {
        let (width, height) = (t.width as usize, t.height as usize);
        let picture = egui::ColorImage::from_rgba_premultiplied([width, height], &t.rgba);
        Read {
            crisp: (t.width == session.info().width).then(|| picture.clone()),
            picture,
            glass: glass_of(width, height, &t.rgba),
            pixels: Pixels { width, height, rgba: t.rgba },
        }
    }
}

/// What a window's top bar asked of the app, beside what the window does itself.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    /// Another window opened (+, while a plugin lets more be open).
    Another,
    /// A window opened besides the artwork's own closed (the artwork's own just hides).
    Close,
}

pub struct Reference {
    pub on: bool,
    /// Which of the artwork's windows it is: 0 its own (Reference in the Canvas tab), then those
    /// opened besides it.
    pub index: u32,
    /// Whether + shows, opening another (a plugin lets more be open than are), and what the top
    /// bar asked since the app last looked.
    pub can_add: bool,
    pub asked: Option<Asked>,
    mode: Mode,
    /// The queued model turn (dx, dy) and the actually shown area's width, in the same points.
    /// The next frame may have a different window size.
    turned: Option<(f32, f32, f32)>,
    turn_from: Option<Pos2>,
    /// Where the window is (its top left, points), once placed, and its picture's size.
    at: Option<Pos2>,
    size: Vec2,
    /// Its picture's size until it is sized: 350 wide, the whole window the canvas's shape, so the
    /// canvas fills it (the core's).
    first: Vec2,
    /// The canvas as last read (and its edits then, and when), and the picture imported.
    canvas: Option<TextureHandle>,
    /// The same picture shown magnified, its pixels crisp as on the canvas: when it is the canvas
    /// at its own size (not made smaller).
    canvas_crisp: Option<TextureHandle>,
    canvas_edits: Option<u64>,
    /// The side the canvas was last read at (0: not yet).
    canvas_side: u32,
    read_at: Option<Instant>,
    reading: Option<Reading>,
    image: Option<TextureHandle>,
    canvas_pixels: Option<Pixels>,
    image_pixels: Option<Pixels>,
    /// How each is shown, zoomed and moved on its own (the core's view of it).
    canvas_view: ReferenceView,
    image_view: ReferenceView,
    /// Each picture a few pixels across, for the bars' glass.
    canvas_glass: Option<TextureHandle>,
    image_glass: Option<TextureHandle>,
    /// A press on the picture: when and where (points), and whether it became the eyedropper.
    press: Option<(Instant, Pos2)>,
    picking: Option<u64>,
    /// The bars are slid out of the way; a click that may yet be the first of two came then.
    bars_hidden: bool,
    click: Option<Instant>,
    /// The window as the artwork last had it, and its picture (a PNG), to be shown when it next
    /// shows.
    kept: Option<ReferenceWindowState>,
    picture_due: Option<Vec<u8>>,
}

impl Default for Reference {
    fn default() -> Reference {
        Reference {
            on: false,
            index: 0,
            can_add: false,
            asked: None,
            mode: Mode::Canvas,
            turned: None,
            turn_from: None,
            at: None,
            size: START,
            first: START,
            canvas: None,
            canvas_crisp: None,
            canvas_edits: None,
            canvas_side: 0,
            read_at: None,
            reading: None,
            image: None,
            canvas_pixels: None,
            image_pixels: None,
            canvas_view: ReferenceView::default(),
            image_view: ReferenceView::default(),
            canvas_glass: None,
            image_glass: None,
            press: None,
            picking: None,
            bars_hidden: false,
            click: None,
            kept: None,
            picture_due: None,
        }
    }
}

impl Reference {
    /// The window as artwork `session` left it, nothing of another's kept (none if it never had
    /// one).
    pub fn restore(&mut self, session: &CanvasSession) {
        let index = self.index;
        let info = session.info();
        let first = reference_window_first_size(info.width, info.height);
        let first = vec2(first.width, first.height);
        let Some(w) = session.reference_window_at(index) else {
            *self = Reference { index, size: first, first, ..Reference::default() };
            return;
        };
        *self = Reference {
            on: w.shown,
            index,
            mode: match w.shows {
                ReferenceShows::Image => Mode::Image,
                // a face needs face tracking, which this app doesn't have: the canvas shows
                ReferenceShows::Canvas | ReferenceShows::Face => Mode::Canvas,
                ReferenceShows::Model => Mode::Model,
            },
            at: w.placed.then(|| pos2(w.x, w.y)),
            size: if w.sized { vec2(w.width, w.height) } else { first },
            first,
            canvas_view: w.canvas_view,
            image_view: w.image_view,
            kept: Some(w),
            picture_due: session.reference_picture_at(index),
            ..Reference::default()
        };
    }

    /// Window `index` of the artwork `session` has, as it left it.
    pub fn at(session: &CanvasSession, index: u32) -> Reference {
        let mut window = Reference { index, ..Reference::default() };
        window.restore(session);
        window
    }

    /// The window as the artwork keeps it, for another opened from it: a little down and right of
    /// it, as big, showing the canvas as it fits.
    pub fn another(&self) -> ReferenceWindowState {
        let at = self.at.map(|p| p + vec2(ANOTHER_STEP, ANOTHER_STEP));
        ReferenceWindowState {
            shown: true,
            shows: ReferenceShows::Canvas,
            placed: at.is_some(),
            x: at.map_or(0.0, |p| p.x),
            y: at.map_or(0.0, |p| p.y),
            canvas_view: ReferenceView::default(),
            image_view: ReferenceView::default(),
            ..self.state()
        }
    }

    /// The window as it is now, as the artwork keeps it.
    fn state(&self) -> ReferenceWindowState {
        let at = self.at.unwrap_or_default();
        ReferenceWindowState {
            shown: self.on,
            shows: match self.mode {
                Mode::Canvas => ReferenceShows::Canvas,
                Mode::Image => ReferenceShows::Image,
                Mode::Model => ReferenceShows::Model,
            },
            sized: self.size != self.first,
            width: self.size.x,
            height: self.size.y,
            placed: self.at.is_some(),
            x: at.x,
            y: at.y,
            canvas_view: self.canvas_view,
            image_view: self.image_view,
        }
    }

    /// Tells the artwork of any change to the window since it last was.
    pub fn keep(&mut self, session: &CanvasSession) {
        let now = self.state();
        if self.kept != Some(now) {
            session.set_reference_window_at(self.index, now);
            self.kept = Some(now);
        }
    }

    /// The already-admitted display proxy is the window's picture now.
    fn take_picture(&mut self, ctx: &egui::Context, picture: image::DynamicImage) {
        // The core's display proxy is RGBA8. Keep its original straight
        // allocation for the eyedropper, rather than cloning it again.
        let rgba = picture.into_rgba8();
        let size = [rgba.width() as usize, rgba.height() as usize];
        let image = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
        // epaint's raw view is exactly its Color32 premultiplied bytes.
        // The former flattened Vec was a copy of these, not straight RGBA.
        let glass = glass_of(size[0], size[1], image.as_raw());
        self.image_glass = Some(ctx.load_texture("reference picture glass", glass, egui::TextureOptions::LINEAR));
        self.image = Some(ctx.load_texture("reference picture", image, egui::TextureOptions::LINEAR));
        self.image_pixels = Some(Pixels { width: size[0], height: size[1], rgba: rgba.into_raw() });
    }

    /// The canvas (or the model) read again for the picture while it changes, at most every
    /// [`REFRESH`], on a thread of its own: this thread takes the pen's input and draws the frames,
    /// and they waited on each read after a stroke (for the GPU's copy, and in 0.0.7 for the
    /// stroke's end laid at once as well, most of a second with a heavy brush). The picture is
    /// taken once it has come.
    fn read_canvas(&mut self, ctx: &egui::Context, session: &Arc<CanvasSession>) {
        if let Some(reading) = &self.reading {
            match reading.done.try_recv() {
                Ok(picture) => {
                    let Reading { edits, model, side, again, .. } = *reading;
                    self.reading = None;
                    // (one of the model while the window turned to the canvas, or the other way, is
                    // no use; none read is tried again in a while)
                    if let Some(read) = picture.filter(|_| model == (self.mode == Mode::Model)) {
                        self.take_canvas(ctx, read);
                        self.canvas_edits = (!again).then_some(edits);
                        self.canvas_side = side;
                    }
                    // a turn of the model or another kind asked for meanwhile is read at once
                    self.read_at = (!again).then(Instant::now);
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(READ_LOOK);
                    return;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.reading = None;
                    self.read_at = Some(Instant::now());
                }
            }
        }
        let edits = session.edits();
        let model = self.mode == Mode::Model;
        // as sharp as the window shows it, zoomed as it is: read again once that is another size
        let side = if model { MODEL_PIXELS } else { self.canvas_side(ctx, session) };
        // (a stroke under way, drawn further, is read too: the window follows it as it is drawn)
        if self.canvas_edits == Some(edits)
            && (model || (self.canvas_side == side && !session.reference_canvas_changed()))
        {
            return;
        }
        if let Some(at) = self.read_at
            && at.elapsed() < REFRESH
        {
            ctx.request_repaint_after(REFRESH - at.elapsed());
            return;
        }
        let (done, reading) = std::sync::mpsc::channel();
        let session = Arc::clone(session);
        let started = std::thread::Builder::new().name("procraft-reference-read".into()).spawn(move || {
            // one read at a time: the windows showing the canvas take the same picture, read once
            let _one = READS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            // (it waits for the frames to lay a stroke's end, as a read from the thread that
            // draws them couldn't)
            let picture = if model { session.reference_model_picture(side) } else { session.reference_canvas(side) };
            let _ = done.send(picture.map(|t| Read::of(t, &session)));
        });
        match started {
            Ok(_) => {
                self.reading = Some(Reading { edits, model, side, again: false, done: reading });
                ctx.request_repaint_after(READ_LOOK);
            }
            Err(e) => {
                log::warn!("the Reference window's picture isn't read: {e}");
                self.read_at = Some(Instant::now());
            }
        }
    }

    /// The side to read the canvas at for the window as it shows now: a pixel of it for each pixel
    /// of the screen it covers, zoomed as it is (see `reference_canvas_side`).
    fn canvas_side(&self, ctx: &egui::Context, session: &CanvasSession) -> u32 {
        let size = shown_size(self.size, ctx.content_rect());
        let pixels = ctx.pixels_per_point();
        let info = session.info();
        reference_canvas_side(
            size.x * pixels,
            (TOP_BAR + size.y + BOTTOM_BAR) * pixels,
            self.canvas_view.zoom,
            info.width,
            info.height,
        )
    }

    /// `read` (the canvas or the model) is the window's picture now.
    fn take_canvas(&mut self, ctx: &egui::Context, read: Read) {
        let crisp =
            egui::TextureOptions { magnification: egui::TextureFilter::Nearest, ..egui::TextureOptions::LINEAR };
        self.canvas_crisp = read.crisp.map(|image| ctx.load_texture("reference canvas crisp", image, crisp));
        self.canvas = Some(ctx.load_texture("reference canvas", read.picture, egui::TextureOptions::LINEAR));
        self.canvas_glass = Some(ctx.load_texture("reference canvas glass", read.glass, egui::TextureOptions::LINEAR));
        self.canvas_pixels = Some(read.pixels);
    }

    /// The picture is read again at once: the model turned, or the window shows another kind.
    fn read_again(&mut self) {
        (self.canvas_edits, self.read_at) = (None, None);
        if let Some(reading) = &mut self.reading {
            reading.again = true;
        }
    }

    fn import(&mut self, ctx: &egui::Context, session: &CanvasSession) {
        let Some(path) = crate::files::dialog()
            .set_title(tr("Import Image"))
            .add_filter(tr("Pictures"), &["png", "jpg", "jpeg", "webp", "gif", "bmp", "tif", "tiff"])
            .pick_file()
        else {
            return;
        };
        if !std::fs::read(&path).ok().is_some_and(|bytes| self.import_picture_bytes(ctx, session, bytes)) {
            crate::files::tell(tr("Can't import it"), tr("This picture can't be opened."));
        }
    }

    /// Only replace the displayed texture, straight eyedropper pixels and
    /// view after the core owner prepares and retains the actual managed
    /// sRGB display proxy. Its encoder borrows the admitted straight
    /// pixels; do not persist the premultiplied texture.
    fn import_picture_bytes(&mut self, ctx: &egui::Context, session: &CanvasSession, bytes: Vec<u8>) -> bool {
        let Some(picture) = session.import_reference_display(self.index, bytes) else { return false };
        self.take_picture(ctx, picture);
        self.image_view = ReferenceView::default();
        true
    }

    /// Carries a measured model turn to the core, then requests the new picture. The width
    /// belongs to the interaction that queued the turn, not the stored preferred size or the
    /// possibly resized next frame.
    fn send_model_turn(&mut self, send: impl FnOnce(f32, f32, f32)) {
        if let Some((dx, dy, side)) = self.turned.take()
            && (dx != 0.0 || dy != 0.0)
        {
            send(dx, dy, side);
            self.read_again();
        }
    }

    /// Shows the window while Reference is on; the eyedropper held on its picture (`hold` held
    /// still opens it) says what it picks.
    pub fn show(
        &mut self,
        ctx: &egui::Context,
        look: &mut Look,
        session: &Arc<CanvasSession>,
        hold: Duration,
    ) -> Option<Picked> {
        if !self.on {
            self.press = None;
            return self.picking.take().map(|owner| Picked::Invalid { owner });
        }
        let mut picked = None;
        // the model turned since it was last drawn: drawn again at once
        self.send_model_turn(|dx, dy, side| session.reference_model_turn(dx, dy, side));
        if matches!(self.mode, Mode::Canvas | Mode::Model) {
            self.read_canvas(ctx, session);
        }
        let screen = ctx.content_rect();
        // as big as it was sized, within its least and most, and no bigger than the screen
        let size = shown_size(self.size, screen);
        let tall = TOP_BAR + size.y + BOTTOM_BAR;
        // (an artwork's picture may be from before pictures were kept no bigger)
        if let Some(png) = self.picture_due.take()
            && let Some(picture) = menrva_core::reference_display_input(&png)
        {
            self.invalidate_pick(&mut picked);
            self.take_picture(ctx, picture);
        }
        // the first time: in the middle, in the lower half of the screen; then where it was put,
        // all of it on the screen (an artwork may have left it on a screen of another shape, or the
        // window may have shrunk)
        let first = || {
            let top = (screen.bottom() - FIRST_TOP).min(screen.bottom() - tall);
            pos2(screen.center().x - size.x / 2.0, top.max(screen.top()))
        };
        let at = on_screen(*self.at.get_or_insert_with(first), vec2(size.x, tall), screen);
        let window = Rect::from_min_size(at, vec2(size.x, tall));
        // room round it for the handles, which reach past its corners
        let reach = window.expand2(vec2(HANDLE / 2.0 - 12.0, 0.0)).with_max_y(window.bottom() + HANDLE / 2.0 - 15.0);
        let shown_bars =
            ctx.animate_bool_with_time(Id::unique("reference bars").with(self.index), !self.bars_hidden, BARS_SLIDE);
        let mut close = false;
        let mut import = false;
        let id = Id::unique("reference").with(self.index);
        egui::Area::new(id).fixed_pos(reach.min).order(Order::Middle).show(ctx, |ui| {
            // allocated, so the canvas under it takes no press
            ui.allocate_rect(reach, Sense::hover());
            let painter = ui.painter();
            let shadow =
                egui::epaint::Shadow { offset: [0, 4], blur: 36, spread: 0, color: Color32::from_black_alpha(0x55) };
            painter.add(shadow.as_shape(window, CORNER));
            painter.rect_filled(window, CORNER, argb(PICTURE));
            // the picture: the whole window's, under the bars
            let area = window;
            let shown = match self.mode {
                Mode::Canvas | Mode::Model => self.canvas.as_ref(),
                Mode::Image => self.image.as_ref(),
            };
            // and how it sits there, for the bars' glass
            let mut placed = None;
            // (all but the window's top, where the grab line's strip moves the window)
            let held = area.intersect(Rect::everything_below(window.top() + GRAB));
            let touched = ui.interact(held, ui.scope_id().with("picture"), Sense::click_and_drag());
            if let Some(t) = shown {
                let [w, h] = t.size().map(|v| v.max(1) as f32);
                let sizes = ReferenceSizes {
                    window_width: area.width(),
                    window_height: area.height(),
                    picture_width: w,
                    picture_height: h,
                };
                let r = reference_picture_rect(self.view(), sizes);
                if let [x, y, w, h] = r[..] {
                    let picture = Rect::from_min_size(area.min + vec2(x, y), vec2(w, h));
                    placed = Some(picture);
                    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                    // the canvas's pixels crisp from 100%, as on the canvas
                    // each canvas pixel a point or more
                    let crisp = self
                        .canvas_crisp
                        .as_ref()
                        .filter(|_| self.mode == Mode::Canvas && picture.width() >= t.size()[0] as f32 * 0.999);
                    let id = crisp.map_or(t.id(), TextureHandle::id);
                    ui.painter().with_clip_rect(area).image(id, picture, uv, Color32::WHITE);
                }
                let next = self.picture_touches(ui, &touched, area, sizes, hold);
                picked = next.or(picked.take());
            } else if self.mode == Mode::Image {
                self.invalidate_pick(&mut picked);
                let button = Rect::from_center_size(area.center(), vec2(180.0, 60.0));
                ui.painter().rect_filled(button, 30.0, argb(IMPORT));
                text(
                    ui.painter(),
                    button.center(),
                    Align2::CENTER_CENTER,
                    tr("Import Image"),
                    16.0,
                    Weight::Regular,
                    argb(MUTED),
                );
                import |= ui.interact(button, ui.scope_id().with("import image"), Sense::click()).clicked();
            } else {
                self.invalidate_pick(&mut picked);
            }
            // (letting go of the eyedropper is no click)
            if picked.is_none() {
                self.clicks(ui, &touched);
            }
            let glass = if self.mode == Mode::Image { self.image_glass.clone() } else { self.canvas_glass.clone() };
            let glass = placed.zip(glass);
            // what a bar has behind it: the window, and the picture blurred
            let over_picture = |ui: &egui::Ui, bar: Rect, corners: egui::CornerRadius| {
                ui.painter().rect_filled(bar, corners, argb(PICTURE));
                if let Some((picture, t)) = &glass {
                    let [w, h] = t.size().map(|v| v as f32);
                    let (px, py) = (picture.width() / (w - 2.0), picture.height() / (h - 2.0));
                    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
                    let painter = ui.painter().with_clip_rect(bar.intersect(window));
                    painter.image(t.id(), picture.expand2(vec2(px, py)), uv, Color32::WHITE);
                }
                ui.painter().rect_filled(bar, corners, argb(BAR));
            };
            // the top bar, slid up out of the window as it goes
            let slide = 1.0 - shown_bars;
            let clipped = ui.painter().clip_rect().intersect(window);
            let bar = Rect::from_min_size(window.min - vec2(0.0, TOP_BAR * slide), vec2(window.width(), TOP_BAR));
            let bottom = Rect::from_min_size(
                pos2(window.left(), window.bottom() - BOTTOM_BAR + (BOTTOM_BAR + 1.0) * slide),
                vec2(window.width(), BOTTOM_BAR),
            );
            ui.scope(|ui| {
                ui.set_clip_rect(clipped);
                let corners = egui::CornerRadius { nw: CORNER as u8, ne: CORNER as u8, sw: 0, se: 0 };
                over_picture(ui, bar, corners);
                let painter = ui.painter();
                text(
                    painter,
                    pos2(bar.left() + 20.0, bar.top() + 24.0),
                    Align2::LEFT_CENTER,
                    tr("Reference"),
                    22.0,
                    Weight::Bold,
                    argb(TITLE),
                );
                // what's on a bar takes its touches, and the rest of it holds them off the picture
                // (all but its top, where the grab line's strip moves the window: a press there is the
                // strip's, not the bar's)
                let held = bar.intersect(window).intersect(Rect::everything_below(window.top() + GRAB));
                ui.interact(held, ui.scope_id().with("top bar"), Sense::click_and_drag());
                let x_button =
                    Rect::from_center_size(pos2(bar.right() - 10.0 - 21.5, bar.center().y), vec2(43.0, 43.0));
                painter.circle_filled(x_button.center(), 21.5, argb(CLOSE));
                painter.circle_stroke(x_button.center(), 21.0, Stroke::new(1.0, argb(CLOSE_EDGE)));
                look.icon(ui, &icons::CROSS, x_button.center(), 20.0, argb(CLOSE_INK));
                close = ui.interact(x_button, ui.scope_id().with("close"), Sense::click()).clicked();
                // another window, while a plugin lets more be open
                let mut left_of = x_button.left();
                if self.can_add {
                    let plus = x_button.translate(vec2(-43.0 - 8.0, 0.0));
                    painter.circle_filled(plus.center(), 21.5, argb(CLOSE));
                    painter.circle_stroke(plus.center(), 21.0, Stroke::new(1.0, argb(CLOSE_EDGE)));
                    look.icon(ui, &icons::ADD, plus.center(), 28.0, argb(CLOSE_INK));
                    if ui.interact(plus, ui.scope_id().with("another"), Sense::click()).clicked() {
                        self.asked = Some(Asked::Another);
                    }
                    left_of = plus.left();
                }
                if self.mode == Mode::Image && self.image.is_some() {
                    let mut right = left_of - 6.0;
                    for (label, id) in [(tr("Import"), "import"), (tr("Clear"), "clear")] {
                        let shown = text(
                            ui.painter(),
                            pos2(right, bar.center().y),
                            Align2::RIGHT_CENTER,
                            label,
                            15.0,
                            Weight::Regular,
                            argb(pc::ACCENT),
                        );
                        if ui.interact(shown.expand(6.0), ui.scope_id().with(id), Sense::click()).clicked() {
                            self.invalidate_pick(&mut picked);
                            if id == "import" {
                                import = true;
                            } else {
                                self.image = None;
                                self.image_pixels = None;
                                session.clear_reference_picture_at(self.index);
                                self.image_glass = None;
                                self.image_view = ReferenceView::default();
                            }
                        }
                        right = shown.left() - 12.0;
                    }
                }
                // the bottom bar: Canvas and Image, and on a model the model itself (no Face without
                // face tracking)
                let corners = egui::CornerRadius { nw: 0, ne: 0, sw: CORNER as u8, se: CORNER as u8 };
                over_picture(ui, bottom, corners);
                ui.interact(bottom.intersect(window), ui.scope_id().with("bottom bar"), Sense::click_and_drag());
                let track = Rect::from_center_size(bottom.center(), vec2(270.0, 35.0));
                ui.painter().rect_filled(track, 17.5, argb(SEGMENT_TRACK));
                let mut kinds = vec![(Mode::Canvas, tr("Canvas")), (Mode::Image, tr("Image"))];
                if session.model_info().is_some() && self.index == 0 {
                    kinds.push((Mode::Model, "3D"));
                }
                let gaps = 11.0 * (kinds.len() - 1) as f32;
                let item = (track.width() - 4.0 - gaps) / kinds.len() as f32;
                for (i, (mode, label)) in kinds.into_iter().enumerate() {
                    let cell =
                        Rect::from_min_size(track.min + vec2(2.0 + (item + 11.0) * i as f32, 2.0), vec2(item, 31.0));
                    let on = self.mode == mode;
                    if on {
                        ui.painter().rect_filled(cell, 15.5, argb(pc::ACCENT));
                    }
                    let ink = if on { Color32::WHITE } else { argb(TITLE) };
                    text(ui.painter(), cell.center(), Align2::CENTER_CENTER, label, 15.0, Weight::Regular, ink);
                    if ui.interact(cell, ui.scope_id().with(("mode", i)), Sense::click()).clicked() {
                        if self.mode != mode {
                            self.invalidate_pick(&mut picked);
                        }
                        self.mode = mode;
                        self.read_again();
                    }
                }
            });
            // the grab line stays when the bars go, and dragging by it moves the window
            ui.painter().rect_filled(
                Rect::from_center_size(pos2(window.center().x, window.top() + 6.0), vec2(40.0, 4.0)),
                2.0,
                argb(GRAB_LINE),
            );
            let strip = Rect::from_min_size(window.min, vec2(window.width(), GRAB));
            let dragged = ui.interact(strip, ui.scope_id().with("move"), Sense::drag());
            if dragged.dragged() {
                self.at = Some(on_screen(at + dragged.drag_delta(), vec2(size.x, tall), screen));
            }
            // the size handles, unseen, centred 12 in from the window's bottom corners and 15 up
            for left in [true, false] {
                let x = if left { window.left() + 12.0 } else { window.right() - 12.0 };
                let handle = Rect::from_center_size(pos2(x, window.bottom() - 15.0), vec2(HANDLE, HANDLE));
                let drag = ui.interact(handle, ui.scope_id().with(("size", left)), Sense::drag());
                if drag.dragged() {
                    // from the size it shows at, as far as its least, its most and the screen let it
                    let d = drag.drag_delta();
                    let new = shown_size(vec2(size.x + if left { -d.x } else { d.x }, size.y + d.y), screen);
                    if left {
                        self.at = Some(at + vec2(size.x - new.x, 0.0));
                    }
                    self.size = new;
                }
            }
        });
        if close {
            self.invalidate_pick(&mut picked);
        }
        if close && self.index == 0 {
            self.on = false;
        } else if close {
            self.asked = Some(Asked::Close);
        }
        if import {
            self.import(ctx, session);
        }
        picked
    }

    /// A click on the picture hides the bars or brings them back, once no second follows; two fit
    /// the picture, the bars out of the way.
    fn clicks(&mut self, ui: &egui::Ui, touched: &egui::Response) {
        if touched.double_clicked() {
            self.click = None;
            self.set_view(ReferenceView::default());
            self.bars_hidden = true;
        } else if touched.clicked() {
            self.click = Some(Instant::now());
        }
        if let Some(at) = self.click {
            if at.elapsed() >= SECOND_CLICK {
                self.click = None;
                self.bars_hidden = !self.bars_hidden;
            } else {
                ui.ctx().request_repaint_after(SECOND_CLICK - at.elapsed());
            }
        }
    }

    /// How the picture showing is zoomed and moved.
    fn view(&self) -> ReferenceView {
        if self.mode == Mode::Image { self.image_view } else { self.canvas_view }
    }

    fn set_view(&mut self, view: ReferenceView) {
        // the model turns under the pointer, and doesn't move in the window
        if self.mode == Mode::Model {
            return;
        }
        if self.mode == Mode::Image {
            self.image_view = view;
        } else {
            self.canvas_view = view;
        }
    }

    /// The picture's touches (`area` it fills, `sizes` its own and the area's): two fingers, a
    /// trackpad's pinch or the wheel zoom it about where they are, and a mouse or a finger drags
    /// it; a press held still for `hold` picks a colour from it until let go.
    fn picture_touches(
        &mut self,
        ui: &egui::Ui,
        touched: &egui::Response,
        area: Rect,
        sizes: ReferenceSizes,
        hold: Duration,
    ) -> Option<Picked> {
        let (spread, touch, pointer, released_at, cancelled) = ui.input(|i| {
            let mut spread = 1.0f32;
            for e in &i.events {
                match e {
                    egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta, .. } => {
                        spread *= WHEEL_ZOOM.powf(delta.y);
                    }
                    egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta, .. } => {
                        spread *= (delta.y * SCROLL_ZOOM).exp();
                    }
                    egui::Event::Zoom(z) => spread *= z,
                    _ => {}
                }
            }
            // Touch/pen may report PointerGone after a real button
            // release in the same event batch. Use the release event's
            // actual position, not latest_pos (which then becomes None).
            let released_at = i
                .events
                .iter()
                .rev()
                .find_map(|e| match e {
                    egui::Event::PointerButton {
                        pos, button: egui::PointerButton::Primary, pressed: false, ..
                    } => Some(*pos),
                    _ => None,
                })
                .filter(|_| i.pointer.primary_released());
            let cancelled =
                i.events.iter().any(|e| matches!(e, egui::Event::Touch { phase: egui::TouchPhase::Cancel, .. }))
                    || (released_at.is_none() && i.events.iter().any(|e| matches!(e, egui::Event::PointerGone)));
            (spread, i.multi_touch(), i.pointer.latest_pos(), released_at, cancelled)
        });
        if cancelled {
            self.press = None;
            return self.picking.take().map(|owner| Picked::Invalid { owner });
        }
        if self.mode == Mode::Model {
            let pressed =
                ui.input(|i| i.pointer.press_origin().filter(|p| i.pointer.primary_down() && area.contains(*p)));
            let at = ui.input(|i| i.pointer.interact_pos()).filter(|_| pressed.is_some());
            if let (Some(at), Some(from)) = (at, self.turn_from) {
                let (dx, dy) = self.turned.map_or((0.0, 0.0), |(dx, dy, _)| (dx, dy));
                self.turned = Some((dx + at.x - from.x, dy + at.y - from.y, area.width()));
            }
            self.turn_from = at;
        }
        let local = |p: Pos2| p - area.min;
        if let Some(t) = touch.filter(|_| touched.hovered() || touched.dragged()) {
            // two fingers or more: no eyedropper
            self.press = None;
            let owner = self.picking.take();
            let to = local(t.center_pos);
            let from = to - t.translation_delta;
            self.set_view(reference_view_pinched(self.view(), sizes, from.x, from.y, to.x, to.y, t.zoom_delta));
            return owner.map(|owner| Picked::Invalid { owner });
        }
        if touched.hovered()
            && spread != 1.0
            && let Some(p) = pointer
        {
            let p = local(p);
            self.set_view(reference_view_pinched(self.view(), sizes, p.x, p.y, p.x, p.y, spread));
        }
        if touched.is_pointer_button_down_on()
            && self.press.is_none()
            && let Some(p) = pointer
        {
            self.press = Some((Instant::now(), p));
        }
        let (since, start) = self.press?;
        let now = pointer.unwrap_or(start);
        if released_at.is_some() || (!touched.is_pointer_button_down_on() && !touched.dragged()) {
            self.press = None;
            let owner = self.picking.take()?;
            // Loss of ownership/cancellation is not a release. A true
            // release reads its actual location, not the previous frame.
            return Some(
                released_at.map_or(Picked::Invalid { owner }, |at| self.released_pick(owner, local(at), sizes)),
            );
        }
        if self.picking.is_none() && now.distance(start) <= STILL {
            if since.elapsed() >= hold {
                self.picking = Some(NEXT_REFERENCE_PICK.fetch_add(1, Ordering::Relaxed));
            } else {
                ui.ctx().request_repaint_after(hold - since.elapsed());
            }
        }
        if let Some(owner) = self.picking {
            return Some(self.pick(owner, now, local(now), sizes).unwrap_or(Picked::Unavailable { owner, at: now }));
        }
        // a mouse or a finger drags the picture
        if touched.dragged() && now.distance(start) > STILL {
            let d = touched.drag_delta();
            let to = local(now);
            let from = to - d;
            self.set_view(reference_view_pinched(self.view(), sizes, from.x, from.y, to.x, to.y, 1.0));
        }
        None
    }

    fn invalidate_pick(&mut self, picked: &mut Option<Picked>) {
        self.press = None;
        if let Some(owner) = self.picking.take().or_else(|| picked.as_ref().map(Picked::owner)) {
            *picked = Some(Picked::Invalid { owner });
        }
    }

    fn sample_at(&self, local: Vec2, sizes: ReferenceSizes) -> Option<ReferenceSample<'_>> {
        let (pixels, space) = if self.mode == Mode::Image {
            (self.image_pixels.as_ref()?, PickSpace::DisplaySrgb)
        } else {
            (self.canvas_pixels.as_ref()?, PickSpace::ArtworkRgb)
        };
        let point = reference_picture_point(self.view(), sizes, local.x, local.y)?;
        let (&px, &py, &per) = (point.first()?, point.get(1)?, point.get(2)?);
        let (w, h) = (pixels.width, pixels.height);
        if w == 0 || h == 0 {
            return None;
        }
        let (x, y) = ((px as usize).min(w - 1), (py as usize).min(h - 1));
        let at = (y * w + x) * 4;
        let stored = <[u8; 4]>::try_from(pixels.rgba.get(at..at + 4)?).ok()?;
        let [r, g, b, a] = straight_sample(stored, space);
        let rgb = (a != 0).then_some((u32::from(r) << 16) | (u32::from(g) << 8) | u32::from(b));
        Some(ReferenceSample { pixels, x, y, per, space, rgb })
    }

    /// The final location is sampled without making a discarded loupe
    /// allocation. Neither hidden RGB nor a former valid sample can be
    /// committed when releasing off/through a fully transparent texel.
    fn released_pick(&self, owner: u64, local: Vec2, sizes: ReferenceSizes) -> Picked {
        self.sample_at(local, sizes).map_or(Picked::Invalid { owner }, |sample| Picked::Done {
            owner,
            space: sample.space,
            rgb: sample.rgb,
        })
    }

    /// The colour under window point `at` (`local` in the picture's area), and the pixels around
    /// it the loupe shows; none off the picture.
    fn pick(&self, owner: u64, at: Pos2, local: Vec2, sizes: ReferenceSizes) -> Option<Picked> {
        let ReferenceSample { pixels, x, y, per, space, rgb } = self.sample_at(local, sizes)?;
        let (w, h) = (pixels.width, pixels.height);
        let side = ((crate::input::PICK_WINDOW * per).round() as usize).clamp(1, w.min(h).max(1));
        let (x0, y0) = (x.saturating_sub(side / 2).min(w - side), y.saturating_sub(side / 2).min(h - side));
        let mut rgba = Vec::with_capacity(side * side * 4);
        for row in y0..y0 + side {
            let line = pixels.rgba.get((row * w + x0) * 4..(row * w + x0 + side) * 4)?;
            if space == PickSpace::DisplaySrgb {
                rgba.extend_from_slice(line);
            } else {
                // The loupe texture takes straight pixels; the live
                // associated readback must not be associated twice.
                for p in line.as_chunks::<4>().0 {
                    rgba.extend(straight_sample(*p, space));
                }
            }
        }
        Some(Picked::Moving { owner, space, at, side, rgba, rgb })
    }
}

/// How much a wheel's line zooms the picture, and a trackpad's scrolled point (as the canvas).
const WHEEL_ZOOM: f32 = 1.15;
const SCROLL_ZOOM: f32 = 0.005;

#[cfg(test)]
mod tests {
    use super::*;

    /// Where the window is after a drag by the mouse from `grab` (points from its top left) by `by`.
    fn dragged_by(grab: Vec2, by: Vec2) -> Option<(Pos2, Pos2)> {
        use egui::{Event, Modifiers, PointerButton, RawInput};
        let session = CanvasSession::new(64, 64);
        let (ctx, mut look) = (egui::Context::default(), Look::default());
        crate::look::install_fonts(&ctx);
        let mut reference = Reference { on: true, ..Reference::default() };
        let screen = Rect::from_min_size(Pos2::ZERO, vec2(1440.0, 900.0));
        let press = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let mut started = None;
        for step in 0..30 {
            let from = reference.at.unwrap_or(Pos2::ZERO);
            let events = match step {
                5 => {
                    started = reference.at;
                    vec![Event::PointerMoved(from + grab)]
                }
                6 => vec![press(from + grab, true)],
                7..=15 => {
                    let start = started.unwrap_or(from) + grab;
                    vec![Event::PointerMoved(start + by * (step - 6) as f32 / 9.0)]
                }
                16 => vec![press(started.unwrap_or(from) + grab + by, false)],
                _ => Vec::new(),
            };
            let raw = RawInput {
                screen_rect: Some(screen),
                time: Some(f64::from(step) / 60.0),
                events,
                ..RawInput::default()
            };
            let mut output = ctx.clone().run_ui(raw, |ui| {
                reference.show(ui.ctx(), &mut look, &session, Duration::ZERO);
            });
            output.textures_delta.clear();
        }
        Some((started?, reference.at?))
    }

    #[test]
    fn the_window_moves_by_its_grab_line() {
        let Some((from, to)) = dragged_by(vec2(100.0, 6.0), vec2(-200.0, -100.0)) else { return };
        assert_eq!(to - from, vec2(-200.0, -100.0));
    }

    #[test]
    fn the_window_shows_on_a_short_screen_whole_and_where_its_handles_reach() {
        // a window under the menu bar, 500 tall: the picture shrinks so the whole window fits, and
        // one left below the screen comes back up onto it
        let screen = Rect::from_min_size(pos2(0.0, 30.0), vec2(1000.0, 500.0));
        let size = shown_size(vec2(700.0, 700.0), screen);
        assert_eq!(size, vec2(650.0, 500.0 - TOP_BAR - BOTTOM_BAR));
        let tall = TOP_BAR + size.y + BOTTOM_BAR;
        assert_eq!(on_screen(pos2(600.0, 400.0), vec2(size.x, tall), screen), pos2(350.0, 30.0));
        assert_eq!(on_screen(pos2(100.0, 30.0), vec2(size.x, tall), screen), pos2(100.0, 30.0));
        // a big screen keeps the size given
        assert_eq!(shown_size(START, Rect::from_min_size(Pos2::ZERO, vec2(1920.0, 1080.0))), START);
    }

    #[test]
    fn actual_model_reference_pointer_turn_uses_drawn_width_not_stored_or_next_width() {
        use egui::{Event, Modifiers, PointerButton, RawInput};
        let obj = b"v -1 -1 0\nv 1 -1 0\nv 0 1 0\nvt 0 0\nvt 1 0\nvt 0.5 1\nf 1/1 2/2 3/3\n";
        let session =
            CanvasSession::open_model(obj.to_vec(), "sheet.obj".into(), Vec::new(), "Reference".into(), 64).unwrap();
        let state = session.reference_window_at(0);
        let before = (session.color(), session.edits(), session.model_info());
        for (preferred, screen_width, shown) in [(350.0, 1000.0, 350.0), (650.0, 300.0, 300.0)] {
            let (ctx, mut look) = (egui::Context::default(), Look::default());
            crate::look::install_fonts(&ctx);
            // Keep a deliberately pending read so the genuine input/paint
            // widget can run without a GPU or timing a background thread.
            let (_pending, receive) = std::sync::mpsc::channel();
            let mut reference = Reference {
                on: true,
                mode: Mode::Model,
                at: Some(Pos2::ZERO),
                size: vec2(preferred, 350.0),
                canvas_edits: Some(session.edits()),
                reading: Some(Reading {
                    edits: session.edits(),
                    model: true,
                    side: MODEL_PIXELS,
                    again: false,
                    done: receive,
                }),
                ..Reference::default()
            };
            reference.take_canvas(
                &ctx,
                Read::of(ThumbnailImage { width: 2, height: 2, rgba: [120, 80, 40, 255].repeat(4) }, &session),
            );
            let screen = Rect::from_min_size(Pos2::ZERO, vec2(screen_width, 700.0));
            assert_eq!(shown_size(reference.size, screen).x, shown);
            let from = pos2(100.0, 150.0);
            let to = from + vec2(40.0, 12.0);
            let button = |pos, pressed| Event::PointerButton {
                pos,
                button: PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            for (step, events) in [
                vec![],
                vec![],
                vec![Event::PointerMoved(from)],
                vec![button(from, true)],
                vec![Event::PointerMoved(to)],
            ]
            .into_iter()
            .enumerate()
            {
                let raw = RawInput {
                    screen_rect: Some(screen),
                    time: Some(step as f64 / 60.0),
                    events,
                    ..Default::default()
                };
                let mut output = ctx.clone().run_ui(raw, |ui| {
                    reference.show(ui.ctx(), &mut look, &session, Duration::from_secs(30));
                });
                output.textures_delta.clear();
            }
            assert_eq!(reference.size.x, preferred, "constrained display does not overwrite saved size");
            assert_eq!(reference.turn_from, Some(to), "actual model pointer owner");
            assert_eq!(reference.turned, Some((40.0, 12.0, shown)));

            // The measured packet is delivered once, even if a new size
            // arrives before the frame consuming it. It is the very same
            // dispatch method called by Reference::show with the core API.
            reference.size.x = 500.0;
            let mut sent = None;
            reference.send_model_turn(|dx, dy, side| sent = Some((dx, dy, side)));
            assert_eq!(sent, Some((40.0, 12.0, shown)));
            assert!(reference.turned.is_none());
            assert!(reference.canvas_edits.is_none());
            assert!(reference.reading.as_ref().unwrap().again);
            reference.send_model_turn(|_, _, _| panic!("an already consumed turn"));
            assert_eq!(session.reference_window_at(0), state);
            assert_eq!((session.color(), session.edits(), session.model_info()), before);
        }
        eprintln!("NATIVE REFERENCE MODEL POINTER GEOMETRY EXECUTED: actual drawn and delayed dispatch widths");
    }

    fn reference_png16(width: u32, height: u32, pattern: &[[u16; 4]], icc: Vec<u8>) -> Vec<u8> {
        use image::ImageEncoder as _;
        let pixels = image::ImageBuffer::from_fn(width, height, |x, y| {
            image::Rgba(pattern[(y as usize * width as usize + x as usize) % pattern.len()])
        });
        let image = image::DynamicImage::ImageRgba16(pixels);
        let mut out = Vec::new();
        let mut encoder = image::codecs::png::PngEncoder::new(&mut out);
        encoder.set_icc_profile(icc).unwrap();
        encoder.write_image(image.as_bytes(), width, height, image::ExtendedColorType::Rgba16).unwrap();
        out
    }

    // These headless checks are the consumer. Move both queues before any assertion
    // so an upload mismatch cannot trigger a second panic in TexturesDelta::drop.
    struct PictureFrame {
        set: std::collections::HashMap<egui::TextureId, Vec<egui::epaint::ImageDelta>>,
        free: std::collections::HashSet<egui::TextureId>,
    }

    fn picture_frame(mut delta: egui::TexturesDelta) -> PictureFrame {
        let set = std::mem::take(&mut delta.set);
        let free = std::mem::take(&mut delta.free);
        assert!(delta.is_empty());
        PictureFrame {
            set: set.into_iter().map(|(id, changes)| (id, changes.into_vec())).collect(),
            free: free.into_iter().collect(),
        }
    }

    fn uploaded<'a>(delta: &'a PictureFrame, texture: &TextureHandle) -> &'a egui::ColorImage {
        let changes = delta.set.get(&texture.id()).expect("actual texture upload");
        assert_eq!(changes.len(), 1);
        let entry = &changes[0];
        assert!(entry.is_whole());
        let egui::ImageData::Color(image) = &entry.image;
        image.as_ref()
    }

    /// Check the actual texture-manager upload against the previous
    /// flattening algorithm, and actual picking against straight pixels.
    fn picture_receipts(reference: &Reference, delta: &PictureFrame, expected: &image::RgbaImage) {
        assert!(delta.free.is_empty());
        assert!(delta.set.values().all(|changes| !changes.is_empty()));
        let size = [expected.width() as usize, expected.height() as usize];
        let pixels = reference.image_pixels.as_ref().unwrap();
        assert_eq!((pixels.width, pixels.height), (size[0], size[1]));
        assert_eq!(&pixels.rgba, expected.as_raw());
        let old = egui::ColorImage::from_rgba_unmultiplied(size, expected.as_raw());
        let flattened: Vec<u8> = old.pixels.iter().flat_map(|c| c.to_array()).collect();
        let actual = uploaded(delta, reference.image.as_ref().unwrap());
        assert_eq!(actual, &old);
        assert_eq!(actual.as_raw(), flattened.as_slice());
        assert_eq!(actual.as_raw().as_ptr(), actual.pixels.as_ptr().cast::<u8>());
        let glass = uploaded(delta, reference.image_glass.as_ref().unwrap());
        assert_eq!(glass, &glass_of(size[0], size[1], &flattened));
        // A 64-point-per-texel view makes the actual loupe read exactly
        // one straight RGBA pixel at either end. No texture unassociation
        // round trips, even for a hidden or nearly transparent color.
        let sizes = ReferenceSizes {
            window_width: size[0] as f32 * 64.,
            window_height: size[1] as f32 * 64.,
            picture_width: size[0] as f32,
            picture_height: size[1] as f32,
        };
        for (x, y) in [(0, 0), (size[0] - 1, size[1] - 1), (size[0] / 2, size[1] / 2)] {
            let local = vec2((x as f32 + 0.5) * 64., (y as f32 + 0.5) * 64.);
            let at = pos2(17., 23.);
            let Some(Picked::Moving { owner: 1, space: PickSpace::DisplaySrgb, at: reported, side, rgba, rgb }) =
                reference.pick(1, at, local, sizes)
            else {
                panic!("actual straight eyedropper read absent")
            };
            let p = expected.get_pixel(x as u32, y as u32).0;
            assert_eq!(reported, at);
            assert_eq!(side, 1);
            assert_eq!(rgba.as_slice(), p.as_slice());
            assert_eq!(rgb, (p[3] != 0).then_some((u32::from(p[0]) << 16) | (u32::from(p[1]) << 8) | u32::from(p[2])));
        }
        assert!(reference.pick(1, Pos2::ZERO, vec2(-1., 2.), sizes).is_none());
    }

    // Each fixture starts with a fresh manager. The font atlas stays with egui,
    // the picture and glass belong to Reference, and only the shown window draws a close icon.
    fn retire_picture(ctx: &egui::Context, frame: &PictureFrame, reference: Reference, look: Option<Look>) {
        let image = reference.image.as_ref().unwrap().id();
        let glass = reference.image_glass.as_ref().unwrap().id();
        let font = egui::TextureId::default();
        let mut expected = std::collections::HashSet::from([font, image, glass]);
        assert_eq!(expected.len(), 3);
        let manager = ctx.tex_manager();
        let check_frees = |ids: &[egui::TextureId]| {
            let retired = picture_frame(manager.write().take_delta());
            assert!(retired.set.is_empty());
            assert_eq!(retired.free, ids.iter().copied().collect::<std::collections::HashSet<_>>());
        };
        if let Some(look) = look {
            let cross = manager
                .read()
                .allocated()
                .find_map(|(id, meta)| (meta.name == icons::CROSS.name).then_some(*id))
                .unwrap();
            assert!(expected.insert(cross));
            drop(look);
            check_frees(&[cross]);
        }
        assert_eq!(frame.set.keys().copied().collect::<std::collections::HashSet<_>>(), expected);
        drop(reference);
        check_frees(&[image, glass]);
        assert_eq!(manager.read().num_allocated(), 1);
        assert!(manager.read().meta(font).is_some());
    }

    #[test]
    fn reference_display_pick_commits_final_canvas_code_only_for_own_release() {
        use crate::overlays::Overlays;
        use menrva_engine::profile::Profile;
        let ctx = egui::Context::default();
        for (source_profile, canvas_profile, want) in [
            (Profile::Srgb, Profile::Srgb, 0xff0000),
            (Profile::Srgb, Profile::DisplayP3, 0xea3323),
            (Profile::DisplayP3, Profile::DisplayP3, 0xea3323),
        ] {
            let session = CanvasSession::new(8, 8);
            assert!(session.set_new_profile(canvas_profile.name().to_owned()));
            let mut colours = crate::colours::Colours::default();
            colours.set_rgb(&session, 0x294d70);
            let before = session.color();
            let source = reference_png16(
                3,
                1,
                &[[65535, 0, 0, 65535], [0, 65535, 65535, 0], [65535, 0, 0, 32768]],
                menrva_engine::icc::icc(source_profile),
            );
            let mut reference = Reference { mode: Mode::Image, ..Reference::default() };
            assert!(reference.import_picture_bytes(&ctx, &session, source.clone()));
            let stored = session.reference_picture().unwrap();
            assert_ne!(stored, source); // existing storage contract: actual sRGB display proxy
            let mut png = image::codecs::png::PngDecoder::new(std::io::Cursor::new(&stored)).unwrap();
            use image::ImageDecoder as _;
            assert_eq!(png.icc_profile().unwrap(), Some(menrva_engine::icc::icc(Profile::Srgb)));
            // Actual managed, straight display proxy. Even ICC P3 red
            // is clipped into the visible sRGB proxy, not relabelled P3.
            let pixels = reference.image_pixels.as_ref().unwrap();
            assert_eq!(&pixels.rgba[..4], &[255, 0, 0, 255]);
            assert_eq!(pixels.rgba[7], 0);
            assert_eq!(pixels.rgba[11], 128);
            let sizes =
                ReferenceSizes { window_width: 192., window_height: 64., picture_width: 3., picture_height: 1. };
            let at = pos2(23., 17.);
            let loc = |x: f32| vec2(x * 64. + 32., 32.);
            let mut overlays = Overlays::default();

            // Stage actual visible source RGB without changing the brush.
            let Some(Picked::Moving { owner, space, at, side, rgba, rgb }) = reference.pick(11, at, loc(0.), sizes)
            else {
                panic!("actual reference pick absent")
            };
            assert_eq!(space, PickSpace::DisplaySrgb);
            assert_eq!(rgb, Some(0xff0000));
            overlays.pick_reference(&ctx, owner, space, at, side, &rgba, rgb);
            assert_eq!(session.color(), before);
            assert_eq!(overlays.finish_pick(), None); // a canvas release cannot commit a reference
            // Release over fully transparent source despite former red.
            let Picked::Done { owner, space, rgb } = reference.released_pick(11, loc(1.), sizes) else {
                panic!("actual transparent release absent")
            };
            assert_eq!(rgb, None);
            assert_eq!(overlays.finish_reference_pick(&session, owner, space, rgb), None);
            assert_eq!(session.color(), before);

            // A real half-alpha red sample is straight, not a dim red.
            let Some(Picked::Moving { owner, space, at, side, rgba, rgb }) = reference.pick(12, at, loc(2.), sizes)
            else {
                panic!("actual alpha edge pick absent")
            };
            assert_eq!(rgb, Some(0xff0000));
            assert_eq!(rgba, [255, 0, 0, 128]);
            overlays.pick_reference(&ctx, owner, space, at, side, &rgba, rgb);
            // Older reference release cannot consume a newer candidate.
            assert_eq!(overlays.finish_reference_pick(&session, 11, space, Some(0x00ff00)), None);
            assert_eq!(session.color(), before);
            overlays.unavailable_reference_pick(12, at);
            assert_eq!(session.color(), before);
            // A valid actual release after unavailable location is read
            // at release, not from the last displayed/cancelled RGB.
            let Picked::Done { owner, space, rgb } = reference.released_pick(12, loc(0.), sizes) else {
                panic!("actual valid release absent")
            };
            let chosen = overlays.finish_reference_pick(&session, owner, space, rgb).unwrap();
            assert_eq!(chosen, want);
            assert_eq!(session.color(), before); // conversion alone never mutates
            colours.picked(&session, chosen); // same explicit UI commit site
            assert_eq!(crate::colours::to_hex(session.color().try_into().unwrap()), want);
            assert_eq!(crate::colours::to_hex(colours.rgb()), want);
            assert_eq!(overlays.finish_reference_pick(&session, owner, space, rgb), None);
        }
        eprintln!("NATIVE REFERENCE DISPLAY PICK SOURCE PROFILE ALPHA AND RELEASE OWNER EXECUTED");
    }

    #[test]
    fn actual_reference_pointer_release_reads_final_location_and_gone_cancels() {
        use egui::{Event, Modifiers, PointerButton, RawInput};
        let ctx = egui::Context::default();
        let area = Rect::from_min_size(pos2(40., 40.), vec2(192., 64.));
        let sizes = ReferenceSizes { window_width: 192., window_height: 64., picture_width: 3., picture_height: 1. };
        let pixels = Pixels { width: 3, height: 1, rgba: vec![255, 0, 0, 255, 0, 255, 0, 0, 0, 0, 255, 255] };
        let mut reference = Reference { mode: Mode::Image, image_pixels: Some(pixels), ..Reference::default() };
        let mut clock = 0.;
        let mut frame = |reference: &mut Reference, events: Vec<Event>| {
            clock += 1. / 60.;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400., 240.))),
                time: Some(clock),
                events,
                ..Default::default()
            };
            let mut picked = None;
            let mut output = ctx.clone().run_ui(raw, |ui| {
                let touched = ui.interact(area, Id::unique("actual reference pick owner"), Sense::click_and_drag());
                picked = reference.picture_touches(ui, &touched, area, sizes, Duration::ZERO);
            });
            output.textures_delta.clear();
            picked
        };
        let red = area.min + vec2(32., 32.);
        let hidden = area.min + vec2(96., 32.);
        let blue = area.min + vec2(160., 32.);
        let button = |pos, pressed| Event::PointerButton {
            pos,
            button: PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        let _ = frame(&mut reference, vec![]);
        let _ = frame(&mut reference, vec![Event::PointerMoved(red)]);
        let moving = frame(&mut reference, vec![button(red, true)]).or_else(|| frame(&mut reference, vec![]));
        let Some(Picked::Moving { owner, rgb: Some(0xff0000), .. }) = moving else {
            panic!("actual reference press did not stage red")
        };
        // No moving frame at the final location: the actual release
        // button carries the new location, and hidden RGB is not picked.
        let done = frame(&mut reference, vec![button(hidden, false), Event::PointerGone]);
        assert!(matches!(done,Some(Picked::Done{owner:id,rgb:None,..}) if id==owner));

        let _ = frame(&mut reference, vec![Event::PointerMoved(blue)]);
        let moving = frame(&mut reference, vec![button(blue, true)]).or_else(|| frame(&mut reference, vec![]));
        let Some(Picked::Moving { owner: next, rgb: Some(0x0000ff), .. }) = moving else {
            panic!("actual second reference press did not stage blue")
        };
        assert_ne!(next, owner);
        let gone = frame(&mut reference, vec![Event::PointerGone]);
        assert!(matches!(gone,Some(Picked::Invalid{owner}) if owner==next));
        assert!(!matches!(frame(&mut reference, vec![button(blue, false)]), Some(Picked::Done { .. })));
        eprintln!("NATIVE REFERENCE ACTUAL POINTER RELEASE LOCATION AND CANCEL EXECUTED");
    }

    #[test]
    fn live_reference_alpha_is_unassociated_once_and_hidden_has_no_colour() {
        let pixels = Pixels { width: 2, height: 1, rgba: vec![128, 32, 0, 128, 0, 0, 0, 0] };
        let reference = Reference { mode: Mode::Canvas, canvas_pixels: Some(pixels), ..Reference::default() };
        let sizes = ReferenceSizes { window_width: 128., window_height: 64., picture_width: 2., picture_height: 1. };
        let Some(Picked::Moving { space, rgb, rgba, .. }) = reference.pick(1, Pos2::ZERO, vec2(32., 32.), sizes) else {
            panic!("actual associated canvas sample absent")
        };
        assert_eq!(space, PickSpace::ArtworkRgb);
        assert_eq!(rgb, Some(0xff4000));
        assert_eq!(rgba, [255, 64, 0, 128]); // straight loupe input, not twice associated
        let Picked::Done { rgb, .. } = reference.released_pick(1, vec2(96., 32.), sizes) else {
            panic!("actual hidden canvas sample absent")
        };
        assert_eq!(rgb, None);
        assert!(matches!(reference.released_pick(1, vec2(-1., 32.), sizes), Picked::Invalid { owner: 1 }));
        eprintln!("NATIVE LIVE REFERENCE ALPHA UNASSOCIATED LOUPE AND NO HIDDEN COLOR EXECUTED");
    }

    #[test]
    fn reference_admitted_owned_rgba_is_same_eyedropper_allocation_and_exact_glass() {
        use menrva_engine::profile::Profile;
        let session = CanvasSession::new(8, 8);
        let source = reference_png16(
            3,
            2,
            &[
                [65535, 16384, 8192, 0],
                [10000, 50000, 65535, 16384],
                [30000, 20000, 10000, 65535],
                [65535, 0, 0, 256],
                [0, 65535, 0, 65535],
                [0, 0, 65535, 32768],
            ],
            menrva_engine::icc::icc(Profile::DisplayP3),
        );
        let proxy = session.import_reference_display(0, source.clone()).unwrap();
        let stored = session.reference_picture().unwrap();
        assert_ne!(stored, source);
        assert_eq!(menrva_core::reference_display_input(&stored).unwrap().as_rgba8(), proxy.as_rgba8());
        let rgba = proxy.as_rgba8().expect("admitted display proxy is straight RGBA8");
        let ptr = rgba.as_raw().as_ptr();
        let expected = rgba.clone();
        // Real translucent/hidden RGB must differ from the texture's
        // associated bytes. This prevents an all-opaque vacuous fixture.
        assert!(
            expected
                .as_raw()
                .as_chunks::<4>()
                .0
                .iter()
                .any(|p| { p[3] < 255 && Color32::from_rgba_unmultiplied(p[0], p[1], p[2], p[3]).to_array() != *p })
        );
        let ctx = egui::Context::default();
        let mut reference = Reference { mode: Mode::Image, ..Reference::default() };
        reference.take_picture(&ctx, proxy);
        assert_eq!(reference.image_pixels.as_ref().unwrap().rgba.as_ptr(), ptr);
        let delta = picture_frame(ctx.tex_manager().write().take_delta());
        picture_receipts(&reference, &delta, &expected);
        retire_picture(&ctx, &delta, reference, None);
        eprintln!("NATIVE REFERENCE OWNED STRAIGHT RGBA AND BORROWED PREMULT GLASS EXECUTED");
    }

    #[test]
    fn reference_managed_valid_proxy_import_resize_profile_and_restore() {
        use image::ImageDecoder as _;
        use menrva_engine::profile::Profile;
        let session = CanvasSession::new(8, 8);
        let ctx = egui::Context::default();
        let mut reference = Reference { mode: Mode::Image, ..Reference::default() };
        let source = reference_png16(
            4096,
            1,
            &[[65535, 0, 0, 65535], [0, 0, 0, 65535]],
            menrva_engine::icc::icc(Profile::DisplayP3),
        );
        assert!(reference.import_picture_bytes(&ctx, &session, source.clone()));
        let kept = session.reference_picture().unwrap();
        assert_ne!(kept, source);
        let mut d = image::codecs::png::PngDecoder::new(std::io::Cursor::new(&kept)).unwrap();
        assert_eq!(d.dimensions(), (2048, 1));
        assert_eq!(d.icc_profile().unwrap(), Some(menrva_engine::icc::icc(Profile::Srgb)));
        assert_eq!(d.color_type(), image::ColorType::Rgba8);
        let expected = menrva_core::reference_display_input(&kept).unwrap().into_rgba8();
        assert!(expected.as_raw().as_chunks::<4>().0.iter().all(|p| *p == [205, 0, 0, 255]));
        let delta = picture_frame(ctx.tex_manager().write().take_delta());
        picture_receipts(&reference, &delta, &expected);
        // Restore consumes the same actual managed proxy, with no new
        // persistence operation or profile-blind reinterpretation.
        let mut state = session.reference_window_at(0).unwrap();
        state.shown = true;
        state.shows = ReferenceShows::Image;
        state.image_view = ReferenceView::default();
        session.set_reference_window_at(0, state);
        let mut restored = Reference::at(&session, 0);
        let mut look = Look::default();
        let next = egui::Context::default();
        crate::look::install_fonts(&next);
        let raw = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1000., 800.))),
            ..Default::default()
        };
        let output = next.clone().run_ui(raw, |ui| {
            restored.show(ui.ctx(), &mut look, &session, Duration::ZERO);
        });
        let restored_delta = picture_frame(output.textures_delta);
        assert!(restored.picture_due.is_none());
        assert_eq!(session.reference_picture(), Some(kept));
        picture_receipts(&restored, &restored_delta, &expected);
        retire_picture(&next, &restored_delta, restored, Some(look));
        retire_picture(&ctx, &delta, reference, None);
        eprintln!("NATIVE REFERENCE ORDINARY VALID RESIZE PROFILE AND RESTORE EXECUTED");
    }

    #[test]
    fn the_bars_glass_is_the_picture_a_few_pixels_across_in_a_clear_rim() {
        // 480 x 240, its left half red and its right half blue
        let (w, h) = (480usize, 240usize);
        let rgba: Vec<u8> =
            (0..w * h).flat_map(|i| if i % w < w / 2 { [255, 0, 0, 255] } else { [0, 0, 255, 255] }).collect();
        let glass = glass_of(w, h, &rgba);
        assert_eq!(glass.size, [GLASS_SIDE + 2, GLASS_SIDE / 2 + 2]);
        let at = |x: usize, y: usize| glass.pixels[y * glass.size[0] + x];
        assert_eq!(at(0, 0), Color32::TRANSPARENT);
        assert_eq!(at(GLASS_SIDE + 1, 5), Color32::TRANSPARENT);
        assert_eq!(at(1, 1), Color32::from_rgba_premultiplied(255, 0, 0, 255));
        assert_eq!(at(GLASS_SIDE, 1), Color32::from_rgba_premultiplied(0, 0, 255, 255));
    }

    #[test]
    fn the_glass_of_a_picture_smaller_than_it_or_of_a_pixel_still_has_its_rim() {
        let glass = glass_of(1, 1, &[10, 20, 30, 255]);
        assert_eq!(glass.size[0], GLASS_SIDE + 2);
        assert_eq!(glass.pixels[glass.size[0] + 1], Color32::from_rgba_premultiplied(10, 20, 30, 255));
    }
}
