# Real touch command routing

This increment classifies all 57 variants of the actual
`menrva_core::TouchCommand` without copying the enumeration. The match is
exhaustive: a new variant in the core breaks the experimental adapter's
compilation until it has a route. Every original command and payload is
borrowed from the existing dispatcher's retained batch; a route name is
diagnostic metadata, not a replacement action or an executable plugin ID.
The shipping desktop implementation is unchanged.

## Current capability boundary

`DirectCoreOnly` can execute three direct shared-core calls with the same
arguments as `desktop/src/ui.rs::commands`: `Fit` invokes
`CanvasSession::settle_to_fit`, and `RecolorMoved` / `RecolorTapped`
invoke the corresponding reticle methods. These calls are source-linked
but not runtime-verified by this increment. They require already-qualified
viewport state, active Recolor state where appropriate, and the serialized
core owner. A core void method may intentionally do nothing under its own
conditions, as in the desktop handler; this does not prove visible output.
No native host is instantiated by the shell.

The following list describes the remaining 54 commands: all are unavailable
to the direct-only host. A future host must provide exact per-command
capability checks and implement the complete effect before acknowledging it.

| Route | Exact variants | Desktop semantic dependencies |
| --- | --- | --- |
| History | Undo, Redo | `undo_by_person` / `redo_by_person` run plugin interception and completion; respect active crop, guide, transform and text editing, follow Munsell target, shape and model channel. Calling only core undo/redo would silently change behavior. |
| Document | ClearLayer, LayerSelect | `takes_changes` / notice for Clear; mesh/channel selection or layer picking and overlap popup for LayerSelect. |
| QuickMenu | Run, QuickMenu, QuickMenuAim, QuickMenuLetGo | Popup geometry and points conversion, exact aim and cancel/commit semantics, and `run_quick_by_person` plugin gate. |
| Plugin | RunPlugin | Native action-at-window-point execution, without reinterpreting the plugin key or dropping its data. |
| Panels | ToggleBars, CopyPaste, ShowColours, ShowBrushes, PanelFades, PanelTapped | Workspace visibility, clipboard menu and popover ownership. |
| Eyedropper | Pick, PickDone, PickCancel | Overlay read and sampled colour commitment, including tool transition or cancellation. |
| Shape | QuickShapeLast, ShapeSnapped, ShapeChanged, ShapeEnded | Read actual quickshape info, present notice, update editing overlay without losing the previous shape fallback. |
| StrokeNotice | StrokeEnded, StrokeTurned | Refresh shape if applicable; report why a non-text stroke was blocked and convey gesture controls/stroke-turned notices. |
| Cursor | Cursor, CursorGone, PenHovers | Real cursor visibility preferences, painting-outline state and genuine device context. Hide is explicit. |
| Text | TextLayer, TextTouched | Guarded rasterization prompt or actual text selection/edit setup. |
| Tool | ToolChanged | Library/tool state refresh. |
| Fill | PourAt, FillThreshold, PourEnd, Filled | Fill begin, live threshold slider, ordered commit/cancel, completion; see below. |
| Transform | TransformTouched, TransformMoved, TransformHeld, TransformLetGo, TransformNumeric | Preserve exact box/handle payloads and numeric-entry transitions. |
| Selection | SelectionDrag, SelectionThreshold, SelectionChanged | Drag/threshold UI, actual colour selection and final selection state. |
| Adjustment | AdjustChanged, AdjustMenu | Close layer/pencil controls and position adjustment menu. |
| Guide | GuideTouched, GuideNodeTapped | Close options; point deletion or reset affordances using exact point and coordinates. |
| FrameRead | ViewMoved, ViewSettles, BrushChanged, StrokeTool, FreehandChanged, GuideChanged, CropChanged, PicturesArranged | The desktop rereads corresponding state during its frame loop. A GPUI frame/readback/invalidation path must actually be wired; these are not automatic no-ops. |

The actual desktop functions are private to its UI; the experiment does not
import or alter them. Later extraction of toolkit-independent semantic
operations should preserve their plugin gates, document ownership and modal
state, with differential egui/GPUI tests before enabling a route.
In particular, `FillThreshold` updates the slider immediately but the
expensive fill is redone once per desktop frame at the last threshold.
`PourEnd { keep: true }` first flushes any pending threshold; cancellation
does not commit that work. `Filled` clears the pending threshold.
`SelectionThreshold` has its own frame-level coalescing and final "done"
semantics. A returned core call batch is not a desktop frame. Implement these
as a separate ordered transaction/flush protocol, not by marking the
intermediate commands Applied before pending effects can complete.

## Admission, cancellation and action receipts

The sink checks its original session's Weak identity, and the existing
dispatcher checks generation tokens. Its host receives the exact command
and the last-in-core-batch flag. Unsupported, foreign or demonstrably
unapplied commands are refused, leaving the current command and its suffix
in the dispatcher. An uncertain effect latches a fault in the sink and in
the dispatcher, preserving the batch without replay. No diagnostic contains
a substitute command; no extra action queue is introduced.
`drain_actions` executes at most 32 actions per scheduler pass (or a lower
caller limit), stops at the first refusal/fault, and never advances input.
Yield on budget exhaustion; wake a refused sink only after relevant host
readiness changes. Cancellation remains blocked by pending actions, even
if core contact state is already quiet. Do not enable a native tool/input
configuration that can generate unqualified commands: a refusal is fail
closed, not a functioning painting UI.

A real cross-thread GPUI integration will need a qualified asynchronous
action receipt protocol: a worker may enqueue one UI request tied to the
old session/token, await the UI's completed effect, and only then retire
that exact command. The current synchronous sink does **not** offer such a
protocol. Returning Applied merely because a UI task was enqueued, or
Refused after starting a side effect, risks lost commands or duplicates.
Until such a receipt path is implemented and proven, run only synchronous
qualified handlers on the serialized host that owns the effect. Do not
perform potentially blocking core calls on the GPUI event thread.

## Evidence and limits

The first four routing/sink tests cover exact supported/unavailable route
classification, foreign-session refusal, no-effect refusal, uncertain latch,
payload and batch-order preservation, and the scheduler cap and stopping
conditions. The external retention fixture injects a three-command batch from
a source-shaped test core; the actual adapter and dispatcher preserve a
refused command and its suffix, block subsequent input, retain terminal batch
ordering through cancel, and prevent uncertain action replay. The fixture
uses the current source's full enum, payload types and exact method
signatures, but synthetic method bodies. Neither this fixture nor the
independent previous bridge tests demonstrate actual painting, plugin
execution, UI delivery, a native runtime build or GPU output. The real-core
opt-in build and native host parity remain necessary.
