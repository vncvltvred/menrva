# Fixed RGB-bin means for large perceptual palettes

The opt-in image-palette extractor keeps an exact histogram through 4,096
distinct admitted RGB values. Above that limit it uses the original
4,096 RGB bins, frequency weights, integer channel sums, and one actual
source representative per occupied box. Pixels with alpha 128 or less
remain excluded. No RGB interpretation, perceptual objective, or
representative-selection rule changes.

Previously the second source scan redivided the same three channel sums
by the same frozen weight for every candidate in a bin. The large path
now calculates the original binary64 divisions once per occupied bin
before that scan. Empty entries use a zero placeholder and perform no
division. The full actual candidate sequence, squared RGB distances,
total ordering of those distances and smaller-RGB ties are unchanged.
There is no reciprocal multiplication, rounded mean, candidate
deduplication or sampling. Each chosen representative still becomes
one existing Oklab Point with that bin's original frequency, and the
weighted medoid iterations and final native hue/numeric order are untouched.

The cache is local to the large extraction only: at most 4,096 triples
of f64 (98,304 bytes), discarded before Point construction. Small
histograms and zero-count requests do not allocate it or compute bin
means. At the desktop decoder's 32 million admitted-pixel upper bound,
the mean computation changes from one three-division evaluation per
candidate to at most 4,096 evaluations. With all 4,096 bins occupied,
95,987,712 divisions are eliminated; fewer occupied bins avoid more. This is an exact work-count bound, not zero
allocation, a runtime guarantee, or a measured device speed.

The test-only former route runs the same full palette extractor with
repeated bin means. It compares every representative distance bit, RGB,
frequency and final chosen palette, including the threshold, alpha
boundary, excluded actual midpoint, tied candidates, reversed source,
sparse bins and synthetic large integer conversion. A real internal
palette owner appends the resulting exact ordered swatches and reopens
them with its untouched default. The opt-in multi-million-pixel benchmark
alternates complete extractions on the same source, checks exact output
and actual mean evaluations, and prints runtime medians without a speed
assertion.

The arithmetic uses the same [Rust numeric cast](https://doc.rust-lang.org/reference/expressions/operator-expr.html#numeric-cast)
and [f64 total comparison](https://doc.rust-lang.org/std/primitive.f64.html#method.total_cmp)
as the existing implementation. The source retains the original
[Oklab](https://bottosson.github.io/posts/oklab/) Point transform without
changing or approximating it.
