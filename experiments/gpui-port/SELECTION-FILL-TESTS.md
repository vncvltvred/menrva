# Selection, fill and transform qualification

`tests/selection_fill_contract.rs` supplements the GPUI adapter contracts with
independently specified synthetic pixel and selection expectations. It exercises
shared-core behavior separately from GPUI UI-host effects. It creates its own
exclusive temporary directories; it does not use existing artwork.

From the experiment directory:

```sh
cargo test --test selection_fill_contract -- --test-threads=1
cargo test --features core-adapter --test selection_fill_contract -- --test-threads=1
cargo test --features core-adapter,native-viewport --test selection_fill_contract -- --ignored --test-threads=1
```

The first command runs the dependency-free fixture oracle. The second also
checks actual exported core preferences, typed command routes, refusal and
foreign-session behavior without attaching a GPU. The four tests enabled by
both features are explicitly ignored in ordinary test runs: requesting them
requires a real editable headless GPU. Device creation or an unavailable
editable canvas produces a failing test, not a successful skip. Run serially
on a qualified native-viewport build. They use `Gpu::headless` and
`CanvasSession::use_gpu` rather than the export-only
`prepare_offscreen` path.

## Independent expectations

- **Virtual gap and history:** an 11 × 9 source has an asymmetric 6 × 5
  black perimeter, a single alpha-96 near-transparent opening and an unrelated
  opaque colored anchor. At the 50% threshold, independent four-neighbour
  reachability predicts 81 selected pixels without gap closing; a one-pixel
  virtual close should select exactly the 4 × 3 interior. A two-pixel opening
  must still leak with gap 1 and close with gap 2. Observe the actual settled
  selection at native resolution through the saved-selection-thumbnail API,
  checking every grayscale byte, actual undo/redo and exact source pixels
  before and after a canceled preview. Missing explicit reference sources
  must not silently fall back. A canceled touch preview must reject stale
  updates.
- **Reference source and selection fill:** a separate all-clear active layer
  must produce whole-canvas coverage with Active Layer; Reference and
  Automatic must select the same closed interior using the marked reference
  layer. Fill the settled mask with opaque magenta and assert actual decoded
  native-layer PNG bytes, preserving the reference image exactly. One undo
  restores the clear active layer without removing the selection; redo
  restores the filled pixels. The wand source/gap settings are specific to
  automatic selection; no claim is made that ColorDrop uses these options.
- **Continue Fill:** actual shared-core touch input yields typed PourAt,
  FillThreshold, PourEnd and Filled actions. The test checks that the current
  direct-only GPUI sink explicitly refuses the host-owned actions and has no
  effect. A separate fixture deliberately invokes existing actual core
  begin/threshold/end effects (coalescing the threshold before Keep, as in
  the shipping desktop handler). Independent full-canvas red and clear
  pixel expectations verify a kept fill, a subsequently canceled green
  preview, one undo and redo, and refusal on a locked layer.
- **Transform:** a second asymmetric 16 × 12 source with a colored patch,
  near-color marker and unrelated corner anchors supplies a known selected
  rectangle. Cancel a real move and verify stale motion has no effect;
  then commit an integer (+2,+1) nearest-neighbour move. Compare actual
  saved pixels against independently constructed bytes, preserve both
  anchors and check that one transform undo restores the original and
  the selection history is not lost.

Selection thumbnails must have their original dimensions and an opaque
grayscale representation, not a display screenshot. Saved layer PNGs are
decoded using the core's public image-reading API, with independent
top-left expansion if the file format compacts trailing transparent pixels.
No custom or hypothetical host acknowledgement is provided, and the tests
do not substitute a local wand, fill or transform implementation for the
core's algorithms. The small reachability oracle is only a fixture-specific
expected result.

## Evidence boundary

At authoring, the standalone Rust fixture oracle passed. Both feature
configurations received a source-derived, metadata-only Rust/Clippy check
against the frozen core API declarations and real GPUI typed routing source.
This is neither a real native-core build nor GPU execution. All feature-gated
runtime assertions remain to be executed on the qualified native build; in
particular the test suite does not establish that the GPUI shell has
implemented selection/fill/transform UI-host effects, or that a platform
graphics device passes these runtime assertions.
