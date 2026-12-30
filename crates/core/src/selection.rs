//! Selections: shapes drawn on the window become a selection on the canvas, which painting keeps
//! inside, and which can be inverted, feathered, saved, filled or copied to a layer of its own.

use std::sync::Arc;

use menrva_engine::document::{LayerId, LayerKind};
use menrva_engine::geom::Vec2;
use menrva_engine::selection::{ColourFlood, Combine, Mask, feather_radius};
use menrva_gpu::FillPreview;

use crate::{CanvasSession, State};

/// How a new shape joins the selection there is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum SelectionJoin {
    Add,
    Remove,
}

impl From<SelectionJoin> for Combine {
    fn from(j: SelectionJoin) -> Combine {
        match j {
            SelectionJoin::Add => Combine::Add,
            SelectionJoin::Remove => Combine::Remove,
        }
    }
}

/// How the selection shows: bands over what is not selected, or what is selected tinted (while
/// selecting by colour) or covered (while its threshold is being dragged), or filled with the paint
/// colour on the current layer, in its place among the layers (Color Fill, which fills it as the
/// selection tool closes; bands while that layer can't be filled).
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum SelectionDisplay {
    Stripes,
    Tint,
    Fill,
    ColourFill,
}

/// Points around an ellipse drawn as a polygon.
const ELLIPSE_POINTS: usize = 128;

/// Exact session-coordinate owner and coverage of a retained mask.
/// The Arc gives a saved list entry its own identity even when two
/// entries have identical bytes. It also avoids recopying the deleted
/// mask into every history receipt.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct RetainedSelection {
    canvas: Option<u64>,
    pub(crate) mask: Arc<Mask>,
}

fn mask_fits(mask: &Mask, doc: &menrva_engine::document::Document) -> bool {
    (mask.width, mask.height) == (doc.width(), doc.height())
        && usize::try_from(u64::from(mask.width) * u64::from(mask.height)).ok() == Some(mask.data.len())
}

impl RetainedSelection {
    fn new(canvas: Option<u64>, mask: Mask) -> Self {
        Self { canvas, mask: Arc::new(mask) }
    }

    fn belongs(&self, canvas: Option<u64>, doc: &menrva_engine::document::Document) -> bool {
        self.canvas == canvas && mask_fits(&self.mask, doc) && !self.mask.is_empty()
    }
}

/// A kept selection deleted: exact canvas history owner, step and
/// original list position, with the saved entry's own identity.
pub(crate) struct SavedSelectionStep {
    canvas: u64,
    step: u64,
    index: usize,
    saved: RetainedSelection,
}

/// How many deleted kept selections can come back by undo. When the
/// oldest payload goes, its exact native history boundary goes too.
const MOST_SAVED_SELECTION_STEPS: usize = 64;

/// The source pixels read by Automatic selection. Automatic preserves the legacy choice.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Enum)]
pub enum WandSource {
    #[default]
    Automatic,
    ActiveLayer,
    ReferenceLayer,
}

impl WandSource {
    fn layer(self, current: LayerId, reference: Option<LayerId>) -> Option<LayerId> {
        match self {
            Self::Automatic => Some(reference.unwrap_or(current)),
            Self::ActiveLayer => Some(current),
            Self::ReferenceLayer => reference,
        }
    }
}

/// Optional wand controls; gap size is measured in canvas pixels.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct WandOptions {
    pub source: WandSource,
    pub gap: u32,
}

/// While a colour selection's threshold is dragged: the layer it goes by (the current one, or
/// the reference layer when another is it), read once as the drag began at the artwork's
/// `revision` then, and measured from where it began.
pub(crate) struct ColourSource {
    layer: LayerId,
    revision: u64,
    pixels: Vec<u8>,
    flood: ColourFlood,
}

impl State {
    /// A native history owner, including the actual retained crop and
    /// model texture canvases. A disposed or recreated canvas cannot
    /// advertise an old owner's numbered step.
    fn saved_selection_history_canvas(&self, owner: u64) -> Option<&menrva_gpu::Canvas> {
        self.canvas
            .as_deref()
            .into_iter()
            .chain(self.crop_undo.as_ref().map(|(c, _)| c.as_ref()))
            .chain(self.crop_redo.as_ref().map(|(c, _, _)| c.as_ref()))
            .find(|c| c.id() == owner)
            .or_else(|| self.scene.as_ref()?.saved_selection_canvas(owner))
    }

    fn saved_selection_history_canvas_mut(&mut self, owner: u64) -> Option<&mut menrva_gpu::Canvas> {
        if self.canvas.as_deref().is_some_and(|c| c.id() == owner) {
            return self.canvas.as_deref_mut();
        }
        if let Some((c, _)) = self.crop_undo.as_mut().filter(|(c, _)| c.id() == owner) {
            return Some(c.as_mut());
        }
        if let Some((c, _, _)) = self.crop_redo.as_mut().filter(|(c, _, _)| c.id() == owner) {
            return Some(c.as_mut());
        }
        self.scene.as_mut()?.saved_selection_canvas_mut(owner)
    }

    fn prune_saved_selection_history(&mut self) {
        let mut receipts = std::mem::take(&mut self.saved_selection_steps);
        receipts.retain(|s| self.saved_selection_history_canvas(s.canvas).is_some_and(|c| c.keeps_step(s.step)));
        self.saved_selection_steps = receipts;
    }

    /// Make room for an already committed exact deletion. Never leave a
    /// native step advertising an Undo/Redo whose payload was dropped.
    /// A new branch has already dropped its redo, so prune first.
    fn make_saved_selection_history_room(&mut self) {
        self.prune_saved_selection_history();
        while self.saved_selection_steps.len() >= MOST_SAVED_SELECTION_STEPS {
            let Some(oldest) = self.saved_selection_steps.first() else { break };
            let (owner, step) = (oldest.canvas, oldest.step);
            if let Some(canvas) = self.saved_selection_history_canvas_mut(owner) {
                canvas.forget_history_through(step);
            }
            // Under the same State lock the exact step no longer exists.
            // Other receipts may have shared its dependent boundary.
            self.saved_selection_steps.remove(0);
            self.prune_saved_selection_history();
        }
    }

    /// Exact runtime-only payload receipts. A project save cannot
    /// serialize these session list entries; it may keep only native
    /// history steps nearer than each receipt's boundary. Do not
    /// interpret a historic step's display name as provenance.
    pub(crate) fn session_only_saved_selection_steps(&self) -> Vec<(u64, u64)> {
        self.saved_selection_steps.iter().map(|s| (s.canvas, s.step)).collect()
    }

    /// Undo or redo moved the canvas from `before` (the steps undo and redo would take then): a
    /// kept selection that step deleted comes back where it was, or goes again.
    pub(crate) fn follow_saved_selection_step(&mut self, before: (Option<u64>, Option<u64>)) {
        let Some((canvas, step, undone)) = self
            .canvas
            .as_ref()
            .and_then(|c| crate::scene3d::stepped(before, c).map(|(step, undone)| (c.id(), step, undone)))
        else {
            return;
        };
        let Some(found) = self.saved_selection_steps.iter().find(|s| s.canvas == canvas && s.step == step) else {
            return;
        };
        let position = self.saved_selections.iter().position(|s| Arc::ptr_eq(&s.mask, &found.saved.mask));
        if undone {
            if position.is_none() {
                let at = found.index.min(self.saved_selections.len());
                self.saved_selections.insert(at, found.saved.clone());
            }
        } else if let Some(at) = position {
            self.saved_selections.remove(at);
        }
    }

