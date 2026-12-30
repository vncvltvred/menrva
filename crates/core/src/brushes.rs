//! The brush library: its sets and brushes, choosing the brush for the current tool, and preview
//! strokes for the library panel.

use menrva_engine::document::Document;
use menrva_engine::geom::Vec2;
use menrva_engine::input::Pointer;
use menrva_engine::preview;
use menrva_engine::stroke::{InputSettings, LEAST_ROUNDNESS, MOST_ROUNDNESS, Stamp, StrokeBuilder};
use menrva_gpu::{Canvas, StrokeStyle, StrokeTool};

use crate::layers::ThumbnailImage;
use crate::{CanvasSession, State, ToolKind};

/// Rust-only receipt for a library row's source. The rendered look uses the renderer's existing
/// cache identity; a supplied thumbnail, the displayed name and the plugin instance/generation
/// that can change the stroke belong to it too. A weak plugin token prevents address reuse without
/// holding a stopped plugin alive. This is not a saved brush identifier or a mobile ABI record.
#[doc(hidden)]
#[derive(Clone, Debug)]
pub struct BrushPreviewSource {
    look: u64,
    thumbnail: Option<std::sync::Arc<[u8]>>,
    name: String,
    engine: Option<(std::sync::Weak<crate::hooks::Hooks>, u64)>,
}

impl PartialEq for BrushPreviewSource {
    fn eq(&self, other: &Self) -> bool {
        self.look == other.look
            && self.name == other.name
            && match (&self.thumbnail, &other.thumbnail) {
                (Some(a), Some(b)) => std::sync::Arc::ptr_eq(a, b) || a.as_ref() == b.as_ref(),
                (None, None) => true,
                _ => false,
            }
            && match (&self.engine, &other.engine) {
                (Some((a, ag)), Some((b, bg))) => std::sync::Weak::ptr_eq(a, b) && ag == bg,
                (None, None) => true,
                _ => false,
            }
    }
}

impl Eq for BrushPreviewSource {}

fn preview_source(st: &State, at: (usize, usize)) -> Option<(BrushInfo, BrushPreviewSource)> {
    let brush = st.library.get(at.0)?.brushes.get(at.1)?;
    let info = st.brush_info(at)?;
    let source = preview_source_of_brush(st, brush, info.name.clone());
    Some((info, source))
}

/// The same native preview-source identity for a brush from an admitted
/// immutable inactive-library snapshot (whose card has no live brush IDs).
pub(crate) fn preview_source_of_brush(
    st: &State,
    brush: &menrva_engine::brush::Brush,
    name: String,
) -> BrushPreviewSource {
    let engine =
        st.hooks.as_ref().filter(|_| brush.engine.is_some()).map(|h| (std::sync::Arc::downgrade(h), h.generation()));
    BrushPreviewSource {
        look: crate::drawn_previews::look_key(brush),
        thumbnail: brush.thumbnail.clone(),
        name,
        engine,
    }
}

/// One exact live library row's request, for a mobile visible preview. The
/// renderer's existing source receipt is held without keeping a canvas or GPU alive.
#[derive(uniffi::Object)]
pub struct LibraryBrushPreviewReceipt {
    session: std::sync::Weak<crate::Shared>,
    row: BrushInfo,
    source: BrushPreviewSource,
}

impl LibraryBrushPreviewReceipt {
    fn place(&self) -> (usize, usize) {
        (self.row.set as usize, self.row.index as usize)
    }

    fn matches(&self, st: &State) -> bool {
        let at = self.place();
        st.brush_id(at) == self.row.id
            && preview_source(st, at).is_some_and(|(row, source)| row == self.row && source == self.source)
    }
}

/// The brush cursor's fill while the pen hovers ([`CanvasSession::hover_fill`]): how big, a share
/// of the cursor's diameter, and how strong, a share of the opacity painted with.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct HoverFill {
    pub size: f32,
    pub opacity: f32,
}

/// Where a shape's outline is traced: where its paint is a quarter strong.
const OUTLINE_LEVEL: f32 = 0.25;

/// What a brush stamp is pictured from: its shape image, its own image, its hardness, roundness and
/// rotation (their bits), and the picture's side.
type StampKey = (Option<u32>, Option<u64>, [u32; 3], usize);

/// What a brush's outline is traced from: its shape image, its own image, its roundness and
/// rotation (their bits).
type OutlineKey = (Option<u32>, Option<u64>, u32, u32);

/// The last brush stamp pictured, by what it was made from: the size preview asks each frame.
static STAMPS: std::sync::Mutex<Option<(StampKey, Vec<u8>)>> = std::sync::Mutex::new(None);

/// The last brush outline traced, by what it was traced from: a cursor asks each frame.
static OUTLINES: std::sync::Mutex<Option<(OutlineKey, Vec<Vec<f32>>)>> = std::sync::Mutex::new(None);

/// What the brush cursor shows for the current tool's brush ([`CanvasSession::cursor_look`]).
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CursorLook {
    /// The brush's diameter on the screen (window pixels) as it paints now: its size, the brush
    /// scaling and the zoom.
    pub diameter: f32,
    /// The brush's own outline (Cursor outline): 0 none, 1 contrasting lines, 2 the colour.
    pub outline: i32,
    /// Names its shape's loops, to be asked for again only when they change.
    pub shape_key: u64,
    /// Its shape's loops (see [`CanvasSession::brush_outline`]); none when they are the ones the
    /// caller named it has.
    pub shape: Option<Vec<Vec<f32>>>,
    /// The fill while the pen hovers, if its Hover fill fills it (see
    /// [`CanvasSession::hover_fill`]).
    pub fill: Option<HoverFill>,
    /// The stamp the fill shows: its side (pixels), what names it (0 without a fill), and its
    /// coverage (see [`CanvasSession::brush_stamp`]); none without a fill, or when it is the one
    /// the caller named it has.
    pub side: u32,
    pub stamp_key: u64,
    pub stamp: Option<Vec<u8>>,
}

/// A name for `key`, never 0 (0 names nothing).
fn named(key: &impl std::hash::Hash) -> u64 {
    use std::hash::{BuildHasher, BuildHasherDefault};
    BuildHasherDefault::<std::collections::hash_map::DefaultHasher>::default().hash_one(key).max(1)
}

impl State {
    /// What the current tool's brush's outline is traced from, and its own image if it has one.
    fn outline_source(&self) -> (OutlineKey, Option<menrva_engine::brush::Pixels>) {
        let shape = &self.brush(self.tool).shape;
        let key =
            (shape.image, shape.source.as_ref().map(|s| s.id), shape.roundness.to_bits(), shape.rotation.to_bits());
        (key, shape.source.as_ref().map(|s| s.pixels.clone()))
    }

    /// What the current tool's brush's stamp is pictured from at `side` pixels, and its own image
    /// if it has one.
    fn stamp_source(&self, side: usize) -> (StampKey, Option<menrva_engine::brush::Pixels>) {
        let brush = self.brush(self.tool);
        let shape = &brush.shape;
        let key = (
            shape.image,
            shape.source.as_ref().map(|s| s.id),
            [brush.hardness, shape.roundness, shape.rotation].map(f32::to_bits),
            side,
        );
        (key, shape.source.as_ref().map(|s| s.pixels.clone()))
    }

    /// The brush cursor's fill while the pen hovers (see [`CanvasSession::hover_fill`]).
    fn hover_fill_now(&self) -> Option<HoverFill> {
        // the eraser and the smudge lay no colour: their stamp filled in the colour painted with
        // stood in the way, nothing like what they do
        if self.tool != ToolKind::Paint {
            return None;
        }
        let brush = self.brush(self.tool);
        if brush.setting("hover_fill").round() < 1.0 {
            return None;
        }
        let pressure = brush.setting("hover_pressure");
        let pressure = if pressure.is_finite() { pressure.clamp(0.01, 1.0) } else { 0.44 };
        let [size, opacity, ..] = brush.pressures(pressure);
        let (size, opacity) = brush.factors(size, opacity);
        // the size goes down to the brush's least, not to nothing (as a stroke's stamps do)
        let diameter = brush.diameter(self.shown_sliders().size);
        let least = (brush.min_size.min(brush.biggest()) / diameter.max(0.5)).clamp(0.0, 1.0);
        let size = least + (1.0 - least) * size.clamp(0.0, 1.0);
        let fill = HoverFill { size, opacity: opacity.clamp(0.0, 1.0) };
        (fill.size.is_finite() && fill.opacity.is_finite()).then_some(fill)
    }
}

/// A brush's outline traced from `key` and its own image `own` (see
/// [`CanvasSession::brush_outline`]), the last one kept.
fn traced_outline(key: OutlineKey, own: Option<menrva_engine::brush::Pixels>) -> Vec<Vec<f32>> {
    let (image, source, roundness, rotation) = key;
    if image.is_none() && source.is_none() {
        return Vec::new();
    }
    let mut kept = OUTLINES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some((k, loops)) = kept.as_ref()
        && *k == key
    {
        return loops.clone();
    }
    let side = menrva_engine::textures::TEXTURE_SIZE;
    let traced = match (own, image) {
        (Some(own), _) => menrva_engine::outline::shape_outline(&own, side, OUTLINE_LEVEL),
        (None, Some(i)) => menrva_engine::textures::shape_image(i)
            .map(|shape| menrva_engine::outline::shape_outline(&shape.pixels, side, OUTLINE_LEVEL))
            .unwrap_or_default(),
        (None, None) => Vec::new(),
    };
    // as a stamp is drawn: across its full size, squashed across, turned on the screen
    let (roundness, turn) = (f32::from_bits(roundness), f32::from_bits(rotation));
    let roundness = if roundness.is_finite() { roundness.clamp(LEAST_ROUNDNESS, MOST_ROUNDNESS) } else { 1.0 };
    let (sin, cos) = if turn.is_finite() { turn.sin_cos() } else { (0.0, 1.0) };
    let loops: Vec<Vec<f32>> = traced
        .iter()
        .map(|ring| {
            ring.iter()
                .flat_map(|p| {
                    let (x, y) = (p.x - 0.5, (p.y - 0.5) * roundness);
                    [x * cos - y * sin, x * sin + y * cos]
                })
                .collect()
        })
        .collect();
    *kept = Some((key, loops.clone()));
    loops
}

/// A brush's stamp pictured from `key` and its own image `own` (see
/// [`CanvasSession::brush_stamp`]), the last one kept.
fn pictured_stamp(key: StampKey, own: Option<menrva_engine::brush::Pixels>) -> Vec<u8> {
    let mut kept = STAMPS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    pictured_stamp_in(&mut kept, key, own)
}

/// The same stamp cache operation, with the cache owned by the caller.
fn pictured_stamp_in(
    kept: &mut Option<(StampKey, Vec<u8>)>,
    key: StampKey,
    own: Option<menrva_engine::brush::Pixels>,
) -> Vec<u8> {
    if let Some((k, stamp)) = kept.as_ref()
        && *k == key
    {
        return stamp.clone();
    }
    let (image, _, [hardness, roundness, turn], side) = key;
    let (hardness, roundness, turn) = (f32::from_bits(hardness), f32::from_bits(roundness), f32::from_bits(turn));
    let pixels = match (own, image) {
        (Some(own), _) => Some(own.to_vec()),
        (None, Some(i)) => menrva_engine::textures::shape_image(i).map(|s| s.pixels),
        (None, None) => None,
    };
    let roundness = if roundness.is_finite() { roundness.clamp(LEAST_ROUNDNESS, MOST_ROUNDNESS) } else { 1.0 };
    let (sin, cos) = if turn.is_finite() { turn.sin_cos() } else { (0.0, 1.0) };
    let (picture, n) = stamp_picture(pixels, side);
    let r = side as f32 / 2.0;
    let mut out = vec![0u8; side * side];
    for (i, o) in out.iter_mut().enumerate() {
        let (px, py) = ((i % side) as f32 + 0.5 - r, (i / side) as f32 + 0.5 - r);
        // back into the stamp's own frame: turned back, then unsquashed across
        let (x, y) = (px * cos + py * sin, (-px * sin + py * cos) / roundness);
        let cover = match &picture {
            Some(pic) => {
                let (u, v) = ((x / side as f32 + 0.5) * n as f32 - 0.5, (y / side as f32 + 0.5) * n as f32 - 0.5);
                bilinear(pic, n, u, v)
            }
            None => {
                // the round tip as the stamp shader draws it: a one-pixel rim, softened from
                // its hardness outwards
                let d = x.hypot(y);
                let rim = (r - d + 0.5).clamp(0.0, 1.0);
                let t = ((d - hardness.min(0.999) * r) / (r + 0.5 - hardness.min(0.999) * r)).clamp(0.0, 1.0);
                rim.min(1.0 - t * t * (3.0 - 2.0 * t))
            }
        };
        *o = (cover.clamp(0.0, 1.0) * 255.0).round() as u8;
    }
    *kept = Some((key, out.clone()));
    out
}

/// The owned grey source averaged down to about the picture's size first, so a small picture
/// keeps fine detail's weight rather than catching a few of its pixels.
fn stamp_picture(pixels: Option<Vec<u8>>, side: usize) -> (Option<Vec<u8>>, usize) {
    let size = menrva_engine::textures::TEXTURE_SIZE;
    match pixels {
        Some(p) if p.len() >= size * size => {
            let mut at = (p, size);
            while at.1 / 2 >= side.max(1) && at.1 > 1 {
                at = (halved(&at.0, at.1), at.1 / 2);
            }
            (Some(at.0), at.1)
        }
        _ => (None, 0),
    }
}

impl CanvasSession {
    /// Capture the real current Paint brush's actual native stamp
    /// source and slider/color identity under one read lock. The
    /// existing CPU stamp machinery produces the known-size mask after
    /// the lock is released, with no canvas mutation or layer rendering.
    pub fn capture_tooth_brush(&self) -> Result<crate::paper_tooth::BrushStamp, crate::paper_tooth::Error> {
        use crate::paper_tooth::{self as tooth, BrushReceipt, BrushStamp, Error};
        let (key, own, receipt) = {
            let st = self.shared.lock();
            if st.tool != ToolKind::Paint {
                return Err(Error::NoBrush);
            }
            let (set, index) = st.brush_ref(st.tool);
            let name = st
                .brush_display_name((set, index))
                .unwrap_or_else(|| crate::i18n::stock_brush_name(&st.brush(st.tool).name, false));
            let sliders = st.shown_sliders();
            let diameter = st.brush(st.tool).diameter(sliders.size) * st.brush_scale();
            let receipt = BrushReceipt {
                id: st.brush_id((set, index)),
                name: tooth::bounded_label(&name),
                profile: tooth::bounded_label(&st.doc.profile_name()),
                stored_rgb: tooth::rgb(st.color).ok_or(Error::Controls)?,
                opacity_slider: sliders.opacity,
                pressure_slider: sliders.pressure,
                diameter,
            };
            let (key, own) = st.stamp_source(tooth::SIDE);
            (key, own, receipt)
        };
        BrushStamp::admitted(pictured_stamp(key, own), receipt)
    }
}

/// Held while a brush's sample stroke is drawn (see [`CanvasSession::brush_preview`]).
static PREVIEWS: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The physical adapter's description identifies compatible packed previews between runs, not
/// a live device's textures. Compare the exact device request here even on one adapter: raw
/// wgpu IDs may compare equal across independent instances.
fn preview_device_matches(st: &crate::State, gpu: &menrva_gpu::Gpu) -> bool {
    st.gpu.as_ref().is_some_and(|current| current.same_device(gpu))
}

/// A lost device never admits new rendering, disk admission or publication.
/// Only already committed immutable CPU pixels may be read back from memory
/// for an unchanged device owner (separately checked by the cache route).
fn preview_device_is_current(st: &crate::State, gpu: &menrva_gpu::Gpu) -> bool {
    !gpu.is_lost() && preview_device_matches(st, gpu)
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PreviewOwnerPoint {
    StudioAdmitted(u64),
    Waiting,
    PackedDecoded,
    DiskDecoded,
    Drawn,
    Committing,
}

#[cfg(test)]
type PreviewOwnerProbe = Box<dyn FnMut(PreviewOwnerPoint)>;

#[cfg(test)]
std::thread_local! {
    static PREVIEW_OWNER_PROBE: std::cell::RefCell<Option<PreviewOwnerProbe>> = const { std::cell::RefCell::new(None) };
}

#[cfg(test)]
fn preview_owner_point(point: PreviewOwnerPoint) {
    PREVIEW_OWNER_PROBE.with(|probe| {
        if let Some(probe) = probe.borrow_mut().as_mut() {
            probe(point);
        }
    });
}

/// Exact positive RGBA8 allocation size. The public preview request has
/// already been clamped before we reach this private native route.
fn preview_rgba_bytes(width: u32, height: u32) -> Option<usize> {
    if width == 0 || height == 0 {
        return None;
    }
    (width as usize).checked_mul(height as usize)?.checked_mul(4)
}

#[cfg(test)]
type PreviewFitProbe = Box<dyn FnMut(&[u8], usize, u32, u32)>;

#[cfg(test)]
std::thread_local! {
    static PREVIEW_FIT_PROBE: std::cell::RefCell<Option<PreviewFitProbe>> = const { std::cell::RefCell::new(None) };
}

/// A drawn or decoded sample already owns the exact native canvas bytes.
/// At its own size the established area filter covers exactly one source
/// pixel with weight one on both axes. Return that allocation instead of
/// building identity spans and summing/copying every premultiplied channel.
/// At all other sizes use the existing high-quality fitter unchanged.
fn fit_sample_pixels(rgba: Vec<u8>, width: u32, height: u32) -> Option<Vec<u8>> {
    let (cw, ch) = (preview::CANVAS.0 as u32, preview::CANVAS.1 as u32);
    if preview_rgba_bytes(cw, ch) != Some(rgba.len())
        || !(16..=2048).contains(&width)
        || !(16..=1024).contains(&height)
        || preview_rgba_bytes(width, height).is_none()
    {
        return None;
    }
    #[cfg(test)]
    PREVIEW_FIT_PROBE.with(|probe| {
        if let Some(probe) = probe.borrow_mut().as_mut() {
            probe(&rgba, rgba.capacity(), width, height);
        }
    });
    Some(if (width, height) == (cw, ch) { rgba } else { preview::fit(&rgba, width, height) })
}

/// Held by the brush studio's ask for its sample stroke while it waits for its turn and draws it
/// (see [`CanvasSession::studio_preview`]).
static STUDIO_PREVIEW_TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// A burst test can hold the actual serial drawing turn until every competing
/// request has incremented the real per-session admission counter.
#[cfg(test)]
pub(crate) fn studio_preview_turn_for_test() -> std::sync::MutexGuard<'static, ()> {
    STUDIO_PREVIEW_TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// Observe the actual admission number alongside the ordinary preview result
/// on this test's worker, without substituting its native renderer.
#[cfg(test)]
pub(crate) fn studio_preview_admission_for_test(
    session: &CanvasSession,
    width: u32,
    height: u32,
) -> (u64, Option<ThumbnailImage>) {
    let admitted = std::rc::Rc::new(std::cell::Cell::new(None));
    let receipt = admitted.clone();
    PREVIEW_OWNER_PROBE.with(|probe| {
        assert!(probe.borrow().is_none());
        *probe.borrow_mut() = Some(Box::new(move |point| {
            if let PreviewOwnerPoint::StudioAdmitted(ask) = point {
                assert!(receipt.replace(Some(ask)).is_none());
            }
        }));
    });
    let image = session.studio_preview(width, height);
    PREVIEW_OWNER_PROBE.with(|probe| *probe.borrow_mut() = None);
    (admitted.get().expect("actual Studio request admission"), image) // i18n: literal (test-only admission diagnostic)
}

/// Whether a sample stroke the GPU couldn't draw has been said in the log.
static PREVIEW_FAILURE_SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// What the canvas the sample strokes are drawn on may take of the GPU's memory, bytes, at its
/// most (its layers and stroke textures, its brushes' images, and the allocator's blocks for them:
/// a first set's strokes took 132 MB of a downlevel GPU's): with less than that and what the
/// system keeps free left, it isn't kept between strokes.
const PREVIEW_CANVAS_BYTES: u64 = 128 << 20;

/// Whether the sample strokes' canvas let go for want of memory has been said in the log.
static PREVIEW_SHORT_SAID: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// How long the canvas the sample strokes are drawn on is kept after the last is drawn: through a
/// set looked through, its rows asking for their strokes a few at a time as they come into sight,
/// and no longer. Kept until the system said it was short (which, from Android 14, it never says to
/// an app in front), a heavy set's left 130 MB and more of the GPU's memory held while the artwork
/// stayed open, and a phone of 4 GB closed the app as its Gouache and Oils opened.
const PREVIEW_CANVAS_KEPT: std::time::Duration = std::time::Duration::from_secs(2);

/// What each buffer the sample strokes' canvas grew for a stroke's work may keep of it for the
/// next, bytes (see `Canvas::let_go_of_work_past`): a light brush's stroke needs no more, and a wet
/// one's left eight lists of tiles of 8 MB.
const PREVIEW_WORK_KEPT: u64 = 1 << 20;

/// Milliseconds into the run (from the first time this is asked).
fn run_ms() -> u64 {
    static STARTED: std::sync::LazyLock<std::time::Instant> = std::sync::LazyLock::new(std::time::Instant::now);
    u64::try_from(STARTED.elapsed().as_millis()).unwrap_or(u64::MAX)
}

/// How often the thread waiting to let go of the sample strokes' canvas looks again while one is
/// waiting for its turn or being drawn.
const PREVIEW_PENDING_LOOK: std::time::Duration = std::time::Duration::from_millis(250);

/// A sample stroke asked for, from its wait for its turn to its end: the canvas the strokes are
/// drawn on stays while any is (another's stroke drawn first took seconds on a weak GPU), and
/// goes [`PREVIEW_CANVAS_KEPT`] after the last has ended (see [`watch_previews`]).
struct PreviewPending<'a>(&'a crate::Shared);

