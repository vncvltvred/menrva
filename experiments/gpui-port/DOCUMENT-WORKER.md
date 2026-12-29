# Studio document worker

This is the single owner of the active `DocumentSession` in the experimental shell. The UI holds a `DocumentWorker<J, D>` and polls it. It never owns a second document or sends a GPUI entity, context or window through the channel. Register this module beside the existing document session export in the experiment's library.

```rust
#[cfg(feature = "core-adapter")]
pub mod document_worker;
```

## Start and poll

1. Obtain the actual Gallery `Arc<ArtworkStore>` and the desktop's existing private open-lock directory through the application services. Use the chosen dispatcher request and sample limits in `Config`. The outer capacity counts in-flight commands, including completed but unread replies. It accepts 1 through 256. Both channels reserve one additional place for `BeginRetirement`.
2. Call `DocumentWorker::spawn(config, factory)` once. A successful spawn means a thread exists. Submit `Command::Open(start)` with the initial `worker.ticket()`. Use a real `Start` from the document session API. An empty slot can accept Open or Stop. A failed Open leaves the slot empty. Only `Event::Opened(token)` establishes a document.
3. Capture `let ticket = worker.ticket()` at admission. Require `ticket.generation() == Some(originating_token)` for each document command. Keep the native input epoch, the reviewed stamp, or the platform request alongside delayed work. Never substitute the latest token for an old callback. The ticket includes worker thread identity, a checked serial and the originating session. An accepted ticket is spent even if later cancelled. `submit` returns the original command on refusal. Full or Busy calls have no effect. Retry after progress only while the origin is current. A stale ticket requires a new user or host decision.
4. Poll from a bounded GPUI foreground task or frame callback while `pending() != 0`. Continue polling off the paint cycle during a hidden-window close. `Ok(None)` means no reply yet. Reschedule instead of spinning. For every `Ok(Some(reply))`, check the saved ticket against the request being resolved and consume the reply exactly once. `reply.current` is the generation after the command. Apply UI changes through the live weak entity on its owning thread. A delayed UI callback must check its own connection and request again. Do not turn a late frame into a frame on a replacement document.
5. `Outcome::Returned(reason, command)` means execution never started. `Outcome::Ran(Ok(event))` carries the actual operation's receipt. Handle `Outcome::Ran(Err(error))` using the document contract, including uncertain publication or retained reservations. A lost channel or protocol failure makes outstanding effects uncertain. Stop ingress and preserve recovery evidence. Never automatically repeat a write. `cancel(ticket)` only wins before execution and still requires polling. A false result gives no evidence of completion.

The queue has one outstanding frame and one outstanding input admission at a time. Each input batch is limited to 32 records, with inner dispatcher validation and backpressure still authoritative. Keep external payloads bounded as well. Queue capacity is a command count, not a bound on the size of a host job, a Gallery receipt, a time-lapse manifest or a frame. Use the native staging budget and small owned messages. History, review completion, writes, token changes and Stop are exclusive until the response is consumed.

## Worker-side adapter and lane 03

`CanvasInputOwner` contains `PhantomData<Rc<()>>`. The worker constructs `DocumentSession::new` and lazily binds one `AppActionSink` on that thread. The `Send` factory creates a local `WorkerHost`, which may itself be non-Send. It survives a cancelled retirement on the same artwork. The worker drops it after successful replacement or close. Never let it retain GPUI state.

