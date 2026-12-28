# Cylindrical pore entry and pressure history

Paint Film Lab already provides finite-source capillary uptake (an
ideal sharp front with square-root uptake), lateral paper-pore
transport with bounded volume and surface admission, contact-line
geometry at equal droplet volume, and curvature/evaporation studies.
None of those calculates the two direction-specific pore-entry
pressures of an independently declared contact-angle history. This
worksheet adds that separate quasistatic comparison, not a replacement
for time-dependent uptake or a change to painting transport.

## Primary evidence and limits

* Helland and Skjæveland (2007), [Relationship between capillary
  pressure, saturation, and interfacial area from a model of mixed-wet
  triangular tubes](https://doi.org/10.1029/2006WR005698), section 4,
  paragraph 47 and figure 8a, discuss the simpler circular cylinder.
  Its meniscus can change contact angle at reversal without immediately
  moving axially. The Young–Laplace relation gives the receding and
  advancing pressure thresholds. Irregular/triangular pores can
  exhibit additional effects; nothing in that discussion validates
  a binary displacement model of actual fibrous paper.
* [Physically-based model of soil hydraulic properties accounting
  for variable contact angle and its effect on hysteresis](https://doi.org/10.1016/j.advwatres.2013.06.005)
  explains cylindrical capillary pressure and the distinction between
  pore wetting properties and observed retention. The present model
  is not a soil or paper permeability model.
* [Study of hydraulic properties of uncoated paper: image analysis
  and pore-scale modeling](https://pmc.ncbi.nlm.nih.gov/articles/PMC6961467/),
  equation (4), figures 7–8 and pore-scale simulation, uses actual
  reconstructed fibrous paper geometry, connectivity and two-phase
  distributions to determine capillary pressure and saturation. That
  illustrates why paper cannot be inferred from three cylinders.
* [Mechanism of wetting and absorption of water droplets on sized
  paper: effects of chemical and physical heterogeneity](https://doi.org/10.1021/la0104931)
  experimentally distinguishes heterogeneous wetting from absorption
  and emphasizes that apparent contact angle alone does not specify
  a paper's transport history.

The comparison assumes three independent families of ideal straight,
circular, equal-length capillaries, each with an imposed pair of
advancing/receding liquid contact angle cosines, each communicating
independently with a liquid reservoir and an other-phase reservoir.
The reference length, interfacial tension and pressure are unassigned.
It counts displaced full cylinder volume only, with a binary endpoint
for each tube. A real meniscus has volume, moves continuously, can
remain at different internal positions at its threshold, and may
leave microscopic films or encounter pore geometry changes. None of
that is modeled here. No water/ink/time/material inference, flow,
gravity, trapped phase, contact-line velocity, swelling, real
sorption, paint formulation, coating recipe or actual paper is
calculated.

## Exact authored conditions

Let Q=1024. The three radii r=r_q/Q are in [1/4,4] of a reference
length, with independent equal-length tube counts 1–64. The shared
interfacial tension γ=γ_q/Q is in [1/4,2] of a reference tension.
The advancing and receding angle cosines a=c_a/Q and b=c_r/Q are
separate signed authored integers in [−1000/1024,1000/1024].
Larger advancing angle means c_a≤c_r since the angles are
measured through the liquid. Complete wetting and nonwetting endpoint
conditions are deliberately excluded: there is no thin-film physics.
Derived acos angles in degrees are display only and never replace the
exact authored cosines.

The signed normalized pressure is

```text
p = (P_other − P_liquid)/(2 γ_ref/r_ref)
P_capillary = 2 γ cos(theta)/r
p_advance = γ_q c_a/(Q r_q)
p_recede = γ_q c_r/(Q r_q)
```

where the second line uses dimensional quantities and the last two
are dimensionless. Higher p encourages liquid recession, lower p
liquid advance; negative p means liquid pressure exceeds the other
phase pressure. All comparisons with authored p=p_q/Q are exact
integer/rational operations. The threshold gap arises solely from
the declared contact-angle hysteresis (p_advance≤p_recede), not
from an invented pore network. Pressure controls are signed Q10 in
[−8,8], strictly enclosing all admitted thresholds. The turning
pressure must be at least the target pressure.

## Binary endpoint convention and four histograms

For an initially filled tube, strictly crossing upward beyond
p_recede changes its endpoint to the other phase; an initially
displaced tube strictly crossing downward below p_advance replaces
it with liquid. At exact threshold equality previous endpoint
is retained: an explicit numerical convention of this binary model,
not a statement that a physical interface cannot move at equilibrium.
At equal angles, the open threshold gap is absent, although the
ideal equality rule can retain different endpoints exactly at the
coincident threshold. No claim of hysteresis is made from that
marginal equality. Outside equality, equal-angle tubes have no
history dependence in this independent cylinder model.

At the same target pressure compare three admitted histories and
one intermediate state:

1. Fully liquid start at p=−8, monotonic drainage to target.
2. Fully other-phase start at p=+8, monotonic refill to target.
3. Fully liquid start to the declared higher reversal pressure.
4. That *same* reversal state returned monotonically downward to
   the target pressure.

For family j, its full cylinder volume weight is n_j r_q,j²
(common π, equal length and Q² factors omitted). This is a true
cylinder-volume weighting of the declared ideal population, not the
fraction of families or of pore counts. The liquid and other-phase
weights always partition the same total. Their pore-volume fraction
is an exact reduced fraction. Exchange with ideal unbounded
reservoirs means the liquid amount within the bundle need not be
conserved from one pressure state to the next; total declared
geometric pore volume is fixed, not a conserved closed-system
liquid inventory. Primary refill fraction ≤ returned fraction ≤
primary drainage fraction under the specified direction, including
the strict equality convention. No disconnected-fluid trapping is
asserted.

A and B can be between thresholds simultaneously, while a mixed
wetting C family can have negative advance pressure. The default
virtual case γ=1, target p=3/16, reversal p=5/8 has:

| Family | Radius | Count | cos advance / recede | Thresholds | Volume weight in radius reference squared |
| --- | ---: | ---: | --- | --- | ---: |
| A | 1 | 4 | 1/8, 3/4 | 1/8, 3/4 | 4 |
| B | 2 | 2 | 1/4, 1/2 | 1/8, 1/4 | 8 |
| C | 1/2 | 4 | −1/2, 0 | −1, 0 | 1 |

Total 13. Primary drainage to target leaves A+B (12/13); primary
refill to target leaves all displaced (0/1); after higher drainage
turn A alone remains (4/13) and still remains alone on return to
target. This produces three distinct binary endpoint volume
fractions at one pressure without an artificial particle count
weighting. A pressure excursion above B's exact receding threshold
(257 rather than 256 pressure quanta) displaces B. At A/B's exact
advancing threshold (128 pressure quanta), dry-start refill retains
the other phase; 127 quanta admits both. At C's negative threshold
−1024 quanta dry-start refill retains the other phase; −1025
admits C. These are transparent hypothetical values, not measured
paint, ink, water or paper.

The worksheet marks threshold intervals and both selected pressures
on one common signed axis. Actual drawn volume bars use equal-height
segments with lengths proportional to the admitted integer cylinder
volumes; distinct family colours identify liquid endpoints only.
The TSV receipt retains exact integer inputs, normalized pressure
ratios, threshold positions (including marginal equality), family
weights, pressure history, endpoint state, liquid/other volumes
and exact reduced fractions. Edited or refused draft retains the
old admitted diagrams and receipt until evaluation succeeds.

## Before applying to real paper or paint

Measure separate advancing and receding dynamic contact angles at
known conditions, fibres and pore shape distributions, interface
properties, connectivity and pore throat sizes, porosity,
permeability, residence histories, uptake into fibres, swelling
and liquid composition. Validate volume, meniscus shape, kinetic
invasion, possible trapping and coupled pigment transport against
measured data. The present isolated cylinders intentionally omit
these mechanisms; a pressure threshold or an occupied cylinder
fraction is not a prediction of actual drying, diffusion or
absorption rate.
