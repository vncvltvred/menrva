//! Read-only counterpart to the paint controls and science studio. Serialise
//! with DocumentWorker's exclusive commands. Never route through frame_source.
//! One Client binds one inspector and one studio until either is replaced.

use crate::{
    colour_panel::ColourIntent,
    document_session::{HostWork, Phase, Snapshot, Stamp},
    paint_controls::{self, Intent},
};
use menrva_core::ToolKind;
use std::sync::{
    Arc, Weak,
    mpsc::{self, Receiver, SyncSender, TryRecvError},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Colour,
    Brush,
}

/// Choose the reference by its original index. The optional point is already
/// in canvas pixels. ScienceStudio validates it against the live material.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Focus {
    pub panel: Panel,
    pub reference_index: u32,
    pub chosen_pixel: Option<[u32; 2]>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    Busy,
    Stale,
    Cancelled,
    Unavailable,
    Exhausted,
}

impl std::fmt::Display for Refusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Busy => "Finish the current action before inspecting paint.",
            Self::Stale => "The document or study source changed. Reopen the inspector.",
            Self::Cancelled => "The inspector closed.",
            Self::Unavailable => "The canvas or study channel is unavailable.",
            Self::Exhausted => "The inspector has reached its request limit. Reopen it.",
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Binding {
    stamp: Stamp,
    revision: u64,
    layer: Option<u64>,
    tool: ToolKind,
    extent: [u32; 2],
}

impl Binding {
    fn read(snapshot: &Snapshot, work: HostWork) -> Result<Self, Refusal> {
        let busy = &snapshot.busy;
        if snapshot.phase != Phase::Active {
            return Err(Refusal::Stale);
        }
        if busy.canvas_error.is_some() || !snapshot.canvas_made {
            return Err(Refusal::Unavailable);
        }
        if work != HostWork::Settled
            || busy.queued != (0, 0)
            || busy.returned_actions != 0
            || busy.input_unsettled
            || busy.editor_open
            || !busy.export_stage.is_empty()
        {
            return Err(Refusal::Busy);
        }
        Ok(Self {
            stamp: snapshot.stamp,
            revision: snapshot.revision,
            layer: snapshot.current_layer.as_ref().map(|l| l.0),
            tool: snapshot.tool,
            extent: [snapshot.width, snapshot.height],
        })
    }
}

// Only the client holds a strong reference. A remount with the same stamp,
// revision and inspector number cannot take delivery for its predecessor.
struct Tag {
    client: Weak<()>,
    binding: Binding,
    turn: u64,
}

impl Tag {
    fn follows(&self, client: &Weak<()>, binding: Binding, turn: u64) -> bool {
        self.client.ptr_eq(client) && self.binding == binding && turn.checked_add(1) == Some(self.turn)
    }

    fn check(&self, snapshot: &Snapshot, work: HostWork) -> Result<(), Refusal> {
        if self.client.strong_count() == 0 {
            return Err(Refusal::Cancelled);
        }
        if Binding::read(snapshot, work)? != self.binding {
            return Err(Refusal::Stale);
        }
        Ok(())
    }
}

enum Operation {
    Open(Focus, SyncSender<paint_controls::Request>),
    Inspect(paint_controls::Request),
    Study,
}

/// Move exactly once into the matching worker command. No session, pixels
/// or executable closure can be supplied by a caller.
pub struct Request {
    tag: Tag,
    operation: Operation,
}

pub struct Client {
    identity: Arc<()>,
    binding: Binding,
    pending: bool,
    turn: u64,
    inspector: Receiver<paint_controls::Request>,
}

impl Client {
    pub fn open(snapshot: &Snapshot, work: HostWork, focus: Focus) -> Result<(Self, Box<Request>), Refusal> {
        let binding = Binding::read(snapshot, work)?;
        let (sender, inspector) = mpsc::sync_channel(1);
        let mut client = Self { identity: Arc::new(()), binding, pending: false, turn: 0, inspector };
        let request = client.issue(Operation::Open(focus, sender))?;
        Ok((client, request))
    }

    pub fn pending(&self) -> bool {
        self.pending
    }

    /// Drop both controls too. An already claimed read may still finish.
    pub fn cancel(self) {
        drop(self);
    }