    /// Masks retained before a newly shown document received its first
    /// native canvas can be bound to that exact owner, never to a later
    /// replacement or a different-sized document.
    pub(crate) fn bind_retained_selection_canvas(&mut self, canvas: u64) {
        for saved in self.saved_selections.iter_mut().chain(self.last_selection.iter_mut()) {
            if saved.canvas.is_none() && mask_fits(&saved.mask, &self.doc) {
                saved.canvas = Some(canvas);
            }
        }
    }

    /// Shows the selection on the canvas (or none when nothing is selected).
    pub(crate) fn show_selection(&mut self) {
        // (version 2 plugins listening are told it changed, with the next frame)
        self.selection_version += 1;
        let mask = self.selection.as_ref().filter(|m| mask_fits(m, &self.doc) && !m.is_empty());
        if let (Some(canvas), Some(gpu)) = (self.canvas.as_mut(), self.gpu.as_ref()) {
            canvas.set_selection(gpu, mask.map(|m| m.data.as_slice()));
        }
        if mask.is_none() {
            self.selection = None;
        }
    }

    /// The selection as it is now becomes one undo step, called `name`, that puts `before` back.
    pub(crate) fn record_selection(&mut self, before: Option<Mask>, name: &str) {
        if self.selection.as_ref().is_some_and(|m| !mask_fits(m, &self.doc)) {
            self.selection = before;
            return;
        }
        // Even replacing a selection with the same bytes retires its feather owner. Callers
        // such as selecting layer contents and moving plugin items need this before the equality
        // shortcut below; the feather's own Done has already taken its base.
        self.feather_base = None;
        self.let_go_of_colour_drag();
        self.finish_stroke();
        self.settle_but_beside();
        if self.selection.as_ref().is_some_and(Mask::is_empty) {
            self.selection = None;
        }
        if self.selection.is_none() {
            self.settle_shapes();
        }
        if self.selection == before {
            return;
        }
        if let Some(mask) = self.selection.as_ref() {
            self.last_selection =
                Some(RetainedSelection::new(self.canvas.as_deref().map(menrva_gpu::Canvas::id), mask.clone()));
        }
        if self.selection.is_none() {
            crate::trail::note(crate::trail::Act::SelectionCleared, [0; 3]);
        } else {
            crate::trail::note_named(crate::trail::Act::Selection, crate::trail::Name::step(name), [0; 3]);
        }
        let coverage = self.selection.as_ref().map(|m| m.data.as_slice());
        if let (Some(canvas), Some(gpu)) = (self.canvas.as_mut(), self.gpu.as_ref()) {
            canvas.name_next_step(name);
            canvas.change_selection(gpu, &mut self.doc, coverage, before.map(|m| m.data));
            self.revision += 1;
        }
    }

    /// Whether layer `id` owns editable raster pixels. The same
    /// admission governs preview, direct Fill and Color Fill on close.
    fn fills_selected(&self, id: LayerId) -> bool {
        self.doc.layer(id).is_some_and(|l| matches!(l.kind, LayerKind::Paint | LayerKind::Mask) && !l.drawn_from_data())
            && !self.doc.is_locked(id)
    }

    /// How the selection shows now: as the app last set it, except that what a colour selection's
    /// threshold drag takes shows covered while it is dragged (filled with the paint colour, with
    /// Color Fill on). Decided here, once, so no look set and set back around each step of the
    /// drag shows between two frames: that flashed the canvas between two colours as it went.
    pub(crate) fn selection_display_now(&self) -> SelectionDisplay {
        match self.selection_display {
            SelectionDisplay::ColourFill => SelectionDisplay::ColourFill,
            _ if self.colour_source.is_some() => SelectionDisplay::Fill,
            display => display,
        }
    }

    /// What Color Fill shows while the selection tool is open: the paint colour filling what is
    /// selected on the current layer, in that layer's place among the others (those above it
    /// cover it), if the layer takes the fill. None otherwise.
    pub(crate) fn colour_fill_preview(&self) -> Option<FillPreview> {
        if self.selection_display != SelectionDisplay::ColourFill
            || self.selection.is_none()
            || self.transform.is_some()
        {
            return None;
        }
        let current = self.doc.current();
        let layer = self.doc.layer(current).filter(|_| self.fills_selected(current))?;
        Some(FillPreview {
            layer: current,
            colour: self.color.map(|c| c.clamp(0.0, 1.0)),
            alpha_lock: layer.alpha_lock,
        })
    }

    /// Fills the selection on the current layer with the paint colour, as one undo step (run at
    /// once); false if there is nothing selected or the layer can't be filled.
    pub(crate) fn fill_selected(&mut self) -> bool {
        let current = self.doc.current();
        if !self.fills_selected(current) {
            return false;
        }
        let Some(mask) = self.selection.clone() else { return false };
        // only what is selected changes
        let Some(rect) = crate::layer_ops::mask_rect(&mask) else { return false };
        let Some(mut pixels) = self.layer_part(current, rect) else { return false };
        // The read settles earlier queued work. A replaced current row,
        // selection or data-backed destination is no longer this Fill.
        if self.doc.current() != current || !self.fills_selected(current) || self.selection.as_ref() != Some(&mask) {
            return false;
        }
        let [r, g, b] = self.color.map(|c| c.clamp(0.0, 1.0));
        let alpha_lock = self.doc.layer(current).is_some_and(|l| l.alpha_lock);
        let mut changed = false;
        for (px, &m) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(&crate::layer_ops::mask_part(&mask, rect)) {
            if m == 0 {
                continue;
            }
            let before = *px;
            let [pr, pg, pb, pa] = px;
            // the colour over what is there, as much as is selected (only where there is paint,
            // with the alpha locked)
            let k = f32::from(m) / 255.0;
            let a = f32::from(*pa) / 255.0;
            let (cover, out_a) = if alpha_lock { (k * a, a) } else { (k, k + a * (1.0 - k)) };
            for (dst, src) in [(&mut *pr, r), (&mut *pg, g), (&mut *pb, b)] {
                *dst = to_byte(src * cover + f32::from(*dst) / 255.0 * (1.0 - k));
            }
            *pa = to_byte(out_a);
            changed |= *px != before;
        }
        // A valid fill can leave every quantized pixel as it was (for
        // example, alpha lock in an empty corner). A GPU raster write
        // would nevertheless record a step and dry a retained wet store.
        // Keep successful no-op admission for Color Fill closing the
        // selection, but do not create that raster edit.
        if !changed {
            return true;
        }
        let Some(canvas) = self.canvas.as_mut() else { return false };
        canvas.write_layer_part(current, rect, pixels);
        self.flush();
        self.revision += 1;
        true
    }