impl<'a> PreviewPending<'a> {
    fn new(shared: &'a crate::Shared) -> PreviewPending<'a> {
        shared.previews_pending.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        PreviewPending(shared)
    }
}

impl Drop for PreviewPending<'_> {
    fn drop(&mut self) {
        use std::sync::atomic::Ordering::SeqCst;
        self.0.preview_drawn_at.store(run_ms(), SeqCst);
        self.0.previews_drawn.fetch_add(1, SeqCst);
        self.0.previews_pending.fetch_sub(1, SeqCst);
    }
}

/// Lets go of the canvas the sample strokes are drawn on, kept for the next, once none has been
/// asked for or drawn for [`PREVIEW_CANVAS_KEPT`]: one thread a session waits for that, as long as
/// strokes are drawn now and then.
fn watch_previews(shared: &std::sync::Arc<crate::Shared>) {
    use std::sync::atomic::Ordering::SeqCst;
    // (counted before the thread is asked for: one ending as this comes sees it, below)
    shared.previews_drawn.fetch_add(1, SeqCst);
    if shared.previews_watched.swap(true, SeqCst) {
        return;
    }
    let weak = std::sync::Arc::downgrade(shared);
    let kept = u64::try_from(PREVIEW_CANVAS_KEPT.as_millis()).unwrap_or(u64::MAX);
    let watch = move || {
        loop {
            let Some(shared) = weak.upgrade() else { return };
            let seen = shared.previews_drawn.load(SeqCst);
            let due = shared.preview_drawn_at.load(SeqCst).saturating_add(kept);
            let now = run_ms();
            let wait = if shared.previews_pending.load(SeqCst) > 0 {
                Some(PREVIEW_PENDING_LOOK)
            } else {
                (now < due).then(|| std::time::Duration::from_millis(due - now))
            };
            if let Some(wait) = wait {
                drop(shared);
                std::thread::sleep(wait);
                continue;
            }
            // none asked for since, as the lock it is kept under says (one drawn holds it till
            // then, and is still asked for as it is kept)
            let canvas = {
                let mut st = shared.lock();
                let idle = shared.previews_drawn.load(SeqCst) == seen && shared.previews_pending.load(SeqCst) == 0;
                if !idle {
                    continue;
                }
                st.preview.take()
            };
            drop(canvas);
            shared.previews_watched.store(false, SeqCst);
            // one kept meanwhile, which found this still watching, is watched on here
            if shared.previews_drawn.load(SeqCst) == seen || shared.previews_watched.swap(true, SeqCst) {
                return;
            }
        }
    };
    let thread = std::thread::Builder::new().name("procraft-previews-kept".to_owned());
    if let Err(e) = thread.spawn(watch) {
        shared.previews_watched.store(false, SeqCst);
        log::warn!("the sample strokes' canvas is kept until the library closes: {e}");
    }
}

/// Draws the pictures `brushes` stand in with that are still to be drawn (each brush's shape and
/// grain, and its second's), on a thread of their own: a brush chosen is ready by its first stroke,
/// which otherwise waits for them (see [`pictures_to_draw`]). What a stroke or preview wants first
/// is drawn once, by whichever gets to it first.
pub(crate) fn warm_pictures<'a>(brushes: impl IntoIterator<Item = &'a menrva_engine::brush::Brush>) {
    let waiting = undrawn(brushes);
    if waiting.is_empty() {
        return;
    }
    let thread = std::thread::Builder::new().name("procraft-brush-pictures".to_owned());
    if let Err(e) = thread.spawn(move || draw_in_background(&waiting)) {
        log::warn!("drawing a brush's pictures ahead: {e}");
    }
}

/// Draws `pictures` side by side in the background: on [`background_threads`] at once at most.
fn draw_in_background(pictures: &[menrva_engine::brush::Pixels]) {
    menrva_engine::par::within_threads(background_threads(), || draw_side_by_side(pictures));
}

/// How many threads a chosen brush's pictures (and big pictures) are drawn on in the background at
/// once, at most: all the cores but two, left to the interface's thread and the render thread (one
/// at least). On all of them, each picture's rows shared out again over every core within the
/// pictures drawn side by side, a brush's first choice took every core, its frames and touches
/// waiting (#558).
pub(crate) fn background_threads() -> usize {
    menrva_engine::par::cores().saturating_sub(2).max(1)
}

/// `brush` (the library's brush, cloned for its sample stroke) made to draw its shape and grain
/// pictures not yet drawn as twins (see `Pixels::twin`), one for each of the library's own, kept
/// in `st` until the library closes. A sample stroke drew the library's own pictures, and every
/// brush held them for the rest of the run (60 MB once all the stock library's strokes were drawn,
/// the library closed or not); now they go as it closes. The strokes stay kept, so it opens again
/// drawing none; pictures drawn already (a tool's brush's) are drawn with as they are.
fn preview_twins(st: &mut crate::State, brush: &mut menrva_engine::brush::Brush) {
    use menrva_engine::brush::Pixels;
    let twins = &mut st.preview_pictures;
    each_source(brush, &mut |source| {
        if source.pixels.is_drawn() {
            return;
        }
        let twin = match twins.iter().position(|(own, _)| Pixels::same(own, &source.pixels)) {
            // (the most recently wanted last)
            Some(at) => {
                let pair = twins.remove(at);
                let twin = pair.1.clone();
                twins.push(pair);
                twin
            }
            None => {
                let Some(twin) = source.pixels.twin() else { return };
                twins.push((source.pixels.clone(), twin.clone()));
                twin
            }
        };
        source.pixels = twin;
    });
    // past the most, the least recently wanted let go (a brush drawn with them holds its own)
    let over = twins.len().saturating_sub(TWINS_KEPT);
    twins.drain(..over);
}

/// How many of the pictures sample strokes drew as twins are kept while the library is open (see
/// [`preview_twins`]), 64 KB each (16 MB): the stock library's pictures shared by brushes far
/// apart in it drawn once, and many screens of brushes brought in with pictures of their own.
/// Unbounded, thousands of brushes brought in each with pictures of their own held every one of
/// them once the library had been looked through (#415).
const TWINS_KEPT: usize = 256;

/// How many brushes after the one whose sample stroke is drawn have their pictures drawn ahead
/// (see [`CanvasSession::warm_after`]): a screen of rows.
const AHEAD: usize = 8;

/// Brush `at` of the library, just chosen, takes for its own the pictures its sample stroke drew
/// (see [`preview_twins`]): ready for its first stroke, as before they were let go.
fn adopt_preview_pictures(st: &mut crate::State, (set, index): (usize, usize)) {
    use menrva_engine::brush::Pixels;
    let twins = std::mem::take(&mut st.preview_pictures);
    if let Some(brush) = st.library.get_mut(set).and_then(|s| s.brushes.get_mut(index)) {
        each_source(brush, &mut |source| {
            if let Some((_, twin)) =
                twins.iter().find(|(own, twin)| twin.is_drawn() && Pixels::same(own, &source.pixels))
            {
                source.pixels = twin.clone();
            }
        });
    }
    st.preview_pictures = twins;
}

/// Each shape and grain picture of `brush` and of its second.
pub(crate) fn each_source(
    brush: &mut menrva_engine::brush::Brush,
    f: &mut impl FnMut(&mut menrva_engine::brush::Source),
) {
    for source in [&mut brush.shape.source, &mut brush.grain.source].into_iter().flatten() {
        f(source);
    }
    if let Some(second) = brush.secondary.as_deref_mut() {
        each_source(second, f);
    }
}

/// Draws `brush`'s pictures still to be drawn now, side by side (see [`warm_pictures`]).
pub(crate) fn draw_pictures(brush: &menrva_engine::brush::Brush) {
    draw_side_by_side(&undrawn([brush]));
}

/// `brush`'s pictures still to be drawn (its shape and grain, and its second's), to draw with
/// [`draw_these`] before the canvas is held: a stroke begun just after its brush was chosen drew
/// them under the canvas's lock, the frames held up meanwhile (35 to 140 ms for a dual brush's
/// four).
pub(crate) fn pictures_to_draw(brush: &menrva_engine::brush::Brush) -> Vec<menrva_engine::brush::Pixels> {
    undrawn([brush])
}

/// Draws `pictures` now, side by side (each once, whoever else draws it meanwhile).
pub(crate) fn draw_these(pictures: &[menrva_engine::brush::Pixels]) {
    if !pictures.is_empty() {
        draw_side_by_side(pictures);
    }
}

/// The pictures of `brushes` (each one's shape and grain, and its second's) still to be drawn.
fn undrawn<'a>(
    brushes: impl IntoIterator<Item = &'a menrva_engine::brush::Brush>,
) -> Vec<menrva_engine::brush::Pixels> {
    brushes
        .into_iter()
        .flat_map(|b| [Some(b), b.secondary.as_deref()])
        .flatten()
        .flat_map(|b| [&b.shape.source, &b.grain.source])
        .flatten()
        .filter(|s| !s.pixels.is_drawn())
        .map(|s| s.pixels.clone())
        .collect()
}

/// Draws `pictures` side by side, as many at once as there are cores and memory for (see
/// `menrva_engine::par`), one at a time where the system is short of memory (an old phone's, or
/// a 32-bit build's): each holds a few pictures' worth while it is drawn.
fn draw_side_by_side(pictures: &[menrva_engine::brush::Pixels]) {
    if pictures.len() <= 1 || crate::device::short_of_memory(PICTURES_AT_ONCE) {
        for p in pictures {
            drop(p.shared());
        }
        return;
    }
    menrva_engine::par::side_by_side_within(pictures, PICTURE_WORK, |p| drop(p.shared()));
}

/// About what a brush's picture holds while it is drawn (its pictures in floats, and the image it
/// is made from), bytes; and what drawing a few at once takes, which a system short of it draws
/// one at a time.
const PICTURE_WORK: usize = 16 << 20;
const PICTURES_AT_ONCE: u64 = 64 << 20;

impl crate::State {
    /// The number of the brush at `place`; 0, no brush's, if there is none there.
    pub(crate) fn brush_id(&self, (set, index): (usize, usize)) -> u64 {
        self.library.get(set).map_or(0, |entry| entry.brush_id(index))
    }

    /// The brush at `place` as the apps are told of it; none if there is none there.
    pub(crate) fn brush_info(&self, place: (usize, usize)) -> Option<BrushInfo> {
        Some(BrushInfo {
            id: self.brush_id(place),
            set: u32::try_from(place.0).ok()?,
            index: u32::try_from(place.1).ok()?,
            name: self.brush_display_name(place)?,
        })
    }

    pub(crate) fn brush_display_name(&self, (set, index): (usize, usize)) -> Option<String> {
        let entry = self.library.get(set)?;
        let brush = entry.brushes.get(index)?;
        Some(entry.brush_display_name(index, brush, &self.shipped))
    }

    /// The tools' brushes' pictures drawn ahead (see [`warm_pictures`]).
    pub(crate) fn warm_tools_brushes(&self) {
        use crate::ToolKind;
        warm_pictures([ToolKind::Paint, ToolKind::Smudge, ToolKind::Erase].map(|tool| self.brush(tool)));
    }
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct BrushInfo {
    pub set: u32,
    pub index: u32,
    pub name: String,
    /// The brush's number, which stays its own while the app runs: what the app asks to be done to
    /// it is asked by this (see `brush_numbers.rs`), never by its place, which another brush may
    /// have by then. 0 for a brush of a library not in use, as its card names it.
    #[uniffi(default = 0)]
    pub id: u64,
}

/// A brush in the Recent set: where it is in the library, and whether it is pinned there.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct RecentBrush {
    pub set: u32,
    pub index: u32,
    pub name: String,
    pub pinned: bool,
    /// The brush's number (see [`BrushInfo`]).
    #[uniffi(default = 0)]
    pub id: u64,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct BrushSetInfo {
    pub name: String,
    pub brushes: Vec<BrushInfo>,
    /// Which of the set icons it shows.
    pub icon: u32,
    /// The brush last chosen in it, if one has been.
    pub chosen: Option<u32>,
    /// The set's number, as a brush's (see [`BrushInfo`]).
    #[uniffi(default = 0)]
    pub id: u64,
}

/// How many of the library's sample strokes, each `width` x `height` at four bytes a pixel, the app
/// keeps as pictures on a device of `memory` bytes (its last drawn; a row showing one let go draws
/// it again from the stroke the core keeps packed): a 64th of the memory's worth, at least 48 (a
/// few screens of rows) and at most 400 (more than the stock library). Unbounded, every set looked
/// through held all of them, some 100 MB of pictures on a tablet of 2 or 3 GB.
#[uniffi::export]
pub fn brush_previews_kept(memory: u64, width: u32, height: u32) -> u32 {
    let each = u64::from(width.max(1)) * u64::from(height.max(1)) * 4;
    u32::try_from(memory / 64 / each).unwrap_or(u32::MAX).clamp(48, 400)
}

/// Where the brush library's two lists stood as it closed, in the interface's own measures: the
/// set it showed (-1 for the Recent set), and for the sets' column and the brushes' list each, the
/// first row in sight and how far the list was scrolled past that row's top.
#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct LibraryScroll {
    pub shown_set: i32,
    pub sets_first: u32,
    pub sets_offset: f32,
    pub brushes_first: u32,
    pub brushes_offset: f32,
}

/// How near a slider value pulls onto a notch, and how many notches a slider holds.
pub const NOTCH_NEAR: f32 = 0.04;
pub const NOTCH_MOST: usize = 4;

#[uniffi::export]
impl CanvasSession {
    pub fn brush_library(&self) -> Vec<BrushSetInfo> {
        let st = self.shared.lock();
        st.library
            .iter()
            .enumerate()
            .map(|(s, set)| BrushSetInfo {
                id: set.id,
                name: set.display_name(&st.shipped),
                icon: set.icon,
                chosen: st.set_choice(s).map(|i| i as u32),
                brushes: set
                    .brushes
                    .iter()
                    .enumerate()
                    .map(|(i, brush)| BrushInfo {
                        id: set.brush_id(i),
                        set: s as u32,
                        index: i as u32,
                        name: set.brush_display_name(i, brush, &st.shipped),
                    })
                    .collect(),
            })
            .collect()
    }

    /// The brush the current tool uses.
    pub fn current_brush(&self) -> BrushInfo {
        let st = self.shared.lock();
        let (set, index) = st.brush_ref(st.tool);
        let name = st
            .brush_display_name((set, index))
            .unwrap_or_else(|| crate::i18n::stock_brush_name(&st.brush(st.tool).name, false));
        BrushInfo { id: st.brush_id((set, index)), set: set as u32, index: index as u32, name }
    }

    /// The brush library closed with its lists as `scroll` says: they stand so again when it next
    /// opens on the same set of the same library (see [`CanvasSession::library_opens`]).
    pub fn library_closed(&self, scroll: LibraryScroll) {
        let mut st = self.shared.lock();
        let held = st.libraries.held().to_owned();
        let offset = |o: f32| if o.is_finite() { o.max(0.0) } else { 0.0 };
        let scroll = LibraryScroll {
            sets_offset: offset(scroll.sets_offset),
            brushes_offset: offset(scroll.brushes_offset),
            ..scroll
        };
        st.library_scroll = Some((held, scroll));
    }

    /// Where the brush library's lists stand as it opens showing set `shown_set` (-1: the Recent
    /// set): as they stood when it last closed, if it closed showing the same set of the library
    /// in use, as the reference brings back the panel it left; else none, and the shown set and
    /// the brush in use in it are scrolled into sight, as little as it takes (as the reference
    /// opens the first time).
    pub fn library_opens(&self, shown_set: i32) -> Option<LibraryScroll> {
        let st = self.shared.lock();
        let (library, scroll) = st.library_scroll.as_ref()?;
        (library == st.libraries.held() && scroll.shown_set == shown_set).then_some(*scroll)
    }

    /// The current tool's brush's own outline, for a brush cursor in its shape: loops of x, y
    /// pairs in brush diameters about its middle (y down, as on the screen), squashed across by
    /// its roundness and turned by its fixed rotation; none for the round tip (a circle).
    pub fn brush_outline(&self) -> Vec<Vec<f32>> {
        let (key, own) = self.shared.lock().outline_source();
        traced_outline(key, own)
    }

    /// What the brush cursor's fill shows while the pen hovers, if the current tool's brush's
    /// Hover fill says to fill it: the stamp as it would paint at the brush's estimated pressure
    /// (its Hover setting), how big (a share of the cursor's diameter) and how strong (a share of
    /// the opacity slider's). A brush whose size or opacity follows the pressure fills smaller or
    /// fainter there; one that follows neither, all of the cursor at the opacity painted with.
    pub fn hover_fill(&self) -> Option<HoverFill> {
        self.shared.lock().hover_fill_now()
    }

    /// The current tool's brush's stamp as it paints, `side` x `side` pixels of coverage (0..255):
    /// its shape image, or the round tip by its hardness, squashed across by its roundness and
    /// turned by its fixed rotation, filling the square as a stamp fills its diameter. For the
    /// size slider's preview.
    pub fn brush_stamp(&self, side: u32) -> Vec<u8> {
        let side = side.clamp(1, 1024) as usize;
        let (key, own) = self.shared.lock().stamp_source(side);
        pictured_stamp(key, own)
    }

    /// What the brush cursor shows for the current tool's brush, read without waiting on the
    /// canvas (a frame laying a stroke holds it, and a pen's moves then stalled behind it): none
    /// while a frame holds it, to be asked again at the next move. Its fill's stamp is pictured
    /// across the brush's diameter on the screen, up to `most` pixels. The shape's loops and the
    /// stamp come back only when they aren't the ones `have_shape` and `have_stamp` name.
    pub fn cursor_look(&self, most: u32, have_shape: u64, have_stamp: u64) -> Option<CursorLook> {
        let (diameter, outline, fill, (shape_key, shape_own), (stamp_key, stamp_own)) = {
            let st = self.shared.try_lock()?;
            let zoom = st.view.map_or(1.0, |v| v.zoom());
            if st.live_oil.is_some() || st.wet_settings.is_some() {
                let nominal = crate::live_oil::diameter(st.shown_sliders().size, st.brush_scale());
                let diameter = if st.wet_settings.is_some() { nominal.min(48.) * zoom } else { nominal * zoom };
                let key = 0x5043_4F49_4C4F_5554_u64;
                let shape = (key != have_shape).then(|| {
                    vec![
                        (0..=48)
                            .flat_map(|i| {
                                let a = i as f32 * std::f32::consts::TAU / 48.0;
                                [0.5 * a.cos(), 0.449 * a.sin()]
                            })
                            .collect::<Vec<f32>>(),
                    ]
                });
                return Some(CursorLook {
                    diameter,
                    outline: 1,
                    shape_key: key,
                    shape,
                    fill: None,
                    side: 0,
                    stamp_key: 0,
                    stamp: None,
                });
            }
            let diameter = st.brush(st.tool).diameter(st.shown_sliders().size) * st.brush_scale() * zoom;
            let diameter = if diameter.is_finite() { diameter.max(0.0) } else { 0.0 };
            let outline = st.brush(st.tool).setting("cursor_outline").round();
            let fill = st.hover_fill_now();
            let side = (diameter.round() as usize).clamp(2, (most as usize).clamp(2, 1024));
            (diameter, outline, fill, st.outline_source(), st.stamp_source(side))
        };
        let outline = if outline.is_finite() { outline.clamp(0.0, 2.0) as i32 } else { 1 };
        let named_shape = named(&shape_key);
        let shape = (named_shape != have_shape).then(|| traced_outline(shape_key, shape_own));
        let side = stamp_key.3 as u32;
        let named_stamp = if fill.is_some() { named(&stamp_key) } else { 0 };
        let stamp = (fill.is_some() && named_stamp != have_stamp).then(|| pictured_stamp(stamp_key, stamp_own));
        Some(CursorLook { diameter, outline, shape_key: named_shape, shape, fill, side, stamp_key: named_stamp, stamp })
    }

