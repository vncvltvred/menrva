# Film Lab: liquid transport, particles and drying

Each worksheet isolates a transport question in a closed or explicitly bounded virtual inventory. Begin with gravity and curvature, then compare porous uptake and contact geometry. Evaporation, concentration, sedimentation and population ledgers follow separate declared rules. Loading, advancing and resetting a virtual experiment never changes the actual painting clock; source-specific mathematical limits and validation follow each comparison.

A scalar concentration, a carrier volume and a population count cannot be interchanged. The worksheets report their own conserved quantities and explicit model states. Compare corresponding loaded experiments rather than treating a changed draft or idle animation frame as elapsed physical time.

## In this chapter

- [Oil sag · incline study](#oil-sag-study)
- [Paint Film Lab — curvature-energy relaxation](#oil-curvature-study)
- [Harmonic leveling: capillary curvature and stabilizing normal gravity](#harmonic-thin-film-leveling-study)
- [Ground uptake · finite capillary supply](#ground-uptake-study)
- [Cylindrical pore entry and pressure history](#capillary-pore-hysteresis-study)
- [Watercolor paper transport study (detached)](#watercolor-lateral-paper-transport)
- [Contact-line mobility · equal-volume cap geometry](#contact-line-geometry-study)
- [Paint Film Lab — Surface-tension gradient / ridge](#oil-marangoni-study)
- [Reversible structure · thixotropy](#thixotropy-study)
- [Virtual evaporation-induced concentration barrier](#oil-drying-skin-study)
- [Virtual evaporative pigment rim](#oil-evaporative-rim-study)
- [Evaporation and counterflow · one-pulse ledger](#evaporation-counterflow-study)
- [Pigment settling and a virtual storage column](#oil-pigment-settling-study)
- [Ideal finite-column sedimentation–diffusion equilibrium](#sediment-diffusion-equilibrium-study)
- [Pigment clusters · reversible population](#pigment-population-study)

<a name="oil-sag-study"></a>

## Oil sag · incline study

Use **Scientific Atelier → Film Lab → Oil sag · incline** to compare mobile stock on a detached inclined strip. The worksheet does not read or modify native wet material, palette, brush, layers, chemistry, history or ICC data.

Choose a first/last-row patch, uniform film, two ridges or a fixed island.
Rows, initial mobile height and fixed underlay/island are an explicit setup
draft. **Load virtual strip** replaces the study only if the resulting
virtual thickness is admitted. **Reset to loaded strip** returns to that
baseline. Subsequent signed inclination, virtual yield and step controls
apply only when **Advance 1 / 16 / 64 pulses** is pressed. No timer runs.
The loaded/current charts and exact mobile/fixed ledger share one height
scale; hovering a chart row reports its quantities. Their mobile centroid
is an index along the strip, not a physical distance. The signed moment
change is an independent integer movement receipt.

<a name="oil-sag-study--research-foundation-and-reduced-order-law"></a>

### Research foundation and reduced-order law

Richard R. Eley and Leonard W. Schwartz,
[Interaction of Rheology, Geometry, and Process in Coating Flow (2002)](https://www.paint.org/wp-content/uploads/2021/09/jctSEPT02-Eley.pdf),
study the interaction of thickness, gravity and non-Newtonian rheology in
architectural coating flow. Their measurements support distinguishing these
mechanisms but do not calibrate artists' oils.

Hinton, Hewitt and Hogg,
[Obstructed free-surface viscoplastic flow on an inclined plane (2023)](https://doi.org/10.1017/jfm.2023.389),
JFM 964 A35, equations 2.3–2.5, derive the yielded-depth and depth-integrated
flux of an ideal Bingham film. This original study takes only the flat
gravity-driven limit, with no free-surface gradient or cross-slope dynamics.
A single homogeneous mixture and resistance is declared for the entire
mobile film; each quantum contains that same virtual mixture. It does not
claim calibrated binder/pigment separation or reformulate an actual color.

Let h = mobile / 4096, s = absolute inclination sine, Y = virtual yield
resistance, and C = explicit normalized step coefficient. If s·h ≤ Y,
the local film does not yield. Otherwise its yielded depth is d = h − Y/s,
and the normalized flux is

    q = C · s · d² · (3h − d) / 2.

This factorization avoids cancellation near yield and is equivalent to
q = C(s h³ − 1.5Yh² + Y³/(2s²)). With Y=0 it reduces to q=C s h³.
Above yield, dq/dh=3C h(s h−Y) ≤3C for h,s∈[0,1]; C≤1/3 therefore bounds
the scalar upwind donor response. The actual normalized integer Q10 controls
are signed inclination −1024..1024, yield 0..1024 and step 0..341.
The largest C is slightly below one third.

If m is the integer donor mobile amount, S and Yq are absolute inclination
and yield controls in Q10, H=4096, Q=1024, and A=S·m−Yq·H>0, the exact
requested integer volume is

    floor(Cq · A² · (3 m S − A) / (2 Q² H² S²)).

The denominator is never used for zero slope or a below-yield donor.
The products fit u128 at all admitted inputs. The quantization floor
does not create stock; a tiny positive mathematical flux can become a zero
virtual-unit offer.

Each explicit pulse samples the original strip before moving anything.
A donor sends to its adjacent downslope cell only; the receiving cell admits
at most its original empty height. Incoming stock cannot move again that
pulse and outgoing stock cannot lend new receiver capacity. Fixed material
cannot move or dry further. The ends are closed; capacity-clipped volume
stays in its donor and is reported. Mobile and fixed inventories, and the
signed first-moment change, are independently checked before publishing a
batch. This is a discrete virtual enclosure, not a physical maximum
film thickness or a claim of global stability for fully coupled real flow.
The core admits up to 128 cells, 64 pulses per action and 4096 per strip
(≤8192 original cell evaluations per action); the UI presents 3–32 rows.

For a single 4096-unit patch toward an increasing index, s=1,Y=0.5,C=0.25,
the exact first accepted flux is 320; the next is 213. In the three-cell example with two empty
starting positions behind it, the first two profiles are
[3776,320,0] and [3563,533,0]. Zero yield gives 1024 in the first pulse;
horizontal or within-yield conditions give zero. Reversing inclination
mirrors the result. A fixed island and a saturated receiver are separate
closed-capacity controls, not a surface-tension or substrate absorption
calibration.

No pressure-gradient smoothing, capillary/contact-line motion, cross-slope
flow, inertia, evaporation, oxidation, wall-clock time, temperature coupling,
thixotropic recovery, differential migration of carrier/pigment, real
surface geometry or deformable brush physics is modeled here. This isolated
study does not automatically integrate with live Wet Material or chronological
cohorts, and uses no model coefficients fitted to measured oil paint.

<a name="oil-curvature-study"></a>

## Paint Film Lab — curvature-energy relaxation

Open **Scientific Atelier → Paint Film Lab → Curvature**. Choose one of five virtual patterns, mobile/fixed heights, surface weight, optional mobile-height uniformity weight, transfer resistance, threshold and maximum face transfer. The closed grid is separate from native paint. Load or replay the draft at an integer sweep, advance, return one sweep or reset. Returning recomputes the earlier state from the unchanged seed; physical dissipation is not reversible. Idle frames do not advance the study.

Both grids use one shared height scale; amber and slate are category keys,
not pigment mixtures or optical rendering. Crossed cells are outside the
closed graph and cannot donate, receive or influence its energy. Their
existing stock remains part of the exact inventory. Four illustrative pigment
categories and one carrier are separately conserved in both mobile and fixed
inventories; fixed stock stays in its original cell.

<a name="oil-curvature-study--independent-model"></a>

### Independent model

For each admitted cell let m be total mobile height, f the fixed height and
H=m+f. For the closed graph of unique cardinal faces and admitted cells:

- E = γ Σ_faces (H_i−H_j)² + η Σ_cells m_i².
- Local curvature-like energy gradient L_i = Σ_neighbors(H_i−H_j).
- A signed integer x transfers mobile stock from i to j, with its feasible
  interval restricted by donor volume, recipient **current** free space and
  the chosen maximum face amount. The exact energy change is
  ΔE=A*x²+2*g*x, with A=γ(deg_i+deg_j+2)+2η and
  g=γ(L_j−L_i)+η(m_j−m_i). The direct shared edge changes by 2*x.
- Minimize ΔE+R*x²+2Y|x| over the admitted integer interval. Nonnegative
  weights R/Y penalize transfers, not the energy being reported. If
  |g|≤Y, zero is optimal; otherwise test zero and floor/ceil of the
  clipped continuous magnitude (|g|−Y)/(A+R), opposite the sign of g.
  Prefer the smaller magnitude on a tie; zero wins zero-gain ties.
- Each accepted nonzero move strictly decreases E because its penalized
  objective is negative. Proportional integer channel sampling preserves
  every category exactly; no fractional stock is invented. A full-grid
  energy recomputation, exact inventory and per-cell fixed/closed owner
  checks independently verify every returned sweep.

Sequential local sweeps visit each cardinal face once, row major east then
south; reverse order on alternate sweeps. Unlike live native synchronous
dab flow, a later face may move a just-arrived stock in the same sweep.
There is no claim of rotational invariance, continuous-time accuracy,
global minimization of a constrained integer graph, chemical kinetics,
real paint viscosity, calibrated surface tension, contact angles, thin-film
height/pressure in SI units or physical rate of leveling. The optional
η term is explicitly numerical, not a field measured from oil paint.

Core permits up to 64×64 cells, 65,535 total units per cell, 64 explicit
sweeps per replay, weights up to 1,024 and threshold up to 10⁹.
Maximum work is 64 × 8,064 = 516,096 face visits plus bounded per-sweep
verification. No unbounded relaxation, persistent material mutation,
background clock, GPU dependency or file I/O.

<a name="oil-curvature-study--research-grounding-and-validation-scope"></a>

### Research grounding and validation scope

- [Zhornitskaya & Bertozzi, *Positivity-Preserving Numerical Schemes for
  Lubrication-Type Equations* (2000), DOI 10.1137/S0036142998335698](https://www.math.ucla.edu/~bertozzi/papers/ZhornitskayaBertozzi.pdf),
  especially equations 1.4–1.5, derives mass conservation and surface
  gradient-energy dissipation for positive solutions to a thin-film
  lubrication PDE. This experiment takes those invariants seriously but
  does not implement their entropy-discretization scheme.
- [Salez et al., *Numerical solutions of thin-film equations for polymer
  flows*, DOI 10.1140/epje/i2012-12114-x (2012)](https://elieraphael.github.io/Publications/Numerical_solutions_of_thin_film.pdf),
  equations 9–10, derives curvature-dependent pressure in the small-slope
  lubrication regime and shows why curvature can matter independently of
  a neighboring pair's height difference. The experiments are on polymer
  films, not measured artist oil paint; their physical assumptions and
  material values are not assigned to this virtual grid.
- [Vantzos, Raz & Ben-Chen, *Real-time viscous thin films*, DOI
  10.1145/3272127.3275086 (2018)](https://cris.technion.ac.il/en/publications/real-time-viscous-thin-films/),
  describes a local conservative gradient-flow scheme with discrete
  energy and nonnegative heights. This implementation independently
  derives a scalar constrained integer pair update; it does not adopt
  their GPU scheme or assert that scheme's numerical accuracy.

Core source fixtures cover exact closed checkerboard and irregular T-mask
fields, equal-height neighbors with distinct curvature gradients, fixed
stock, full cells, zero/quantized transfer, malformed requests, maximum
grid/weights and brute independent small-mask energy minimization.
The native detached UI fixture drives actual control clicks, back/replay
and invalid setup refusal. These are mathematical/custody and UI acceptance
checks, not laboratory calibration or a new live brush transport mode.

<a name="harmonic-thin-film-leveling-study"></a>

## Harmonic leveling: capillary curvature and stabilizing normal gravity

The harmonic leveling worksheet compares two Fourier modes of a horizontal supported film using a restricted analytical linear long-wave model. The separate Curvature study minimizes a bounded integer local energy and does not discretize this continuum equation; Oil sag describes a tangential incline flux with a virtual yield threshold. Native height leveling and mobile-depth response are artistic solvers rather than validated Laplace-pressure evolution. None changes for this comparison.

<a name="harmonic-thin-film-leveling-study--primary-evidence-and-domain"></a>

### Primary evidence and domain

* Bosma, Brinkhuis, Coopmans and Reuvers (2006),
  [The role of sag control agents in optimizing the sag/leveling
  balance and a new powerful tool to study this](https://doi.org/10.1016/j.porgcoat.2005.08.008),
  equation (3) and experimental falling-wave methodology, describe
  the separate capillary and normal-gravity dependencies of the
  sinusoidal leveling rate. Their actual coating behavior can include
  changing viscosity, thickness, surface tension, gradients, drying
  and sagging; the ideal linear comparison is not a fit to them.
* Gilormini and Teyssèdre (2013),
  [On using the levelling of the free surface of a Newtonian fluid
  to measure viscosity and Navier slip length](https://doi.org/10.1098/rspa.2013.0457),
  sections 2–4 and figures 3, 5, 8, discuss the sinusoidal solution,
  thin-film limit, small-amplitude validity, and when finite-amplitude
  or slip effects invalidate a simple exponential description. Their
  example with amplitude five percent of mean thickness motivates the
  deliberately restricted combined-amplitude control here, not a
  universal material error bound.
* McGraw et al. (2012),
  [Self-Similarity and Energy Dissipation in Stepped Polymer Films](https://doi.org/10.1103/PhysRevLett.109.128303),
  equation (1) and experiments, derives and studies the capillary
  long-wave equation for a supported viscous film with no slip.
  The present two-mode worksheet uses the constant-mobility
  linearized limit, not the nonlinear step evolution or actual data.
* Wang et al. (2019),
  [Leveling kinetics of coatings with solvent evaporation and
  non-Newtonian rheology](https://doi.org/10.1016/j.porgcoat.2019.03.033),
  measures actual coating leveling; time-dependent rheology and
  solvent evaporation are important and prevent generic inference of
  real paint time from this ideal constant-property model.

Assume an inertia-free, incompressible, homogeneous Newtonian liquid
with constant viscosity η, surface tension γ, density ρ and mean
height h0, supported by a horizontal smooth impermeable no-slip
substrate with a stress-free upper surface. Gravity is normal toward
the support and stabilizing; an inverted film, slope-directed
transport and gravity-free geometry are different boundary conditions.
A periodic one-dimensional interval of length L has no contact line,
edge losses, absorption or lateral transport into another owner.
Modes are small signed cosine perturbations of the uniform height.
No surface-tension gradient, evaporation, curing, finite-amplitude
interaction, large-slope motion, elasticity, yield, slip, wall
roughness, real seconds, fitted parameters, actual paint or brush
response is inferred.

<a name="harmonic-thin-film-leveling-study--exact-authored-variables-and-linear-equation"></a>

### Exact authored variables and linear equation

Let k0=2π/L. The interval is fixed at L/h0=512, so the highest
admitted harmonic n=8 has k_n*h0=2π*8/512<.1. Each of two
*distinct* integer harmonics n_A,n_B is 1–8. The two signed
relative-height cosine amplitudes a_A,a_B are independently authored
in millionths, with sum of absolute magnitudes at most 50,000
(5% of the mean film thickness). This maintains positive total height
and a small combined slope (at most 2π*8*.05/512<.005).
Equal harmonics would require coherent combination of their
amplitudes before integrating their energies; they are refused,
rather than inventing orthogonal contributions.

The normalized duration θ and stabilizing gravity ratio B are

```text
θ = t γ h0³ k0⁴/(3η)
B = ρ g/(γ k0²)
```

B is authored Q10 (divided by 1024) in [0,16]. Duration θ is
authored Q16 (divided by 65536) in [0,4]. No actual dimensional
time, reference film thickness, viscosity or surface tension value
is assigned. The two cases independently compare the same initial
profile, duration, capillary scale and all conditions except
setting normal gravity ratio to zero for the **capillary-only
control**. The other has the declared B.

The horizontal-film lubrication equation for constant properties
has the pressure-gradient flux from capillary curvature and
hydrostatic normal gravity. On linearizing the h³ mobility about h0,
for δh the dimensional perturbation about the common mean,

```text
∂t δh = (h0³/(3η)) [ρg ∂xx δh − γ ∂xxxx δh]
```

With spatial position s=k0*x, signed relative deviation
u=δh/h0 and time θ, this becomes u_θ = B u_ss − u_ssss.
A cosine harmonic n therefore has separate capillary and gravity
rates n⁴ and B n², with normalized evolution

```text
R_n = n⁴ + B n²
u(s,θ) = sum_n a_n exp(−R_n θ) cos(n s)
u(s,0) = sum_n a_n cos(n s)
```

The product exponent is exact rational from the integer controls.
Each allowed mode (including zero-amplitude controls) must satisfy
R_n θ≤48, an intentional numerical bound retaining strictly
positive nonzero exponential factors, not a physical cessation
or drying condition. This bound restricts the duration more
strongly for high-frequency modes. No continuous solver is stepped.

Each sinusoidal mode and its sum have exactly zero periodic mean,
so the analytic normalized mean height remains one. Neither an
integer pixel mass transfer nor actual paint inventory is touched.
The 129 samples include the repeated periodic endpoint by
construction; mean from the 128 unique samples is checked to
floating roundoff, and no correction is applied. The plot stores
signed deviations rather than subtracting two close absolute heights
from one. Even a very small nonzero mode may not be visible on
the shared scale, but its amplitude and energy remain numerical
outputs. Orthogonality gives RMS deviation
sqrt((a_A(final)²+a_B(final)²)/2), preserving that zero mode.

<a name="harmonic-thin-film-leveling-study--mechanical-excess-energy-of-the-virtual-film"></a>

### Mechanical excess energy of the virtual film

Within either condition the capillary surface-area increment and
normal gravitational potential energy increment are quadratic in
small relative deviation, measured here per area in units of
γ h0² k0². With average over one periodic interval,

```text
U = (mean[(∂s u)²] + B mean[u²])/2
U_n(initial) = (n²+B) a_n(initial)²/4
U_n(final) = U_n(initial) exp(−2 R_n θ)
loss_n = U_n(initial) (1−exp(−2 R_n θ))
U_initial = U_remaining + sum(loss_n)
```

The exponential loss fraction is evaluated independently using
expm1, not losing a small loss by subtracting close energies.
Reported energy is the separate condition's excess mechanical energy
and dissipated portion; the capillary-only and gravity-augmented
initial values need not match because the latter includes
hydrostatic potential. These are not chemical reservoirs or a
measured joule/area. Exact zero duration causes exact zero loss;
an initially flat profile has exact zero excess energy. The very
small positive final energy can remain representable even when
the loss rounds to the total initial energy, and is never clamped
away. Roundoff closure is checked rather than forcing equality.

Default n_A=1,n_B=4, relative signed amplitudes .020/.025, B=1
and θ=1/64. Capillary-only rates 1 and 256 produce residual
amplitudes .019689928740108168 and .0004578909722183545.
With normal gravity the rates are 2 and 272, exponent factors
1/32 and 17/4, residual amplitudes .019384664689526882 and
.00035660584772498138. RMS remaining deviation is
.013926646364666849 vs .013709347046012475, respectively.
Residual energy amounts are .00009776198001739069 and
.00018842307541787968 from own initial energies .0026 and .00285625.
The second condition dissipates .0026678269245821203.
These are virtual values of the analytic model, not paint
layer thicknesses, viscosity measurements or seconds.
At B=0 and n=4, Q16 duration 12288 gives exponent 48 exactly;
12289 is refused. Signed amplitudes can be reversed, producing
opposite height deviations and identical energy. Zero gravity
gives identical capillary control and combined history.

All curves use the same linear signed-height-deviation scale,
magnified vertically for legibility; not a geometrically scaled
picture of a physical coating. Copy contains exact authored mode,
amplitude, gravity and duration inputs, rational rate and exponent,
analytic mode and total energy quantities, RMS, and all 129 common
profile deviations with round-trip decimals. Draft edits or invalid
conditions do not replace the admitted result or receipt until
Evaluate succeeds. The comparison never modifies any canvas.

Real thick ridges, partially dried and non-Newtonian paints,
changing surface tension, chemistry, yield, contact lines and
substrate roughness require independently measured conditions and
model validation. The mathematical wavelength filtering in this
small Newtonian film is useful conceptually but does not certify
real leveling, hiding, gloss, drying, or any treatment recipe.

<a name="ground-uptake-study"></a>

## Ground uptake · finite capillary supply

Open **Scientific Atelier → Film Lab → Ground uptake** to compare two hypothetical porous columns of unit area. Both start with the same eligible mobile vehicle and immobile surface stock; vary each depth, pore fraction, suction, permeability, viscosity and occupied pore volume independently. Choose **Load both virtual grounds** to admit both drafts or neither. Editing a draft never revises the loaded trial. **Advance** advances virtual ticks only; **Reset loaded trials** restores the precise loaded starting point.

The illustrative Open, Resistive size, Closed size, Low suction and Prefilled
choices are numerical counterexamples, not measured materials or advice on
priming formulations. This distinguishes a resistive but still permeable
ground from one with no model drive, and a thin finite-capacity ground from
a deep ground with slow uptake. Altering the loading to a scant mobile supply
makes supply exhaustion observable independently of pore filling.

<a name="ground-uptake-study--mathematical-owner-and-source"></a>

### Mathematical owner and source

Assume one horizontal/shallow homogeneous connected porous column, unit
area, wet pore space completely filled behind one sharp front at depth
(x), constant porosity (phi), permeability (k), capillary pressure
difference (P), fluid viscosity (mu), negligible driving effects from
gravity/inertia, and a saturated entrance while eligible supply remains.
A reduced Darcy law gives the inward volume flux
(dm/dt=kP/(mu x)); the filled pore volume is (m=phi x).
Consequently the loaded initially filled volume (m_0) evolves as

```text
m(t)^2 = m0^2 + 2 phi k P t / mu.
```

This is the square-root imbibition family of [Washburn, The Dynamics of
Capillary Flow (1921)](https://doi.org/10.1103/PhysRev.17.273).
[Gate and Windle, Absorption of Oils into Porous Coatings (1973), pp.
438–451](https://doi.org/10.15376/frc.1973.2.438) used applied oil films,
porous mineral coatings, and time-dependent absorption/gloss experiments
to investigate oil/coating relationships. Their paper motivates the
separate pore and liquid terms, not selection of real coefficients here.
Distinct artist-ground implications are documented in the actual technical
study [Technical examination of Liu Kang’s Paris and Shanghai painting
supports (1929–1937)](https://doi.org/10.1186/s40494-021-00492-6).
The [reconstructed sixteenth-century underdrawing isolation-layer
experiments](https://doi.org/10.1186/s40494-022-00649-x) also demonstrate
why a ground interface cannot simply be treated as an impermeable plane.
None supplies a calibration of these virtual trials.

The core uses exact whole-volume quanta (1024 per unit). Depth and each
coefficient are also scaled by 1024. It searches the largest integer
filled-volume value (M) obeying

```text
M^2 mu_q <= M0^2 mu_q + 2 phi_q k_q P_q t
M <= min(floor(depth_q * phi_q / 1024), M0 + starting_surface_mobile).
```

All terms are nonnegative and bounded; the largest valid RHS is below
2^44 and is evaluated exactly in `u64`. The monotone integer search
takes at most 13 iterations per trial. Unlike repeatedly flooring a small
per-step flux, this absolute-age analytical integration preserves partition
independence and retains subquantum progress implicitly. It does not reset
the penetration front or surface supply at each requested tick. A zero
permeability or suction admits no additional uptake. The finite cap stops
at whole pore room or available mobile vehicle, whichever is attained
first; an exact fraction of geometric depth may remain below 100% when
nominal pore volume has a discarded subquantum.

The initial pore liquid, new surface-origin liquid retained by the ground,
remaining mobile surface stock, and original fixed surface stock remain
separate. The same liquid-volume inventory is conserved exactly in each
trial; the fixed surface remainder is bit-for-bit unchanged. The virtual
front depth is computed from the actual retained pore amount, not a rounded
per-time visual estimate. The side-by-side receipts use the same paint
loading, whereas the initial pore liquid amounts may
differ by explicit choice. The chart is a bounded closed-form reference
path of the loaded parameters and does not advance time.

**Copy loaded trials data (TSV)** records only the current admitted tick,
shared starting surface stocks, both loaded Q10 grounds, both actual stocks
and exact flags. The nominal capacity and geometric front ratios retain
their independent integer numerators and denominators (the front depth
in Q10 is M×1024/phi_q, and front fraction of geometric depth is
M×1024/(phi_q×depth_q)); the whole-quantum capacity is reported separately.
The copied receipt does not adopt edited/refused draft coefficients or
the illustrative future chart horizon. For example, depths 127 and 128
with porosity 16 have whole-quantum capacities 1 and 2, respectively.
With prefill 1 and identical permeability 1, suction 96, viscosity 1024,
both initially have front depth 64 Q10, but only the 128-depth ground
accepts one additional quantum at the first tick (the drive inequality
holds at equality). The 127-depth ground is already at whole-quantum
capacity although its geometric front fraction is only 64/127. All
coefficients remain illustrative rather than measurements.

The model deliberately does not account for actual polymerization,
evaporation, rheological thickening, pigment or binder chemistry,
partial-saturation fronts, surface sealing evolution, lateral wicking,
real-layer permeability gradients, swelling, diffusion, external pressure,
gravity-limited equilibrium, runoff, support drainage, or optical outcomes.
It does not assume that removed actual paint pigment is replaced or that a
quantity of liquid lost from the surface implies a measured degree of
underbinding, drying or sinking-in. Neither a real substrate nor a brush,
document, profile, retained stock, undo history or ordinary painting clock
is altered. No hidden timer, asset, background job, or calibration table is
installed.

<a name="capillary-pore-hysteresis-study"></a>

## Cylindrical pore entry and pressure history

The pressure required to enter an ideal cylindrical pore can depend on the direction of motion and the prescribed contact-angle history. This worksheet compares those two quasistatic thresholds. The separate sharp-front square-root uptake, bounded lateral transport, equal-volume contact geometry, curvature and evaporation studies remain independent. No time-dependent uptake or painting transport changes.

<a name="capillary-pore-hysteresis-study--primary-evidence-and-limits"></a>

### Primary evidence and limits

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

<a name="capillary-pore-hysteresis-study--exact-authored-conditions"></a>

### Exact authored conditions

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

<a name="capillary-pore-hysteresis-study--binary-endpoint-convention-and-four-histograms"></a>

### Binary endpoint convention and four histograms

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

<a name="capillary-pore-hysteresis-study--before-applying-to-real-paper-or-paint"></a>

### Before applying to real paper or paint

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

<a name="watercolor-lateral-paper-transport"></a>

## Watercolor paper transport study (detached)

Track finite water admission into virtual paper pores and conservative lateral transport.

Paint Film Lab's Watercolor Paper Transport page compares finite water
admission into virtual paper pores and conservative lateral redistribution.
The grid contains no artwork, real pigment, live Oil Relief material, or
scientific measurement. This is distinct from Ground Uptake's independent
constant-property one-dimensional depth trials, Evaporative Rim's solvent
loss/replenishment and pigment capture, and Drying Skin's depth-dependent
solvent/mobility feedback. It does not replace those experiments.

<a name="watercolor-lateral-paper-transport--primary-evidence-and-scope"></a>

### Primary evidence and scope

- Curtis, Anderson, Seims, Fleischer and Salesin, *Computer-Generated
  Watercolor*, SIGGRAPH 1997, pp. 421–430,
  [DOI 10.1145/258734.258896](https://doi.org/10.1145/258734.258896),
  [author-hosted paper](https://grail.cs.washington.edu/wp-content/uploads/2015/08/curtis-1997-cgw.pdf),
  §4.6 and Figure 3. Their computer-watercolor model distinguishes surface
  flow, pigment deposition, and capillary-layer water; its capillary
  mechanism redistributes pore water on a four-neighbor lattice with local
  capacity and enables expansion of a wet region. Menrva adopts the
  conceptual separation, not their full simulation or pseudocode.
- Bloch, Bloch, Olejnik and Brissaud, *Anisotropy and Fiber Orientation:
  A Key Player in the Lateral Imbibition of Cellulose Paper*, Fibers
  12(7), 56 (2024), [DOI 10.3390/fib12070056](https://doi.org/10.3390/fib12070056),
  §§2, 4–5. They found direction-dependent liquid spread associated with
  fibre orientation, using ethanol in the studied papers. This motivates
  independently directional conductance, not a calibrated conversion from
  their paper anisotropy to aqueous pigment transport.
- Chang et al., *Dynamics of liquid imbibition through paper with
  intra-fibre pores*, JFM 845 (2018), 36–50,
  [DOI 10.1017/jfm.2018.235](https://doi.org/10.1017/jfm.2018.235);
  Chang and Kim, *Dynamics of water imbibition through paper with swelling*,
  JFM 892 (2020), A39,
  [DOI 10.1017/jfm.2020.219](https://doi.org/10.1017/jfm.2020.219).
  Publisher abstracts identify effects of intrafibre voids and water-induced
  swelling beyond a simple Washburn model. Neither is represented in this
  fixed-capacity virtual lattice.
- Baron, Su and Vaidya, *Splash Dynamics of Paint on Dry, Wet, and Cooled
  Surfaces*, Fluids 1(2), 12 (2016),
  [DOI 10.3390/fluids1020012](https://doi.org/10.3390/fluids1020012),
  §§3 and 6, report actual watercolor splash patterns affected by media
  properties and initial wetting; their study explicitly did not resolve the
  initial absorption process. Menrva's detached study predicts neither
  those splash curves nor their deposited pigment patterns.

A passive label identifies a subset of the finite source liquid; it is not
added matter or entrained real pigment. Initial prewet pore water is
unlabelled. Grid resolution, rates, capacity, threshold, pulses and
quantization are all arbitrary virtual units, not measurements of actual
paper, pigment, water viscosity, diffusivity, contact angle, capillary
pressure, elapsed time or chemistry. Anisotropic rates are an original
controlled educational model. No physical process recipe, treatment or
conservation recommendation is given.

<a name="watercolor-lateral-paper-transport--conservation-and-numerical-model"></a>

### Conservation and numerical model

Each cell contains pore capacity C (0–1024), pore water W (0–C), surface pool
U (0–4096), and separately labelled fractions T_W ≤ W, T_U ≤ U. A capacity
of zero is an impermeable pore mask. All quantities are integer volume
quanta; Q = 1024.

From the old state first reserve local surface admission

    a = min(U, absorption-cap, C-W).

For a cardinal face with positive old normalized difference
W_A/C_A - W_B/C_B between nonblocked cells, the outward offer is

    raw = floor(k/Q * min(C_A,C_B) * (W_A/C_A - W_B/C_B))
    q   = min(raw, floor(k/Q * (C_B-W_B-a_B))).

The implementation uses the exact integer cross-product instead of
floating-point normalized occupancy. If equal, no flow. The opposite sign
reverses the donor; each face is considered once. Outside the grid there is
no offer. Horizontal plus vertical rate is at most 256, so each cell's sum
of incident rates is at most Q/2. Since raw is no greater than the donor's
old water times k/Q, and q is no greater than the receiver's unreserved
old room times k/Q, outgoing water and incoming room cannot overdraw.
Without surface admission, each pulse's pore occupancy remains between
the old connected-neighbor occupancy extrema (a subconvex combination
even after truncation). No within-pulse relay or evaporative loss occurs.

For each donor, assign its labelled water across the admitted outfaces in
a fixed north/east/south/west order. At cumulative outgoing volume V,
cumulative label = floor(T_W*V/W); the current parcel receives the difference
from the preceding prefix. This keeps both traced and untraced portions
within their old inventories, unlike independent per-face rounding. Any
one-quantum tie asymmetry in the label is deterministic. Pure fully labelled
water follows the water exactly. Equal occupancy does not cause independent
label diffusion. No pigment dispersion, adsorption or chemistry is modeled.

<a name="watercolor-lateral-paper-transport--native-comparison"></a>

### Native comparison

- Load uniform capacity, alternating capacity stripes, deterministic
  capacity mottling, or a deliberately impermeable barrier with two gaps.
  Adjust capacity, variation, old prewet fraction, finite central surface
  source, absorption cap, mean virtual face conductance, directional bias
  and axis. Two copies of the exact same seed evolve independently.
- For mean rate b ≤128 and bias fraction d ≤1024, offset=floor(b*d/Q).
  Directional pair (b+offset,b-offset) or its swap is compared with
  isotropic (b,b). The total rate is identical, not faster by design.
  Absorption can nevertheless differ as local headroom histories diverge,
  so both actual admitted and remaining stocks are shown. The loaded
  shared per-cell/per-pulse absorption cap is labelled separately beside
  the actual face rates, never inferred from cumulative absorption or
  the mutable draft.
- Real native diagrams show pore occupancy relative to capacity, labelled
  pore stock per cell, pore capacity, or a display-only wetness mask.
  The mask uses nonzero pore stock and occupancy ≥ the selected threshold;
  threshold zero means any nonzero pore water. It never gates transport.
  All corresponding maps share scale; displayed RGB codes are identifiers,
  not simulated watercolor optical appearance. Cumulative absorption and
  face transfer receipts are sums of admitted volumes, not distinct
  unique water parcels.
- Labelled-pore mean-square displacement about the central starting source
  is sum(labelled * distance²) / labelled_pore. The engine keeps exact
  doubled-coordinate square moments (handles half-cell centers); zero
  labelled pore water means undefined. Displayed wet extent can include
  prewet background; it is threshold-dependent, not a sharp physical front.
- **Copy loaded paper chart data (TSV)** exports the exact admitted
  active setup, pulse count, shared absorption cap, actual directional/control
  face rates, each seed/current/control cell's integer water and label
  stocks, inventories, cumulative actual transfers, exact displacement
  moments and numerical displacement. The separate display-only map and
  wetness threshold identify how the chart's wet-cell metrics were
  obtained. This is chart data, not a full pulse-history archive or
  measured accuracy.
- Explicit load/replay, forward, rewind and loaded reset. Draft changes
  cannot mutate either loaded trial. Map/threshold edits do not advance.
  No hidden animation clock, save, artwork access, automatic renewal or
  mutation of existing oil features. Outer virtual-example reset resets
  this study but preserves entered dimensional/tonal data in other pages.
- Primitive grids up to 31×31 and batches up to 32 pulses, one bounded
  scratch allocation set reused per batch; study timeline max 256 pulses.
  The study uses original fixed integer-admission rules, not numerical
  integration of Richards, Darcy, Washburn, or Navier–Stokes equations.
  Grid quantization can stop very small offers, and no resolution/time
  invariance or real-paper calibration is claimed.

Native source fixtures cover old-state no-relay and surface reservation,
closed barriers, normalized unequal capacities, quantization, zero-rate and
zero-bias controls, exact water and label conservation, finite bounds,
occupancy extrema, actual directional vs isotropic and 90-degree axis
transpose on the fully labelled uniform seed, replay equivalence and failed
load ownership. Real egui controls exercise advance, rewind, diagram change,
draft/loaded separation, barrier load and outer-reset isolation. These
software checks require native qualification and do not establish physical
watercolor behavior.

<a name="contact-line-geometry-study"></a>

## Contact-line mobility · equal-volume cap geometry

Open **Scientific Atelier → Film Lab → Contact-line geometry** to compare three ideal spherical caps at the same declared remaining liquid volume. One keeps the starting radius, another the starting angle and the third follows a single prescribed transition from pinned to receding. Geometry is compared independently of evaporation time, real wetting and paint flow.

<a name="contact-line-geometry-study--research-basis-and-limitation"></a>

### Research basis and limitation

[Picknett and Bexon (1977), The evaporation of sessile or pendant drops
in still air](https://doi.org/10.1016/0021-9797(77)90396-4) formulated
evaporation modes at fixed contact angle or fixed contact area.
[Stauber et al. (2014), On the lifetimes of evaporating droplets](https://doi.org/10.1017/jfm.2014.94),
[authors' institution full text](https://strathprints.strath.ac.uk/47212/7/Stauber_etal_JFM_2014_On_the_lifetimes_of_evaporating_droplets.pdf),
§2 equation 2.1 and §1 explain spherical-cap geometry and idealized
single stick–slide histories. Their diffusion-controlled evaporation
rate and resulting lifetimes were analyzed, but are *not* calculated
here. In particular, real droplet lifetimes in the mixed mode need
not be bounded by those in the two extreme modes. Equal remaining
volume is not equal elapsed time.
[Matavž et al. (2022), From coffee stains to uniform deposits:
Significance of the contact-line mobility](https://doi.org/10.1016/j.jcis.2021.10.066),
[authors' full text](https://humarlab.ijs.si/articles/From_coffee_stains_to_uniform_deposits_2022.pdf),
measured evolving radial and height profiles and linked contact-line
motion, evaporation and solute behavior to different deposit outcomes.
Their observed ink systems and deposition model are not reproduced.
The existing Evaporative rim and Counterflow studies deliberately
keep the footprint fixed; the Marangoni and porous transport studies
do not solve wetting or movement of the contact line. Here only
geometry is changed, without replacing any other study.

<a name="contact-line-geometry-study--geometry-and-exact-source-conditions"></a>

### Geometry and exact source conditions

Assume a spherical cap with negligible gravity, axisymmetric geometry,
a flat support and an initial contact radius a0=1 in arbitrary reference
lengths. This is a declared idealization, not a Bond-number validity
check inferred from a real material. The authored initial angle θ0
and receding angle θr are both through the liquid in tenths of degrees,
bounded 1–150 degrees, θr≤θ0. This bounded range excludes degenerate
authored zero and nearly noncontacting 180-degree caps, and allows
actual overhanging caps above 90 degrees. Remaining liquid volume v
is an authored integer fraction 0..1,000,000 divided by 1,000,000,
not a physical time or measured fraction.

For contact radius a and angle θ, put t=tan(θ/2), height h=a t.
Stauber et al. §2 equ (2.1), algebraically in its stable half-angle form:

```text
W(t) = t(3+t²)
V = (π/6) a³ W(t)
v = V / V_initial = a³ W(t)/W(t0), with a0=1
```

- Constant contact radius keeps a=1 and solves W(t)=v W(t0).
  Because t³+3t is strictly increasing for nonnegative t, the inverse
  is t=2 sinh(asinh(vW(t0)/2)/3), avoiding subtraction of nearly equal
  numbers for shallow caps. At full volume the actual initial geometry
  is returned unchanged.
- Constant initial angle keeps θ=θ0 and a=v^(1/3).
- Prescribed switch initially keeps a=1, until θ reaches the declared
  θr at v*=W(tr)/W(t0). For v below v*, keep θr and
  a=(v/v*)^(1/3). At the threshold the two geometries coincide; if
  θr=θ0 the pinned interval is absent and the switch path exactly
  shares the constant-angle geometry. The threshold is purely
  geometric from the declared angle, not an inferred physical
  depinning force or a prediction of the actual volume of a real
  liquid at contact-line motion. No arbitrary tolerance switches the
  branch; the threshold is evaluated with ordinary f64 precision.

At exactly zero volume, each geometry is absent. No contact angle,
occupied wet footprint, surface area or residual stain is manufactured
at the empty state. The limiting radius of the pinned path toward zero
does not create an actual dry film. Original contact-radius markers are
only reference marks. The declared source angles remain validated even
at zero volume. Every nonzero wet geometry is independently checked
against the prescribed volume fraction to relative floating-point
roundoff, no negative radii/heights are admitted.

The wetted disk area fraction is a² (relative to initial radius one).
The free spherical surface area is π(a²+h²), and its fraction is
relative to the original free surface, not the contact disk. Neither
area is an evaporation flux or optical signal. Above 90 degrees the
cap cannot be represented by a single height over radial coordinates.
The cross-section is drawn as a true circular arc, using β=uθ,
u∈[−1,1], curvature radius R=a/sinθ, x=R sinβ,
z=2 R sin((θ+β)/2) sin((θ−β)/2), equivalent to R(cosβ−cosθ)
without cancellation at shallow angles. Endpoints are exactly ±a,0
and apex (0,h). All three diagrams share the same isotropic scale
from the original cap's true width and height; no visual stretch or
minimum wet height is introduced.

The evaluated source and shapes are frozen when the draft edits are
not yet admitted or are refused. Copy records exact raw input integers,
computed normalized switch fraction, each actual branch phase, shortest
round-trip f64 geometry and volume values, and explicit no-liquid
fields. It never copies from a pending draft or fabricates a dry angle.

Independent example θ0=120°, θr=60° yields v*=5/27, initial h=√3,
with x=2/√3 at the overhanging cross-section's β=90°. At v=1/8,
constant-angle radius=.5 and both area fractions=.25; switched radius
=(27/40)^(1/3), angle 60°. Fraction inputs 185185/1000000 and
185186/1000000 lie on opposite sides of the threshold. These are
geometry checks, not timing or physical paint predictions.

<a name="contact-line-geometry-study--requirements-before-a-future-material-coupling"></a>

### Requirements before a future material coupling

An actual droplet kinetics study would need measured advancing and
receding contact angles, substrate roughness/chemistry and pinning
history, surface tension, volume/density/viscosity, representative
gravity and capillary scales, ambient evaporation and substrate
temperature/porous absorption. A physical pinning law and volume-rate
model must be independently validated against geometry histories before
particle transport or final ring/deposit predictions are coupled.
Actual contact-line paths may include multiple stick/slide episodes,
rate-dependent angles, pinning caused by deposit, and simultaneous
radius and angle change. Neither RGB, a brush preset nor a virtual
curing step supplies these properties. The geometry worksheet has no
canvas, document, brush, pigment or actual material owner.

<a name="oil-marangoni-study"></a>

## Paint Film Lab — Surface-tension gradient / ridge

Open **Scientific Atelier → Paint Film Lab → Marangoni**. Choose an outward patch, inward clean center, surface band, uniform tracer or height step with uniform tracer. The closed annular or planar grid maintains separate finite liquid-volume and surface-tracer inventories; drafts use virtual integer units. Load or replay explicitly, then advance, return or reset. The diffusion-only control shares the same seed, topology, pulse count, sensitivity and diffusion coefficient, with the Marangoni response disabled.

The two fixed-scale charts separately show H (liquid volume / projected
area) and Γ (surface tracer mass / projected area). Color is a profile key,
not pigment appearance. Hover for exact area/stock ratios, virtual tension
index and signed accepted outward/right face flows. The maximum-height
cell report includes all exact ties; the marker interval is at a chosen
positive density threshold and can contain gaps. Neither is a measured
front. Inventory reports are exact area-weighted sums, not a naive sum
of heights or concentrations. No artwork, brush, actual-surface identity,
file owner, wall clock, optical model or chemical state can enter this study.

<a name="oil-marangoni-study--reduced-order-mathematical-model"></a>

### Reduced-order mathematical model

ONE=1024. For zero-based annular cell i, area A=2i+1 and face length to
i+1 is B=2(i+1) (common π factor omitted); in a planar strip A=B=1.
Store V_i and T_i as integer film-volume and surface-tracer masses:
A_i≤V_i≤ONE*A_i, 0≤T_i≤ONE*A_i. The strictly positive lower film
height and upper bound are explicit numerical/virtual limits, not a
physical wetting or rupture condition.

For adjacent cells i,j, cross X=T_i*A_j−T_j*A_i is the exact
signed areal-concentration difference numerator. Equal density in unequal
areas gives no gradient even if stock amounts differ. A bounded illustrative
positive tension index decreases linearly with density, with sensitivity
K∈[0,ONE/2]. Its gradient points from higher tracer density / lower tension
towards lower density / higher tension. Set dσ=floor(K*|X|/(ONE*A_i*A_j)).
The donor d is the high-density cell; let h=floor(V_d/A_d),
c=floor(T_d/A_d). With virtual Marangoni and independent surface diffusion
weights M,D∈[0,ONE], define signed proposals:

- Liquid: sign(X)*floor(B*M*h²*dσ/(2*ONE³)).
- Surface tracer advection: sign(X)*floor(B*M*h*c*dσ/ONE³).
- Surface tracer diffusion: sign(X)*floor(B*D*|X|/(4*ONE*A_i*A_j)).

The separate h² and hΓ factors are research-inspired but the virtual pulse
scaling is not an experimentally calibrated law or a convergent numerical
implementation of the full thin-film PDE. No curvature/gravity return,
contact-line dynamics, thermal field, real surface activity, solubility,
evaporation, age, pigment or binder transfer. Height-only variation at
uniform tracer density intentionally does not drive this model.

Using the original state for each pulse, each stock has independent donor
quotas and receiver caps on the signed closed faces. Sum surface advection
and diffusion offers before admitting the single finite surface stock;
report their offered amounts separately, but do not invent decomposition
of the accepted combined amount. No receiving room borrowed from outgoing
volume or newly arriving stock re-donated in this pulse. Exact equal signed
debits/credits and full inventory/height checks precede publication.
Diffusion-only updates the tracer monotonically within original local/global
density extrema: incident face lengths sum to at most 2*A, the quarter
coefficient gives total incident convex weights at most 1/2, and integer
rounding/cap admission only reduce exchange. In D-only, this also bounds
the area-weighted tracer squared density. This is not an energy monotonicity
claim for combined advection.

Closed 2–64 cells, 256 explicit pulses, two fixed stock arrays and bounded
O(n) scratch. Annular volume and surface tracer capacities each total at
most 4,194,304 units. No background simulation; a fully stationary admitted
state reuses the identical receipt for remaining explicit pulses. An earlier
state is exact replay from the immutable seed, not reverse physical time.

<a name="oil-marangoni-study--primary-evidence-and-limitations"></a>

### Primary evidence and limitations

- [Fallest et al., *Fluorescent visualization of a spreading surfactant*
  (2010), DOI 10.1088/1367-2630/12/7/073029](https://arxiv.org/pdf/0911.4160)
  directly observed height and surface marker distribution using independent
  measurements. An outward surface-tension-gradient flow can create a ridge
  near the marker front; their positions need not coincide.
- [Swanson et al., *Surfactant spreading on a thin liquid film: reconciling
  models and experiments* (2015), DOI 10.1007/s10665-014-9735-0](https://repository.lib.ncsu.edu/server/api/core/bitstreams/8a654fbd-d219-4dd2-a1f2-9b8b1bf94dca/content)
  §3 equations 2a/b distinguishes radial height flux and separate areal
  surfactant advection/diffusion. Their measured marker distributions,
  timescales and low-concentration behavior differed substantially from
  the classical model; a ridge was not universal.
- [Strickland et al., *Self-healing dynamics of surfactant coatings on
  thin viscous films* (2014)](https://arxiv.org/pdf/1309.3537) measured inward
  movement and central height rise; later decay and real closure depend on
  additional physics. Here only the early virtual directional example is
  represented; a saturated center is a numerical cap, not physical
  equilibration or predicted later decay.
- [Evans, Schwartz & Roy, *A mathematical model for crater defect
  formation in a drying paint layer* (2000), DOI 10.1006/jcis.2000.6877](https://citeseerx.ist.psu.edu/document?doi=832062feb18991350142acb62a7efc7f7e127384&repid=rep1&type=pdf)
  models paint-coating craters with surfactant gradients plus volatile and
  nonvolatile drying/viscosity effects. This simpler two-stock experiment
  deliberately omits those additional mechanisms, measured material
  constants and physical coating predictions.
- [Curak, Saranjam & Chandra, *Colour variation in drying paint films*
  (2019), DOI 10.1016/j.porgcoat.2019.06.019](https://www.sciencedirect.com/science/article/abs/pii/S0300944019300505)
  reports measured pigment motion from surface-tension-driven convection
  in industrial coatings (publisher abstract/snippets, full text not
  accessed). It motivates separate future bulk pigment studies; the
  virtual surface tracer here is **not** pigment or an RGB color.

Exact core fixtures include uniform areal density at unequal annular stock,
radial outward/inward signed ridge from a level field, diffusion-only tracer
movement with unchanged V, full original recipient and positive film floor,
separate tracer acceptance, converging/diverging original quotas, no
outgoing-space borrowing, independent area-weighted inventory, exact
diffusion-only extrema/variance, random custody and maximum bounds. Native
UI fixtures exercise actual loading, replay/back/reset, invalid draft
refusal, planar/annular controls and no idle advance. This mathematical and
UI acceptance does not establish physical calibration of artist oil paint.

<a name="thixotropy-study"></a>

## Reversible structure · thixotropy

Open **Scientific Atelier → Film Lab → Thixotropy** to compare how a hypothetical homogeneous material responds to the same shear magnitude after different shear histories. The closed exercise does not use the brush, painting clock or persistent Wet Material stock.

- Load a virtual initial structure and recovery/breakdown rates. The
  structured and broken-state viscosity endpoints are separately editable,
  with the former at least as large as the latter. The five example
  choices are illustrative, not representative measured paints.
- Apply a manual constant shear for a declared duration, or rest for
  precisely that duration. Read the old structure, model equilibrium,
  immediate response at newly imposed shear, and evolved response at the
  same shear. Zero shear always has zero shear stress, but the model's
  viscosity parameter can continue to recover.
- Independently run a stepped up/down protocol from the loaded initial
  state. Peak, number of distinct shear intervals, dwell duration and
  optional post-loop rest are configurable. Select stress, viscosity or
  structure on the plot and inspect exact matched up/down grid points.
  Loading a new material explicitly resets both experiments; edits to
  the draft cannot reinterpret existing results. Resetting the manual
  sample does not alter the independent loop.

<a name="thixotropy-study--research-grounding-and-model"></a>

### Research grounding and model

The intentionally limited model follows the homogeneous special case of
the linear Moore structure kinetics and positive affine viscosity used in
[Kim and Park, The non-homogeneous flow of a thixotropic fluid around a
sphere (2020), equations 1 and 3](https://doi.org/10.1016/j.apm.2020.02.009).
Their spatial flow simulation is not implemented here. Actual coating
rheometry and a more involved kinetic formulation were studied by
[Armelin et al., A simple model to describe the thixotropic behavior of
paints (2006)](https://doi.org/10.1016/j.porgcoat.2006.09.002). In
particular, the paper motivates separating rebuilding and breakdown from
an empirical loop-area number. This study uses neither their fitted rates
nor their Cross–Carreau constitutive law.
[de Viguerie et al., Historical evolution of oil painting media: A
rheological study (2009)](https://doi.org/10.1016/j.crhy.2009.08.006)
examined the flow properties of historical media and their relation to
visible surface handling and brushwork. This establishes the artist-facing
relevance without identifying virtual parameters as named historical
formulations or prescribing recipes.

Let structure be lambda in [0,1], a phenomenological nonchemical internal
parameter, and g >= 0 the imposed shear magnitude.

```text
d lambda / dt = a (1 - lambda) - b g lambda
eta = eta_broken + (eta_structured - eta_broken) lambda
sigma = g eta.
```

During each constant shear hold, k = a + b*g. If k > 0, the equilibrium is
lambda_eq = a/k. The exact evolution in the scalar model is

```text
lambda_end = lambda_start + (lambda_eq - lambda_start) * (1 - exp(-k dt)).
```

The implementation uses expm1 for small updates and keeps the result inside
the convex interval between the previous structure and equilibrium,
removing possible floating-point endpoint roundoff. It therefore has no
Euler time-step instability, artificial overshoot or extra time on
repartitioning the same hold, up to floating-point roundoff. If k == 0, all
initial structure levels remain stationary and no unique equilibrium is
reported. The affine positive viscosity and nonnegative imposed shear make
the stress and scalar product sigma*g nonnegative. Lambda and 1-lambda are
complementary structure fractions, not pigment, oxidation or molecular
bond inventories. The only material element is detached and never gains,
loses, or transports stock.

All editable coefficients, shear and durations are dimensionless Q10
integers (divide by 1024): recovery/breakdown and shear 0–8; viscosity
1/8–64; a hold duration of 1/1024–16; total time at most 2048. A manual
hold is admitted completely before updating. A protocol has 2–32
intervals, a peak not less than its number of intervals in raw Q10
quanta (ensuring distinct grid points), and at most 65 end-of-dwell points.
The actual grid is floor(peak_q*i/intervals) in Q10 shear quanta. Upward
samples include a first zero-shear dwell and one peak dwell. Downward
samples reuse that peak exactly, then advance each lower matched rate,
including a final zero-shear dwell. The two arrays are presented on the
same increasing shear grid, but their times retain their actual chronology.
An optional additional rest occurs strictly after the down-sweep.

The signed stress-gap number uses trapezoidal integration of the difference
between actual matched end-of-dwell stresses over that shear grid. It
depends on the initial state, imposed rates, dwell protocol and chosen
coefficients, and may have either sign. It is not a universal material
property, stress-time work integral, or energy. A zero viscosity contrast
can hide reversible structure history in the stress plot; the structure
plot still shows it. Connected plot segments are not a physical continuous
ramp. The complete study is computed only on an explicit request; nothing
is advanced by drawing the plot.

This is not a measured constitutive law for any artist's paint or a
prediction of actual handling, brush pressure, sag, leveling, particle
transport, viscoelasticity, yield stress, temperature, evaporation,
oxidation, polymerization, cracking or chemical curing. None of the
scientific material studies automatically modifies another study, canvas,
brush or retained material. The bounded constants emphasize comparative
behavior and reproducibility, not physical units or calibrated time.

<a name="oil-drying-skin-study"></a>

## Virtual evaporation-induced concentration barrier

The **Drying skin** worksheet isolates the competition between solvent diffusion and surface loss. Nonvolatile stock remains inert, and solvent fraction alone changes local mobility. In the separate Oil Curing model, volatile tracer also diffuses and evaporates while permeability varies with the virtual oxidative network. The worksheet has no curing reaction, actual paint binding, canvas edit or calibrated drying time.

<a name="oil-drying-skin-study--dry-reference-depth-and-the-exact-virtual-ledger"></a>

### Dry-reference depth and the exact virtual ledger

A column contains 2–64 cells, ordered from exposed surface to closed backing.
Each cell has integer dry-reference depth weight w in 1–8. Its fixed
nonvolatile stock is N = 256w, and volatile solvent stock S is independently
stored, 0≤S≤1024w. The solver works in the fixed dry-reference coordinate;
none of its weights, axes or model pulses are physical lengths or times,
and the film does not deform or shrink. The admitted layouts can use equal
weights or progressively finer cells near the exposed or backed side.

The solvent loading per reference unit is L=S/w; the distinct virtual
solvent mass fraction is φ=S/(S+N). These are not interchangeable. Exact
stock is retained throughout; neither is rounded before computing fluxes.
A cell's mobility index is inspired by the concentration response in
Hennessy et al. (2017):

    m = m_dry + floor((m_wet − m_dry) * S^a / (S+N)^a).

The wet ceiling and dry floor are independently user-chosen virtual indices,
0≤m_dry≤m_wet≤256, and integer exponent 0≤a≤4. At a=0 the factor is 1,
giving constant wet mobility including at zero solvent. A zero dry floor can
make a depleted cell nonconducting in this reduced model.

With Q=1024 fixed, a face from cell i toward cell i+1 has signed exchange

    q_i = trunc[2*(S_i*w_(i+1) − S_(i+1)*w_i)
                * min(m_i,m_(i+1)) /
                (Q*w_i*w_(i+1)*(w_i+w_(i+1)))].

This is a discrete gradient in **loading** per dry-reference unit over the
distance between cell centers, (w_i+w_(i+1))/2. Mobility responds to **mass
fraction**. This is an illustrative fixed-coordinate finite-volume law,
not the source paper's moving-boundary PDE or a physical diffusion
coefficient. Positive q travels toward the backing; negative q travels
toward the exposed surface. Signed division truncates toward zero to whole
stock units. The top boundary emits only old solvent via

    emitted = floor(S_0 * E / (Q*w_0)), E ∈ [0,256].

The backing admits no flux. E=0 closes only the external sink, not internal
diffusion. Every offer is computed from the prior states; newly arriving
solvent cannot be re-emitted or relayed in the same pulse. The one-way sink
cannot supply material. Nonvolatile stock never travels or evaporates.

<a name="oil-drying-skin-study--stability-and-comparisons"></a>

### Stability and comparisons

At a face, the update of a cell's loading has neighbor weight at most
2m/(Q*w_i*(w_i+w_j))≤1/4. The surface sink changes the top loading with
weight at most E/(Q*w_0)≤1/4. Any cell has at most two such terms. Integer
truncation only lowers the corresponding weights. Consequently, the new
loading lies between zero and the maximum old loading; with closed surface
it also respects the minimum old loading. Total outgoing stock can never
exceed the old stock and total incoming stock cannot exceed old solvent
capacity. Both conditions are checked; no clamping manufactures or discards
material. The signed interior exchange adds/subtracts exactly at the two
endpoints, and exterior loss increases the separate emitted ledger.
Thus, for each replay:

- nonvolatile stock is unchanged;
- initial solvent = retained solvent + emitted solvent exactly;
- a fully closed surface keeps all solvent even if profiles diffuse;
- no diffusion and no surface sink preserves the entire field;
- if the seed solvent loading is uniform and the surface opens, the first
  pulse cannot pass its newly created gradient deeper into the film.

Two profiles use the same immutable admitted seed, rates, and pulse count.
The **Frozen seed mobility** control keeps each cell's own initial
mobility index; if the starting profile is nonuniform, its spatial
mobility differences are retained. The **Evolving mobility** sample
recalculates the index only after each pulse, using the current solvent
fraction. They have the same initial indices and first-pulse exchanges.
They remain identical for exponent zero, or equal wet and dry mobility.
Subsequent differences isolate changes caused by the feedback instead of
an accidentally different initial mobility.

The default starts from a uniform solvent loading on a graded depth
layout. Surface-band and alternating profiles are also available.
Load/replay explicitly admits the draft; an invalid rate pair or seed
leaves both existing profiles intact. Rewind and reset replay the
immutable admitted seed, not elapsed actual drying time. At most 256
explicit pulses, 64 cells and 63 interior faces; there is no background
simulation or canvas-sized work on idle frames. Both depth graphs
represent actual discrete bins with their true weights, rather than
interpolating a measured continuum. Color is a plot legend, not paint.

The threshold-controlled contiguous surface region reports actual model
cells whose virtual fraction is at or below the threshold, from the
surface until the first exceeding cell. It is a display marker, not an
empirical or modeled glass-transition criterion. A threshold adjustment
changes no stock. Similarly, the next-pulse mobility profile is distinct
from the actual last-pulse face indices shown by the hover readout.
Fixed virtual coordinates omit volume shrinkage, swelling, evolving
phase morphology, viscoelastic stress, temperature, cross-diffusion,
chemical reactions and a physical atmosphere or equilibrium reservoir.

<a name="oil-drying-skin-study--primary-research-and-limits"></a>

### Primary research and limits

- Hennessy, Ferretti, Cabral & Matar,
  [A minimal model for solvent evaporation and absorption in thin films](https://doi.org/10.1016/j.jcis.2016.10.074),
  *Journal of Colloid and Interface Science* 488 (2017), 61–71.
  [Open author manuscript](https://ora.ox.ac.uk/objects/uuid%3A58da82fe-cbbc-43c7-b0a8-f5fcdf55f16b/files/m26b0743f582fdb41fec5faa9cab75507),
  §2 Eqs. (1)–(3) and §3.1.3. Their nonlinear diffusion equation uses a
  solvent-fraction-dependent coefficient with wet/dry limits and a power
  exponent. A depletion gradient near the free surface may reduce
  solvent replenishment and form a solute-rich skin; the paper tests
  its moving-boundary model against controlled dynamic-vapor-sorption
  data. Our integer response borrows only the functional shape, not those
  fitted coefficients, physical thickness, boundary conditions, or
  experimental calibration. We retain a fixed, not moving, reference
  coordinate and deliberately derive the flux from loading in that
  coordinate.
- Börnhorst, Frankenhauser, Scharfer & Schabel,
  [Drying kinetic measurements of polymer nanolayers – Experimental
  results with a model-based validation and interpretation of solvent
  diffusion](https://doi.org/10.1016/j.polymer.2020.122595),
  *Polymer* 200 (2020), 122595. The publisher abstract describes
  quartz-crystal microbalance drying measurements and determination of
  composition-dependent solvent diffusion in defined polymer/solvent
  samples, including the strong concentration dependency relevant to a
  drying barrier. This is the experimental motivation for independent
  sink and local mobility parameters. The actual experiment's coefficients
  are not used; complete full text was not verified.
- Mattea, Ghoshal, Pabjańczyk & Stapf,
  [Poly(vinyl alcohol) film formation process using single-sided low-field
  NMR relaxometry: effect of initial concentration](https://doi.org/10.1016/j.micromeso.2013.03.036),
  *Microporous and Mesoporous Materials* (2013). The accessible paper
  description reports depth-resolved molecular relaxation heterogeneity
  in a drying PVOH system, with greater ordering near the exposed
  surface. This motivates showing a depth profile instead of a single
  average; its observed transition concentration is sample-specific and
  is not a threshold in this experiment.

These are coating/polymer studies, not measurements of a named artist
oil, brushstroke, solvent, pigment, drying schedule or conservation
treatment. The only results here are bounded numerical comparisons in
declared virtual units; no real mixture, preparation, environmental
setup or handling instruction follows from them.

<a name="oil-evaporative-rim-study"></a>

## Virtual evaporative pigment rim

Open **Paint Film Lab → Evaporative rim** to examine a fixed-footprint analogue of the coffee-ring effect. Prescribed nonuniform loss, radial replenishment, mobile-pigment transport and local capture act on virtual inventories. Marangoni, through-depth solvent, settling and oxidative curing remain independent. No painting layer, real pigment, physical clock or chemistry participates.

<a name="oil-evaporative-rim-study--geometry-and-reference-tendency"></a>

### Geometry and reference tendency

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

<a name="oil-evaporative-rim-study--exact-transport-old-stock-admission-local-capture"></a>

### Exact transport, old-stock admission, local capture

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

<a name="oil-evaporative-rim-study--studio-presentation-and-boundaries"></a>

### Studio presentation and boundaries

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

<a name="oil-evaporative-rim-study--primary-research"></a>

### Primary research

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

<a name="evaporation-counterflow-study"></a>

## Evaporation and counterflow · one-pulse ledger

Open **Scientific Atelier → Film Lab → Evaporation counterflow**. Two four-compartment ledgers compare the same prescribed wet snapshot and reference replenishment, with a counterflow loop added to one. A net radial solvent transfer does not necessarily tell which way nonvolatile tracer moves between two depth regions. The exercise cannot predict physical drying or a final ring-shaped deposit.

<a name="evaporation-counterflow-study--research-and-scope"></a>

### Research and scope

- [Deegan et al. (1997), Capillary flow as the cause of ring stains from
  dried liquid drops](https://doi.org/10.1038/39827) and
  [Deegan et al. (2000), Contact line deposits in an evaporating drop](https://doi.org/10.1103/PhysRevE.62.756),
  [author-hosted full text](https://public.websites.umich.edu/rddeegan/PDF/Coffee_Rings_3_PRE.pdf)
  describe the continuity-driven replenishment accompanying spatially
  nonuniform evaporation in a pinned droplet. The existing Evaporative
  rim study already uses a depth-integrated virtual version with
  mobile-pigment and local capture. Here the film footprint and
  reference height are not actual capillary geometry or measured flux.
- [Hu and Larson (2006), Marangoni effect reverses coffee-ring
  depositions](https://doi.org/10.1021/jp0609232) reported the effect of
  internal thermal surface-tension-driven recirculation on deposition
  in specific fluids. [Still, Yunker and Yodh (2012), Surfactant-induced
  Marangoni eddies alter the coffee-rings of evaporating colloidal drops](https://doi.org/10.1021/la204928m)
  visualized radial recirculation induced by surfactant concentration
  differences. There is no single universal Marangoni correction.
- [Ristenpart et al. (2007), Influence of substrate conductivity on
  circulation reversal in evaporating drops](https://doi.org/10.1103/PhysRevLett.99.234502),
  [author-hosted paper](https://www.princeton.edu/~stonelab/Publications/pdfs/ristenpart%20-%20influence%20of%20substrate%20conductivity.pdf),
  distinguished radial directions at different depths and investigated
  substrate/liquid thermal properties and contact angle. Flow reversed
  between liquids in their experiments. Both directions could affect
  deposition; neither direction by itself determines the final pattern.
- [Evaporation of a sessile colloidal water–glycerol droplet: Marangoni
  ring formation (2022)](https://doi.org/10.1021/acs.langmuir.2c01949),
  [authors' preprint](https://arxiv.org/abs/2208.14396), demonstrated
  additional particle accumulation near the liquid–air interface and
  explicitly reported limitations of simulated particle distributions
  despite credible simulated general flow and volume evolution.

The existing Marangoni study is a separate two-stock free-surface
gradient and diffusion experiment with no evaporation or pigment stock.
Lateral Paper models surface-to-pore admission and transport with
fixed pore constraints; the present closed wet-liquid loop is neither
porous flow nor a replacement for those solvers. The physical studies
above motivate the distinction between the depth-integrated continuity
constraint and depth-dependent recirculation. This worksheet uses
explicitly authored volume transfers, not a Marangoni constitutive
law, Reynolds-number model, heat transfer solver, concentration-gradient
closure or empirical scaling of viscosity.

<a name="evaporation-counterflow-study--exact-snapshot-ledger"></a>

### Exact snapshot ledger

Consider a fixed disk of radius 2 in arbitrary coordinates. Its inner
radius interval [0,1] has projected area 1; its rim interval [1,2] has
area 3 (common pi omitted). Each radial interval has one upper and one
lower virtual liquid compartment. All four start at the same authored
solvent height H per projected area, within the virtual range 1..1024.
The upper and lower initial nonvolatile tracer-to-solvent ratios are
separately authored Q10 values 0..1024, constant radially within a
depth. Actual initial tracer stock is floor(V * ratio / 1024), not a
declared continuous concentration. The virtual liquid capacity of
each compartment is area * 1024; tracer stock is separate numerical
units, not a volume contribution or saturation law.

In the fixed order inner upper, rim upper, inner lower, rim lower, the
prescribed evaporation demand is E=[B,3(B+X),0,0] where B and X each
range 0..256. B is the upper loss per projected area and X an extra rim
loss per area. There is no lower-layer evaporation and no tracer loss
into vapor. This is a finite illustrative loss input, not a predicted
evaporative flux. The flat reference requires the inner disk's share of
total loss to be 1/4; rounded-down inner reference loss differs from its
prescribed local loss by Q=floor(sum(E)/4)-E[0]. This nonnegative mismatch
is the requested net outward radial replenishment across the internal
face, inspired by the continuity argument. No physical velocity,
pressure or meniscus is computed. With a declared Q10 upper share p,
assign U=floor(Q*p/1024), L=Q-U. The integer remainder is explicitly
assigned lower, not discarded. Face order and positive orientation are:

```text
                  upper radial       lower radial       inner down       rim down
reference-only          U                 L                 0                0
with circulation        U-C               L+C               C               -C
```

C is an independently prescribed signed loop volume within ±512
units, not a derived surface-tension difference or real time step.
Positive loop orientation is inward at upper depth, downward in inner
disk, outward lower, upward near the rim. Negative C reverses its
components. These one-net-face sums cancel the loop's divergence at
*every* compartment and preserve the same total radial solvent Q.
One cannot add an additional inward liquid volume independently of its
return flow without changing the volume accounting.

Both branches must be completely admissible. Reserve each exact local
evaporation loss plus the sum of all outgoing net faces from the original
solvent. All incoming faces together must fit original capacity
headroom. No arrival can be re-donated; no departing solvent or
evaporation can free room for a simultaneous arrival. Every resulting
compartment must still have positive solvent. A failed donor, recipient
or wet-stock check refuses the entire comparison, rather than separately
clipping one edge and changing the loop constraint. Every admitted face
advects floor(old donor tracer * |net volume| / old donor solvent) tracer
units with its signed liquid transfer. Opposing radial components are
summed before sampling old concentrations; vertical return faces are
explicit. Internal fluxes are equal debits and credits. Outgoing tracer
never exceeds the old donor stock because the corresponding outgoing
solvent sum never exceeds old solvent. Whole-unit floors are intentional
model quantization. Thus:

- exact initial solvent = final solvent + emitted solvent;
- exact initial nonvolatile tracer = final nonvolatile tracer;
- all four individual final solvent stocks and net radial solvent
  are identical in the two admitted branches;
- tracer distribution can differ, despite unchanged overall liquid
  replenishment and evaporation.

No iterative simulation occurs, no uptake/diffusion/deposition or
newly concentrated donor is inferred, and no wall clock or canvas can
be reached. The result and Copy describe the last fully admitted
source and both branches, not edited draft inputs. TSV contains exact
integer initial/current compartments, loss, individual signed faces,
both net radial transfers and conserved totals. The plot bars show
nonvolatile tracer stocks with a common total denominator, not opacity
or color.

Independent example H=512, B=0, X=128, p=512, C=96, upper/lower ratio
512/128: initial V=[512,1536,512,1536], tracer=[256,768,64,192].
Loss E=[0,384,0,0], Q=96, U=L=48. Reference radial tracer faces
+24,+6 give net +30; circulation face volumes [−48,144,96,−96]
advect tracer [−24,18,48,−12], giving net −6. Both final solvent fields
are [464,1200,464,1584], with total 3712 plus emitted384=4096.
Both tracer totals remain1280. Reversing the authored depth
concentrations yields net +66 under circulation and +30 without it.
Neither result is a prediction of actual deposition: it is a deliberately
restricted wet-stock ledger.

<a name="evaporation-counterflow-study--evidence-required-for-a-future-physical-model"></a>

### Evidence required for a future physical model

Admit independent measured contact angle and contact-line history,
temperature/solvent/surfactant transport and interfacial tension
derivatives, solvent loss fields, actual viscosity, geometry and
solute/particle location and settling/adsorption data. Then validate
actual height and velocity profiles against independent microscopy
before integrating particle pathways and final dry deposition. Match
the specific formulation, substrate properties and boundary conditions.
Account for conservation across changing geometry and separate porous
uptake, diffusion, adhesion and evaporation. A copied arbitrary loop
volume, hue or virtual paint recipe cannot determine a physical flow
coefficient. No existing renderer or material owner is touched.

<a name="oil-pigment-settling-study"></a>

## Pigment settling and a virtual storage column

In **Paint Film Lab → Pigment settling**, compare a closed equal-volume column. Pigment moving downward displaces the same accepted volume of carrier upward. Independent optional diffusion redistributes pigment according to concentration gradient. No physical recipe, measured material, elapsed storage time or artwork participates.

<a name="oil-pigment-settling-study--discrete-model-and-admitted-controls"></a>

### Discrete model and admitted controls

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

<a name="oil-pigment-settling-study--conservation-and-independent-controls"></a>

### Conservation and independent controls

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

<a name="oil-pigment-settling-study--primary-evidence-and-limits"></a>

### Primary evidence and limits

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

<a name="sediment-diffusion-equilibrium-study"></a>

## Ideal finite-column sedimentation–diffusion equilibrium

The sedimentation–diffusion comparison derives a normalized equilibrium of dilute noninteracting spheres in a finite vertical column. The separate settling worksheet tracks virtual sedimentation and displacement; Pigment Clusters tracks aggregation/splitting; drying-skin, rim and lateral transport have other inventory ledgers. This result does not alter native paint, pigment or flow.

<a name="sediment-diffusion-equilibrium-study--evidence-and-scope"></a>

### Evidence and scope

* Royall, van Roij and van Blaaderen (2005),
  [Extended sedimentation profiles in charged colloids: the gravitational
  length, entropy, and electrostatics](https://doi.org/10.1088/0953-8984/17/15/005),
  section 1, equation (1) and following dilute ideal-gas limit,
  with the authors' full text available
  [here](https://web.science.uu.nl/scm/Articles/2005/Royall_JPhysCondensMatt_2005.pdf).
  The barometric equilibrium follows from the balance of the
  osmotic pressure gradient and buoyant weight. Measured near-hard-sphere
  profiles and deviations with long-distance electrostatic forces
  show why this cannot be a universal formula for dispersed pigments.
* Spruijt and Biesheuvel (2014),
  [Sedimentation dynamics and equilibrium profiles in multicomponent
  mixtures of colloidal particles](https://doi.org/10.1088/0953-8984/26/7/075101),
  distinguishes settling and creaming histories from equilibrium,
  including interactions. This worksheet compares independent
  one-population columns instead of trying to simulate an interacting
  mixture.
* [Stability of pigment and resin dispersions in waterborne paint](https://doi.org/10.1016/S0300-9440(96)00661-3)
  reports experimentally significant particle/dispersant interaction
  and dispersion stability effects. Curtis et al. (1997),
  [Computer-generated watercolor](https://grail.cs.washington.edu/wp-content/uploads/2015/08/curtis-1997-cgw.pdf),
  section 4, requires separate pigment properties and paper transport
  to model watercolor effects. These are reasons not to identify
  an ideal vertical equilibrium distribution with actual granulation.

The study assumes two independent, uniform-temperature, monodisperse
populations of noninteracting spheres suspended in a fluid of
constant density. Their shared buoyant density contrast, gravity
and temperature are represented by one dimensionless authored
energy bias. The reference column length is unassigned, with a
fixed accessible center-coordinate height H=512 reference particle
radii. The assumed large common transverse area admits a continuous
ensemble density profile. Actual finite-size wall effects are
excluded; H labels the accessible center height, not the outside
vessel diameter or film thickness. No chemical changes, agitation,
flow or rates, concentrated sediment, physical deposition,
aggregation, surface adsorption, polydispersity, changing solvent
or wall behavior are inferred. The two populations are not mixed
with one another.

<a name="sediment-diffusion-equilibrium-study--normalized-authored-model"></a>

### Normalized authored model

Let b be the signed buoyant energy across H divided by thermal energy,
for one reference-radius sphere. This incorporates actual buoyant mass
only *hypothetically*, not a named particle, real density or measured
temperature. For spheres with the common density difference,
buoyant mass scales as their volume; the radius r in reference-radius
units therefore yields sphere bias B:

```text
b = m_b,ref g H / (k_B T)
B = b r³
z = physical accessible center height / H   (0 ≤ z ≤ 1)
```

Positive B favours the bottom, negative B favours the top, zero B
is neutral buoyancy in this ideal model. With Q=1024, signed b is
authored in Q10 at [−4,4], and two radius values r in Q10 [1/4,2].
Each exact sphere bias is b_q r_q³ / Q⁴. The highest possible |B|
is 32. The nonzero gravitational length magnitude
L/H=1/|B| is at least 1/32; over H=512 reference radii this is at
least eight actual particle radii (because r≤2). These are
intentional virtual restrictions of the continuum comparison, not
proof that an arbitrary physical material satisfies its assumptions.
No viscosity or dimensional relaxation time enters the equilibrium.

The common mean particle volume fraction is authored in positive
millionths (ppm) 1–5000. The same average volume fraction and virtual
column means equal total particle volume in the two ideal trials,
not equal particle number at different sphere sizes. Define p=|B|.
The normalized peak concentration is p/(1−exp(−p)); its zero limit is
one. Since exp(p)≥1+p, this peak factor is ≤1+p. The study refuses
unless

```text
mean_ppm × (1 + |B|) ≤ 5000
```

for both populations. This is an exact bounded integer admission
using Q⁴, not a floating-rounded estimate or fitted validity
criterion. It is stronger than the actual peak restriction; a source
may be rejected even if its exact calculated peak would be below
5000 ppm. It does not guarantee ideality of real colloids at this
dilution, especially for charged particles, and excludes all
interactions by assumption. A zero mean is refused because the
fraction of a nonexistent particle stock would not be an observed
population distribution. Neutral buoyancy is allowed independently
and yields a uniform distribution.

<a name="sediment-diffusion-equilibrium-study--finite-column-integrals"></a>

### Finite-column integrals

The dilute barometric profile is proportional to exp(−B z) on the
bounded accessible height. Its normalized concentration per common
mean φ, and exact integral mass fraction in a slab [a,b], can be
written for positive B=p as

```text
φ(z)/mean = p exp(−p z)/(1−exp(−p))
F[a,b] = exp(−p a)(1−exp(−p(b−a)))/(1−exp(−p))
z_center = 1/p − 1/(exp(p)−1)
```

For negative B these quantities are reflected (z→1−z); the
peak and population total are unchanged. At B=0 the profile equals
mean, fractions of the eight equal-height slabs are exactly 1/8,
the mean height is exactly 1/2, and the gravitational length has
no finite value.

The implementation uses a stable one-minus-exponential (expm1) and
reflection rather than taking the difference of nearby exponentials
or evaluating growing profiles. The small-p centroid uses the
Bernoulli expansion of the stated integral for p<1/8; higher p uses
the analytic expression. The eight slab values are integrated
fractions of the total particle volume of each population rather
than relative concentration at sample centers. They are checked
for finite nonnegative normalization and not renormalized or
redistributed to the last slab. The local ppm sample array is 65
analytic points across the actual normalized vertical coordinate.

The default b=2, radii A=1/2 and B=3/2, mean 100 ppm, yields
exact sphere biases 1/4 and 27/4; conservative peak bounds 125 and
775 ppm. Actual normalized model local volume fractions:
A bottom 113.02029160469496 ppm, top 88.02029160469496;
B bottom 675.7912702262165 ppm, top 0.7912702262164584.
A and B volume-weighted center heights are .4791883358122015 and
.1469758959611608; the lower half of B contains
.9669140216112959 of its particle volume. These are virtual
population statistics, not measured bottom deposits or pigment
colours. For b=4 and both radii=1, mean 1000 ppm is exactly
admitted (bound=5000), 1001 ppm is rejected. At b=1/1024 and
radius 1/4, B=1/65536 remains a real nonzero gradient. The deepest
declared bias magnitude 32 preserves a positive dilute exponential
tail; a rounded pixel or fixed-decimal label must not silently
replace it with zero data.

The plot draws both local model profiles with shared linear ppm and
height scales, bottom below top, marked common mean and no
fabricated deposited texture. The independent slab bars represent
actual integrated volume fraction over equal-height slabs, shared
0–1 scale. Copy reports exact authored inputs, rational energy
bias and dilution bound, decimal round-trip numerical concentrations,
all 8 integrated fractions and 65 local concentration samples for
each population. A draft or refused source never overwrites the
admitted diagrams and receipt until Evaluate succeeds.

<a name="sediment-diffusion-equilibrium-study--before-using-the-approach-with-measured-pigments"></a>

### Before using the approach with measured pigments

A real study must establish particle size and buoyant density
distributions, fluid density/temperature/viscosity, dilution,
interactions and charge, stable particle dispersion or aggregation,
support shape and adsorption, boundary conditions, evaporation and
transport histories. Validation must separate particle-volume,
mass and number density; optical scattering and reflectance do
not follow from the sedimentation profile alone. A transient
transport model would require independently validated diffusion,
drag, flow and boundary fluxes. This study declares none of those
properties from artwork, brush or colour and makes no pigment
performance claim.

<a name="pigment-population-study"></a>

## Pigment clusters · reversible population

In **Scientific Atelier → Film Lab → Pigment clusters**, distribute equal virtual primary-particle units among five exact cluster masses. Load a seed, set merger and split quotas and advance one prescribed ledger pulse at a time. Compare object count with conserved pigment stock; both initial and current bars share a denominator. This is population accounting, not a shared material solver.

The exercise deliberately separates a change in the number and grouping
of particles from a change in pigment mass, a change in rheology, and
the movement of pigment through a film. The thixotropy study evolves a
scalar structure parameter but contains no pigment particles, while the
settling and transport studies move virtual pigment stock without this
population mechanism. None is automatically coupled to this exercise.

<a name="pigment-population-study--research-grounding-and-scope"></a>

### Research grounding and scope

- [Chen, Mackley and Sayer (2003), Colour change and microstructure
  evolution of wet flowing paint when subject to shear](https://doi.org/10.1016/S0009-2509(03)00058-7)
  observed colour and microstructure changes during imposed shear and
  subsequent recovery in specific paint samples. Their microscopy and
  scattering analysis motivate the separation of population structure
  from composition. They do not imply a universal hue or strength
  shift from an arbitrary cluster count.
- [Ingham et al. (2009), In situ USAXS measurements of titania colloidal
  paint films during the drying process](https://doi.org/10.1016/j.jcis.2009.04.035)
  found different degrees of flocculation for two formulations using
  the same grade of titania. Formulation, dispersion state and actual
  measured size distribution matter. This virtual ledger does not
  infer any of these properties from a selected color.
- [On the behavior of mud floc size distribution: model calibration
  and model behavior (2010)](https://doi.org/10.1007/s10236-010-0330-2),
  §1, discusses an exact mass-class arrangement with successive
  doubled masses in the restricted case where only partners of equal
  mass merge. It separately considers equal binary breakage. This
  informs our conservative discrete bookkeeping, not a transfer of
  sediment coagulation or breakup rates into paint.

A full paint population-balance model would require independently
measured size/mass distributions, formulation-dependent collision and
breakage kernels, actual concentrations and imposed shear history, and
independent validation of optical responses. The present model does
not supply those parameters or assert equilibrium, a physical time
step or a predictive scattering model. A future extension should
begin with admitted particle-size distribution and measured protocol
metadata, then validate a bounded physical kernel on independent
dispersion data before linking it to measured scattering or actual
material transport. Observer colour and RGB alone cannot determine
that kernel. Rest does not universally restore the original real
floc population.

<a name="pigment-population-study--exact-study-rules"></a>

### Exact study rules

There are five classes with masses 1, 2, 4, 8, 16 equal primary units;
their counts are integers n[i]. Total stock M = Σ (2^i n[i]) is in
1..4096. No physical mass, volume, radius or concentration is inferred.
A pulse declares integer merger quota A and split quota B in 0..1024,
with A+B <= 1024. For each donor class in the original snapshot:

```text
J[i] = floor(n[i] A / 2048), except J[4] = 0
S[i] = floor(n[i] B / 1024), except S[0] = 0
n'[i] = n[i] - 2 J[i] - S[i] + J[i-1] + 2 S[i+1]
```

Out-of-range neighbor terms are zero. The two donor offers are disjoint:
2 J[i] + S[i] <= n[i]. No arrival can act as a donor in that pulse. Every
merger replaces two objects of equal mass by one of their combined mass.
Every split replaces one object by two of exactly half its mass. Hence
M' = M exactly and N' = N - Σ J[i] + Σ S[i] for total object count N.
The exact mean primary units per object is M/N, not the mean physical
diameter. Old-state counts are retained; rules do not read a partially
updated population. Whole events are rounded down. The upper class is a
deliberate truncation, not a measured maximum, and arbitrarily small
quota offers may produce zero events. Max 128 pulses. The user may undo
one ledger pulse without implying an inverse physical process, or reset
to the loaded seed.

The default, fully dispersed and fully clustered examples have the same
virtual stock 80, supplied as illustrative counts, not measured paint.
There are no kinetic rates, fitted defaults or shear units. A request
outside the declared numerical bounds is refused before altering the
current state. Initial draft edits cannot reinterpret the previous
loaded sample. Copy the complete admitted history in integer TSV,
including each pulse's exact quotas, source and resulting counts and
whole event counts by original donor class. The pending draft inputs
are not included. Navigation alone cannot advance or change it.

Independent mixed example: n=[9,5,3,2,1] has stock 63 and 20 objects.
Quotas (512,512) merge [2,1,0,0,0] pairs and split [0,2,1,1,0]
objects. The result [9,5,5,1,1] has stock 63 and 21 objects, despite
both mechanisms operating. Complete merger of sixteen singleton
objects requires four full-quota pulses to reach one 16-unit cluster;
four full-quota split pulses return to sixteen singletons. The exact
states and refusal/replay through actual UI controls are native test
fixtures. No brush, canvas, persistent Wet Material, color or chemical
model can be modified by this ledger.

[Documentation home](README.md)
