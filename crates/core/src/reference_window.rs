//! The Reference window as the artwork keeps it: the session holds what the artwork left and saves
//! it with the artwork, and each app shows it and says what changes. Apart from the document, so
//! that undoing never moves the window.

use std::io::Cursor;
use std::sync::{Arc, Mutex, Weak};

use menrva_engine::reference_window::{ReferenceKind, ReferenceWindow};

use crate::{CanvasSession, ReferenceView};

/// A validated native PNG that has not yet replaced any reference window.
#[derive(uniffi::Object)]
pub struct PreparedReferencePicture {
    owner: Weak<crate::Shared>,
    png: Mutex<Option<Vec<u8>>>,
}

/// An immutable picture captured while the host's retained pane still owns its current index.
/// The worker can copy its PNG off Main, without reading a later occupant of the index.
#[derive(uniffi::Object)]
pub struct ReferencePictureSnapshot {
    owner: Weak<crate::Shared>,
    png: Arc<Vec<u8>>,
}

#[uniffi::export]
impl ReferencePictureSnapshot {
    pub fn png(&self) -> Vec<u8> {
        self.png.as_ref().clone()
    }
}

fn reference_picture_arc_at(st: &crate::State, index: u32) -> Option<&Arc<Vec<u8>>> {
    match index.checked_sub(1) {
        None => st.reference_picture.as_ref(),
        Some(more) => st.more_references.get(more as usize)?.picture.as_ref(),
    }
}

/// The window's imported picture, beside the artwork's layers.
pub(crate) const REFERENCE_PICTURE: &str = "reference.png";

/// The most pixels a window keeps its imported picture with on its longer side: as many as the
/// largest window shows it with on a dense screen. A picture costs a window at most 16 MB of
/// pixels so, however big the photo was (one 4000 square kept whole took 61 MB, and as much again
/// where it was drawn).
pub(crate) const PICTURE_MOST: u32 = 2048;

/// The most Reference windows an artwork has open at once: its own and those a plugin lets be opened
/// besides (the reference windows' hook).
pub(crate) const MOST_REFERENCE_WINDOWS: usize = 8;

/// The picture of window `index` besides the artwork's own (0 the first of them), beside its layers:
/// `reference-2.png` for the second window, and so on.
pub(crate) fn more_picture(index: usize) -> String {
    format!("reference-{}.png", index + 2)
}

/// A window opened besides the artwork's own, kept with it as its own is: where it is and what it
/// shows, and its imported picture, if it has one.
#[derive(Clone, Debug, Default)]
pub(crate) struct MoreReference {
    pub(crate) window: ReferenceWindow,
    pub(crate) picture: Option<Arc<Vec<u8>>>,
    pub(crate) picture_unavailable: Option<std::path::PathBuf>,
}

/// What the window shows. `Model`, the model itself, only on a model.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum ReferenceShows {
    Canvas,
    Image,
    Face,
    Model,
}

/// The window as an app shows it, in points. Until it has been `sized` or `placed` the app chooses
/// (the numbers then mean nothing).
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct ReferenceWindowState {
    pub shown: bool,
    pub shows: ReferenceShows,
    pub sized: bool,
    pub width: f32,
    pub height: f32,
    pub placed: bool,
    pub x: f32,
    pub y: f32,
    pub canvas_view: ReferenceView,
    pub image_view: ReferenceView,
}

/// A place for the window, in points.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct ReferencePlace {
    pub x: f32,
    pub y: f32,
}

fn view_of([zoom, x, y]: [f32; 3]) -> ReferenceView {
    ReferenceView { zoom, x, y }
}

fn kept_view(v: ReferenceView) -> [f32; 3] {
    if [v.zoom, v.x, v.y].iter().all(|n| n.is_finite()) { [v.zoom, v.x, v.y] } else { [1.0, 0.0, 0.0] }
}

/// `w` as an app shows it, on a `model` or not: an artwork that isn't one shows its canvas where
/// a model would show itself, and a model, which has no face to show, shows its canvas there.
fn state_of(w: &ReferenceWindow, model: bool) -> ReferenceWindowState {
    let [width, height] = w.size.unwrap_or_default();
    let [x, y] = w.at.unwrap_or_default();
    ReferenceWindowState {
        shown: w.shown,
        shows: match (w.kind, model) {
            (ReferenceKind::Image, _) => ReferenceShows::Image,
            (ReferenceKind::Canvas | ReferenceKind::Face, true) if w.three_d => ReferenceShows::Model,
            (ReferenceKind::Face, false) => ReferenceShows::Face,
            (ReferenceKind::Canvas | ReferenceKind::Face, _) => ReferenceShows::Canvas,
        },
        sized: w.size.is_some(),
        width,
        height,
        placed: w.at.is_some(),
        x,
        y,
        canvas_view: view_of(w.canvas_view),
        image_view: view_of(w.image_view),
    }
}

/// `w` as `state` says on a `model` or not, what only a file said staying as it was: the model
/// shown is the canvas kind turned to it, and the canvas on a model the same turned back.
fn take_state(w: &mut ReferenceWindow, state: ReferenceWindowState, model: bool) {
    let pair = |on: bool, a: f32, b: f32| (on && a.is_finite() && b.is_finite()).then_some([a, b]);
    w.shown = state.shown;
    w.kind = match state.shows {
        ReferenceShows::Canvas | ReferenceShows::Model => ReferenceKind::Canvas,
        ReferenceShows::Image => ReferenceKind::Image,
        ReferenceShows::Face => ReferenceKind::Face,
    };
    if model && matches!(state.shows, ReferenceShows::Canvas | ReferenceShows::Model) {
        w.three_d = state.shows == ReferenceShows::Model;
    }
    w.size = pair(state.sized, state.width, state.height);
    w.at = pair(state.placed, state.x, state.y);
    w.canvas_view = kept_view(state.canvas_view);
    w.image_view = kept_view(state.image_view);
}

/// `png` as it shows: a package's picture is kept with the turn it is to be shown at, one of the
/// system's eight orientations (0 is upright). One that can't be read stays as it is.
pub(crate) fn upright(png: Vec<u8>, orientation: i64) -> Vec<u8> {
    if !(1..=7).contains(&orientation) {
        return png;
    }
    let Ok(picture) = image::load_from_memory(&png) else { return png };
    let turned = match orientation {
        1 => picture.rotate180(),
        2 => picture.rotate270(),
        3 => picture.rotate90(),
        4 => picture.fliph(),
        5 => picture.flipv(),
        6 => picture.fliph().rotate270(),
        _ => picture.fliph().rotate90(),
    };
    let mut out = Cursor::new(Vec::new());
    match turned.write_to(&mut out, image::ImageFormat::Png) {
        Ok(()) => out.into_inner(),
        Err(_) => png,
    }
}

/// A picture's size, in pixels.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct ReferencePictureSize {
    pub width: u32,
    pub height: u32,
}

/// Exact profile owner of the Reference cache. In particular a plain
/// assignment on a newly-made canvas need not create an undo step. Retain
/// the actual ICC Arc to prevent pointer reuse and stale proof attribution.
#[derive(Clone)]
pub(crate) struct ReferenceCanvasProfile {
    builtin: menrva_engine::profile::Profile,
    icc: Option<Arc<menrva_engine::cms::IccProfile>>,
}
impl ReferenceCanvasProfile {
    fn of(doc: &menrva_engine::document::Document) -> Self {
        Self { builtin: doc.profile, icc: doc.icc.as_ref().map(|icc| icc.0.clone()) }
    }
    fn matches(&self, doc: &menrva_engine::document::Document) -> bool {
        self.builtin == doc.profile
            && match (&self.icc, &doc.icc) {
                (None, None) => true,
                (Some(a), Some(b)) => Arc::ptr_eq(a, &b.0),
                _ => false,
            }
    }
}

/// How many times the canvas's composite has been drawn: a stroke under way draws it again as it
/// goes.
fn composites(st: &crate::State) -> u64 {
    st.canvas.as_deref().map_or(0, menrva_gpu::Canvas::composites)
}

/// The table showing a CMYK canvas's colours as its press prints them, in the canvas's own colours
/// (Display P3), as the canvas shows them; none on an RGB canvas. Made once for each press (the
/// window reads the canvas many times a second while it is drawn on).
fn proof_table(doc: &menrva_engine::document::Document) -> Option<Arc<menrva_engine::cms::Lut>> {
    type Made = Option<(Arc<menrva_engine::cms::IccProfile>, Arc<menrva_engine::cms::Lut>)>;
    static MADE: std::sync::Mutex<Made> = std::sync::Mutex::new(None);
    let press = doc.press()?;
    let mut made = MADE.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((p, table)) = made.as_ref()
        && Arc::ptr_eq(p, &press)
    {
        return Some(table.clone());
    }
    let table = Arc::new(crate::project::proof_table(doc)?);
    *made = Some((press, table.clone()));
    Some(table)
}

/// The size a window keeps a picture `width` x `height` (pixels) at: as it is up to
/// [`PICTURE_MOST`] on its longer side, else made that big, its shape kept (a pixel at least each
/// way).
#[uniffi::export]
pub fn reference_picture_size(width: u32, height: u32) -> ReferencePictureSize {
    let long = width.max(height);
    if long <= PICTURE_MOST {
        return ReferencePictureSize { width, height };
    }
    let scale = f64::from(PICTURE_MOST) / f64::from(long);
    let side = |v: u32| ((f64::from(v) * scale).round() as u32).clamp(1, PICTURE_MOST);
    ReferencePictureSize { width: side(width), height: side(height) }
}

/// `png` as a window keeps it: one bigger than [`reference_picture_size`] says made that size (a
/// PNG again); one that can't be read, or is no bigger, as it is.
pub(crate) fn kept_picture(png: Vec<u8>) -> Vec<u8> {
    let size = image::ImageReader::new(Cursor::new(&png))
        .with_guessed_format()
        .ok()
        .and_then(|reader| reader.into_dimensions().ok());
    let Some((width, height)) = size else { return png };
    let kept = reference_picture_size(width, height);
    if (kept.width, kept.height) == (width, height) {
        return png;
    }
    let Ok(picture) = image::load_from_memory(&png) else { return png };
    let whole = picture.into_rgba8();
    let smaller = image::imageops::resize(&whole, kept.width, kept.height, image::imageops::FilterType::Triangle);
    drop(whole);
    let mut out = Cursor::new(Vec::new());
    match smaller.write_to(&mut out, image::ImageFormat::Png) {
        Ok(()) => out.into_inner(),
        Err(_) => png,
    }
}

/*
 * Ordinary valid desktop PNG/JPEG color source adapter. It deliberately
 * uses the existing image decoder and the application's current ICC
 * parser; strict file-container admission and original-file custody
 * are independent. Keep the established stored sRGB display-proxy
 * contract used by other native hosts and Scientific Reference.
 */
const REFERENCE_DISPLAY_BUDGET: u64 = 512 << 20;

fn ordinary_reference_format(bytes: &[u8]) -> bool {
    matches!(image::guess_format(bytes), Ok(image::ImageFormat::Png | image::ImageFormat::Jpeg))
}
fn managed_reference_proxy(bytes: &[u8], upright: bool) -> Option<image::DynamicImage> {
    use crate::display_proxy::{self, Source};
    use image::ImageDecoder as _;
    use image::metadata::Orientation;
    let mut reader = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().ok()?;
    if !matches!(reader.format(), Some(image::ImageFormat::Png | image::ImageFormat::Jpeg)) {
        return None;
    }
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(REFERENCE_DISPLAY_BUDGET);
    reader.limits(limits.clone());
    let mut decoder = reader.into_decoder().ok()?;
    let (w, h) = decoder.dimensions();
    let original = decoder.total_bytes();
    let checked =
        u64::from(w).checked_mul(u64::from(h))?.checked_mul(u64::from(decoder.color_type().bytes_per_pixel()))?;
    if checked == 0
        || checked != original
        || original > REFERENCE_DISPLAY_BUDGET
        || original > isize::MAX as u64
        || crate::device::short_of_memory(original)
    {
        return None;
    }
    let icc = decoder.icc_profile().ok()?;
    let profile = Source::new(icc.as_deref(), decoder.color_type().has_color()).ok()?;
    drop(icc);
    let turn =
        if upright { decoder.orientation().unwrap_or(Orientation::NoTransforms) } else { Orientation::NoTransforms };
    // Existing image 0.25 decoder output allowance; not a new file
    // parser and not a guarantee about all codec-private allocations.
    limits.reserve(original).ok()?;
    decoder.set_limits(limits).ok()?;
    let picture = image::DynamicImage::from_decoder(decoder).ok()?;
    if (picture.width(), picture.height()) != (w, h) {
        return None;
    }
    let proxy = display_proxy::reduce(&picture, &profile, PICTURE_MOST, REFERENCE_DISPLAY_BUDGET).ok()?;
    drop(picture);
    let mut proxy = image::DynamicImage::ImageRgba8(proxy);
    proxy.apply_orientation(turn);
    Some(proxy)
}
fn legacy_reference_proxy(picture: image::DynamicImage) -> image::DynamicImage {
    let fitted = reference_picture_size(picture.width(), picture.height());
    let picture = if (picture.width(), picture.height()) == (fitted.width, fitted.height) {
        picture
    } else {
        picture.thumbnail_exact(fitted.width, fitted.height)
    };
    image::DynamicImage::ImageRgba8(picture.into_rgba8())
}
fn encode_reference_display_proxy(proxy: &image::DynamicImage, managed: bool) -> Option<Vec<u8>> {
    use image::ImageEncoder as _;
    let rgba = proxy.as_rgba8()?;
    let mut out = Vec::new();
    let mut encoder = image::codecs::png::PngEncoder::new(&mut out);
    if managed {
        encoder.set_icc_profile(crate::display_proxy::srgb_icc()).ok()?;
    }
    encoder.write_image(rgba.as_raw(), rgba.width(), rgba.height(), image::ExtendedColorType::Rgba8).ok()?;
    Some(out)
}

