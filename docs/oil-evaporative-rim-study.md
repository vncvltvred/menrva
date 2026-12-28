# Virtual evaporative pigment rim

The **Evaporative rim** page of Paint Film Lab explores a fixed-footprint
analogue of the coffee-ring effect: spatially nonuniform loss, virtual
radial replenishment, transport of mobile pigment, and explicit local
capture. It is not the separate Marangoni, solvent-through-depth, settling,
or oxidative-curing mechanism. All parameters and stocks are virtual;
the study has no painting-layer, real pigment, physical clock, or chemistry.

## Geometry and reference tendency

The footprint contains 2–64 concentric annuli, with radius intervals
[i,i+1] and area A_i=2i+1 (the common factor π is omitted). The total
area is N². Each annulus stores three independently represented integer
amounts: solvent V, mobile pigment M, and immobilized deposit P.
Solvent is bounded by A_i Q, with Q=1024. A seed with virtual height h_i
and pigment-to-solvent ratio k_i contains V_i=A_i h_i and
M_i=floor(V_i k_i/Q). The independent retention cap K must satisfy
0≤k_i≤K≤Q. A seed can be flat or tapered; the illustrated tapered
reference samples h_i=floor(H(N²−i²)/N²). This profile is an authored
reference, not a fitted spherical cap or predicted contact angle.

For each pulse, the bounded authored evaporation demand per area rises
linearly from B to B+E, with both B and E independently in [0,256].
Actual local evaporation is

    e_i = min(V_i, A_i * (B + floor(E*i/(N−1)))).

Let R_i denote the immutable seed solvent stock of annulus i, and
E_total=sum(e_i), R_total=sum(R_i). For each internal radial face i,
the prefix of reference-proportional volume loss is

    T_i = floor(E_total * sum(R_j, j≤i) / R_total)

if R_total>0, and zero otherwise. The requested reference exchange is

    q_i = trunc((T_i − sum(e_j, j≤i)) * L/Q),

with user-selected virtual replenishment weight L∈[0,Q]. Positive is
outward. This draws on the integrated conservation argument in Deegan
et al. (2000), where mismatch between local solvent loss and the
assumed free-surface change generates radial flow. Here the reference
shape proportions are fixed from the seed, and the actual shape is
allowed to differ. The model neither solves surface shape/pressure nor
enforces the reference shape. It can also request inward flow if its
discrete prefix mismatch reverses. No unmodeled boundary flux is added.

## Exact transport, old-stock admission, local capture

At each donor cell, reserve all e_i from its old solvent first. Sum
the magnitudes of all original outgoing requested faces at the donor,
and all original incoming requested faces at the recipient. Admit the
minimum of the full face request, proportional donor quota from old
V−e, and proportional receiver quota from old A_i Q−V. All integer
quotas round down; there is no redistribution or iterative in-pulse
transport. The admitted solvent amount v from an old donor transports
floor(M v/V) mobile pigment (zero if v=0), in the same direction.
Pigment uses the old concentration, not its newly evaporated,
concentrated or receiving state. This prohibits within-pulse relay and
newly freed receiver capacity reuse. The two stock updates are separately
equal and opposite across the internal face.

After the simultaneously admitted solvent and suspended-pigment
exchanges, the model's artificial local retention rule captures
max(0,M_new−floor(V_new K/Q)) mobile units into the same annulus's
immobilized deposit. Capture transfers exact stock and never releases
old deposit. It is a numerical retention demonstration, without real
adsorption kinetics, particle dissolution, aggregation, chemical
curing, or deposit mechanical thickness. That limit motivates a
separate deposited component, not a measured concentration threshold.

The donor quota ensures outgoing solvent plus local evaporation cannot
exceed its old stock. The receiver quota ensures incoming solvent
alone stays inside its old headroom. Each pigment face uses at most
the old suspended proportion of admitted solvent; floors mean all
outgoing pigment together cannot exceed the donor's old mobile stock.
Thus, admitted solvent and mobile pigment remain nonnegative. Exact
local checks confirm these bounds, and no clamp or imaginary source
alters custody. Internal transfers cancel pairwise, so:

