# Pigment settling and a virtual storage column

The **Pigment settling** page in Paint Film Lab is a detached experiment on a
closed, equal-volume column. Pigment can move downward and carrier can move
upward in equal accepted quantities. Independent optional diffusion redistributes
pigment in response to a concentration gradient. There are no physical recipes,
measurements, elapsed storage times or artwork edits.

## Discrete model and admitted controls

The top cell has index 0; the bottom cell has index N−1. Each of the 2–64
cells holds explicit integer pigment P and carrier C, with P+C=Q=1024.
The selected scalar packing cap K is an independent virtual bound,
0≤P≤K≤Q. It is not a measured sediment compacity. Both component stocks
remain stored independently during transport. A seed with pigment above its
chosen cap is refused, not adjusted.

For a face between old cells i and i+1, positive means pigment downward:

- Downward proposal G = floor(P_i × S/Q × [(Q−P_i)/Q]^n);
  S ∈ [0,Q] and integer n ∈ [0,4] are virtual controls.
  n=0 is deliberately unhindered, including the algebraic limiting factor 1
  for a full donor. Available carrier and cap still control actual admission.
- Diffusion proposal D = trunc((P_i−P_(i+1)) × d/Q), with
  d ∈ [0,Q/2]. Signed truncation toward zero treats opposite gradients
  symmetrically. d=0 disables this mechanism.
- Combine the two into one signed offer F=G+D. The numerical model does not
  separately identify the accepted settling and diffusion contributions.
  Opposed offer accounting counts both canceled terms.
- Take each donor's sum of original outgoing |F| and each recipient's sum
  of original incoming |F|. For a nonzero face, admit the minimum of its
  full magnitude, floor(|F| × old donor stock / summed donor demand), and
  floor(|F| × old recipient headroom / summed recipient demand).
  Donor budget is also capped by its old carrier room, and recipient
  headroom by its old available carrier. No redistribution after rounding.
- For an accepted pigment exchange q, apply −q/+q at the respective
  donor/recipient and +q/−q for the carrier. Both endpoints use the
  same quantity. All face offers and quotas use only original stocks;
  donors cannot relay incoming stock and receivers cannot reuse capacity
  freed by another face until the next pulse. First and last external
  boundaries are closed.

The settling shape borrows the concentration-hindrance concept from
Richardson–Zaki-type experiments, not their fitted coefficients or velocities.
Rates are dimensionless pedagogical weights, not Stokes settling speed,
diffusivity in m²/s, oil viscosity, Reynolds number or physical clock.
The artificial local cap and fixed equal-volume compartment model also
exclude bed compression, fluid drag, moving liquid interfaces, swelling,
aggregation, a yield stress, or changes in phase volume.

## Conservation and independent controls

Stock intake at any cell during a pulse is bounded by K−P, and outgoing
pigment by the old P. Thus the new cell remains in [0,K], independently
of its other face exchanges. The opposed carrier exchange preserves
P+C exactly, and pairwise equal/opposite updates conserve both column
totals. Let M = sum(i × P_i); a downward exchange increments M by
exactly its stock, while upward exchange decrements it. Pure settling
cannot decrease M. The displayed mean center depth is M/sum(P)+1/2,
undefined if pigment stock is zero.

Diffusion alone has a discrete maximum principle: each face transfers
at most d/Q≤1/2 of its original concentration difference, with a further
quota that can only reduce it. A cell with at most two adjacent faces
is therefore a convex combination of its old value and its old neighbors.
No new concentration extrema are created. With both controls zero, the
state is unchanged. Quantization or packing can stop motion even though
a virtual response is nonzero; that is not a measured arrest time or
stability limit.

Load a uniform suspension, upper/lower band or alternating layers with
independently authored pigment stocks in the positional pattern and its
remaining cells. Either group may contain more pigment; the selector is
geometry, not a claim of richer concentration. Alternating starts with a
pattern cell at the top. Uniform uses every cell and has no active other
concentration or band height. The admitted sample, fixed cap and virtual
rates are immutable during a replay. Replaying from pulse 0 to at most 256
creates both the current column and the same-seed comparison with d=0.
Editing the draft does not disturb either result until explicit load.
Returning a pulse or resetting recomputes the loaded seed; there is no
timer, background update, chromatic mixing, paint-layer or document owner.
The global **Reset virtual examples** resets this experiment without
clearing separate entered dimensional specimen measurements.

The side-by-side charts show actual numerical stocks and the selected cap;
these colors do not represent a pigment's optical response. The labelled
loaded conditions retain the admitted cell count, active band height,
packing cap and pattern/other concentrations despite changed or refused
drafts. **Copy loaded column chart data (TSV)** exports those exact inputs,
the current loaded pulse count and rates, every seed/current/control cell
stock, exact inventory and pigment moment, and the numerical mean center
depth (undefined for all-carrier columns). This is chart data, not a full
pulse-history archive or physical measurement. The exact stock and
last-pulse figures remain separate from the illustration.

## Primary evidence and limits

- Bajdik, Bölcskei, Kelemen & Pintye-Hódi,
  [Rapid method to study the sedimentation of a pigment suspension prepared
  for coating fluids](https://doi.org/10.1016/j.jpba.2007.04.003),
  *Journal of Pharmaceutical and Biomedical Analysis* 44 (2007), 1159–1162.
  The publisher preview reports energy-dispersive X-ray fluorescence
  tracking enrichment of titanium dioxide at the sample bottom. Their
  particular suspensions had distinguishable sedimentation histories,
  described by a Weibull fit. This is direct evidence for sedimentation
  as an independently measurable pigment concentration problem, not an
  oil paint calibration. The complete paywalled article was not used.
- Hernando, Omari & Reungoat,
  [Experimental study of sedimentation of concentrated mono-disperse
  suspensions: Determination of sedimentation modes](https://doi.org/10.1016/j.powtec.2014.03.037),
  *Powder Technology* 258 (2014), 265–271. The authors used spatially
  resolved fluorescence observations of suspended monodisperse PMMA
  spheres. Their reported concentration-front and packing behavior varied
  with particle radius; a Richardson–Zaki-type flux function correlated
  with the observations. The published equation uses the continuous
  solid-fraction factor φ(1−φ)^n. The discrete experiment here borrows
  only this flux shape, with explicitly chosen integer n, not the
  reported fitted exponent for that system. Their reported clear upper
  fluid, intermediate settling zone and lower sediment motivate the
  top-to-bottom view, not a promise to reproduce those front velocities.
- Richardson & Zaki,
  [The sedimentation of a suspension of uniform spheres under conditions
  of viscous flow](https://doi.org/10.1016/0009-2509(54)85015-9),
  *Chemical Engineering Science* 3 (1954), 65–73, compares theoretical
  drag corrections with measured data. The accessible abstract explicitly
  identifies an infinite-dilution discrepancy in its correction. This
  reinforces the distinction between a bounded virtual hindrance control
  and a universal actual-material prediction.

No source authorizes mapping an artist's RGB color, material name or
virtual oil catalogue to a real particle density, size, aggregation,
storage duration, settling exponent or shelf-life.