/// Actual displayed ordinary reference image from the stored proxy.
/// No fresh storage mutation. Legacy non-PNG/JPEG compatibility is
/// retained without adding new codecs or reinterpreting their ICCs.
pub fn reference_display_input(bytes: &[u8]) -> Option<image::DynamicImage> {
    if ordinary_reference_format(bytes) {
        managed_reference_proxy(bytes, false)
    } else {
        image::load_from_memory(bytes).ok().map(legacy_reference_proxy)
    }
}
impl CanvasSession {
    /// Native desktop import owns a single display proxy. The source is
    /// reduced in its original integer depth and actual supported ICC
    /// before constructing the sRGB RGBA8 preview. Persist that exact
    /// already-admitted proxy (not a premultiplied texture, not raw P3
    /// mislabelled as stored sRGB) once and return it by ownership.
    pub fn import_reference_display(&self, index: u32, bytes: Vec<u8>) -> Option<image::DynamicImage> {
        let managed = ordinary_reference_format(&bytes);
        let proxy = if managed {
            managed_reference_proxy(&bytes, true)?
        } else {
            legacy_reference_proxy(crate::read_upright(&bytes).ok()?)
        };
        let stored = Some(Arc::new(encode_reference_display_proxy(&proxy, managed)?));
        let mut st = self.shared.lock();
        if let Some(more) = index.checked_sub(1) {
            let pane = st.more_references.get_mut(more as usize)?;
            pane.picture = stored;
            pane.picture_unavailable = None;
        } else {
            st.reference_picture = stored;
            st.reference_picture_unavailable = None;
        }
        st.revision += 1;
        Some(proxy)
    }
}

/// A window's size, in points: its width, and its picture's height between the bars.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct ReferenceSize {
    pub width: f32,
    pub height: f32,
}

/// The size a window `width` wide, its picture `height` tall between the bars, shows at on a
/// screen `screen_width` x `screen_height` (points; not a number: no screen yet): 282 to 650 wide
/// and 230 to 650 tall with its bars, and no bigger than the screen while that leaves it that.
#[uniffi::export]
pub fn reference_window_size(width: f32, height: f32, screen_width: f32, screen_height: f32) -> ReferenceSize {
    let [width, height] = menrva_engine::reference_window::fitted_size([width, height], [screen_width, screen_height]);
    ReferenceSize { width, height }
}

/// The size a window shows at until it is sized, on a canvas `canvas_width` x `canvas_height`
/// pixels: 350 wide, and as tall with its bars as the canvas's shape makes it, so the canvas fills
/// it (within the window's least and most); its width and its picture's height between the bars,
/// points, as [`reference_window_size`] takes them.
#[uniffi::export]
pub fn reference_window_first_size(canvas_width: u32, canvas_height: u32) -> ReferenceSize {
    let [width, height] = menrva_engine::reference_window::first_size([canvas_width, canvas_height]);
    ReferenceSize { width, height }
}

/// Where a window `width` x `tall` at (`x`, `y`) goes in a screen `screen_width` x `screen_height`,
/// so that it can be reached: all of it shown (the top left of it, if it is bigger). An artwork
/// may have left it on a screen of another shape.
#[uniffi::export]
pub fn reference_window_fitted(
    x: f32,
    y: f32,
    width: f32,
    tall: f32,
    screen_width: f32,
    screen_height: f32,
) -> ReferencePlace {
    let inside = |at: f32, size: f32, room: f32| {
        let most = (room - size).max(0.0);
        if at.is_finite() { at.clamp(0.0, most) } else { 0.0 }
    };
    ReferencePlace { x: inside(x, width, screen_width), y: inside(y, tall, screen_height) }
}

#[uniffi::export]
impl CanvasSession {
    /// The Reference window as this artwork left it.
    pub fn reference_window(&self) -> ReferenceWindowState {
        let st = self.shared.lock();
        state_of(&st.reference_window, st.scene.is_some())
    }

    /// The window has changed: kept with the artwork, saved with it (a change being an edit, the
    /// autosave has it).
    pub fn set_reference_window(&self, state: ReferenceWindowState) {
        let mut st = self.shared.lock();
        let mut next = st.reference_window.clone();
        take_state(&mut next, state, st.scene.is_some());
        if next != st.reference_window {
            st.reference_window = next;
            st.revision += 1;
        }
    }

    /// The window's imported picture, a PNG; none if it has none.
    pub fn reference_picture(&self) -> Option<Vec<u8>> {
        self.shared.lock().reference_picture.as_deref().cloned()
    }

    /// `png` is now the window's imported picture, kept no bigger than [`reference_picture_size`]
    /// says.
    pub fn set_reference_picture(&self, png: Vec<u8>) {
        let png = kept_picture(png);
        let mut st = self.shared.lock();
        st.reference_picture = Some(Arc::new(png));
        st.reference_picture_unavailable = None;
        st.revision += 1;
    }

    /// The window's imported picture goes.
    pub fn clear_reference_picture(&self) {
        let mut st = self.shared.lock();
        if st.reference_picture.take().is_some() | st.reference_picture_unavailable.take().is_some() {
            st.revision += 1;
        }
    }

    /// The whole picture for the Reference windows that show the canvas, as
    /// [`CanvasSession::canvas_thumbnail`] makes it, but read back from the GPU once while the
    /// artwork stays as it is: every window showing the canvas takes the same, so more windows
    /// cost no more reads. None before the canvas exists. Read once the frames have laid what
    /// they lay a share at a time (the stroke's end it is read after), which the read would
    /// otherwise lay at once, frames and touches waiting on it: not from the thread that draws
    /// (both apps read it on a thread of their own).
    ///
    /// Frames still laying the stroke's end after a while ([`crate::FRAMES_LAY_MOST`]) are left to
    /// it: the picture is the canvas as it last showed, not kept for the edits it reads (none if it
    /// has never shown).
    ///
    /// A stroke under way is in it as far as it has been drawn: the picture is read anew whenever
    /// the canvas has been drawn again since (see [`CanvasSession::reference_canvas_changed`]),
    /// not only once the stroke ends (the window showed a stroke only after it: discord).
    ///
    /// A CMYK canvas's colours are in it as the canvas shows them, as its press prints them (it
    /// showed them as they are, brighter than the canvas shows them: discord).
    pub fn reference_canvas(&self, max_side: u32) -> Option<crate::ThumbnailImage> {
        let edits = self.edits();
        {
            let st = self.shared.lock();
            if let Some((at, drawn, side, picture, profile)) = &st.reference_canvas
                && (*at, *drawn, *side) == (edits, composites(&st), max_side)
                && profile.matches(&st.doc)
            {
                return Some(picture.as_ref().clone());
            }
        }
        let (pending, laid, drawn, proof, profile) = {
            let (mut guard, laid) = self.shared.lock_beside_frames();
            let st = &mut *guard;
            // (none rather than a composite never made: a canvas made anew, its first frame to come)
            if !laid && !st.composite_shown() {
                return None;
            }
            let proof = proof_table(&st.doc);
            let profile = ReferenceCanvasProfile::of(&st.doc);
            let (Some(canvas), Some(gpu)) = (st.canvas.as_mut(), st.gpu.as_ref()) else { return None };
            let pending = if laid {
                canvas.start_composite_thumbnail_without(gpu, &mut st.doc, max_side, &[])
            } else {
                canvas.start_composite_thumbnail_as_laid(gpu, max_side)
            };
            // (what it read: the composite as drawn up to now)
            (pending, laid, canvas.composites(), proof, profile)
        };
        let mut t = pending.pixels().ok()?;
        if let Some(table) = proof {
            table.apply_rgba(&mut t.rgba, true);
        }
        let picture = crate::ThumbnailImage { width: t.width, height: t.height, rgba: t.rgba };
        if laid {
            self.shared.lock().reference_canvas = Some((edits, drawn, max_side, Arc::new(picture.clone()), profile));
        }
        Some(picture)
    }

    /// Whether the canvas has been drawn anew since the Reference windows last read it
    /// ([`CanvasSession::reference_canvas`]): an edit, or a stroke under way drawn further. The apps
    /// ask it every frame or so while a window shows the canvas and read it again when it has, so
    /// the window follows the canvas as it is drawn.
    pub fn reference_canvas_changed(&self) -> bool {
        let edits = self.edits();
        let st = self.shared.lock();
        st.reference_canvas.as_ref().is_none_or(|(at, drawn, _, _, profile)| {
            (*at, *drawn) != (edits, composites(&st)) || !profile.matches(&st.doc)
        })
    }

    /// How many Reference windows the artwork has: its own (shown or not), then those opened
    /// besides it, while a plugin lets more than one be open (the reference windows' hook).
    pub fn reference_window_count(&self) -> u32 {
        1 + self.shared.lock().more_references.len() as u32
    }

    /// Window `index` as the artwork left it: 0 its own ([`CanvasSession::reference_window`]),
    /// then those opened besides; none past them.
    pub fn reference_window_at(&self, index: u32) -> Option<ReferenceWindowState> {
        let st = self.shared.lock();
        let model = st.scene.is_some();
        match index.checked_sub(1) {
            None => Some(state_of(&st.reference_window, model)),
            Some(more) => st.more_references.get(more as usize).map(|m| state_of(&m.window, model)),
        }
    }

    /// Window `index` has changed (see [`CanvasSession::set_reference_window`]).
    pub fn set_reference_window_at(&self, index: u32, state: ReferenceWindowState) {
        let Some(more) = index.checked_sub(1) else { return self.set_reference_window(state) };
        let mut st = self.shared.lock();
        let model = st.scene.is_some();
        let Some(m) = st.more_references.get_mut(more as usize) else { return };
        let mut next = m.window.clone();
        take_state(&mut next, state, model);
        if next != m.window {
            m.window = next;
            st.revision += 1;
        }
    }

    /// Window `index`'s imported picture, a PNG; none if it has none (or there is no such window).
    pub fn reference_picture_at(&self, index: u32) -> Option<Vec<u8>> {
        let Some(more) = index.checked_sub(1) else { return self.reference_picture() };
        self.shared.lock().more_references.get(more as usize).and_then(|m| m.picture.as_deref().cloned())
    }

    /// Capture the exact current picture under the state lock. Only its immutable Arc is cloned
    /// here; the potentially large encoded bytes are copied by the caller's worker.
    pub fn reference_picture_snapshot_at(&self, index: u32) -> Option<Arc<ReferencePictureSnapshot>> {
        let png = reference_picture_arc_at(&self.shared.lock(), index)?.clone();
        Some(Arc::new(ReferencePictureSnapshot { owner: Arc::downgrade(&self.shared), png }))
    }

    /// The retained picture still belongs to this session's current index. This is an identity
    /// check, not an equality search: even a replacement with identical PNG bytes is different.
    pub fn reference_picture_snapshot_matches_at(&self, index: u32, snapshot: Arc<ReferencePictureSnapshot>) -> bool {
        snapshot.owner.ptr_eq(&Arc::downgrade(&self.shared))
            && reference_picture_arc_at(&self.shared.lock(), index).is_some_and(|png| Arc::ptr_eq(png, &snapshot.png))
    }

    /// `png` is now window `index`'s imported picture (see [`CanvasSession::set_reference_picture`]).
    pub fn set_reference_picture_at(&self, index: u32, png: Vec<u8>) {
        let Some(more) = index.checked_sub(1) else { return self.set_reference_picture(png) };
        let png = kept_picture(png);
        let mut st = self.shared.lock();
        if let Some(m) = st.more_references.get_mut(more as usize) {
            m.picture = Some(Arc::new(png));
            m.picture_unavailable = None;
            st.revision += 1;
        }
    }

    /// Validate the already-upright, size-bounded PNG made by a native host. This may run
    /// away from the UI; it neither changes a window nor advances the artwork revision.
    pub fn prepare_reference_picture_png(&self, png: Vec<u8>) -> Option<Arc<PreparedReferencePicture>> {
        // At most one 2048-square PNG, allowing 16-bit RGBA without resampling or re-encoding.
        if png.len() > 64 * 1024 * 1024 || image::guess_format(&png).ok()? != image::ImageFormat::Png {
            return None;
        }
        let mut reader = image::ImageReader::with_format(Cursor::new(&png), image::ImageFormat::Png);
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(PICTURE_MOST);
        limits.max_image_height = Some(PICTURE_MOST);
        limits.max_alloc = Some(64 * 1024 * 1024);
        reader.limits(limits);
        let decoded = reader.decode().ok()?;
        if decoded.width() == 0
            || decoded.height() == 0
            || decoded.width() > PICTURE_MOST
            || decoded.height() > PICTURE_MOST
        {
            return None;
        }
        drop(decoded);
        Some(Arc::new(PreparedReferencePicture { owner: Arc::downgrade(&self.shared), png: Mutex::new(Some(png)) }))
    }

