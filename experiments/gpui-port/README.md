# GPUI shell experiment

This package is a standalone native GPUI window and layout prototype. It is
not a replacement for the egui application. It does not open an artwork,
create or edit a document, assign brush parameters, save to disk, import
preferences, or connect to the canvas renderer. Labels marked as unconnected
are intentionally not interactive. Only the Studio / Canvas only switches and
the inspector tabs change prototype interface state.

## Run the experimental window

With current stable Rust and the platform libraries installed:

```sh
cargo run --manifest-path experiments/gpui-port/Cargo.toml
```

The GPUI guidance for [platform prerequisites](https://gpui.rs/docs/installation/)
includes graphics drivers and Linux native libraries, Xcode on macOS, and the
MSVC build tools on Windows. Both Wayland and X11 are enabled for Linux.
The experiment has not been built or launched in the qualification environment:
dependency resolution, native window creation, platform font rendering, resizing,
keyboard access, and screen-reader behavior still require direct testing.
The temporary UI controls are pointer-driven; keyboard and accessibility support
are gates, not completed features.

The package has its own Cargo workspace and will resolve its own lockfile.
The top-level workspace, dependency graph, production executable and releases
do not include it. The GPUI and platform crates are pinned to exact release
0.3.0; review and commit the isolated lockfile after successful native dependency
resolution, before promoting the experiment.

## Why separate UI and canvas ownership?

The existing `desktop` package owns a winit event loop, egui and egui-wgpu
integration, and the shared Menrva canvas on its wgpu device. GPUI 0.3.0
selects its own rendering backend through `gpui_platform`. The native shell
neither imports that winit/egui backend nor creates a second competing canvas
device. Migration will need an explicit renderer/presentation contract,
event mapping (tablet pressure and tilt included), document ownership,
file dialogs, threading, and teardown; see [the port plan](PORT.md).

The exact GPUI release sources used to check the API and dependency features
are the [v0.3.0 release](https://github.com/zed-industries/gpui/releases/tag/v0.3.0),
[GPUI manifest](https://github.com/zed-industries/gpui/blob/v0.3.0/crates/gpui/Cargo.toml),
[platform manifest](https://github.com/zed-industries/gpui/blob/v0.3.0/crates/gpui_platform/Cargo.toml)
and [native window example](https://github.com/zed-industries/gpui/blob/v0.3.0/crates/gpui/examples/hello_world.rs).
Both published GPUI crates declare Apache-2.0. No Zed application code,
assets, fonts, icons, or third-party artwork was copied into the shell.
Transitive licensing, native dependencies and redistribution still need an
audit before shipping the experimental binary.