- initial solvent = retained solvent + emitted solvent;
- initial pigment = mobile pigment + immobilized deposit;
- deposited pigment can only increase in this virtual model;
- when solvent is exhausted, residual pigment becomes deposit;
- with B=E=0, no replenishment drive or evaporation exists and an
  admitted seed remains unchanged.

The opposing control uses exactly the same seed, loss-demand fields and
retention cap, with L=0 (no reference-driven replenishment). Actual
evaporation can differ between columns after their solvent distributions
differ. It is not an unpinned or receding contact-line model. A flat
reference with uniform height and uniform, nonsaturating loss has
zero reference mismatch; tapered geometry can drive radial redistribution
even with E=0. These are exact mechanism-discriminating controls.

## Studio presentation and boundaries

An explicit Load/replay admits the draft, then compares up to 256 pulses.
Negative/invalid height, ratio or rates remain refused, and the prior
admitted comparison is unchanged. The labelled loaded reference conditions
retain the actual admitted annular count, peak height and retention cap,
and the validated authored pigment distribution and active ratios even
when the draft changes or is refused. **Copy loaded rim chart data (TSV)**
exports those exact inputs, the per-annulus initial height and authored
ratio, integer seed and current/control stock ledgers, and the current
loaded pulse count and rates. The authored ratio is not inferred from the
floored initial mobile stock; an inactive other ratio remains inactive.
This is chart data, not measured precision or a full pulse-history archive.
Returning or resetting uses the original profile, not real elapsed drying
time. No automatic simulation occurs on idle frames. A pulse uses bounded arrays for old-source demands and at
most 64 cells/63 faces, not a canvas-size field.

The charts use discrete radial bins. Solvent height has fixed 0–1024
scale; the deposit-density chart and concentric diagrams share the same
declared numeric scale across both outcomes. The diagrams are actual
per-annulus captured stock divided by projected area, not actual paint
color or opacity. The outermost annulus's deposited stock per area,
divided by the entire footprint's mean deposited density, is the rim
enrichment; undefined until any deposit exists. Exact solvent/pigment
stocks, emitted/captured quantities and last internal exchanges are
separate readouts. Global virtual-example reset preserves unrelated
entered dimensional specimen measurements.

## Primary research

- Deegan, Bakajin, Dupont, Huber, Nagel & Witten,
  [Capillary flow as the cause of ring stains from dried liquid drops](https://doi.org/10.1038/39827),
  *Nature* 389 (1997), 827–829. The primary article describes how a
  pinned contact boundary and solvent loss can cause interior liquid
  to replenish the perimeter while transporting dispersed particles.
- Deegan et al.,
  [Contact line deposits in an evaporating drop](https://doi.org/10.1103/PhysRevE.62.756),
  *Physical Review E* 62 (2000), 756–765.
  [Open author-hosted paper](https://public.websites.umich.edu/rddeegan/PDF/Coffee_Rings_3_PRE.pdf),
  §III Eqs. (1)–(3) and §V Fig. 9. Its integrated radial continuity
  equation relates the evaporation/interface-change mismatch to
  replenishment. The experiments tracked suspended particles and
  compared different spatial evaporation profiles; the authors reported
  discrepancies as well as agreement. Uniform evaporation did not
  necessarily remove the ring because profile mismatch remained,
  motivating the explicit flat/tapered controls. The actual theory
  assumes a spherical-cap interface and may have divergent near-edge
  loss and velocity: neither its singular flux nor its time/rate
  predictions are implemented here.
- Matavž et al.,
  [From coffee stains to uniform deposits: Significance of the contact-line mobility](https://doi.org/10.1016/j.jcis.2021.10.066),
  *Journal of Colloid and Interface Science* 608 (2022), 1718–1727.
  The accessible primary publisher abstract describes tracking droplet
  profile/contact-line motion by thin-film interference and emphasizes
  that motion affects deposit morphology. This is an important excluded
  mechanism in our fixed-footprint control; complete full text was not
  verified.

The virtual model omits dynamic wetting and depinning, vapor diffusion,
actual capillary pressure, solute diffusion, adsorption, fluid rheology,
porous substrates, heat, gravity and all pigment optics. The demonstrated
mechanism is not the only explanation of a real ring stain, and no
scientific source assigns these virtual defaults to a real paint or
coating formulation.