    /// Commit a checked PNG once to a live index chosen by the host's retained pane owner.
    /// Reset only that image's view, in the same state lock as the bytes, so a save cannot
    /// capture the new image with the preceding image's pan/zoom (or the reverse).
    pub fn commit_prepared_reference_picture_at(&self, index: u32, prepared: Arc<PreparedReferencePicture>) -> bool {
        if !prepared.owner.ptr_eq(&Arc::downgrade(&self.shared)) {
            return false;
        }
        let mut st = self.shared.lock();
        let extra = index.checked_sub(1).map(|i| i as usize);
        if extra.is_some_and(|i| i >= st.more_references.len()) {
            return false;
        }
        let Some(png) = prepared.png.lock().unwrap_or_else(|e| e.into_inner()).take() else {
            return false;
        };
        if let Some(i) = extra {
            let pane = &mut st.more_references[i];
            pane.picture = Some(Arc::new(png));
            pane.picture_unavailable = None;
            pane.window.image_view = [1.0, 0.0, 0.0];
        } else {
            st.reference_picture = Some(Arc::new(png));
            st.reference_picture_unavailable = None;
            st.reference_window.image_view = [1.0, 0.0, 0.0];
        }
        st.revision += 1;
        true
    }

    /// Window `index`'s imported picture goes.
    pub fn clear_reference_picture_at(&self, index: u32) {
        let Some(more) = index.checked_sub(1) else { return self.clear_reference_picture() };
        let mut st = self.shared.lock();
        if st
            .more_references
            .get_mut(more as usize)
            .is_some_and(|m| m.picture.take().is_some() | m.picture_unavailable.take().is_some())
        {
            st.revision += 1;
        }
    }

    /// Another Reference window opened besides those the artwork has, as `state` says (shown): its
    /// index. None once the artwork has as many as it may ([`MOST_REFERENCE_WINDOWS`]); how many a
    /// plugin lets be open is the app's to keep to.
    pub fn add_reference_window(&self, state: ReferenceWindowState) -> Option<u32> {
        let mut st = self.shared.lock();
        if 1 + st.more_references.len() >= MOST_REFERENCE_WINDOWS {
            return None;
        }
        let model = st.scene.is_some();
        let mut window = ReferenceWindow::default();
        take_state(&mut window, ReferenceWindowState { shown: true, ..state }, model);
        st.more_references.push(MoreReference { window, picture: None, picture_unavailable: None });
        st.revision += 1;
        Some(st.more_references.len() as u32)
    }

    /// Window `index` besides the artwork's own closed, its picture with it: those after it each
    /// take the index before theirs. The artwork's own stays (hide it with its state's `shown`).
    pub fn remove_reference_window(&self, index: u32) {
        let Some(more) = index.checked_sub(1) else { return };
        let mut st = self.shared.lock();
        if (more as usize) < st.more_references.len() {
            st.more_references.remove(more as usize);
            st.revision += 1;
        }
    }
}

// Scientific Atelier: bounded Rust-only source receipts. The ordinary
// Reference window/cache is unchanged; these types do not enter UniFFI,
// a document, history, plug-in API, a brush or any export.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScientificSource {
    Canvas,
    ModelAlbedo,
    Reference(u32),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScientificRoute {
    BuiltinSrgb,
    ModelAlbedoSrgb,
    P3ToSrgb,
    PressProofP3ToSrgb,
    ReferenceProxySrgb,
}
impl ScientificRoute {
    pub fn label(self) -> &'static str {
        match self {
            Self::BuiltinSrgb => "Native Reference canvas · sRGB display codes",
            Self::ModelAlbedoSrgb => {
                "Selected model base-color texture · unlit sRGB display codes, not surface radiance"
            }
            Self::P3ToSrgb => "Native Reference canvas · Display P3 → clipped sRGB",
            Self::PressProofP3ToSrgb => "Native Reference press-proof preview · P3 → clipped sRGB",
            Self::ReferenceProxySrgb => {
                "Stored Reference picture · sRGB display interpretation; original ICC and extent unverified"
            }
        }
    }
}

/// Exact active texture owner; multiple sets/channels can have identical extent,
/// profile and local edit counts. Keep identity and unambiguous layer versions.
#[derive(Clone, Debug, PartialEq, Eq)]
struct ModelAlbedoOwner {
    set: u32,
    canvas: u64,
    versions: Vec<(menrva_engine::document::LayerId, u64)>,
}
/// Transient receipt, only meaningful with this currently held session.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScientificStamp {
    pub source: ScientificSource,
    pub edits: u64,
    pub composite: u64,
    pub route: ScientificRoute,
    pub profile: String,
    revision: u64,
    profile_key: usize,
    dimensions: [u32; 2],
    model: Option<ModelAlbedoOwner>,
}
impl ScientificStamp {
    pub fn model_texture_set(&self) -> Option<u32> {
        self.model.as_ref().map(|m| m.set)
    }
}

/// Private captured identity; public study fields remain editable copies but
/// a changed copy cannot be exported through the actual-source palette path.
#[derive(Clone, Debug)]
struct ScientificSeal {
    owner: std::sync::Weak<crate::Shared>,
    stamp: ScientificStamp,
    encoding: crate::scientific_analysis::Encoding,
    source_dimensions: [u32; 2],
    pixel_dimensions: [u32; 2],
    digest: [u8; 32],
}
#[derive(Clone, Debug)]
pub struct ScientificSnapshot {
    pub stamp: ScientificStamp,
    pub pixels: crate::ThumbnailImage,
    pub encoding: crate::scientific_analysis::Encoding,
    /// Original canvas extent or actual retained reference proxy extent.
    /// This never purports to know the original imported photo's extent.
    pub source_dimensions: [u32; 2],
    seal: ScientificSeal,
}
impl ScientificSnapshot {
    /// Only an untouched copy of this actual session's admitted capture.
    fn captured_digest(&self, owner: &std::sync::Arc<crate::Shared>) -> Option<[u8; 32]> {
        use sha2::{Digest, Sha256};
        let s = &self.seal;
        if !s.owner.upgrade().is_some_and(|o| std::sync::Arc::ptr_eq(owner, &o))
            || s.stamp != self.stamp
            || s.encoding != self.encoding
            || s.source_dimensions != self.source_dimensions
            || s.pixel_dimensions != [self.pixels.width, self.pixels.height]
        {
            return None;
        }
        let digest: [u8; 32] = Sha256::digest(&self.pixels.rgba).into();
        (digest == s.digest).then_some(digest)
    }
}

/// Ephemeral, session-bound result from the actual admitted Study snapshot.
/// The displayed entries and current receipt stay fixed until explicit export.
pub struct ScientificRegionPalette {
    session: std::sync::Weak<CanvasSession>,
    stamp: ScientificStamp,
    encoding: crate::scientific_analysis::Encoding,
    alpha: crate::scientific_analysis::AlphaPolicy,
    entries: Vec<crate::scientific_analysis::RegionSwatch>,
    note: String,
}
impl ScientificRegionPalette {
    pub fn entries(&self) -> &[crate::scientific_analysis::RegionSwatch] {
        &self.entries
    }
    /// Immutable basis of these prepared RGB values, not the host's
    /// currently edited analysis settings.
    pub fn alpha_policy(&self) -> crate::scientific_analysis::AlphaPolicy {
        self.alpha
    }
    pub fn source_encoding(&self) -> crate::scientific_analysis::Encoding {
        self.encoding
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ScientificSnapshotError {
    Unavailable,
    FlatOnly,
    ModelColorOnly,
    UnsupportedProfile,
    TooLarge,
    InvalidImage,
    Changed,
}
impl std::fmt::Display for ScientificSnapshotError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Unavailable => "No current canvas or stored Reference picture.",
            Self::FlatOnly => "Choose an ordinary flat artwork or the explicit model albedo source, not a lit view.",
            Self::ModelColorOnly => {
                "Select the model's Color channel first. Roughness and metallic are material data, not display color."
            }
            Self::UnsupportedProfile => {
                "This profile has no verified sRGB study route. No colorimetric report was made."
            }
            Self::TooLarge => "Stored Reference exceeds the bounded study input limit.",
            Self::InvalidImage => "Stored Reference could not be decoded as a bounded picture.",
            Self::Changed => "Source changed during capture; refresh the study.",
        })
    }
}
impl std::error::Error for ScientificSnapshotError {}

const SCIENTIFIC_SIDE: u32 = 512;
const SCIENTIFIC_REFERENCE_BYTES: usize = 32 * 1024 * 1024;

fn scientific_reference(st: &crate::State, index: u32) -> Option<Arc<Vec<u8>>> {
    match index.checked_sub(1) {
        None => st.reference_picture.clone(),
        Some(i) => st.more_references.get(i as usize)?.picture.clone(),
    }
}

fn scientific_stamp(st: &crate::State, source: ScientificSource) -> Result<ScientificStamp, ScientificSnapshotError> {
    use ScientificSnapshotError as E;
    use menrva_engine::profile::Profile;
    let model = if source == ScientificSource::ModelAlbedo {
        let set = st.scientific_albedo_set()?;
        let canvas = st.canvas.as_ref().filter(|_| st.gpu.is_some()).ok_or(E::Unavailable)?;
        if st.doc.icc.is_some() || st.doc.press().is_some() || st.doc.profile.is_p3() {
            return Err(E::UnsupportedProfile);
        }
        Some(ModelAlbedoOwner {
            set,
            canvas: canvas.id(),
            versions: st.doc.pixel_layer_ids().map(|id| (id, canvas.layer_version(id))).collect(),
        })
    } else {
        None
    };
    let (route, profile, key, dimensions, revision) = match source {
        ScientificSource::Reference(index) => {
            let picture = scientific_reference(st, index).ok_or(E::Unavailable)?;
            if picture.len() > SCIENTIFIC_REFERENCE_BYTES {
                return Err(E::TooLarge);
            }
            (
                ScientificRoute::ReferenceProxySrgb,
                "Stored Reference proxy".to_owned(),
                Arc::as_ptr(&picture) as usize,
                [0, 0],
                st.revision,
            )
        }
        ScientificSource::ModelAlbedo => {
            (ScientificRoute::ModelAlbedoSrgb, st.doc.profile_name(), 0, [st.doc.width(), st.doc.height()], st.revision)
        }
        ScientificSource::Canvas => {
            if st.scene.is_some() || st.sphere.is_some() {
                return Err(E::FlatOnly);
            }
            if st.canvas.is_none() || st.gpu.is_none() {
                return Err(E::Unavailable);
            }
            let profile = st.doc.profile_name();
            let (route, key) = if let Some(press) = st.doc.press() {
                // Existing Reference readback already applies exactly this
                // owned press proof into built-in P3. Do not apply it twice.
                if !press.can_receive() || st.doc.profile != Profile::DisplayP3 {
                    return Err(E::UnsupportedProfile);
                }
                (ScientificRoute::PressProofP3ToSrgb, Arc::as_ptr(&press) as usize)
            } else if st.doc.icc.is_some() {
                // Custom RGB ICC routes need their own independently
                // validated display receipt; a similarly named ICC is not
                // the built-in matrix. Fail closed this tranche.
                return Err(E::UnsupportedProfile);
            } else if st.doc.profile.is_p3() {
                (ScientificRoute::P3ToSrgb, 0)
            } else {
                (ScientificRoute::BuiltinSrgb, 0)
            };
            (route, profile, key, [st.doc.width(), st.doc.height()], 0)
        }
    };
    Ok(ScientificStamp {
        source,
        route,
        profile,
        profile_key: key,
        dimensions,
        revision,
        model,
        edits: if !matches!(source, ScientificSource::Reference(_)) { st.edits() } else { 0 },
        composite: if !matches!(source, ScientificSource::Reference(_)) { composites(st) } else { 0 },
    })
}

fn bounded_reference_image(bytes: &[u8]) -> Result<image::RgbaImage, ScientificSnapshotError> {
    use ScientificSnapshotError as E;
    if bytes.len() > SCIENTIFIC_REFERENCE_BYTES {
        return Err(E::TooLarge);
    }
    let reader = || {
        let mut r = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|_| E::InvalidImage)?;
        // Existing native reference windows retain PNG/JPEG display pixels.
        if !matches!(r.format(), Some(image::ImageFormat::Png | image::ImageFormat::Jpeg)) {
            return Err(E::InvalidImage);
        }
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(PICTURE_MOST);
        limits.max_image_height = Some(PICTURE_MOST);
        limits.max_alloc = Some(64 * 1024 * 1024);
        r.limits(limits);
        Ok(r)
    };
    let (w, h) = reader()?.into_dimensions().map_err(|_| E::InvalidImage)?;
    if w == 0 || h == 0 || w > PICTURE_MOST || h > PICTURE_MOST {
        return Err(E::TooLarge);
    }
    let decoded = reader()?.decode().map_err(|_| E::InvalidImage)?.into_rgba8();
    if decoded.dimensions() != (w, h) {
        return Err(E::InvalidImage);
    }
    Ok(decoded)
}

