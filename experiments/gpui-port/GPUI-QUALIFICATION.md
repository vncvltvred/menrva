# GPUI qualification

This experiment has its own workspace and lockfile. The supported egui application, its workspace, CI jobs and release artifacts remain separate. Keep results for each OS, display backend, adapter mode and binary distinct. A shell that can switch layouts is evidence for window interaction only. Artwork requires an observable path through the shipped CanvasSession, engine and GPU.

## Dependency contract

Both [gpui](https://docs.rs/gpui/0.3.0/gpui/) and [gpui_platform](https://docs.rs/gpui_platform/0.3.0/gpui_platform/) are pinned to 0.3.0. Their published archives declare Apache-2.0 and [source revision 531fd5df](https://github.com/zed-industries/gpui/tree/531fd5df2f7fb9c6f8406f885c5254dfa5755ba9). Check their registry checksums in this directory’s Cargo.lock. The [native example](https://github.com/zed-industries/gpui/blob/531fd5df2f7fb9c6f8406f885c5254dfa5755ba9/crates/gpui/examples/hello_world.rs) illustrates asynchronous window opening. Observe actual window creation and logs because a detached open error can otherwise be missed.

* Retain GPUI defaults. The platform dependency disables its own defaults and enables font-kit, wayland and x11. On Linux it selects gpui_platform_linux with both display implementations. Apple uses Metal. Windows defaults to Direct3D 11.
* The Linux presentation dependency uses wgpu 31. The artwork renderer uses wgpu 30. They have distinct types and resource ownership. Never cast a texture, queue, encoder or fence across them. Use the [staging contract](STAGING.md) until a separately verified interoperability path exists.
* Use the experiment’s Cargo.lock in review and native runs. Preserve the root lockfile byte for byte. For an intentional dependency change, update only the relevant packages with this manifest, review registry checksums, licenses, yanked versions, feature and compiler drift, then repeat the host matrix. Avoid regenerating on each machine. Never insert a root workspace member, GPUI patch override, local cache path or upstream branch override.
* This package requires Rust 1.100 or later. Use the [upstream 1.100.0 toolchain](https://github.com/zed-industries/gpui/blob/531fd5df2f7fb9c6f8406f885c5254dfa5755ba9/rust-toolchain.toml) with rustfmt and Clippy for reproducible checks. GPUI 0.3.0 uses [str::trim_prefix](https://doc.rust-lang.org/stable/std/primitive.str.html#method.trim_prefix) in its debug inspector macros and Linux display backend. That API became stable in Rust 1.100.0. Record `rustc -Vv` and `cargo -V` for each batch.

The graph check distinguishes direct dependencies from transitive ones. The default shell includes the Unicode segmenter for text editing. The core adapter adds the shared image package and, on Unix, PNG and rustix for Gallery. The native viewport activates the adapter and adds direct access to the existing engine and GPU. GPUI input, the Wayland tablet protocol and native window handles can be enabled independently. The X11 tablet feature enables native window handles and adds x11rb with XInput on Linux. A handle alone cannot establish tablet support. These feature checks establish dependency reachability only.

## Platform preparation

Follow the upstream [installation guide](https://gpui.rs/docs/installation/). Use an isolated dependency cache, a dedicated target directory and one writer. Preserve source, lock and compiler identities between runs. Never infer a successful GPU or tablet test from a virtual display.

| Host | Native preparation and evidence |
| --- | --- |
| [Linux](https://gpui.rs/docs/platforms/linux/) | Use a C/C++ toolchain, pkg-config, Fontconfig and FreeType development files, Wayland, XCB and both xkbcommon and xkbcommon-x11 development libraries. On Debian or Ubuntu the upstream list includes build-essential, pkg-config, libfontconfig-dev, libwayland-dev, libxkbcommon-dev, libxcb1-dev, libxkbcommon-x11-dev and libvulkan1. Verify a real compatible Vulkan or OpenGL driver separately. Test both a Wayland session and an X11 session. Record the actual protocol, driver and display scale. Distinguish XWayland from native X11. Verify desktop portals and session services if used. |
| [macOS](https://gpui.rs/docs/platforms/macos/) | Use the matching Apple Rust target and full Xcode with an active macOS SDK. Check `xcode-select -p`, `xcrun --sdk macosx metal --version` and `xcrun --sdk macosx --find metallib`. Verify the actual deployment target and Metal device on each supported architecture. Shader target settings alone do not establish OS compatibility. |
| [Windows](https://gpui.rs/docs/platforms/windows/) | Use the target-specific MSVC developer shell, Visual Studio C++ tools, Windows SDK, resource compiler and a Direct3D 11 driver. Verify `where.exe cl`, `where.exe link` and `where.exe rc`. Verify SDK fxc.exe discovery for a native release build. A debug check can succeed without the release shader compiler. Test each claimed architecture separately. |

For Debian-based private staging use signed distribution metadata matching the host release and architecture, verify archive digests, and extract the development packages plus their required dependencies into an empty private prefix with `dpkg-deb -x`. Set process-local PKG_CONFIG_PATH, PKG_CONFIG_SYSROOT_DIR and LIBRARY_PATH to that prefix with its actual multiarch directories. Inspect `pkg-config --cflags --libs` and resolve relative library symlinks inside the prefix. Check runtime lookup separately. A versioned runtime library alone does not supply a development linker name. System installs require separate authorization.

## Pull request check

The [GPUI workflow](../../.github/workflows/gpui.yml) runs on public pull requests that change this experiment or that workflow. It checks the exact PR head in a separate workspace on a standard Linux runner. It allows up to two compiler jobs with at least four CPUs and 12 GiB of available memory. Test execution stays serial. The job logs resource headroom and uses one temporary build directory for all configurations.

The job runs strict Clippy for default, combined Linux input and connected native viewport with input. For default and connected builds, [ci-tests.sh](ci-tests.sh) checks the Cargo-reported application link during test preparation, runs the ordinary suites without filters and checks both indexed layer lookups. Keep each ignored device fixture pending until separately exercised. Linking alone cannot establish launch, artwork parity or real pen input. Use the manual matrix below for platform qualification and changes confined to shared dependencies.

## Serial qualification

Start at the repository root on a full disposable source copy. Rustup selects a toolchain from the working directory, even with an explicit manifest path. For these root-level commands, set `RUSTUP_TOOLCHAIN=1.100.0` in a dedicated shell with that toolchain already installed, or put its bin directory first on PATH for this session. Running Cargo from this experiment’s directory selects the local rust-toolchain.toml with Rustup. Python 3.11+ is needed for the optional checks below. Preflight and graph checks use frozen Cargo operations. The report mode reads a completed test log and queries the host configuration. The manifest check is intentionally smaller than a dependency resolution. Keep the host triple, profile, features and build environment in the receipt. Scope formatting to the experiment because Cargo’s all-packages formatting can walk path dependencies.

```sh
python3 experiments/gpui-port/qualify.py preflight
python3 experiments/gpui-port/test_qualify.py
```

Only the assigned native qualification owner should fetch missing sources or build. Check free space on the cache, target and temporary volumes before acquisition and again before compiling. Reserve enough space for each step and the agreed free-space floor. Keep CARGO_HOME and CARGO_TARGET_DIR isolated from the supported application. Run the following Bash commands in order. On Windows use the MSVC developer environment with the corresponding host triple.

```bash
set -euo pipefail
manifest=experiments/gpui-port/Cargo.toml
host=$(rustc -Vv | sed -n 's/^host: //p')
test -n "$host"
cargo fetch --manifest-path "$manifest" --locked --target "$host"
python3 experiments/gpui-port/qualify.py graph
reports=$(mktemp -d)
printf 'Test reports in %s\n' "$reports"
for mode in default core-adapter native-viewport gpui-input wayland-tablet \
    native-window-handle x11-tablet native-viewport,gpui-input,wayland-tablet \
    native-viewport,gpui-input,wayland-tablet,x11-tablet
do
    flags=()
    if [[ "$mode" != default ]]; then
        flags=(--features "$mode")
    fi
    cargo check --manifest-path "$manifest" --frozen --jobs 1 --all-targets "${flags[@]}"
    cargo clippy --manifest-path "$manifest" --frozen --jobs 1 --all-targets "${flags[@]}" -- -D warnings
    cargo test --manifest-path "$manifest" --frozen --jobs 1 --color never --lib --bins --tests "${flags[@]}" \
        -- --test-threads=1 --format pretty --color never 2>&1 | tee "$reports/$mode.log"
    python3 experiments/gpui-port/qualify.py report "$mode" "$reports/$mode.log"
    cargo test --manifest-path "$manifest" --frozen --jobs 1 --doc "${flags[@]}"
done
```

Keep the merged log and pipeline exit status. The report checks each target by its Cargo path. The focus editor, connected focus and panel focus contracts now run in the library against the private registry. All eighteen original cross-owner cases and the distinct renderer-free Studio shell cases are individually required by name (including their existing Unix gates); the same shell and registry tests are no longer duplicated in separate integration binaries. The workspace integration binary retains its five independent cases. The application binary tests its actual launch option dispatch and the existing native worker case on its Linux native-viewport gate. The library, binary and ordinary integration suites each require at least one pass and no failed or filtered cases. Seven adapter-only targets are empty when `core-adapter` is disabled. Enabling `native-viewport` also enables the adapter. Check the adapter and action cases by name.

The four native suites below each contain one opt-in case. A closed gate requires a zero-test summary. An open gate requires the exact ignored case in the ordinary run. The gallery also requires an ordinary pass for `native_pixel_witness_pads_only_clear_right_and_bottom`. The other three suites contain only the opt-in case. Each device check remains pending until its separate execution passes. A missing suite fails in every mode.

| Integration target | Gate | Additional prerequisites |
|---|---|---|
| `direct_selection_contract` | Native viewport | Editable GPU |
| `failed_bind_close_contract` | Unix and native viewport | Real GPU with constrained device limits |
| `native_material_gallery_contract` | Unix and native viewport | Offscreen GPU and original CIE D65 and 1931 data |
| `paint_study_receipt_contract` | Unix and native viewport | Offscreen GPU and serial worker |

Keep the first failure, command, output, exit status and lock hash. Distinguish missing dependencies, compile errors, link errors, failed tests and unavailable displays.

### Opt-in fixtures

List the ignored cases for the combined mode. Match each name to its `#[ignore]` reason in `src/` or `tests/`. Account for platform gates separately. Preserve the serial slot and run each case only with its required device, filesystem, exact source checkout or original CIE files available. Mark missing prerequisites as blocked.

```bash
combined=native-viewport,gpui-input,wayland-tablet,x11-tablet
tests=(cargo test --manifest-path "$manifest" --frozen --jobs 1 --features "$combined")
"${tests[@]}" --lib --bins --tests -- --ignored --list
```

Run eligible cases separately. Use the full name from the list and the matching target selector. A zero-match filter exits successfully in libtest, so check the named pass and its summary. The following commands cover all four native suites and the pen fixture. Use the same checks for every remaining ignored case, selecting `--lib` or `--bin NAME` for unit tests.

```bash
check_gpui_fixture() {
    local target=$1 name=$2 log="$reports/$1-${2//:/_}.log"
    "${tests[@]}" --color never --test "$target" -- \
        --ignored --exact --test-threads=1 --format pretty --color never "$name" | tee "$log"
    grep -Fx "test $name ... ok" "$log"
    grep -F 'test result: ok. 1 passed; 0 failed; 0 ignored;' "$log"
}
check_gpui_fixture direct_selection_contract \
    closed_tool_deselect_has_one_undo_step_and_preserves_exact_layer_bytes
check_gpui_fixture pen_history_contract \
    editable_gpu::editable_pen_pressure_tilt_eraser_and_one_undo_per_press
```

On a qualified Unix host, run the failed-close fixture with the required device limits. The gallery fixture requires the original CIE files set through `PROCRAFT_PIGMENT_D65_CSV` and `PROCRAFT_PIGMENT_CMF_CSV`. The paint study can run independently of the CIE data.

```bash
check_gpui_fixture failed_bind_close_contract \
    failed_canvas_close_refuses_twice_and_retains_the_same_session
check_gpui_fixture native_material_gallery_contract \
    native_aged_material_history_survives_gallery_reopen_but_not_compatible_copy
check_gpui_fixture paint_study_receipt_contract \
    cross_panel_same_stamp_and_turn_cannot_deliver_a_previous_client_receipt
```

### Launch

Use the [documented launch](README.md) on a graphical host. Close each window before starting the next run. Record the executable path and SHA-256 for each mode before rebuilding. Capture diagnostics and verify clean exit after the last window closes.

```sh
cargo run --manifest-path experiments/gpui-port/Cargo.toml --frozen --jobs 1
cargo run --manifest-path experiments/gpui-port/Cargo.toml --frozen --jobs 1 --features core-adapter
cargo run --manifest-path experiments/gpui-port/Cargo.toml --frozen --jobs 1 --features native-viewport,gpui-input,wayland-tablet,x11-tablet
```

## Acceptance record

For each row record pass, fail or blocked, the executable digest, fixture identity, OS, backend, display scale, device and driver, reproducible actions and observed result. An unconnected control or unavailable hardware leaves its row open. Retain original artwork and measure on disposable copies.

| Gate | Required observation |
| --- | --- |
| Launch and access | A visible responsive window opens. Exercise Studio, Canvas only, inspector changes, resizing, minimum widths and scale transitions. Check focus order, keyboard activation and screen-reader names. Close, reopen and quit without a stale window or callback. |
| Real artwork | Open a known asymmetric layered fixture with transparency and corner marks. Confirm session identity, active layer, brush, zoom and orientation. A stroke changes exactly the expected layer and produces one undo entry. Undo restores the prior pixels, redo restores the result, save to a new file and reopen in the supported app. Compare pixels and layer metadata. A cancelled or failed save leaves the original intact. |
| Native tablet | Use [input admission](INPUT.md) with hardware traces. Correlate native device, tool, contact, timestamp, viewport generation, dispatched samples and core history. Vary tip pressure through light and heavy strokes. Tilt along both axes and in opposite directions. Verify normalized pressure, inclination and azimuth, explicit unknown tilt, physical eraser identity, hover without paint, and correct brush restoration. Test on every claimed backend. macOS trackpad force is a negative control. |
| Promotion and concurrency | Replay one physical pen contact while compatibility mouse events are emitted. Require exactly one begin, one terminal event, one stroke and one undo step, with zero extra paint from promoted mouse events. An independent mouse still works. Repeat with simultaneous touch, a tool flip, capture loss, focus loss and an out-of-bounds release. Require ordered cancellation, no stuck state and no cross-session effect. |
| Presentation parity | Compare identical viewports against the shipped renderer. Record raw rendered target bytes and a displayed capture separately. Confirm row stride, corner order, channel order, alpha handling, color space and exact device-pixel alignment at fractional scale. Exercise transparent content on a known background. Reject unsupported staging formats. Compare lossless like-for-like target data exactly and document any justified display conversion tolerance before judging the capture. |
| Performance and lifetime | On matched hardware and fixtures, capture warm-up and steady-state runs, median and p95 input-to-visible-frame and frame times, dropped or stale frames, CPU and GPU peak memory, staging bytes and pending frame counts. Include idle, rapid strokes, pan, zoom and repeated resizes. Verify bounded backlog and resource retirement after settling. Report deltas against the supported application and the agreed budget. A frame counter alone cannot prove presentation or GPU completion. |
| Recovery | Exercise minimization, monitor changes, device or surface loss where supported, document replacement and shutdown with input and readback outstanding. Check rejection of stale generations, exactly-once permit release and cancellation quiescence before detach. A failed recovery must preserve the document and report a recoverable error. Reopen and verify the next stroke. |
| Packaging | Use a separate unsigned local artifact with distinct identity. Verify its digest, target architecture, loader dependencies, shader and font resources, licenses and launch in a clean user profile. Repeat artwork reopen and pen checks on the packaged binary. Verify existing file associations, user data, supported executable and release outputs are untouched. No signing, publication or release workflow change is part of this check. |

GPUI 0.3.0 documents MousePressureEvent as macOS force-trackpad input. MouseMoveEvent lacks tablet identity and tilt. A native source must establish provenance before [dispatch](DISPATCH.md). A functioning [adapter](CANVAS-ADAPTER.md), [action map](APP-ACTIONS.md) or simulated sequence alone cannot qualify the hardware path.