    fn ready(&self, snapshot: &Snapshot, work: HostWork) -> Result<(), Refusal> {
        if self.pending {
            return Err(Refusal::Busy);
        }
        if Binding::read(snapshot, work)? != self.binding {
            return Err(Refusal::Stale);
        }
        Ok(())
    }

    fn issue(&mut self, operation: Operation) -> Result<Box<Request>, Refusal> {
        self.turn = self.turn.checked_add(1).ok_or(Refusal::Exhausted)?;
        self.pending = true;
        let tag = Tag { client: Arc::downgrade(&self.identity), binding: self.binding, turn: self.turn };
        Ok(Box::new(Request { tag, operation }))
    }

    /// Poll the inspector's own one-place channel, never another panel's.
    /// Call from the shell pump while idle. None issues no worker command.
    pub fn inspector(&mut self, snapshot: &Snapshot, work: HostWork) -> Result<Option<Box<Request>>, Refusal> {
        self.ready(snapshot, work)?;
        match self.inspector.try_recv() {
            Ok(request) => self.issue(Operation::Inspect(request)).map(Some),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err(Refusal::Unavailable),
        }
    }

    /// Only in response to this studio's StudyRequested. The bounded request
    /// is already in its Port. Never submit the sample a second time.
    pub fn study(&mut self, snapshot: &Snapshot, work: HostWork) -> Result<Box<Request>, Refusal> {
        self.ready(snapshot, work)?;
        self.issue(Operation::Study)
    }

    fn settle(&mut self, tag: Tag, snapshot: &Snapshot, work: HostWork) -> Result<(), Refusal> {
        if !self.pending || self.turn != tag.turn || !tag.client.ptr_eq(&Arc::downgrade(&self.identity)) {
            return Err(Refusal::Stale);
        }
        tag.check(snapshot, work)?;
        self.pending = false;
        Ok(())
    }
}

#[derive(Debug, PartialEq)]
enum Route {
    Preview(ColourIntent),
    AuthoringRequired,
}

// Exhaustively allow only the non-authoring arms of ColourPanel::apply.
// Even opening Brush Studio creates a reset point and can end a stroke.
fn route(panel: Panel, intent: Intent) -> Result<Route, Refusal> {
    match (panel, intent) {
        (Panel::Brush, Intent::Brush(_))
        | (Panel::Colour, Intent::Colour(ColourIntent::Apply | ColourIntent::ApplyClipped)) => {
            Ok(Route::AuthoringRequired)
        }
        (
            Panel::Colour,
            Intent::Colour(
                preview @ (ColourIntent::Browse(_)
                | ColourIntent::Swatch(_)
                | ColourIntent::Channel(..)
                | ColourIntent::Atlas(_)
                | ColourIntent::Notation(_)
                | ColourIntent::Conditions(_)
                | ColourIntent::Discard),
            ),
        ) => Ok(Route::Preview(preview)),
        (Panel::Brush, Intent::Colour(_)) | (Panel::Colour, Intent::Brush(_)) => Err(Refusal::Stale),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::brush_panel::BrushIntent;

    #[test]
    fn authoring_cannot_reach_preview() {
        for intent in [ColourIntent::Apply, ColourIntent::ApplyClipped] {
            assert_eq!(route(Panel::Colour, Intent::Colour(intent)), Ok(Route::AuthoringRequired));
        }
        for intent in [BrushIntent::BeginStudio, BrushIntent::Size(0.5), BrushIntent::Wet(None)] {
            assert_eq!(route(Panel::Brush, Intent::Brush(intent)), Ok(Route::AuthoringRequired));
            assert_eq!(route(Panel::Colour, Intent::Brush(intent)), Err(Refusal::Stale));
        }
    }

    #[test]
    fn preview_keeps_source_identity() {
        for intent in [
            ColourIntent::Atlas(16),
            ColourIntent::Notation("5R 5/6".into()),
            ColourIntent::Conditions(Default::default()),
            ColourIntent::Discard,
        ] {
            assert_eq!(route(Panel::Brush, Intent::Colour(intent.clone())), Err(Refusal::Stale));
            assert_eq!(route(Panel::Colour, Intent::Colour(intent.clone())), Ok(Route::Preview(intent)));
        }
    }
}

// Live reads below this point run only on the document owner.
use crate::{
    brush_panel::BrushPanel,
    colour_panel::{ColourError, ColourPanel},
    paint_controls::{BrushReadout, Pane},
    science_studio::{Host, HostError, Inputs, Port, Publication},
};
use menrva_core::{CanvasSession, Palettes, spectral_palette::PaletteId, wet_material::CureSettings};
use std::{marker::PhantomData, rc::Rc};

/// Accepted for display only. A refused edit still acknowledges the inspector
/// with its authoritative pane. Study errors remain in Publication::result.
pub enum Delivery {
    Opened { inspector: InspectorUpdate, submit: SyncSender<paint_controls::Request>, studio: Box<Port> },
    Inspected { inspector: InspectorUpdate, studio: Option<Box<Publication>> },
    Studied(Box<Publication>),
}

pub struct InspectorUpdate {
    pub revision: u64,
    pub pane: Pane,
    pub refusal: Option<PreviewError>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PreviewError {
    AuthoringRequired,
    Colour(ColourError),
}

impl std::fmt::Display for PreviewError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AuthoringRequired => f.write_str("Read-only study. Use the painting controls to make changes."),
            Self::Colour(e) => std::fmt::Display::fmt(e, f),
        }
    }
}