/// Scale the actual stored reference proxy in linear sRGB with fractional
/// box area and alpha-weighted unassociated output. No encoded averaging,
/// no color from a transparent texel, never an enlargement. The existing
/// saved reference bytes are not altered.
fn scientific_reference_resize(source: image::RgbaImage, max_side: u32) -> image::RgbaImage {
    let (sw, sh) = source.dimensions();
    let side = sw.max(sh);
    if side <= max_side {
        return source;
    }
    let scaled = |n: u32| ((u64::from(n) * u64::from(max_side) + u64::from(side) / 2) / u64::from(side)).max(1) as u32;
    let (dw, dh) = (scaled(sw), scaled(sh));
    let decode: [f64; 256] = std::array::from_fn(|i| {
        let v = i as f64 / 255.;
        if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
    });
    let encode = |v: f64| {
        let v = v.clamp(0., 1.);
        let e = if v <= 0.0031308 { 12.92 * v } else { 1.055 * v.powf(1. / 2.4) - 0.055 };
        (e * 255.).round().clamp(0., 255.) as u8
    };
    let mut output = image::RgbaImage::new(dw, dh);
    for y in 0..dh {
        let (top, bottom) = (y * sh, (y + 1) * sh);
        for x in 0..dw {
            let (left, right) = (x * sw, (x + 1) * sw);
            let mut alpha = 0.;
            let mut rgb = [0.; 3];
            for sy in top / dh..bottom.div_ceil(dh) {
                let wy = bottom.min((sy + 1) * dh) - top.max(sy * dh);
                for sx in left / dw..right.div_ceil(dw) {
                    let wx = right.min((sx + 1) * dw) - left.max(sx * dw);
                    let area = f64::from(wx) * f64::from(wy);
                    let [r, g, b, a] = source.get_pixel(sx, sy).0;
                    let weight = area * f64::from(a) / 255.;
                    alpha += weight;
                    for (out, c) in rgb.iter_mut().zip([r, g, b]) {
                        *out += weight * decode.get(usize::from(c)).copied().unwrap_or(0.);
                    }
                }
            }
            let a = (alpha / (f64::from(sw) * f64::from(sh)) * 255.).round().clamp(0., 255.) as u8;
            let [r, g, b] = rgb;
            let p = if a == 0 || alpha == 0. {
                [0; 4]
            } else {
                [encode(r / alpha), encode(g / alpha), encode(b / alpha), a]
            };
            output.put_pixel(x, y, image::Rgba(p));
        }
    }
    output
}

fn scientific_cached_canvas(st: &crate::State, stamp: &ScientificStamp, pixels: &crate::ThumbnailImage) -> bool {
    st.reference_canvas.as_ref().is_some_and(|(edits, drawn, side, picture, profile)| {
        (*edits, *drawn, *side) == (stamp.edits, stamp.composite, SCIENTIFIC_SIDE)
            && profile.matches(&st.doc)
            && picture.as_ref() == pixels
    })
}

impl CanvasSession {
    /// Prepare a palette from the current immutable ScientificSnapshot.
    /// Called only on explicit Study intent, not on frame updates.
    pub fn prepare_scientific_region_palette(
        self: &std::sync::Arc<Self>,
        source: &ScientificSnapshot,
        options: &crate::scientific_analysis::AnalysisOptions,
    ) -> Result<ScientificRegionPalette, String> {
        let digest = source
            .captured_digest(&self.shared)
            .ok_or("Study snapshot is not an unchanged capture from this session.")?;
        if self.scientific_stamp(source.stamp.source).ok().as_ref() != Some(&source.stamp) {
            return Err("Source changed; refresh the study first.".into());
        }
        let entries = crate::scientific_analysis::region_swatches(
            source.pixels.width,
            source.pixels.height,
            &source.pixels.rgba,
            source.encoding,
            options,
            8,
        )
        .map_err(|e| e.to_string())?;
        // Display snapshot content identity, not original file provenance.
        let digest = digest.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let r = options.roi;
        let mut note = format!(
            "Scientific Region · {:?} · {} · {} · source {:?} preview {}x{}; ROI {},{} {}x{}; {:?}; snapshot RGBA SHA256 {}. Coverage-ranked display values; nearest displayed atlas HEX by CIEDE2000, not physical paint.",
            source.stamp.source,
            source.stamp.route.label(),
            source.stamp.profile,
            source.source_dimensions,
            source.pixels.width,
            source.pixels.height,
            r.x,
            r.y,
            r.width,
            r.height,
            options.alpha,
            digest
        );
        if let Some(set) = source.stamp.model_texture_set() {
            note.push_str(&format!(" Model texture set {} (unlit base color).", set + 1));
        }
        for e in &entries {
            let c = crate::munsell::chips().get(e.nearest).ok_or("Atlas changed")?;
            note.push_str(&format!(
                "
#{:06X} {}px w{} → {} #{:06X} ΔE00 {:.3}",
                e.rgb,
                e.count,
                e.weight,
                crate::munsell::notation(c),
                c.rgb,
                e.delta_e00
            ));
        }
        if self.scientific_stamp(source.stamp.source).ok().as_ref() != Some(&source.stamp) {
            return Err("Source changed; refresh the study first.".into());
        }
        Ok(ScientificRegionPalette {
            session: std::sync::Arc::downgrade(self),
            stamp: source.stamp.clone(),
            encoding: source.encoding,
            alpha: options.alpha,
            entries,
            note,
        })
    }
    /// Explicit save to the ordinary palette owner; no brush or document
    /// mutation. Hold the source identity guard across the palette commit.
    pub fn save_scientific_region_palette(
        self: &std::sync::Arc<Self>,
        owner: &crate::Palettes,
        draft: &ScientificRegionPalette,
        atlas: bool,
    ) -> Result<crate::MunsellPaletteReceipt, String> {
        if !draft.session.upgrade().is_some_and(|s| std::sync::Arc::ptr_eq(self, &s)) {
            return Err("Palette draft belongs to another session.".into());
        }
        let st = self.shared.lock();
        if scientific_stamp(&st, draft.stamp.source).ok().as_ref() != Some(&draft.stamp) {
            return Err("Source changed; refresh the study first.".into());
        }
        let result = owner
            .add_scientific_region_palette(&draft.entries, &draft.note, atlas, draft.alpha)
            .ok_or_else(|| "Palette note or atlas references unavailable.".to_owned());
        drop(st);
        result
    }

    /// Lightweight current identity/provenance; does not draw or read GPU.
    pub fn scientific_stamp(&self, source: ScientificSource) -> Result<ScientificStamp, ScientificSnapshotError> {
        scientific_stamp(&self.shared.lock(), source)
    }
    /// Off the frame thread only. At most a 512px longest side; ordinary
    /// Reference cache/as-laid owner for canvas; bounded actual stored
    /// proxy for an image. A changed generation refuses, not relabels.
    pub fn scientific_snapshot(&self, source: ScientificSource) -> Result<ScientificSnapshot, ScientificSnapshotError> {
        use crate::scientific_analysis::Encoding;
        use ScientificSnapshotError as E;
        use menrva_engine::profile::Profile;
        let before = self.scientific_stamp(source)?;
        let (mut pixels, encoding, source_dimensions) = match source {
            ScientificSource::Canvas => {
                let picture = self.reference_canvas(SCIENTIFIC_SIDE).ok_or(E::Unavailable)?;
                (picture, Encoding::SrgbPremultipliedRgba8, before.dimensions)
            }
            ScientificSource::ModelAlbedo => {
                // Bypass the ordinary Reference cache (whose owner is a flat
                // canvas). Queue one settled native texture copy under the exact
                // owner lock and wait for bytes with the guard released.
                let pending = {
                    let (mut guard, laid) = self.shared.lock_beside_frames();
                    let st = &mut *guard;
                    if !laid || scientific_stamp(st, source)? != before {
                        return Err(E::Changed);
                    }
                    let (Some(canvas), Some(gpu)) = (st.canvas.as_mut(), st.gpu.as_ref()) else {
                        return Err(E::Unavailable);
                    };
                    if canvas.busy() {
                        return Err(E::Changed);
                    }
                    canvas.start_composite_thumbnail_without(gpu, &mut st.doc, SCIENTIFIC_SIDE, &[])
                };
                let t = pending.pixels().map_err(|_| E::Unavailable)?;
                (
                    crate::ThumbnailImage { width: t.width, height: t.height, rgba: t.rgba },
                    Encoding::SrgbPremultipliedRgba8,
                    before.dimensions,
                )
            }
            ScientificSource::Reference(index) => {
                let bytes = scientific_reference(&self.shared.lock(), index).ok_or(E::Unavailable)?;
                let decoded = bounded_reference_image(bytes.as_slice())?;
                let size = [decoded.width(), decoded.height()];
                let image = scientific_reference_resize(decoded, SCIENTIFIC_SIDE);
                (
                    crate::ThumbnailImage { width: image.width(), height: image.height(), rgba: image.into_raw() },
                    Encoding::SrgbStraightRgba8,
                    size,
                )
            }
        };
        if pixels.width == 0
            || pixels.height == 0
            || pixels.width.max(pixels.height) > SCIENTIFIC_SIDE
            || pixels.rgba.len() != pixels.width as usize * pixels.height as usize * 4
        {
            return Err(E::InvalidImage);
        }
        if source == ScientificSource::Canvas {
            // The ordinary Reference owner can return an older as-laid
            // composite while a stroke is pending. Only its actual cached
            // laid tuple with the same captured profile owns our receipt.
            let st = self.shared.lock();
            if scientific_stamp(&st, source)? != before || !scientific_cached_canvas(&st, &before, &pixels) {
                return Err(E::Changed);
            }
        }
        if matches!(before.route, ScientificRoute::P3ToSrgb | ScientificRoute::PressProofP3ToSrgb) {
            Profile::DisplayP3.convert_pixels(&mut pixels.rgba, Profile::Srgb);
        }
        if self.scientific_stamp(source)? != before {
            return Err(E::Changed);
        }
        use sha2::{Digest, Sha256};
        let seal = ScientificSeal {
            owner: std::sync::Arc::downgrade(&self.shared),
            stamp: before.clone(),
            encoding,
            source_dimensions,
            pixel_dimensions: [pixels.width, pixels.height],
            digest: Sha256::digest(&pixels.rgba).into(),
        };
        Ok(ScientificSnapshot { stamp: before, pixels, encoding, source_dimensions, seal })
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn ordinary_managed_reference_retains_actual_srgb_proxy_and_original_depth_resize() {
        use crate::display_proxy::tests::png16;
        use image::ImageDecoder as _;
        use menrva_engine::profile::Profile;
        let s = CanvasSession::new(8, 8);
        let source = png16(
            3,
            1,
            &[[65535, 0, 0, 65535], [0, 65535, 65535, 0], [65535, 0, 0, 32768]],
            Some(&menrva_engine::icc::icc(Profile::DisplayP3)),
        );
        let display = s.import_reference_display(0, source).unwrap().into_rgba8();
        assert_eq!(display.get_pixel(0, 0).0, [255, 0, 0, 255]);
        assert_eq!(display.get_pixel(1, 0).0[3], 0);
        assert_eq!(display.get_pixel(2, 0).0, [255, 0, 0, 128]);
        let kept = s.reference_picture().unwrap();
        let mut png = image::codecs::png::PngDecoder::new(Cursor::new(&kept)).unwrap();
        assert_eq!(png.icc_profile().unwrap(), Some(crate::display_proxy::srgb_icc()));
        assert_eq!(image::DynamicImage::from_decoder(png).unwrap().into_rgba8(), display);
        assert_eq!(reference_display_input(&kept).unwrap().into_rgba8(), display);

        // The original-depth wide-gamut samples are combined before
        // clipping/encoding, not averaged after an RGBA8 proxy conversion.
        let file = png16(
            4096,
            1,
            &[[65535, 0, 0, 65535], [0, 0, 0, 65535]].repeat(2048),
            Some(&menrva_engine::icc::icc(Profile::DisplayP3)),
        );
        let large = s.import_reference_display(0, file.clone()).unwrap().into_rgba8();
        assert_eq!(large.dimensions(), (2048, 1));
        assert!(large.as_raw().as_chunks::<4>().0.iter().all(|p| *p == [205, 0, 0, 255]));
        let stored = s.reference_picture().unwrap();
        assert_eq!(reference_display_input(&stored).unwrap().into_rgba8(), large);
        // Existing Scientific Reference treats stored native PNG proxies
        // as sRGB; do not introduce raw tagged P3 stored images into it.
        assert_eq!(bounded_reference_image(&stored).unwrap(), large);
        assert!(s.import_reference_display(999, file).is_none());
        assert_eq!(s.reference_picture(), Some(stored));
        eprintln!("NATIVE ORDINARY MANAGED REFERENCE SRGB PROXY STORAGE AND ORIGINAL DEPTH EXECUTED");
    }

    #[test]
    fn ordinary_reference_tagged_jpeg_uses_source_icc_before_orientation() {
        use image::{ImageDecoder as _, ImageEncoder as _};
        use menrva_engine::{cms, profile::Profile};
        let picture = image::RgbImage::from_fn(32, 16, |x, y| {
            if x < 16 && y < 8 { image::Rgb([60, 160, 90]) } else { image::Rgb([100, 70, 160]) }
        });
        let p3 = cms::builtin(Profile::DisplayP3);
        let srgb = cms::builtin(Profile::Srgb);
        for source in [Profile::DisplayP3, Profile::Srgb] {
            let mut file = Vec::new();
            let mut jpeg = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut file, 95);
            jpeg.set_icc_profile(menrva_engine::icc::icc(source)).unwrap();
            let mut exif = b"MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0".to_vec();
            exif.extend([6, 0, 0, 0, 0, 0, 0]); // EXIF orientation 6
            jpeg.set_exif_metadata(exif).unwrap();
            jpeg.write_image(picture.as_raw(), 32, 16, image::ExtendedColorType::Rgb8).unwrap();
            let decoder = image::codecs::jpeg::JpegDecoder::new(Cursor::new(&file)).unwrap();
            let straight = image::DynamicImage::from_decoder(decoder).unwrap().into_rgb8();
            let expected = image::RgbaImage::from_fn(32, 16, |x, y| {
                let [r, g, b] = straight.get_pixel(x, y).0;
                let out = if source == Profile::Srgb {
                    [r, g, b]
                } else {
                    let xyz = p3.to_xyz(&[r, g, b].map(|c| f64::from(c) / 255.));
                    let out = srgb.from_xyz(xyz);
                    std::array::from_fn(|i| (out[i] * 255.).round() as u8)
                };
                image::Rgba([out[0], out[1], out[2], 255])
            });
            if source == Profile::DisplayP3 {
                assert!(expected.pixels().zip(straight.pixels()).any(|(a, b)| a.0[..3] != b.0));
            }
            let expected = image::imageops::rotate90(&expected);
            let session = CanvasSession::new(8, 8);
            let shown = session.import_reference_display(0, file).unwrap().into_rgba8();
            assert_eq!(shown.dimensions(), (16, 32));
            assert_eq!(shown, expected);
            let stored = session.reference_picture().unwrap();
            let mut png = image::codecs::png::PngDecoder::new(Cursor::new(&stored)).unwrap();
            assert_eq!(png.icc_profile().unwrap(), Some(crate::display_proxy::srgb_icc()));
            assert_eq!(reference_display_input(&stored).unwrap().into_rgba8(), shown);
        }
        eprintln!("NATIVE ORDINARY REFERENCE TAGGED JPEG PROFILE AND ORIENTATION EXECUTED");
    }

