# Maintainer handbook: diagnostics, development and research

The maintainer handbook follows the implementation from diagnostics and reproducible development builds to visual assets and future research. A diagnostic must identify a concrete owner and failure without leaking artwork content or growing without bound. Build-cache experiments must remain separate from release qualification. Icon rules describe the actual drawn glyph system. The dated research roadmap distinguishes implemented numerical models from proposed physical or device qualification work.

Maintain one source of truth for each fact: the diagnostic should point to the real owning operation, the build receipt to the actual compiler and package, and the scientific result to the declared model and qualification. The research roadmap is dated; a proposed mechanism is not automatically a current feature.

## In this chapter

- [The log](#logging)
- [Opt-in Forge development cache](#forge-development-cache)
- [Menrva interface icon style guide](#icons-style-guide)
- [Menrva supplemental research and implementation roadmap](#supplemental-research)

<a name="logging"></a>

## The log

A useful bug report records the events preceding the failure without requiring a second conversation to reconstruct them. Menrva’s log identifies event ownership, timing and the limits on retained information. This reference describes the shared log format used by the sibling apps.

<a name="logging--where-it-goes"></a>

### Where it goes

- **Android and iPad:** `procraft.log` in the app's own folder, `procraft-previous.log` beside it
  (`crates/core/src/app_log.rs`). Each line goes in as it comes. A log that reaches 1 MB keeps its
  first 128 KB and its last 512 KB. Help › Share log hands both on as one text file.
- **Desktop:** the same two files in the app's folder (`desktop/src/startup.rs`).
- **Privacy:** on Android and the iPad every line passes through `redact`: home folders,
  shared-storage paths and other apps' file addresses are left out. On every platform, the lines
  below add no layer name, file name, text or artwork content of their own.
- **Format:** `[  12345 ms LEVEL target] message`, the time counted from the run's start.

<a name="logging--rate-limits"></a>

### Rate limits

Every kind of line is bounded, so a session of many hours stays well under the 1 MB cap:

| Rule | Used by |
|---|---|
| Told only when the value differs from the last told of its kind, and at most once every 2 s for each kind. A burst is told as its latest value, with how many changes it held. | states (`watch_notes::log_state`) |
| First one at once, then at most one line a minute summing up everything since. | odd strokes, the main thread's waits, the drawing's pace, slow plugins, slow saves, undo steps let go for memory |
| At most one line every 30 s for the same warning. Others are counted into the next line. | memory warnings |
| Written once each. The ring keeps the last 100, and a run of the same action within 2 s is one entry with a count. | the actions trail |
| Once for each step it grows past. | GPU memory peaks (256 MB), resident memory (1 GB) |

<a name="logging--line-kinds"></a>

### Line kinds

<a name="logging--at-the-start"></a>

#### At the start

- **Header:** the app and its version, the device, the system and the ABIs, the memory and the
  app's heap, the screen, the storage free on the app's volume, the chip, wide colour and HDR
  support. Written by the platform.
- **Last runs:** how the last five runs ended (Android's exit reasons, with a native crash's
  signal, frames and last log lines). iPad: the system's crash and hang reports.
- **GPU:** the adapter, its driver, the backend and the device limits. The GPU start record is
  added at Share log, and under it why the app isn't on Vulkan where that is noted: never tried
  (the GPU's driver known to lose the device), the device lost, no canvas made, or a crash, with
  the build it was in.

<a name="logging--states-target-state-told-at-the-start-and-on-each-change"></a>

#### States (`target: state`), told at the start and on each change

| Kind | Value | Platforms |
|---|---|---|
| `thermal` | Android: none, light, moderate, severe, critical, emergency or shutdown, with the number. iPad: nominal, fair, serious or critical. | Android 10+, iPad |
| `battery saver` / `low power mode` | on, off | Android, iPad |
| `input device <id>` | name (internal devices only: an external device's name may be its owner's), `vendor:product`, kinds (stylus, touchscreen, mouse, touchpad, keys), sources, pressure, tilt, external. `removed` when it goes. | Android |
| `display` | the mode's pixels, refresh rate, rotation, HDR, wide colour | Android |
| `window` | full screen or multi-window, size in dp | Android |
| `settings changed` | `name=value` for each setting that differs from its default: numbers and switches only, no names or paths | Android (the interface, gestures and transform preferences), desktop |

<a name="logging--the-actions-trail-target-trail"></a>

#### The actions trail (`target: trail`)

A fixed ring of the last 100 actions (`crates/core/src/trail.rs`). Noting an action copies about 90
bytes under a lock, with no allocation and no log write. Each entry is written once, as a block:

```
the last 37 actions (512 in this run so far), oldest first, as the log is shared:
    -95.2 s  canvas made, 3000×2000 px, 14 layers
    -80.1 s  tool: erase
    -12.0 s  layer moved (move layer): #2 → #5 from the bottom, of 8
    -11.4 s  touch: undo
    -11.4 s  undo "move layer": 12 to undo, 1 to redo
```

The block is written:
- as the log is shared;
- as the app crashes (a Rust panic, an uncaught Kotlin or Objective-C exception, a Windows
  native crash);
- as the app goes away;
- as an artwork is left;
- as the system warns of memory;
- as the desktop app closes;
- with the next action, once entries have waited 5 minutes.

The entry kinds:
- canvas made (size, layers), canvas let go;
- tool chosen;
- a change to the layers, by its undo step's name (layers before and after, the current one's
  place);
- a layer moved (from and to, counted from the bottom);
- layer rows dragged, and let go without a move (why);
- undo and redo (the step's name, the steps left, whether the history changed), undo turned away
  while a plugin works;
- a selection made (how) or cleared;
- a transform begun (layers it moves, or not begun) and ended (kept or cancelled), with the layers
  shown;
- an adjustment opened (which, or turned away) and closed (kept or cancelled);
- gestures recognised (two-finger undo, three-finger redo, full screen, the quick menu, eyedropper
  picked or cancelled, a shape snapped, a fill, a pen gesture, the colour button tapped, held or
  dragged, and others);
- a plugin's action run (the plugin as a 16-bit number of its id, the action's place, whether it
  ran);
- a stroke ended without a lift (why).

A step's name keeps only its words up to any quote. A name holding `/`, `\`, `:`, `@` or `.` is
written as "a step".

<a name="logging--input"></a>

#### Input

- **Pointers** (Android): each device's first pointer and hover (tool, source, pressure range,
  buttons, axes), the pen's buttons, how its buttons come as keys, and each device's first pen
  stroke (samples, pressure range).
- **Odd strokes** (`target: strokes`), on every platform, as the shared touches take the input
  (`crates/core/src/odd_strokes.rs`). The line counts:
  - pen strokes of one sample, 3 or more in a row (a driver losing packets);
  - strokes ended without a lift: called off by the system, taken back as a palm, or the lift
    lost (the pointer gone, or the next press came first);
  - a mouse pressed during a pen stroke;
  - a pen's pressure stuck at 0 or at 1 through a stroke of 8 or more samples;
  - fingers landing during pen strokes (told along, not odd by themselves).

  The cost is a few comparisons for each sample. Nothing is logged for a sample.
- **WinTab and Windows Ink** (desktop): the driver, its context, its pressure range, cursors.

<a name="logging--painting-and-frames"></a>

#### Painting and frames

- **Brush chosen:** name, tool, size on the canvas, dual, wet, how its stamps are laid, and its
  streamline, stabilisation and motion filtering where 5% or more.
- **Where a frame's time went**, in each stroke's line (`target: strokes`): how long its frames
  held the canvas (what they laid recorded and sent), how long handing them to the screen took, and
  how long they had waited for the screen's image before, the median and the most of each. The
  desktop's window hands its frames over itself, so there only the first is told.
- **Canvas made:** time, size, dpi, layers, those kept compressed. Then what the canvas holds on
  the GPU against its layers' budget, and how much its undo history may take.
- **Slow frame** (a frame holding the canvas 200 ms or more): what held it (the GPU wait, what it
  laid), the brush, canvas, zoom, layers visible, new stamps, resident memory.
- **Lock waits:** a thread waiting 1 s or more for the canvas, and where it was taken.
- **The drawing's pace** (`target: pace`, Android and iPad, from the frame loop): once 30 frames are
  counted, at most once a minute, written at the end of a stroke and as the log is shared. It
  gives:
  - the time from the input being taken (or kept while the canvas was busy) to its frame shown:
    median, 95th percentile, worst;
  - how far apart the frames came while input came.

  The cost is one atomic load per input event, and the clock read once a frame.
- **Slow save:** a save of 2 s or more, giving:
  - the layers read ahead and their MB;
  - how long the snapshot held the canvas;
  - the time spent writing;
  - the rest, waiting for a quiet moment.
- **The undo history let go of old steps to stay within its memory:** how many, the MB kept (at
  most once a minute).
- **The undo history kept with an artwork:** the steps it opened with and their KB, steps left out
  (their files missing or damaged), a save that kept none and why, and the history let go to make
  room for a save on a full storage.

<a name="logging--memory"></a>

#### Memory

- **Warnings** (`target: memory`). The sources are:
  - Android: `onTrimMemory` at every level but "interface hidden", and `onLowMemory`;
  - iPad: the system's memory warning;
  - desktop: the commit charge (Windows) or memory available (Linux) within a tenth of its most,
    checked every 10 s.

  Each line gives the warning, the memory available, the resident memory where the system tells
  it, the canvas sessions alive, the last canvas made, and its GPU and undo history MB.
- **Resident memory** grown past each GB while frames are drawn, and in each slow frame's line.
- **GPU memory:** the budget at the canvas's making, each 256 MB peak, and the canvas's holdings
  when its device was lost.

<a name="logging--freezes"></a>

#### Freezes

- **The main thread's waits** (`target: freeze`): the app's own thread kept from answering 250 ms
  or more. The first is told at once, then at most one line a minute: how many, the longest, and
  what it was doing. The watch differs by platform:
  - Android: a watch thread asks every 100 ms;
  - iPad: a watch thread asks every 100 ms while the app is in front;
  - desktop: each window event and frame is timed.

  "What it was doing" is the desktop's event kind, or else the last action in the trail. Then how
  many of them were mostly waiting for the canvas (half the time or more), how many of those with a
  frame holding it, the time in all, and the longest wait: where, and who had taken the canvas.
- **Android only:** a stall of 2 s or more is told with the main thread's stack, and again once it
  answers.

<a name="logging--plugins-target-plugins"></a>

#### Plugins (`target: plugins`)

- Each plugin's first start in a run: id, version, KB of code, hooks, milliseconds.
- A plugin that couldn't start, and why. A plugin stopped, and why.
- A plugin slow to start again, or a hook taking 100 ms or more. One hook call in 64 is timed,
  so most calls read no clock (some hooks run for each sample, or many times as the interface is
  laid out). At most one line a minute.

<a name="logging--saves-storage-and-exports"></a>

#### Saves, storage and exports

- A save that fails says why, and whether the storage was found full. The storage full is told
  once until a save works again.
- Exports and time-lapse exports: each stage, a failure's codec, size and step, Cancel.

<a name="logging--crashes"></a>

#### Crashes

- **Android:** an uncaught exception's stack. A native crash's tombstone (signal, cause, threads,
  last log lines) at the next start.
- **iPad:** an uncaught exception's stack. The system's crash and hang reports at the next start.
- **Desktop:** a panic with its backtrace. Windows exceptions and Linux and macOS signals with
  frames, written by the crash handler.

The actions trail goes in with each crash where a handler runs. A native crash on Android leaves
the trail as last written (as the app went away, or on its 5-minute writes).

<a name="logging--adding-a-line"></a>

### Adding a line

- Pick the target and a rate rule from the table above.
- Never log for each sample or each frame. Count instead, and tell the count.
- Leave out anything the person named: layers, files, folders, brushes they named, text.
- Each new kind gets a test of its words, and of its bound.

<a name="forge-development-cache"></a>

## Opt-in Forge development cache

The standard Cargo toolchain, CI and release jobs remain unchanged. On Linux, the optional development helper uses [Forge v0.2.4](https://github.com/0xtlt/forge/releases/tag/v0.2.4) by default as a local LLVM cache frontend; the engine-only codegen experiment has a separate gate.

Verify the executable using [Forge's release signature instructions](https://github.com/0xtlt/forge/blob/v0.2.4/SECURITY.md), then finish ordinary locked dependency setup. The helper does not install Forge or fetch dependencies or toolchains. Offline flags govern Cargo and Forge; those flags do not sandbox project build scripts.

```sh
export MENRVA_FORGE_BIN=/absolute/path/to/verified/forge
export FORGE_CARGO="$(rustup which cargo)"
export FORGE_RUSTC="$(rustup which rustc)"
tools/forge-dev.sh engine-check
tools/forge-dev.sh engine-test
tools/forge-dev.sh desktop-check
```

Use the same exact compiler binaries across comparisons. The helper isolates Forge's target directory from ordinary Cargo and keeps its private, versioned store under the local cache directory; set `MENRVA_FORGE_CACHE_ROOT` to the same trusted local absolute directory across worktrees to reuse it. Keep the store private and local; it contains compiled artifacts. Set `MENRVA_FORGE_JOBS` only within available memory. To inspect or collect this store, use the explicit `FORGE_HOME`/`FORGE_STORE` paths described in the helper; see [Forge cache maintenance](https://github.com/0xtlt/forge/blob/v0.2.4/docs/ci.md). Do not reuse a Forge target directory with plain Cargo. No global Rust default, repository hooks, CI, remote storage, or release scripts are changed.

<a name="forge-development-cache--initial-controlled-qualification"></a>

### Initial controlled qualification

Measured 2026-12-27 on the same Linux x86-64 cloud worker, one Cargo job, Rust 1.100.0, one sample per fresh target, `check --locked --offline -p menrva-engine --tests`:

| Mode | Elapsed | Maximum child RSS |
| --- | ---: | ---: |
| Cargo / LLVM, cold target | 79.04 s | 839.7 MiB |
| Forge / LLVM, no store | 76.94 s | 838.7 MiB |
| Forge / LLVM, cold store | 74.08 s | 839.7 MiB |
| Forge / LLVM, warm store and fresh target | 1.06 s | 84.4 MiB |

The last run restored all 45 units and compiled zero; this is fresh-target cache reuse, not a measurement of ordinary incremental edits, GPU rendering or runtime throughput. The local store had about 30.6 MB apparent directory size (Forge reported 39.7 MB logical file contents). All four checks passed. The actual opt-in helper also completed fresh isolated cache targets in 2.48 s and 1.42 s with all 45 units reused and zero compiled. A separate LLVM native engine unit suite passed 732 tests, zero failed and 14 ignored.

<a name="forge-development-cache--experimental-code-generation-is-not-release-qualified"></a>

### Experimental code generation is not release-qualified

On the same host and Rust 1.100.1, separate fresh targets, one job, no shared store; the project tested the complete engine unit-test binary with explicit no target fallback and LLVM host proc-macros. LLVM compiled in 235.96 s; Forge compiled in 97.38 s. The binaries were 14,200,152 and 11,910,600 bytes, respectively. Both exposed the same 746 tests. LLVM passed 732 with 14 ignored; Forge passed 731 with one failed performance assertion and 14 ignored. All Base64 decoded byte checks in the performance fixture succeeded, but the optimized decoder's fastest-of-12 comparison repeatedly failed its 2x speed requirement: five alternating repetitions yielded fast-decoder medians of 17.5 ms for LLVM and 59.3 ms for Forge. Do not weaken the test or automatically switch to Forge code generation. This is a development-profile engine test, not release, full-app or platform performance qualification. Official artifacts remain ordinary Cargo/LLVM.

<a name="forge-development-cache--engine-only-codegen-retest-after-the-packed-base64-optimization"></a>

### Engine-only codegen retest after the packed Base64 optimization

The revised decoder keeps the historical padding/invalid input behavior while using pre-shifted lookup banks. The complete native unit suite on matching Rust 1.100.1 now passes with actual Forge codegen: **733 passed, zero failed, 14 ignored**, the identical 747 registered selectors and result as the ordinary LLVM control. Target fallback was disabled; host proc-macros deliberately stayed on LLVM.

| Fresh target, development engine test binary | LLVM | Forge codegen |
| --- | ---: | ---: |
| Compile wall time | 235.36 s | 93.41 s |
| Native suite elapsed | 48.11 s | 53.08 s |
| Test binary bytes | 14,236,536 | 11,915,336 |
| Median optimized 16 MiB Base64 decode (5 alternating paired tests) | 9.1 ms | 8.5 ms |

Every paired performance gate passed on each backend; previous Forge median was 59.3 ms. The cold engine compiler speedup is about 2.52x, but overall engine test execution was still slower. This is not full-desktop, GPU, release-profile or native-device qualification.

To explicitly exercise only the experimental engine unit suite, provision a verified Forge v0.2.4 Linux x86-64 Rust 1.100.1 plugin from its signed release archive and select the exact compiler binaries. The helper checks the compiler commit, host and plugin SHA-256. Use the ordinary LLVM presets for the rest of development and official builds.

```sh
export FORGE_CARGO="$(rustup which --toolchain 1.100.1 cargo)"
export FORGE_RUSTC="$(rustup which --toolchain 1.100.1 rustc)"
export MENRVA_FORGE_CODEGEN_PLUGIN=/absolute/path/to/verified/1.100.1/librustc_codegen_forge.so
tools/forge-dev.sh engine-test-codegen
```

This fourth preset uses a separate target and cache namespace, no shared store reuse, no target LLVM fallback and no release build. Never change the ordinary Cargo defaults just to run this trial.

<a name="icons-style-guide"></a>

## Menrva interface icon style guide

Follow the interface icon drawing system, grid, weights and existing glyph conventions.

Menrva's interface follows the inherited icon system, including original drawings by upstream contributors. `LucideIcons` contains the separate Lucide set.

<a name="icons-style-guide--where-an-icon-comes-from"></a>

### Where an icon comes from

- **Draw from the idea, never from another app's icon.** Start from what the control does ("a
  wrench", "a brush", "two stacked sheets") and build it from this guide's shapes. Don't trace,
  redraw, adapt or work beside another app's glyph, and don't feed one to a tool.
- **What we match is the slot, not the drawing.** Each icon's frame, its ink box in that frame
  (where and how big it sits), its colour and its states are measured facts, kept in
  [`assets/icons/slots.tsv`](../assets/icons/slots.tsv). An icon fills its slot's ink box;
  nothing else about the old glyph is used.
- **A distinctive mark gets our own idea.** Where a control's usual picture is one app's own
  invention rather than a common metaphor, pick a different, plain idea.
- **Every drawing is recorded.** Its master SVG lives in `assets/icons/menrva/`, it is made by
  `tools/icons/draw_icons.py`, and it has a line in `ATTRIBUTION.md` as original work.
- **A contributor's drawing** keeps its own SVG in `assets/icons/contributed/<who>/`, on this grid
  and under the same first rule. `draw_icons.py` rounds its corners to the set's smallest round and
  places it in its slot like ours; it is checked to weigh what its neighbours do where it is shown,
  and `ATTRIBUTION.md` credits who drew it.

<a name="icons-style-guide--grid-and-shapes"></a>

### Grid and shapes

- A 24-unit square; the drawing stays inside the live area 2 to 22. It is then scaled into its
  slot's ink box, keeping its proportions and centring it there.
- Solid, filled shapes in one colour (white; the interface tints it, blue when chosen). No
  outlines-only icons, gradients, shadows or text.
- Built from plain geometry: circles, capsules (a line with round ends), rounded rectangles,
  triangles with rounded corners, arcs. Outer corners are rounded by 1 unit, inner ones by 0.5.
- Details are knockouts: gaps cut through a shape, 1.2 units wide (1 for small parts). Nothing
  solid is thinner than 1.6 units, so it survives at 22 px.
- Long tools (brush, pencil, wand) lie on the diagonal from lower left to upper right, writing
  end down.

<a name="icons-style-guide--weight"></a>

### Weight

- A square-ish icon's ink box is about 18 units across; a diagonal tool runs about 20.
- Line-like parts (capsules, arcs, arrows) are 2.4 units thick; small accents (sparkles, dots)
  1.6 to 3 units across.

<a name="icons-style-guide--the-bar-first-drawings"></a>

### The bar (first drawings)

| Control | Idea |
|---|---|
| Actions | an open-end wrench with a hole in its handle |
| Adjustments | a wand with a banded tip and three sparkles (lork's drawing) |
| Selection | a dashed curve: a selection's marching path (lork's drawing) |
| Transform | a notched arrowhead on a long tail, pointing up and to the right (lork's drawing, its head shortened) |
| Paint | a long tapering handle and a curled tip (lork's drawing) |
| Smudge | a hand pointing down to the left (lork's drawing) |
| Erase | an eraser block with a band at its lower end (lork's drawing, its end drawn whole) |
| Layers | two rounded sheets, the back one up to the right (lork's drawing, set further apart) |
| Undo / Redo | a U-turn arrow: a line along the bottom turning up round a half circle and back to a head pointing back / forward (Josh's drawing; Redo is Undo mirrored) |

<a name="icons-style-guide--the-actions-panels-tabs"></a>

### The Actions panel's tabs

| Tab | Idea |
|---|---|
| Add | a plus |
| Canvas | a canvas's frame with a stroke across it |
| Share | a tray with an arrow rising out of it |
| Video | a camera, its body and its lens |
| Preferences | a switch, turned on |
| Help | a question mark in a ring |
| Plugins | a puzzle piece drawn hollow, its edge a line 1.5 wide (the sockets' necks left open): a round knob out of its top and its right, a socket cut into its left and its bottom |

<a name="icons-style-guide--a-plugins-card"></a>

### A plugin's card

In outline, as heavy as the tabs above them (lines 2 units thick).

| Control | Idea |
|---|---|
| Remove | a bin, two lines down it |
| Settings | a gear with six round teeth, its axle a ring |

<a name="icons-style-guide--the-selection-toolbar"></a>

### The Selection toolbar

| Control | Idea |
|---|---|
| Automatic | a wand with a banded tip and three sparkles |
| Freehand | a lasso's loop with its tail |
| Rectangle / Ellipse | a dashed rectangle / ellipse |
| Add / Subtract | a plus / minus cut out of a disc |
| Invert | a disc, one half solid, the other its outline |
| Copy and paste | two sheets, the front one solid |
| Feather | a feather, its vane split by the shaft |
| Save and load | a tray with an arrow coming down into it |
| Colour fill | a tipped bucket and a drop falling from it |
| Clear | a cross |

<a name="icons-style-guide--the-transform-toolbar"></a>

### The Transform toolbar

| Control | Idea |
|---|---|
| Freeform | a frame stretched across: a two-headed arrow inside |
| Uniform | a square frame scaled corner to corner |
| Distort | a skewed four-sided frame with a handle at each corner |
| Warp | a frame whose inner lines bend |
| Snapping | an upright magnet, its poles cut off |
| Flip horizontal / vertical | a solid triangle facing its hollow mirror image |
| Rotate | a tilted square with an arrow turning over it |
| Fit to canvas | four arrows pointing out to the corners |
| Interpolation | three square pixels and a round one |
| Reset | a turning arrow back, round a dot |

<a name="icons-style-guide--the-adjustments-menu"></a>

### The Adjustments menu

| Adjustment | Idea |
|---|---|
| Hue, Saturation, Brightness | a colour wheel, six segments round a hole |
| Colour Balance | a balance, a pan hanging from each end of its beam |
| Curves | a graph's two axes and an S-curve rising between them |
| Gradient Map | a bar breaking into narrower and narrower strips |
| Gaussian Blur | a dot with two rings of smaller dots round it |
| Motion Blur | a disc with speed lines trailing behind it |
| Perspective Blur | a tunnel of squares, smaller toward the middle |
| Noise | dots of a few sizes scattered over a square |
| Sharpen | a cut gem, its facets knocked out |
| Bloom | a bright disc caught in a four-point glint |
| Glitch | a block cut into three bands, each slipped sideways |
| Halftone | a grid of dots growing toward one corner |
| Chromatic Aberration | a prism, one ray in and three spreading out |
| Liquify | a block melting, three drips running off it |
| Clone | a rubber stamp over the mark it leaves |

<a name="icons-style-guide--the-colour-panels-modes"></a>

### The colour panel's modes

| Mode | Idea |
|---|---|
| Disc | a disc with a picker's ring on it |
| Classic | a square field with its picker, a slider under it |
| Harmony | a disc with two opposite points joined across it |
| Value | three upright sliders set at different heights |
| Palettes | a painter's palette, its thumb hole and paints cut out |

<a name="icons-style-guide--the-adjustment-menus"></a>

### The adjustment menus

| Control | Idea |
|---|---|
| Layer / Pencil | a single sheet / a pencil, point down to the left |
| Apply / Cancel | a tick / a cross cut out of a disc |
| Preview | an eye, its outline and its pupil |
| Undo / Reset | the bar's Undo arrow / the Transform toolbar's Reset |
| Adjust (Liquify) | a knurled knob with its pointer |

<a name="icons-style-guide--the-brush-studios-tabs"></a>

### The Brush Studio's tabs

| Tab | Idea |
|---|---|
| Stroke path | a stroke's dabs, a row of dots along a curve |
| Stabilization | a shaky line whose shake dies away |
| Taper | a stroke that thins out at both ends |
| Shape | a circle, a square and a triangle |
| Grain | a tile pitted with holes of a few sizes |
| Rendering | a paint roller |
| Wet Mix | two drops, a small one beside a large one |
| Color dynamics | three overlapping circles, their edges cut through |
| Dynamics | three chevrons, heavier as they go |
| Stylus | a pen-shaped stylus, point down to the left |
| Properties | a gear |
| Materials | a ball with a rim of light round its shaded side |
| Preview | the adjustment menus' eye |
| About this brush | a name tag with its hole and two lines of writing |

<a name="icons-style-guide--canvas-information-menus-and-panels"></a>

### Canvas information, menus and panels

| Control | Idea |
|---|---|
| About this artwork | the Brush Studio's name tag |
| Dimensions | a ruler, its marks cut in from one edge |
| Layers | two stacked sheets, the top one solid |
| Colour profile | a triangle of colours inside the ring of all colours |
| Video settings | the Actions tab's camera |
| Statistics | a pie chart with one slice pulled out |
| New brush | our round brush (handle, ferrule, bristles) with a plus beside it |
| New set | a folder with a plus cut out of it |
| New layer | a single sheet with a plus cut out of it |
| Libraries | three volumes on a shelf, the last leaning |
| New library | two volumes on a shelf, a plus beside them |
| Share (menus) | the Actions tab's tray and rising arrow |
| Open / disclose | a chevron, right / down |
| Done | a tick |
| Add | a plus |
| Full screen | a two-headed arrow from corner to corner |
| Compact / stacked cards | three bars / a card in front of another |
| Folder | a folder, its tab up to the left |
| Clear the colour history | a bin, its lid and two slots |
| Keyboard | a keyboard, its keys and space bar cut out |

<a name="icons-style-guide--gesture-controls"></a>

### Gesture controls

| Gesture | Idea |
|---|---|
| Assisted Drawing | a straight line between two handles |
| Eyedropper | a dropper, its tip down to the left |
| QuickShape | the Brush Studio's circle, square and triangle |
| QuickMenu | six buttons round a centre |
| Full Screen | the menus' corner-to-corner arrow |
| Clear Layer | the colour history's bin |
| Copy & Paste | the Selection toolbar's two sheets |
| Layer Select | two stacked sheets, the top one solid |
| Hover | a stylus held just above the glass |
| General | the Actions tab's switch |

<a name="icons-style-guide--the-copy-and-paste-panel"></a>

### The copy and paste panel

| Button | Idea |
|---|---|
| Cut | scissors, open, handles down |
| Copy | the two sheets |
| Copy All | three sheets, one behind another |
| Duplicate | the two sheets, a plus cut out of the front one |
| Cut & Paste | a sheet with an arrow leaping off it |
| Paste | a clipboard, its clip and two lines of writing |

<a name="icons-style-guide--text"></a>

### Text

| Control | Idea |
|---|---|
| Cut / Copy / Paste | the copy and paste panel's scissors / two sheets / clipboard |
| Align left, centre, right, justified | four lines of text, long and short, set that way |
| Underline | a block of text with a line under it |
| Outline | a shape with its outline drawn round it |
| Vertical | three columns of writing, the first running down to an arrowhead |
| Keyboard | the keyboard |

<a name="icons-style-guide--quickshape-and-the-drawing-guides"></a>

### QuickShape and the drawing guides

| Control | Idea |
|---|---|
| Line / Polyline | a line between its end points / three joined lines, a dot at each corner |
| Ellipse, Circle, Triangle, Equilateral, Quadrilateral, Rectangle, Square | the shape itself, solid |
| Grid | nine squares in three rows |
| Isometric | a cube, its three faces apart |
| Symmetry | a pair of wings and their mirror image across a dashed axis |

<a name="icons-style-guide--the-adjustments-kinds-grain-modes-and-the-rest"></a>

### The adjustments' kinds, grain modes and the rest

| Control | Idea |
|---|---|
| Clouds / Billows / Ridges (Noise) | wisps of mist / two rows of rounded humps / a range of sharp peaks |
| Full colour / Screen / Newspaper (Halftone) | big and small dots in a checker / dots set out in a diamond / a page with a picture and columns |
| Perspective / Displace (Chromatic Aberration) | four arrows out from a centre / a disc with its outline copy shifted off it |
| Positional / Directional (Perspective Blur) | a dot with rays streaming out of it all round / the same rays fanning out one way only |
| Artifact / Wave / Signal / Diverge (Glitch) | a mosaic of blocks / a square wave / a screen with broken lines / a line that splits in two |
| Moving / Texturized (grain) | rows of grain with an arrow along under them / the pitted Grain tile |
| Paint, painting an adjustment on | our round brush with an adjustment ring |
| Brush swipe: Share / Duplicate | the tray and rising arrow / the Duplicate sheets |
| Recent set | an hourglass, its sand run down |
| Recent swipe: Find / Pin / Unpin / Clear | a target / a thumbtack standing on its point / the tack struck through / a broom sweeping two specks |
| A plugin's settings | a cog of eight teeth round a wide hole |
| A pinned brush's mark | the standing thumbtack |
| An alert's question | a disc with a question mark cut out |

<a name="icons-style-guide--brush-set-icons"></a>

### Brush set icons

Each of the 48 is the object its name says, drawn plainly in this guide's shapes (`SET_ICONS` in
`tools/icons/draw_icons.py`, in the picker's order). Where the name is a way of working, the icon is
its tool: Sketching a pencil, Inking an ink bottle, Painting the palette, Airbrushing a spray can,
Charcoals a stick of charcoal, Textures the pitted Grain tile. Brush, Wand and Checkmark are the
round brush, the Automatic wand and Done's tick.

<a name="icons-style-guide--blend-modes"></a>

### Blend modes

The arithmetic modes are two overlapping discs: Multiply two rings solid through their overlap,
Overlay two rings, Exclusion two discs with the overlap cut away, Difference one disc with the
other's share taken out. The rest picture their idea: Normal a disc; Darken and Darker Color a
disc and a swatch with a chevron cut pointing down, Lighter Color a swatch's outline with one
pointing up; Shade a sun half sunk; Color Burn a flame, Linear Burn a campfire; Lighten a sun,
Screen a disc ringed with dots; Color Dodge a sparkle; Add a plus in a ring; Soft Light a lamp,
Hard Light a spotlight, Vivid Light a bolt, Linear Light a torch, Pin Light a thumbtack; Hard Mix
four squares; Subtract a minus, Divide a division sign; Hue the colour wheel, Saturation a drop
filled halfway, Color three overlapping circles, Luminosity a disc half solid on the slant; Behind
a solid sheet behind an outline; Height an arrow standing on a base, Linear Height a ramp.

<a name="icons-style-guide--procraft-pocket"></a>

<a name="icons-style-guide--menrva-mini"></a>

### Menrva Mini

Mini's own glyphs, where the phone's slot measures a shape the app's icon doesn't fill
(`MINI_ICONS` in `tools/icons/draw_icons.py`, masters in `mini/assets/icons/`, drawn into
`MiniGlyphs`):

| Control | Idea |
|---|---|
| Erase (the canvas cluster) | a block eraser on a slope up to the right, its bare tip parted off by a knockout and worn flat where it meets the paper |

<a name="supplemental-research"></a>

## Menrva supplemental research and implementation roadmap

Review the dated research roadmap, separating completed work from prospective models and qualifications.

Research date: 25 December 2026. This is a source-grounded technical
roadmap, not a list of already shipped features. Existing implementation,
native-tested work under qualification, and proposed changes are distinct.
Technical models have to demonstrate real application ownership and
behavior; a new label, swatch, or static thumbnail is not sufficient.

<a name="supplemental-research--1-painting-and-physical-material-models"></a>

### 1. Painting and physical-material models

The native owner already retains independent pigment/binder stock, exact mobile
and fixed quantities, an immutable 81-band spectral palette, and age cohorts
with explicit modeled oxidative time. Actual continuous brush bundle geometry,
signed finite directional transport and stationary leveling have native
qualification. These are reduced virtual models, not a continuum liquid
solver, experimentally calibrated pigment kinetics, or a model of every
painting medium.

| Priority | Supplement | Scientific and implementation boundary | Native qualification |
|---|---|---|---|
| P0 | Paper and tooth contact | Freeze the actual native paper tile, declared controls and pen-down source. Modulate existing contact once; do not infer absorption or fiber orientation from height. Keep finite stock, paint age, and its exact private raw planes under the existing material owner. | Native actual paper and projected pen, dark/light controlled contact, stale source refusal, exact conserved five-channel stock, unchanged default. |
| P0 | Larger material canvases | Replace seven dense full raw GPU planes with immutable aligned canonical tiles, retaining exact visible output and a private swap, then consider transactional regional visible upload. A lossless native sparse tile index is separate from format interchange. | Exact material/pixel parity at tile boundaries; actual save/reopen, GPU-fault rollback and history. Measure peak memory and per-stroke latency on 1K, 2K and 4K; refuse unsupported devices or work. |
| P1 | Independent finite substrate reservoir | An explicitly declared absorption/capacity map can retain part of *newly deposited binder*, separately from surface paint. No old pigment identity or network can be inferred from a photograph; absorbed material has its own custody and future chemistry. | Every introduced binder unit appears on surface, retained support, or exact returned brush. Support capacity and actual distinct age persist across save/time/undo, old paint unchanged. |
| P1 | Yield and reversible rheology | Separate directional motion, a declared yield gate, shear response, and reversible structure recovery from irreversible oxidative network. Keep the current old finite flow path exact when disabled; do not call virtual response a measured viscosity. | Distinct same-load motion/threshold experiments, actual retained age and per-channel conservation; stale or missing state refuses. |
| P2 | Spatial brush pickup and stratigraphy | Preserve cohorts in independently finite brush contact regions and expose older/drier surfaces only by explicit retained strata. Do not clone a complete model film on ordinary pickup or erase its fixed network. | Same-path overlap, no same-dab borrowing, actual age-labeled redeposition, fixed network and destination room retained. |
| P2 | Native watercolor and ink models | Separate water/solvent and pigment delivery, adsorption, wicking, deposition, diffusion and evaporation from oil. Water media are not an oil preset with a renamed binder. | Closed finite inventory, actual region-specific deposited pigment and evaporated solvent, no unexplained saturation loss; optical display separate. |
| P3 | More complete oxidative and structural models | Shared oxygen only where true local layer exposure/geometry is retained, separate moisture conditioning and volatile inventory, bounded capillary leveling; cracks/sag or aging are opt-in studies until a validated retained structure owner exists. | Irreversible network, physically appropriate mass/boundary receipts, time-step/refinement comparisons and independent undo; no spontaneous artwork damage. |

Primary research: [Curtis et al., Computer-Generated Watercolor (1997)](https://grail.cs.washington.edu/wp-content/uploads/2015/08/curtis-1997-cgw.pdf);
[Baxter et al., IMPaSTo (2004)](https://gamma-web.iacs.umd.edu/IMPASTO/);
[WetBrush research](https://wanghmin.github.io/publication/chen-2015-wgb/);
[Thomson, Oxygen Starvation in Paint and Other Films](https://www.nationalgallery.org.uk/media/15858/thomson1978.pdf);
[DePolo et al., drying oil oxidation and polymerization (2024)](https://doi.org/10.1021/acs.macromol.4c01164);
[Modugno et al., humidity and oil paint (2019)](https://doi.org/10.1038/s41598-019-41893-9);
[Ranquet et al., Old Masters' paint rheology (2023)](https://doi.org/10.1038/s41467-023-36859-5).
These papers justify distinctions between physical mechanisms, not numeric
parameter calibration for the current virtual recipes.

<a name="supplemental-research--2-native-brush-media-and-artist-tooling"></a>

### 2. Native brush, media and artist tooling

Existing native shape, grain, stabilization, pressure/tilt, color dynamics,
scattering and wet-mix settings are already present. Existing ordinary brush
studio, editable resources and 100 oil study designs should be extended through
the actual brush owner, not replaced with a second static catalogue.

- **Procedural tip workshop:** independently editable original angular nib,
  bristle comb and folded tip geometries, native supersampled mask, explicit
  shape draft and apply. No implicit replacement of old resource/brush identity.
- **Brush conformance lab:** same deterministic actual stroke with controllable
  pressure ramp, direction, speed, event cadence, tilt, rotation and spacing;
  compare native rendered and stored marks rather than a separate fake brush.
- **GIH interoperability:** actual admitted ordered image-pipe elements and
  compatible explicit selection semantics (incremental/random/pressure),
  retaining source bytes and separate unchanged static fallback. Preserve
  unrelated proprietary formats' honest limitations.
- **MyPaint:** only named and strictly validated standalone source through the
  existing plugin engine. No unverified fallback to a guessed generic brush.
- **Other generated or color brushes:** inspect VBR native numeric parameters,
  explicit colored source versus alpha-only mask, and unsupported resources.
  A fidelity report and bounded user-replaceable resource is preferable to
  claiming identical brush behavior without actual proof.
- **Personal resource management:** existing native 10 factory workspace
  layouts, custom layout book, brush search and stable oil catalogue are
  foundations. Extend documented resource provenance, meaningful grouping,
  import selection and controlled shortcuts rather than a duplicate UI.

Primary interoperability references: [GIMP GIH](https://developer.gimp.org/core/standards/gih/),
[GBR](https://developer.gimp.org/core/standards/gbr/),
[VBR](https://developer.gimp.org/core/standards/vbr/),
[Krita resource management](https://docs.krita.org/en/reference_manual/resource_management.html),
[Krita workspace documentation](https://docs.krita.org/en/reference_manual/resource_management/resource_workspace.html),
[Krita animated tips](https://docs.krita.org/en/tutorials/krita-brush-tips/animated_brushes.html).

<a name="supplemental-research--3-scientific-color-document-and-three-dimensional-material"></a>

### 3. Scientific color, document and three-dimensional material

Keep physical reference notation, measured or authored spectral coefficients,
viewing hypotheses, document color coordinates and actual native RGB preview
separate.

- **Exact imported profiles:** admit explicitly supported RGB matrix/TRC ICC
  source bytes in ordinary PNG import, preserve document-scoped identity,
  alpha and original encoded value semantics. Unprofiled legacy imports
  retain their existing route; unsupported, malformed, HDR or high-depth
  profiles must not be advertised as exact. Test a tagged and identical
  untagged file, native save/open, changed primaries and re-export.
- **Color studies as actual workflow:** explicit native scientific-region RGB
  or nearest existing Munsell palette, stamped immutable source and alpha
  policy; no pigment inference. Preserve exact 81-band integration and source
  palette identity independently; new analytical optical and material work
  must not modify the current paint owner merely by opening a study.
- **Model albedo:** actual unlit selected texture owner independent of lights
  and camera; refuse roughness/metal data as ordinary color. Future material
  control should preserve the distinct scalar owner, normal vector and
  linear vs encoded color arithmetic.
- **Odd-sized texture mipmaps:** use area-correct coverage of all actual
  source pixels and matching dirty-region propagation. Do not drop the last
  row or column; retain legacy even-level arithmetic until a separately
  qualified transfer-function change.
- **UV diagnostics and seams:** report native selected-set triangle/coverage
  statistics with explicit sampling limits, overlap/repeat/degenerate counts,
  and no unsupported UV tile inference. Current limited actual seam bleed
  is real; configurable export padding and island-aware filtering are new
  functionality rather than replacement of an absent renderer.
- **3D color/PBR:** exact sRGB transfer on base-color RGB and linear scalar
  channels from the declared standard. Lighting and material interpretation
  are independent; qualifier relative authored lights vs physical units.
  Normal/occlusion/tangent/alpha must remain typed channels. GLB/OBJ/USDZ
  export and future GLB import need strict material-channel and texture
  pack/unpack proof. True 3D oil material custody is a larger separate owner
  involving model texture space, seams, profile and package persistence; the
  existing UI must refuse creating unsupported live-oil stores.

Primary sources: [W3C PNG specification, third edition](https://www.w3.org/TR/png-3/),
[ICC specifications](https://www.color.org/specification/ICC.1-2022-05.pdf),
[Khronos glTF 2.0](https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html),
[OpenUSD Preview Surface](https://openusd.org/release/spec_usdpreviewsurface.html),
[Purnomo et al., Seamless Texture Atlases](https://www.cs.jhu.edu/~graphics/papers/Purnomo04.pdf),
[Manson and Schaefer, Parameterization-Aware MIP-Mapping](https://josiahmanson.com/research/param_aware_mip/),
[CIE standard illuminant D65](https://doi.org/10.25039/CIE.DS.hjfjmt59),
[CIE 1931 matching functions](https://doi.org/10.25039/CIE.DS.xvudnb9b).
No standards reference table or research artwork is bundled by merely citing it.

<a name="supplemental-research--4-gallery-portable-projects-and-file-exchange"></a>

### 4. Gallery, portable projects and file exchange

- **Gallery import routing:** each queued operation owns its actual target
  stack. A model with explicitly chosen companion files is one project; other
  images and layered documents stay distinct. Ambiguity must request an
  explicit choice rather than discarding other sources.
- **Native project backup:** a separate portable archive of an admitted saved
  native project can retain current exact layer IDs, pixels, private material,
  active history and source metadata. Compatibility packages intentionally
  omit private fields. Before exporting one, disclose the material loss.
  Native backup must refuse unknown/unvalidated owners, path collisions,
  modified source state, unsupported time-lapse/crop/plugin data and an
  existing target. Exact schema/hash/size and typed native restore are
  required before publication, not just a successful ZIP extraction.
- **OpenRaster:** a future distinct open exchange format for supported
  layered raster/group/operator/offset/opacity semantics, not an exact backup.
  Native material, unsupported blend/vector/plugin or history data loss
  requires explicit disclosure. Canonical bounded ZIP/XML/PNG, no path
  traversal, duplicate component IDs or unbounded decode.
- **Gallery find/sort:** preserve actual folder, item ID, stack order, multi-
  selection and drag semantics. Search/sort is a view, not an implicit
  mutation. Existing native animation and time-lapse export can receive real
  editable frame import and explicit timeline markers only if the owners
  retain timing and save/restore behavior.

Primary exchange sources: [OpenRaster layer stack](https://www.openraster.org/baseline/layer-stack-spec.html),
[OpenRaster file layout](https://www.openraster.org/baseline/file-layout-spec.html),
[OpenRaster baseline intent](https://www.openraster.org/baseline/baseline.html).

<a name="supplemental-research--5-platform-accessibility-and-release-truth"></a>

### 5. Platform, accessibility and release truth

Native Linux/Windows/macOS package identity and safe menu/file associations
should be separately tested from installation and graphical operation. Keep
existing user default handlers, exact file argument quoting, atomic
registration, complete license notices, and explicit tag identity. Real
hardware input, platform runtime permissions, signing, mobile app lifecycle,
accessibility tree and device tests are separately required before calling
beta complete.

Mobile Full, Mini and iPad share Rust, but sharing a core is not the same
as having reachable interface controls. A bounded shared gradient row can
preserve actual interpolation choices and profile semantics in every native
preview. Retained material and recovery status should be visible without
claiming an unavailable mobile painting mode. A refused material/history
restore must not silently present the remaining visible image as fully
editable chemistry.

For accessibility, the existing command palette and customizable workspace
are useful starting points. The real UI still needs validated keyboard
navigation/focus, semantic names and state, visible selection and non-color
indicators, touch hit areas/keyboard alternatives, and actual assistive
technology proof on the supported platforms. These are improvements with
specific measurable gates, not a formal WCAG or accessibility certification.

Sources: [Freedesktop Desktop Entry Specification](https://specifications.freedesktop.org/desktop-entry-spec/latest/),
[Freedesktop Shared MIME-info](https://specifications.freedesktop.org/shared-mime-info-spec/latest/),
[Microsoft Open With](https://learn.microsoft.com/en-us/windows/win32/shell/how-to-include-an-application-in-the-open-with-dialog-box),
[WCAG 2.2](https://www.w3.org/TR/WCAG22/),
[AccessKit](https://accesskit.dev/).

<a name="supplemental-research--implementation-and-qualification-discipline"></a>

### Implementation and qualification discipline

Priority is a small actual feature slice with exact source ownership,
reversible edits, strict input bounds and a negative control that would fail
if the feature were a screenshot or a no-op. Separate measurable fidelity,
CPU kernel timing, GPU readback time and whole-app latency. Use actual typed
native save/history and source identity tests, including independent pure
oracles and native UI interaction where appropriate. Never silently change
ordinary artistic behavior to advertise more physics or mark a feature
complete merely because an underlying algorithm exists.

The expanded README can distinguish existing native features, verified new
increments, and separately scheduled limits/device tests. Keep concrete
research-derived proposals tied to a real feature owner and preserve
the artist's ability to opt in, leave a mode, or continue an old document.

## Repository-level implementation references

The repository keeps package-specific, vendor and fixture documentation beside the corresponding source instead of copying technical instructions into two locations.

- [Linux Arch](../packaging/linux/arch/README.md), [RPM](../packaging/linux/rpm/README.md), [Flatpak](../packaging/linux/flatpak/README.md), [Snap](../packaging/linux/snap/README.md), [native DEB testing](../packaging/linux/deb-native-test.md), [portable registration](../packaging/linux/portable-registration.md), and [window identity](../packaging/linux/window-identity.md).
- [Application icon assets](../assets/app-icon/README.md) and [Papirus](../assets/app-icon/papirus/README.md).
- [Munsell dataset provenance](../crates/core/src/munsell-data-PROVENANCE.md), [OpenRaster fixtures](../crates/core/tests/fixtures/openraster/README.md), and [model fixtures](../crates/engine/tests/models/README.md).
- [Plugin-host vendor reference](../crates/craft-plugin-host/README.md) and [compatibility fixtures](../crates/core/plugin-compat/README.md).
- [Android environment provenance](../android/app/src/main/assets/environments/README.md), [font source](../android/app/src/main/assets/fonts/SOURCE.md), and [contributed icons](../assets/icons/contributed/lork/SOURCE.md).

[Documentation home](README.md)