    /// Color Fill as the selection tool closes: what is selected is filled with the paint colour
    /// and the selection ends, as one undo step (undoing it brings the selection back). False if
    /// nothing is selected or the current layer can't be filled (the selection then stays).
    pub(crate) fn colour_fill_and_end(&mut self) -> bool {
        let current = self.doc.current();
        if self.selection.is_none() || !self.fills_selected(current) {
            return false;
        }
        let selection_version = self.selection_version;
        self.finish_stroke();
        self.settle();
        self.flush();
        if self.doc.current() != current || !self.fills_selected(current) || self.selection_version != selection_version
        {
            return false;
        }
        let steps = |st: &State| st.canvas.as_deref().map_or(0, menrva_gpu::Canvas::steps_made);
        let before = steps(self);
        if !self.fill_selected() {
            return false;
        }
        let made = self.canvas.as_deref().and_then(menrva_gpu::Canvas::undo_step).filter(|_| steps(self) > before);
        self.drop_selection_with_step(made);
        true
    }

    /// Lets go of the selection as part of step `made`, when that is the last step: undoing it
    /// brings the selection back with what it undoes. Otherwise as a step of its own.
    pub(crate) fn drop_selection_with_step(&mut self, made: Option<u64>) {
        self.finish_stroke();
        self.settle_but_beside();
        self.feather_base = None;
        let Some(before) = self.selection.take() else { return };
        self.settle_shapes();
        let folded = match (made, self.canvas.as_mut(), self.gpu.as_ref()) {
            (Some(made), Some(canvas), Some(gpu)) => {
                canvas.change_selection_with_step(gpu, &mut self.doc, None, Some(before.data.clone()), made)
            }
            _ => false,
        };
        if folded {
            self.revision += 1;
        } else {
            self.record_selection(Some(before), crate::message!("clear selection"));
        }
    }

    /// The freehand shapes not yet settled are settled as they joined: their paths, shown dashed
    /// while the selection tool is open, go. True if there were any.
    pub(crate) fn settle_shapes(&mut self) -> bool {
        self.selection_pending = None;
        !std::mem::take(&mut self.selection_outlines).is_empty()
    }

    /// `shape` joined to `selection` as `how` says.
    fn joined(selection: Option<Mask>, shape: &Mask, how: SelectionJoin) -> Option<Mask> {
        match (selection, how) {
            (Some(mut m), _) => {
                m.combine(shape, how.into());
                Some(m)
            }
            (None, SelectionJoin::Add) => Some(shape.clone()),
            (None, SelectionJoin::Remove) => None,
        }
    }

    /// The name of the undo step that joins a shape `how` to a selection, there `before` or not;
    /// `fresh` when it makes a new one.
    fn join_name(how: SelectionJoin, before: bool, fresh: &str) -> &str {
        match (how, before) {
            (SelectionJoin::Remove, _) => crate::message!("subtract from selection"),
            (SelectionJoin::Add, true) => crate::message!("add to selection"),
            (SelectionJoin::Add, false) => fresh,
        }
    }

    /// Joins `shape` to the selection; `record` makes it an undo step (otherwise it is only shown,
    /// as while a colour threshold is dragged).
    pub(crate) fn join(&mut self, shape: Mask, how: SelectionJoin, record: bool) {
        self.join_as(shape, how, record.then_some(crate::message!("draw selection")));
    }

    /// Joins `shape` to the selection as an undo step called `fresh` when it makes a new
    /// selection (named for adding or subtracting otherwise); none: only shown.
    pub(crate) fn join_as(&mut self, shape: Mask, how: SelectionJoin, fresh: Option<&str>) {
        self.feather_base = None;
        let before = self.selection.clone();
        match (self.selection.as_mut(), how) {
            (Some(m), _) => m.combine(&shape, how.into()),
            (None, SelectionJoin::Add) => self.selection = Some(shape),
            (None, SelectionJoin::Remove) => {}
        }
        if let Some(fresh) = fresh {
            let name = Self::join_name(how, before.is_some(), fresh);
            self.record_selection(before, name);
        } else {
            self.show_selection();
        }
    }

    /// A colour selection's threshold drag left unfinished (its touch lost) is over: the selection
    /// as it is now is the one there is.
    fn let_go_of_colour_drag(&mut self) {
        self.colour_source = None;
        self.selection_before = None;
    }

    /// A colour selection's threshold drag that will not end (its touch taken back) is taken back:
    /// the selection is again as it was before it. False if none was under way.
    pub(crate) fn take_back_colour_drag(&mut self) -> bool {
        self.colour_source = None;
        let Some(before) = self.selection_before.take() else { return false };
        self.selection = before;
        self.feather_base = None;
        self.show_selection();
        true
    }

    /// Takes the selection back from the canvas (after an undo or redo).
    pub(crate) fn sync_selection(&mut self) {
        self.let_go_of_colour_drag();
        let (w, h) = (self.doc.width(), self.doc.height());
        self.selection =
            self.canvas.as_ref().and_then(|c| c.selection()).map(|c| Mask { width: w, height: h, data: c.to_vec() });
        self.feather_base = None;
        // the shapes' paths no longer go with what is selected
        self.settle_shapes();
    }

    /// The canvas pixel under window point (`x`, `y`), if there is one: through the view, or on a
    /// shown model the texel of the texture set painted on.
    pub(crate) fn window_texel(&self, x: f32, y: f32) -> Option<(u32, u32)> {
        if self.scene_shown() {
            return self.scene_texel(x, y);
        }
        let p = self.view?.screen_to_canvas(Vec2::new(x, y))?;
        let (w, h) = (self.doc.width() as f32, self.doc.height() as f32);
        (p.x >= 0.0 && p.y >= 0.0 && p.x < w && p.y < h).then_some((p.x as u32, p.y as u32))
    }

    /// Window points to canvas points.
    fn to_canvas_points(&self, window: &[Vec2]) -> Option<Vec<Vec2>> {
        let view = self.view?;
        window.iter().map(|&p| view.screen_to_canvas(p).filter(|c| c.is_finite())).collect()
    }
}

#[uniffi::export]
impl CanvasSession {
    /// A rectangle (or with `ellipse`, the ellipse in it) between window points (`x0`, `y0`) and
    /// (`x1`, `y1`) joins the selection. Drawn on the window, so it turns with the view.
    pub fn select_shape(&self, ellipse: bool, x0: f32, y0: f32, x1: f32, y1: f32, join: SelectionJoin) {
        let (a, b) = (Vec2::new(x0, y0), Vec2::new(x1, y1));
        let window: Vec<Vec2> = if ellipse {
            let (c, r) = (a.lerp(b, 0.5), (b - a) * 0.5);
            (0..ELLIPSE_POINTS)
                .map(|i| {
                    let t = i as f32 / ELLIPSE_POINTS as f32 * std::f32::consts::TAU;
                    Vec2::new(c.x + r.x * t.cos(), c.y + r.y * t.sin())
                })
                .collect()
        } else {
            vec![a, Vec2::new(b.x, a.y), b, Vec2::new(a.x, b.y)]
        };
        self.select_window_polygon(&window, join, crate::message!("draw selection"), false);
    }

    /// The polygon through window points `points` (x, y pairs) joins the selection.
    pub fn select_polygon(&self, points: Vec<f32>, join: SelectionJoin) {
        let window: Vec<Vec2> = points.as_chunks::<2>().0.iter().map(|&[x, y]| Vec2::new(x, y)).collect();
        self.select_window_polygon(&window, join, crate::message!("draw selection"), true);
    }

