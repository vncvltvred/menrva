# Staged viewport parity transport

This is a second independent experiment, following [the viewport contract](VIEWPORT.md).
The Rust `staging` module manages the bounded **CPU** part of a reference
presentation. It cannot verify a GPU operation itself. The native GPUI shell
still does not present a painted document; no native GPU texture import or
device sharing has been implemented.

## Actual GPUI 0.3.0 contracts

The exact tagged source, rather than the latest documentation, establishes
the relevant interfaces:

- [`assets.rs`, lines 501–608](https://github.com/zed-industries/gpui/blob/v0.3.0/crates/gpui/src/assets.rs#L501-L608):
  `RenderImage` stores BGRA image frames, creates a unique image ID for each
  instance, and exposes `as_bytes` and `size`. Its constructor accepts data
  convertible to `SmallVec<[image::Frame; 1]>`. The image crate's `RgbaImage`
  buffer is the storage container; the content required by GPUI is BGRA.
- [`img.rs`, ImageSource](https://github.com/zed-industries/gpui/blob/v0.3.0/crates/gpui/src/elements/img.rs):
  `ImageSource::Render(Arc<RenderImage>)` and its `From` impl provide a public
  CPU-backed image route; `img()` eventually calls `Window::paint_image`.
- [`window.rs`, lines 5917–5965](https://github.com/zed-industries/gpui/blob/v0.3.0/crates/gpui/src/window.rs#L5917-L5965):
  `paint_image` is a paint-phase method. It validates visible bounds, obtains
  an atlas tile keyed by image ID and frame index, and uploads borrowed frame
  bytes. Clipping does not make an arbitrary external GPU texture compatible.
- [`window.rs`, lines 6031–6072](https://github.com/zed-industries/gpui/blob/v0.3.0/crates/gpui/src/window.rs#L6031-L6072):
  `paint_surface` is gated to macOS/iOS and accepts a retained CVPixelBuffer.
  `drop_image` requests sprite-atlas removal considering current and next
  frame image sets. Its return is not a producer or consumer GPU fence.
  An image per canvas frame requires explicit retirement and an atlas-memory
  qualification, not only dropping Rust references.
- [Tagged dependency declarations](https://github.com/zed-industries/gpui/blob/v0.3.0/Cargo.toml):
  GPUI uses image 0.25.1-compatible and smallvec 1.6-compatible types.
  Resolve a matching image and smallvec package with the GPUI dependency lock
  when integrating; this source-only increment adds neither dependency.

GPUI layout needs to place the one rendered image in the exact admitted
viewport's logical rectangle. Set an explicit image size and fill behavior;
the image contains the engine's entire target, so an extra aspect-fit calculation
or zoom transform would move input relative to the canvas. Do not interpret
the image's intrinsic physical-pixel size as logical points.

## Staging admission and pixel identity

The only admitted source is a top-to-bottom four-byte target using a declared
sRGB-encoded RGBA8 or BGRA8 format. It must be the session's rendered target
from `CanvasSession::draw`, not a document composite or a thumbnail.
The existing `menrva_gpu::read_texture` returns tightly packed top-down pixels;
other readback backends may explicitly declare a row stride, including padding
on the final row. The adapter checks exact extent, color encoding, format,
stride and total length. Linear, Display P3 and bottom-up input is rejected
rather than relabeled, and each visible alpha byte must be 255. This initial
opaque display-target restriction makes premultiplied and straight RGB
equivalent; alpha-preserving document presentation is a separate contract.

Reserve the source bytes and one frame slot from a shared `StagingPool`
*before* asking the device to allocate/read. The `StagingJob` may consume an
existing bounded readback Vec, or be consumed once into a self-contained
`StagingBuffer` for caller-filled bytes. Padding is compacted and red/blue
swapped in place, with no new full-size frame allocation. The reservation
tracks the source allocation's capacity even after truncation. A malformed,
stale, incomplete or unproved frame is refused, and failed/dropped jobs
release the permit. The producer's `RenderReceipt` must match the request
ticket, have an advancing session frame counter, not report device loss,
and explicitly report target render plus matching copy completion. A boolean
or enum is only a receipt boundary: the native backend must establish the
actual proof. `CanvasSession::frames_drawn()` and plain texture-copy completion
do not jointly prove successful GPU rendering, as detailed in VIEWPORT.md.

In particular, the stronger existing `menrva_gpu` internal
`read_rendered_texture` accepts the render encoder and associates the first
strip's copy with its commands. It is not the public session host API, which
already submits its render. Qualify a checked render receipt before wiring
the staging path; the current prototype purposely refuses submitted-only or
copy-only metadata. Do not invent a receipt just to populate the viewport.

The pool permits at most the configured aggregate frame count and bytes across
pending jobs, current frames, and superseded consumer leases. A full pool is
backpressure: skip another readback until a permit releases, and request
another real frame as needed. The pool does **not** count allocation overhead,
engine command resources, GPU staging buffers, extra image-constructor
copies, atlas textures or compositor resources. Those must be bounded by
their owners and measured separately. If the caller transfers an existing
Vec, its allocation must have been reserved before readback and its capacity
must not exceed the reservation.

## Image construction and retirement

The following is the intended glue after the backend provides a verified
`CpuFrame`. It is deliberately not part of the compiled shell yet. The
constructor must consume the existing BGRA Vec without converting or
copying the channel values. With GPUI's resolved `image` and `smallvec`
dependencies:

```rust,ignore
let lease = cpu_frame.into_presentation(|bgra, extent| {
    let buffer = image::RgbaImage::from_raw(extent.width, extent.height, bgra)
        .ok_or("invalid CPU presentation dimensions")?;
    let frames = smallvec::smallvec![image::Frame::new(buffer)];
    Ok::<_, &'static str>(std::sync::Arc::new(gpui::RenderImage::new(frames)))
})?;
let lease = std::sync::Arc::new(lease);
// Transfer the Arc<PresentationLease<Arc<RenderImage>>> into the viewport
// completion envelope. The actual UI element takes a clone of the
// RenderImage while retaining its owning lease through retirement.
```

A current frame can be reused without reconstructing `RenderImage` every
UI redraw; a new accepted frame needs a new ID. Retain each presentation lease
through the consumer's confirmed retirement so the byte budget cannot be
released ahead of resource ownership. On replacement, use
`Window::drop_image(old_image.clone())` and let the GPUI backend finish its
current/next painted frame and the required graphics work. The public
`drop_image` call alone does not authorize recycling a native GPU resource;
this transport is CPU-only, and the atlas's own resource lifetime is separate.
Retirement must be bounded and tested on each platform; until there is a
reliable completion policy, run a small, bounded parity capture rather than
a continuous animation loop.

## Verification and remaining qualification

Run the standard-library-only suite with Rust and no GPUI dependencies:

```sh
rustc --edition 2024 --test experiments/gpui-port/src/lib.rs -o /tmp/menrva-staging-tests
/tmp/menrva-staging-tests
```

The suite exercises actual byte-level padded RGBA and packed BGRA fixtures,
stride overflow, color/profile/row-order mismatches, nonopaque input, short
or excess-capacity buffers, stale or copy-only receipts, another window's
ticket, source allocation admission and consumer-lease backpressure.
Those tests verify this adapter's contracts, not driver correctness.

A native build, real Menrva target receipt, tagged GPUI image constructor,
atlas retirement over long sessions and color-managed display comparison all
remain integration gates. The native GPUI dependency is unavailable in the
offline qualification environment. No native binary, measured latency or
GPU performance claim is made.
