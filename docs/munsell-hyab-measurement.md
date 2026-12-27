# Optional HyAB supplement for large numerical color differences

The same-condition A/B report can optionally include **HyAB**, the hybrid
metric in Abasi, Amani Tehran & Fairchild, *Distance metrics for very large
color differences*, [DOI 10.1002/col.22451](https://doi.org/10.1002/col.22451),
[author paper, Eq. 3](https://markfairchild.org/PDFs/PAP40.pdf#page=4).
The authors studied observers' comparative judgments for large CIELAB
differences, often on the order of ten or more units. HyAB separates
lightness magnitude from Euclidean distance in the a*, b* plane:
`abs(ΔL*) + hypot(Δa*, Δb*)`. It is an additional research metric, not a
replacement for standard ΔE00/ΔE76, an automatic switch based on distance,
a claim of individual salience, or a calibrated detection/acceptance threshold.
Only compatible recorded A/B conditions/protocols admit it; the copy report
includes its two numerical parts only when selected. Atlas comparisons and
discrete nearest-target ranking remain exclusively the existing ΔE00 route.
For example, differences (12,8,6) and (0,18,0) have ΔE76 about 15.62 and 18,
but HyAB 22 and 18. This is a difference in mathematical ordering, not a
prediction that any particular person will rank them that way.
