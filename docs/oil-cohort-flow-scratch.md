# Chronological native flow scratch

The existing chronological material stage calculates each actual fragment's
workability-limited mobile offer while taking the pre-flux field snapshot.
Previously an outgoing donor calculated those identical offers again and
allocated a short vector. Each pulse additionally constructed new field,
cardinal flux and arriving-lot arrays. This change retains allocations only
inside a single bounded staged stroke.

Each active row copies the exact current ordered fragments and computes
their offers once. The four fixed entries are spent in the original
North/East/South/West sequence using the original integer prefix formula.
Every touching pulse reconstructs its row, writable flag, height, cohort
order, all eligibility words and original recipient headroom. Equal total
mass, equal row count or equal coordinates are never enough to reuse a
material offer. A different cohort or a newly deposited mobile parcel can
change the next pulse's true offer. New arrivals are still invisible to
other donors within the current flux phase; pickup and deposition retain
their original post-flux ordering.

Field, flux and arrival outer arrays have a stroke-local high-water length,
geometrically requested capacity no greater than the existing 256² cell
bound and only an exact active prefix per pulse. The field's copied row
vectors and drained arrival row vectors can retain small per-cell
allocation capacity. At successful staged transport, each exact final row
swaps into its previously loaded Stage slot: the replaced obsolete vector
is scratch, never authority. On any error the whole private stage is
discarded; no partial book, raw plane, stock, history or clock is published.
Inactive rows are never consulted; nothing is persisted between strokes.
Four integer offer words replace each outgoing donor's newly allocated
offer vector, at an extra 16 bytes per retained field row before alignment.
This can retain allocations after a smaller subsequent ROI within one
stroke; it is not a claim of lower peak RAM, measured allocator counts or
lower wall-clock latency. No rendering quality, work admission, chemistry,
geometry, or material quantities change.

## Qualification

The test-only immutable original flow kernel, copied from the exact earlier
source, uses the same stage preflight, brush exchange, export/phase custody,
book finalization, native raster and paper contact, and real renderer.
Compare the complete canonical book, every opaque plane, actual projected
RGBA, original source/owner, all returned age lots, flow/transport receipts
and rendering-work counters. There is no alternate production flow mode.

Run the focused core tests with filter `cohort_flow_scratch_`. These also
test same-cell same-stock replacement by a different independently
admitted cohort, poisoned retained row/flux/arrival arrays, varied smaller
ROIs/masks, exact native wet-on-wet flow and new supply, fully inhibited
contacts and actual five-cohort receiver refusal. Existing chronological
native flow and binder-custody tests remain applicable. Independent
integer array/offer oracle compares original and reused capture/ordered
face/debit results under changing geometry, workability and identity.
Native builds and runtime timing are separate from source apply checks
and numerical witness.