    /// The freehand path closed through window points `points` joins the selection: as
    /// [`Self::select_polygon`], its step called "close selection" when it makes a new one.
    pub(crate) fn close_polygon(&self, points: Vec<f32>, join: SelectionJoin) {
        let window: Vec<Vec2> = points.as_chunks::<2>().0.iter().map(|&[x, y]| Vec2::new(x, y)).collect();
        self.select_window_polygon(&window, join, crate::message!("close selection"), true);
    }

    /// Sets Automatic selection's non-destructive controls; a previous unfinished preview must
    /// not survive a change of sampling or closure. Reapplying identical options is a no-op.
    pub fn set_wand_options(&self, source: WandSource, gap: u32) {
        let mut st = self.shared.lock();
        let options = WandOptions { source, gap: gap.min(menrva_engine::selection::MAX_WAND_GAP) };
        if st.wand_options != options {
            st.wand_options = options;
            if st.take_back_colour_drag() {
                self.shared.frame(&mut st);
            }
        }
    }

    pub fn wand_options(&self) -> WandOptions {
        self.shared.lock().wand_options
    }

    /// False when the explicit Reference Layer choice has no designated reference to sample.
    pub fn wand_has_reference(&self) -> bool {
        self.shared.lock().doc.reference().is_some()
    }

    /// Selects by colour: the pixels of the current layer (or of the reference layer, when another
    /// layer is it, as ColorDrop reads) joined to window point (`x`, `y`) whose colour is within
    /// `threshold` (0..1) of its colour join the selection. While `live` (the
    /// threshold being dragged) each call replaces the last one's shape; the last call is not live.
    pub fn select_by_colour(&self, x: f32, y: f32, threshold: f32, join: SelectionJoin, live: bool) {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let Some(seed) = st.window_texel(x, y) else { return };
        let (w, h) = (st.doc.width(), st.doc.height());
        let current = st.doc.current();
        let options = st.wand_options;
        let Some(layer) = options.source.layer(current, st.doc.reference()) else {
            // An explicitly requested reference must not silently become the active layer.
            if st.take_back_colour_drag() {
                self.shared.frame(st);
            }
            return;
        };
        // the layer is read and measured from the seed once for the whole drag: kept while it is
        // still the layer to go by and nothing has changed since
        let (pixels, flood) = match st.colour_source.take() {
            Some(kept) if kept.layer == layer && kept.revision == st.revision => {
                let flood = (kept.flood.seed() == seed).then_some(kept.flood);
                (kept.pixels, flood)
            }
            _ => {
                // what a drag left unfinished showed goes, as it was never kept
                if let Some(before) = st.selection_before.take() {
                    st.selection = before;
                    st.feather_base = None;
                }
                let Some(px) = st.layer_pixels(layer) else { return };
                st.selection_before = Some(st.selection.clone());
                (px, None)
            }
        };
        let Some(flood) = flood.or_else(|| {
            let flood = ColourFlood::with_gap(w, h, &pixels, seed, options.gap)?;
            if live {
                flood.work_out_reach();
            }
            Some(flood)
        }) else {
            if st.take_back_colour_drag() {
                self.shared.frame(st);
            }
            return;
        };
        let shape = flood.mask(threshold);
        let before = st.selection_before.clone().flatten();
        st.selection = before.clone();
        if live {
            st.join(shape, join, false);
            let revision = st.revision;
            st.colour_source = Some(ColourSource { layer, revision, pixels, flood });
        } else {
            // the drag ends: one step from before it
            st.join(shape, join, false);
            st.selection_before = None;
            st.record_selection(before, crate::message!("Automatic Selection"));
        }
        self.shared.frame(st);
    }

    /// Selection mask visibility, 0..1 (a quarter by default).
    pub fn set_selection_visibility(&self, visibility: f32) {
        let mut st = self.shared.lock();
        st.selection_visibility = if visibility.is_finite() { visibility.clamp(0.0, 1.0) } else { 0.25 };
        self.shared.frame(&mut st);
    }

    /// Brush scaling: relative to the screen (true) or to the canvas.
    pub fn set_brush_scaling(&self, on_screen: bool) {
        self.shared.lock().brush_on_screen = on_screen;
    }

    pub fn set_selection_display(&self, display: SelectionDisplay) {
        let mut st = self.shared.lock();
        st.selection_display = display;
        self.shared.frame(&mut st);
    }

    /// Selects what was not selected, and the other way round.
    pub fn select_invert(&self) {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let (w, h) = (st.doc.width(), st.doc.height());
        let before = st.selection.clone();
        let mut m = st.selection.take().unwrap_or_else(|| Mask::empty(w, h));
        st.feather_base = None;
        // the shapes waiting are settled first, as they joined
        st.settle_shapes();
        m.invert();
        st.selection = Some(m);
        st.record_selection(before, crate::message!("invert"));
        self.shared.frame(st);
    }

    /// Softens the selection's edges by `amount` (0..1, the feather popover's): each call feathers
    /// the selection as it was before the first, until the selection is changed some other way.
    /// A big selection takes a while, so the canvas is let go of meanwhile (a host may call this
    /// off its main thread, one call at a time); a selection changed some other way meanwhile
    /// stays as it was changed.
    pub fn select_feather(&self, amount: f32) {
        let Some((base, mut room)) = self.begin_feather() else { return };
        let mut m = copy_feather_mask(&base);
        m.feather_in(feather_radius(amount), &mut room);
        self.publish_feather(&base, m, room);
    }

    /// The feather's slider let go of: the line where the selection fades out goes.
    pub fn select_feather_let_go(&self) {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        if std::mem::take(&mut st.feather_edge) {
            self.shared.frame(st);
        }
    }

    /// The feather popover closed: its feathering becomes one undo step.
    pub fn select_feather_done(&self) {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        st.feather_edge = false;
        if let Some((base, _)) = st.feather_base.take() {
            // Usually the host has drained its slider queue, so take the original allocation.
            // If a worker still holds that immutable base, copy it once for undo; the worker
            // can no longer publish to the owner removed above.
            let before = Arc::try_unwrap(base).unwrap_or_else(|base| copy_feather_mask(&base));
            st.record_selection(Some(before), crate::message!("feather"));
            self.shared.frame(st);
        }
    }

    /// Selects nothing (painting goes anywhere again).
    pub fn select_none(&self) {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let before = st.selection.take();
        st.feather_base = None;
        st.record_selection(before, crate::message!("clear selection"));
        self.shared.frame(st);
    }

    pub fn has_selection(&self) -> bool {
        self.shared.lock().selection.is_some()
    }

    /// The paths of the freehand shapes joined to the selection and not yet settled, each closed
    /// (canvas pixels, x and y in turn), to show dashed over the canvas while the selection tool
    /// is open: gone once they are settled (see [`CanvasSession::settle_selection_shapes`]), as
    /// the tool closes, the selection goes or is loaded, or a step is undone or redone.
    pub fn selection_outlines(&self) -> Vec<Vec<f32>> {
        let st = self.shared.lock();
        st.selection_outlines.iter().map(|path| path.iter().flat_map(|p| [p.x, p.y]).collect()).collect()
    }

