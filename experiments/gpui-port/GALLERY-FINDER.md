# Gallery Finder for the experimental Linux desktop

Finder searches the configured Gallery without opening a canvas, restoring history or writing files. It can verify a saved manifest and show a detached public raster snapshot. Its rows, selections and verified data grant no edit, save or ordinary document-open authority. Ordinary opens stay with Gallery and the document owner.

## Host wiring

Core exports the Finder types only on Linux. Register the module in the experimental library under the same gate.

```rust
#[cfg(all(target_os = "linux", feature = "core-adapter"))]
pub mod gallery_finder;
```

Use the existing `core-adapter` dependencies. Create one dedicated `search_editor::SearchEditor` with the current modal permit, a native focus handle and a Gallery-specific accessible name. Mount one panel for that root and modal lifetime. For example, in the experimental library with an existing editor and GPUI application context, use

```rust
let panel = crate::gallery_finder::native::FinderPanel::mount(
    configured_gallery_root,
    editor.clone(),
    theme,
    app,
)?;
```

Keep the entity alive and mount it with `.child(panel.clone())`. Surface an initialization error if the capture worker cannot start. Focus the injected editor through the shell. The host owns Ctrl+F eligibility, modal exclusivity, focus restoration and Escape. Invoke `suspend` before hiding a retained panel and retire its editor permit on close. Replace both entities for a new modal or Gallery root. Call `refresh` for a Gallery refresh or after resuming a retained panel.

Route unmodified Up, Down, PageUp and PageDown to the corresponding `FinderCommand` only while Finder owns navigation. Enter maps to `Verify`. The host must let IME preedit and commit events finish before routing shortcuts. The panel also checks the editor's current composition, permit and revision. Only committed text is searched. The injected editor retains its existing 100-scalar budget. Core separately enforces its byte and distinct-term bounds.

The panel provides Gallery order, most recent and title sorting, exact stored-size matching from a result and size-filter reset. For custom fields, send complete committed values through `panel.update(cx, |p, cx| p.filters(Filters::parse(width, height, print), cx))`. The optional print triple contains width in mm, height in mm and whole pixels per inch. Use `None` for no print constraint. On rejected paste pass the matching `InvalidFilter` error. The host owns arbitrary numeric entry. Stored dimensions use the original axes. Print minimums use saved orientation, exact hundredths of mm and core's upward pixel rounding.

## Publication and limitations

One core capture worker owns the snapshot generation. One background query or inspection runs at a time with one replaceable request. Pending capture checks use one 24 ms timer at a time. Page changes invalidate old controls, and each new selection invalidates its previous action and pending answer. Eight rows render per page. Partial scans and incomplete saved order remain visible. A saved-name explanation uses only the matching row's core terms.

Manifest verification checks the chosen source at the time of the check. Public preview uses core's detached preparation and final confirmation of held inputs. Only a supported public raster enters the display frame. Private layers are omitted. Unsupported composition, stale sources and malformed pixels are refusals. No thumbnail or filename fallback exists. A filesystem call or bounded decode can finish after cancellation, but a cancelled reply cannot publish. The panel has no file watcher. Refresh to observe subsequent external changes.

The core reads through Linux procfs descriptors. Other platforms must leave Finder unavailable. A supported project, owner checks, strict source handles for every editable dependency and session admission would all be necessary for a future editing workflow. No such workflow is included here.
