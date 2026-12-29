# Core-adapter integration contract

The feature-gated integration test consumes Menrva's actual public Rust core
and the experimental port's public library API. It does not consume the GPUI
application's private state, stand in for a native renderer, or patch the
shared core for tests.

From the repository root:

```sh
cd experiments/gpui-port
cargo test --features core-adapter --test core_adapter_contract -- --test-threads=1
```

The test target is empty with the feature disabled; this is an intentional
opt-in to the real shared-core build, not evidence that the core build passed.
Use the experiment's pinned/resolved dependency graph, compatible platform
packages and toolchain. Where a qualified lockfile exists, add `--locked`.
An optional build-only first pass and focused lint command are:

```sh
cargo test --features core-adapter --test core_adapter_contract --no-run
cargo clippy --features core-adapter --test core_adapter_contract -- -D warnings
```

## What the five tests prove when run successfully

- The actual shared-core constructor and fourteen input/action methods have
  the expected function-pointer types, and `CanvasSession` implements
  `SessionPort<Action = TouchCommand>`. The production routing match must
  remain exhaustive.
- All 57 current actual touch-command variants are constructed with typed
  payloads. The test checks their planned route, whether DirectCoreOnly
  declares support, full payload and batch-boundary delivery, unavailable,
  explicit no-effect and wrong-session refusals. Only three direct routes
  declare support from DirectCoreOnly. The recording test host performs no
  history, file, plugin, selection, fill or other native UI action.
- The dedicated sink uncertainty test demonstrates no replay or rearming
  following an uncertain receipt, even if host readiness changes.
- The native-input *contract* test drives fresh unshown real CanvasSessions
  through capture admission, measured pressure/tilt/roll and exact
  viewport-relative coordinates. It checks admitted sample bits (including
  event clock), compares actual adapter-emitted batches to a separately
  constructed core session fed literal PenSamples directly, checks that a
  foreign pointer identity cannot cancel the active pen, and uses the core's
  distinct recent paint/eraser brush place as a discriminating witness of
  pointer-kind handling. A session cancellation must retire pending actions,
  reject stale capture epochs and dispatcher tokens, and detach the exact
  former Arc. The core's public session state and the recording host's call
  log are checked around refusals.
- The actual cancellation uncertainty test uses the genuine core's returned
  cancel batch. If its application receipt is uncertain, the dispatcher may
  not retry, poll onward, advance, or certify detachment. The test destroys
  only its own already core-cancelled disposable session, not a live artwork.

Real cores are created with small dimensions; the tests do not open files,
load user brush preferences, request a window/GPU, attach a render thread or
write a project. Cancellation avoids committing any simulated stroke. The
API's sample-bit assertion is at the admission-to-CoreSample boundary; the
adapter module's own exact PenSample/pointer mapping test additionally tests
its field conversion when the feature's library tests run. The unshown core
test's positive pressure/real cursor output is a behavioral witness, not
measurement of rendered pressure or lean.

## Limits

Receipt assertions from a recording host certify command delivery only. They
are deliberately not assertions that a real app action completed. Likewise,
the fresh-session public summary is not a pixel comparison or a proof of
unchanged private state. No real physical tablet, OS input collection, GPU
brush rendering, native UI accessibility, output pixels, or platform parity is
tested here. The pen/eraser recent-brush witness depends on the actual shared
core's different shipped default paint and eraser brushes; it prevents both
inputs being silently mapped to the same actual kind in this specific fixture.

Use the test in the coordinated real core-adapter build before claiming native
integration success. Merely passing Rust formatting, a source-derived
compiler interface check, or the feature-disabled test is not that gate.