    /// The current tool's brush's control `key`, as the studio shows it.
    pub fn current_brush_setting(&self, key: String) -> f32 {
        let st = self.shared.lock();
        st.brush(st.tool).setting(&key)
    }

    /// The current tool's brush's saved sizes (`size`) or opacities: its slider's notches.
    pub fn slider_notches(&self, size: bool) -> Vec<f32> {
        let st = self.shared.lock();
        st.brush(st.tool).notches.list(notch_tool(st.tool), size).to_vec()
    }

    /// Saves `value` on the current tool's size or opacity slider (its brush keeps it); false if
    /// the slider is full or a notch is there already.
    pub fn add_slider_notch(&self, size: bool, value: f32) -> bool {
        let mut st = self.shared.lock();
        let tool = st.tool;
        st.brush_mut(tool).is_some_and(|b| b.notches.add(notch_tool(tool), size, value))
    }

    /// Takes away the notch `value` is on, on the current tool's size or opacity slider.
    pub fn remove_slider_notch(&self, size: bool, value: f32) -> bool {
        let mut st = self.shared.lock();
        let tool = st.tool;
        st.brush_mut(tool).is_some_and(|b| b.notches.remove(notch_tool(tool), size, value))
    }

    /// The notch `value` is on (within [`NOTCH_NEAR`]), of the size or opacity slider, if any: a
    /// slider dragged there is pulled onto it.
    pub fn slider_notch_at(&self, size: bool, value: f32) -> Option<f32> {
        self.slider_notches(size)
            .into_iter()
            .filter(|n| (n - value).abs() < NOTCH_NEAR)
            .min_by(|a, b| (a - value).abs().total_cmp(&(b - value).abs()))
    }

    /// Whether the slider's panel offers to save its value: not when it is on a notch or the
    /// slider holds [`NOTCH_MOST`] already.
    pub fn can_save_slider_notch(&self, size: bool) -> bool {
        let info = self.info();
        let value = if size { info.size } else { info.opacity };
        self.slider_notch_at(size, value).is_none() && self.slider_notches(size).len() < NOTCH_MOST
    }

    /// The slider panel's button: saves the slider's value as a notch, or takes away the notch it
    /// is on.
    pub fn toggle_slider_notch(&self, size: bool) {
        let info = self.info();
        let value = if size { info.size } else { info.opacity };
        match self.slider_notch_at(size, value) {
            Some(n) => self.remove_slider_notch(size, n),
            None => self.add_slider_notch(size, value),
        };
    }

    /// The colour (0xRRGGBB) the brush library shows its sample strokes in, if a plugin gives one by
    /// the current colour: for the brush in use (`chosen`, its row on the accent) or any other. None:
    /// as the app shows them (white, or black on the light interface's rows). The strokes stay
    /// white, so the library tints them with it as it draws them, and draws none again.
    pub fn brush_preview_colour(&self, chosen: bool) -> Option<u32> {
        let (hooks, colour) = {
            let st = self.shared.lock();
            (st.hooks.clone()?, st.color)
        };
        let byte = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u32;
        let [r, g, b] = colour.map(byte);
        hooks.brush_preview_colour((r << 16) | (g << 8) | b, chosen)
    }

    /// A sample stroke drawn with the brush, white on transparent, fitted into `width` × `height`
    /// pixels.
    pub fn brush_preview(&self, set: u32, index: u32, width: u32, height: u32) -> Option<ThumbnailImage> {
        let brush = self.library_brush_to_preview(|_| Some((set as usize, index as usize)))?;
        self.sample_stroke(brush, width, height, true, Some((set, index)))
    }

    /// Admit one visible row by its exact stable number, displayed location
    /// and source. No library enumeration or rasterization at admission.
    pub fn prepare_library_brush_preview(&self, row: BrushInfo) -> Option<std::sync::Arc<LibraryBrushPreviewReceipt>> {
        let st = self.shared.lock();
        let at = (row.set as usize, row.index as usize);
        if row.id == 0 || st.brush_id(at) != row.id {
            return None;
        }
        let (now, source) = preview_source(&st, at)?;
        (now == row).then(|| {
            std::sync::Arc::new(LibraryBrushPreviewReceipt {
                session: std::sync::Arc::downgrade(&self.shared),
                row,
                source,
            })
        })
    }

    /// A returned picture may still be in flight to the interface. Check the
    /// same row/source again before displaying it or keeping its bitmap.
    pub fn library_brush_preview_current(&self, receipt: std::sync::Arc<LibraryBrushPreviewReceipt>) -> bool {
        receipt.session.as_ptr() == std::sync::Arc::as_ptr(&self.shared) && receipt.matches(&self.shared.lock())
    }

    /// Draw the actual admitted brush at the requested full pixel dimensions.
    /// A moved, replaced or changed row gets no picture for this receipt.
    pub fn read_library_brush_preview(
        &self,
        receipt: std::sync::Arc<LibraryBrushPreviewReceipt>,
        width: u32,
        height: u32,
    ) -> Option<ThumbnailImage> {
        if receipt.session.as_ptr() != std::sync::Arc::as_ptr(&self.shared) {
            return None;
        }
        let at = receipt.place();
        let brush = self.library_brush_to_preview(|st| receipt.matches(st).then_some(at))?;
        let picture = self.sample_stroke(brush, width, height, true, Some((receipt.row.set, receipt.row.index)))?;
        self.library_brush_preview_current(receipt).then_some(picture)
    }

    /// What brush `index` of `set`'s row picture shows, as a number: its look (see
    /// `drawn_previews::look_key`), the picture it came with and its name (which the row writes
    /// over it). The same in every session of the run for a brush that shows the same, so the
    /// library's pictures stay from one artwork to the next for the brushes that still show so.
    /// None for one a plugin's engine draws (its picture is the plugins' of the moment) or a place
    /// the library doesn't have.
    pub fn brush_preview_look(&self, set: u32, index: u32) -> Option<u64> {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let brush = self.shared.lock().library.get(set as usize)?.brushes.get(index as usize)?.clone();
        if brush.engine.is_some() {
            return None;
        }
        let mut hash = DefaultHasher::new();
        (crate::drawn_previews::look_key(&brush), brush.thumbnail.as_deref(), &brush.name).hash(&mut hash);
        Some(hash.finish())
    }

    /// The sample stroke of the brush of number `id` for a file being written: the one the library
    /// drew, if it is kept, else drawn but not kept (a file of a whole library would push out every
    /// stroke the library keeps, as it has none of them yet, one by one).
    pub(crate) fn brush_preview_for_file(&self, id: u64, width: u32, height: u32) -> Option<ThumbnailImage> {
        let brush = self.library_brush_to_preview(|st| st.brush_place(id))?;
        self.sample_stroke(brush, width, height, false, None)
    }

    /// The sample stroke of the brush open in the studio (a dual brush's whole), as
    /// [`CanvasSession::brush_preview`] draws one, for the studio to show as its controls change.
    /// A slider being dragged asks again at every step: only the newest ask is drawn, and one still
    /// waiting for its turn when a newer comes gives up (none), so the strokes drawn never pile up
    /// behind the slider (on a slow GPU they took the frames' place, then its memory).
    pub fn studio_preview(&self, width: u32, height: u32) -> Option<ThumbnailImage> {
        self.studio_preview_with_cancel(width, height, None)
    }

    /// The same of the first or `second` part alone of the dual brush open in the studio, the
    /// newest ask for each part drawn as for the whole: asked for again as a slider rests, each was
    /// drawn, one after another, a weak GPU's seconds each, and the strokes asked for after waited
    /// behind them.
    pub fn studio_part_preview(&self, second: bool, width: u32, height: u32) -> Option<ThumbnailImage> {
        self.studio_part_preview_with_cancel(second, width, height, None)
    }

    /// Lets go of the canvas the brushes' sample strokes are drawn on, with all it holds (100 MB
    /// and more of the GPU's memory after a heavy set's): for when the brush library closes. The
    /// strokes drawn stay kept; the next one drawn makes another canvas. It goes by itself a
    /// moment after the last stroke drawn on it as well, and with the artwork's canvas. The shape
    /// and grain pictures drawn for the strokes go too (see `preview_twins`).
    pub fn let_go_of_previews(&self) {
        let (gone, (strokes, packed)) = {
            let mut st = self.shared.lock();
            ((st.preview.take(), std::mem::take(&mut st.preview_pictures)), st.drawn_previews.held())
        };
        // in the log, what the library held as it closed: a report of the app closed after the
        // library was scrolled a while says whether its strokes were what the memory went to (#526)
        let mb = |bytes: u64| bytes.div_ceil(1 << 20);
        let (textures, work) = gone.0.as_ref().map_or((0, 0), |(c, _, _)| (c.texture_bytes(), c.work_buffer_bytes()));
        let pictures = gone.1.iter().filter(|(_, twin)| twin.is_drawn()).count();
        log::info!(
            "the brush library let go of its strokes' canvas ({} MB of textures, {} MB of work on the GPU) and \
             {pictures} pictures drawn for them ({} MB); {strokes} strokes kept packed ({} MB)",
            mb(textures),
            mb(work),
            mb(pictures as u64 * 64 * 1024),
            mb(packed as u64)
        );
        // (64 KB a picture, let go of with the lock let go)
        drop(gone);
    }
}

impl CanvasSession {
    /// Native Studio owns this optional combined request. Retire it before
    /// either serialized drawing turn, without interrupting a sample that
    /// was already admitted to its independent native renderer.
    #[doc(hidden)]
    pub fn studio_preview_cancellable(
        &self,
        width: u32,
        height: u32,
        cancelled: &std::sync::atomic::AtomicBool,
    ) -> Option<ThumbnailImage> {
        self.studio_preview_with_cancel(width, height, Some(cancelled))
    }

    fn studio_preview_with_cancel(
        &self,
        width: u32,
        height: u32,
        cancelled: Option<&std::sync::atomic::AtomicBool>,
    ) -> Option<ThumbnailImage> {
        use std::sync::atomic::Ordering::SeqCst;
        let retired = || cancelled.is_some_and(|c| c.load(SeqCst));
        if retired() {
            return None;
        }
        let ask = self.shared.studio_previews.fetch_add(1, SeqCst).wrapping_add(1);
        #[cfg(test)]
        preview_owner_point(PreviewOwnerPoint::StudioAdmitted(ask));
        let _turn = STUDIO_PREVIEW_TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if retired() || self.shared.studio_previews.load(SeqCst) != ask {
            return None;
        }
        let brush = {
            let st = self.shared.lock();
            if retired() {
                return None;
            }
            let (set, index) = st.studio.as_ref()?.0;
            st.library.get(set)?.brushes.get(index)?.clone()
        };
        if retired() {
            return None;
        }
        let image = self.sample_stroke_with(brush, width, height, false, None, None, cancelled);
        if retired() { None } else { image }
    }

    /// Native Studio owners can retire one optional component request before its turn.
    /// A token belongs to just one job and is never reset. No already-admitted sample
    /// stroke is interrupted: its independent renderer may finish safely.
    #[doc(hidden)]
    pub fn studio_part_preview_cancellable(
        &self,
        second: bool,
        width: u32,
        height: u32,
        cancelled: &std::sync::atomic::AtomicBool,
    ) -> Option<ThumbnailImage> {
        self.studio_part_preview_with_cancel(second, width, height, Some(cancelled))
    }

    fn studio_part_preview_with_cancel(
        &self,
        second: bool,
        width: u32,
        height: u32,
        cancelled: Option<&std::sync::atomic::AtomicBool>,
    ) -> Option<ThumbnailImage> {
        use std::sync::atomic::Ordering::SeqCst;
        let retired = || cancelled.is_some_and(|c| c.load(SeqCst));
        if retired() {
            return None;
        }
        let (first_asks, second_asks) = &self.shared.studio_part_previews;
        let asks = if second { second_asks } else { first_asks };
        let ask = asks.fetch_add(1, SeqCst).wrapping_add(1);
        let _turn = STUDIO_PREVIEW_TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if retired() || asks.load(SeqCst) != ask {
            return None;
        }
        let brush = {
            let mut st = self.shared.lock();
            if retired() {
                return None;
            }
            st.studio_part(second)?
        };
        if retired() {
            return None;
        }
        let image = self.sample_stroke(brush, width, height, false, None);
        // Work admitted before cancellation can settle its own private preview canvas,
        // but a caller that has since left this owner gets none of its pixels.
        if retired() { None } else { image }
    }

    /// The current live source of a native library preview by stable brush number.
    #[doc(hidden)]
    pub fn brush_preview_owner(&self, id: u64) -> Option<(BrushInfo, BrushPreviewSource)> {
        let st = self.shared.lock();
        preview_source(&st, st.brush_place(id)?)
    }

    /// The source of a visible native row at its actual place, without enumerating the library.
    #[doc(hidden)]
    pub fn brush_preview_owner_at(&self, set: u32, index: u32) -> Option<(BrushInfo, BrushPreviewSource)> {
        let st = self.shared.lock();
        preview_source(&st, (set as usize, index as usize))
    }

    /// Draws the exact brush and source a native library request admitted. A moved brush keeps
    /// its number; a changed or deleted one has no result for this request. The consumer checks
    /// the returned receipt and its canvas owner again before publication.
    #[doc(hidden)]
    pub fn brush_preview_owned(
        &self,
        id: u64,
        expected: &BrushPreviewSource,
        width: u32,
        height: u32,
    ) -> Option<(BrushInfo, BrushPreviewSource, Option<ThumbnailImage>)> {
        let mut issued = None;
        let brush = self.library_brush_to_preview(|st| {
            let at = st.brush_place(id)?;
            let owner = preview_source(st, at)?;
            if &owner.1 != expected {
                return None;
            }
            issued = Some(owner);
            Some(at)
        })?;
        let (info, source) = issued?;
        let picture = self.sample_stroke(brush, width, height, true, Some((info.set, info.index)));
        Some((info, source, picture))
    }

    /// Brush `index` of `set`, to draw its sample stroke with (see [`preview_twins`]): as it is now,
    /// one open in the studio with its changes (the studio's Preview card follows them; the
    /// picture a brush came with is put back if the studio is cancelled, or closed with the brush
    /// looking as it did, see `keep_studio_thumbnail`).
    fn library_brush_to_preview(
        &self,
        place: impl FnOnce(&crate::State) -> Option<(usize, usize)>,
    ) -> Option<menrva_engine::brush::Brush> {
        let mut brush = {
            let mut st = self.shared.lock();
            let (set, index) = place(&st)?;
            let mut brush = st.library.get(set)?.brushes.get(index)?.clone();
            preview_twins(&mut st, &mut brush);
            brush
        };
        if brush.thumbnail.is_none() && brush.engine.is_none() {
            brush.thumbnail = crate::drawn_previews::stock_png(crate::drawn_previews::look_key(&brush)).map(Into::into);
        }
        Some(brush)
    }

    /// The stock brush's Quick Look PNG for the release archive.
    #[doc(hidden)]
    pub fn stock_quick_look_png(&self, set: u32, index: u32) -> Option<Vec<u8>> {
        let brush = self.library_brush_to_preview(|_| Some((set as usize, index as usize)))?;
        if let Some(png) = brush.thumbnail.as_deref().filter(|png| png.starts_with(b"\x89PNG")) {
            return Some(png.to_vec());
        }
        let (w, h) = (preview::CANVAS.0 as u32, preview::CANVAS.1 as u32);
        let shown = self.sample_stroke(brush, w, h, false, None)?;
        Some(crate::project::rgba_png(w, h, &shown.rgba))
    }

    /// What the canvas the sample strokes are drawn on holds, while it is kept: its textures, the
    /// buffers made for its strokes' work, and of those its lists of tiles, bytes. For tests.
    #[doc(hidden)]
    pub fn preview_canvas_bytes(&self) -> Option<[u64; 3]> {
        let st = self.shared.lock();
        let (canvas, _, _) = st.preview.as_ref()?;
        Some([canvas.texture_bytes(), canvas.work_buffer_bytes(), canvas.rule_list_bytes()])
    }
}

/// Where a tool's notches are kept on a brush.
pub(crate) fn notch_tool(tool: crate::ToolKind) -> usize {
    menrva_engine::brush::Notches::tool(tool == crate::ToolKind::Paint, tool == crate::ToolKind::Smudge)
}

/// A square grey picture `n` pixels a side averaged down to half that.
fn halved(pixels: &[u8], n: usize) -> Vec<u8> {
    let h = n / 2;
    let at = |x: usize, y: usize| u32::from(pixels.get(y * n + x).copied().unwrap_or(0));
    (0..h * h)
        .map(|i| {
            let (x, y) = (i % h * 2, i / h * 2);
            ((at(x, y) + at(x + 1, y) + at(x, y + 1) + at(x + 1, y + 1) + 2) / 4) as u8
        })
        .collect()
}

/// A square grey picture `n` pixels a side read between its pixels at (`u`, `v`) (pixel centres
/// on whole numbers), 0..1; nothing outside it.
fn bilinear(pixels: &[u8], n: usize, u: f32, v: f32) -> f32 {
    let at = |x: i64, y: i64| {
        if x < 0 || y < 0 || x >= n as i64 || y >= n as i64 {
            0.0
        } else {
            f32::from(pixels.get(y as usize * n + x as usize).copied().unwrap_or(0)) / 255.0
        }
    };
    let (x0, y0) = (u.floor(), v.floor());
    let (fx, fy) = (u - x0, v - y0);
    let (x0, y0) = (x0 as i64, y0 as i64);
    let top = at(x0, y0) * (1.0 - fx) + at(x0 + 1, y0) * fx;
    let bottom = at(x0, y0 + 1) * (1.0 - fx) + at(x0 + 1, y0 + 1) * fx;
    top * (1.0 - fy) + bottom * fy
}

/// The key a plugin knows a brush by (interface 11): where it is in the library, its set's place
/// (past 0) in the high half and its own in the low. It holds while the library stays as it is.
pub(crate) fn plugin_brush_key(set: u32, index: u32) -> i64 {
    ((i64::from(set) + 1) << 32) | i64::from(index)
}

/// Decodes the existing positional plugin key, without consulting or naming a library entry.
fn plugin_brush_place(key: i64) -> Option<(u32, u32)> {
    let set = u32::try_from((key >> 32) - 1).ok()?;
    let index = u32::try_from(key & 0xFFFF_FFFF).ok()?;
    Some((set, index))
}

impl CanvasSession {
    /// The brush plugin key `key` stands for (see [`plugin_brush_key`]), if one is there now.
    pub(crate) fn plugin_brush(&self, key: i64) -> Option<crate::PanelBrush> {
        let (set, index) = plugin_brush_place(key)?;
        let st = self.shared.lock();
        Some(crate::PanelBrush { set, index, name: st.brush_display_name((set as usize, index as usize))? })
    }

    /// The key of the brush at `at` of the Recent set (its pinned brushes first, then the latest
    /// painted with), 0 past its end.
    pub(crate) fn plugin_recent_brush(&self, at: usize) -> i64 {
        self.recent_brushes().get(at).map_or(0, |b| plugin_brush_key(b.set, b.index))
    }

    /// Chooses the brush at `set`, `index` for the current tool (the core's own: the apps choose one
    /// by its number, [`Self::select_brush_by_id`]).
    pub(crate) fn select_brush(&self, set: u32, index: u32) -> bool {
        self.choose_brush(|_| Some((set as usize, index as usize)))
    }

    /// Chooses the brush the current tool uses: the one where `place` says, if there is one.
    pub(crate) fn choose_brush(&self, place: impl FnOnce(&crate::State) -> Option<(usize, usize)>) -> bool {
        let mut st = self.shared.lock();
        let Some((set, index)) = place(&st) else { return false };
        if st.library.get(set).and_then(|s| s.brushes.get(index)).is_none() {
            return false;
        }
        // the set left keeps showing the brush it had, the new one this
        let before = st.brush_ref(st.tool);
        st.note_choice(before);
        match st.tool {
            crate::ToolKind::Paint => st.paint_brush = (set, index),
            crate::ToolKind::Erase => st.erase_brush = (set, index),
            crate::ToolKind::Smudge => st.smudge_brush = (set, index),
        }
        st.note_choice((set, index));
        // another brush: the log says which (one line a choice, none as its sliders move)
        if (set, index) != before {
            log::info!("{}", crate::log_notes::chosen_line(&crate::log_notes::BrushNote::of(&st, None)));
        }
        adopt_preview_pictures(&mut st, (set, index));
        warm_pictures([st.brush(st.tool)]);
        st.load_brush_pictures();
        // a brush a plugin's brush engine draws: its look made now, on a thread of its own, for its
        // first stroke
        if let Some(hooks) = st.hooks.clone() {
            crate::plugin_brushes::look_of(&hooks, st.brush(st.tool), false);
        }
        // version 2 plugins subscribed are told, once the canvas is let go
        let event = crate::plugin_host::PluginEvent::BrushChange;
        let told = st.v2_listener((set, index) != before, event).map(|hooks| {
            let name = st.library.get(set).and_then(|s| s.brushes.get(index)).map(|b| b.name.clone());
            (hooks, name, st.tool)
        });
        drop(st);
        if let Some((hooks, name, tool)) = told {
            hooks.post_v2(event, &serde_json::json!({ "name": name, "tool": crate::plugin_api::tool_name(tool) }));
        }
        true
    }

