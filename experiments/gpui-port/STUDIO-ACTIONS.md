# Studio action host

## Registration and ownership

Use the experimental library's existing core adapter gate for `pub mod studio_action_host;`. The host implements `AppActionHost` and `WorkerHost`. It has no GPU job type of its own. Lane 07 wraps it in `viewport_runtime::native::Renderer`. Retain the single lane 03 window, worker and native capture owner.

```rust
use menrva_gpui_experiment::studio_action_host::{self, CursorPolicy};

let (factory, mut actions) = studio_action_host::channel();
let worker = Worker::<Job>::spawn(config, move || {
    runtime::Renderer::<_, Job, _>::new(factory.host(), Gpu::headless, LIMITS, pool.clone())
})?;
```

The binary implements lane 07's `Job` on its existing frame job. Keep `actions: studio_action_host::ActionView` in the driver. On `Receipt::Bound { token, session, binding }`, before enabling ingress, call `actions.attach(token, &session, policy)`. On `Event::Resumed { next, source }`, call `actions.resumed(previous, next, &source)` before accepting the new token. A false result cannot authorize input. For a new artwork create a new inner host through the same factory, bind once and use the new receipt. The old weak identity never becomes a new canvas authority.

Use `CursorPolicy::Hidden` only for an explicitly disabled cursor. For a contrast outline use `CursorPolicy::Contrast { pixels_per_point, painting, hovering, pressing_from_afar }`. Supply the scale of the actual viewport and the current device and visibility choices. Never infer pen proximity from a promoted mouse event. Change policy at a quiescent boundary with `actions.set_cursor(token, policy)`. Colour outlines and OS pointer substitution require separate support.

## Commands and receipts

Use the existing command queue. Submit capture-admitted input once, then Advance and bounded Drain on that token. Keep all pressure, tilt, roll, eraser and provenance handling in native input. The driver should read `actions.snapshot(token)` after a pass that applied actions, then refresh the shell and request the real frame. The latest snapshot is an immutable level read. It coalesces repeated moves and stores the most recently read view and freehand path, their coordinate system being physical window pixels. A missing read cannot prove a new action or a frame. Preserve delivery to `Studio::finish`, the one frame limit, absolute deadlines and actual scene acknowledgement. No new timer is needed.

A fresh snapshot counts completed actions and observed nonblocked lifts, including across a resume on the same artwork. Neither counter is a document revision. Respect the original drain receipt on partial or refused batches. Report any blocked plan to `Studio::action_status`, retain the dispatcher head, and never replay uncertain effects. Do not issue a second history request for a returned gesture. The sink independently rejects a foreign Arc. This host checks identity again, rejects nonfinite inputs and records uncertain state if the canvas fails or recovers during a write. Outstanding cursor state or a fault prevents an affirmative worker handoff.

| Eligible command | Actual synchronous operation and limits |
| --- | --- |
| Fit, RecolorMoved, RecolorTapped | Use settle_to_fit or the exact reticle call. Recolor must already be active. |
| Cursor, PenHovers, CursorGone | Read the painting delay, plugin-adjusted point, brush outline, current turn and newest stamp radius as applicable. Set or clear the real canvas outline in physical pixels. Respect the two-point visibility minimum and explicit policy. |
| StrokeEnded | Refresh layer and history information only for an ordinary paintable non-text lift. Leave blocked-layer alerts and active QuickShape handling to a qualified host. The stroke already belongs to the core. |
| BrushChanged, StrokeTool, PicturesArranged | Reread current CanvasInfo including sliders, tool and editor history. Keep a temporary stroke tool separate from permanent tool selection. |
| ViewMoved, ViewSettles | Read the actual six-component view and movement state. A later frame remains necessary for animation. |
| FreehandChanged | Read the actual window-space freehand path and selection presence. Never apply a new selection operation from a notification. |

The list covers 13 of the 57 variants on the audited tree, each conditional on actual session and action state. All others fail closed. In particular ToolChanged needs the brush library's shown-set reset, StrokeTurned needs a gesture-settings notice and link, Undo and Redo need the desktop plugin and editor interceptors, and SelectionChanged needs the selection tool's current settings, touch policy and display update. Fill threshold and selection threshold coalescing require frame ownership. Panel, plugin, text, transform, shape, guide, adjustment and unsupported document actions stay with their qualified owners.

## Source and qualification

The routing contract comes from app_actions.rs and desktop/src/ui.rs commands, with cursor preferences from prefs.rs, input.rs and overlays.rs. The core compositor consumes set_cursor_outline via crates/core/src/frame.rs on its 2D canvas path. The reference contrast width and round-tip sampling come from MiniProjection.kt, with the desktop's additional stamp rotation. This is a real core contrast path. Its appearance does not establish egui colour-style parity.

After registration the serial qualification owner can run these commands.

```sh
cargo test --manifest-path experiments/gpui-port/Cargo.toml --features core-adapter --lib studio_action_host -- --test-threads=1
cargo test --manifest-path experiments/gpui-port/Cargo.toml --features native-viewport --lib real_canvas_cursor_and_lift_leave_history_with_the_core -- --ignored --test-threads=1
cargo clippy --manifest-path experiments/gpui-port/Cargo.toml --features native-viewport --all-targets -- -D warnings
```

The GPU-only test uses real use_gpu, show_in and fit_view. It tests cursor calls and notification ownership. Use the assembled Studio with the real renderer and native device for visible outlines, subsequent frame delivery, pressure, tilt, eraser, pointer promotion and editable-pixel checks.
