# Structural oil owner custody

An explicit Merge Down, Merge Layers, applied mask, flattened group or layer deletion changes an ordinary raster or removes an owner. It never transfers, recolors, merges or invents the private Wet Material stock, palette, or cohort book. The actual oil store descriptor and existing plane custody move into that action's existing undo step. Undo restores the exact original owner, raw data and chronology; redo retires it. Pure group/ungroup/move/selection and metadata operations preserve the owner. A selected material preparation or Live Oil mode explicitly ends when its owner is consumed, with a notice; undo does not re-enable that session mode.

An ordinary blank lower stays ordinary when upper paint is merged into it. A wet lower undergoing even an empty explicit raster merge is flattened to its baked visible raster, rather than retaining an ambiguous physical owner. An old document's sRGB/palette and private export safeguards remain active for oil in retained history. History may carry distinct earlier and later owners while the live canvas still admits only its single existing oil owner.

The old active-store dictionary held removed owners until their undo documents were dropped, although those owners should have been available only to the history step. This can block activating new Wet Material indefinitely and leave a removed owner inaccessible. The new operation captures exact removed IDs from its own document transition, not from the future queued frame's document. The ordinary merge compositing algorithm and its pixels are not changed; only material custody is moved and owner save versions invalidated. No new file or native ABI format.

Tests (actual GPU needed; second also original local CIE files as existing spectral gates):

- `cargo test --locked -p menrva-core --lib actual_legacy_oil_structural_owner_retirement_and_history -- --nocapture`
- `cargo test --locked -p menrva-core --lib actual_aged_oil_structural_owner_retirement_and_history -- --ignored --nocapture`

The native fixture exercises upper/lower merge, blank upper, exact original 7 planes and aged binding, group/ungroup/flatten, row and group deletion, explicit mask application, new independent owner on genuinely blank layer while old owner persists in undo, saved/current owner and both recovered history states, and ordinary merge. A preexisting historical save containing a ghost in its legacy active store dictionary is not silently repaired or discarded here; a dedicated backwards-history migration must independently validate exact historical ownership before changing that representation.