    /// The key of the brush the current tool uses.
    pub(crate) fn plugin_current_brush(&self) -> i64 {
        let st = self.shared.lock();
        let (set, index) = st.brush_ref(st.tool);
        u32::try_from(set).ok().zip(u32::try_from(index).ok()).map_or(0, |(s, i)| plugin_brush_key(s, i))
    }

    /// The brush plugin key `key` stands for chosen for the current tool, as a tap in the library
    /// chooses it; false if there is none there.
    pub(crate) fn plugin_choose_brush(&self, key: i64) -> bool {
        let Some((set, index)) = plugin_brush_place(key) else { return false };
        // The position is deliberately not a stable brush id. Check membership and make the
        // choice together, in choose_brush, without a separate display-name read of the shelf.
        self.select_brush(set, index)
    }

    /// The colour at `at` of the colour history (0 the latest), 0xRRGGBB; none past its end.
    pub(crate) fn plugin_recent_colour(&self, at: usize) -> Option<u32> {
        self.plugin_recent_colours().get(at).copied()
    }

    /// The colour history's colours (the latest first), each 0xRRGGBB; none without a history.
    pub(crate) fn plugin_recent_colours(&self) -> Vec<u32> {
        let history = self.shared.lock().colour_history.clone();
        history.map(|h| h.colours().iter().map(|c| c & 0xFF_FFFF).collect()).unwrap_or_default()
    }

    /// `brush`'s sample stroke (see [`CanvasSession::brush_preview`]).
    /// `style` reads `brush`'s grain and shape from its file's images at their own size, as a
    /// stroke does (they are read out first: nothing is drawn under the lock).
    fn use_full_sources(
        &self,
        gpu: &menrva_gpu::Gpu,
        canvas: &mut Canvas,
        style: &mut StrokeStyle,
        brush: &menrva_engine::brush::Brush,
    ) {
        if let Some(full) = brush.grain_file_now().and_then(|f| f.full.as_ref()) {
            let pixels = self.shared.lock().grain_store.pixels(full);
            if let Some(pixels) = pixels {
                canvas.use_full_grain(gpu, style, full.id, full.side, &pixels);
            }
        }
        if let Some(full) = brush.shape_file_now().map(|f| &f.full) {
            let pixels = self.shared.lock().grain_store.pixels(full);
            if let Some(pixels) = pixels {
                canvas.use_full_shape(gpu, style, full.id, full.side, &pixels);
            }
        }
    }

    pub(crate) fn drawn_preview(
        &self,
        brush: menrva_engine::brush::Brush,
        width: u32,
        height: u32,
    ) -> Option<ThumbnailImage> {
        self.sample_stroke(brush, width, height, true, None)
    }

    /// `brush`'s sample stroke (see [`CanvasSession::brush_preview`]): the one drawn already from
    /// a brush looking as it does, if it is kept, else drawn now, and kept if `keep` says (the
    /// library's are; the studio's, a new one at every step of a slider, aren't). Drawn for the
    /// library's brush at `at`, the pictures of the brushes after it are drawn meanwhile (see
    /// [`CanvasSession::warm_after`]).
    fn sample_stroke(
        &self,
        brush: menrva_engine::brush::Brush,
        width: u32,
        height: u32,
        keep: bool,
        at: Option<(u32, u32)>,
    ) -> Option<ThumbnailImage> {
        self.sample_stroke_with(brush, width, height, keep, at, None, None)
    }