    use super::*;

    #[test]
    fn scientific_canvas_refuses_non_cached_as_laid_and_foreign_profile_receipt() {
        // Guard-only fixture: no synthetic pixels are accepted as a
        // successful scientific_snapshot or presented as a GPU read.
        let session = CanvasSession::new(1, 1);
        let mut st = session.shared.lock();
        let stamp = ScientificStamp {
            source: ScientificSource::Canvas,
            edits: st.edits(),
            composite: composites(&st),
            route: ScientificRoute::BuiltinSrgb,
            profile: st.doc.profile_name(),
            revision: 0,
            profile_key: 0,
            dimensions: [1, 1],
            model: None,
        };
        let pixels = crate::ThumbnailImage { width: 1, height: 1, rgba: vec![7, 9, 11, 255] };
        assert!(!scientific_cached_canvas(&st, &stamp, &pixels));
        let profile = ReferenceCanvasProfile::of(&st.doc);
        st.reference_canvas = Some((stamp.edits, stamp.composite, SCIENTIFIC_SIDE, Arc::new(pixels.clone()), profile));
        assert!(scientific_cached_canvas(&st, &stamp, &pixels));
        let wrong = crate::ThumbnailImage { width: 1, height: 1, rgba: vec![7, 9, 12, 255] };
        assert!(!scientific_cached_canvas(&st, &stamp, &wrong));
        st.doc.profile = menrva_engine::profile::Profile::DisplayP3;
        assert!(!scientific_cached_canvas(&st, &stamp, &pixels));
        st.reference_canvas = None;
    }

    #[test]
    fn scientific_reference_real_proxy_receipt_color_alpha_and_nonmutation() {
        use crate::scientific_analysis::Encoding;
        let session = CanvasSession::new(64, 48);
        let image =
            image::RgbaImage::from_raw(2, 2, vec![255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 0, 50, 60, 70, 255])
                .unwrap();
        let mut bytes = Cursor::new(Vec::new());
        image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        session.set_reference_picture(bytes.into_inner());
        let before = (session.edits(), session.reference_picture(), session.reference_window());
        let src = ScientificSource::Reference(0);
        let stamp = session.scientific_stamp(src).unwrap();
        let snapshot = session.scientific_snapshot(src).unwrap();
        assert_eq!(snapshot.stamp, stamp);
        assert_eq!(snapshot.source_dimensions, [2, 2]);
        assert_eq!(snapshot.pixels.rgba, image.into_raw());
        assert!(matches!(snapshot.encoding, Encoding::SrgbStraightRgba8));
        assert_eq!(snapshot.stamp.route, ScientificRoute::ReferenceProxySrgb);
        assert_eq!((session.edits(), session.reference_picture(), session.reference_window()), before);
        assert!(matches!(
            session.scientific_snapshot(ScientificSource::Reference(7)),
            Err(ScientificSnapshotError::Unavailable)
        ));
        session.clear_reference_picture();
        assert!(matches!(session.scientific_stamp(src), Err(ScientificSnapshotError::Unavailable)));
        session.set_reference_picture(b"invalid PNG".to_vec());
        assert_ne!(session.scientific_stamp(src).unwrap(), stamp);
        assert!(matches!(session.scientific_snapshot(src), Err(ScientificSnapshotError::InvalidImage)));
    }

    #[test]
    fn scientific_region_palette_actual_proxy_explicit_owner_stale_and_foreign() {
        use crate::scientific_analysis::{AnalysisOptions, Region};
        let session = CanvasSession::new(64, 48);
        let image =
            image::RgbaImage::from_raw(2, 2, vec![255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 0, 50, 60, 70, 255])
                .unwrap();
        let mut bytes = Cursor::new(Vec::new());
        image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        session.set_reference_picture(bytes.into_inner());
        let snapshot = session.scientific_snapshot(ScientificSource::Reference(0)).unwrap();
        let before = (session.edits(), session.reference_picture(), session.reference_window());
        let owner = crate::Palettes::in_memory();
        let count = owner.list().len();
        let options = AnalysisOptions::new(Region { x: 0, y: 0, width: 2, height: 2 });
        let mut forged = snapshot.clone();
        forged.pixels.rgba[0] = 3;
        assert!(session.prepare_scientific_region_palette(&forged, &options).is_err());
        let mut forged = snapshot.clone();
        forged.encoding = crate::scientific_analysis::Encoding::SrgbPremultipliedRgba8;
        assert!(session.prepare_scientific_region_palette(&forged, &options).is_err());
        let mut forged = snapshot.clone();
        forged.source_dimensions = [1, 4];
        assert!(session.prepare_scientific_region_palette(&forged, &options).is_err());
        let mut forged = snapshot.clone();
        forged.stamp.profile.push('X');
        assert!(session.prepare_scientific_region_palette(&forged, &options).is_err());
        let draft = session.prepare_scientific_region_palette(&snapshot, &options).unwrap();
        assert_eq!(
            draft.entries().iter().map(|e| (e.rgb, e.weight)).collect::<Vec<_>>(),
            [(0x323c46, 255), (0xff0000, 255), (0x00ff00, 128)]
        );
        assert_eq!(owner.list().len(), count);
        let foreign = CanvasSession::new(64, 48);
        foreign.set_reference_picture(session.reference_picture().unwrap());
        assert!(foreign.prepare_scientific_region_palette(&snapshot, &options).is_err());
        assert!(foreign.save_scientific_region_palette(&owner, &draft, true).is_err());
        assert!(session.save_scientific_region_palette(&owner, &draft, false).unwrap().added);
        assert!(session.save_scientific_region_palette(&owner, &draft, true).unwrap().added);
        assert!(!session.save_scientific_region_palette(&owner, &draft, true).unwrap().added);
        let list = owner.list();
        assert_eq!(list.len(), count + 2);
        assert_eq!(list[count].colors.iter().flatten().copied().collect::<Vec<_>>(), [0x323c46, 0xff0000, 0x00ff00]);
        assert_eq!(
            list[count + 1].colors.iter().flatten().copied().collect::<Vec<_>>(),
            draft.entries().iter().map(|e| crate::munsell::chips()[e.nearest].rgb).collect::<Vec<_>>()
        );
        assert_eq!((session.edits(), session.reference_picture(), session.reference_window()), before);
        session.clear_reference_picture();
        assert!(session.save_scientific_region_palette(&owner, &draft, false).is_err());
        assert_eq!(owner.list().len(), count + 2);
    }

    #[test]
    fn scientific_region_palette_actual_premultiplied_source_and_composited_backing_provenance() {
        use crate::scientific_analysis::{AlphaPolicy, AnalysisOptions, Encoding, Region};
        use menrva_engine::profile::Profile;
        let s = crate::tests::session(16, 16).expect("actual GPU canvas for region-palette provenance");
        assert!(s.set_new_profile(Profile::Srgb.name().to_owned()));
        assert!(s.set_background_visible(false));
        // The native clipboard owner receives encoded-premultiplied
        // white at alpha byte 49, not a synthetic scientific receipt.
        let pixels = [49u8; 4].repeat(16 * 16);
        assert!(s.paste(crate::ThumbnailImage { width: 16, height: 16, rgba: pixels.clone() }).is_some());
        assert_eq!(crate::tests::pixel(&s, 8, 8), [49; 4]);
        s.set_color(0.19, 0.27, 0.67);
        let before = (s.edits(), s.color(), s.layers(), s.current_brush(), s.background(), s.copy_canvas().unwrap());
        let gpu = s.shared.lock().gpu.clone().unwrap();
        let view = crate::tests::window_view(&s, 16);
        let draw = || {
            for _ in 0..2 {
                s.draw(
                    &view,
                    menrva_gpu::wgpu::TextureFormat::Rgba8Unorm,
                    (16, 16),
                    Profile::Srgb,
                    std::time::Instant::now(),
                );
                gpu.flush();
            }
        };
        draw();
        let snap = match s.scientific_snapshot(ScientificSource::Canvas) {
            Ok(snap) => snap,
            Err(ScientificSnapshotError::Changed) => {
                draw();
                s.scientific_snapshot(ScientificSource::Canvas).expect("current actual settled canvas receipt")
            }
            Err(e) => panic!("actual canvas capture failed: {e}"),
        };
        assert_eq!(snap.encoding, Encoding::SrgbPremultipliedRgba8);
        assert_eq!(snap.pixels.rgba, pixels);
        let mut options = AnalysisOptions::new(Region { x: 8, y: 8, width: 1, height: 1 });
        let source = s.prepare_scientific_region_palette(&snap, &options).unwrap();
        options.alpha = AlphaPolicy::CompositeOnNeutral(0);
        let black = s.prepare_scientific_region_palette(&snap, &options).unwrap();
        options.alpha = AlphaPolicy::CompositeOnNeutral(255);
        let white = s.prepare_scientific_region_palette(&snap, &options).unwrap();
        for (draft, basis, rgb, weight) in [
            (&source, AlphaPolicy::ExcludeTransparent, 0xffffff, 49),
            // linear-light white * 49/255 over black -> sRGB code 121.
            (&black, AlphaPolicy::CompositeOnNeutral(0), 0x797979, 255),
            (&white, AlphaPolicy::CompositeOnNeutral(255), 0xffffff, 255),
        ] {
            assert_eq!(draft.alpha_policy(), basis);
            assert_eq!(draft.source_encoding(), Encoding::SrgbPremultipliedRgba8);
            assert_eq!(draft.entries().len(), 1);
            let entry = &draft.entries()[0];
            assert_eq!((entry.rgb, entry.count, entry.weight), (rgb, 1, weight));
            assert_eq!((entry.nearest, entry.delta_e00), crate::munsell::nearest(rgb).unwrap());
        }
        let owner = crate::Palettes::in_memory();
        let count = owner.list().len();
        let active = owner.default_palette();
        // Preparation above never selects a swatch or creates a palette.
        assert_eq!(owner.list().len(), count);
        for (draft, atlas) in [(&source, false), (&black, false), (&black, true), (&white, false)] {
            assert!(s.save_scientific_region_palette(&owner, draft, atlas).unwrap().added);
            assert!(!s.save_scientific_region_palette(&owner, draft, atlas).unwrap().added);
        }
        let list = owner.list();
        assert_eq!(list.len(), count + 4);
        let match_rgb = crate::munsell::chips()[black.entries()[0].nearest].rgb;
        for (i, rgb) in [0xffffff, 0x797979, match_rgb, 0xffffff].into_iter().enumerate() {
            assert_eq!(list[count + i].colors.iter().flatten().copied().collect::<Vec<_>>(), [rgb]);
        }
        assert_eq!(list[count].name, "Scientific region · source RGB");
        assert!(owner.note_draft(count as u32).unwrap().note().starts_with("Interpreted source RGB"));
        for (i, basis) in [(1, "#000000"), (2, "#000000"), (3, "#FFFFFF")] {
            assert!(list[count + i].name.contains(basis));
            let note = owner.note_draft((count + i) as u32).unwrap();
            assert!(note.note().starts_with(if i == 2 {
                "Atlas display matches of linear-light composited sRGB"
            } else {
                "Linear-light composited sRGB"
            }));
            assert!(note.note().contains(&format!("opaque neutral sRGB backing {basis}")));
            assert!(!list[count + i].name.contains("source RGB"));
        }
        assert_eq!(owner.default_palette(), active);
        assert_eq!(
            (s.edits(), s.color(), s.layers(), s.current_brush(), s.background(), s.copy_canvas().unwrap()),
            before
        );
        assert_eq!(gpu.errors(), 0);
        eprintln!("NATIVE REGION PALETTE ACTUAL PREMULTIPLIED SOURCE AND LINEAR COMPOSITE PROVENANCE EXECUTED");
    }

