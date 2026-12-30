# Platform service acceptance

The platform contract uses synthetic, test-owned images and destinations.
It creates no application windows, never submits data to the system
clipboard and does not exercise gallery document persistence. The platform
adapter's integration protocol is in
[src/platform_services/README.md](src/platform_services/README.md).

## Test targets

Use the standalone experimental manifest, a private temporary directory
and isolated application settings. Run one qualification command at a time.

```sh
manifest=experiments/gpui-port/Cargo.toml
cargo test -j1 --manifest-path "$manifest" --test platform_services_contract -- --test-threads=1
cargo test -j1 --manifest-path "$manifest" --features core-adapter --test platform_services_contract -- --test-threads=1
cargo clippy -j1 --manifest-path "$manifest" --features core-adapter --test platform_services_contract -- -D warnings
```

The five default cases cover an owned GPUI clipboard item, persistent
source replacement, worker cancellation, request lifetime during cleanup,
a 160-case dirty decision table and picker outcomes. The code also checks
that picker, clipboard and prompt futures can outlive handler borrows.
The two additional CPU cases with `core-adapter` exercise the actual PNG
reader, candidate custody, an unshown canvas, stage cleanup on refusal,
and stale delivery across a real dispatcher token change.

The third feature case requires a real offscreen GPU. On a qualified
graphics host, run it separately and require one passing test.

```sh
cargo test -j1 --manifest-path experiments/gpui-port/Cargo.toml --features core-adapter --test platform_services_contract core_boundary::real_gpu_stages_without_publication_and_inserts_one_external_image -- --exact --ignored --test-threads=1
```

This case requires a real layer insertion and copy readback, then a private
package export for both revocation and acceptance. The existing destination
must retain its original bytes throughout. No completion marks it saved.
The fixture must leave the scratch stage empty. A host without a GPU cannot
qualify this case.

## Live host acceptance

After wiring the Studio host, launch via the documented binary entry point
with the adapter enabled in a disposable desktop session.

```sh
cargo run -j1 --manifest-path experiments/gpui-port/Cargo.toml --features core-adapter
```

1. Retain a single Services instance per window and every pending task until
   completion. Cancel a chooser, close it, and repeat. Distinguish user
   cancellation from backend failure. A late reply must never dismiss or
   complete the next window's chooser. A new request stays blocked through
   cleanup of the previous result.
2. Use a synthetic PNG on the isolated session's clipboard. Verify a single
   insertion and no duplicate on focus return. Text paste stays with text
   editing. Dropping one supported file produces one Open proposal. Mixed
   or unsupported items must leave the canvas intact. Check platform support
   before attempting image publication. No clipboard write implies a cut.
3. Open a candidate while the current document is dirty. Keep editing,
   cancel and dismiss must preserve the current session. After explicit
   discard, invalidate the worker revision before delivery and verify that
   the old approval is refused. Never install an unreviewed candidate.
4. Exercise a failed and a cancelled export with a pre-existing destination.
   Observe the private stage, its cleanup and the unchanged destination.
   Only the document owner's separate reviewed publication and durable
   receipt may change saved state.
5. Veto native Close synchronously, then drain input, storage, editor and
   GPU work. Confirm only on the same live window and revision. Add a second
   window during Quit and require refusal. Verify activation and fullscreen
   through actual platform events. Check repeated actions after cancellation.

These live checks require real host callbacks. A successful compile or a
passing synthetic fixture cannot certify native prompt behavior, inter-app
clipboard delivery, teardown, presentation or device input.
