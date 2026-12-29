# Reference viewport worker

Studio owns the GPUI scene and input gate. The document worker owns the editable session, command order and sole renderer. This bridge connects their existing jobs. It adds one worker-local producer, one replaceable deadline and one backpressure flag. An idle window has no frame polling loop.

## Integration

The library owner registers `pub mod viewport_runtime;` alongside `frame_publisher`. Its native half requires the existing `native-viewport` feature, `native_viewport` and `document_worker` exports. In the binary's existing native module forward the consuming job methods.

```rust
use menrva_gpui_experiment::viewport_runtime::{FrameWake, native as runtime};

impl runtime::Job for Job {
    type Delivery = Delivery;

    fn run(self, source: &mut SessionSource) -> Delivery {
        Job::run(self, source)
    }

    fn cancel(self, reason: SourceError) -> Delivery {
        Job::cancel(self, reason)
    }
}
```

1. Keep one `runtime::Worker<Job>` in the document broker. Pass its existing `Config` to `DocumentWorker::spawn`. The factory returns `runtime::Renderer::<_, Job, _>::new(actions, Gpu::headless, limits, pool.clone())` per artwork, with a worker-local action host implementing `WorkerHost`. Its action, support and outstanding-work checks remain authoritative. Use the real product action host. The test's `DirectCoreOnly` has limited action coverage.
2. After `Opened(token)` or a committed replacement, create `FrameWake::new(token)`. Submit `runtime::Request::bind(token)` once. The request consumes the device factory on this worker, binds the editable session via `use_gpu` and returns a weak identity with its matching binding. Only `Receipt::Bound` for the live request permits `Connection::new(host, session, token, *binding)` followed by `Studio::connect`. Never retry an attempted bind on that canvas. Surface `BindFailed` to the user. The first real draw calls `show_in`. No picture-only preparation is involved.
3. Studio already coalesces dirty requests, measures the canvas and calls `NativeViewport::begin` once. In `Host::submit` construct `runtime::Request::draw(token, job)`. For both forms capture the originating token and `let ticket = worker.ticket();`, then call `request.submit(&mut worker, ticket, &mut wake)`. Retain the accepted ticket until its exact reply. No restamping delayed requests. The worker counts queued, executing and completed but unread commands toward its cap. The session token and the viewport ticket guard separate lifetimes.
4. Poll only while the broker has outstanding work. Continue the bounded foreground pump during a hidden-window drain. Match the ticket, reply generation, connection and original token. Preserve other commands for their own handlers. Resolve each frame exactly once using the table below. Immediate cancellation returns the delivery through `Host::submit`. Later deliveries go through `Studio::finish` on the original connection.
5. Implement `Host::wake` using `wake.replace(token, due)`. Replace the single foreground timer only on accepted changes. Recheck `wake.take(token, Instant::now(), false)` when fired and use `true` for the last argument on actual worker progress. If it returns true, request one Studio frame or retry an unstarted bind when still connecting. Recheck a future `wake.deadline()` after early timer delivery. New submissions consume old deadlines. Full and Busy defer one retry to progress. Never drive a timer loop for failed draws. Studio already turns `wants_frame` into one dirty bit.

| Observed result | Action |
| --- | --- |
| Immediate `Err((reason, Command::Frame(job)))` or `Outcome::Returned(reason, Command::Frame(job))` | Consume `job.refuse(runtime::Refused::Queue(reason))`. |
| `Event::FrameRefused { reason, job }` | Consume `job.refuse(runtime::Refused::Owner(reason))`. |
| `Event::Frame(receipt)` | Handle that exact receipt. `Finished` may contain a producer failure. Pass its delivery to Studio for validation. |
| `Receipt::Unstarted` | Record the typed cause. Route the optional cancellation delivery, which releases the publisher slot with the existing recoverable `NoDraw` status. A refused bind has no delivery. Stop on wrong identity, failed prior bind or uncertain worker state. |
| Lost channel or protocol error | Stop ingress and preserve recovery evidence. Execution is uncertain. Never fabricate a reply or release a still-running slot. |

## Presentation and retirement

Only the GPUI paint callback calls `NativeViewport::paint`. Studio compares its exact ticket with `acknowledged()` before opening input. A published image has no scene acknowledgement until a successful paint. Same-generation failures preserve the prior valid front. A zero-sized or moved surface, device loss or token transition hides invalid pixels. A stale completion drains the old slot without constructing an image. An explicit GPUI device-loss notification must also stop the connection and detach its view.

On resize or retirement freeze ingress, disarm the deadline and drain the exact terminal delivery through the old gate. Complete the document cancellation barrier. On `Resumed` require the original weak identity, fresh token and successful `Studio::resumed`. Install a new wake slot and measure afresh. The worker reuses the same producer across this transition. After device loss use a newly recovered session through the document owner.

**Close integration gate.** The worker's synchronous readback has no deferred producer tasks when it returns. A worker receipt alone cannot establish UI or GPU retirement. The current Studio close path detaches its viewport in `close_result`, after commit. Before authorizing commit the shell owner must also stop paint, discharge the front lease and verify any backend retirement required by the platform. An empty layout via `view.resize(Bounds::default(), scale)` after the barrier can release the CPU front while preserving the binding for a refused close. This does not prove atlas or compositor completion. Both binding and worker source hold the session until final detach and successful owner teardown. Do not treat them as weak handles or claim release of every strong reference before commit.

Use the same bounded staging pool across document changes. Budget space for a retained front and one incoming frame. CPU payload capacity excludes Menrva readback strips, device allocations and GPUI atlas storage. The GPUI image receives top-down opaque BGRA in encoded sRGB. Menrva wgpu 30 and GPUI wgpu 31 exchange no device, queue, texture or fence here. This blocking readback is a fidelity reference with no frame-rate guarantee.

## Qualification

Run serially after module registration and native dependency qualification.

```sh
export CARGO_BUILD_JOBS=1
manifest=experiments/gpui-port/Cargo.toml
cargo test --locked --manifest-path "$manifest" --features native-viewport --lib viewport_runtime::tests -- --test-threads=1
cargo test --locked --manifest-path "$manifest" --features native-viewport --lib viewport_runtime::worker_tests::owner_to_native_viewport -- --exact --ignored --nocapture --test-threads=1
cargo run --locked --manifest-path "$manifest" --features native-viewport
```

The first test command must report exactly three passes, zero failures and zero ignored tests. Zero matches fail qualification. Check all three names.

- `viewport_runtime::tests::coalesced_wake_retains_front_and_rejects_late_or_failed_replacements`
- `viewport_runtime::tests::only_the_latest_deadline_or_a_single_progress_retry_can_fire`
- `viewport_runtime::tests::retirement_waits_for_the_exact_reply_and_does_not_republish_without_credit`

Require exactly one pass from the explicit device test. It opens a disposable artwork on a real document worker and requests a real Menrva adapter. It checks a full queue, stale resize, resume, old-token refusal, front permit release, review and shutdown. It never asserts that a window was painted. CPU tests use explicit padded source rows, exact BGRA bytes and address retention. They exercise scheduling and transport only.

The executable still needs a connected broker and the host steps above. Verify one current painted frame before enabling input. Observe cancellation, device loss, close refusal and reload on the actual window. Keep physical pen, tilt, eraser and promoted mouse suppression as separate hardware gates. Follow NATIVE-VIEWPORT.md and VIEWPORT-TESTS.md for independent image and latency checks.
