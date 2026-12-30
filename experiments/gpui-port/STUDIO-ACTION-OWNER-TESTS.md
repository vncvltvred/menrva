# Studio action ownership qualification

`tests/studio_action_owner_contract.rs` checks the opt-in
`StudioActionHost` with the real shared core and actual serialized document
worker contract. It does not mount or drive a GPUI window.

From this experiment directory:

```sh
cargo test --test studio_action_owner_contract -- --test-threads=1
cargo test --features core-adapter --test studio_action_owner_contract -- --test-threads=1
cargo test --features core-adapter,native-viewport --test studio_action_owner_contract -- --ignored --test-threads=1
```

The first command runs a dependency-free independent pixel-fixture oracle:
an 8 × 6 image, opaque blue on the left and yellow on the right, with a
literal expected result that replaces only the 24 right-half pixels with red.
The second also links actual core APIs and checks unshown admission. Four
native tests are explicitly ignored in ordinary runs and require a real
editable GPU when requested. Missing device or canvas is a test failure,
not a successful skip. Use a qualified device and run these tests serially.
All fixtures and any saved native files are synthetic, in exclusively
created private temporary directories.

## Contracts

- **Unshown and owner admission.** The thirteen conditionally supported
  command shapes are actual core variants. A Ready route on an unshown
  canvas is not a successful action. Verify blocked reasons, nonfinite
  input, unsupported commands, foreign Arc identity, rejected duplicate
  host, invalid/dropped source and policy, and a genuine dispatcher
  cancellation/resume token. No edits, revision, layer rows or published
  snapshot may change on refusal.
- **Editable synchronous actions.** Real contrast hover visibility and
  cursor retirement control the host work gate. Verify a hidden cursor
  policy, actual live canvas tool/brush metadata, borrowed-tool notices
  without writing the current tool, Fit's real settle transition, actual
  view readbacks, and brush/picture notices without another artwork edit.
  A real freehand gesture supplies FreehandChanged notifications and
  the actual current path; this is not evidence for the unsupported
  selection-close action. Validate a locked-layer StrokeEnded refusal
  and inactive Recolor/unsupported SelectionChanged refusal.
- **Uncertain receipt.** Deliberately lose a receipt *outside* the real
  synchronous host after its actual Fit effect completes. The genuine
  AppActionSink must latch Uncertain and must not re-enter the real host
  on another delivery. The action snapshot sequence and artwork edits
  independently witness no second effect. This is explicit receipt-loss
  fault injection, not a claim that the actual core's GPU-recovery race
  was reproduced.
- **Native Recolor.** Real touch input provides RecolorMoved and
  RecolorTapped; each emitted batch is consumed once before another
  input call. Move the provisional fill from the left region to the
  right, tap outside to keep it without a new fill, and end the tool.
  Decode actual saved native-layer RGBA to check every pixel, including
  the untouched blue region. One actual undo returns the independent
  original and one redo restores the expected right-half change.
- **Worker lifecycle.** Compose the actual `Renderer<StudioActionHost>`
  on `DocumentWorker`, bind the real editable canvas, attach the action
  view with its returned token and weak session identity, and draw
  a real offscreen viewport frame. Two distinct synthetic mouse strokes
  generate actual touch notices; exactly two history items are witnessed
  by two actual undo and redo operations. Between strokes, finish the
  original generation's retirement, resume the same Arc on a fresh
  token, reject stale requests, invalidate old action presentation
  rather than relabelling it and preserve the accumulated lift count.
  Explicit outstanding host work refuses close. Release the viewport
  binding, review and discard only this private newly created document,
  then stop/join the worker.

The action host is a serialized owner-side component; the native fixture
explicitly composes it rather than asserting that the current main shell
uses it. At authoring, main uses `Renderer<DirectCoreOnly>` and its own
viewport broker, and no live ActionView is attached by the shell.
Synthetic mouse inputs are not a physical pen or platform event
qualification. The tests do not claim unsupported GUI effects, a native
file picker, or a mounted shell interaction.

## Evidence boundary

The dependency-free expected-pixel oracle passed. Both feature
configurations passed a source-derived metadata-only Rust/strict Clippy
consumer check: real input bridge, viewport, dispatcher, canvas adapter,
action sink, StudioActionHost and Renderer source; exact shared-core
declarations and relevant method signatures, projected document/session
and viewport/toolkit API boundaries. These checks do not execute any
projected method or establish native linking. The core-only and four
real editable GPU runtime contracts are prepared, not yet executed as
full native tests.