- Implement `WorkerHost` on a local adapter implementing `AppActionHost`. Set `Job` to an enum for initial binding and the shell's unique frame job. Set `Delivery` to the matching real binding outcome or terminal shell delivery. `frame(token, session, job)` receives the active Arc on the worker only. The render adapter owns the producer. For an unshown artwork, bind the real `SessionSource` once with that Arc and real device parameters. Return its binding and `Arc::downgrade(session)` for `Connection::new`. Preserve the producer on resume. Never retry a failed GPU bind on the same canvas. For actual frames call `Job::run` on that producer. No renderer or GPU allocation is supplied by this module.
- In `Host::submit`, send `Command::Frame(job)` with the connection's ticket. A submission refusal, `Outcome::Returned`, or `Event::FrameRefused` gives back the unstarted job. Use its `cancel` with the actual refusal and route the resulting delivery once. Otherwise forward `Event::Frame` to `Studio::finish` only on the corresponding connection. Do not acknowledge a scene from a worker response. Drain every final job before a transition.
- `Host::input` retains the single native capture owner. Forward only admitted `Request` values. Preserve the source, pressure, tilt, roll, eraser and time domain. Never synthesize a second pointer from promoted mouse events. `Event::Input(Ok(()))` is dispatcher admission. A refused input returns the exact request, including lifts and cancellation. Pause ingress and resolve it in order. Use `Advance` for at most one core step, `Drain { budget }` for real action passes, and `Deadline` for touch scheduling. Do not consume a refused or uncertain action by requesting a redraw. Pass blocked receipts to `Studio::action_status`. Stop on an uncertain effect. `DirectCoreOnly` supports just Fit and the two recolor commands, with no frame jobs. It cannot serve as a full Studio host.
- Use `Snapshot` to obtain real title, selection, history and busy state. Explicit menu history, Gallery saves and compatible copy operations carry the actual `Stamp`. The worker combines the caller's `HostWork` with the local host's `work()`. Both must be settled before a write or commit. Treat `Save::Cancel` and absent package choices as cancellations. A compatible copy does not clear native dirtiness. Refresh after a write attempt. Keep picker authority and protected package targets in platform services.

## Retirement and stop

1. On `Host::retire`, freeze ingress, resolve any held refusals and invalidate native capture. Fold a barrier-related CancelAll into the mandatory core cancellation once. Submit `BeginRetirement` even behind a full ordinary queue. It seals admission until its reply. A transport cancellation does not cancel a pen stroke.
2. Drive the old token with `Advance`, bounded `Drain`, and `PollCancel { now_ms }` when a real deferred deadline is due. Respect Busy, Transition, blocked actions and faults. `FinishRetirement` must return `Reviewing(stamp)`. Obtain a fresh reviewing snapshot for `Studio::review_close` and the matching platform document. No close permission survives the drain.
3. On resize or cancelled close use `Resume(stamp)`. Forward the old token, new token and returned weak identity to `Studio::resumed`. If the review changed, refresh and resolve it first. Reset capture and measurement. A resumed session retains its history.
4. Only send `Commit(stamp, leave, Next::Close, work)` for an approved close. For replacement or reopen use the corresponding `Next`. Require the real renderer and host barriers. A refusal keeps the old review available. Forward the exact result to the shell's `close_result` for the matching approval. Only `Committed { next: None, .. }` empties the slot. The shell and services must independently finish retirement and OS approval.
5. Retain the handle outside a disposable connection until all replies have been processed. Send `Stop` only with an empty slot. Wait for `Event::Stopped` and then poll `try_join()` until it returns true. Dropping the handle early is abnormal abandonment. It attempts to cancel unclaimed work, cannot roll back a running effect and is never a successful shutdown receipt.

## Serial integration checks

After module registration and with the coordinator's native slot, run these one at a time.

```sh
cargo test --manifest-path experiments/gpui-port/Cargo.toml --features core-adapter --lib document_worker -- --test-threads=1
cargo test --manifest-path experiments/gpui-port/Cargo.toml --features core-adapter --lib document_session -- --test-threads=1
cargo clippy --manifest-path experiments/gpui-port/Cargo.toml --features core-adapter --all-targets -- -D warnings
```

After the shell and native viewport are wired, launch the assembled experimental binary with its registered native features. In a disposable Gallery test open, queue pressure, a resize during input, cancelled close, failed replacement, Save As, reopen and final quit. Check physical pressure, tilt and eraser behavior, a single stroke per pen contact, and suppression of promoted mouse events. Verify visible frames and reopened content independently of worker acknowledgements.
