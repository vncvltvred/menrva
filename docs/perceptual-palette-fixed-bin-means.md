# Fixed RGB-bin means for large perceptual palettes

The opt-in image-palette extractor keeps an exact histogram through 4,096
distinct admitted RGB values. Above that limit its ordinary path uses the original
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

## Embedded color profiles in desktop perceptual import

The opt-in desktop import now binds the decoder's reported embedded ICC to
the same decoded pixels and converts supported RGB matrix/TRC samples through
D50 PCS to sRGB8 at their original dimensions. Tagged RGB16 is interpreted
at the original integer depth before the single target encoding; there is no
spatial reduction. Unsupported attached profiles are refused instead of
silently labeling unknown device codes as sRGB. An exact built-in sRGB tag
or no reported attached profile retains the previous RGB8 interpretation.
A non-sRGB profile over alpha-bearing samples whose straight alpha is not
established by the decoder route (e.g. tagged TIFF with unknown association)
is refused. This is not a general ICC, TIFF, or other file-metadata audit.

Medoids represent actual interpreted sRGB pixel codes (including ordinary
target-gamut clipping), not raw wide-gamut device codes, invented averages,
physical pigments, or a display calibration. The existing straight alpha
8-bit boundary remains alpha >128, with equal frequency weight for every
admitted pixel. The normal legacy picture-palette action is unchanged.

## Sparse large-source refinement

An image may contain thousands of unique colors yet occupy only a few of the
4-bit-per-channel boxes (one box contains 16³ possible RGB8 codes). If the
exact histogram overflows its 4,096-code cap and the occupied boxes cannot
supply the requested swatches, only that exceptional path refines. A single
additional source scan counts exact RGB frequencies inside the already
occupied boxes. With at most 30 requested slots, memory for these counts is
bounded by 29 × 4,096 eight-byte counters (950,272 bytes), plus a fixed parent
lookup, and no per-pixel Oklab storage.

Split each occupied box into eight finer RGB boxes, stopping at the first
resolution with enough real candidates. Each preceding level contained
fewer than the requested slots, hence no chosen level has more than
8 × 29 = 232 candidate boxes. Each candidate remains the actual admitted
RGB code nearest its frequency-weighted box mean, deterministic smaller-RGB
tie; the existing frequency-weighted Oklab medoids and final native palette
order remain unchanged. No refinement of the ordinary exact-histogram or
sufficiently occupied 4-bit path; no change to the alpha threshold or
embedded-profile interpretation. A full 4-bit box plus a single different
RGB code formerly supplied two representatives when 30 were requested;
the refinement visits nine 5-bit boxes, then 65 6-bit boxes, and supplies
30 actual selected source codes. These are work/space bounds, not measured
device runtime or a guarantee of globally optimal clustering.
