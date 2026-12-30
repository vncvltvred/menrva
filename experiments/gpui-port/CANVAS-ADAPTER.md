# Binding the input owner to Menrva Core

The opt-in `core-adapter` feature compiles `canvas_adapter.rs` against the
repository's real `menrva-core` crate. Apply the separate core
`touch_input_quiescent` patch first; it is a Rust-only method, not a mobile
binding change. The existing GPUI shell and shipping egui application do not
instantiate this adapter. The experiment remains a separate Cargo workspace:
the optional path dependency can affect the experiment's own dependency
resolution and lockfile, not the application workspace or its release jobs.

## Source contracts

The binding implements `SessionPort` directly for
`menrva_core::CanvasSession`; its associated action type is the actual
`menrva_core::TouchCommand`. It neither mirrors a variant enum nor filters a
returned batch. The exact method calls and record layouts were checked in:

- `crates/core/src/lib.rs` (`PenSample`, `PointerKind`, `CanvasSession::new`)
- `crates/core/src/touch.rs` (`TouchMove`, `TouchCommand`,
  touch down/move/moves/up/cancel-one/cancel/pointers/tick/deadline)
- `crates/core/src/studio.rs` (`set_pen_tilt_known`)
- The separate Rust-only core receipt, used after cancel via
  `CanvasSession::touch_input_quiescent`.

Actual samples remain in window pixels, radians and host milliseconds. The
adapter preserves the seven already-converted numeric fields and the four
discrete pointer kinds; it supplies no extra pressure, lean or roll.
Simultaneous movement uses one `touch_moves` invocation, not sequential
moves of individual contacts. The core retains its own sample validation and
drawing policy.

## Lifetime and UI effects

Create one `CanvasInputOwner` on the eventual serialized host thread. The
owner is deliberately neither Send nor Sync, and holds its dispatcher
privately. It requires the old session Arc and returns a generation token.
The host drives bounded admission, advance, action handling, cancel and
quiescence. An Arc retained elsewhere is not an independent input owner:
no other input, direct stroke invocation, input-affecting setter or host
command effect may run concurrently. This restriction must be enforced by
the final host; a Rust Arc cannot impose exclusivity over unrelated users.

One returned core batch stays pending until its actual actions have completed
against that exact Arc. The next core request must not overtake it.
`ActionSink` must acknowledge Applied only after the effect has really
completed. Simply sending a GPUI action or scheduling a closure is not
completion. Do not synchronously perform slow core calls from the GPUI
window/event handler, and do not recursively dispatch input from an action
sink. The actual toolkit sink and serialized host scheduler remain to be
implemented. Independent pen hover, squeeze and button gestures are not
admitted by this pointer bridge; any future port of those APIs needs an
explicit lifecycle contract.

During detachment, stop admission, acknowledge every old action, cancel
contacts, process due ticks and obtain the actual core quiescence observation.
The dispatcher only then returns the original session Arc to the application.
A failed observation must be retried with bounded scheduling even if the
core has no current deadline. This observation does not fence GPU work,
serialize arbitrary plugin requests from elsewhere, or close/save the
artwork. It is not permission to destroy native viewport resources.

## Qualification

With the predecessor patches in place, the intended real-core gate is:

```sh
cargo test --manifest-path experiments/gpui-port/Cargo.toml --lib --features core-adapter
cargo clippy --manifest-path experiments/gpui-port/Cargo.toml --lib --features core-adapter -- -D warnings
```

The core-independent tests and a compilation against a fixture generated
from exact public source signatures were run. The fixture has no painting
backend, no real TouchCommand variants and inert method bodies. It verifies
the adapter's type and call shapes, sample fields, owner type and generic
dispatcher state machine, not Menrva execution. The in-tree opt-in tests
also contain a fresh-session cancel smoke test, which still needs to run
against the real core. No native dependency build, actual pen event, GPUI
action delivery, document edit or GPU presentation has been verified by this
increment.
