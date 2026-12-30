# Worker layer receipt qualification

The 2D layer inspector is now backed by the serialized `DocumentWorker`, not by a second UI document. Its layer command contract is tested separately from the visual controls, actual GPU layer/history tests, and toolkit integration. No test substitutes a locally edited row for a core result.

## Host handoff

1. Follow the current worker ticket and obtain a `Command::Snapshot`; retain its exact document `Stamp`. A layer read is `Command::Layers(stamp, Context::Ready)` only after input, pending editor work and host effects really are settled. `Unknown`/`Busy` are not overrides.
2. Match the reply ticket, current generation, and `Event::Layers { stamp, snapshot }`. Retain the `Arc<flat::Snapshot>` as immutable presentation. Row keys and snapshot keys come from the actual worker inspector. Neither a UI frame's `Weak<CanvasSession>`, an upgraded session, nor a separately constructed inspector provides action authority.
3. Build one property bank from that snapshot: `artwork_detached(namespace, &snapshot)` can run away from the UI thread. Move it to the UI; `attach()` consumes it and creates the local `Rc` handles. Suppress the five inline property controls for its target. Mouse/keyboard/editor actions emit only original sealed `Ticket::Artwork` requests. `Ticket::Material` is not a 2D command, and an unsupported `HostRoute` is not an invitation to bypass admission.
4. Submit the request once as `Command::LayerAction(original_stamp, request, Context::Ready)` using the transport ticket captured at ingress. A false cancellation outcome or a command that ran is not permission to replay it. A stale request paired with a new stamp is still stale. `Applied` carries a new document stamp; even when a command is refused, consume its property bank and request a fresh layer view. A repeated unchanged read can retain the same immutable snapshot; cancellation on replacement remains safe. Accepted input, even an input tick with no pixel change, retires the old inspector. Do not keep an interactive bank mounted across document retirement, a changed generation, or incompatible host work.
5. Present only the next admitted readback after the action. A subsequent `Frame` is a separate renderer job and never a substitute for a layer action or its receipt. Native rendering and the application's actual undo/redo lifecycle stay in their respective owners.

The concrete source route is `document_worker.rs` (`Owner::execute`, `DocumentWorker::submit`) into `document_session.rs` (`Live::check_layers`, `layer_snapshot`, `layer_action`, `submit`). The latter owns the thread-affine `Inspector`, removes it before any attempted layer action, rechecks the exact document stamp and busy/retirement/host state, and increments the sequence on `Applied`. The inspector re-reads the actual layer source before committing a selected property once; its immutable snapshot never changes in place. Core layer opacity uses `set_layer_opacity(id, value, true)`, not a live slider session.

At tree `783927501f3f38158753385991686652d989395b`, the standalone shell's `main.rs` had the generic `Host::panel` bridge, but no production consumer of `Event::Layers` or sender of `Command::LayerAction`. The native controller still needs that wiring. No toolbar/frame/weak-session shortcut qualifies this gap. Model layer `Event`/`Command` routes are not yet exposed by this worker; a flat model rejection is intentional, not a flattened material view.

## Verification

Run on the pinned experimental Rust toolchain from the repository root:

```sh
cargo test --manifest-path experiments/gpui-port/Cargo.toml --test worker_layer_contract
cargo test --manifest-path experiments/gpui-port/Cargo.toml --features core-adapter --test worker_layer_contract
```

The unfeatured tests exercise the actual `Inspector` across a bounded channel and its UI-local property bank, with an immutable metadata fixture and a recorder. They do not implement document mutation or a renderer. The feature-qualified tests construct a real `DocumentWorker` with the actual core Gallery and a non-rendering test `WorkerHost`: its `Frame(())` reads the current real layer's identity and opacity on the owning thread and returns only those values. This is an independent worker read, not GPU-pixel qualification. The tests cover the actual property action, host-work refusal and consumed inspector, a no-pixel input tick, retirement and resume, retained stale transport and document receipts, fresh readback and selection cancellation. Existing native core layer/history, surface-rendering, and GPUI interaction tests remain mandatory.
