# Automatic selection options

The shipping desktop exposes two non-destructive controls in its Automatic
selection popover: gap closing (0–8 canvas px) and sample layer (Automatic,
Active layer, Reference layer). Automatic samples a designated reference when
one exists and otherwise the active layer. Explicit Reference without a
designation is unavailable; it never silently samples Active instead.

The core APIs are CanvasSession::wand_options, wand_has_reference and
set_wand_options. The setter is not a selection stroke, does not apply paint
or simulate a mask, and returns no success boolean. Changing a pair can
restore an unfinished colour-selection preview; applying the identical pair
does nothing. The new panel does not manipulate a preview. The shipping
threshold (default 0.5), selection kind/join, drag ownership and Colour Fill
on close belong to the desktop Selection state/SelectTouch; Continue Fill
has its separate Fill configuration and setter. Neither has the current
public readout needed to qualify those controls here. This panel explicitly
marks those paths unavailable and does not claim gap closure changes
ColorDrop behavior.

## Owner integration

- The toolbar and command palette already share tool.selection. Keep that
  command owner; do not create a second keyboard binding or select/fill mode.
- Read options on the serialized document owner using core_adapter::read.
  The caller supplies the actual full document Stamp (not merely a stable
  SessionToken), a non-reused worker read sequence and the real host's
  observed selection mode/readiness. Core does not expose a current
  SelectTouch getter. The bracket of the two option reads isn't an atomic
  read across arbitrary concurrent mutations; check the outer document
  Stamp and keep all option/mode changes serialized.
- Project from independently expected Stamp + sequence. No observation,
  stale document, non-Automatic mode, unqualified owner, or competing input
  leaves controls disabled. Register the returned visible semantic controls
  with existing native focus registry and supply the actual distinct
  FocusHandles when rendering. Shared native focus consumes keyboard
  activation; the view forwards pointer/assistive events without forwarding
  synthesized keyboard clicks. Focus-only events aren't actions. The shell
  redeems the existing focus ticket before Gate::admit, then forwards the
  non-cloneable Accepted through its existing worker queue.
- In the dedicated worker command, read the current options, mode,
  readiness, reference availability and verify exact original document
  Stamp/read sequence. This comparison uses the original reviewed sequence
  to correlate the fresh physical read to the queued request; it does not
  pretend this is a new publication. Redeem the one-shot Accepted against
  that exact live Observation. Apply the returned typed pair via
  core_adapter::options and actual CanvasSession::set_wand_options, re-read
  actual result and verify it. Do not report a mask change or an undo step.
  A terminal refusal/cancellation leaves readback authoritative. Return a
  fresh observation at a strictly advanced read sequence. The receiver may
  only finish a matching publication/owner on that terminal worker reply,
  never queue acceptance.
- The Gate disables all competing option actions while a reply is pending;
  finishing invalidates stale publication and old read sequence, not the
  actual document. Revoking a view does not discard its pending request.
  A worker must carry its exact receipt and clear it during proper handoff,
  not synthesize a reply on UI close.

The compact vertical native panel uses the same focus registry and actual
GPUI controls, with readable disabled reasons and a 44-logical-pixel target.
It does not currently mount itself or enable a missing worker action route.

## Qualification

The pure tests cover all source variants and every gap 0–8, range rejection,
missing reference and no fallback, no stale or optimistic observation, exact
focus ID, one outstanding request, foreign/stale terminal reply, mode and
readiness refusal, and reference disappearance. A source-declaration
fixture compiles the core adapter against exact public WandSource and
WandOptions shapes, not a native engine. Shipping native reference test
crates/core/src/tests.rs around 7625–7672 checks reference ring vs empty
active layer, explicit reference removal, max gap clamping and default
fallback; the actual engine gap tests remain separate and are not replaced by
this panel's tests. Native GPUI layout and full real-core worker integration
are not qualified by the fixture.
