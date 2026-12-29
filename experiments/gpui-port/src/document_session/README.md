# Owning an experimental GPUI document

The worker owns one active `Arc<CanvasSession>`. Core owns the artwork, layer identities, tool, editors, history, recovery and saved files. Studio receives read-only observations and sends requests tagged with the generation it observed. Never use the title or a row index as document identity.

## Integration recipe

The coordinator can add the following export beside the existing adapters in `experiments/gpui-port/src/lib.rs`. The experiment already defines the feature and optional dependency. The shell's current default build remains independent.

```rust
#[cfg(feature = "core-adapter")]
pub mod document_session;
```

1. Keep `Studio` on the GPUI thread. Store only its last accepted `Snapshot`, a bounded worker sender and the latest outstanding operation ID there. In a worker created on the final serialized host thread, call `DocumentSession::new(store, locks, request_limit, weight_limit, start)`. Reuse the app's one writable `Arc<ArtworkStore>` and pre-created, trusted, absolute `app_dir()/open` lock directory. A read-only Gallery enumeration store cannot admit an editable open. Do not start a second autosaver or let another owner change the canvas. This bridge uses explicit native saves.
2. New uses `Start::New { width, height }`. The core constructor clamps dimensions, so the bridge rejects zero or any actual dimensions differing from the requested ones. For a retained Gallery `OpenRequest`, pass `Start::reviewed(&store, || request.reviewed_path())` on the worker and retain that request through admission. This checks both sides of capturing a core review. The writable store consumes that review once. Reopen takes a fresh review bracketed by checks of the previous marker. The desktop-compatible file lock stays held, including across retained lazy layer reads.
3. Read `token()` and `snapshot(token)`. Update Studio through its entity update callback and call `cx.notify()` only if the reply belongs to the expected token and operation. A successful replacement or resume installs the new token before scheduling frames or timers. Clear the old snapshot and cached frame on rotation. Invalidate presentation when `stamp.recovery()` changes. Snapshot reads can wait for storage and restored history. Refresh on changes rather than in the render loop.
4. Bind one `AppActionSink` using `bind_actions(token, host)`. Supply the actual desktop action semantics. `DirectCoreOnly` handles only the three documented direct commands. Do not acknowledge unsupported or uncertain actions. For menu history call `history(snapshot.stamp, History::Undo)` or `Redo`. Refresh the snapshot after dispatch. The optional step name is diagnostic. An editor can change its own history without advancing the artwork's edit counter.
5. Send only CaptureRouter-admitted input to `submit`. Preserve the source epoch, session token, pressure, lean, roll and eraser kind from ingress. Drop promoted compatibility mouse events at admission. Gate new contacts on a real installed viewport with valid geometry. Retain a refused request for explicit handling. Run one `advance` at a time and use bounded `drain` passes until the preceding batch clears. Stop on refusal or fault. The renderer can upgrade `frame_source(token)` only under the same serialized ownership rules. No input, action effects, save or teardown through the weak renderer handle.
6. Intercept window close, switch and reopen before destroying the window. Freeze event ingress. Flush admitted old input and call `CaptureRouter::invalidate_session()`. If it returns CancelAll, use the dispatcher's mandatory out-of-band cancellation to satisfy that cancellation once. Call `begin_retirement(old_token)`, drain accepted requests and every returned action on the original session, and drive `poll_cancel` only at real due event times. Retry a busy `finish_retirement` on a bounded schedule. Never spin or treat an empty command vector as proof. After successful detach, read the fresh review snapshot before asking about changes.
7. Cancel the leave via `resume(old_token)`. The Arc and its history survive, the dispatcher token changes, and capture, focus, geometry and the sink must be rebound. For a clean close call `commit(stamp, Leave::OnlyIfClean, Next::Close, HostWork::Settled)`. Use `Next::Replace(start)` or `Next::Reopen` for switches. Only explicit consent to lose the reviewed state permits `DiscardReviewedChanges`. A failed replacement leaves the original in review. On success a closed owner returns no token. The host may allow window destruction only then.
8. Declare `HostWork::Settled` only when host-owned editor work, pending selection or fill, plugin effects and other writes are actually resolved and no frame can still use the retiring surface. Stop presenting and retire GPU leases before commit. Touch quiescence alone cannot witness these conditions. If an editor needs interaction, resume the old owner, resolve it there, then begin a new review.

