# Science-panel custody contracts

This independent acceptance target exercises the actual public shared core and
GPUI panel owners, not a renderer substitute. It adds five default unshown
CanvasSession tests and one explicitly ignored, real native offscreen preparation
control. The tests supplement the lane 06 fixes to reject stale staged-atlas
ownership and unresolved material, and must run after both fixes have been
applied:

- `fix(gpui): validate the paint owner before sharing an atlas draft`
- `fix(gpui): protect unresolved material from basic brush controls`

## What is tested

- Two distinct actual unshown CanvasSession owners with identical size, built-in
  sRGB, and brush color must publish only their own staged exact Munsell row.
  Passing another panel must suppress that row without changing either brush,
  document, source or local staged selection. The previous direct
  `c.view().staged` read lacked this check.
- Actual canvas profile, newly selected paint layer, and full-precision brush
  color updates invalidate the previous panel's identity. An invalidation
  publication and a completely fresh inspector must both refuse the stale
  row. Only a current panel's freshly staged exact row is published.
- After a reference capture request, a stale color panel must not be carried
  into a successful result. Retire the outdated request, refresh the real
  source, then measure a generated two-pixel opaque white/black image using
  actual core capture/ROI/analysis. The independent endpoint oracle is
  relative linear Y 1 and 0 and signed B−A −1, one fully covered 255-weight
  pixel each. The reference bytes and actual authoring records cannot change.
- A genuinely new inspector incarnation on the unchanged actual session
  invalidates even matching document counters, SourceStamp and SessionToken
  publications. Old queued results must be rejected. This is an actual
  inspector ownership check, **not** a physical renderer loss simulation.
- An unshown actual session has typed Waiting custody, no material owner or
  prepared palette, no live brush receipt/extent or cell. The real study and
  brush entrypoints refuse the missing authority and preserve authoring state.
- The ignored native control explicitly uses original local CIE D65 and
  CIE1931 2° CSVs through the real `Palette::authored_four` and an actual
  `prepare_offscreen` canvas. An authentic prepared source supplies the
  exact palette/slot label, blocks the basic legacy and Live Oil activation
  routes, but cannot invent a deposited spectral cell or binding. This is
  not a claim that an offscreen export canvas has passed physical pen input
  or that bound-kind4 restoration or GPU readback has been executed here.

The external target deliberately does not fabricate a corrupt raw material
store, poke private renderer state or claim a metadata-only compilation as
execution. Lane 06's actual private `protected_material(MaterialOwnerKind)`
decision was independently extracted byte-for-byte and exhaustively exercised
against the seven actual enum variants: only BoundSpectral, BoundAged and
InvalidBinding return protected; dropping InvalidBinding from that predicate
makes the independent oracle fail. This is real renderer-free policy
execution, not native corruption reproduction. The exact integration controls
use it both at readout and live admission. In the actual full native suite,
corrupt/unresolved kind4 restoration must still be tested with authorized
procedural fixtures via the existing core material recovery/custody owner:
selected status/receipt may refuse before the UI sees a binding; all
Unavailable/InvalidBinding/Bound types must retain their original custody
and never promote stale restoration to an ordinary material. The default
GPUI tests cannot create such an actual owner using an unshown public API;
there is no bypass to simulate one.

## Publication and renderer obligations

The serialized document owner must enforce a settled work barrier, exact
session and current panel/renderer generation at every request and at result
delivery. The viewport attachment must revoke its old renderer-binding
identity before any unbind, device failure or retirement and mint a new
identity for every successful replacement/restored bind, including same
document/session/counter recovery. Clear or close the paired old science
channel and rebuild current owner evidence; use `Host::current` right before
acknowledging a cross-turn result. A stale token-matching renderer result
cannot qualify a native GPUI frame. The genuine future GPU integration test
must drive actual renderer replacement and inspect that old frame/readback
publication is refused; this target tests only the real inspector incarnation
and CPU Reference proxy, not a fake stale pixel.

None of these checks promotes scientific or material readiness to Native
Verified. Actual core+GPUI linkage, renderer binding and device loss,
physical pressure/tilt/eraser, exact rendered pixels, independent profile
interpretation, authoring/history/save and reopen, and the real native material
readback path remain qualification requirements. Virtual inventory, age model
and D65-weighted numeric comparisons are not calibrated wet chemistry or
instrument/display calibration.

## Reproduction

After the two custody corrections, run the actual linked core tests:

```sh
cargo test --locked --features core-adapter --test science_panel_custody_contract -- --test-threads=1
```

Expected default selection: five cases; the real preparation control remains
ignored. After a real qualified native adapter is available, explicitly
supply the exact original official local source files, not reformatted
substitutes, and run:

```sh
# PROCRAFT_PIGMENT_D65_CSV and PROCRAFT_PIGMENT_CMF_CSV point to the
# original hash-verified official D65 and CIE1931 2° files, respectively.
cargo test --locked --features core-adapter --test science_panel_custody_contract prepared_spectral_source_blocks_legacy_modes_but_does_not_supply_a_captured_cell -- --ignored --exact --nocapture
```

Do not silently return early if an explicitly selected real native case has
no adapter or source. No original official data is distributed here.
