# Connected focus contract

The executable's Unix development fixture now has a real, opt-in document/renderer connection. It is still **not a connected drawing studio**. The fixture creates a new private development document, obtains a worker binding, and admits a canvas only after the current frame is accepted into the GPUI scene. Its `Bridge` intentionally refuses command invocations, returns no native panel controllers, and has no physical pointer reader. Settings and the workspace chooser are mounted. Palette, menu, SearchEditor and reviewed three-choice DecisionDialog models are separate reusable surfaces, **not mounted by this fixture**. The currently mounted close flow uses the platform service's explicit Keep editing/Discard native prompt, not the new decision component.

## Ownership exercised here

`src/native_focus/connected_focus_contract.rs` imports the executable's actual `studio_shell.rs`, the same generic registry used by NativeFocus, and the experiment's actual dispatcher, NativeInput and platform-service receipt gate. Tests cover:

- Reset on connection from the disconnected workspace. The old modal and pending keyboard press are invalidated, the selected layout survives, and no canvas focus target exists until a new `Gate::painted` receipt.
- Workspace navigation during an admitted pen capture. A focus loss returns a FIFO `CancelAll`; a later geometry transition keeps the mandatory worker retirement barrier distinct. Repeating the input-admission update does not cancel the capture twice. The worker cannot resume until its independent quiescence witness, and the old capture and dispatch token cannot reach the freshly admitted canvas. This is a synthetic report/recording SessionPort test for the future real input owner, not a physical-pen claim for the fixture.
- The mounted feature surface advertises unavailable rows without handles; only Settings is admitted with the fixture's controller availability. Modal owner replacement and stale callbacks do not activate a row or restore an old drawer. No absent palette, menu, search, or decision control is asserted to exist.
- A close during viewport retirement cannot overtake in-flight frame delivery or the resume receipt. Foreign frame tickets cannot release the pending slot. The new worker token must retire separately with a fresh quiescence witness. A stale reviewed document or cancelled/unknown native prompt answer does not authorize close. The service gate test does not manufacture a `Services::Clearance` or perform a `DocumentSession` commit.

The focus tests exercise opaque handle identities and exact model paths, not a simulated GPUI toolkit. `Gate::painted` is an explicit scene-witness input to the contract test; it is not a measured GPU, compositor, or native accessibility result. The real development host's raw key policy remains `KeyPolicy::default` and does not authorize unmounted command-surface shortcuts.

## Pinned GPUI 0.3.0 desktop acceptance

Run after the exact native-feature dependency graph is available. Use a trusted private canonical directory; never point the fixture at an existing artwork store. No user data or preexisting preferences are needed.

```sh
cargo test --manifest-path experiments/gpui-port/Cargo.toml --locked --lib native_focus::connected_focus_contract -- --test-threads=1
cargo check --manifest-path experiments/gpui-port/Cargo.toml --locked --all-targets --features native-viewport
private=$(mktemp -d)
cargo run --manifest-path experiments/gpui-port/Cargo.toml --locked --features native-viewport -- --gpui-new-fixture "$private/development"
```

Record the exact commit, renderer/backend and native build/test results. Start without the fixture flag first: the window must say disconnected and expose no canvas input. With the flag, observe the Startup/Waiting/Connected transitions and scene-receipt log; no painting, save or command execution should become available merely because the renderer is connected. On an actual desktop, use Tab/Shift+Tab, Enter/Space down/up, arrows, Escape, pointer and the platform's assistive technology. Verify the workspace chooser traps focus to its exposed subtree, labels are real, unmounted features do not activate, the chosen layout is applied once, keyboard-only activation has one observable result, and returning from Settings restores a valid workspace target rather than a stale row. Repeatedly resize or minimize the fixture during render; a new input admission needs a current frame. Close while a frame or resize is pending, choose Keep editing, and verify a fresh scene before reopening the prompt. Then explicitly choose Discard to close the disposable development document. No OS test should assume a synthetic key-up or stale frame is a real permission.

Source review of the pinned GPUI crate confirms `Window::on_window_should_close`, deferred callbacks, `Window::has_active_prompt`, `Window::remove_window`, `FocusHandle::is_rendered`, `FocusHandle::is_focused`, and the platform focus/visibility queries used by the shell. The close callback always vetoes first; modal approval, worker terminal outcome and actual window removal are distinct. Keyboard-generated `ClickEvent::Keyboard` must not be dispatched in addition to the root capture's activation ticket. Real platform focus/assistive event delivery, physical device provenance, GPUI GPU presentation and full core-enabled native execution remain separate acceptance gates.
