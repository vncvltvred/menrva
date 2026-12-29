# Publishing a fresh layered package

The Linux `core-adapter` exposes `platform_services::publication` for a
single external `.procraft` copy. The existing Gallery save still owns
the saved revision, recovery state and directory lease. Exporting a copy
must leave the artwork dirty when it was dirty before export.

## Worker integration

1. Record the active document's full `Stamp` and `Document` at the start
   of `Services::save_as`. Keep one window reservation until completion.
   Cancellation before a choice needs no disk operation.
2. On the serialized document worker, compare the stamp with a fresh
   snapshot. Call `Review::from_choice` with the pending destination, live
   revision, reviewed stamp, actual `ArtworkStore` and private scratch
   root. It returns a pinned review and the same admitted choice.
   `Review::capture` also accepts an explicit `PackageTarget`.
   `ReplaceConfirmed` is always refused, even if the name has disappeared.
3. Hold the normal input, editor, action, renderer and plugin barriers.
   The worker owning the live session must call `artwork::Canvas::stage`
   with that choice, the same root, the real seed and retained time-lapse.
   Only ordinary 2D layered packages qualify. Keep private oil material
   and model artwork on their existing routes.
4. Immediately call `Retained::take(pending_stage, &current)` on the
   worker. Rejection here follows cancelled stage disposal. After acceptance
   keep the retained value through result handling. Call
   `review.prepare(&mut retained, current)` and then
   `prepared.publish(&owner, current, HostWork::Settled)` with fresh
   revisions. Claim settled work only while the worker barrier is held.
   Release the retained value after resolving the outcome and disposing
   of the original stage. A revoked window can suppress UI delivery but
   must never erase the worker's record of a possible write.

The document owner needs a staging operation that uses its own session.
Do not use its renderer-only `frame_source` or pass the external path to
the direct-writing `DocumentSession::save_package` as a fallback.
Wire the picker to the worker before enabling this route. Preserve the
owner's dialog invalidation sequence and explicitly retire consumed choices.

## Publication and recovery

The worker pins directories with open handles and addresses one validated
leaf through Linux procfs. It checks the original file again after handoff,
copies at most 64 MiB of accepted input into a separate, exclusively
created private file, and syncs it. The bounded reader permits one extra
byte to detect growth. The ZIP envelope is a truncation check. The core
must classify and reopen the private copy as layered artwork. Its decoder
and GPU resource requirements still apply.

The last lease check precedes one hard link. A concurrent occupant wins
without being opened for writing. Later cancellation cannot undo the link.
The worker removes its private candidate name, syncs file and directories,
compares the published bytes to the original and rechecks the observed
identity. No fallback may replace, truncate or delete an external file.

| Outcome | Host action |
| --- | --- |
| `Refused` | No publication by this attempt. Keep the original stage until disposal and request a fresh choice as needed. |
| `Published` | Report the observed path and byte count. Other writers can later change the file. |
| `Uncertain` | Preserve the result and stage for review. Record whether the link was acknowledged. Use the observed parent only as a review hint. Never retry or roll back automatically. |

The original stage has its own inode. The retained value owns it until drop.
Crash recovery requires separate handling. Private cleanup on drop is best effort.
If a crash leaves an extra private hard link, isolate it for review and
never rewrite it in place. Filesystem sync does not qualify hardware
power-loss behavior.

## Requirements and tests

Use an exclusively controlled scratch root and stage directories with
owner-only access, canonical paths, a trusted mount namespace and readable
`/proc/self/fd`, `fdinfo` and `mountinfo`. Scratch and destination must share
one local ext4, XFS or Btrfs mount that supports hard links and directory
sync. This filter alone does not certify an installation. Exclude aliases
of the private and Gallery trees, concurrent private writers, network
mounts and redirected scratch storage. Other platforms need a separately
qualified primitive. No conditional overwrite primitive is assumed.

Run from the experiment with a private temporary directory on the
filesystem being qualified. Run the GPU case separately on a real
offscreen-capable host.

```sh
cargo test --features core-adapter --lib platform_services::publication::tests -- --test-threads=1
cargo test --features core-adapter --lib qualified_local_filesystem_allows_one_complete_link -- --ignored --test-threads=1
cargo test --features core-adapter --lib real_package_reopens_before_and_after_fresh_publication -- --ignored --test-threads=1
```

Before enabling the picker route, exercise a real Studio export, an occupied
name, late cancellation, session replacement and close while an effect is
in flight. Verify both the reported result and the unchanged Gallery state.