    /// Add or Remove tapped in the selection tool (`join`), or another way of selecting chosen
    /// (the join as it is): the freehand shapes not yet settled are joined to the selection that
    /// way, as one undo step if they had joined the other way, and their dashed paths go. True if
    /// the selection or the paths changed.
    pub fn settle_selection_shapes(&self, join: SelectionJoin) -> bool {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let pending = st.selection_pending.take();
        let paths = std::mem::take(&mut st.selection_outlines);
        if paths.is_empty() {
            return false;
        }
        if let Some((before, _)) = pending.filter(|(_, joined)| *joined != join) {
            let (w, h) = (st.doc.width(), st.doc.height());
            let had = before.is_some();
            let mut selection = before;
            for path in &paths {
                selection = State::joined(selection, &Mask::polygon(w, h, path), join);
            }
            let now = std::mem::replace(&mut st.selection, selection.filter(|m| !m.is_empty()));
            st.feather_base = None;
            st.record_selection(now, State::join_name(join, had, crate::message!("draw selection")));
        }
        self.shared.frame(st);
        true
    }

    /// The selection last made selected again, as one undo step ("reload selection"), as a long
    /// press on the selection tool's button does: after it was let go of (deselected, filled with
    /// Color Fill as the tool closed) it comes back. True if there was one to reload (the app says
    /// so); one still selected stays as it is.
    pub fn reload_selection(&self) -> bool {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let canvas = st.canvas.as_deref().map(menrva_gpu::Canvas::id);
        let Some(last) = st.last_selection.as_ref().filter(|m| m.belongs(canvas, &st.doc)) else { return false };
        if st.selection.as_ref() == Some(last.mask.as_ref()) {
            return true;
        }
        let before = st.selection.replace(last.mask.as_ref().clone());
        st.feather_base = None;
        st.settle_shapes();
        st.record_selection(before, crate::message!("reload selection"));
        self.shared.frame(st);
        true
    }

    /// Keeps the selection to load again later; returns how many are kept.
    pub fn save_selection(&self) -> u32 {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        // the shapes waiting are settled, as they joined
        if st.settle_shapes() {
            self.shared.frame(st);
        }
        if let Some(m) = st.selection.as_ref().filter(|m| mask_fits(m, &st.doc) && !m.is_empty()).cloned() {
            let owner = st.canvas.as_deref().map(menrva_gpu::Canvas::id);
            st.saved_selections.push(RetainedSelection::new(owner, m));
        }
        u32::try_from(st.saved_selections.len()).unwrap_or(u32::MAX)
    }

    /// Makes a kept selection the selection again.
    pub fn load_selection(&self, index: u32) -> bool {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let owner = st.canvas.as_deref().map(menrva_gpu::Canvas::id);
        let Some(saved) = st.saved_selections.get(index as usize).filter(|m| m.belongs(owner, &st.doc)) else {
            return false;
        };
        let before = st.selection.replace(saved.mask.as_ref().clone());
        st.feather_base = None;
        st.settle_shapes();
        st.record_selection(before, crate::message!("load selection"));
        self.shared.frame(st);
        true
    }

    /// Deletes a kept selection, as an undo step ("delete selection") that brings it back.
    pub fn delete_saved_selection(&self, index: u32) {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let index = index as usize;
        let Some(saved) = st.saved_selections.get(index).cloned() else { return };
        let Some(owner) = st.canvas.as_deref().map(menrva_gpu::Canvas::id) else { return };
        st.finish_stroke();
        st.settle_but_beside();
        st.flush();
        let Some(index) = st.saved_selections.iter().position(|s| Arc::ptr_eq(&s.mask, &saved.mask)) else { return };
        let Some(canvas) = st.canvas.as_mut().filter(|c| c.id() == owner) else { return };
        let made = canvas.steps_made();
        canvas.record_outside_change(crate::message!("delete selection"));
        st.flush();
        let Some(step) = st
            .canvas
            .as_deref()
            .filter(|c| c.id() == owner && c.steps_made() > made)
            .and_then(|c| c.undo_step().filter(|&step| step == c.steps_made()))
        else {
            return;
        };
        // Publish only once the exact native step exists, and retire
        // old payloads together with their actual history boundaries.
        st.make_saved_selection_history_room();
        st.saved_selections.remove(index);
        st.saved_selection_steps.push(SavedSelectionStep { canvas: owner, step, index, saved });
        st.revision += 1;
        self.shared.frame(st);
    }

    /// A kept selection as a small picture fitting `max_width` × `max_height`: white where it
    /// selects, black where it does not.
    pub fn saved_selection_thumbnail(
        &self,
        index: u32,
        max_width: u32,
        max_height: u32,
    ) -> Option<crate::layers::ThumbnailImage> {
        let st = self.shared.lock();
        let m = &st.saved_selections.get(index as usize)?.mask;
        let (w, h) = (m.width.max(1) as f32, m.height.max(1) as f32);
        let scale = (max_width.max(1) as f32 / w).min(max_height.max(1) as f32 / h);
        let (tw, th) = (((w * scale).round() as u32).max(1), ((h * scale).round() as u32).max(1));
        let mut rgba = Vec::with_capacity((tw * th * 4) as usize);
        for y in 0..th {
            for x in 0..tw {
                // the mean of the mask pixels this one covers, sampled on a small grid
                let mut sum = 0u32;
                for sy in 0..3 {
                    for sx in 0..3 {
                        let mx = ((x as f32 + (sx as f32 + 0.5) / 3.0) / scale) as u32;
                        let my = ((y as f32 + (sy as f32 + 0.5) / 3.0) / scale) as u32;
                        let i =
                            (my.min(m.height.saturating_sub(1)) * m.width + mx.min(m.width.saturating_sub(1))) as usize;
                        sum += u32::from(m.data.get(i).copied().unwrap_or(0));
                    }
                }
                let v = (sum / 9) as u8;
                rgba.extend([v, v, v, 255]);
            }
        }
        Some(crate::layers::ThumbnailImage { width: tw, height: th, rgba })
    }

    pub fn saved_selection_count(&self) -> u32 {
        u32::try_from(self.shared.lock().saved_selections.len()).unwrap_or(u32::MAX)
    }

    /// Fills the selection on the current layer with the paint colour, as one undo step.
    pub fn fill_selection(&self) {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        if st.fill_selected() {
            self.shared.frame(st);
        }
    }

