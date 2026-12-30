# Native platform services for the experimental desktop

The module targets GPUI and gpui_platform 0.3.0. The optional `core-adapter`
feature uses Menrva's existing CanvasSession. These APIs have no standalone
window, document store, renderer, plugin dispatcher or second input loop.

## Connecting a window

Create one `Services::new(window)` per window on the GPUI thread. Keep all
picker and prompt tasks alive through completion. Register
`lifecycle::intercept_close` once during window setup. Use a weak view
reference in callbacks. GPUI owns native UI, including clipboard access.
The serialized document worker owns all core operations and filesystem
checks. Even reading `edits()` can wait for core history.

Use `Document::Gallery(generation)` with a fresh generation for every
gallery entry. For an attached canvas, capture `artwork::Canvas::document`
from the matching session, current dispatcher token and last confirmed
durable revision. An unknown saved revision is dirty. Never pair a token
from one session with a reference to another.

The worker must check pending input, gestures, commands, editors, plugins,
storage and GPU custody before running a service. Pause mutation and
complete the dispatcher's cancellation and drain protocol before taking
the final snapshot for a destructive transition. Quiescent touch input
alone cannot certify this barrier. Preserve the old artwork on refusal.
Never acknowledge a TouchCommand on submission of an asynchronous task.
The touch CopyPaste command requests a menu and cannot be treated as paste.

A pending value owns one non-cloneable request through processing and UI
delivery. Recheck a **fresh** document snapshot on the worker and again
through `Services::deliver` on the original window. Do not cache a
successful check across a yield. Owner teardown or `cancel()` revokes the
receipt. The OS modal may remain open. Keep draining it to prevent a second
modal until the old request retires. A dropped receiver, backend failure,
user cancellation, stale completion and unsupported input have different
results. A mutation that already started can still commit. Always refresh
the worker snapshot and never blindly replay a mutation.

## Files and clipboard

| Origin | Handling |
| --- | --- |
| `open`, `dropped`, explicit file-list Open | Require exactly one absolute, losslessly representable file path. Admit .procraft and .procreate layered packages, .ora via OpenRaster and .png via tagged PNG. Reject ambiguous lists, unsupported suffixes, symlinks at the final component, empty files and sources over 512 MiB. Models, brush libraries, palettes and raw ZIP dispatch require their own consumers. |
| `artwork::open` | Decode on the worker into a detached candidate. Keep the source for package time-lapse import. Run `confirm_replacement`, await the response and use `deliver` after a fresh worker check. Keep the candidate detached until the document owner can safely replace the old session and preserve any required history and time-lapse. |
| `save_as` | Suggest `Canvas::suggested_name` in a known local directory. Require an exact .procraft selection. Do not rewrite the platform-confirmed path. Supply a private scratch root, a real seed and the real time-lapse context to `Canvas::stage`. Private oil and model export are declined. The core writes only an unpublished package inside a newly created stage. Dropping it attempts to remove the file and empty directory. |
| `clipboard` | Use `Incoming::Paste` only for explicit external image paste. A single file-list entry yields a separate Open proposal. Never interpret text as a path or automatically open a file for Paste. Reject mixed entries. Keep focused text-editor shortcuts with their editor. |
| `paste_external` | Accept static RGB or RGBA PNG, 8 bits per channel, up to 128 MiB encoded, 32 million pixels and 16,384 per side. Preflight the header and chunk bounds, then use the core upright decoder. Forward straight RGBA to the mask or normal image insertion route. On a layer result enter the actual transform path. This route makes no promise of profile conversion or lossless same-app paste. |
| `copy` | On a supported target request layer or canvas copy from the worker. Use core straight-alpha conversion, profile and PNG encoding. Deliver the prepared image via `publish_copy` and surface the raster limitation notice. GPUI returns no publication acknowledgement. Never cut based on submission. |

The application must supply its own overwrite review, stale target checks,
atomic publication, cleanup recovery, and successful save receipt. Staging
does not mark an artwork saved. Local path validation is admission only.
The core package reader reopens paths and can allocate for the whole file.
Use the document owner's reviewed, stable inputs where paths may be replaced.
The byte limit cannot bound every decoded archive allocation. Do not extend
the experiment to untrusted remote paths without a separate custody review.

## Lifecycle and qualification

Veto a close synchronously. The deferred callback begins the worker
barrier. Route both explicit Quit and native Close through `request_exit`.
Only the explicit second button can discard dirty edits. Keep editing
allows the user to save first. A missing or unexpected answer cannot grant
permission. Recheck the live window, revision and `Barrier::Drained` at
`finish_exit`. A failed barrier consumes permission and requires a new
decision. Close removes that window. Explicit Quit requires the same sole
live window at both checks. Do not use an app-quit notification as a veto.
OS-forced termination and global multi-window coordination need separate
handling. Activation and fullscreen are requests. Observe `window_state`
on subsequent events without repeating toggles.

| Platform | Prerequisites and checks before enabling |
| --- | --- |
| Linux | A working X11 or Wayland session, the GPUI font and graphics dependencies, and a session D-Bus with a functioning xdg-desktop-portal FileChooser backend. Exercise missing portal, cancellation, file drops and the GPUI prompt fallback under both display protocols. Pinned X11 publishes clipboard text and Wayland advertises text and a private MIME type. Image publication is disabled on both. |
| macOS | Xcode and platform SDK, a graphical AppKit session and compatible graphics hardware. Test NSOpenPanel and NSSavePanel, NSAlert sheet dismissal and button indices, sandbox grants where applicable, pasteboard PNG interoperability and application Quit. |
| Windows | MSVC build tools and Windows SDK, a desktop session and compatible graphics drivers. Test picker ownership, TaskDialog cancellation, Unicode paths, external file lists, PNG and unsupported bitmap clipboard formats and fullscreen restoration. |

GPUI's asynchronous clipboard API may perform a synchronous platform read
before returning a ready task. Measure latency with a slow foreign owner.
Test repeated activation, input cancellation, GPU loss, window teardown and
late replies with disposable artwork. Device pen pressure, tilt, eraser
identity, promoted mouse deduplication and presentation remain independent
native gates. A policy test cannot qualify any OS interaction.