pub struct Reply {
    tag: Tag,
    result: Result<Delivery, Refusal>,
}

impl Client {
    /// Consume only a matching, current worker receipt before opening ingress.
    /// Every Err is terminal for this panel pair. Drop it and both channels.
    pub fn accept(&mut self, reply: Reply, snapshot: &Snapshot, work: HostWork) -> Result<Delivery, Refusal> {
        self.settle(reply.tag, snapshot, work)?;
        reply.result
    }
}

impl From<HostError> for Refusal {
    fn from(error: HostError) -> Self {
        match error {
            HostError::Detached => Self::Stale,
            HostError::Closed => Self::Unavailable,
            HostError::Exhausted => Self::Exhausted,
        }
    }
}

fn check_live(session: &CanvasSession, binding: Binding) -> Result<(), Refusal> {
    if !session.touch_input_quiescent()
        || session.touch_deadline().is_some()
        || session.studio_brush_id().is_some()
        || session.recolor_on()
        || session.arranging_pictures()
        || session.select_hover_mark()
    {
        return Err(Refusal::Busy);
    }
    let info = session.info();
    if info.error.is_some() || !session.canvas_made() {
        return Err(Refusal::Unavailable);
    }
    if session.edits() != binding.stamp.edits()
        || session.reopened_after_loss() != binding.stamp.recovery()
        || info.revision != binding.revision
        || info.tool != binding.tool
        || [info.width, info.height] != binding.extent
        || session.layers().into_iter().find(|l| l.current).map(|l| l.id) != binding.layer
    {
        return Err(Refusal::Stale);
    }
    Ok(())
}

// A brush, paint colour or wet preparation can change without a document edit.
struct PaintSource {
    target: menrva_core::NativeAtlasTarget,
    brush: BrushPanel,
    rgb: Vec<f32>,
    prepared: Option<PaletteId>,
    curing: Option<CureSettings>,
    bound: Option<(PaletteId, u64, u64, bool)>,
}

impl PaintSource {
    fn read(s: &Arc<CanvasSession>) -> Self {
        Self {
            target: s.native_atlas_target(),
            brush: BrushPanel::read(s),
            rgb: s.color(),
            prepared: s.wet_prepared_palette().map(|p| p.id()),
            curing: s.wet_cure_settings(),
            bound: s.bound_wet_material_info().map(|b| (b.palette.id(), b.revision, b.clock, b.aged)),
        }
    }

    fn matches(&self, other: &Self) -> bool {
        let (a, b) = (&self.brush, &other.brush);
        self.target == other.target
            && self.rgb == other.rgb
            && self.prepared == other.prepared
            && self.curing == other.curing
            && self.bound == other.bound
            && a.current == b.current
            && a.tool == b.tool
            && a.size == b.size
            && a.opacity == b.opacity
            && a.diameter == b.diameter
            && a.pressure == b.pressure
            && a.oil == b.oil
            && a.wet == b.wet
            && a.wet_label == b.wet_label
            && a.receipt == b.receipt
            && a.native_paper == b.native_paper
            && a.spectral == b.spectral
            && a.studio.is_none()
            && b.studio.is_none()
    }
}