## Saves, dismissal and file identity

| User action | Worker call and result |
|---|---|
| Save native artwork | `save(stamp, Save::Current, host)` checks the held published document and uses `save_if_idle`. A new artwork needs a destination. |
| Save As in Gallery | Capture the actual chosen root or stack via `store.capture_new_artwork_destination(folder)`. Pass the resulting receipt to `Save::As`. Core exclusively reserves a fresh child. Missing stack, foreign root, failed publication or stale edits cannot rebind the active document. |
| Cancel Save | Send `Save::Cancel` or no package selection. Neither approves leaving. For a cancelled close prompt also call `resume`. |
| Save and close | Only `SaveResult::Saved` yields a saved stamp for `OnlyIfClean`. Refresh after any failure. Inspect an unconfirmed or retained path before another attempt. Never delete a partially written folder yourself. |
| Open a compatible package | Resolve the user's explicit external file and pass `Start::ImportPackage(path)`. This invokes `open_package` and begins unsaved in Gallery. Reopening an external package requires another explicit reviewed choice. |
| Desktop Save or Save As a compatible copy | Revalidate the previously accepted path or obtain an explicit picker choice. Pass `Some(PackageCopy { target, seed, time_lapse, material_copy_confirmed })` to `save_package`. Supply the real seed and the host's completed time-lapse preparation. Pass `None` for a cancelled picker. Keep a separate path receipt only on success. |

An opened native artwork starts at its loaded edit counter, even when `edits_saved()` is absent. A fresh or imported artwork has no native baseline. For a successful save the current marker, requested directory, captured edits, actual saved edits, current edits and recovery generation must agree. On a write attempt refresh the stamp even if the save failed. A native Save As is a fresh core artwork publication. It does not promise to clone external app-managed files such as time-lapse segments.

The compatible desktop path follows `desktop/src/files.rs::save` and `desktop/src/ui.rs::saved_as`. Ask for explicit material-copy confirmation when required. A package preserves visible layers but omits native private material and undo history. Never mark native data safe to discard just because a compatible copy succeeded. Keep an imported package's time-lapse under the host's original import workflow. The core package API needs a made GPU canvas. Picker confirmation, parent access, time-lapse conversion and subsequent publication to the user are host responsibilities. The path check rejects relative, non-UTF-8, Gallery-contained, wrong-extension, symlink and mismatched create/overwrite choices at admission. It is not an exclusive filesystem transaction against concurrent external replacements. Require an independently protected target or a host-owned private staging location when that guarantee is needed.

## Source and verification

The qualified implementation uses `crates/core/src/lib.rs` for construction, tool and editor-aware history, `layers.rs` for current layer identity, `project.rs` for localized titles, edit receipts and serialization, `gallery.rs` for reviewed opens and reservations, `lost.rs` for recovery generation and the integrated `touch.rs` for quiescence. The desktop lease matches `desktop/src/held_artwork.rs`. The GPUI side uses the existing CanvasInputOwner, Dispatcher and action sink. No shared module export or window wiring is included here.

After the export is integrated, the serial qualification owner can run these commands on the assembled tree.

```sh
cargo test --manifest-path experiments/gpui-port/Cargo.toml --features core-adapter --lib document_session -- --test-threads=1
cargo clippy --manifest-path experiments/gpui-port/Cargo.toml --features core-adapter --all-targets -- -D warnings
cargo run --manifest-path experiments/gpui-port/Cargo.toml --features core-adapter
```

The last command requires actual Studio wiring to exercise the bridge. In a disposable Gallery check new, edit, Save As, cancel close, undo/redo, switch during input, stale timer rejection, reopen and close. Confirm one physical pen stroke creates one stroke, with pressure, tilt and eraser preserved and no duplicate promoted mouse events. Verify file contents by reopening them. Exercise a failed save and a cancelled system picker before permitting window destruction.