    /// Copies what is selected on the current layer to a new layer above it, made current;
    /// returns its id. The explicit action closes any still-open freehand
    /// path at this shared entry, even when a caller did not do so itself.
    pub fn copy_selection_to_layer(&self) -> Option<u64> {
        // A full document must refuse before even closing an open
        // freehand selection or settling unrelated pen/redo. Capture
        // the exact source and native canvas across the touch lock.
        let request = {
            let st = self.shared.lock();
            let current = st.doc.current();
            if !st.doc.has_room(1) || !st.doc.layer(current).is_some_and(|l| l.kind != LayerKind::Group) {
                return None;
            }
            (
                st.canvas.as_ref()?.id(),
                current,
                (st.doc.width(), st.doc.height()),
                st.doc.effective_raster_private(current)?,
            )
        };
        let admitted = |st: &State| {
            st.doc.has_room(1)
                && st.gpu.is_some()
                && st.canvas.as_ref().is_some_and(|c| c.id() == request.0)
                && st.doc.current() == request.1
                && (st.doc.width(), st.doc.height()) == request.2
                && st.doc.layer(request.1).is_some_and(|l| l.kind != LayerKind::Group)
                && st.doc.effective_raster_private(request.1) == Some(request.3)
        };
        // Touch state must be read before the canvas is held, as for
        // other selection actions. Existing host close calls remain
        // idempotent; a valid open lasso still closes on Copy.
        self.close_freehand();
        {
            let st = self.shared.lock();
            if !admitted(&st) || !st.selection.as_ref().is_some_and(|m| mask_fits(m, &st.doc) && !m.is_empty()) {
                return None;
            }
        }
        self.keep_text_and_fill();
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        if !admitted(st) {
            return None;
        }
        let mask = st.selection.as_ref().filter(|m| mask_fits(m, &st.doc) && !m.is_empty())?.clone();
        let rect = crate::layer_ops::mask_rect(&mask)?;
        let mut pixels = st.layer_part(request.1, rect)?;
        if !admitted(st) || st.selection.as_ref() != Some(&mask) {
            return None;
        }
        let coverage = crate::layer_ops::mask_part(&mask, rect);
        let count = (rect.width() as usize).checked_mul(rect.height() as usize)?;
        if coverage.len() != count || pixels.len() != count.checked_mul(4)? {
            return None;
        }
        for (px, &m) in pixels.as_chunks_mut::<4>().0.iter_mut().zip(&coverage) {
            let k = u16::from(m);
            for c in px.iter_mut() {
                *c = ((u16::from(*c) * k + 127) / 255) as u8;
            }
        }
        // Prepare a new exact row on disposable metadata. Its real
        // native texture must be installed successfully before the
        // document, history, or host-visible success can be published.
        let before = st.doc.clone();
        let mut next = before.clone();
        let id = next.add_layer();
        if id.0 == 0
            || before.layer(id).is_some()
            || next.current() != id
            || next.layer(id).is_none()
            || !next.set_private(id, request.3)
            || next.effective_raster_private(id) != Some(request.3)
        {
            return None;
        }
        let (canvas, gpu) = (st.canvas.as_mut()?, st.gpu.as_ref()?);
        #[cfg(test)]
        let refuse = REFUSE_SELECTION_COPY_UPLOAD.with(|f| f.replace(false));
        #[cfg(test)]
        if refuse {
            gpu.refuse_work(true);
        }
        let uploaded = canvas.upload_new_layer_part_proved(gpu, id, rect, &pixels);
        #[cfg(test)]
        if refuse {
            gpu.refuse_work(false);
        }
        if let Err(error) = uploaded {
            log::warn!("initializing a copied selection layer: {error}"); // i18n: literal
            return None;
        }
        let name = crate::message!("new layer");
        let had = before.layers().len();
        canvas.name_next_step(name);
        canvas.record_document_transition(before, &next);
        st.doc = next;
        // Retain the actual mask and its history, but settle its
        // consumed draft outlines only once the copy is genuine.
        st.settle_shapes();
        crate::layers::note_layers(name, had, &st.doc);
        st.revision += 1;
        self.shared.frame(st);
        Some(id.0)
    }
}