struct Active {
    client: Weak<()>,
    binding: Binding,
    turn: u64,
    inspector_revision: u64,
    focus: Focus,
    colour: Result<ColourPanel, ColourError>,
    paint: PaintSource,
    host: Host,
    published: Publication,
}

impl Focus {
    fn inputs<'a>(
        self,
        session: &'a Arc<CanvasSession>,
        binding: Binding,
        colour: &'a Result<ColourPanel, ColourError>,
    ) -> Inputs<'a> {
        Inputs {
            session,
            token: binding.stamp.token(),
            colour: colour.as_ref().ok(),
            reference_index: self.reference_index,
            chosen_pixel: self.chosen_pixel,
        }
    }
}

impl Active {
    fn open(
        tag: &Tag,
        session: &Arc<CanvasSession>,
        focus: Focus,
        palettes: Option<&Arc<Palettes>>,
    ) -> (Self, Box<Port>) {
        let paint = PaintSource::read(session);
        let colour = ColourPanel::read(session, palettes);
        let (host, port) = Host::open(focus.inputs(session, tag.binding, &colour));
        let active = Self {
            client: tag.client.clone(),
            binding: tag.binding,
            turn: tag.turn,
            inspector_revision: tag.turn,
            focus,
            colour,
            paint,
            host,
            published: port.published().clone(),
        };
        (active, Box::new(port))
    }

    fn current(&self, session: &Arc<CanvasSession>, palettes: Option<&Palettes>) -> Result<(), Refusal> {
        // Host validates canvas pointer, profile including ICC identity, document,
        // material custody, reference stamps and the last captured optical cell.
        let inputs = self.focus.inputs(session, self.binding, &self.colour);
        if !self.host.current(inputs, &self.published) || !self.paint.matches(&PaintSource::read(session)) {
            return Err(Refusal::Stale);
        }
        if let Ok(panel) = &self.colour
            && let Some(page) = &panel.view().palette
            && !palettes.is_some_and(|p| {
                p.palette_count() == page.count && p.palette_info_at(page.index).as_ref() == Some(&page.row)
            })
        {
            return Err(Refusal::Stale);
        }
        Ok(())
    }

    fn inspector(&self, session: &CanvasSession, refusal: Option<PreviewError>) -> InspectorUpdate {
        let pane = match self.focus.panel {
            Panel::Colour => match &self.colour {
                Ok(panel) => Pane::Colour(Box::new(panel.view().clone())),
                Err(error) => Pane::Unavailable(error.to_string()),
            },
            Panel::Brush => {
                Pane::Brush(Box::new(BrushReadout::new(&self.paint.brush, BrushPanel::library(session).into())))
            }
        };
        InspectorUpdate { revision: self.inspector_revision, pane, refusal }
    }

    // A new atlas draft is legitimate. An unrelated source replacement during
    // a sample or a draft must not become the baseline for an earlier request.
    fn publish(&mut self, next: Publication) -> Result<Box<Publication>, Refusal> {
        let (before, after) = (self.published.available(), next.available());
        if before.document != after.document
            || before.sources != after.sources
            || before.extent != after.extent
            || before.chosen_pixel != after.chosen_pixel
        {
            return Err(Refusal::Stale);
        }
        self.published = next;
        Ok(Box::new(self.published.clone()))
    }

    fn inspect(&mut self, session: &Arc<CanvasSession>, request: paint_controls::Request) -> Result<Delivery, Refusal> {
        let intent = request.admit(self.binding.stamp.token(), self.inspector_revision).ok_or(Refusal::Stale)?;
        let refusal = match route(self.focus.panel, intent)? {
            Route::AuthoringRequired => Some(PreviewError::AuthoringRequired),
            Route::Preview(intent) => {
                let panel = self.colour.as_mut().map_err(|_| Refusal::Unavailable)?;
                panel.apply(session, intent).err().map(PreviewError::Colour)
            }
        };
        self.inspector_revision = self.turn;
        let studio = if refusal.is_none() {
            let inputs = self.focus.inputs(session, self.binding, &self.colour);
            let next = self.host.invalidate(inputs)?;
            Some(self.publish(next)?)
        } else {
            None
        };
        Ok(Delivery::Inspected { inspector: self.inspector(session, refusal), studio })
    }

