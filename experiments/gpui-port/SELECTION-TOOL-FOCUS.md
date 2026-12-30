# Selection tool: shared focus and worker custody

This replaces the local native-rendering recipe in SELECTION-TOOL.md. The
same five controls participate in the central panel contribution registry;
the earlier direct Request/Origin admission survives only as a test fixture.
There is no second native click, assistive action or keyboard activation
handler. The central root continues to own focus, keyboard press/release,
native FocusHandle identity and stale frame redemption.

## Mount and route

- The shell allocates a fresh globally unique OwnerEpoch for this actual
  Tools panel incarnation. Capture a View from its exact independently
  expected worker document Stamp and read sequence. Use its original
  publication as PanelStamp; do not generate another focus/presentation
  counter or remint a consumed value on repaint.
- Publish only if mounted as the Tools panel through
  selection_tool_focus::contribute; the shared Frame permits one Tools
  contribution (do not publish a second Tools panel while another is active).
  A hidden/unmounted pane contributes nothing. Disabled visible controls
  preserve meaningful semantic labels but contribute no action or handle.
- Use the same window Frame/NativeFocus install and bind path; obtain the
  actual BoundPanel and pass it to selection_tool_focus::native::render.
  Each row uses only the shared native decorator and its original central
  registry binding. The visual and semantic tab sequence are gap decrease,
  gap increase, Automatic, Active, Reference; stable ID values are unchanged.
- After the actual root redeems its native activation, take the central
  Activated<Captured<Stamp>> payload and call after_activation. The payload
  is a sealed original domain option action independent of input modality.
  HostIntent::Activate has no input-origin field and no origin is fabricated.
  Existing native focus consumes keyboard activation; pointer and assistive
  actions enter the same root. Neither a synthesized GPUI keyboard click
  nor a focus-only event creates another option operation.
- The returned Accepted is still non-cloneable, awaiting actual worker
  validation. Closing the panel revokes publication but does not forget
  outstanding worker requests. Terminal replies are correlated by reviewed
  Stamp and publication. Gate::finish must receive the real terminal reply,
  including queue refusal/cancellation, not a fabricated click receipt.

## Actual worker route

The worker::Binding belongs to the real serialized DocumentSession owner,
not the renderer's weak frame_source handle. It stores a weak exact
CanvasSession and actual SessionToken, and produces unique option-read
sequences from the current full document Snapshot. Attach it once per
active session through the dedicated document action owner. Resume or
document replacement invalidates old ownership; never relabel an old
binding. The current DocumentWorker has no Selection command and no owner
tracking current SelectTouch or Automatic mode. Default worker::Host is
Unknown/Outstanding and thus unavailable; do not infer readiness from a
paint ToolKind or a toolbar click.

Once a real mode owner exists, observe through this binding, passing fresh
Snapshot and Host work. Apply consumes Accepted, verifies the exact session,
Stamp, latest observation, currently owned Automatic mode, settled input,
editor/export/canvas validity and reference/source state, and then invokes
the actual shipping set_wand_options exactly once. The real setter is void
and can restore a previous unfinished drag; after it, re-read the actual
option pair and reference availability. OptionsConfirmed certifies that
pair only, not a mask, pixel mutation, undo step or document freshness.
Unconfirmed is not a no-effect refusal and must not be replayed. Run a new
observe on the real worker's fresh full Snapshot to obtain authoritative
current display data. Do not report a successful visual effect on the basis
of the option readback. Actual worker/main wiring remains a subsequent
integration requiring qualified mode/touch ownership.

## Evidence boundary

The isolated fixture compiles the actual registry, selection gate and
central contribution model, exercising real keyboard/pointer/assistive
redemption, duplicate prevention, disabled missing-reference binding and
stale owner/frame rejection. A second fixture compiles exact shipping
WandSource/WandOptions and actual extracted set_wand_options, wand_options,
wand_has_reference bodies with inert state/preview scaffolding. It shows
default unqualified mode refusal, foreign session and stale Stamp refusal
with unchanged options, and one exact qualified fixture setter/readback.
This is not live native core or GPUI rendering, nor a claim that the current
StudioActionHost owns Automatic selection. Existing shipping selection
contract and actual native GPU tests remain required.