#[cfg(test)]
thread_local! {
    static REFUSE_SELECTION_COPY_UPLOAD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Refuse only the actual new destination producer, after a good
/// source read, in the native core Selection Copy regression.
#[cfg(test)]
pub(crate) fn refuse_selection_copy_upload_for_test() {
    REFUSE_SELECTION_COPY_UPLOAD.with(|f| f.set(true));
}

// Count only explicit mask payload copies in the feather owner, not the engine's blur scratch,
// renderer, or unrelated selection history allocations.
#[cfg(test)]
thread_local! {
    static FEATHER_MASK_COPIES: std::cell::Cell<(usize, usize)> = const { std::cell::Cell::new((0, 0)) };
}

#[inline]
fn copy_feather_mask(base: &Mask) -> Mask {
    let copied = base.clone();
    #[cfg(test)]
    FEATHER_MASK_COPIES.with(|counts| {
        let (copies, bytes) = counts.get();
        counts.set((copies + 1, bytes + copied.data.len()));
    });
    copied
}

impl CanvasSession {
    /// Get the immutable popover owner and reusable blur room while holding the canvas only
    /// briefly. The host serializes the slider calls as before. The output mask alone needs a
    /// full copy outside the lock; the Arc also identifies this particular popover base.
    fn begin_feather(&self) -> Option<(Arc<Mask>, Vec<f32>)> {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        // the selection as it was before the first, kept once (the shapes waiting settled)
        if st.feather_base.is_none() {
            if st.settle_shapes() {
                self.shared.frame(st);
            }
            st.feather_base = st.selection.as_ref().map(|m| (Arc::new(copy_feather_mask(m)), Vec::new()));
        }
        let (base, room) = st.feather_base.as_mut()?;
        Some((Arc::clone(base), std::mem::take(room)))
    }

    /// Accept a finished blur only for the same still-open owner. Another selection can have
    /// identical mask bytes; it must never acquire the older worker's output or scratch room.
    fn publish_feather(&self, base: &Arc<Mask>, m: Mask, room: Vec<f32>) -> bool {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let Some((_, kept)) = st.feather_base.as_mut().filter(|(now, _)| Arc::ptr_eq(now, base)) else {
            return false;
        };
        *kept = room;
        st.selection = Some(m);
        // while the slider is held, the line where it now fades out to a tenth shows
        st.feather_edge = true;
        st.show_selection();
        self.shared.frame(st);
        true
    }

    /// The polygon through `window` (window points) joins the selection `join`'s way, as an undo
    /// step called `fresh` when it makes a new one. A `freehand` shape waits to be settled while
    /// the selection tool is open, its path shown dashed (see
    /// [`CanvasSession::settle_selection_shapes`]); a rectangle or ellipse settles at once, and
    /// those waiting with it.
    fn select_window_polygon(&self, window: &[Vec2], join: SelectionJoin, fresh: &str, freehand: bool) {
        // (read before the canvas is held: the touches are held first where both are)
        let tool_open = self.selection_tool_open();
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let (shape, outline) = if st.scene_shown() {
            let Some(shape) = st.scene_mask(window) else { return };
            (shape, None)
        } else {
            let Some(points) = st.to_canvas_points(window) else { return };
            (Mask::polygon(st.doc.width(), st.doc.height(), &points), Some(points))
        };
        // shapes waiting that joined the other way are settled as they are first
        if st.selection_pending.as_ref().is_some_and(|(_, joined)| *joined != join) {
            st.settle_shapes();
        }
        // the selection before the first shape that waits
        let before = (freehand && tool_open && st.selection_pending.is_none()).then(|| st.selection.clone());
        st.join_as(shape, join, Some(fresh));
        let waits = freehand && tool_open && st.selection.is_some();
        match outline.filter(|_| waits) {
            // its path shows dashed while the tool is open, until it is settled
            Some(points) => {
                if let Some(before) = before {
                    st.selection_pending = Some((before, join));
                }
                st.selection_outlines.push(points);
            }
            None => {
                st.settle_shapes();
            }
        }
        self.shared.frame(st);
    }

    /// A colour selection being slid is taken back with its touch, the selection again as it was
    /// and shown tinted; false if none was under way.
    pub(crate) fn take_back_colour_drag(&self) -> bool {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        if !st.take_back_colour_drag() {
            return false;
        }
        // (what the drag showed covered was only while it was dragged)
        if st.selection_display == SelectionDisplay::Fill {
            st.selection_display = SelectionDisplay::Tint;
        }
        self.shared.frame(st);
        true
    }
}

fn to_byte(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}

/// The selection for version 2 plugins (`plugin_host.rs`): read and set a rectangle of it at a time,
/// in canvas pixels, a byte a pixel (0 out, 255 in).
impl CanvasSession {
    /// The selection's bytes inside `rect` (wholly on the canvas), row by row; all 0 with none.
    pub(crate) fn plugin_selection_part(&self, rect: menrva_engine::geom::IRect) -> Vec<u8> {
        let st = self.shared.lock();
        match &st.selection {
            Some(mask) => crate::layer_ops::mask_part(mask, rect),
            None => vec![0; rect.width() as usize * rect.height() as usize],
        }
    }

    /// Sets the selection inside `rect` to `part` (its bytes, row by row), the rest as it was: one
    /// step undo takes back. False if `part` isn't the rectangle's size.
    pub(crate) fn plugin_write_selection(&self, rect: menrva_engine::geom::IRect, part: &[u8]) -> bool {
        let (w, h) = (rect.width() as usize, rect.height() as usize);
        if part.len() != w * h || rect.x0 < 0 || rect.y0 < 0 {
            return false;
        }
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let (width, height) = (st.doc.width(), st.doc.height());
        let mut mask = st.selection.clone().unwrap_or_else(|| Mask::empty(width, height));
        let (x0, y0, across) = (rect.x0 as usize, rect.y0 as usize, width as usize);
        for (row, from) in part.chunks_exact(w.max(1)).enumerate() {
            let at = (y0 + row) * across + x0;
            let Some(to) = mask.data.get_mut(at..at + w) else { return false };
            to.copy_from_slice(from);
        }
        let before = st.selection.take();
        st.feather_base = None;
        st.selection = Some(mask);
        st.record_selection(before, crate::message!("plugin selection"));
        self.shared.frame(st);
        true
    }

    /// The selection is `mask` (canvas sized; none: nothing selected): one step undo takes back.
    pub(crate) fn plugin_set_selection(&self, mask: Option<Mask>) {
        let mut guard = self.shared.lock();
        let st = &mut *guard;
        let before = st.selection.take();
        st.feather_base = None;
        st.selection = mask;
        st.record_selection(before, crate::message!("plugin selection"));
        self.shared.frame(st);
    }

    /// The box round what is selected, canvas pixels (x, y, width, height); none with nothing.
    pub(crate) fn plugin_selection_bounds(&self) -> Option<[u32; 4]> {
        self.shared.lock().selection.as_ref().and_then(Mask::bounds)
    }
}

#[cfg(test)]
mod feather_tests {
    use super::*;

    fn take_copies() -> (usize, usize) {
        FEATHER_MASK_COPIES.with(|counts| counts.replace((0, 0)))
    }

    /// The former per-step owner path (the kept mask was copied out of the lock, and copied again
    /// to blur). Exercise both paths in one native test with the exact same engine kernel.
    fn former_step(base: &Mask, amount: f32, room: &mut Vec<f32>) -> Mask {
        let snapshot = copy_feather_mask(base);
        let mut output = copy_feather_mask(&snapshot);
        output.feather_in(feather_radius(amount), room);
        output
    }

    #[test]
    fn native_feather_repeated_steps_copy_one_full_mask_and_preserve_exact_bytes() {
        const EDGE: u32 = 4096;
        const BYTES: usize = EDGE as usize * EDGE as usize;
        // No GPU required for this CPU owner test; do not allocate 4K renderer textures or let
        // another test's smaller global GPU edge limit silently turn it into a smaller witness.
        let s = CanvasSession::with_document(
            menrva_engine::document::Document::new(EDGE, EDGE),
            "feather copy fixture".to_owned(),
            Vec::new(),
        );
        let original = Mask::rect(EDGE, EDGE, Vec2::new(1950.25, 1940.5), Vec2::new(2075.5, 2060.25));
        assert_eq!(original.data.len(), BYTES);
        s.plugin_set_selection(Some(original.clone()));
        take_copies();

        s.select_feather(0.0);
        // One-time kept original plus one output; no extra snapshot copy.
        assert_eq!(take_copies(), (2, 2 * BYTES));
        assert!(s.shared.lock().selection.as_ref() == Some(&original));
        let owner = {
            let st = s.shared.lock();
            Arc::as_ptr(&st.feather_base.as_ref().unwrap().0)
        };

        let mut old_room = Vec::new();
        for amount in [0.04, 0.01, 0.15, 0.0, 0.025] {
            let expected = former_step(&original, amount, &mut old_room);
            assert_eq!(take_copies(), (2, 2 * BYTES), "former snapshot + output at {amount}");
            s.select_feather(amount);
            assert_eq!(take_copies(), (1, BYTES), "only the output at {amount}");
            let st = s.shared.lock();
            let (base, room) = st.feather_base.as_ref().unwrap();
            assert_eq!(Arc::as_ptr(base), owner);
            assert!(**base == original);
            assert!(st.selection.as_ref() == Some(&expected), "mask bytes at {amount}");
            assert_eq!(room.len(), old_room.len(), "identical blur scratch at {amount}");
        }

        s.select_feather_done();
        assert_eq!(take_copies(), (0, 0), "normal Done takes the unique immutable original");
        assert!(s.shared.lock().feather_base.is_none());
    }

    #[test]
    fn native_feather_equal_pixels_replacement_and_close_revoke_delayed_worker() {
        let s = CanvasSession::new(64, 64);
        let original = Mask::rect(64, 64, Vec2::new(13.25, 12.5), Vec2::new(43.5, 45.25));
        s.plugin_set_selection(Some(original.clone()));
        // Suspend the actual native worker in the unlocked interval. A different selection
        // with byte-for-byte equal coverage opens a new feather owner.
        let (old, mut old_room) = s.begin_feather().unwrap();
        let mut old_output = copy_feather_mask(&old);
        old_output.feather_in(feather_radius(0.20), &mut old_room);
        s.plugin_set_selection(Some(original.clone()));
        s.select_feather(0.03);
        s.select_feather_let_go();
        let (visible, version, scratch) = {
            let st = s.shared.lock();
            let (new, room) = st.feather_base.as_ref().unwrap();
            assert!(**new == *old, "the former equality gate would accept this stale result");
            assert!(!Arc::ptr_eq(new, &old));
            assert!(!room.is_empty());
            assert!(!st.feather_edge);
            (st.selection.clone(), st.selection_version, room.clone())
        };
        assert_ne!(visible.as_ref(), Some(&old_output), "stale and current results are different");
        assert!(!s.publish_feather(&old, old_output, old_room));
        {
            let st = s.shared.lock();
            assert_eq!(st.selection, visible);
            assert_eq!(st.selection_version, version);
            assert_eq!(&st.feather_base.as_ref().unwrap().1, &scratch);
            assert!(!st.feather_edge);
        }

        // Closing while a worker still holds the base must keep the current preview, transfer
        // the original into undo (one necessary copy in this exceptional shared-owner case),
        // and never admit that worker afterward.
        let (closing, mut closing_room) = s.begin_feather().unwrap();
        let mut closing_output = copy_feather_mask(&closing);
        closing_output.feather_in(feather_radius(0.11), &mut closing_room);
        take_copies();
        s.select_feather_done();
        assert_eq!(take_copies(), (1, original.data.len()), "closed base still shared by worker");
        assert!(!s.publish_feather(&closing, closing_output, closing_room));
        let st = s.shared.lock();
        assert!(st.feather_base.is_none());
        assert!(!st.feather_edge);
        assert_eq!(st.selection, visible);
    }

    #[test]
    fn stale_layer_coverage_keeps_existing_selection_feather_owner_and_redo() {
        use menrva_engine::document::LayerFilter;
        let s = crate::tests::session(96, 96).expect("native stale layer coverage requires GPU"); // i18n: literal
        let painted = s.layers()[0].id;
        s.set_color(1.0, 0.0, 0.0);
        assert!(s.fill_layer(painted));
        let mask = s.add_mask(painted).unwrap();
        let blank = s.add_layer();
        let group = s.combine_down(blank).unwrap();
        assert!(s.set_layer_locked(painted, true));
        let filter = s
            .change(crate::message!("new layer"), |d| {
                Some(d.add_filter_layer(LayerFilter::new("org.example.coverage.filter", []), "coverage.filter").0)
            })
            .unwrap();
        let original = Mask::rect(96, 96, Vec2::new(20.25, 18.5), Vec2::new(70.75, 75.0));
        let alternate = Mask::rect(96, 96, Vec2::new(8., 9.), Vec2::new(34., 40.));
        s.plugin_set_selection(Some(original.clone()));
        s.plugin_set_selection(Some(alternate));
        assert!(s.undo().is_some());
        let (base, mut room) = s.begin_feather().unwrap();
        let snapshot = || {
            let st = s.shared.lock();
            let canvas = st.canvas.as_ref().unwrap();
            (
                st.doc.clone(),
                st.selection.clone(),
                st.last_selection.clone(),
                st.selection_version,
                st.revision,
                canvas.history_at(),
                canvas.selection().map(|p| p.to_vec()),
            )
        };
        let before = snapshot();
        assert_eq!(before.1.as_ref(), Some(&original));
        assert_eq!(before.5.1, 1);
        assert_eq!(before.6.as_ref(), Some(&original.data));
        // Missing rows, group rows and filter-only rows have no
        // authority to clear the actual current mask or retire the
        // worker that belongs to its still-open feather popover.
        for id in [u64::MAX, group, filter] {
            assert!(!s.select_layer_contents(id));
            assert_eq!(snapshot(), before);
            let st = s.shared.lock();
            assert!(Arc::ptr_eq(&st.feather_base.as_ref().unwrap().0, &base));
        }
        let mut output = copy_feather_mask(&base);
        output.feather_in(feather_radius(0.1), &mut room);
        assert_ne!(output, original);
        assert!(s.publish_feather(&base, output.clone(), room));
        s.select_feather_done();
        let feathered = snapshot();
        assert_eq!(feathered.1.as_ref(), Some(&output));
        assert_eq!(feathered.5.0, before.5.0 + 1);
        assert_eq!(feathered.5.1, 0);

        // Genuine coverage of a locked paint row is still valid.
        // A genuinely blank ordinary row, unlike a missing/group/
        // filter row, remains valid and intentionally clears the mask.
        assert!(s.select_layer_contents(painted));
        let full = snapshot();
        assert!(full.1.as_ref().unwrap().data.iter().all(|&v| v == 255));
        assert_eq!(full.6.as_ref(), Some(&full.1.as_ref().unwrap().data));
        assert_eq!(full.5.0, feathered.5.0 + 1);
        assert!(s.select_layer_contents(blank));
        let empty = snapshot();
        assert!(empty.1.is_none() && empty.6.is_none());
        assert_eq!(empty.5.0, full.5.0 + 1);
        assert!(s.undo().is_some());
        assert_eq!(snapshot().1, full.1);
        assert!(s.redo().is_some());
        assert!(snapshot().1.is_none());
        // A real mask also has its own pixels and remains selectable.
        assert!(s.select_layer_contents(mask));
        let selected_mask = snapshot();
        assert_eq!(selected_mask.1, full.1);
        assert_eq!(selected_mask.5.0, empty.5.0 + 1);
        assert_eq!(s.shared.lock().gpu.as_ref().unwrap().errors(), 0);
    }

    #[test]
    fn native_feather_commit_has_one_undo_and_crop_or_layer_replacement_revokes_workers() {
        let s = crate::tests::session(96, 96).expect("native feather history needs a headless GPU");
        let original = Mask::rect(96, 96, Vec2::new(20.25, 18.5), Vec2::new(70.75, 75.0));
        s.plugin_set_selection(Some(original.clone()));
        let steps = || {
            let mut st = s.shared.lock();
            st.flush();
            st.canvas.as_ref().unwrap().steps_ahead()
        };
        let before = steps();
        for amount in [0.03, 0.15, 0.0, 0.08] {
            s.select_feather(amount);
            assert_eq!(steps(), before, "live amount must not make its own undo step");
        }
        let mut expected = original.clone();
        expected.feather(feather_radius(0.08));
        s.select_feather_done();
        assert_eq!(steps(), (before.0 + 1, 0));
        let check = |mask: &Mask| {
            let st = s.shared.lock();
            assert_eq!(st.selection.as_ref(), Some(mask));
            assert_eq!(st.canvas.as_ref().unwrap().selection(), Some(mask.data.as_slice()));
            assert_eq!(st.gpu.as_ref().unwrap().errors(), 0);
        };
        check(&expected);
        assert_eq!(s.undo().as_deref(), Some(crate::message!("feather")));
        check(&original);
        assert_eq!(s.redo().as_deref(), Some(crate::message!("feather")));
        check(&expected);

        s.select_none();
        let layer = s.layers()[0].id;
        assert!(s.fill_layer(layer));
        assert!(s.select_layer_contents(layer));
        let (previous, mut room) = s.begin_feather().unwrap();
        let mut output = copy_feather_mask(&previous);
        output.feather_in(feather_radius(0.1), &mut room);
        // select_layer_contents records a replacement from a separate source file. The new
        // selection is equal to the old one, so its undo equality shortcut is exercised.
        assert!(s.select_layer_contents(layer));
        {
            let st = s.shared.lock();
            assert!(st.selection.as_ref() == Some(previous.as_ref()));
            assert!(st.feather_base.is_none(), "the non-feather record path retires the owner");
        }
        assert!(!s.publish_feather(&previous, output, room));

        s.plugin_set_selection(Some(original));
        let (pre_crop, mut room) = s.begin_feather().unwrap();
        let mut output = copy_feather_mask(&pre_crop);
        output.feather_in(feather_radius(0.1), &mut room);
        assert!(s.crop_canvas(10.0, 10.0, 64.0, 60.0, 0.0, false, 0, 0));
        assert!(!s.publish_feather(&pre_crop, output, room));
        let st = s.shared.lock();
        assert_eq!((st.doc.width(), st.doc.height()), (64, 60));
        assert!(st.selection.is_none());
        assert!(st.feather_base.is_none());
    }
}
