#!/usr/bin/env bash
# Run from the GPUI experiment after the pinned host fetch and graph checks.
set -euo pipefail
mode=${1:?expected default or the combined native feature set}
: "${CARGO_TARGET_DIR:?set a private target directory}" "${RUNNER_TEMP:?set a private report directory}"
case "$mode" in
    default) flags=() ;;
    native-viewport,gpui-input,wayland-tablet,x11-tablet) flags=(--features "$mode") ;;
    *) echo "Unknown GPUI test configuration $mode" >&2; exit 2 ;;
esac

# Cargo links the application for integration tests. Verify that artifact before
# running the same unfiltered test plan with a single worker and test thread.
plan=(--frozen --lib --bins --tests "${flags[@]}")
artifacts=$(mktemp "$RUNNER_TEMP/gpui-links.XXXXXXXX")
df -h "$RUNNER_TEMP"
cargo test "${plan[@]}" --jobs "${CARGO_BUILD_JOBS:-1}" --no-run --message-format=json-render-diagnostics > "$artifacts"
python3 -B qualify.py link "$mode" "$artifacts"
du -sh "$CARGO_TARGET_DIR"
df -h "$RUNNER_TEMP"
log=$(mktemp "$RUNNER_TEMP/gpui-tests.XXXXXXXX")
cargo test "${plan[@]}" --jobs 1 --color never --no-fail-fast \
    -- --test-threads=1 --format pretty --color never 2>&1 | tee "$log"
python3 -B qualify.py report "$mode" "$log"
for name in indexed_current_lookup_matches_complete_flat_and_material_hierarchy \
    indexed_current_lookup_keeps_original_property_ticket_and_avoids_prefix_projection
do
    grep -Fx "test layer_property_editor::tests::$name ... ok" "$log"
done
cargo test --frozen --jobs 1 --doc "${flags[@]}"