    /// Compare the studio's opened and current ordinary native brush on one
    /// deterministic synthetic input. The actual brushes and artwork remain untouched.
    /// A global try-lock bounds reports even if an interface is dismissed.
    pub fn studio_stroke_lab(
        &self,
        scenario: crate::stroke_lab::Scenario,
        diameter: u8,
    ) -> Result<crate::stroke_lab::Report, crate::stroke_lab::Error> {
        use crate::stroke_lab::{self, Error, Report};
        static LAB: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _job = LAB.try_lock().map_err(|_| Error::Busy)?;
        let (name, original, current) = {
            let st = self.shared.lock();
            let (at, original) = st.studio.as_ref().ok_or(Error::NoStudio)?;
            let current = st.library.get(at.0).and_then(|set| set.brushes.get(at.1)).ok_or(Error::NoStudio)?;
            if st.brush_id(*at) == 0
                || st.studio_second
                || !stroke_lab::admitted(original)
                || !stroke_lab::admitted(current)
                || st.live_oil.is_some()
                || st.wet_settings.is_some()
            {
                return Err(Error::Unsupported);
            }
            if st.gpu.is_none() {
                return Err(Error::PreviewUnavailable);
            }
            (
                st.brush_display_name(*at).unwrap_or_else(|| current.name.clone()),
                original.as_ref().clone(),
                current.clone(),
            )
        };
        let a = stroke_lab::trace(original.clone(), scenario, diameter, stroke_lab::SEED)?;
        let b = stroke_lab::trace(current.clone(), scenario, diameter, stroke_lab::SEED)?;
        let same_final_stamps = a.stamps == b.stamps;
        let (w, h) = stroke_lab::PREVIEW_SIZE;
        let first = self
            .sample_stroke_with(original, w, h, false, None, Some(&a.stamps), None)
            .ok_or(Error::PreviewUnavailable)?;
        let second = self
            .sample_stroke_with(current, w, h, false, None, Some(&b.stamps), None)
            .ok_or(Error::PreviewUnavailable)?;
        Ok(Report {
            name,
            scenario,
            diameter,
            seed: stroke_lab::SEED,
            same_final_stamps,
            original: a.complete(first),
            current: b.complete(second),
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn sample_stroke_with(
        &self,
        brush: menrva_engine::brush::Brush,
        width: u32,
        height: u32,
        keep: bool,
        at: Option<(u32, u32)>,
        scripted: Option<&[Stamp]>,
        cancelled: Option<&std::sync::atomic::AtomicBool>,
    ) -> Option<ThumbnailImage> {
        use crate::drawn_previews::{disk_key, keep_on_disk_soon, look_key, packed, read_on_disk, unpacked};
        use std::sync::{Arc, atomic::Ordering::SeqCst};

        let retired = || cancelled.is_some_and(|c| c.load(SeqCst));
        if retired() {
            return None;
        }
        let (w, h) = (width.clamp(16, 2048), height.clamp(16, 1024));
        let (cw, ch) = (preview::CANVAS.0 as u32, preview::CANVAS.1 as u32);
        if scripted.is_none()
            && let Some((tw, th, rgba)) = brush.thumbnail.as_deref().and_then(crate::brush_files::own_thumbnail_pixels)
        {
            let rgba = if (tw, th) == (w, h) { rgba } else { preview::fit_image(&rgba, (tw, th), w, h) };
            return Some(ThumbnailImage { width: w, height: h, rgba });
        }
        // a brush a plugin's brush engine draws, while that is on, is drawn by it; the brushes'
        // folder keeps the strokes drawn between runs, and the GPU draws them
        let (hooks, brushes, gpu) = {
            let st = self.shared.lock();
            if retired() {
                return None;
            }
            let hooks = st
                .hooks
                .clone()
                .filter(|h| scripted.is_none() && brush.engine.as_ref().is_some_and(|e| h.engine(&e.engine).is_some()));
            (hooks, st.brushes_dir.clone(), st.gpu.clone()?)
        };
        let look = look_key(&brush);
        // Keep plugin previews for the current plugin state. That state only identifies this run.
        let key = hooks.as_ref().map_or(look, |hooks| {
            use std::hash::{DefaultHasher, Hash, Hasher};
            let mut hash = DefaultHasher::new();
            (look, Arc::as_ptr(hooks), hooks.generation()).hash(&mut hash);
            hash.finish()
        });
        // The same renderer namespace for memory and disk. Recovery can retain packed CPU
        // pictures from a previous adapter; only the current adapter/driver may find its own.
        // A newly made device on that same adapter may still read valid packed bytes, as a
        // restart does. Scripted comparison strokes have no cache key.
        let renderer_key = scripted.is_none().then(|| disk_key(key, &gpu));
        let kept_stroke = || {
            if retired() {
                return None;
            }
            let key = renderer_key?;
            let png = {
                let mut st = self.shared.lock();
                // The PNG was already accepted and committed with an exact
                // renderer key. Displaying these CPU bytes requires no live GPU.
                if !preview_device_matches(&st, &gpu) {
                    return None;
                }
                st.drawn_previews.find(key)?
            };
            let rgba = unpacked(cw, ch, &png)?;
            let shown = ThumbnailImage { width: w, height: h, rgba: fit_sample_pixels(rgba, w, h)? };
            #[cfg(test)]
            preview_owner_point(PreviewOwnerPoint::PackedDecoded);
            let st = self.shared.lock();
            (!retired() && preview_device_matches(&st, &gpu)).then_some(shown)
        };
        if let Some(kept) = kept_stroke() {
            return Some(kept);
        }
        if retired() || !preview_device_is_current(&self.shared.lock(), &gpu) {
            return None;
        }
        // drawn in an earlier run (or by another session) on this GPU: kept on disk, and from now
        // on in memory too (one that can't be unpacked is drawn again)
        let on_disk = brushes.filter(|_| hooks.is_none()).zip(renderer_key);
        if let Some((dir, disk)) = &on_disk
            && let Some(read) = read_on_disk(dir, *disk)
        {
            match unpacked(cw, ch, read.bytes()).and_then(|rgba| fit_sample_pixels(rgba, w, h)) {
                Some(rgba) => {
                    let shown = ThumbnailImage { width: w, height: h, rgba };
                    #[cfg(test)]
                    preview_owner_point(PreviewOwnerPoint::DiskDecoded);
                    let mut st = self.shared.lock();
                    if !preview_device_is_current(&st, &gpu) {
                        return None;
                    }
                    st.drawn_previews.from_disk += 1;
                    if keep {
                        st.drawn_previews.keep(*disk, read.into_png());
                    }
                    return Some(shown);
                }
                None => {
                    if !preview_device_is_current(&self.shared.lock(), &gpu) {
                        return None;
                    }
                    read.forget();
                }
            }
        }
        // one at a time, on the canvas kept for them: drawn side by side, each took a canvas of its
        // own, its shape and grain arrays made again with it (a library's card asks for a dozen
        // strokes at once); the canvas staying while it waits
        if retired() {
            return None;
        }
        let _pending = PreviewPending::new(&self.shared);
        #[cfg(test)]
        preview_owner_point(PreviewOwnerPoint::Waiting);
        let _drawing = PREVIEWS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        if retired() {
            return None;
        }
        // (drawn meanwhile, by an ask for it made before this one)
        if let Some(kept) = kept_stroke() {
            return Some(kept);
        }
        // The GPU used for the disk key owns the entire request. A recovery while it waited
        // cannot substitute its new device or take that new device's preview canvas.
        let kept = {
            let mut st = self.shared.lock();
            // This is actual new renderer admission. A cancelled waiter
            // cannot claim a miss or take the reusable preview canvas.
            if retired() || !preview_device_is_current(&st, &gpu) {
                return None;
            }
            if scripted.is_none() {
                st.drawn_previews.missed += 1;
            }
            st.preview.take()
        }
        .and_then(|(canvas, doc, owner)| gpu.owns_device(&owner).then_some((canvas, doc)));
        // A preview canvas left from an earlier device is dropped outside the state lock,
        // never drawn with a different device's queue (including a new offscreen device).
        if let Some(at) = at {
            self.warm_after(at, on_disk.as_ref().map(|(dir, _)| dir.as_path()), &gpu);
        }
        if !preview_device_is_current(&self.shared.lock(), &gpu) {
            return None;
        }
        // a device short of memory (an old tablet's, the canvas open) lets go of what draws them
        // after each, rather than hold it while the library is looked through and be closed by
        // the system; each stroke still comes out (one at a time, as ever)
        let short = crate::device::short_of_memory(PREVIEW_CANVAS_BYTES);
        if short && !PREVIEW_SHORT_SAID.swap(true, std::sync::atomic::Ordering::Relaxed) {
            log::info!(
                "the brushes' sample strokes are drawn on a canvas let go after each: the device is short of memory"
            );
        }
        // drawn on a canvas of the sample stroke's own, then fitted into the preview; what the GPU
        // couldn't do (no memory for it, the device lost meanwhile) costs this preview, never the
        // app: none is shown, the canvas goes, and the first such is said
        // Keep the sample's readback buffers with its canvas, including when memory is
        // short and the canvas goes after every stroke. The artwork keeps its own buffers.
        let gpu = gpu.for_brush_preview(kept.as_ref().map(|(canvas, _)| canvas.as_ref()));
        let drawn = gpu.checked(|| {
            let (mut canvas, mut doc) = match kept {
                Some(kept) => kept,
                None => {
                    let mut doc = Document::new(cw, ch);
                    doc.background_visible = false;
                    let mut canvas = Box::new(Canvas::new(&gpu, &doc).ok()?);
                    // drawn beside the window's frames: its work goes to the GPU a short piece at
                    // a time, each waited for (a weak GPU took seconds over a wet brush's stroke,
                    // and the frame that queued behind it held the canvas all that while)
                    canvas.pace(true);
                    (canvas, doc)
                }
            };
            let rgba = if scripted.is_some() {
                self.draw_preview_with(&brush, None, &gpu, &mut canvas, &mut doc, scripted)
            } else {
                self.draw_preview(&brush, hooks.as_ref(), &gpu, &mut canvas, &mut doc)
            };
            let whole = !canvas.take_work_left_out();
            Some((rgba, whole, canvas, doc))
        });
        let failed = |why: &str| {
            if !PREVIEW_FAILURE_SAID.swap(true, std::sync::atomic::Ordering::Relaxed) {
                log::error!("a brush's sample stroke couldn't be drawn: {why}");
            }
            None
        };
        let (rgba, whole, mut canvas, doc) = match drawn {
            Ok(drawn) => drawn?,
            Err(e) => return failed(&e.to_string()),
        };
        #[cfg(test)]
        preview_owner_point(PreviewOwnerPoint::Drawn);
        if !preview_device_is_current(&self.shared.lock(), &gpu) {
            return None;
        }
        // kept for the next (one drawn meanwhile elsewhere already is), unless memory is short or
        // the artwork's canvas has gone meanwhile; with no more of what its work grew to than a
        // light stroke wants, none of this brush's own images at their size (the next is another
        // brush's, with its own), and only for a moment after the last
        if !short {
            canvas.let_go_of_work_past(&gpu, PREVIEW_WORK_KEPT);
            canvas.let_go_of_full_images();
            let kept = {
                let mut st = self.shared.lock();
                let open = !st.closed && preview_device_is_current(&st, &gpu);
                if open {
                    st.preview.get_or_insert((canvas, doc, gpu.device_owner()));
                }
                open
            };
            if kept {
                watch_previews(&self.shared);
            }
        }
        if !whole {
            return failed("part of it was left out");
        }
        let mut rgba = rgba?;
        // Check the actual readback before packing, which could otherwise
        // discard trailing incomplete channels in its white-stroke path.
        if preview_rgba_bytes(cw, ch) != Some(rgba.len()) {
            return failed("unexpected sample canvas pixel length"); // i18n: literal (internal renderer diagnostic)
        }
        // kept, it shows as it will when taken again (a white stroke as its coverage): in memory,
        // and on disk for the next run; kept before the next is drawn, so an ask for it that waited
        // its turn finds it rather than drawing it again (the GPU can lay the same work a level
        // apart here and there when other programs work it hard: one brush, two strokes)
        let png = if keep && renderer_key.is_some() {
            let (png, shown) = packed(cw, ch, rgba);
            rgba = shown;
            png
        } else {
            None
        };
        let shown = ThumbnailImage { width: w, height: h, rgba: fit_sample_pixels(rgba, w, h)? };
        #[cfg(test)]
        preview_owner_point(PreviewOwnerPoint::Committing);
        {
            let mut st = self.shared.lock();
            // A completed readback or encoding does not give the old device publication rights
            // in a recovered session; this includes unkept and scripted previews' returned bytes.
            if !preview_device_is_current(&st, &gpu) {
                return None;
            }
            if let (Some(key), Some(png)) = (renderer_key, &png) {
                st.drawn_previews.keep(key, Arc::clone(png));
            }
        }
        // The exact successful publication above owns these bytes, captured directory and
        // originating renderer key; the asynchronous disk write never re-reads the new device.
        if let (Some((dir, disk)), Some(png)) = (&on_disk, png) {
            keep_on_disk_soon(dir, *disk, png);
        }
        drop(_drawing);
        Some(shown)
    }

    /// The pictures of the brushes after `at` in its set ([`AHEAD`] of them) whose strokes aren't
    /// kept (in memory, or on disk in the brushes' folder `brushes`) drawn ahead, one after another
    /// on a thread of their own, as twins (see [`preview_twins`]): the library's rows ask for their
    /// strokes one after another, and each waited for its pictures (a quarter of the first
    /// strokes' time) after the one before it was drawn. One such thread at a time.
    fn warm_after(&self, (set, index): (u32, u32), brushes: Option<&std::path::Path>, gpu: &menrva_gpu::Gpu) {
        use std::sync::atomic::Ordering::SeqCst;
        static WARMING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if WARMING.swap(true, SeqCst) {
            return;
        }
        let next: Vec<menrva_engine::brush::Brush> = {
            let st = self.shared.lock();
            if !preview_device_is_current(&st, gpu) {
                WARMING.store(false, SeqCst);
                return;
            }
            st.library.get(set as usize).map_or_else(Vec::new, |s| {
                s.brushes.iter().skip(index as usize + 1).take(AHEAD).filter(|b| b.engine.is_none()).cloned().collect()
            })
        };
        // (their looks told without the lock: a few brushes take a millisecond)
        let looks: Vec<(u64, u64)> = next
            .iter()
            .map(|brush| {
                let look = crate::drawn_previews::look_key(brush);
                (look, crate::drawn_previews::disk_key(look, gpu))
            })
            .collect();
        let waiting: Vec<bool> = looks
            .iter()
            .map(|&(_, key)| !brushes.is_some_and(|dir| crate::drawn_previews::is_on_disk(dir, key)))
            .collect();
        let pictures = {
            let mut st = self.shared.lock();
            if !preview_device_is_current(&st, gpu) {
                WARMING.store(false, SeqCst);
                return;
            }
            let mut pictures = Vec::new();
            for ((mut brush, (look, key)), waiting) in next.into_iter().zip(looks).zip(waiting) {
                let shows_own = brush.thumbnail.as_deref().and_then(crate::brush_files::own_thumbnail_pixels).is_some();
                if !waiting || shows_own || st.drawn_previews.holds(key) || crate::drawn_previews::has_stock_png(look) {
                    continue;
                }
                preview_twins(&mut st, &mut brush);
                pictures.extend(undrawn([&brush]));
            }
            pictures
        };
        if pictures.is_empty() {
            WARMING.store(false, SeqCst);
            return;
        }
        // one at a time: beside the stroke being drawn, a few drawn side by side held more of the
        // heap at once than a library's first set may (the GPU's drawing is what they hide behind)
        let warm = move || {
            for p in &pictures {
                drop(p.shared());
            }
            WARMING.store(false, SeqCst);
        };
        if let Err(e) = std::thread::Builder::new().name("procraft-previews-ahead".to_owned()).spawn(warm) {
            WARMING.store(false, SeqCst);
            log::warn!("the next brushes' pictures aren't drawn ahead: {e}");
        }
    }

    /// `brush`'s sample stroke drawn on `canvas` (its layer wiped first), white: the canvas's pixels
    /// (by the brush engine that made it, while that is on and `hooks` has it).
    fn draw_preview(
        &self,
        brush: &menrva_engine::brush::Brush,
        hooks: Option<&std::sync::Arc<crate::hooks::Hooks>>,
        gpu: &menrva_gpu::Gpu,
        canvas: &mut Canvas,
        doc: &mut Document,
    ) -> Option<Vec<u8>> {
        self.draw_preview_with(brush, hooks, gpu, canvas, doc, None)
    }

    fn draw_preview_with(
        &self,
        brush: &menrva_engine::brush::Brush,
        hooks: Option<&std::sync::Arc<crate::hooks::Hooks>>,
        gpu: &menrva_gpu::Gpu,
        canvas: &mut Canvas,
        doc: &mut Document,
        scripted: Option<&[Stamp]>,
    ) -> Option<Vec<u8>> {
        if scripted.is_some() && !crate::stroke_lab::admitted(brush) {
            return None;
        }
        let (cw, ch) = (preview::CANVAS.0 as u32, preview::CANVAS.1 as u32);
        let layer = doc.current();
        canvas.wipe_layer(layer);
        if let Some(hooks) = hooks
            && let Some(drawn) = self.engine_preview(hooks, brush, gpu, canvas, doc)
        {
            return Some(drawn);
        }
        let mut style = StrokeStyle::for_brush(brush, StrokeTool::Paint, [1.0, 1.0, 1.0], 1.0, false);
        // it mixes wet only where the brush's preview says to
        if brush.setting("preview_wet_mix") < 0.5 {
            style = style.dry();
        }
        style.preview = true;
        // its wet edges pooling as on the canvas, where the pad shows them only as a firmer rim
        style.sample = true;
        draw_pictures(brush);
        canvas.use_sources(gpu, &mut style, brush);
        self.use_full_sources(gpu, canvas, &mut style, brush);
        // a dual brush's second, drawn along the same sample stroke at its size beside the first's
        let stamp_only = scripted.is_none() && brush.setting("preview_stamp") >= 0.5;
        let second = brush.secondary.as_deref().filter(|_| !stamp_only && style.takes_second()).and_then(|second| {
            let second = second.clone().as_second();
            let mut second_style =
                StrokeStyle::for_brush(&second, StrokeTool::Paint, [1.0, 1.0, 1.0], 1.0, false).as_second();
            second_style.preview = true;
            second_style.sample = true;
            canvas.use_sources(gpu, &mut second_style, &second);
            self.use_full_sources(gpu, canvas, &mut second_style, &second);
            let mode = brush.setting("dual_blend").round().max(0.0) as u32;
            let classic = brush.setting("classic_combine") >= 0.5;
            (!second_style.in_place()).then(|| {
                let threshold = second_style.alpha_threshold;
                let dual = menrva_gpu::SecondStroke { style: second_style, mode, threshold, classic };
                let diameter = preview::second_diameter(brush, &second);
                (second, dual, diameter)
            })
        });
        match &second {
            Some((_, dual, across)) => {
                canvas.begin_dual_stroke(layer, style, *dual);
                canvas.second_across(*across);
            }
            None => canvas.begin_stroke(layer, style),
        }
        if let Some(stamps) = scripted {
            // The finalized native trace is exactly the stamp list given to the
            // existing GPU preview renderer, not mock geometry or a stock thumbnail.
            canvas.add_stamps(stamps);
        } else if stamp_only {
            // the brush's stamp on its own in the middle, its preview size of the way from its
            // least size to its most (a big one reaching past the preview, as there)
            let (most, share) = (brush.biggest(), brush.setting("preview_size").clamp(0.0, 1.0));
            let least = brush.min_size.clamp(0.0, most);
            let side = (least + (most - least) * share).max(1.0);
            canvas.add_stamps(&[Stamp::round(Vec2::new(cw as f32 / 2.0, ch as f32 / 2.0), side / 2.0, 1.0)]);
        } else {
            let samples = preview::samples(brush);
            // drawn as the pad draws: the tilt acting only if the brush previews it, the lean moving
            // no stamps; by a pen that tells its pressure and how it is turned (a brush turned as
            // the pen is held turns its stamps so, not with the stroke) but not how far it leans,
            // so no lean shades or sizes the stamps and the tilt switches are out of the way; its
            // pressure taken as it comes, as its path is (no streamline holds either back)
            let tilts = brush.setting("preview_tilt") >= 0.5;
            let pen = InputSettings { tilt_known: false, ..InputSettings::default() };
            let sample_stroke = |part: menrva_engine::brush::Brush, diameter: f32| {
                let part = menrva_engine::brush::Brush { pressure_smoothing: 0.0, ..part };
                StrokeBuilder::new(part, diameter, Pointer::Stylus).with_input(pen.clone()).steady().on_pad(tilts)
            };
            if let Some((second, _, diameter)) = second {
                let mut stroke = sample_stroke(second, diameter);
                canvas.add_second_stamps(&stroke.add(&samples));
                canvas.replace_second_stamps(&stroke.finish());
            }
            let mut stroke = sample_stroke(brush.clone(), preview::diameter(brush));
            // (its first stamps as they turned to the way it goes, so its end lays only the rest)
            let added = stroke.add(&samples);
            canvas.add_stamps(&if stroke.take_turned() { stroke.placed_stamps() } else { added });
            canvas.replace_stamps(&stroke.finish());
        }
        canvas.end_stroke();
        canvas.render(gpu, doc, None);
        canvas.forget_history();
        canvas.read_composite(gpu).ok()
    }

    /// `brush`'s sample stroke drawn by the brush engine that made it, white, at its preview size,
    /// on the preview's canvas (its layer wiped): the canvas's pixels; none if the engine doesn't
    /// draw it.
    fn engine_preview(
        &self,
        hooks: &std::sync::Arc<crate::hooks::Hooks>,
        brush: &menrva_engine::brush::Brush,
        gpu: &menrva_gpu::Gpu,
        canvas: &mut Canvas,
        doc: &mut Document,
    ) -> Option<Vec<u8>> {
        let diameter = preview::diameter(brush);
        let curve = menrva_engine::brush::SIZE_CURVE;
        let start = brush.diameter(brush.setting("preview_size").clamp(0.0, 1.0).powf(1.0 / curve));
        let starting = crate::plugin_brushes::Starting {
            colour: [1.0; 3],
            secondary: [0.0; 3],
            diameter,
            start_diameter: start,
            opacity: 1.0,
            tool: 0,
            pointer: 1,
            seed: PREVIEW_SEED,
            under_at: None,
            turn: 0.0,
            seen_at: None,
        };
        // (drawn off the interface's threads, it waits for the look being made, showing none
        // meanwhile)
        let o = crate::plugin_brushes::engine_stroke(
            hooks,
            brush,
            StrokeTool::Paint,
            starting,
            (false, true),
            canvas,
            gpu,
            true,
        )?;
        let layer = doc.current();
        match o.second {
            Some(second) => canvas.begin_dual_stroke(layer, o.style, second),
            None => canvas.begin_stroke(layer, o.style),
        }
        let samples = preview::samples(brush);
        let make =
            |half| StrokeBuilder::new(brush.clone(), diameter, Pointer::Stylus).steady().with_engine(Box::new(half));
        let mut first = make(o.first);
        if o.second.is_some() {
            let mut second = make(o.second_half);
            canvas.add_second_stamps(&second.add(&samples));
            canvas.replace_second_stamps(&second.finish());
        }
        canvas.add_stamps(&first.add(&samples));
        canvas.replace_stamps(&first.finish());
        canvas.end_stroke();
        canvas.render(gpu, doc, None);
        canvas.forget_history();
        canvas.read_composite(gpu).ok()
    }
}

/// What an engine's preview strokes are seeded with: the same each time.
const PREVIEW_SEED: u32 = 0x5eed_7e57;

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use menrva_engine::brush::Brush;

    use crate::CanvasSession;

    #[test]
    fn native_plugin_brush_positional_key_decoder_matches_former_signed_coordinates() {
        let former = |key: i64| Some((u32::try_from((key >> 32) - 1).ok()?, u32::try_from(key & 0xFFFF_FFFF).ok()?));
        for high in [0u32, 1, 2, 3, 0x7FFF_FFFE, 0x7FFF_FFFF, 0x8000_0000, 0x8000_0001, u32::MAX] {
            for low in [0u32, 1, 2, 31, 65535, 0x7FFF_FFFF, 0x8000_0000, u32::MAX] {
                let key = (u64::from(high) << 32 | u64::from(low)) as i64;
                assert_eq!(super::plugin_brush_place(key), former(key));
                if (1..=0x7FFF_FFFF).contains(&high) {
                    assert_eq!(super::plugin_brush_place(key), Some((high - 1, low)));
                    assert_eq!(super::plugin_brush_key(high - 1, low), key);
                } else {
                    assert_eq!(super::plugin_brush_place(key), None);
                }
            }
        }
        let mut value = 0xDEAD_BEEF_1234_5678u64;
        for _ in 0..16384 {
            // Exercise the entire signed i64 key domain, not just valid installed positions.
            value ^= value << 13;
            value ^= value >> 7;
            value ^= value << 17;
            assert_eq!(super::plugin_brush_place(value as i64), former(value as i64));
        }
        println!("NATIVE PLUGIN POSITIONAL BRUSH KEY DECODER EXACT SIGNED PARITY EXECUTED");
    }

    #[test]
    fn native_owned_stamp_cache_miss_moves_gray_source_and_matches_former_pixels() {
        fn former_stamp(key: super::StampKey, own: Option<menrva_engine::brush::Pixels>) -> Vec<u8> {
            use super::{LEAST_ROUNDNESS, MOST_ROUNDNESS, bilinear, halved};
            let (image, _, [hardness, roundness, turn], side) = key;
            let (hardness, roundness, turn) =
                (f32::from_bits(hardness), f32::from_bits(roundness), f32::from_bits(turn));
            let pixels = match (own, image) {
                (Some(own), _) => Some(own.to_vec()),
                (None, Some(i)) => menrva_engine::textures::shape_image(i).map(|s| s.pixels),
                (None, None) => None,
            };
            let roundness = if roundness.is_finite() { roundness.clamp(LEAST_ROUNDNESS, MOST_ROUNDNESS) } else { 1.0 };
            let (sin, cos) = if turn.is_finite() { turn.sin_cos() } else { (0.0, 1.0) };
            let size = menrva_engine::textures::TEXTURE_SIZE;
            // averaged down to about the picture's size first, so a small picture keeps fine detail's
            // weight rather than catching a few of its pixels
            let (picture, n) = match &pixels {
                Some(p) if p.len() >= size * size => {
                    let mut at = (p.clone(), size);
                    while at.1 / 2 >= side.max(1) && at.1 > 1 {
                        at = (halved(&at.0, at.1), at.1 / 2);
                    }
                    (Some(at.0), at.1)
                }
                _ => (None, 0),
            };
            let r = side as f32 / 2.0;
            let mut out = vec![0u8; side * side];
            for (i, o) in out.iter_mut().enumerate() {
                let (px, py) = ((i % side) as f32 + 0.5 - r, (i / side) as f32 + 0.5 - r);
                // back into the stamp's own frame: turned back, then unsquashed across
                let (x, y) = (px * cos + py * sin, (-px * sin + py * cos) / roundness);
                let cover = match &picture {
                    Some(pic) => {
                        let (u, v) =
                            ((x / side as f32 + 0.5) * n as f32 - 0.5, (y / side as f32 + 0.5) * n as f32 - 0.5);
                        bilinear(pic, n, u, v)
                    }
                    None => {
                        // the round tip as the stamp shader draws it: a one-pixel rim, softened from
                        // its hardness outwards
                        let d = x.hypot(y);
                        let rim = (r - d + 0.5).clamp(0.0, 1.0);
                        let t = ((d - hardness.min(0.999) * r) / (r + 0.5 - hardness.min(0.999) * r)).clamp(0.0, 1.0);
                        rim.min(1.0 - t * t * (3.0 - 2.0 * t))
                    }
                };
                *o = (cover.clamp(0.0, 1.0) * 255.0).round() as u8;
            }
            out
        }

        use menrva_engine::brush::{Pixels, Source};
        use menrva_engine::textures::{TEXTURE_SIZE, shape};
        let area = TEXTURE_SIZE * TEXTURE_SIZE;
        let grey = (0..area).map(|i| ((i * 73 + i / TEXTURE_SIZE * 17) % 256) as u8).collect::<Vec<_>>();
        for side in [TEXTURE_SIZE / 2 + 1, TEXTURE_SIZE, 1024] {
            let mut source = Vec::with_capacity(area + 19);
            source.extend_from_slice(&grey);
            let (pointer, capacity) = (source.as_ptr(), source.capacity());
            let (moved, n) = super::stamp_picture(Some(source), side);
            let moved = moved.unwrap();
            assert_eq!(n, TEXTURE_SIZE);
            assert_eq!(moved.as_ptr(), pointer, "reuse the source allocation when no halving is needed");
            assert_eq!(moved.capacity(), capacity);
            assert_eq!(moved, grey);
        }
        // The old guard accepted a longer-than-minimum source, and refused a short one. Preserve
        // that exactly; no normalization/truncation of the original source.
        let mut long = grey.clone();
        long.extend([17, 23, 97]);
        let pointer = long.as_ptr();
        let (retained, n) = super::stamp_picture(Some(long.clone()), TEXTURE_SIZE);
        assert_eq!((retained.as_deref(), n), (Some(long.as_slice()), TEXTURE_SIZE));
        let (retained, n) = super::stamp_picture(Some(long), TEXTURE_SIZE);
        let retained = retained.unwrap();
        assert_eq!((retained.as_ptr(), n), (pointer, TEXTURE_SIZE));
        assert_eq!(super::stamp_picture(Some(grey[..area - 1].to_vec()), TEXTURE_SIZE), (None, 0));
        assert_eq!(super::stamp_picture(None, TEXTURE_SIZE), (None, 0));

        let source = Source::new(grey.clone()).unwrap();
        let bits = [0.71f32, 0.63, 0.37].map(f32::to_bits);
        let key = |image, source, side| (image, source, bits, side);
        let mut cache = None;
        let checks = [
            (key(None, Some(source.id), 1), Some(source.pixels.clone())),
            (key(None, Some(source.id), 17), Some(source.pixels.clone())),
            (key(None, Some(source.id), 128), Some(source.pixels.clone())),
            (key(None, Some(source.id), 129), Some(source.pixels.clone())),
            (key(None, Some(source.id), 256), Some(source.pixels.clone())),
            (key(None, Some(source.id), 1024), Some(source.pixels.clone())),
            (key(Some(shape::BRISTLES), None, 31), None),
            (key(Some(shape::BRISTLES), None, 129), None),
            (key(Some(u32::MAX), None, 17), None),
            (key(Some(shape::BRISTLES), Some(1), 17), Some(Pixels::drawn(Arc::new(vec![200; area - 1])))),
            (key(None, Some(2), 129), Some(Pixels::drawn(Arc::new([grey.as_slice(), &[11, 17]].concat())))),
            ((None, None, [0.84, f32::NAN, f32::INFINITY].map(f32::to_bits), 129), None),
        ];
        for (key, own) in checks {
            let former = former_stamp(key, own.clone());
            let actual = super::pictured_stamp_in(&mut cache, key, own.clone());
            assert_eq!(actual, former, "exact coverage on cache miss {key:?}");
            assert_eq!(actual.len(), key.3 * key.3);
            assert_eq!(cache.as_ref().unwrap().0, key);
            let hit = super::pictured_stamp_in(&mut cache, key, own);
            assert_eq!(hit, former, "same cache key returns exact owned coverage");
        }
        // A cache hit must not read its source at all. Two lazy cells describing the same
        // unchanged source identity: the second is not drawn, even when the caller drops or
        // mutates the independent return value.
        let again = |pixels: Vec<u8>| Pixels::later(move || Some(pixels.clone()));
        let first = again(grey.clone());
        let same = again(grey.clone());
        let key = key(None, Some(source.id), 73);
        let exact = former_stamp(key, Some(source.pixels.clone()));
        assert!(!first.is_drawn());
        assert_eq!(super::pictured_stamp_in(&mut cache, key, Some(first.clone())), exact);
        assert!(first.is_drawn());
        let mut hit = super::pictured_stamp_in(&mut cache, key, Some(same.clone()));
        assert_eq!(hit, exact);
        hit[0] ^= 255;
        assert!(!same.is_drawn());
        assert_eq!(super::pictured_stamp_in(&mut cache, key, Some(same.clone())), exact);
        assert!(!same.is_drawn());

        // The real size-slider/hover-stamp source is purely coverage, independent of paint colour.
        // The public size clamp still uses [1, 1024].
        let s = CanvasSession::new(32, 32);
        s.set_tool(crate::ToolKind::Paint);
        {
            let mut st = s.shared.lock();
            let (set, index) = st.brush_ref(st.tool);
            let brush = &mut st.library[set].brushes[index];
            brush.shape.source = Some(source);
            brush.shape.image = None;
            brush.shape.roundness = 0.63;
            brush.shape.rotation = 0.37;
            brush.hardness = 0.71;
        }
        let former_at = |side| {
            let (key, own) = s.shared.lock().stamp_source(side);
            former_stamp(key, own)
        };
        let small = former_at(1);
        let large = former_at(1024);
        let middle = former_at(129);
        for colour in [[0.0, 0.0, 0.0], [0.91, 0.17, 0.04], [0.17, 0.81, 0.92]] {
            s.set_color(colour[0], colour[1], colour[2]);
            assert_eq!(s.brush_stamp(0), small);
            assert_eq!(s.brush_stamp(1), small);
            assert_eq!(s.brush_stamp(129), middle);
            assert_eq!(s.brush_stamp(129), middle);
            assert_eq!(s.brush_stamp(1024), large);
            assert_eq!(s.brush_stamp(u32::MAX), large);
        }
        println!("NATIVE OWNED GRAYSCALE STAMP CACHE MISS SOURCE POINTER PIXELS AND BOUNDS PARITY EXECUTED");
    }

    #[test]
    fn native_library_preview_source_follows_stable_brush_and_refuses_changed_input() {
        let s = CanvasSession::new(32, 32);
        let sets = s.brush_library();
        let (id, other) = (sets[0].brushes[0].id, sets[1].brushes[0].id);
        let desired = [211, 21, 43, 255];
        let different = [2, 87, 144, 255];
        {
            let mut st = s.shared.lock();
            for (id, colour) in [(id, desired), (other, different)] {
                let at = st.brush_place(id).unwrap();
                st.library[at.0].brushes[at.1].thumbnail =
                    Some(crate::project::rgba_png(16, 16, &colour.repeat(16 * 16)).into());
            }
        }
        let (before, source) = s.brush_preview_owner(id).unwrap();
        assert!(s.move_brush_set_by_id(sets[0].id, 1));
        let (moved, issued, picture) = s.brush_preview_owned(id, &source, 16, 16).unwrap();
        assert_eq!((moved.id, moved.set), (id, 1));
        assert_ne!(before.set, moved.set);
        assert!(issued == source);
        let picture = picture.expect("the actual user thumbnail, no GPU needed");
        assert_eq!(picture.rgba, desired.repeat(16 * 16));
        let (other_info, _) = s.brush_preview_owner_at(before.set, before.index).unwrap();
        assert_eq!(other_info.id, other);
        assert!(s.rename_brush_by_id(id, "Changed preview row name".into()));
        assert!(s.brush_preview_owned(id, &source, 16, 16).is_none());
        let (_, renamed) = s.brush_preview_owner(id).unwrap();
        assert!(renamed != source);
        {
            let mut st = s.shared.lock();
            let at = st.brush_place(id).unwrap();
            st.library[at.0].brushes[at.1].thumbnail =
                Some(crate::project::rgba_png(16, 16, &different.repeat(16 * 16)).into());
        }
        assert!(s.brush_preview_owned(id, &renamed, 16, 16).is_none(), "same-size thumbnail replacement");
        let (_, current) = s.brush_preview_owner(id).unwrap();
        assert_eq!(s.brush_preview_owned(id, &current, 16, 16).unwrap().2.unwrap().rgba, different.repeat(16 * 16));
        // Exact plugin instance custody even when a replacement begins at the same generation.
        {
            let mut st = s.shared.lock();
            let at = st.brush_place(id).unwrap();
            st.library[at.0].brushes[at.1].engine = Some(menrva_engine::brush::OutsideBrush {
                engine: "fixture.preview".into(),
                data: std::sync::Arc::from([7u8, 9u8]),
            });
            st.hooks = Some(std::sync::Arc::new(crate::hooks::Hooks::default()));
        }
        let (_, plugin) = s.brush_preview_owner(id).unwrap();
        {
            let mut st = s.shared.lock();
            st.hooks = Some(std::sync::Arc::new(crate::hooks::Hooks::default()));
        }
        assert!(s.brush_preview_owned(id, &plugin, 16, 16).is_none());
        let (_, current) = s.brush_preview_owner(id).unwrap();
        assert!(s.delete_brush_by_id(id));
        assert!(s.brush_preview_owned(id, &current, 16, 16).is_none());
    }

    #[test]
    fn mobile_visible_preview_receipt_never_reads_a_replacement_row_or_changed_source() {
        let s = CanvasSession::new(32, 32);
        let sets = s.brush_library();
        let id = sets[0].brushes[0].id;
        let original = [211, 21, 43, 255];
        let replacement = [2, 87, 144, 255];
        let thumbnail = |rgba: [u8; 4]| crate::project::rgba_png(192, 64, &rgba.repeat(192 * 64)).into();
        {
            let mut st = s.shared.lock();
            let (set, index) = st.brush_place(id).unwrap();
            st.library[set].brushes[index].thumbnail = Some(thumbnail(original));
        }
        let row = s.brush_by_id(id).unwrap();
        let receipt = s.prepare_library_brush_preview(row.clone()).unwrap();
        let exact = s.read_library_brush_preview(receipt.clone(), 192, 64).unwrap();
        assert_eq!((exact.width, exact.height), (192, 64));
        assert_eq!(exact.rgba, original.repeat(192 * 64));
        assert!(s.library_brush_preview_current(receipt.clone()));

        let foreign = CanvasSession::new(32, 32);
        assert!(!foreign.library_brush_preview_current(receipt.clone()));
        assert!(foreign.read_library_brush_preview(receipt.clone(), 192, 64).is_none());
        assert!(s.move_brush_set_by_id(sets[0].id, 1));
        assert!(s.prepare_library_brush_preview(row).is_none());
        assert!(!s.library_brush_preview_current(receipt.clone()));
        assert!(s.read_library_brush_preview(receipt, 192, 64).is_none());

        let moved = s.brush_by_id(id).unwrap();
        let moved_receipt = s.prepare_library_brush_preview(moved.clone()).unwrap();
        assert_eq!(s.read_library_brush_preview(moved_receipt.clone(), 192, 64).unwrap().rgba, exact.rgba);
        {
            let mut st = s.shared.lock();
            let (set, index) = st.brush_place(id).unwrap();
            st.library[set].brushes[index].thumbnail = Some(thumbnail(replacement));
        }
        assert!(!s.library_brush_preview_current(moved_receipt.clone()));
        assert!(s.read_library_brush_preview(moved_receipt, 192, 64).is_none());
        let fresh = s.prepare_library_brush_preview(moved).unwrap();
        assert_eq!(s.read_library_brush_preview(fresh.clone(), 192, 64).unwrap().rgba, replacement.repeat(192 * 64));
        assert!(s.delete_brush_by_id(id));
        assert!(!s.library_brush_preview_current(fresh.clone()));
        assert!(s.read_library_brush_preview(fresh, 192, 64).is_none());
        eprintln!(
            "NATIVE MOBILE PREVIEW RECEIPT EXECUTED: exact full RGBA, row move, changed source, deletion, foreign session"
        );
    }

    #[test]
    fn native_preview_exact_size_owned_canvas_matches_old_area_filter_without_copy() {
        use menrva_engine::preview;
        let (cw, ch) = (preview::CANVAS.0 as u32, preview::CANVAS.1 as u32);
        let bytes = super::preview_rgba_bytes(cw, ch).unwrap();
        assert_eq!(bytes, 1_373_760);
        for white in [true, false] {
            let mut source = Vec::with_capacity(bytes + 64);
            for i in 0..bytes / 4 {
                let a = (i % 256) as u8;
                source.extend(if white { [a; 4] } else { [a / 3, a / 2, a.saturating_sub(7), a] });
            }
            assert_eq!(source.len(), bytes);
            let old = preview::fit(&source, cw, ch);
            assert_eq!(old, source);
            let pointer = source.as_ptr();
            let capacity = source.capacity();
            let new = super::fit_sample_pixels(source, cw, ch).unwrap();
            assert_eq!(new.as_ptr(), pointer, "same owned allocation");
            assert_eq!(new.capacity(), capacity);
            assert_eq!(new, old);
            for (w, h) in [(680, 222), (265, 81), (1200, 300), (16, 16)] {
                let old = preview::fit(&new, w, h);
                let scaled = super::fit_sample_pixels(new.clone(), w, h).unwrap();
                assert_eq!(scaled, old, "literal former filter at {w} by {h}");
            }
        }
        for len in [0, bytes - 4, bytes - 1, bytes + 1, bytes + 4] {
            assert!(super::fit_sample_pixels(vec![0; len], cw, ch).is_none());
            assert!(super::fit_sample_pixels(vec![0; len], 265, 81).is_none());
        }
        for (w, h) in [(0, ch), (cw, 0), (15, ch), (cw, 1025), (2049, ch), (u32::MAX, u32::MAX)] {
            assert!(super::fit_sample_pixels(vec![0; bytes], w, h).is_none());
        }
        println!("NATIVE PREVIEW OWNED IDENTITY AND EXACT RESIZE PARITY EXECUTED");
    }

    #[test]
    fn native_studio_full_size_preview_moves_the_actual_drawn_and_cached_canvas_owner() {
        use crate::drawn_previews::{disk_key, keep_on_disk, kept_on_disk, look_key, packed};
        use menrva_engine::preview;
        use std::cell::RefCell;
        use std::rc::Rc;

        let (cw, ch) = (preview::CANVAS.0 as u32, preview::CANVAS.1 as u32);
        let gpu = menrva_gpu::Gpu::headless().expect("actual native Studio preview GPU required");
        let s = CanvasSession::new(64, 64);
        s.use_gpu(gpu.clone());
        s.show_in(200, 200);
        let layer = s.layers()[0].id;
        s.set_color(0.72, 0.31, 0.13);
        assert!(s.fill_layer(layer));
        let committed = s.copy_layer_contents(layer).expect("actual artwork pixels");
        let set = s.brush_library().last().unwrap().id;
        let brush_id = s.new_brush_by_id(set).unwrap();
        assert!(s.select_brush_by_id(brush_id));
        s.studio_begin();
        let library = s.saved_brush_library();
        s.set_studio_setting("preview_stamp".into(), 1.0);
        s.set_studio_setting("preview_size".into(), 0.47);
        s.set_studio_setting("max_size".into(), 0.30);
        s.set_studio_setting("min_size".into(), 0.02);
        assert!(s.shared.lock().brushes_dir.is_none());
        #[derive(Debug)]
        struct FitReceipt {
            pointer: usize,
            capacity: usize,
            size: (u32, u32),
            former: Vec<u8>,
        }
        let receipt = Rc::new(RefCell::new(Vec::<FitReceipt>::new()));
        struct ClearFitProbe;
        impl Drop for ClearFitProbe {
            fn drop(&mut self) {
                super::PREVIEW_FIT_PROBE.with(|p| *p.borrow_mut() = None);
            }
        }
        let _clear_probe = ClearFitProbe;
        super::PREVIEW_FIT_PROBE.with(|p| {
            let receipt = Rc::clone(&receipt);
            *p.borrow_mut() = Some(Box::new(move |source, capacity, w, h| {
                assert_eq!(source.len(), (cw * ch * 4) as usize);
                receipt.borrow_mut().push(FitReceipt {
                    pointer: source.as_ptr() as usize,
                    capacity,
                    size: (w, h),
                    // Actual readback/decode from this very request, fitted
                    // through the old code, not a second GPU draw that
                    // could differ because of scheduling/stamp rounding.
                    former: preview::fit(source, w, h),
                });
            }));
        });
        let check = |actual: &crate::layers::ThumbnailImage, size: (u32, u32)| {
            let mut receipts = receipt.borrow_mut();
            assert_eq!(receipts.len(), 1);
            let source = receipts.pop().unwrap();
            assert_eq!((actual.width, actual.height), size);
            assert_eq!(source.size, size);
            assert_eq!(actual.rgba, source.former);
            if size == (cw, ch) {
                assert_eq!(actual.rgba.as_ptr() as usize, source.pointer);
                assert_eq!(actual.rgba.capacity(), source.capacity);
            } else {
                assert_ne!(actual.rgba.as_ptr() as usize, source.pointer);
            }
        };
        let misses = s.shared.lock().drawn_previews.missed;
        let full = s.studio_preview(cw, ch).expect("real full Studio Preview card");
        check(&full, (cw, ch));
        assert!(full.rgba.as_chunks::<4>().0.iter().any(|p| p[3] != 0));
        let scaled = s.studio_part_preview(false, 680, 222).expect("existing high-quality native part route");
        check(&scaled, (680, 222));
        {
            let st = s.shared.lock();
            assert_eq!(st.drawn_previews.missed, misses + 2);
            assert_eq!(st.drawn_previews.held(), (0, 0), "ordinary Studio does not keep its drafts");
        }
        s.studio_end(false);
        assert_eq!(s.saved_brush_library(), library);
        assert_eq!(s.copy_layer_contents(layer).unwrap().rgba, committed.rgba);

        // Actual packed native drawn sample, then the exact memory cache
        // decoder, then the same renderer's valid persistent PNG. All
        // three hand their exact full-size allocation to the same owner.
        let brush = Brush { hardness: 0.47, ..Brush::round_pen() };
        let drawn = s.drawn_preview(brush.clone(), cw, ch).expect("real retained preview");
        check(&drawn, (cw, ch));
        assert!(drawn.rgba.as_chunks::<4>().0.iter().any(|p| p[3] != 0));
        let memory = s.drawn_preview(brush.clone(), cw, ch).expect("actual retained preview memory hit");
        check(&memory, (cw, ch));
        assert_eq!(drawn.rgba, memory.rgba);
        {
            let st = s.shared.lock();
            assert_eq!(st.drawn_previews.held().0, 1);
            assert_eq!(st.drawn_previews.found, 1);
            assert_eq!(st.drawn_previews.missed, misses + 3);
        }
        let dir = std::env::temp_dir().join(format!("menrva-native-owned-preview-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let key = disk_key(look_key(&brush), &gpu);
        let (png, exact) = packed(cw, ch, drawn.rgba.clone());
        let png = png.unwrap();
        assert_eq!(exact, drawn.rgba);
        keep_on_disk(&dir, key, &png);
        {
            let mut st = s.shared.lock();
            st.brushes_dir = Some(dir.clone());
            st.drawn_previews = Default::default();
        }
        let disk = s.drawn_preview(brush.clone(), cw, ch).expect("actual exact renderer disk hit");
        check(&disk, (cw, ch));
        assert_eq!(disk.rgba, drawn.rgba);
        {
            let st = s.shared.lock();
            assert_eq!((st.drawn_previews.from_disk, st.drawn_previews.missed, st.drawn_previews.held().0), (1, 0, 1));
        }
        assert_eq!(kept_on_disk(&dir, key).unwrap().as_ref(), png.as_ref());
        let memory = s.drawn_preview(brush, cw, ch).expect("disk then memory");
        check(&memory, (cw, ch));
        assert_eq!(memory.rgba, disk.rgba);
        assert_eq!(s.shared.lock().drawn_previews.found, 1);
        super::PREVIEW_FIT_PROBE.with(|p| *p.borrow_mut() = None);
        assert_eq!(s.copy_layer_contents(layer).unwrap().rgba, committed.rgba);
        assert_eq!(gpu.errors(), 0);
        owner_cleanup(&s, &dir);
        println!("NATIVE STUDIO FULL SIZE RGBA OWNERSHIP FROM DRAW MEMORY DISK EXECUTED");
    }

    #[test]
    fn native_studio_combined_preview_cancelled_at_both_real_turns_never_claims_renderer() {
        use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
        use std::time::{Duration, Instant};
        let gpu = menrva_gpu::Gpu::headless().expect("actual Studio combined GPU required");
        let s = CanvasSession::new(64, 64);
        s.use_gpu(gpu.clone());
        s.show_in(200, 200);
        let layer = s.layers()[0].id;
        s.set_color(0.72, 0.31, 0.13);
        assert!(s.fill_layer(layer));
        let committed = s.copy_layer_contents(layer).unwrap();
        let set = s.brush_library().last().unwrap().id;
        let brush = s.new_brush_by_id(set).unwrap();
        assert!(s.select_brush_by_id(brush));
        s.studio_begin();
        // Opening may initialize the persistent reset point. Cancel restores
        // that opened original, not the draft being previewed.
        let library = s.saved_brush_library();
        s.set_studio_setting("preview_stamp".into(), 1.);
        s.set_studio_setting("max_size".into(), 0.30);
        s.set_studio_setting("preview_size".into(), 0.21);
        assert_ne!(s.saved_brush_library(), library, "the fixture really changed the draft");
        let edits = s.edits();
        let undo = s.info().can_undo;
        let misses = s.shared.lock().drawn_previews.missed;
        let asks = s.shared.studio_previews.load(SeqCst);
        let retired = AtomicBool::new(true);
        assert!(s.studio_preview_cancellable(96, 32, &retired).is_none());
        assert_eq!(s.shared.studio_previews.load(SeqCst), asks);

        // Hold the actual Studio turn. Register A normally, retire before
        // it can capture any current brush or enter the sample renderer.
        let studio_turn = super::STUDIO_PREVIEW_TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let cancelled = Arc::new(AtomicBool::new(false));
        let waiting = {
            let s = Arc::clone(&s);
            let token = Arc::clone(&cancelled);
            std::thread::spawn(move || s.studio_preview_cancellable(96, 32, &token))
        };
        let until = Instant::now() + Duration::from_secs(10);
        while s.shared.studio_previews.load(SeqCst) == asks && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(s.shared.studio_previews.load(SeqCst), asks.wrapping_add(1));
        cancelled.store(true, SeqCst);
        drop(studio_turn);
        assert!(waiting.join().unwrap().is_none());
        assert_eq!(s.shared.lock().drawn_previews.missed, misses);
        assert_eq!(s.shared.previews_pending.load(SeqCst), 0);

        // A distinct native turn sits inside sample_stroke_with. Start the
        // real worker first and pause at its existing PREVIEWS waiting
        // point, so the test cannot deadlock against another Studio owner.
        let held_sample = |point| {
            let (reached, ready) = std::sync::mpsc::channel();
            let (resume, go) = std::sync::mpsc::channel();
            let token = Arc::new(AtomicBool::new(false));
            let worker = {
                let s = Arc::clone(&s);
                let token = Arc::clone(&token);
                std::thread::spawn(move || {
                    let mut held = false;
                    super::PREVIEW_OWNER_PROBE.with(|probe| {
                        *probe.borrow_mut() = Some(Box::new(move |at| {
                            if at == point && !held {
                                held = true;
                                reached.send(()).unwrap();
                                go.recv_timeout(Duration::from_secs(60)).unwrap();
                            }
                        }))
                    });
                    let image = s.studio_preview_cancellable(96, 32, &token);
                    super::PREVIEW_OWNER_PROBE.with(|probe| *probe.borrow_mut() = None);
                    image
                })
            };
            (token, worker, ready, resume)
        };
        let (token, worker, ready, resume) = held_sample(super::PreviewOwnerPoint::Waiting);
        ready.recv_timeout(Duration::from_secs(60)).unwrap();
        assert_eq!(s.shared.previews_pending.load(SeqCst), 1);
        let native_turn = super::PREVIEWS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        resume.send(()).unwrap();
        token.store(true, SeqCst);
        drop(native_turn);
        assert!(worker.join().unwrap().is_none());
        assert_eq!(s.shared.lock().drawn_previews.missed, misses, "retired renderer waiter claimed no native miss");
        assert_eq!(s.shared.previews_pending.load(SeqCst), 0);

        // A previously admitted renderer may safely settle its own native
        // work, but none of its pixels can return after token retirement.
        let (token, worker, ready, resume) = held_sample(super::PreviewOwnerPoint::Drawn);
        ready.recv_timeout(Duration::from_secs(60)).unwrap();
        assert_eq!(s.shared.lock().drawn_previews.missed, misses + 1);
        token.store(true, SeqCst);
        resume.send(()).unwrap();
        assert!(worker.join().unwrap().is_none());
        assert_eq!(s.shared.previews_pending.load(SeqCst), 0);

        s.set_studio_setting("preview_size".into(), 0.46);
        let live = AtomicBool::new(false);
        let current = s.studio_preview_cancellable(96, 32, &live).expect("actual current combined sample");
        let legacy = s.studio_preview(96, 32).expect("ordinary native combined sample");
        assert_eq!((current.width, current.height, current.rgba), (legacy.width, legacy.height, legacy.rgba));
        assert_eq!(s.shared.lock().drawn_previews.missed, misses + 3);
        s.studio_end(false);
        assert_eq!(s.saved_brush_library(), library);
        assert_eq!(s.edits(), edits);
        assert_eq!(s.info().can_undo, undo);
        assert_eq!(s.copy_layer_contents(layer).unwrap().rgba, committed.rgba);
        assert_eq!(gpu.errors(), 0);
        println!("NATIVE STUDIO COMBINED RETIRED AT BOTH SERIALIZED TURNS EXECUTED");
    }

    #[test]
    fn native_studio_part_preview_cancelled_while_waiting_never_admits_the_sample() {
        use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
        use std::time::{Duration, Instant};

        let gpu = menrva_gpu::Gpu::headless().expect("actual native Studio preview GPU required");
        let s = CanvasSession::new(64, 64);
        s.use_gpu(gpu.clone());
        let set = s.brush_library().last().unwrap().id;
        let [second, first] = [(); 2].map(|()| s.new_brush_by_id(set).unwrap());
        assert!(s.select_brush_by_id(first) && s.combine_brushes_by_id(first, second));
        s.studio_begin();
        for part in [false, true] {
            s.studio_show_second(part);
            s.set_studio_setting("preview_stamp".into(), 1.0);
            s.set_studio_setting("max_size".into(), 0.30);
            s.set_studio_setting("min_size".into(), 0.02);
            s.set_studio_setting("preview_size".into(), if part { 0.42 } else { 0.21 });
        }
        s.studio_show_second(false);
        let brush = s.saved_brush_library();
        let misses = s.shared.lock().drawn_previews.missed;
        let asks = s.shared.studio_part_previews.0.load(SeqCst);
        let retired = AtomicBool::new(true);
        assert!(s.studio_part_preview_cancellable(false, 96, 32, &retired).is_none());
        assert_eq!(s.shared.studio_part_previews.0.load(SeqCst), asks, "retired owner never queues a request");

        // Hold the exact global Studio turn. The worker registers an ordinary first-part
        // ask, but cannot capture a brush or enter the renderer before that turn.
        let turn = super::STUDIO_PREVIEW_TURN.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let cancelled = Arc::new(AtomicBool::new(false));
        let job = {
            let s = Arc::clone(&s);
            let c = Arc::clone(&cancelled);
            std::thread::spawn(move || s.studio_part_preview_cancellable(false, 96, 32, &c))
        };
        let until = Instant::now() + Duration::from_secs(10);
        while s.shared.studio_part_previews.0.load(SeqCst) == asks && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(s.shared.studio_part_previews.0.load(SeqCst), asks.wrapping_add(1), "real queued request");
        cancelled.store(true, SeqCst);
        drop(turn);
        assert!(job.join().unwrap().is_none(), "obsolete owner stops at its native turn");
        assert_eq!(s.shared.lock().drawn_previews.missed, misses, "no native sample admitted");
        assert_eq!(s.shared.previews_pending.load(SeqCst), 0);

        // A valid later request reaches exactly the same original sample renderer as
        // the generated-binding-compatible entry; a retired one did not poison the turn.
        let live = AtomicBool::new(false);
        let actual = s.studio_part_preview_cancellable(false, 96, 32, &live).expect("current native sample");
        let former = s.studio_part_preview(false, 96, 32).expect("ordinary native sample");
        assert_eq!((actual.width, actual.height), (former.width, former.height));
        assert_eq!(actual.rgba, former.rgba);
        assert_eq!(s.shared.lock().drawn_previews.missed, misses + 2);
        assert_eq!(s.saved_brush_library(), brush);
        assert_eq!(gpu.errors(), 0);
        s.studio_end(false);
        println!("NATIVE STUDIO PART CANCELLED BEFORE RENDER TURN EXECUTED");
    }

    /// GPU custody fixtures use two independently created devices (the same adapter is the
    /// important negative case: a matching persistent disk key does not make their textures
    /// interchangeable). No real device destruction is needed to exercise the actual recovery
    /// owner: reopen_after_loss expressly accepts one about to be lost.
    fn preview_owner_session(name: &str) -> (Arc<CanvasSession>, menrva_gpu::Gpu, menrva_gpu::Gpu, std::path::PathBuf) {
        let a = menrva_gpu::Gpu::headless().expect("first actual GPU device required");
        let b = menrva_gpu::Gpu::headless().expect("replacement actual GPU device required");
        assert!(a.same_device(&a.clone()));
        assert!(!a.same_device(&b));
        assert_eq!(a.device_owner(), a.clone().device_owner());
        assert_ne!(a.device_owner(), b.device_owner());
        let dir = std::env::temp_dir().join(format!("menrva-preview-owner-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let s = CanvasSession::new(64, 64);
        {
            let mut st = s.shared.lock();
            st.gpu = Some(a.clone());
            st.brushes_dir = Some(dir.clone());
        }
        (s, a, b, dir)
    }

    const OWNER_ROW: (u32, u32) = (106, 32);

    fn draw_owner_row(s: &CanvasSession, brush: Brush) -> Option<Vec<u8>> {
        s.drawn_preview(brush, OWNER_ROW.0, OWNER_ROW.1).map(|shown| shown.rgba)
    }

    fn hold_owner_preview(
        s: &Arc<CanvasSession>,
        brush: Brush,
        point: super::PreviewOwnerPoint,
    ) -> (std::thread::JoinHandle<Option<Vec<u8>>>, std::sync::mpsc::Receiver<()>, std::sync::mpsc::Sender<()>) {
        use std::sync::mpsc::channel;
        use std::time::Duration;
        let (reached, ready) = channel();
        let (resume, go) = channel();
        let s = Arc::clone(s);
        let job = std::thread::spawn(move || {
            let mut held = false;
            super::PREVIEW_OWNER_PROBE.with(|probe| {
                *probe.borrow_mut() = Some(Box::new(move |at| {
                    if at == point && !held {
                        held = true;
                        reached.send(()).unwrap();
                        go.recv_timeout(Duration::from_secs(60)).unwrap();
                    }
                }))
            });
            let shown = draw_owner_row(&s, brush);
            super::PREVIEW_OWNER_PROBE.with(|probe| *probe.borrow_mut() = None);
            shown
        });
        (job, ready, resume)
    }

    fn owner_preview_canvas(
        gpu: &menrva_gpu::Gpu,
    ) -> (Box<menrva_gpu::Canvas>, menrva_engine::document::Document, menrva_gpu::DeviceOwner) {
        let (cw, ch) = (menrva_engine::preview::CANVAS.0 as u32, menrva_engine::preview::CANVAS.1 as u32);
        let mut doc = menrva_engine::document::Document::new(cw, ch);
        doc.background_visible = false;
        let mut canvas = Box::new(menrva_gpu::Canvas::new(gpu, &doc).expect("actual preview canvas"));
        canvas.pace(true);
        (canvas, doc, gpu.device_owner())
    }

    fn owner_marker() -> (Arc<[u8]>, Vec<u8>) {
        let (cw, ch) = (menrva_engine::preview::CANVAS.0 as u32, menrva_engine::preview::CANVAS.1 as u32);
        let rgba = [19u8, 83, 41, 255].repeat((cw * ch) as usize);
        let (png, rgba) = crate::drawn_previews::packed(cw, ch, rgba);
        let shown = menrva_engine::preview::fit(&rgba, OWNER_ROW.0, OWNER_ROW.1);
        (png.unwrap(), shown)
    }

    fn owner_assert_disk(dir: &std::path::Path, key: u64, rgba: &[u8]) {
        use crate::drawn_previews::{kept_on_disk, unpacked, written};
        written();
        let (cw, ch) = (menrva_engine::preview::CANVAS.0 as u32, menrva_engine::preview::CANVAS.1 as u32);
        let png = kept_on_disk(dir, key).expect("the accepted renderer's exact kept bytes");
        assert_eq!(
            menrva_engine::preview::fit(&unpacked(cw, ch, &png).unwrap(), OWNER_ROW.0, OWNER_ROW.1).as_slice(),
            rgba
        );
    }

    fn owner_cleanup(s: &CanvasSession, dir: &std::path::Path) {
        s.let_go_of_previews();
        crate::drawn_previews::written();
        crate::drawn_previews::forget_listing(dir);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn native_lost_device_replays_only_committed_packed_preview_for_same_owner() {
        use crate::drawn_previews::{disk_key, keep_on_disk, look_key, written};
        use std::time::Duration;
        let (s, a, b, dir) = preview_owner_session("lost-packed");
        let brush = Brush { hardness: 0.53, ..Brush::round_pen() };
        let uncached = Brush { hardness: 0.67, ..Brush::round_pen() };
        let disk_only = Brush { hardness: 0.81, ..Brush::round_pen() };
        let key = disk_key(look_key(&brush), &a);
        let disk = disk_key(look_key(&disk_only), &a);
        assert_ne!(key, disk);
        assert_ne!(disk_key(look_key(&uncached), &a), key);
        let before = draw_owner_row(&s, brush.clone()).expect("actual admitted GPU preview");
        assert!(before.iter().skip(3).step_by(4).any(|&a| a != 0));
        written();
        owner_assert_disk(&dir, key, &before);
        let (marker, _) = owner_marker();
        keep_on_disk(&dir, disk, &marker);
        let misses = s.shared.lock().drawn_previews.missed;
        assert_eq!(s.shared.lock().drawn_previews.held().0, 1);
        a.device.destroy();
        let _ = a.device.poll(menrva_gpu::wgpu::PollType::wait_indefinitely());
        assert!(a.is_lost());
        assert_eq!(draw_owner_row(&s, brush.clone()).unwrap(), before);
        assert!(draw_owner_row(&s, uncached).is_none());
        assert!(draw_owner_row(&s, disk_only).is_none(), "loss does not admit a new disk read");
        {
            let st = s.shared.lock();
            assert_eq!(st.drawn_previews.missed, misses);
            assert_eq!(st.drawn_previews.from_disk, 0);
            assert_eq!(st.drawn_previews.held().0, 1);
        }
        // Even immutable bytes decoded for the original lost device cannot
        // be returned as the result of that old request after recovery.
        let (job, ready, resume) = hold_owner_preview(&s, brush.clone(), super::PreviewOwnerPoint::PackedDecoded);
        ready.recv_timeout(Duration::from_secs(60)).unwrap();
        s.shared.reopen_after_loss(b.clone()).unwrap();
        resume.send(()).unwrap();
        assert!(job.join().unwrap().is_none());
        assert_eq!(s.shared.lock().drawn_previews.missed, misses);
        if disk_key(look_key(&brush), &b) == key {
            assert_eq!(
                draw_owner_row(&s, brush).unwrap(),
                before,
                "fresh compatible request reuses committed CPU bytes"
            );
            assert_eq!(s.shared.lock().drawn_previews.missed, misses);
        }
        owner_cleanup(&s, &dir);
    }

    #[test]
    fn native_brush_preview_waiter_cannot_take_replacement_device_canvas_or_publish_old_key() {
        use crate::drawn_previews::{disk_key, keep_on_disk, kept_on_disk, look_key, written};
        use std::time::Duration;
        let (s, a, b, dir) = preview_owner_session("waiting");
        let brush = Brush { hardness: 0.53, ..Brush::round_pen() };
        let look = look_key(&brush);
        let old_key = disk_key(look, &a);
        let new_key = disk_key(look, &b);
        assert_eq!(old_key, new_key, "same renderer, distinct live device handles required");
        let sentinel_key = disk_key(look ^ 0xc47a_4b29_b8e1_7395, &a);
        let (marker, _) = owner_marker();
        assert_ne!(sentinel_key, old_key);
        assert_ne!(sentinel_key, new_key);
        keep_on_disk(&dir, sentinel_key, &marker);
        // The global draw turn stays held while the worker captures its old disk/device owner.
        let turn = super::PREVIEWS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let (job, ready, resume) = hold_owner_preview(&s, brush.clone(), super::PreviewOwnerPoint::Waiting);
        ready.recv_timeout(Duration::from_secs(60)).unwrap();
        assert_eq!(s.shared.previews_pending.load(std::sync::atomic::Ordering::SeqCst), 1);
        s.shared.reopen_after_loss(b.clone()).unwrap();
        let fresh = owner_preview_canvas(&b);
        let fresh_id = fresh.0.id();
        s.shared.lock().preview = Some(fresh);
        resume.send(()).unwrap();
        drop(turn);
        assert!(job.join().unwrap().is_none(), "an old waiter cannot draw on the replacement");
        {
            let st = s.shared.lock();
            let (canvas, _, device) = st.preview.as_ref().unwrap();
            assert_eq!(canvas.id(), fresh_id);
            assert!(b.owns_device(device));
            assert_eq!(st.drawn_previews.held(), (0, 0));
            assert_eq!(st.drawn_previews.missed, 0, "no old draw admitted");
        }
        written();
        assert!(kept_on_disk(&dir, old_key).is_none());
        assert!(kept_on_disk(&dir, new_key).is_none());
        assert_eq!(kept_on_disk(&dir, sentinel_key).unwrap().as_ref(), marker.as_ref());
        // A new request on B takes B's own valid canvas; same GPU adapter does not invalidate
        // exact accepted CPU pixels merely because its live device handle changed.
        let accepted = draw_owner_row(&s, brush.clone()).unwrap();
        assert!(accepted.iter().skip(3).step_by(4).any(|&a| a != 0));
        assert_eq!(s.shared.lock().preview.as_ref().unwrap().0.id(), fresh_id);
        owner_assert_disk(&dir, new_key, &accepted);
        assert_eq!(draw_owner_row(&s, brush).unwrap(), accepted);
        assert_eq!(kept_on_disk(&dir, sentinel_key).unwrap().as_ref(), marker.as_ref());
        assert_eq!((a.errors(), b.errors()), (0, 0));
        owner_cleanup(&s, &dir);
    }

    #[test]
    fn native_brush_preview_recovery_after_actual_draw_or_encoding_refuses_old_publication() {
        use crate::drawn_previews::{disk_key, kept_on_disk, look_key, written};
        use std::time::Duration;
        for (name, point) in
            [("drawn", super::PreviewOwnerPoint::Drawn), ("encoded", super::PreviewOwnerPoint::Committing)]
        {
            let (s, a, b, dir) = preview_owner_session(name);
            let brush = Brush { hardness: 0.61, ..Brush::round_pen() };
            let old_key = disk_key(look_key(&brush), &a);
            let new_key = disk_key(look_key(&brush), &b);
            // The actual renderer/readback, and then separately actual packing and fitted pixels,
            // reach their publication boundary before recovery changes the live device.
            let (job, ready, resume) = hold_owner_preview(&s, brush.clone(), point);
            ready.recv_timeout(Duration::from_secs(60)).unwrap();
            if point == super::PreviewOwnerPoint::Committing {
                let st = s.shared.lock();
                assert!(a.owns_device(&st.preview.as_ref().unwrap().2));
                assert_eq!(st.drawn_previews.held(), (0, 0));
            }
            s.shared.reopen_after_loss(b.clone()).unwrap();
            resume.send(()).unwrap();
            assert!(job.join().unwrap().is_none(), "{name}: old result refused");
            {
                let st = s.shared.lock();
                assert!(st.preview.is_none(), "{name}: no old device canvas installed");
                assert_eq!(st.drawn_previews.held(), (0, 0), "{name}: no old PNG");
                assert!(b.same_device(st.gpu.as_ref().unwrap()));
            }
            written();
            assert!(kept_on_disk(&dir, old_key).is_none());
            assert!(kept_on_disk(&dir, new_key).is_none());
            let accepted = draw_owner_row(&s, brush.clone()).unwrap();
            assert!(accepted.iter().skip(3).step_by(4).any(|&a| a != 0));
            assert!(b.owns_device(&s.shared.lock().preview.as_ref().unwrap().2));
            owner_assert_disk(&dir, new_key, &accepted);
            assert_eq!(draw_owner_row(&s, brush).unwrap(), accepted);
            assert_eq!((a.errors(), b.errors()), (0, 0));
            owner_cleanup(&s, &dir);
        }
    }

    #[test]
    fn native_brush_preview_full_size_transfer_still_refuses_recovered_device_publication() {
        use crate::drawn_previews::{disk_key, kept_on_disk, look_key, written};
        use std::sync::mpsc::channel;
        use std::time::Duration;
        let (s, a, b, dir) = preview_owner_session("full-size-owned-commit");
        let brush = Brush { hardness: 0.64, ..Brush::round_pen() };
        let old_key = disk_key(look_key(&brush), &a);
        let new_key = disk_key(look_key(&brush), &b);
        let (cw, ch) = (menrva_engine::preview::CANVAS.0 as u32, menrva_engine::preview::CANVAS.1 as u32);
        let (reached, ready) = channel();
        let (resume, go) = channel();
        let job = {
            let s = Arc::clone(&s);
            let brush = brush.clone();
            std::thread::spawn(move || {
                // The real unresampled, packed full-size allocation has
                // reached the existing commit gate, but owns no cache
                // publication until the device is checked there.
                super::PREVIEW_OWNER_PROBE.with(|probe| {
                    *probe.borrow_mut() = Some(Box::new(move |at| {
                        if at == super::PreviewOwnerPoint::Committing {
                            reached.send(()).unwrap();
                            go.recv_timeout(Duration::from_secs(60)).unwrap();
                        }
                    }));
                });
                let shown = s.drawn_preview(brush, cw, ch);
                super::PREVIEW_OWNER_PROBE.with(|probe| *probe.borrow_mut() = None);
                shown
            })
        };
        ready.recv_timeout(Duration::from_secs(60)).expect("actual full-size commit gate");
        assert_eq!(s.shared.lock().drawn_previews.held(), (0, 0));
        s.shared.reopen_after_loss(b.clone()).unwrap();
        resume.send(()).unwrap();
        assert!(job.join().unwrap().is_none());
        written();
        assert!(kept_on_disk(&dir, old_key).is_none());
        assert!(kept_on_disk(&dir, new_key).is_none());
        assert_eq!(s.shared.lock().drawn_previews.held(), (0, 0));
        let current = s.drawn_preview(brush.clone(), cw, ch).expect("replacement device's actual full preview");
        let again = s.drawn_preview(brush, cw, ch).unwrap();
        assert_eq!(current.rgba, again.rgba);
        assert!(current.rgba.as_chunks::<4>().0.iter().any(|pixel| pixel[3] != 0));
        written();
        let png = kept_on_disk(&dir, new_key).unwrap();
        assert_eq!(crate::drawn_previews::unpacked(cw, ch, &png).unwrap(), current.rgba);
        assert_eq!((a.errors(), b.errors()), (0, 0));
        owner_cleanup(&s, &dir);
        println!("NATIVE FULL SIZE OWNED PREVIEW DEVICE COMMIT REFUSAL EXECUTED");
    }

    #[test]
    fn native_brush_preview_disk_read_cannot_publish_to_recovered_owner_and_preserves_existing_png() {
        use crate::drawn_previews::{disk_key, keep_on_disk, kept_on_disk, look_key};
        use std::time::Duration;
        let (s, a, b, dir) = preview_owner_session("disk");
        let brush = Brush { hardness: 0.72, ..Brush::round_pen() };
        let old_key = disk_key(look_key(&brush), &a);
        let new_key = disk_key(look_key(&brush), &b);
        let (png, expected) = owner_marker();
        keep_on_disk(&dir, old_key, &png);
        let (job, ready, resume) = hold_owner_preview(&s, brush.clone(), super::PreviewOwnerPoint::DiskDecoded);
        ready.recv_timeout(Duration::from_secs(60)).unwrap();
        s.shared.reopen_after_loss(b.clone()).unwrap();
        resume.send(()).unwrap();
        assert!(job.join().unwrap().is_none(), "already decoded old-device PNG is not the new owner's answer");
        {
            let st = s.shared.lock();
            assert_eq!(st.drawn_previews.from_disk, 0);
            assert_eq!(st.drawn_previews.held(), (0, 0));
            assert!(st.preview.is_none());
        }
        assert_eq!(kept_on_disk(&dir, old_key).unwrap().as_ref(), png.as_ref());
        // Whether the hardware test runner supplies another adapter or another device of the
        // same adapter, its new request reads precisely that renderer's valid PNG.
        if old_key != new_key {
            keep_on_disk(&dir, new_key, &png);
        }
        assert_eq!(draw_owner_row(&s, brush.clone()).unwrap(), expected);
        assert_eq!(draw_owner_row(&s, brush).unwrap(), expected);
        {
            let st = s.shared.lock();
            assert_eq!((st.drawn_previews.found, st.drawn_previews.missed, st.drawn_previews.from_disk), (1, 0, 1));
            assert!(st.preview.is_none());
        }
        assert_eq!(kept_on_disk(&dir, old_key).unwrap().as_ref(), png.as_ref());
        assert_eq!(kept_on_disk(&dir, new_key).unwrap().as_ref(), png.as_ref());
        owner_cleanup(&s, &dir);
    }

    #[test]
    fn native_brush_preview_foreign_kept_canvas_is_not_reused_and_renderer_bytes_are_separated() {
        use crate::drawn_previews::{disk_key, disk_key_on, look_key};
        let (s, a, b, dir) = preview_owner_session("foreign");
        // Keep the old preview physically resident until the foreign-device take is exercised.
        let _pending = super::PreviewPending::new(&s.shared);
        let brush = Brush { hardness: 0.82, ..Brush::round_pen() };
        let other = Brush { hardness: 0.22, ..Brush::round_pen() };
        let raw = look_key(&other);
        let other_renderer = disk_key_on(raw, "independent alternate renderer namespace in the fixture");
        let b_key = disk_key(raw, &b);
        assert_ne!(other_renderer, b_key);
        let (marker, wrong) = owner_marker();
        let old_bytes = draw_owner_row(&s, brush.clone()).unwrap();
        let old_canvas = s.shared.lock().preview.as_ref().unwrap().0.id();
        // draw_without_window also assigns the active GPU for an offscreen read. Independently
        // of cleanup on replacement, the actual kept canvas carries the device that created it.
        {
            let mut st = s.shared.lock();
            st.gpu = Some(b.clone());
            st.drawn_previews.keep(other_renderer, Arc::clone(&marker));
        }
        if disk_key(look_key(&brush), &a) == disk_key(look_key(&brush), &b) {
            let drawn = s.shared.lock().drawn_previews.missed;
            assert_eq!(draw_owner_row(&s, brush).unwrap(), old_bytes);
            assert_eq!(s.shared.lock().drawn_previews.missed, drawn, "valid same-renderer CPU bytes still kept");
        }
        let new_bytes = draw_owner_row(&s, other.clone()).unwrap();
        assert_ne!(new_bytes, wrong, "an unrelated renderer's PNG is not reused");
        {
            let mut st = s.shared.lock();
            let (canvas, _, owner) = st.preview.as_ref().unwrap();
            assert_ne!(canvas.id(), old_canvas);
            assert!(b.owns_device(owner));
            // The exact unrelated packed bytes were not overwritten or mistaken for this brush.
            assert_eq!(st.drawn_previews.find(other_renderer).unwrap().as_ref(), marker.as_ref());
        }
        owner_assert_disk(&dir, b_key, &new_bytes);
        assert_eq!(draw_owner_row(&s, other).unwrap(), new_bytes);
        assert_eq!((a.errors(), b.errors()), (0, 0));
        owner_cleanup(&s, &dir);
    }

    /// #558: a chosen brush's pictures drawn in the background (and the next brushes' ahead of
    /// their rows) run on all the cores but two at once, however their drawing shares itself out
    /// (each picture's rows side by side within the pictures side by side), so the interface's
    /// thread and the render thread keep a core each; on more than one where there are four cores
    /// or more, and drawn all the same. Must fail with them drawn on every core (as they were:
    /// the pictures side by side on every core, each sharing its rows out again over them all).
    #[test]
    fn a_chosen_brush_s_pictures_are_drawn_in_the_background_on_all_the_cores_but_two() {
        let shelf = crate::brush_library::LibrarySet::shipped(&crate::stock_library::shipped());
        // undrawn copies of the stock brushes' pictures (others' tests may have drawn theirs)
        let pictures: Vec<menrva_engine::brush::Pixels> = shelf
            .iter()
            .flat_map(|s| &s.brushes)
            .flat_map(|b| [&b.shape.source, &b.grain.source])
            .flatten()
            .filter_map(|source| source.pixels.twin())
            .take(24)
            .collect();
        assert_eq!(pictures.len(), 24);
        let started = std::time::Instant::now();
        let ((), most) = menrva_engine::par::counting_threads(|| super::draw_in_background(&pictures));
        let cores = menrva_engine::par::cores();
        println!(
            "24 pictures drawn in the background in {} ms, on {most} threads at once at most ({cores} cores)",
            started.elapsed().as_millis()
        );
        assert!(pictures.iter().all(menrva_engine::brush::Pixels::is_drawn), "every one drawn");
        assert!(most <= cores.saturating_sub(2).max(1), "{most} threads at once on {cores} cores");
        if cores >= 4 {
            assert!(most >= 2, "{most} at once");
        }
        assert_eq!(super::background_threads(), cores.saturating_sub(2).max(1));
    }

    /// A 2 GB tablet keeps 97 of the library's 530 x 162 strokes (32 MB), a 3 GB one 146, an 8 GB
    /// one 390; a 1 GB one still a few screens' worth (48), and none past 400.
    #[test]
    fn the_library_keeps_strokes_by_the_device_s_memory() {
        const GB: u64 = 1 << 30;
        let kept = |gb: f64| super::brush_previews_kept((gb * GB as f64) as u64, 530, 162);
        assert_eq!([kept(1.0), kept(2.0), kept(3.0), kept(8.0), kept(64.0)], [48, 97, 146, 390, 400]);
        let held = |n: u32| u64::from(n) * 530 * 162 * 4;
        assert!(held(kept(2.0)) <= 2 * GB / 64, "{} MB", held(kept(2.0)) >> 20);
        assert_eq!(super::brush_previews_kept(0, 0, 0), 48);
    }

    /// Hovering, the cursor fills as the brush would paint at its estimated pressure: a brush whose
    /// opacity follows the pressure fills faintly at 44% and the picture shows through (#332),
    /// one whose size does fills less of the cursor, one that follows neither fills it all at the
    /// opacity painted with; a brush whose Hover fill is None fills nothing.
    #[test]
    fn the_hover_fill_is_the_stamp_at_the_brushs_estimated_pressure() {
        let s = CanvasSession::new(64, 64);
        let set = |settings: &[(&str, f32)]| {
            s.studio_begin();
            for &(key, value) in settings {
                s.set_studio_setting(key.into(), value);
            }
            s.studio_end(true);
            s.hover_fill()
        };
        assert_eq!(set(&[("hover_fill", 0.0)]), None);
        let plain =
            set(&[("hover_fill", 1.0), ("hover_pressure", 0.44), ("pressure_size", 0.0), ("pressure_opacity", 0.0)]);
        assert_eq!(plain, Some(super::HoverFill { size: 1.0, opacity: 1.0 }));
        let fading = set(&[("pressure_opacity", 1.0)]).unwrap_or(super::HoverFill { size: 0.0, opacity: 1.0 });
        assert!(fading.opacity < 0.6 && fading.opacity > 0.1 && fading.size == 1.0, "{fading:?}");
        // pressed harder in the estimate, stronger
        let harder = set(&[("hover_pressure", 0.9)]).unwrap_or(fading);
        assert!(harder.opacity > fading.opacity + 0.2, "{harder:?} against {fading:?}");
        let thinning = set(&[("pressure_opacity", 0.0), ("pressure_size", 1.0), ("hover_pressure", 0.44)])
            .unwrap_or(super::HoverFill { size: 1.0, opacity: 0.0 });
        assert!(thinning.size < 0.7 && thinning.opacity == 1.0, "{thinning:?}");
        eprintln!("hover fill: plain {plain:?}, by opacity {fading:?} (at 90% {harder:?}), by size {thinning:?}");
    }

    /// The eraser and the smudge lay no colour: their hovering cursor isn't filled with the colour
    /// painted with (a black disc stood over the picture as the eraser hovered, #424), though their
    /// brush's Hover fill says All; the brush painting with it is.
    #[test]
    fn the_eraser_and_the_smudge_hover_with_no_fill_of_the_colour() {
        let s = CanvasSession::new(64, 64);
        for tool in [crate::ToolKind::Paint, crate::ToolKind::Erase, crate::ToolKind::Smudge] {
            s.set_tool(tool);
            s.studio_begin();
            s.set_studio_setting("hover_fill".into(), 2.0);
            s.studio_end(true);
            let painting = tool == crate::ToolKind::Paint;
            assert_eq!(s.hover_fill().is_some(), painting, "{tool:?}");
            let look = s.cursor_look(64, 0, 0).expect("the canvas is free");
            assert_eq!(look.fill.is_some(), painting, "{tool:?}");
            assert_eq!(look.stamp.is_some(), painting, "{tool:?}");
            assert_eq!(look.stamp_key != 0, painting, "{tool:?}");
        }
    }

    /// The brush cursor's look is read without waiting on the canvas: while a frame holds it (a
    /// stroke being laid), the read gives way at once and the pen's moves go on (they stalled
    /// behind each frame, five reads every tenth of a second, and the cursor and the strokes
    /// stuttered, #424); free, it is what the reads that wait give, its shape and stamp sent again
    /// only when they change.
    #[test]
    fn the_cursor_look_never_waits_on_a_frame_holding_the_canvas() {
        use std::time::{Duration, Instant};
        let s = CanvasSession::new(64, 64);
        s.set_tool(crate::ToolKind::Paint);
        s.studio_begin();
        s.set_studio_setting("hover_fill".into(), 2.0);
        s.studio_end(true);
        let look = s.cursor_look(256, 0, 0).expect("the canvas is free");
        let info = s.info();
        assert!((look.diameter - info.brush_diameter * info.zoom).abs() < 1e-3, "{} {info:?}", look.diameter);
        assert_eq!(look.outline, s.current_brush_setting("cursor_outline".into()).round() as i32);
        assert_eq!(look.shape.clone().unwrap_or_default(), s.brush_outline());
        assert_eq!(look.fill, s.hover_fill());
        assert!(look.side >= 2 && look.side <= 256, "{}", look.side);
        assert_eq!(look.stamp.as_deref(), Some(&s.brush_stamp(look.side)[..]));
        // named as had: nothing sent again
        let again = s.cursor_look(256, look.shape_key, look.stamp_key).expect("the canvas is free");
        assert_eq!((again.shape, again.stamp), (None, None));
        assert_eq!((again.shape_key, again.stamp_key), (look.shape_key, look.stamp_key));
        // what it costs each move, at the cursor's every move as it rereads
        let t = Instant::now();
        for _ in 0..200 {
            let _ = s.cursor_look(256, look.shape_key, look.stamp_key);
        }
        let each = t.elapsed() / 200;
        assert!(each < Duration::from_millis(2), "{each:?} a read");
        // a frame holding the canvas
        let (held, go) = (std::sync::mpsc::channel(), std::sync::mpsc::channel::<()>());
        let holder = {
            let (s, held) = (Arc::clone(&s), held.0);
            std::thread::spawn(move || {
                let _st = s.shared.lock();
                let _ = held.send(());
                let _ = go.1.recv_timeout(Duration::from_secs(5));
            })
        };
        held.1.recv_timeout(Duration::from_secs(5)).expect("the frame holds the canvas");
        let t = Instant::now();
        let busy = s.cursor_look(256, 0, 0);
        let quick = t.elapsed();
        assert!(busy.is_none());
        assert!(quick < Duration::from_millis(20), "{quick:?}");
        // the reads it stands for each waited out the frame
        let waiter = {
            let s = Arc::clone(&s);
            std::thread::spawn(move || {
                let t = Instant::now();
                let _ = s.info();
                t.elapsed()
            })
        };
        std::thread::sleep(Duration::from_millis(100));
        let _ = go.0.send(());
        holder.join().expect("the frame ends");
        let waited = waiter.join().expect("the read ends");
        assert!(waited >= Duration::from_millis(90), "{waited:?}");
        // and free again, read again
        assert!(s.cursor_look(256, look.shape_key, look.stamp_key).is_some());
        eprintln!(
            "cursor look: {each:?} a read free; {quick:?} while a frame held the canvas, where a read that waits took {waited:?}"
        );
    }

    #[test]
    fn a_supplied_quick_look_is_kept_until_a_studio_edit_is_saved() {
        let s = CanvasSession::new(64, 64);
        let rgba = [10, 50, 90, 255].repeat(16 * 16);
        use menrva_engine::brushfile::{Pictures, write_set};
        let brush = Brush::round_pen();
        let original = crate::project::rgba_png(16, 16, &rgba);
        let pictures = Pictures {
            shape_png: &[],
            grain_png: None,
            metallic_png: None,
            roughness_png: None,
            thumbnail_png: &original,
            author_png: None,
            signature_png: None,
            secondary: None,
        };
        let bytes = write_set("Quick Look test", &[(&brush, "Sample", pictures)], |i| format!("brush-{i}"));
        let set = s.import_brushes(bytes).unwrap();
        let index = 0;
        assert!(s.select_brush(set, index));
        let png = || s.brush_preview(set, index, 16, 16).map(|preview| preview.rgba);
        let size = || s.set_studio_setting("preview_size".into(), 0.81);
        assert_eq!(png().as_ref(), Some(&rgba));

        // changed in the studio, its preview follows the change (the studio's Preview card shows
        // it on the desktop and the iPad), and cancelled, it shows its own picture again
        s.studio_begin();
        assert_eq!(png().as_ref(), Some(&rgba));
        size();
        assert_ne!(png().as_ref(), Some(&rgba));
        s.studio_end(false);
        assert_eq!(png().as_ref(), Some(&rgba));

        s.studio_begin();
        size();
        s.studio_reset();
        s.studio_end(true);
        assert_eq!(png().as_ref(), Some(&rgba));

        s.studio_begin();
        size();
        s.studio_end(true);
        assert!(s.shared.lock().library[set as usize].brushes[index as usize].thumbnail.is_none());
        assert_ne!(png().as_ref(), Some(&rgba));
        if s.prepare_offscreen() {
            assert!(png().is_some(), "saving a change draws a new preview");
        }
    }

    /// The studio's Preview card (the desktop and the iPad draw it with `brush_preview`) follows the
    /// brush open in the studio as it changes, and shows it as it was once the studio is cancelled.
    /// (For a while it showed the brush as it was when the studio opened, whatever was changed.)
    #[test]
    fn the_studio_s_preview_card_follows_its_brush_s_changes() {
        let s = CanvasSession::new(64, 64);
        if !s.prepare_offscreen() {
            return;
        }
        let b = s.current_brush();
        let png = || s.brush_preview(b.set, b.index, 265, 81).map(|p| p.rgba);
        let before = png();
        assert!(before.is_some());
        s.studio_begin();
        s.set_studio_setting("preview_size".into(), 0.1);
        let small = png();
        s.set_studio_setting("preview_size".into(), 0.9);
        let big = png();
        assert!(small.is_some() && big.is_some());
        assert_ne!(small, big, "the card follows the change");
        s.studio_end(false);
        assert_eq!(png(), before, "cancelled, as it was");
    }

    /// Bundled pictures for every brush of the library as it ships, in an archive put together as
    /// the release's (the `stock_quick_looks` example) is, by each brush's place: each a colour of
    /// its own (its place in the library), drawn by `drawn_by`.
    fn quick_look_archive(s: &CanvasSession, drawn_by: &str) -> (&'static [u8], usize) {
        use menrva_engine::zip::{Ready, ZipWriter};
        let mut archive = ZipWriter::new();
        archive.add("preview-key", drawn_by.as_bytes());
        let mut count = 0;
        for set in s.brush_library() {
            for brush in set.brushes {
                let png = crate::project::rgba_png(16, 16, &quick_look_colour(count).repeat(16 * 16));
                let name = format!("{}/{}/QuickLook/Thumbnail.png", brush.set, brush.index);
                archive.add_ready(&name, Ready::of(&png, false));
                count += 1;
            }
        }
        let bytes: &'static [u8] = Vec::leak(archive.finish());
        (bytes, count)
    }

    /// The colour of the `n`th brush's picture in [`quick_look_archive`].
    fn quick_look_colour(n: usize) -> [u8; 4] {
        [(n % 251) as u8, (n / 251) as u8, 77, 255]
    }

    /// The library's stock brushes open with the pictures bundled for them, none drawn, each its
    /// own: an archive put together as the release's is (drawn by the release's own code just
    /// before it is built, so by this build). Tests never use the archive kept beside the code:
    /// that is the build's it was drawn by, and stops being this build's at any change to the code
    /// (see `drawn_previews::drawn_here`).
    #[test]
    fn bundled_quick_looks_open_without_drawing() {
        let s = CanvasSession::new(64, 64);
        let (bytes, count) = quick_look_archive(&s, env!("PROCRAFT_PREVIEW_KEY"));
        let archive = crate::drawn_previews::drawn_here(bytes).expect("this build's archive");
        crate::drawn_previews::TEST_ARCHIVE.set(Some(Box::leak(Box::new(archive))));
        let mut n = 0;
        for set in s.brush_library() {
            for brush in set.brushes {
                let shown = s.brush_preview(brush.set, brush.index, 16, 16).map(|p| p.rgba);
                assert_eq!(shown, Some(quick_look_colour(n).repeat(16 * 16)), "{}", brush.name);
                n += 1;
            }
        }
        crate::drawn_previews::TEST_ARCHIVE.set(None);
        assert_eq!((n, count), (598, 598), "the library as it ships");
        assert_eq!(s.shared.lock().drawn_previews.missed, 0);
    }

    /// Pictures another build drew (the archive kept beside the code, once that code has changed)
    /// aren't shown: the brushes draw their own, as this build draws them.
    #[test]
    fn quick_looks_drawn_by_another_build_are_drawn_anew() {
        let s = CanvasSession::new(64, 64);
        let (bytes, _) = quick_look_archive(&s, "0123456789abcdef");
        assert!(crate::drawn_previews::drawn_here(bytes).is_none(), "another build's archive");
        assert!(crate::drawn_previews::drawn_here(b"not an archive").is_none());
        assert!(crate::drawn_previews::drawn_here(&[]).is_none());
        let b = s.current_brush();
        if s.prepare_offscreen() {
            assert!(s.brush_preview(b.set, b.index, 16, 16).is_some());
            assert_eq!(s.shared.lock().drawn_previews.missed, 1, "drawn");
        }
    }

    /// The clear 1 × 1 stand-in for a preview a set file holds where none could be drawn as it was
    /// written (Lasso fill's set, written with no GPU: Discord, 12-04) shows the brush's stroke, not
    /// nothing; read from a set file, the brush has no preview of its own.
    #[test]
    fn a_set_file_s_stand_in_preview_shows_the_stroke_drawn() {
        let stand_in = crate::project::rgba_png(1, 1, &[0, 0, 0, 0]);
        assert!(crate::brush_files::own_thumbnail_pixels(&stand_in).is_none());
        // a picture of its own, clear or a single pixel of colour, stays
        assert!(crate::brush_files::own_thumbnail_pixels(&crate::project::rgba_png(16, 16, &[0; 1024])).is_some());
        assert!(crate::brush_files::own_thumbnail_pixels(&crate::project::rgba_png(1, 1, &[9, 9, 9, 255])).is_some());
        let set = crate::plugin_file::tests::fill_brushes_file();
        let (_, read) = menrva_engine::brushfile::read_set(&set).unwrap();
        let brushes: Vec<Brush> = read.iter().map(crate::brush_files::brush_from).collect();
        assert_eq!(brushes.len(), 6);
        assert!(brushes.iter().all(|b| b.thumbnail.is_none()), "a stand-in kept as the brush's own preview");
        let mut brush = Brush::round_pen();
        brush.thumbnail = Some(Arc::from(stand_in));
        let s = CanvasSession::new(64, 64);
        if s.prepare_offscreen() {
            let shown = s.drawn_preview(brush, 106, 32).unwrap();
            assert!(shown.rgba.chunks(4).any(|p| p.get(3).is_some_and(|&a| a > 0)), "a blank preview");
        }
    }

    #[test]
    fn a_transparent_quick_look_is_used_as_supplied() {
        let s = CanvasSession::new(64, 64);
        let mut brush = Brush::round_pen();
        let transparent = vec![0; 16 * 16 * 4];
        brush.thumbnail = Some(Arc::from(crate::project::rgba_png(16, 16, &transparent)));
        assert_eq!(s.drawn_preview(brush, 16, 16).unwrap().rgba, transparent);
    }

    /// The canvas the sample strokes are drawn on stays while a stroke waits for its turn behind
    /// another's (another artwork's here, held longer than the canvas is kept with none asked for),
    /// and goes a moment after the last has ended: let go of while one waited, the next was drawn
    /// on a canvas made again.
    #[test]
    fn the_strokes_canvas_stays_while_a_stroke_waits_its_turn() {
        use std::time::{Duration, Instant};
        let s = CanvasSession::new(64, 64);
        if !s.prepare_offscreen() {
            return;
        }
        let kept = |s: &CanvasSession| s.shared.lock().preview.is_some();
        assert!(s.drawn_preview(Brush::round_pen(), 106, 32).is_some());
        assert!(kept(&s), "kept for the next");
        let (stayed, drawn) = {
            let turn = super::PREVIEWS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
            let asking = std::thread::spawn({
                let s = Arc::clone(&s);
                // (another look: drawn, not found kept)
                move || s.drawn_preview(Brush { hardness: 0.5, ..Brush::round_pen() }, 106, 32).is_some()
            });
            std::thread::sleep(super::PREVIEW_CANVAS_KEPT + Duration::from_secs(1));
            let stayed = kept(&s);
            drop(turn);
            (stayed, asking.join().unwrap_or(false))
        };
        let ended = Instant::now();
        assert!(stayed, "let go of while a stroke waited its turn");
        assert!(drawn, "drawn once its turn came");
        while kept(&s) {
            assert!(ended.elapsed() < Duration::from_secs(30), "still kept after {:?}", ended.elapsed());
            std::thread::sleep(Duration::from_millis(20));
        }
        // (from its end, a moment after the turn came)
        assert!(ended.elapsed() >= Duration::from_millis(1500), "let go of after {:?}", ended.elapsed());
    }

    /// Where the time of each stock brush's sample stroke goes, drawn for the first time: its
    /// pictures drawn, the GPU's drawing and reading back, packing it to be kept, unpacking it and
    /// fitting it into the row. Prints each part and the slowest strokes; `PACE=0` draws unpaced.
    /// Bound: what is done round the GPU's drawing (packing, unpacking, fitting) under half of it.
    /// `cargo test -p menrva-core --lib --release where_a_sample_stroke_s_time_goes -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn where_a_sample_stroke_s_time_goes() {
        use std::time::{Duration, Instant};
        let Some(s) = crate::tests::session(64, 64) else { return };
        let all: Vec<(u32, u32)> =
            s.brush_library().iter().flat_map(|set| set.brushes.iter().map(|b| (b.set, b.index))).collect();
        let (cw, ch) = (menrva_engine::preview::CANVAS.0 as u32, menrva_engine::preview::CANVAS.1 as u32);
        let gpu = s.shared.lock().gpu.clone().unwrap();
        let mut doc = menrva_engine::document::Document::new(cw, ch);
        doc.background_visible = false;
        let pace = std::env::var("PACE").map_or(true, |v| v != "0");
        let mut canvas = menrva_gpu::Canvas::new(&gpu, &doc).unwrap();
        canvas.pace(pace);
        let mut parts = [Duration::ZERO; 7];
        let mut png_bytes = 0usize;
        let mut slow: Vec<(f64, String)> = Vec::new();
        let whole = Instant::now();
        for &(set, index) in &all {
            let mut timed = |part: usize, at: Instant| parts[part] += at.elapsed();
            let at = Instant::now();
            let brush = s.library_brush_to_preview(|_| Some((set as usize, index as usize))).unwrap();
            let _ = crate::drawn_previews::look_key(&brush);
            timed(0, at);
            let at = Instant::now();
            super::draw_pictures(&brush);
            timed(1, at);
            let at = Instant::now();
            let rgba = s.draw_preview(&brush, None, &gpu, &mut canvas, &mut doc).unwrap();
            slow.push((at.elapsed().as_secs_f64() * 1000.0, brush.name.clone()));
            canvas.let_go_of_work_past(&gpu, super::PREVIEW_WORK_KEPT);
            canvas.let_go_of_full_images();
            timed(2, at);
            let at = Instant::now();
            let (png, shown) = crate::drawn_previews::packed(cw, ch, rgba);
            let png = png.unwrap();
            png_bytes += png.len();
            timed(3, at);
            let at = Instant::now();
            assert!(crate::drawn_previews::unpacked(cw, ch, &png).as_deref() == Some(&shown[..]));
            timed(4, at);
            let at = Instant::now();
            let _ = menrva_engine::preview::fit(&shown, 530, 162);
            timed(5, at);
        }
        let n = all.len() as f64;
        let ms = |d: Duration| d.as_secs_f64() * 1000.0;
        println!("{} stock brushes' strokes in {:.0} ms (paced {pace}):", all.len(), ms(whole.elapsed()));
        for (name, d) in
            ["the brush and its look", "its pictures", "drawn and read back", "packed", "unpacked", "fitted"]
                .iter()
                .zip(parts)
        {
            println!("  {name:24} {:7.0} ms, {:6.2} ms each", ms(d), ms(d) / n);
        }
        println!("  packed {} KB, {:.1} KB each", png_bytes >> 10, png_bytes as f64 / n / 1024.0);
        slow.sort_by(|a, b| b.0.total_cmp(&a.0));
        let median = slow.get(slow.len() / 2).map_or(0.0, |s| s.0);
        println!("  drawing: median {median:.1} ms; slowest {:?}", slow.iter().take(6).collect::<Vec<_>>());
        let round = parts[3] + parts[4] + parts[5];
        assert!(round < parts[2] / 2, "round the drawing {:.0} ms, the drawing {:.0} ms", ms(round), ms(parts[2]));
    }
}