    fn study(&mut self, session: &Arc<CanvasSession>) -> Result<Delivery, Refusal> {
        let inputs = self.focus.inputs(session, self.binding, &self.colour);
        let next = self.host.poll(inputs, true)?.ok_or(Refusal::Stale)?;
        Ok(Delivery::Studied(self.publish(next)?))
    }
}

/// Construct inside the existing worker factory. Rc confines this observer to
/// its owner thread. Retain neither artwork nor an independent palette store.
#[derive(Default)]
pub struct Owner {
    palettes: Option<Weak<Palettes>>,
    active: Option<Box<Active>>,
    local: PhantomData<Rc<()>>,
}

impl Owner {
    pub fn with_palettes(palettes: &Arc<Palettes>) -> Self {
        Self { palettes: Some(Arc::downgrade(palettes)), ..Self::default() }
    }

    pub fn clear(&mut self) {
        self.active = None;
    }

    /// Only the serialized DocumentSession callback may supply these paired
    /// values. Use a fresh snapshot and the combined UI and worker barrier.
    pub(crate) fn execute(
        &mut self,
        request: Request,
        snapshot: &Snapshot,
        session: &Arc<CanvasSession>,
        work: HostWork,
    ) -> Box<Reply> {
        let Request { tag, operation } = request;
        let result = self.run(&tag, operation, snapshot, session, work);
        if result.is_err() && self.active.as_ref().is_some_and(|a| a.client.ptr_eq(&tag.client)) {
            self.clear();
        }
        Box::new(Reply { tag, result })
    }

    fn run(
        &mut self,
        tag: &Tag,
        operation: Operation,
        snapshot: &Snapshot,
        session: &Arc<CanvasSession>,
        work: HostWork,
    ) -> Result<Delivery, Refusal> {
        tag.check(snapshot, work)?;
        check_live(session, tag.binding)?;
        let palettes = self.palettes.as_ref().and_then(Weak::upgrade);
        let result = if let Operation::Open(focus, submit) = operation {
            if self.active.as_ref().is_some_and(|a| a.client.strong_count() != 0) {
                return Err(Refusal::Busy);
            }
            let (active, studio) = Active::open(tag, session, focus, palettes.as_ref());
            let inspector = active.inspector(session, None);
            self.active = Some(Box::new(active));
            Delivery::Opened { inspector, submit, studio }
        } else {
            let active = self.active.as_deref_mut().ok_or(Refusal::Unavailable)?;
            if !tag.follows(&active.client, active.binding, active.turn) {
                return Err(Refusal::Stale);
            }
            active.current(session, palettes.as_deref())?;
            active.turn = tag.turn;
            match operation {
                Operation::Inspect(request) => active.inspect(session, request)?,
                Operation::Study => active.study(session)?,
                Operation::Open(..) => return Err(Refusal::Stale),
            }
        };
        self.active.as_ref().ok_or(Refusal::Unavailable)?.current(session, palettes.as_deref())?;
        check_live(session, tag.binding)?;
        tag.check(snapshot, work)?;
        Ok(result)
    }
}

#[cfg(test)]
#[test]
fn detached_messages_are_send() {
    fn crosses_worker<T: Send + 'static>() {}
    crosses_worker::<Request>();
    crosses_worker::<Reply>();
}

#[cfg(test)]
#[test]
fn reading_paint_preserves_it_and_detects_other_owners() {
    let session = CanvasSession::new(8, 8);
    let before = (session.edits(), session.color(), session.current_brush(), session.wet_material_receipt());
    let source = PaintSource::read(&session);
    let mut observed = PaintSource::read(&session);
    assert!(source.matches(&observed));
    assert!(!source.matches(&PaintSource::read(&CanvasSession::new(8, 8))));
    observed.brush.pressure = if source.brush.pressure == 0.0 { 1.0 } else { 0.0 };
    assert!(!source.matches(&observed));
    observed.brush.pressure = source.brush.pressure;
    observed.rgb.clear();
    assert!(!source.matches(&observed));
    assert_eq!(before, (session.edits(), session.color(), session.current_brush(), session.wet_material_receipt()));
}
