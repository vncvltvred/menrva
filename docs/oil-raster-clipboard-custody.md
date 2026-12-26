# Native oil and raster clipboard custody

A layer's visible RGBA alpha is not proof that its private material is empty. The legacy three-band renderer intentionally has virtual binder sheen. An ideal transparent binder in a bound spectral/chronological store can have nonzero conserved stock and actual cohort metadata while its visible pixel is exactly transparent. This does not turn binder into visible pigment, and a visible alpha selection does not become a material-volume selection.

Copy, Copy Canvas, row Copy and Select Contents remain raster/visible-alpha operations; they do not export raw paint or infer chemistry. Copies from a live oil owner carry an explicit raster-only notice. Cut is refused for an actual oil owner (or its unresolved pending oil store), because a raster clipboard cannot carry its raw stock/history. Refused Cut leaves the prior clipboard, exact store, rendered layer, selection and history unchanged. Explicit ordinary Clear still follows its original raster/history policy; it is not a way to claim a material-preserving Cut.

Paste/Insert may reuse a genuinely empty ordinary raster, not an existing oil owner just because its display alpha is zero. When a native oil owner is selected, create a new ordinary layer using the existing import semantics. No raw material is transferred or reconstructed. A native project/history is the material-preserving archival path; an ordinary image clipboard never replaces it.

Native tests (actual GPU, second also original local CIE source files):

- `cargo test --locked -p menrva-core --lib actual_legacy_binder_raster_clipboard_keeps_oil_owner -- --nocapture`
- `cargo test --locked -p menrva-core --lib actual_ideal_aged_binder_raster_clipboard_keeps_hidden_owner -- --ignored --nocapture`

Both prove actual binder-only deposited stock from pen input, exact visible alpha semantics, separate pigment/binder quantities and native owner, non-destructive copy and refused Cut with/without selection, ordinary new-layer paste and insert even for all-transparent images, exact raw/store identity through save/reopen/undo/redo, and an unchanged ordinary blank reuse+Cut control. Mobile and desktop presentation should consume the same additive UniFFI notice API; regenerated platform bindings and real native controls require their own qualification.