    #[test]
    fn scientific_reference_fractional_box_uses_linear_light_and_alpha() {
        let rgba = image::RgbaImage::from_raw(2, 1, vec![0, 0, 0, 255, 255, 255, 255, 255]).unwrap();
        let out = scientific_reference_resize(rgba, 1);
        assert_eq!(out.dimensions(), (1, 1));
        assert_eq!(out.into_raw(), vec![188, 188, 188, 255]);
        let rgba = image::RgbaImage::from_raw(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 0]).unwrap();
        let out = scientific_reference_resize(rgba, 1);
        assert_eq!(out.into_raw(), vec![255, 0, 0, 128]);
        let rgba = image::RgbaImage::from_raw(3, 1, vec![0, 0, 0, 255, 255, 255, 255, 255, 0, 0, 0, 255]).unwrap();
        let out = scientific_reference_resize(rgba, 2);
        assert_eq!(out.dimensions(), (2, 1));
        assert_eq!(out.into_raw(), vec![156, 156, 156, 255, 156, 156, 156, 255]);
    }

    fn state() -> ReferenceWindowState {
        ReferenceWindowState {
            shown: true,
            shows: ReferenceShows::Image,
            sized: true,
            width: 300.0,
            height: 200.0,
            placed: true,
            x: 40.0,
            y: 60.0,
            canvas_view: ReferenceView { zoom: 2.0, x: 5.0, y: 6.0 },
            image_view: ReferenceView { zoom: 3.0, x: 7.0, y: 8.0 },
        }
    }

    /// A folder of its own for test `name`, empty.
    fn folder(name: &str) -> std::path::PathBuf {
        let dir = std::env::temp_dir().join(format!("procraft-reference-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn path(dir: &std::path::Path) -> String {
        dir.to_string_lossy().into_owned()
    }

    #[test]
    fn the_window_and_its_picture_come_back_with_the_artwork() {
        let dir = folder("store");
        let s = CanvasSession::new(64, 48);
        let before = s.edits();
        s.set_reference_window(state());
        s.set_reference_picture(b"a picture".to_vec());
        // a change the autosave sees
        assert_ne!(s.edits(), before);
        s.save(path(&dir)).unwrap();
        assert!(dir.join(REFERENCE_PICTURE).exists());
        let opened = CanvasSession::open(path(&dir)).unwrap();
        assert_eq!(opened.reference_window(), state());
        assert_eq!(opened.reference_picture().as_deref(), Some(&b"a picture"[..]));
        // the same again: nothing changes, nothing is counted
        let edits = opened.edits();
        opened.set_reference_window(state());
        assert_eq!(opened.edits(), edits);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn native_reference_picture_snapshot_follows_retained_reindexed_pane_not_replacement() {
        let dir = folder("reference-picture-restoration");
        let s = CanvasSession::new(64, 48);
        let root = picture(8, 6);
        let a = picture(6, 10);
        let b = picture(11, 7);
        s.set_reference_window(state());
        s.set_reference_picture(root.clone());
        assert_eq!(s.add_reference_window(state()), Some(1));
        let b_state = ReferenceWindowState { x: 93.0, ..state() };
        assert_eq!(s.add_reference_window(b_state), Some(2));
        s.set_reference_picture_at(1, a.clone());
        s.set_reference_picture_at(2, b.clone());
        s.save(path(&dir)).unwrap();
        let opened = CanvasSession::open(path(&dir)).unwrap();
        let before = opened.edits();
        let first = opened.reference_picture_snapshot_at(1).unwrap();
        let retained = opened.reference_picture_snapshot_at(2).unwrap();
        let primary = opened.reference_picture_snapshot_at(0).unwrap();
        assert!(opened.reference_picture_snapshot_at(3).is_none());
        assert_eq!(first.png(), a);
        assert_eq!(retained.png(), b);
        assert_eq!(primary.png(), root);
        assert_eq!(opened.edits(), before);
        assert!(opened.reference_picture_snapshot_matches_at(2, Arc::clone(&retained)));
        assert!(opened.reference_picture_snapshot_matches_at(0, Arc::clone(&primary)));

        // Before the worker copies/decompresses the accepted picture, its pane takes a new index.
        opened.remove_reference_window(1);
        assert_eq!(opened.reference_window_count(), 2);
        assert_eq!(opened.reference_window_at(1), Some(b_state));
        assert!(opened.reference_picture_snapshot_matches_at(1, Arc::clone(&retained)));
        assert!(!opened.reference_picture_snapshot_matches_at(2, Arc::clone(&retained)));
        assert!(!opened.reference_picture_snapshot_matches_at(1, Arc::clone(&first)));
        assert_eq!(retained.png(), b);
        assert_eq!(first.png(), a);

        // Another pane reuses the old index, and another independent session has the same bytes.
        assert_eq!(opened.add_reference_window(state()), Some(2));
        opened.set_reference_picture_at(2, b.clone());
        assert!(!opened.reference_picture_snapshot_matches_at(2, Arc::clone(&retained)));
        let other = CanvasSession::new(64, 48);
        assert_eq!(other.add_reference_window(state()), Some(1));
        other.set_reference_picture_at(1, b.clone());
        assert!(!other.reference_picture_snapshot_matches_at(1, Arc::clone(&retained)));

        // An identical-looking replacement and Clear both retire the old accepted storage identity.
        opened.set_reference_picture_at(1, b.clone());
        assert!(!opened.reference_picture_snapshot_matches_at(1, Arc::clone(&retained)));
        let latest = opened.reference_picture_snapshot_at(1).unwrap();
        assert!(opened.reference_picture_snapshot_matches_at(1, Arc::clone(&latest)));
        opened.clear_reference_picture_at(1);
        assert!(!opened.reference_picture_snapshot_matches_at(1, Arc::clone(&latest)));
        assert!(opened.reference_picture_snapshot_at(1).is_none());
        assert_eq!(latest.png(), b);
        assert!(opened.reference_picture_snapshot_matches_at(0, primary));
        opened.save(path(&dir)).unwrap();
        let final_read = CanvasSession::open(path(&dir)).unwrap();
        assert_eq!(final_read.reference_picture_at(0), Some(root));
        assert_eq!(final_read.reference_picture_at(1), None);
        assert_eq!(final_read.reference_picture_at(2), Some(b));
        assert_eq!(final_read.reference_window_at(1), Some(b_state));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn native_prepared_reference_keeps_old_saved_bytes_until_atomic_commit_and_reopens() {
        let dir = folder("prepared-commit");
        let s = CanvasSession::new(64, 48);
        let other = CanvasSession::new(64, 48);
        let initial = picture(8, 6);
        let replacement = picture(7, 5);
        s.set_reference_window(state());
        s.set_reference_picture(initial.clone());
        assert_eq!(s.add_reference_window(state()), Some(1));
        s.set_reference_picture_at(1, picture(9, 6));
        let before = s.edits();
        let prepared = s.prepare_reference_picture_png(replacement.clone()).unwrap();
        assert_eq!(s.edits(), before);
        assert_eq!(s.reference_picture(), Some(initial.clone()));
        assert_eq!(s.reference_window(), state());
        assert!(!other.commit_prepared_reference_picture_at(0, Arc::clone(&prepared)));
        assert!(other.reference_picture().is_none());
        assert!(!s.commit_prepared_reference_picture_at(2, Arc::clone(&prepared)));
        assert_eq!(s.edits(), before);
        // Saving while validation is pending/complete but not published retains the old acceptance.
        s.save(path(&dir)).unwrap();
        {
            let reopened = CanvasSession::open(path(&dir)).unwrap();
            assert_eq!(reopened.reference_picture(), Some(initial));
            assert_eq!(reopened.reference_window(), state());
        }
        let before_commit = s.edits();
        assert!(s.commit_prepared_reference_picture_at(0, Arc::clone(&prepared)));
        let reset = ReferenceWindowState { image_view: ReferenceView { zoom: 1.0, x: 0.0, y: 0.0 }, ..state() };
        assert_eq!(s.reference_picture(), Some(replacement.clone()));
        assert_eq!(s.reference_window(), reset);
        assert_eq!(s.reference_window_at(1), Some(state()));
        assert_eq!(s.edits(), before_commit + 1);
        assert!(!s.commit_prepared_reference_picture_at(1, prepared));
        assert_eq!(s.edits(), before_commit + 1);
        assert!(s.prepare_reference_picture_png(b"not png".to_vec()).is_none());
        let mut broken = replacement.clone();
        broken.truncate(24);
        assert!(s.prepare_reference_picture_png(broken).is_none());
        assert!(s.prepare_reference_picture_png(picture(PICTURE_MOST + 1, 1)).is_none());
        assert_eq!(s.reference_picture(), Some(replacement.clone()));
        assert_eq!(Arc::clone(&s).save_to_leave(path(&dir)), crate::project::Leaving::Left);
        let reopened = CanvasSession::open(path(&dir)).unwrap();
        assert_eq!(reopened.reference_picture(), Some(replacement));
        assert_eq!(reopened.reference_window(), reset);
        assert_eq!(reopened.reference_window_at(1), Some(state()));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn native_previous_restore_reconciles_absent_reference_slots_and_restores_displaced_exact_pictures() {
        use std::{fs, path::PathBuf};
        let root = folder("previous-reference-slots");
        fs::create_dir_all(&root).unwrap();
        let store = crate::gallery::ArtworkStore::open(path(&root));
        let dir = PathBuf::from(store.new_folder(None));
        let seed = CanvasSession::new(64, 48);
        seed.set_reference_window(state());
        assert_eq!(seed.add_reference_window(state()), Some(1));
        assert_eq!(seed.add_reference_window(state()), Some(2));
        seed.set_reference_picture_at(1, picture(8, 6));
        seed.save(path(&dir)).unwrap();
        drop(seed);
        let primary = dir.join(REFERENCE_PICTURE);
        let extra_one = dir.join(more_picture(0));
        let extra_two = dir.join(more_picture(1));
        let a_extra = fs::read(&extra_one).unwrap();
        assert!(!primary.exists() && !extra_two.exists());

        let b = CanvasSession::open(path(&dir)).unwrap();
        b.set_reference_picture(picture(11, 9));
        b.clear_reference_picture_at(1);
        b.set_reference_picture_at(2, picture(13, 7));
        assert!(b.set_name("Later reference stage".to_owned())); // i18n: literal — native fixture title
        b.save(path(&dir)).unwrap();
        drop(b);
        let later_primary = fs::read(&primary).unwrap();
        let later_extra = fs::read(&extra_two).unwrap();
        let previous = dir.join(crate::previous::FOLDER);
        assert!(!previous.join(REFERENCE_PICTURE).exists());
        assert_eq!(fs::read(previous.join(more_picture(0))).unwrap(), a_extra);
        assert!(!extra_one.exists());
        let unrelated = dir.join("unrelated-root.txt");
        fs::write(&unrelated, b"not a Reference slot").unwrap(); // i18n: literal — native fixture
        let similar = dir.join("reference-999.png");
        fs::write(&similar, b"not an admitted Reference slot").unwrap(); // i18n: literal — native fixture

        assert!(store.restore_previous_version(path(&dir)));
        assert!(!primary.exists() && !extra_two.exists());
        assert_eq!(fs::read(&extra_one).unwrap(), a_extra);
        assert_eq!(fs::read(previous.join(REFERENCE_PICTURE)).unwrap(), later_primary);
        assert_eq!(fs::read(previous.join(more_picture(1))).unwrap(), later_extra);
        let earlier = CanvasSession::open(path(&dir)).unwrap();
        assert_eq!(earlier.reference_picture(), None);
        assert_eq!(earlier.reference_picture_at(1), Some(a_extra.clone()));
        assert_eq!(earlier.reference_picture_at(2), None);
        drop(earlier);

        assert!(store.restore_previous_version(path(&dir)));
        assert_eq!(fs::read(&primary).unwrap(), later_primary);
        assert!(!extra_one.exists());
        assert_eq!(fs::read(&extra_two).unwrap(), later_extra);
        let later = CanvasSession::open(path(&dir)).unwrap();
        assert_eq!(later.reference_picture(), Some(later_primary));
        assert_eq!(later.reference_picture_at(1), None);
        assert_eq!(later.reference_picture_at(2), Some(later_extra));
        assert_eq!(fs::read(&unrelated).unwrap(), b"not a Reference slot");
        assert_eq!(fs::read(&similar).unwrap(), b"not an admitted Reference slot");
        drop(later);
        drop(store);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn native_previous_restore_interrupted_after_keep_preserves_sole_earlier_stage_on_restart_and_retry() {
        use crate::project::cut_short;
        use std::{
            fs,
            panic::{AssertUnwindSafe, catch_unwind},
            path::PathBuf,
        };
        let root = folder("previous-reference-interrupted");
        fs::create_dir_all(&root).unwrap();
        let store = crate::gallery::ArtworkStore::open(path(&root));
        let dir = PathBuf::from(store.new_folder(None));
        let a = CanvasSession::new(64, 48);
        a.set_reference_window(state());
        assert!(a.set_name("Earlier artwork".to_owned())); // i18n: literal — native fixture title
        a.save(path(&dir)).unwrap();
        drop(a);
        let marker = dir.join("artwork.json");
        let reference = dir.join(REFERENCE_PICTURE);
        let a_document = fs::read(&marker).unwrap();
        assert!(!reference.exists());

        let b = CanvasSession::open(path(&dir)).unwrap();
        b.set_reference_picture(picture(11, 8));
        assert!(b.set_name("Displaced artwork".to_owned())); // i18n: literal — native fixture title
        b.save(path(&dir)).unwrap();
        drop(b);
        let b_document = fs::read(&marker).unwrap();
        let b_reference = fs::read(&reference).unwrap();
        assert_ne!(a_document, b_document);
        let previous = dir.join(crate::previous::FOLDER);
        let restoring = dir.join("previous.restoring");
        let a_note = fs::read(previous.join("kept.txt")).unwrap();
        assert_eq!(fs::read(previous.join("artwork.json")).unwrap(), a_document);
        assert!(!previous.join(REFERENCE_PICTURE).exists());

        // The existing native interruption harness stops the real Gallery
        // restoration just after B was kept and before A has moved in.
        cut_short::after(Some(0));
        let interrupted = catch_unwind(AssertUnwindSafe(|| store.restore_previous_version(path(&dir))));
        cut_short::after(None);
        assert!(interrupted.err().is_some_and(|e| e.is::<cut_short::Ended>()));
        assert_eq!(fs::read(&marker).unwrap(), b_document);
        assert_eq!(fs::read(&reference).unwrap(), b_reference);
        assert_eq!(fs::read(previous.join("artwork.json")).unwrap(), b_document);
        assert_eq!(fs::read(previous.join(REFERENCE_PICTURE)).unwrap(), b_reference);
        assert_eq!(fs::read(restoring.join("artwork.json")).unwrap(), a_document);
        assert_eq!(fs::read(restoring.join("kept.txt")).unwrap(), a_note);
        assert!(!restoring.join(REFERENCE_PICTURE).exists());

        // Reinitialize the real Gallery, then retry. B is the currently
        // visible/kept version; the earlier A survives only in restoring.
        // Neither Gallery nor direct native restore may erase that evidence.
        drop(store);
        let restarted = crate::gallery::ArtworkStore::open(path(&root));
        assert!(!restarted.restore_previous_version(path(&dir)));
        assert_eq!(crate::previous::restore(&dir).unwrap_err().kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(fs::read(restoring.join("artwork.json")).unwrap(), a_document);
        assert_eq!(fs::read(restoring.join("kept.txt")).unwrap(), a_note);
        assert_eq!(fs::read(&marker).unwrap(), b_document);
        assert_eq!(fs::read(&reference).unwrap(), b_reference);
        assert_eq!(fs::read(previous.join("artwork.json")).unwrap(), b_document);
        assert_eq!(fs::read(previous.join(REFERENCE_PICTURE)).unwrap(), b_reference);
        let reopened = CanvasSession::open(path(&dir)).unwrap();
        assert_eq!(reopened.reference_picture(), Some(b_reference));
        drop(reopened);
        drop(restarted);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn native_saved_reference_read_refusal_preserves_exact_pixels_until_selected_clear() {
        use crate::project::recovery_read_hook::with_error;
        use std::{fs, io::ErrorKind};
        for refused in [0usize, 1] {
            let dir = folder(if refused == 0 { "unavailable-primary" } else { "unavailable-extra" });
            let seed = CanvasSession::new(64, 48);
            seed.set_reference_window(state());
            assert_eq!(seed.add_reference_window(state()), Some(1));
            seed.set_reference_picture(picture(8, 6));
            seed.set_reference_picture_at(1, picture(9, 7));
            seed.save(path(&dir)).unwrap();
            drop(seed);

            let files = [dir.join(REFERENCE_PICTURE), dir.join(more_picture(0))];
            let exact = files.each_ref().map(|file| fs::read(file).unwrap());
            assert_ne!(exact[0], exact[1]);
            let reopened = with_error(&files[refused], 0, ErrorKind::PermissionDenied, || {
                CanvasSession::open(path(&dir)).unwrap()
            });
            assert!(reopened.reference_picture_at(refused as u32).is_none());
            assert_eq!(reopened.reference_picture_at((1 - refused) as u32), Some(exact[1 - refused].clone()));
            assert!(reopened.take_failure().is_some());
            assert_eq!(reopened.take_failure(), None);
            assert!(reopened.set_name("Unrelated artwork title".to_owned())); // i18n: literal — native fixture title
            reopened.save(path(&dir)).unwrap();
            for (file, bytes) in files.iter().zip(&exact) {
                assert_eq!(&fs::read(file).unwrap(), bytes, "unrelated save must retain both reference files");
            }

            drop(reopened);
            let fresh = CanvasSession::open(path(&dir)).unwrap();
            for (i, bytes) in exact.iter().enumerate() {
                assert_eq!(fresh.reference_picture_at(i as u32), Some(bytes.clone()));
            }
            drop(fresh);

            // The unread display slot still has a saved picture to clear.
            // Explicit removal advances revisions and affects only that slot.
            let reopened = with_error(&files[refused], 0, ErrorKind::PermissionDenied, || {
                CanvasSession::open(path(&dir)).unwrap()
            });
            let before = reopened.edits();
            reopened.clear_reference_picture_at(refused as u32);
            assert_eq!(reopened.edits(), before + 1);
            reopened.save(path(&dir)).unwrap();
            assert!(!files[refused].exists());
            assert_eq!(fs::read(&files[1 - refused]).unwrap(), exact[1 - refused]);
            drop(reopened);
            let fresh = CanvasSession::open(path(&dir)).unwrap();
            assert!(fresh.reference_picture_at(refused as u32).is_none());
            assert_eq!(fresh.reference_picture_at((1 - refused) as u32), Some(exact[1 - refused].clone()));
            drop(fresh);
            fs::remove_dir_all(dir).unwrap();
        }
    }

    #[test]
    fn native_saved_reference_unavailable_pane_refuses_reindex_and_relocation_until_readable() {
        use crate::project::recovery_read_hook::with_error;
        use std::{fs, io::ErrorKind};
        let dir = folder("unavailable-reindex");
        let destination = dir.join("other-artwork");
        let seed = CanvasSession::new(64, 48);
        seed.set_reference_window(state());
        assert_eq!(seed.add_reference_window(state()), Some(1));
        assert_eq!(seed.add_reference_window(state()), Some(2));
        seed.set_reference_picture(picture(8, 6));
        seed.set_reference_picture_at(1, picture(9, 7));
        seed.set_reference_picture_at(2, picture(13, 11));
        seed.save(path(&dir)).unwrap();
        drop(seed);

        let files = [dir.join(REFERENCE_PICTURE), dir.join(more_picture(0)), dir.join(more_picture(1))];
        let exact = files.each_ref().map(|file| fs::read(file).unwrap());
        let artwork = fs::read(dir.join("artwork.json")).unwrap();
        let reopened =
            with_error(&files[2], 0, ErrorKind::PermissionDenied, || CanvasSession::open(path(&dir)).unwrap());
        assert!(reopened.reference_picture_at(2).is_none());
        assert!(reopened.save(path(&destination)).is_err());
        assert!(!destination.join("artwork.json").exists());
        reopened.remove_reference_window(1);
        assert!(reopened.save(path(&dir)).is_err());
        assert_eq!(fs::read(dir.join("artwork.json")).unwrap(), artwork);
        for (file, bytes) in files.iter().zip(&exact) {
            assert_eq!(&fs::read(file).unwrap(), bytes);
        }
        drop(reopened);

        // Reopen after the read refusal has passed, then perform the
        // requested ordinary removal. The real later bytes can now reindex.
        let fresh = CanvasSession::open(path(&dir)).unwrap();
        assert_eq!(fresh.reference_picture_at(2), Some(exact[2].clone()));
        fresh.remove_reference_window(1);
        fresh.save(path(&dir)).unwrap();
        assert_eq!(fs::read(&files[0]).unwrap(), exact[0]);
        assert_eq!(fs::read(&files[1]).unwrap(), exact[2]);
        assert!(!files[2].exists());
        drop(fresh);
        let again = CanvasSession::open(path(&dir)).unwrap();
        assert_eq!(again.reference_picture_at(1), Some(exact[2].clone()));
        drop(again);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn native_prepared_reference_extra_window_changes_only_its_picture_and_view() {
        let s = CanvasSession::new(64, 48);
        s.set_reference_window(state());
        assert_eq!(s.add_reference_window(state()), Some(1));
        let root = picture(10, 8);
        let next = picture(8, 10);
        s.set_reference_picture(root.clone());
        let pending = s.prepare_reference_picture_png(next.clone()).unwrap();
        assert!(s.commit_prepared_reference_picture_at(1, pending));
        assert_eq!(s.reference_picture(), Some(root));
        assert_eq!(s.reference_window(), state());
        assert_eq!(s.reference_picture_at(1), Some(next));
        assert_eq!(
            s.reference_window_at(1),
            Some(ReferenceWindowState { image_view: ReferenceView { zoom: 1.0, x: 0.0, y: 0.0 }, ..state() })
        );
    }

    #[test]
    fn an_artwork_that_never_had_a_window_opens_with_none_as_older_ones_do() {
        let dir = folder("never");
        let s = CanvasSession::new(64, 48);
        s.save(path(&dir)).unwrap();
        let json = std::fs::read_to_string(dir.join("artwork.json")).unwrap();
        let kept: serde_json::Value = serde_json::from_str(&json).unwrap();
        assert!(kept.get("reference").is_none(), "{json}");
        let opened = CanvasSession::open(path(&dir)).unwrap();
        assert!(!opened.reference_window().shown && !opened.reference_window().sized);
        assert_eq!(opened.reference_picture(), None);
        // one whose window can't be read opens as one that never had it
        let broken = json.replacen('{', "{\"reference\":{\"shown\":\"yes\"},", 1);
        std::fs::write(dir.join("artwork.json"), broken).unwrap();
        let opened = CanvasSession::open(path(&dir)).unwrap();
        assert!(!opened.reference_window().shown);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn windows_opened_besides_come_back_with_the_artwork_each_with_its_picture() {
        let dir = folder("more");
        let s = CanvasSession::new(64, 48);
        assert_eq!((s.reference_window_count(), s.reference_window_at(1)), (1, None));
        assert_eq!(s.add_reference_window(ReferenceWindowState { shown: false, ..state() }), Some(1));
        assert_eq!(s.add_reference_window(ReferenceWindowState { x: 90.0, ..state() }), Some(2));
        // shown however asked for
        assert!(s.reference_window_at(1).is_some_and(|w| w.shown));
        s.set_reference_picture_at(2, b"second".to_vec());
        s.save(path(&dir)).unwrap();
        assert!(dir.join(more_picture(1)).exists() && !dir.join(more_picture(0)).exists());
        let opened = CanvasSession::open(path(&dir)).unwrap();
        assert_eq!(opened.reference_window_count(), 3);
        assert_eq!(opened.reference_window_at(2).map(|w| w.x), Some(90.0));
        assert_eq!(opened.reference_picture_at(2).as_deref(), Some(&b"second"[..]));
        assert_eq!((opened.reference_picture_at(1), opened.reference_window_at(3)), (None, None));
        // the artwork's own is as it was
        assert!(!opened.reference_window().shown);
        // the first of them closed: the next takes its index, its picture with it
        opened.remove_reference_window(1);
        assert_eq!(opened.reference_window_count(), 2);
        assert_eq!(opened.reference_picture_at(1).as_deref(), Some(&b"second"[..]));
        opened.save(path(&dir)).unwrap();
        assert!(dir.join(more_picture(0)).exists() && !dir.join(more_picture(1)).exists());
        // eight at once at most
        for _ in 0..10 {
            opened.add_reference_window(state());
        }
        assert_eq!(opened.reference_window_count() as usize, MOST_REFERENCE_WINDOWS);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn two_artworks_keep_windows_of_their_own() {
        let (one, two) = (folder("one"), folder("two"));
        let a = CanvasSession::new(64, 48);
        a.set_reference_window(state());
        a.save(path(&one)).unwrap();
        let b = CanvasSession::new(64, 48);
        let other = ReferenceWindowState { shows: ReferenceShows::Canvas, x: 500.0, ..state() };
        b.set_reference_window(other);
        b.save(path(&two)).unwrap();
        assert_eq!(CanvasSession::open(path(&one)).unwrap().reference_window(), state());
        assert_eq!(CanvasSession::open(path(&two)).unwrap().reference_window(), other);
        let _ = std::fs::remove_dir_all(&one);
        let _ = std::fs::remove_dir_all(&two);
    }

    #[test]
    fn a_picture_taken_away_leaves_the_folder_with_the_next_save() {
        let dir = folder("cleared");
        let s = CanvasSession::new(64, 48);
        s.set_reference_picture(b"a picture".to_vec());
        s.save(path(&dir)).unwrap();
        s.clear_reference_picture();
        s.save(path(&dir)).unwrap();
        assert!(!dir.join(REFERENCE_PICTURE).exists());
        assert_eq!(CanvasSession::open(path(&dir)).unwrap().reference_picture(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn native_reference_cleanup_keeps_unowned_ninth_file_and_removes_only_cleared_eighth() {
        let dir = folder("exact-reference-ownership-boundary");
        std::fs::create_dir_all(&dir).unwrap();
        // The schema owns eight picture slots in total, not eight extras.
        let ninth = dir.join(more_picture(MOST_REFERENCE_WINDOWS - 1));
        let png = |color: u8| {
            let mut bytes = Cursor::new(Vec::new());
            image::RgbaImage::from_pixel(2, 2, image::Rgba([color, 21, 31, 255]))
                .write_to(&mut bytes, image::ImageFormat::Png)
                .unwrap();
            bytes.into_inner()
        };
        let unrelated = png(219);
        std::fs::write(&ninth, &unrelated).unwrap();
        let s = CanvasSession::new(64, 48);
        for index in 1..MOST_REFERENCE_WINDOWS {
            assert_eq!(s.add_reference_window(state()), Some(index as u32));
        }
        assert_eq!(s.add_reference_window(state()), None);
        let expected: Vec<_> = (0..MOST_REFERENCE_WINDOWS).map(|index| png(40 + 10 * index as u8)).collect();
        for (index, bytes) in expected.iter().enumerate() {
            s.set_reference_picture_at(index as u32, bytes.clone());
        }
        s.save(path(&dir)).unwrap();
        assert_eq!(std::fs::read(&ninth).unwrap(), unrelated);
        let eighth = dir.join(more_picture(MOST_REFERENCE_WINDOWS - 2));
        assert_eq!(std::fs::read(&eighth).unwrap(), expected[MOST_REFERENCE_WINDOWS - 1]);
        drop(s);
        let opened = CanvasSession::open(path(&dir)).unwrap();
        assert_eq!(opened.reference_window_count() as usize, MOST_REFERENCE_WINDOWS);
        assert_eq!(opened.reference_picture_at(MOST_REFERENCE_WINDOWS as u32), None);
        assert!(opened.set_name("Reference title only".into())); // i18n: literal — native fixture title
        opened.save(path(&dir)).unwrap();
        assert_eq!(std::fs::read(&ninth).unwrap(), unrelated);
        assert_eq!(std::fs::read(&eighth).unwrap(), expected[MOST_REFERENCE_WINDOWS - 1]);
        opened.clear_reference_picture_at((MOST_REFERENCE_WINDOWS - 1) as u32);
        opened.save(path(&dir)).unwrap();
        assert!(!eighth.exists());
        assert_eq!(std::fs::read(&ninth).unwrap(), unrelated);
        drop(opened);
        let reopened = CanvasSession::open(path(&dir)).unwrap();
        assert_eq!(reopened.reference_window_count() as usize, MOST_REFERENCE_WINDOWS);
        assert_eq!(reopened.reference_picture_at((MOST_REFERENCE_WINDOWS - 1) as u32), None);
        for (index, bytes) in expected.iter().take(MOST_REFERENCE_WINDOWS - 1).enumerate() {
            assert_eq!(reopened.reference_picture_at(index as u32).as_ref(), Some(bytes));
            let owned = if index == 0 { dir.join(REFERENCE_PICTURE) } else { dir.join(more_picture(index - 1)) };
            assert_eq!(std::fs::read(owned).unwrap(), *bytes);
        }
        drop(reopened);
        assert_eq!(std::fs::read(&ninth).unwrap(), unrelated);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_package_s_window_and_picture_come_in_upright() {
        use menrva_engine::document::Document;
        let mut png = Cursor::new(Vec::new());
        let two = image::RgbaImage::from_raw(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255]).unwrap();
        image::DynamicImage::ImageRgba8(two).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let window = ReferenceWindow {
            shown: true,
            kind: ReferenceKind::Image,
            size: Some([300.0, 200.0]),
            at: Some([40.0, 60.0]),
            ..ReferenceWindow::default()
        };
        let doc = Document::new(64, 48);
        let bytes = menrva_engine::native::write(&menrva_engine::native::Export {
            document: &doc,
            pixels: &std::collections::HashMap::new(),
            composite: &[255; 64 * 48 * 4],
            thumbnail_png: &[],
            name: "Package",
            author: "",
            strokes: 0,
            tracked_seconds: 0.0,
            seed: 3,
            time_lapse: None,
            reference: Some(&window),
            reference_picture: Some(png.get_ref()),
            turns: 0,
        });
        let package = std::env::temp_dir().join(format!("procraft-reference-package-{}.procraft", std::process::id()));
        std::fs::write(&package, &bytes).unwrap();
        let s = CanvasSession::open_package(package.to_string_lossy().into_owned()).unwrap();
        assert_eq!(
            s.reference_window(),
            ReferenceWindowState {
                shows: ReferenceShows::Image,
                canvas_view: ReferenceView::default(),
                image_view: ReferenceView::default(),
                ..state()
            }
        );
        let shown = image::load_from_memory(&s.reference_picture().unwrap()).unwrap();
        assert_eq!((shown.width(), shown.height()), (2, 1));
        let _ = std::fs::remove_file(&package);
    }

    #[test]
    fn a_state_comes_back_as_it_was_set_and_what_a_file_said_stays() {
        let mut window = ReferenceWindow { corner: 3, docked: true, three_d: true, ..ReferenceWindow::default() };
        take_state(&mut window, state(), false);
        assert_eq!(state_of(&window, false), state());
        assert_eq!((window.corner, window.docked, window.three_d), (3, true, true));
        // the canvas chosen on an artwork that isn't a model leaves a file's 3D as it was
        take_state(&mut window, ReferenceWindowState { shows: ReferenceShows::Canvas, ..state() }, false);
        assert!(window.three_d);
    }

    #[test]
    fn the_model_shows_only_on_a_model() {
        let shows = |kind, three_d, model| {
            let w = ReferenceWindow { kind, three_d, ..ReferenceWindow::default() };
            state_of(&w, model).shows
        };
        use ReferenceKind as K;
        use ReferenceShows as S;
        assert_eq!(shows(K::Canvas, true, true), S::Model);
        assert_eq!(shows(K::Canvas, false, true), S::Canvas);
        // an artwork that isn't a model, left on 3D, shows its canvas
        assert_eq!(shows(K::Canvas, true, false), S::Canvas);
        assert_eq!(shows(K::Image, true, true), S::Image);
        // a model has no face to show
        assert_eq!(shows(K::Face, false, true), S::Canvas);
        assert_eq!(shows(K::Face, true, true), S::Model);
        assert_eq!(shows(K::Face, true, false), S::Face);
        // the model chosen is the canvas kind turned to it; the image keeps that for the canvas
        let mut w = ReferenceWindow::default();
        take_state(&mut w, ReferenceWindowState { shows: S::Model, ..state() }, true);
        assert_eq!((w.kind, w.three_d), (K::Canvas, true));
        take_state(&mut w, ReferenceWindowState { shows: S::Image, ..state() }, true);
        assert_eq!((w.kind, w.three_d), (K::Image, true));
        take_state(&mut w, ReferenceWindowState { shows: S::Canvas, ..state() }, true);
        assert_eq!((w.kind, w.three_d), (K::Canvas, false));
        // one sent on an artwork that isn't a model is its canvas
        take_state(&mut w, ReferenceWindowState { shows: S::Model, ..state() }, false);
        assert_eq!((w.kind, w.three_d, state_of(&w, false).shows), (K::Canvas, false, S::Canvas));
    }

    #[test]
    fn a_package_keeps_the_model_shown_as_its_3d_flag() {
        use menrva_engine::document::Document;
        let window = ReferenceWindow { shown: true, three_d: true, ..ReferenceWindow::default() };
        let doc = Document::new(64, 48);
        let bytes = menrva_engine::native::write(&menrva_engine::native::Export {
            document: &doc,
            pixels: &std::collections::HashMap::new(),
            composite: &[255; 64 * 48 * 4],
            thumbnail_png: &[],
            name: "Package",
            author: "",
            strokes: 0,
            tracked_seconds: 0.0,
            seed: 3,
            time_lapse: None,
            reference: Some(&window),
            reference_picture: None,
            turns: 0,
        });
        let package = std::env::temp_dir().join(format!("procraft-reference-3d-{}.procraft", std::process::id()));
        std::fs::write(&package, &bytes).unwrap();
        // a flat artwork shows its canvas, and keeps the flag to write back
        let s = CanvasSession::open_package(package.to_string_lossy().into_owned()).unwrap();
        assert_eq!(s.reference_window().shows, ReferenceShows::Canvas);
        assert!(s.shared.lock().reference_window.three_d);
        let _ = std::fs::remove_file(&package);
    }

    #[test]
    fn numbers_that_mean_nothing_are_not_kept() {
        let mut window = ReferenceWindow::default();
        let unset = ReferenceWindowState { sized: false, placed: false, ..state() };
        take_state(&mut window, unset, false);
        assert_eq!((window.size, window.at), (None, None));
        let broken = ReferenceWindowState {
            width: f32::NAN,
            x: f32::INFINITY,
            image_view: ReferenceView { zoom: f32::NAN, x: 0.0, y: 0.0 },
            ..state()
        };
        take_state(&mut window, broken, false);
        assert_eq!((window.size, window.at), (None, None));
        assert_eq!(window.image_view, [1.0, 0.0, 0.0]);
    }

    #[test]
    fn a_window_left_off_a_smaller_screen_comes_back_on_it() {
        let place = |x, y| reference_window_fitted(x, y, 350.0, 532.0, 1000.0, 600.0);
        assert_eq!(place(100.0, 20.0), ReferencePlace { x: 100.0, y: 20.0 });
        assert_eq!(place(900.0, 500.0), ReferencePlace { x: 650.0, y: 68.0 });
        assert_eq!(place(-40.0, -9.0), ReferencePlace { x: 0.0, y: 0.0 });
        assert_eq!(place(f32::NAN, f32::INFINITY), ReferencePlace { x: 0.0, y: 0.0 });
        let big = reference_window_fitted(50.0, 50.0, 800.0, 900.0, 600.0, 400.0);
        assert_eq!(big, ReferencePlace { x: 0.0, y: 0.0 });
    }

    /// A picture `width` x `height` as a PNG: a gradient, quick to make and to pack.
    fn picture(width: u32, height: u32) -> Vec<u8> {
        let pixels = image::RgbImage::from_fn(width, height, |x, y| image::Rgb([x as u8, y as u8, (x ^ y) as u8]));
        let mut png = Cursor::new(Vec::new());
        pixels.write_to(&mut png, image::ImageFormat::Png).unwrap();
        png.into_inner()
    }

    #[test]
    fn a_big_picture_is_kept_no_bigger_than_the_largest_window_shows_it() {
        // a 4000 square, a 48 and a 200 megapixel photo, one at the most, one smaller, a strip
        let cases = [
            ((4000, 4000), (2048, 2048)),
            ((8000, 6000), (2048, 1536)),
            ((16320, 12240), (2048, 1536)),
            ((3000, 5000), (1229, 2048)),
            ((2048, 1000), (2048, 1000)),
            ((1000, 500), (1000, 500)),
            ((1, 10000), (1, 2048)),
            ((0, 0), (0, 0)),
        ];
        for ((w, h), (kw, kh)) in cases {
            assert_eq!(reference_picture_size(w, h), ReferencePictureSize { width: kw, height: kh }, "{w} x {h}");
        }
        // a 4000 square's pixels as a window holds them: 16 MiB, where kept whole (all the app
        // made smaller was a picture over 4096) they took 61 MiB, and as much again drawn
        let kept = reference_picture_size(4000, 4000);
        let bytes = |w: u32, h: u32| f64::from(w) * f64::from(h) * 4.0 / f64::from(1 << 20);
        let (now, whole) = (bytes(kept.width, kept.height), bytes(4000, 4000));
        println!(
            "a 4000 x 4000 picture is held at {} x {}: {now:.1} MiB (whole {whole:.1} MiB)",
            kept.width, kept.height
        );
        assert!(now <= 16.0, "{now} MiB");
    }

    #[test]
    fn a_big_picture_given_to_a_window_is_kept_smaller_and_a_small_one_as_it_was() {
        let s = CanvasSession::new(64, 48);
        let big = picture(4000, 3000);
        s.set_reference_picture(big.clone());
        let held = s.reference_picture().unwrap();
        let kept = image::load_from_memory(&held).unwrap();
        assert_eq!((kept.width(), kept.height()), (2048, 1536));
        println!("a 4000 x 3000 PNG of {} KB is kept as one of {} KB", big.len() >> 10, held.len() >> 10);
        assert!(held.len() < big.len() / 2, "{} {}", held.len(), big.len());
        // the windows opened besides it likewise
        assert_eq!(s.add_reference_window(state()), Some(1));
        s.set_reference_picture_at(1, picture(3000, 5000));
        let kept = image::load_from_memory(&s.reference_picture_at(1).unwrap()).unwrap();
        assert_eq!((kept.width(), kept.height()), (1229, 2048));
        // one no bigger, and one that can't be read, are kept byte for byte
        let small = picture(300, 200);
        s.set_reference_picture(small.clone());
        assert_eq!(s.reference_picture(), Some(small));
        s.set_reference_picture_at(1, b"not a picture".to_vec());
        assert_eq!(s.reference_picture_at(1).as_deref(), Some(&b"not a picture"[..]));
    }

    #[test]
    fn a_picture_is_turned_upright_and_a_bad_one_left_alone() {
        // two pixels side by side, red then blue, kept turned a quarter clockwise to show upright
        let mut png = Cursor::new(Vec::new());
        let two = image::RgbaImage::from_raw(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 255]).unwrap();
        image::DynamicImage::ImageRgba8(two).write_to(&mut png, image::ImageFormat::Png).unwrap();
        let png = png.into_inner();
        assert_eq!(upright(png.clone(), 0), png);
        assert_eq!(upright(png.clone(), 9), png);
        let turned = image::load_from_memory(&upright(png, 3)).unwrap().to_rgba8();
        assert_eq!(turned.dimensions(), (1, 2));
        assert_eq!(turned.get_pixel(0, 0).0, [255, 0, 0, 255]);
        assert_eq!(upright(b"not a picture".to_vec(), 3), b"not a picture");
    }
}
