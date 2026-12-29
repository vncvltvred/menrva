# Menrva desktop GPUI port

This branch is an experimental replacement for the desktop interface, not a replacement for the painting engine. The existing egui application remains the supported desktop build until the new interface has demonstrated equivalent document, input and rendering behavior on each supported platform.

## Architecture

`menrva-core::CanvasSession` remains the source of truth for document operations, history, brush state and scientific study state. `menrva-gpu::Gpu` and the existing canvas renderer remain responsible for painting. GPUI owns the experimental window, interface entities, actions, focus and layout; those entities must not become a second document model.

The current desktop `Screen` in `desktop/src/screen.rs` owns a winit window, a wgpu surface, the canvas device and an egui renderer. Painting and the interface are presently composed on that same device. That contract cannot be replaced with another window toolkit by simply swapping widget calls. GPUI selects its own platform renderer. A viewport integration must establish explicit texture ownership, format and colour-space agreement, synchronization, resize and device-loss recovery. A staged readback may be useful as a first parity reference, but it is not an acceptable production stroke path without measured latency and bandwidth evidence.

Preserve the existing document format, layer and undo contracts, colour profiles and oil/material storage. Continue using the same engine algorithms and tool actions; migrate the presentation and event translation in small increments rather than recreating art functions in view code.

## Port sequence

| Stage | Implementation | Acceptance |
| --- | --- | --- |
| 0 | Isolated GPUI workspace shell | Separate launch path, fixed dependency identity, no change to the release workspace or its lockfile. |
| 1 | Viewport and document session bridge | Native canvas presentation with correct aspect, zoom and colour; no stale frame or device ownership. |
| 2 | Input, actions and focus | Pointer, pen pressure/tilt, eraser, cancellation, touch and wheel behavior; keyboard shortcuts and text editing retain their existing semantics. |
| 3 | Panels and workspaces | Recreate tool, brush, layer, colour, gallery and scientific study workflows in accessible, canvas-first layouts. Preserve existing controls and workspace presets rather than deleting features. |
| 4 | Native integration | Clipboard, file choosers, drag and drop, save/reopen, accessibility and platform-specific window handling. |
| 5 | Parity and performance qualification | Reference images and documents compare exactly where expected; validate history and material custody, input-to-presentation latency, memory, GPU recovery, and Windows, Linux and macOS packaging. |

The experimental application will be labeled as such until these gates pass. No launcher, package identifier, existing desktop dependency or release workflow changes are justified by the initial shell.

## Dependency and upstream references

GPUI is an actively developed pre-1.0 Rust UI toolkit. Pin its compatible core/platform dependencies together rather than tracking an unbounded moving branch. Qualify the pinned revision and the platform prerequisites independently; a shared wgpu version or backend must not be inferred solely from the toolkit using GPU rendering.

- [GPUI upstream documentation](https://github.com/zed-industries/gpui)
- [GPUI API reference](https://docs.rs/gpui/)
- [Upstream Apache-2.0 license](https://github.com/zed-industries/gpui/blob/main/LICENSE-APACHE)

The initial shell is not evidence of native engine integration or rendering parity. Each later increment records what was compiled and exercised and what remains unqualified.
