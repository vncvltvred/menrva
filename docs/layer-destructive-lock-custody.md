# Destructive layer locks

A group's own lock icon indicates that group and its ancestor locks; it does not imply every descendant is unlocked. A destructive group Delete/Flatten must separately check the exact removed rows, including nested groups, paint and attached masks. Deleting a paint owner also removes its attached mask, so a mask's separate lock protects that destructive operation. Deleting only a mask still follows its own lock and inherited group lock, not a fictitious group-owner operation.

The shared engine performs this admission before removal or flatten. The session also checks it before settling an in-flight edit or entering the sole-group deletion fallback, then rechecks under the actual mutation owner. A locked scope changes no layer IDs, ancestry, raw/visible paint, document metadata, selection or undo. Chosen destructive operations check all affected rows before changing any. Pure group/ungroup/move/visibility and other non-destructive operations keep their existing rules. An unrelated locked layer outside the scope does not block an unlocked group.

Desktop, Android Full/Mini and iPad/Mini use the shared live destructive lock query rather than pretending an unlocked group's lock icon describes all descendants. Whole-group Flatten is disabled in a locked scope (Ungroup remains available); stale actions and row Delete routes enforce the same native check and display the existing lock reason. The query is additive UniFFI and requires normal regenerated bindings, not a changed persisted format.

Gates:

- `cargo test --locked -p menrva-engine --lib destructive_groups_refuse_locked_nested_rows_and_attached_masks_without_edit -- --nocapture`
- `cargo test --locked -p menrva-core --lib actual_locked_descendant_legacy_material_group_delete_and_flatten -- --nocapture`
- `cargo test --locked -p menrva-core --lib actual_locked_descendant_aged_material_group_delete_and_flatten -- --ignored --nocapture`

The last two require actual GPU; the aged fixture additionally requires the original local CIE D65/1931 files. They paint actual Wet Material inside a nested group, independently lock an attached mask, the paint owner and its inner group, check whole-group and direct row destructive admission, compare exact visible/raw/metadata/age/history and retained explicit painting mode on refusal, then prove harmless ungroup and the ordinary unlocked sole-group fallback/flatten plus exact material restoration by undo. The separate structural oil-owner retirement packet also verifies the missing owner's active dictionary cleanup; no private material is transferred here.
