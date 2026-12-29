# Film Lab: deformation, restraint and mechanical energy

Preferred contraction is not the same as mechanical stress, and a stability threshold is not a prediction of damage. Work through measured planar geometry, static strain and restraint, bending, loading history and the separate adhesion, crack and wrinkle criteria. Each mathematical comparison has its own admitted domain. The worksheets neither infer constitutive properties from artwork pixels nor offer physical conservation advice.

A useful ordering is geometry → imposed/free strain → constitutive response → energy or instability. For example, a freely shrinking film need not store tensile energy; restraining the same preferred strain may do so. That distinction motivates separate bending, adhesion, crack and wrinkle worksheets.

## In this chapter

- [Paper dimensional strain: detached two-state comparison](#paper-dimensional-strain-study)
- [Paint Film Lab — shrinkage and restraint](#oil-shrinkage-restraint-study)
- [Anisotropic moisture strain · four flat restraints](#anisotropic-moisture-restraint-study)
- [Through-thickness strain · free curl and flat restraint](#through-thickness-curl-study)
- [Film Lab — specimen bending (inferred dimensional calculation)](#oil-specimen-bending-calculation)
- [Finite-rate tension and held-strain relaxation](#finite-ramp-relaxation-study)
- [Flexible strip adhesion: detached Kendall equation calculator](#oil-kendall-flexible-strip-study)
- [Existing channel crack · elastic driving energy](#channel-crack-energy-study)
- [Infinitesimal wrinkle onset of an elastic film on a half-space](#elastic-wrinkle-onset-study)

<a name="paper-dimensional-strain-study"></a>

## Paper dimensional strain: detached two-state comparison

Open **Scientific Atelier → Paint Film Lab → Paper dimensional strain** to compare declared gauge lengths or matched planar coordinates for the same paper region in two states. The worksheet calculates only from entered values, without measuring or inferring data from the canvas or applying results to paint, paper, layers, material or curing. Lateral Paper Transport, shrinkage/restraint, bending and strip adhesion remain separate.

<a name="paper-dimensional-strain-study--research-context-and-boundary"></a>

### Research context and boundary

- Vonk, Peerlings, Geers and Hoefnagels, *Effect of restrained versus free
  drying on hygro-expansion of hardwood and softwood fibers and paper
  handsheet*, Cellulose 30 (2023), 11135–11156,
  [DOI 10.1007/s10570-023-05473-5](https://doi.org/10.1007/s10570-023-05473-5)
  and [author-institution version of record](https://pure.tue.nl/ws/portalfiles/portal/314722620/s10570-023-05473-5.pdf).
  The sheet-scale experiment (pp. 11139–40, Figure 2) derives in-plane
  deformation through image correlation with linear shape functions.
  It explicitly addresses distortions from out-of-plane deformation.
  Its separate fibre-scale measurements include directional and shear
  strains and demonstrate the complexity of moisture-dependent responses.
- Vonk, Geers and Hoefnagels, *Full-field hygro-expansion characterization
  of single softwood and hardwood pulp fibers*, Nordic Pulp & Paper
  Research Journal 36(1) (2021), 61–74,
  [DOI 10.1515/npprj-2020-0071](https://doi.org/10.1515/npprj-2020-0071).
  The author-institution and publisher abstract describe principal
  quantities computed from measured strain fields, distinguishing
  direction of deformation from assumed fibre alignment.

Menrva transfers the ideas of separating measured gauge directions,
axis-independent principal quantities and the need for consistent
in-plane measurement. No source measurements, image-correlation
algorithm, fibre constitutive law, moisture uptake model, laboratory
protocol, institutional specimen data, or conservation treatment is
embedded. The three-point affine calculation and optional held-out
fourth point are original local dimensional arithmetic, not the
published GDIC apparatus or full-field technique. The user must supply
already-obtained measurements and their context; the app does not
recommend a way to expose, condition or treat an actual artwork.

<a name="paper-dimensional-strain-study--input-and-custody"></a>

### Input and custody

- Independent gauge lengths mode: two measured positive lengths before
  and the corresponding two after. Separate explicit units per state,
  micrometres, millimetres, centimetres, metres or inches (25.4 mm).
  Gauges not assumed orthogonal; area, shear, principal directions and
  rotation are **not** inferred from two length changes.
- Matched coordinates mode: three exact matching fiducials O/A/B in
  consistent Cartesian handedness before and after, again separate
  units per state. Their two vectors from O establish the local reference
  and target frames. If a fourth independent point D is supplied,
  it must be present in both states and distinct from every fitted
  point; it is **not** used to fit the affine map. User declares the
  specimen, axes, correspondence and measurement context. Do not infer
  machine/cross direction or fibre orientation from coordinates alone.
- Moisture is optional. If supplied, both percentages must use one
  explicit basis: ambient RH (0–100), water / dry material mass
  (0–1000, application bound), or water / total sample mass (0–<100).
  These are distinct; the app does not convert them, infer RH-to-moisture
  sorption or make equilibrium assumptions. Endpoint secants describe
  the pair, not a causal, fitted, reversible or equilibrium coefficient.
- No initial measured constants. A specifically clicked synthetic
  example is entirely invented and retains the NOT measured designation
  on edit. Cleared data starts a new user-declared record. Blank, nonfinite
  and nonzero-underflowed decimal text is refused. Units change the
  interpretation of raw values, not the input text. Oversized UI edits
  retain previous text atomically, without truncation and with result
  invalidation.
- Geometry, active unit, moisture basis/values, witness, mode and
  provenance changes invalidate the report and its copy action. The
  copy receipt includes the exact raw source strings, units, declarations,
  synthetic/entered origin and derived quantities. Page navigation and
  unrelated virtual-example reset retain this local dimensional study;
  its own Clear action starts a blank one.

<a name="paper-dimensional-strain-study--arithmetic-and-admission"></a>

### Arithmetic and admission

Lengths are normalized to mm, with engineering strain (L1-L0)/L0 and
stretch L1/L0. Coordinates are differenced in the entered units first
then converted to mm. For source vectors a,b and corresponding
target vectors a',b', the orientation-preserving map is

    F = [a',b'] [a,b]^-1
    C = F^T F
    E = (C-I)/2.

Translation cancels. E_xx, E_xy, E_yy (tensor shear, not doubled
engineering shear) are in the declared original frame. Rigid rotation
of the target left-multiplies F and leaves C, E and principal stretches
unchanged. Triangle-area ratio J equals det(F) mathematically and is
computed from original oriented triangle area ratios.

For orientation-preserving F, the greater singular stretch is
one half of the sum of hypot(F00+F11, F10-F01) and
hypot(F00-F11, F10+F01). The lesser is J/larger, avoiding subtraction of
near-equal large values. A tiny admitted numerical near-isotropic
reversal is sorted, preserving the computed product. Principal Green
strains are (stretch²-1)/2. Major axis is half atan2(2Cxy,Cxx-Cyy)
modulo pi in the original frame and withheld where relative stretch gap
is at most 1e-10. Proper polar rotation is relative to the entered
coordinate frames; the shape diagram aligns origins but retains this
rotation. A different frame orientation does not prove actual specimen
rotation.

A fourth point D is predicted by F applied to its source-relative
coordinates, then compared with actual target-relative coordinates.
Report the residual vector, its mm norm and norm / larger after gauge.
A zero residual of one witness cannot establish global affinity,
correct registration, absence of projection distortion, or uncertainty.

Numerical bounds: lengths 0.0001–1,000,000 mm, absolute coordinates at
most 1,000,000 mm, all finite. Additionally require coordinate gauge
size at least max(0.0001 mm, 1e6 * binary64 epsilon * maximum absolute
coordinate scale); this limits subtraction conditioning, not experimental
uncertainty. Both triangle absolute sine at least 0.001 and ratio of
larger to smaller gauge at most 1000. Refuse opposite handedness and
gauge/principal stretches outside 0.001–1000. These are application
admission bounds, not paper mechanics or laboratory accuracy limits.

If a common moisture basis is supplied, endpoint gauge strain secants
are 100*(engineering strain)/(after percentage-before percentage)
in strain percent per percentage-point change. An equal or nearly
equal difference below 1e-8 pp does not produce a secant. Direction,
reversibility, causal response, environmental equilibration, sample
water content and out-of-plane strain remain unknown. No physical
prediction, recommendations, chemical law or material calibration.

<a name="paper-dimensional-strain-study--acceptance"></a>

### Acceptance

Core tests cover mixed length units, pure translation/rotation
objectivity, diagonal stretches, nonorthogonal/sheared/rotated coordinate
frames, area ratio, handedness and singular/near-collinear refusal,
extreme coordinate precision guard, unknown shear/area in length-only
mode, optional unfit fourth-point residual, moisture basis validation
and equal/tiny/negative moisture changes. Native-source controls test
blank and explicit synthetic input, actual text edits, unit selection,
mode switch, optional witness, stale copy invalidation, exact copy,
reflection refusal and Clear. The outer Film Lab fixture keeps the
dimensional result through navigation/virtual reset while actual virtual
paper transport resets separately. Native software qualification is
required; none of these tests establish physical measurement fidelity.

<a name="oil-shrinkage-restraint-study"></a>

## Paint Film Lab — shrinkage and restraint

In **Scientific Atelier → Film Lab → Shrinkage / restraint**, compare four arrangements for the same virtual film and chosen preferred free strain: unsupported, floating bonded backing, finite frame spring and exact restrained length. A freely contracting film need not develop elastic force; a bonded film may retain nearly all its length while storing tensile energy. A backing that contracts more strongly can instead compress the film.

Film and backing stiffness, thickness and preferred strain are independent
controls. Negative preferred strain represents contraction, positive
expansion. Change the virtual backing's preferred strain, or match it to
the film; separately set a virtual spring stiffness and reference strain.
A zero spring is the floating bonded limit, not an infinitely rigid frame.
The fraction is an explicit proportion of the two preferred strain inputs;
it does **not** advance time, change chemistry or scale the separate
reference strain of the frame. Nonzero frame reference can load the film
even when the preferred-change fraction is zero. Reset restores the
synthetic default in this study, not a painting or brush.

The same-scale length diagrams magnify strain by a fixed factor of four,
with original reference end markers. Row values report the actual model
strain, separate preferred and elastic strains, signed stress and axial
resultant, and the frame's signed balancing force and stored energy. A
positive stress is tension, a negative one compression. Hover reveals
more numerical precision when a displayed decimal rounds a small value.
Colors distinguish plot roles rather than material identities.

<a name="oil-shrinkage-restraint-study--independent-virtual-model"></a>

### Independent virtual model

This is a small-strain, uniform, one-dimensional linear-elastic comparison
with perfectly bonded film and backing. There is no bending, transverse
contraction, slip, plasticity, viscoelastic stress relaxation, localized
fracture, delamination, creep, discrete pigment or binder, material loss,
chemical reaction, actual pressure or real-paint calibration. Neither this
model nor its synthetic bounds are a conservation/treatment recommendation.

For a layer with positive virtual stiffness E, positive virtual thickness
h, and signed natural strain a, define axial rigidity k = E h. All attached
layers share actual axial strain e. A finite frame with stiffness K and
reference strain a_r is a third spring of energy K(e−a_r)²/2. The total
energy per virtual reference area for a bonded pair is

    U(e) = [k_f(e−a_f)² + k_s(e−a_s)² + K(e−a_r)²] / 2
    e = (k_f a_f + k_s a_s + K a_r) / (k_f + k_s + K)
    N_i = k_i (e−a_i), stress_i = E_i (e−a_i)

A genuinely standalone film omits its backing (not a fictitious zero-thickness
material). A free frame has K=0. A fixed constraint instead imposes e=a_r
exactly and its balancing reaction is −(N_f+N_s); since the ideal fixed
constraint has no modeled spring stiffness, no frame elastic energy is
ascribed to it. Actual layer/finitely elastic spring energies are always
nonnegative. The model independently reports signed force balance up to
floating-point roundoff rather than clipping compression or inferring
force from a displayed rounded length.

The implementation evaluates each elastic mismatch via weighted pairwise
preferred-strain differences. This avoids losing small stresses from
subtracting two almost equal rounded displayed strains, also preserving
an exactly shared preferred strain or a freely contracting film. The
energy is computed directly as a sum of squares. For unchanged input
parameters and unconstrained/finite-spring equilibrium,
U(e+d)−U(e)=(k_f+k_s+K)d²/2. No monotonic-time behavior is claimed under
external parameter changes, which can do work on the model.

All setup components are validated independently: finite E in [1/16,64],
h in [1/16,16], each preferred/reference strain in [−0.05,+0.05], finite
spring stiffness in [0,4096], chosen fraction in [0,1]. These are virtual
admission limits, not physical measurements. Inputs are admitted before
scaling, so zero fraction cannot conceal invalid preferred strain.
Only O(1) computations per row are required. No document, layer, brush,
profile, pigment database, cure history, wet inventory, GPU image or
file owner is reachable from this experiment.

<a name="oil-shrinkage-restraint-study--research-basis-and-limitations"></a>

### Research basis and limitations

- Janas et al. (2022), [Shrinkage and mechanical properties of drying oil
  paints](https://doi.org/10.1186/s40494-022-00814-2), Heritage Science
  10:181; pp. 3–8 in the [authors' institute
  copy](https://ikifp.edu.pl/wp-content/uploads/2022/11/c24220e3821157528ab5c59e7b249784.pdf).
  Measurements in aged samples show that shrinkage and mechanical behavior
  differ between individual formulations. Their cumulative contraction
  estimates came from film/substrate deflection and elastic properties,
  not a general free-strain versus drying-time curve. Very brittle specimens
  had substantial measurement uncertainty.
- Mecklenburg, Tumosa and McCormick-Goodhart (1994),
  [Investigation into the deterioration of paintings and photographs using
  computerized modeling of stress development](https://cool.culturalheritage.org/jaic/articles/jaic33-02-007.html),
  JAIC 33(2):153–170. Sections 1–3 distinguish dimensional restraint from
  internal stress and emphasize material-specific, rate- and environment-
  dependent mechanical measurements.
- Janas et al. (2024), [Fracture toughness of aged oil
  paints](https://doi.org/10.1186/s40494-024-01224-2), Heritage Science
  12:103. Measured opening-mode toughness varies within and among aged
  samples. A virtual stress value does not identify fracture or its path.
- Bury and Bratasz (2024), [Development of craquelure patterns in paintings
  on canvas](https://doi.org/10.1186/s40494-024-01493-x), Heritage Science
  12:375, studied spatial stresses and cracking of a specific multilayer
  finite-element model; such edge transfer and crack saturation cannot be
  represented by this uniform axial comparison.

These works motivate separating preferred contraction, restraint and
mechanical properties. No physical specimen data or experimentally fitted
parameter is bundled with this comparison. The synthetic default
(E_f=4, h_f=1, a_f=−0.02; E_s=12, h_s=1, a_s=0; K=8, a_r=0;
fraction=1) is solely an inspectable mathematical fixture in model
units. It must not be associated with a pigment, oil, real paint age,
canvas preparation or the current Oil Curing/Wet Material modes.

<a name="anisotropic-moisture-restraint-study"></a>

## Anisotropic moisture strain · four flat restraints

Open **Scientific Atelier → Film Lab → Anisotropic moisture restraint** to compare four ways of restraining a flat virtual orthotropic sheet in its two normal in-plane directions. The calculation separates preferred hygroscopic strain from elastic mismatch and signed trial stress. This worksheet does not simulate paper manufacture, moisture uptake, drying paint, cockling, curling or fracture, and offers no conservation advice.

<a name="anisotropic-moisture-restraint-study--research-justification-and-limitations"></a>

### Research justification and limitations

The existing Paper dimensional strain worksheet calculates measured
gauge/coordinate changes but explicitly infers no constitutive law or
force. Shrinkage / restraint studies a uniform one-dimensional
film/backing/frame; it does not include transverse Poisson coupling.
The finite uptake and lateral paper studies conserve prescribed carrier
stock but do not compute mechanical response. The present worksheet
changes none of these and does not transfer their virtual carrier
inventories into a paper moisture measurement.

[Bosco, Peerlings and Geers (2017), A micro-mechanical modelling study
of drying restraint effects on the hygro-mechanics of paper sheets](https://pure.tue.nl/ws/portalfiles/portal/75405902/BoscoPeerlingsGeers.pdf),
§2.2 Eqs. 1–4, explicitly separates hygroscopic and elastic normal
strain and uses the anisotropic elastic compliance. It uses the wet
mass fraction of water and a local linear reference hygroscopic
response. Their actual fibre/bond network, homogenization, activation
and micro-buckling are not implemented. They note that a sheet-level
stress-free condition can conceal local residual stresses in fibres.

[Pulkkinen et al. (2009), Hardwood fibre morphology and
hygroexpansivity of paper](https://bioresources.cnr.ncsu.edu/BioRes_04/BioRes_04_1_0126_Pulkkinen_HW_Fiber_Morphol_Hygroexpan.pdf),
pp. 129–130, independently measured dimensions and moisture and
observed approximate linear reversible behavior over a lower-moisture
interval of their samples, but nonlinear, irreversible behavior on
higher humidity exposure. Their actual moisture convention, materials,
intervals and fitted coefficients must not be silently transferred to
this different virtual model.
[Erkkilä et al. (2015), Hygro-elasto-plastic model for planar
orthotropic material](https://doi.org/10.1016/j.ijsolstr.2015.02.001)
examined anisotropy, moisture/shrinkage and buckling under different
drying constraints. It motivates separating direction and restraint,
not treating one constant modulus or local linear strain as a
prediction of buckling or permanence. The measurements and
formulation-dependent material laws are not bundled here.

<a name="anisotropic-moisture-restraint-study--exact-domain-and-normal-plane-stress-comparison"></a>

### Exact domain and normal plane-stress comparison

Assume a homogeneous, flat, stress-free reference patch with two
orthogonal material axes X/Y, unchanged material moduli over an
explicitly declared local reversible interval, uniformly prescribed
moisture change, only normal in-plane stress and strain, no applied
shear or out-of-plane loading. The actual worksheet constrains the
geometry to remain planar. No complete three-dimensional orthotropic
tensor, shear modulus or plate stability calculation is implied.
Signs are tension-positive normal stress, extension-positive strain.

Let χ be water mass divided by total wet mass, **not relative humidity**
or water divided by dry solids mass. Declare two endpoints of χ
in basis points /10000, both in 0..2500, with absolute difference
at most 500 (five percentage points). These are numerical virtual
limits, not a claim that a real paper is linear in that range.
Independent normalized Young moduli Ex,Ey are Q10 in [1/16,64] of an
unassigned reference modulus. The two nonnegative hygroscopic
expansion coefficients βx,βy and Poisson coefficient νxy are Q10
in [0,1]. The derived νyx is determined by normal-compliance
reciprocity, not separately authored:

```text
a_x = βx (χ_after − χ_before)
a_y = βy (χ_after − χ_before)
delta = total strain − preferred strain a
ν_yx/Ey = ν_xy/Ex
delta_x = σx/Ex − ν_yx σy/Ey
delta_y = σy/Ey − ν_xy σx/Ex
D = 1 − ν_xy ν_yx
energy density = (delta_x σx + delta_y σy)/2
```

Positive moduli and reciprocity give the symmetric normal compliance.
Positive D is required for positive elastic energy in the normal
block; an intentionally conservative **numerical margin D≥1/16**
is required here to avoid the nearly singular model. Negative authored
Poisson ratios are outside this deliberately restricted worksheet;
orthotropic Poisson coefficients need not obey an isotropic
three-dimensional 0.5 bound. This normal block is not an admission
test of the entire physical material tensor.

The four independent rows impose zero total strain in fixed directions
and zero normal stress in free directions. With the common a=(ax,ay):

```text
free both:   e=(ax,ay),     δ=(0,0),          σ=(0,0)
fixed X:     e=(0,ay+νxy ax), δ=(-ax,νxy ax), σ=(-Ex ax,0)
fixed Y:     e=(ax+νyx ay,0), δ=(νyx ay,-ay), σ=(0,-Ey ay)
fixed both:  e=(0,0),      δ=(-ax,-ay),
             σ=(-Ex(ax+νyx ay)/D, -Ey(ay+νxy ax)/D)
```

The singly fixed rows reveal a transverse Poisson response in a free
axis; the common preferred strain is not the actual geometric change
there. Zero normal stress in the ideal free direction is maintained
exactly. The fixed-axis constraint exerts the corresponding mechanical
boundary traction, but no total work history or dissipated energy is
calculated. The energy is normalized by the unassigned reference modulus
(stress unit), not a real joule density or a chemical reservoir.

The small-strain restriction is placed on all preferred, elastic and
total normal strains across the complete comparison: no magnitude
may exceed 1/20. With nonnegative β and ν and common signed moisture
change, the largest two magnitudes lie in the free axes of the singly
fixed cases. The exact integer inequalities 20 |d| (by Q+n bx) ≤
Q (10000) Q and 20 |d| (bx Q Ex_q + n Ey_q by) ≤
Q (10000) Q Ex_q, where d is signed endpoint difference in basis
points and n is the authored Q10 Poisson coefficient, admit those
maxima without floating-rounding threshold errors. The normal margin
has an exact integer gate 16 n² Ey_q ≤ 15 Q² Ex_q. All source bounds,
including compliance, are checked even if moisture difference is zero.
Elastic offsets are evaluated directly, rather than lost by
subtraction of nearly equal rounded lengths. The result is checked by
substitution into the normal compliance and nonnegative energy,
without clipping any admitted response. No unstable near-singular source,
outside-domain strain or incomplete comparison silently replaces a
previous evaluated result.

Diagrams magnify actual signed total normal strain ×4 on the same
reference unit square and isotropic scaling. The default normalized
virtual example Ex=8,Ey=4, βx=1/4,βy=1/2,νxy=1/4, χ:0.05→0.07 yields
νyx=1/8,D=31/32; preferred strains (0.005,0.01), X-fixed free Y strain
0.01125, Y-fixed free X strain 0.00625. The two fixed-axis trial
stresses are −8/155 and −36/775 (normalized). Reversing only the
moisture endpoints reverses stress and strain and preserves elastic
energy in this reversible model. This is a mathematical example, not
representative of a named paper or tested art medium.

A refused draft retains the previously evaluated material inputs and
all four results. Copy returns exact authored integer endpoints and
coefficients with shortest round-trip floating numerical results,
including axis-specific stress and energy, independent of pending
edits. Compressively stressed flat rows are conspicuously identified
as trial states. Actual sheets can leave the assumed flat shape under
compression; this model cannot predict whether they will. It does
not report a crack/buckle threshold or physical treatment guidance.

<a name="anisotropic-moisture-restraint-study--prerequisites-before-actual-moisture-mechanical-simulation"></a>

### Prerequisites before actual moisture-mechanical simulation

Measure the specimen's actual wet/dry-mass convention, moisture
sorption curve and transport history, X/Y constitutive properties and
their moisture dependence, reversibility over the specific interval,
shear and thickness properties, residual strain, through-thickness
gradients, actual boundary constraints and dimensional histories.
Validate the actual sheet's free and restrained responses and
out-of-plane stability independently. Fibre network stress, plasticity,
viscoelasticity, creep, mechanosorption, dried-in strain release and
changes of bonding require separate evidence. A spatial coupled
model must account for water mass, transport/evaporation and mechanical
work/energy separately. None of those properties follows from brush
color, artwork metadata, a pixel or a virtual ground inventory.

<a name="through-thickness-curl-study"></a>

## Through-thickness strain · free curl and flat restraint

Open **Scientific Atelier → Film Lab → Through-thickness curl** to examine three prescribed one-axis preferred strain profiles in a homogeneous virtual sheet. Two share identical preferred-strain averages in each depth half but differ in curl and elastic mismatch; the third is a uniform-mean control. Compare each free to bend with the sheet held flat but free to extend axially. This detached static small-strain beam comparison cannot describe actual wetting, strength, cockling, treatment or damage.

<a name="through-thickness-curl-study--primary-evidence-and-distinct-scope"></a>

### Primary evidence and distinct scope

[Dave et al. (2024), Accuracy of hygro-expansive curl predictions for
paper sheets based on homogenised 2D and 3D network representations](https://doi.org/10.1016/j.euromechsol.2024.105339),
[authors' institution full text](https://research.tue.nl/files/347513771/1-s2.0-S0997753824001190-main.pdf),
§2.3 and §2.4.4 equations 9–12, compared linear and piecewise constant
through-thickness moisture changes matched in the two half-thicknesses.
They derived the curvature from an Euler–Bernoulli homogeneous beam,
with the two-band free curvature three quarters of the linear value;
the linear preferred-strain field can be accommodated without stress,
while the discontinuous one cannot. Their source paper separately
compared actual computational fibre networks against that simple
continuum prediction. They report substantial disagreement when
effective material properties are inaccurately homogenized. Their
network, fibre properties, moisture loading and estimates have not
been incorporated into this worksheet.

[Bosco et al. (2018), On the role of moisture in triggering out-of-plane
displacement in paper: From the network level to the macroscopic scale](https://www.sciencedirect.com/science/article/pii/S0020768317301567)
examined through-thickness gradients, manufacturing history and
irreversible strain. [Erkkilä et al. (2015), Hygro-elasto-plastic model
for planar orthotropic material](https://doi.org/10.1016/j.ijsolstr.2015.02.001)
studied mechanical restraint, anisotropy and buckling, none of which
can be determined completely by this uniform axial bending exercise.

The existing Curvature study is gradient-energy liquid redistribution,
Specimen bending is a specific dimensional inverse calculation for an
entered coating specimen, and Anisotropic moisture restraint explicitly
omits bending. The present virtual study isolates through-thickness
variation of preferred axial strain and the possible release of normal
elastic energy by allowing curvature. It does not replace or feed
into those other owners.

<a name="through-thickness-curl-study--exact-normalized-two-profile-model"></a>

### Exact normalized two-profile model

Take one unit reference full thickness h, with normalized coordinate
z∈[-1/2,+1/2], bottom negative and top positive. Choose virtual
positive modulus E in Q10 of an unassigned positive reference
modulus, and bottom/top **half-averaged** signed preferred strain
a_b, a_t in microstrain (per million). These are prescribed strain
values, not RH, water contents, expansion coefficients or endpoint
strain values. Let m=(a_b+a_t)/2 and d=a_t−a_b. The uniform mean
control has preferred strain a(z)=m. Compare two distinct profiles with
exactly the same two half means:

```text
linear:      a(z)=m+2 d z
two-band:    a(z)=m + (d/2) sign(z)
```

The two-band interface has distinct one-sided values at z=0.
The linear surface values are m±d and can be more extreme than either
entered half-average. The actual axial strain is constrained by the
beam assumption to remain continuous and affine, e(z)=e0+k z,
where k is curvature times reference thickness. Elastic offset δ=e−a,
normalized axial stress σ=Eδ. For axial-free trials ∫σ dz=0,
hence e0=m for all profiles. To minimize elastic energy:

```text
N = ∫ σ dz
M = ∫ σ z dz
U = (E/2) ∫ δ² dz
```

Free bend imposes M=0, held flat imposes k=0 and requires a balancing
holding moment −M. N and M are respectively normalized by the
reference modulus times h and reference modulus times h². U is
elastic energy of the cross-section per unit reference in-plane area,
normalized by reference modulus times h. No physical unit or
thickness is assigned. Exact derived comparisons are:

- Uniform mean: k=0, σ=0, U=0 in either trial.
- Linear free: k=2d, σ=0, U=0. Linear flat: M=−Ed/6, U=Ed²/6.
- Two-band free: k=3d/2, U=Ed²/32, and at bottom, lower
  interface, upper interface, top the elastic offsets are
  [−d/4,+d/2,−d/2,+d/4]. The two stress values at the interface
  may jump, while total strain is continuous. Two-band flat:
  M=−Ed/8, U=Ed²/8.

The program independently integrates the four exact endpoint samples
over two half-intervals. If their normalized stresses are s0..s3,
N=(s0+s1+s2+s3)/4 and M=(−2s0−s1+s2+2s3)/24. An affine
offset's square integrates to (x²+xy+y²)/6 on a half interval; summing
both and multiplying by E/2 gives exact integrated energy. No
simulated energy release or external work history is calculated. The
free and held-flat trial must have exactly zero axial resultant; free
moment must be exactly zero. The held-flat reaction is −M. Free
elastic energy cannot exceed the held-flat energy. These are the
static mathematical equilibrium and minimum-energy invariants, not
physical dissipation or a crack threshold.

All classifications and receipts use bounded signed integer fractions;
no rounding threshold selects a regime. Modulus is 1/16..64, each
authored half mean ±50000 microstrain. Every preferred, total and
elastic strain endpoint in *both* profile halves is admitted only
within ±5%, including the extrapolated linear surface values. This
bounds all affine segments and explicitly admits both sides of the
discontinuous profile. The displayed reference span is 16..64 full
thicknesses. The linear free curvature is the greatest absolute
curve; for this local beam sketch use the linearized slope gate
|d| times span ≤1/8, with d a fraction. Both endpoints and all
source ranges are checked before replacing a loaded evaluation. These
are deliberately restricted virtual/model ranges, not experimental
criteria that guarantee an actual sheet stays flat or elastic.

The diagram is a centerline sketch, not physical geometry at large
rotation. In normalized reference longitudinal coordinate x, choose
midpoint displacement and slope zero. With the sign used for the
strain gradient, w/h=−k x²/2, so the end deflection fraction is
−k span²/8. All sketches use a common span/scale with vertical
deflection shown ×4 only for legibility; the separate mean axial
strain is reported, not embedded in the sketch's horizontal scale.
The reference horizontal line is the held-flat centerline. No actual
paper length, radius or thickness follows from this normalized ratio.

Illustrative default a_b=.001,a_t=.003, E=8, span=32; m=d=.002.
Free curvature linear 1/250, two-band 3/1000; free energies 0
and 1/1000000. Held-flat moments −1/375 and −1/500 and bending
holding moments of opposite sign. Exact energies 1/187500 and
1/250000 respectively. Reversing only top/bottom swaps curvature
and moment signs, retaining energies; equal half means leave all
stress and curvature zero. The evaluated source and complete exact
fraction results remain frozen until a fully valid comparison is
admitted; Copy exports each profile and branch, both interface-side
samples and moment, energy and integrated resultants, not an edited draft.

<a name="through-thickness-curl-study--requirements-before-real-coupling"></a>

### Requirements before real coupling

Measure the actual through-thickness moisture history and moisture
convention, dimensions, effective modulus and preferential strains
versus moisture and direction, initial stored stress, shear, bending,
out-of-plane geometry, drying history and restraint. Validate actual
measured curvature and stress evolution independently for specified
material, environment and boundary conditions. A realistic
two-dimensional sheet requires coupled membrane and bending
constitutive behavior, nonlinear rotations where appropriate,
buckling/crease/contact behavior, and moisture transport with
conservation and physical time; irreversible and viscoelastic
response may be important. Neither RGB, pigment label, brush strength
nor a virtual carrier ledger identifies those quantities. No artwork
or other science study can be modified by this worksheet.

<a name="oil-specimen-bending-calculation"></a>

## Film Lab — specimen bending (inferred dimensional calculation)

Open **Scientific Atelier → Film Lab → Specimen bending** for a dimensional calculation independent of the hypothetical Shrinkage / restraint worksheet. All eight numerical inputs are blank initially. Supply measurements appropriate to the actual specimen:

- Deflection magnitude (h), in the shrinkage-oriented coated-specimen
  measurement configuration of the paper, not an arbitrary signed image
  displacement.
- Contact span (L), substrate thickness (t), coating thickness (c).
- Substrate modulus (E_s), coating modulus (E_c).
- Apparent Poisson ratios (ν_s) and (ν_c), dimensionless.

Each length has its own µm/mm/cm/m unit selector; modulus uses Pa/kPa/MPa/GPa.
A unit selection changes the interpretation of the existing typed number,
not its saved digits. Use a decimal point or scientific notation. Optional
single-line specimen provenance can record a source, identifier or conditions.
User-entered numbers and provenance are **not independently verified**.

Select **Calculate specimen**. The receipt shows normalized inputs, both
separate stress terms, inferred internal coating stress in MPa, inferred
shrinkage as a dimensionless fraction and percent, and diagnostic ratios
and notices. **Copy specimen calculation receipt** retains supplied strings
and units, normalized values with extra numerical precision, source DOI,
provenance and notices. Extra numerical digits do not establish measurement
precision or uncertainty. Changing any field, unit or provenance invalidates
the previous receipt until explicitly recalculated.

Only on the explicit **Load synthetic example (NOT measured)** action are
synthetic numbers filled in. They are invented for checking the arithmetic,
not properties of an oil, substrate or specimen in the literature. Editing
the example leaves its synthetic-derived label intact. To start a separate
user-entered specimen choose **Clear specimen and receipt**. Navigating to
other Film Lab pages, including resetting the *virtual examples*, preserves
the separate specimen and its current receipt while this lab remains open.

<a name="oil-specimen-bending-calculation--exact-published-equations"></a>

### Exact published equations

The mathematical source is Janas et al. (2022), *Shrinkage and mechanical
properties of drying oil paints*, Heritage Science 10:181,
[DOI 10.1186/s40494-022-00814-2](https://doi.org/10.1186/s40494-022-00814-2).
The [authors' institute-hosted full paper, pp. 3–4](https://ikifp.edu.pl/wp-content/uploads/2022/11/c24220e3821157528ab5c59e7b249784.pdf)
gives the deflection-based equation followed by a conversion from stress
to cumulative inferred shrinkage. With the paper's symbols:

    S = h E_s t³ / [3 L² c(t+c)(1−ν_s)]
      + h E_c(t+c) / [L²(1−ν_c)]
    ε (%) = S(1−ν_c) × 100 / E_c

The application keeps **both** published terms rather than replacing
them with a thin coating approximation. Lengths are converted to mm and
moduli to MPa. It evaluates the same expression via dimensionless ratios
(h/L), (t/L), (t/c), (t/(t+c)), and ((t+c)/L); a common scale
factor in all four lengths cancels exactly in the mathematical equation.
Stress has modulus units; shrinkage fraction is (S(1−ν_c)/E_c), and
the explicitly labeled percent is 100 times the fraction. The sign convention
is a nonnegative magnitude for the paper's shrinkage arrangement. Negative
entered deflection is refused, not silently converted to a magnitude or
interpreted as a different measurement setup.

The synthetic demonstration has h=0.2 mm, L=20 mm, t=0.4 mm, c=0.1 mm,
E_s=2500 MPa, E_c=1000 MPa, ν_s=0.30 and ν_c=0.25. Both stress terms are
16/21 and 1/3 MPa respectively; their sum is 23/21 MPa, and inferred
shrinkage is 23/28000 as a fraction or 23/280 percent. These are
**synthetic** test values; no measured paint parameters or specimen
records are bundled.

<a name="oil-specimen-bending-calculation--admission-arithmetic-limits-and-honest-qualification"></a>

### Admission, arithmetic limits and honest qualification

All values must be finite and admitted independently. Positive lengths
are supported in [10⁻⁹, 10⁶] mm; deflection may also be exactly zero.
Moduli must be [10⁻⁶, 10⁶] MPa. Both apparent Poisson ratios must be
strictly between −1 and +1, preventing a zero or sign-reversing denominator.
Deflection and combined thickness must each be smaller than the contact
span; a ratio of either to span at or above 0.1 is visibly flagged. These
are explicit *application* numerical and geometry guards, **not** validated
bounds or accuracy criteria stated by the authors. Zero deflection
cannot mask an invalid or missing material property; overflowing and
unrepresentably small converted inputs are refused rather than clamped.
The bounded constant-time calculation allocates no specimen-size arrays.

The paper reports one apparent Poisson ratio of 0.6 in Table 2, so the
algebraic calculation admits it rather than falsely treating the paper's
reported value as missing. A supplied ratio at or above 0.5 is explicitly
flagged as failing to establish the properties of a stable isotropic
linear-elastic material; only the arithmetic, not its physical validity,
is asserted. A high ratio to span likewise requires checking the source
measurement geometry.

The source experiment involved naturally aged paint specimens and used
coating/substrate deflection together with elastic and Poisson measurements
to infer contraction. Its tensile-test conditions, apparent material
properties and specimen uncertainty matter (paper pp. 3–6). Importing its
reported modulus or shrinkage entries alone cannot reconstruct a specimen
deflection measurement. The authors identify substantial uncertainty for
small elongations of some brittle specimens. The application does not
supply the experimental geometry or validate that the user's specimen
and test protocol meet the method's assumptions. It is not certified
against an ASTM test standard, and does not predict fatigue, cracking,
delamination, deformation of a whole painting, physical curing time, age,
safe handling, material recipes, or any response of a Menrva paint layer.

No artwork, brush, pigment selection, spectral palette, retained material,
chemical timeline, other virtual study, file or measurement instrument is
read or changed by this calculator. The paper and calculated relation are
cited for transparent reproducibility, not a claim of material calibration.

<a name="finite-ramp-relaxation-study"></a>

## Finite-rate tension and held-strain relaxation

Load two independent histories for an initially relaxed, one-mode standard linear solid in Film Lab. Finite-rate loading and subsequent relaxation make time history explicit, unlike static shrinkage, anisotropic moisture restraint, specimen bending and curl. Thixotropy, by contrast, changes a virtual structure-dependent flow property rather than modeling linear tensile memory. The canvases, brush and other models remain independent.

<a name="finite-ramp-relaxation-study--evidence-and-domain"></a>

### Evidence and domain

* Lin, Chen, Lin and Chang (2022), [Constitutive Equations for Analyzing
  Stress Relaxation and Creep of Viscoelastic Materials Based on
  Standard Linear Solid Model Derived with Finite Loading Rate](https://doi.org/10.3390/polym14102124),
  section 2.2, equations (1), (3)–(6). The finite loading ramp, rather
  than a sudden step, is part of the state determining the start of
  relaxation. Here only the ordinary single exponential is used,
  not the paper's empirical stretched-exponential fit.
* Hagan, [Applied Mechanics and the Structural Treatment of Paintings
  on Canvas](https://www.getty.edu/publications/conserving-canvas/i-history/2/),
  sections “Stress Relaxation” and “Time-Temperature Superposition,”
  figures 2.3–2.4. Measured artist-paint specimens show relaxation after
  fixed-strain loading, and their histories and conditions matter.
  Hagan et al. (2009), [Tensile properties of latex paint films with
  TiO2 pigment](https://doi.org/10.1007/s11043-009-9076-y),
  document more general time- and condition-dependent responses.
  Hagan (2017), [Thermo-mechanical properties of white oil and acrylic
  artist paints](https://doi.org/10.1016/j.porgcoat.2016.10.019),
  establishes why a single universal paint stiffness or failure rate
  cannot be inferred.

The virtual model assumes uniform, uniaxial tensile strain, a homogeneous
isothermal nonaging material at fixed moisture and composition, and a
linear Maxwell branch (spring in series with dashpot) in parallel with an
equilibrium spring. It begins with both strain and internal stress zero.
No actual modulus, relaxation duration, viscosity, humidity, composition,
failure criterion or creep response is inferred.

The stress unit is an unassigned reference modulus. Equilibrium modulus
Eeq and nonnegative transient branch modulus Em are integer Q10 values
divided by 1024. The former has an admission range [1/16,64], the latter
[0,64]. The final tensile strain ε is 0–10000 in millionths of length
(0–1%). The two independent ramp times R_A and R_B are Q10 of a declared
relaxation reference time, bounded to [1/16,16]; their common hold H is
Q10 in [0,16]. These are intentionally small, finite virtual numerical
ranges, not an experimentally established range of linearity for paint.
When Em=0, the time unit is only a diagram parameter and there is no
active relaxing material branch. All input gates hold even at zero strain.

<a name="finite-ramp-relaxation-study--constitutive-law-and-mechanical-ledger"></a>

### Constitutive law and mechanical ledger

Let x=t/τ and τ=η/Em when the branch is active. Let q be the transient
spring stress in the common normalized stress unit. Then
σ=Eeq ε(t)+q and dq/dx=Em dε/dx−q. During a finite constant-rate ramp,
ε(x)=ε x/R; thereafter strain stays exactly ε. Integration yields

```text
a(R) = 1 − exp(−R)
q(x) = Em ε a(x)/R                        0 ≤ x ≤ R
q(R+h) = Em ε a(R) exp(−h)/R               0 ≤ h ≤ H
σ_step_peak = (Eeq + Em) ε                 ideal instantaneous upper bound
σ_equilibrium = Eeq ε                      infinite hold limit
```

The actual ramp peak is σ(R), not σ_step_peak. The ramp-end strain,
quantity held, material and hold duration are identical in A/B. A longer
ramp lowers the transient stress at ramp end for positive ε and Em;
equal ramp durations produce identical histories. The common hold
factor exp(−H) acts on the separate admitted ramp-end states. Plot time
is elapsed since the particular loading started. No extrapolation after
the end of either recorded hold or comparison at falsely identical total
elapsed times is implied.

Mechanical energy density shares the stress reference unit. It is not a
chemical reservoir, a measured joule density, or energy required for a
real treatment. For Em>0 the recoverable amount is Eeq ε²/2 + q²/(2Em).
Dissipated power with respect to normalized time x is q²/Em. Let
F=a(R)/R and B=Em ε²; then the implementation evaluates the following
integrals, with a continuous pure elastic limit at Em=0.

```text
U_eq = Eeq ε²/2
W_ramp = U_eq + B (R − a(R))/R²
U_ramp = U_eq + B F²/2
D_ramp = B (R − a(R) − a(R)²/2)/R²
U_hold = U_eq + B F² exp(−2H)/2
D_hold = B F² (1 − exp(−2H))/2
W_ramp = U_ramp + D_ramp = U_hold + D_ramp + D_hold
```

The held strain does no additional external work. Ramp loss and hold
loss are computed independently of the energy-balance subtraction.
The implementation uses expm1 for the one-minus-exponential term and
positive finite domain bounds; zero strain, zero transient modulus
and zero hold retain exact zero where appropriate. The numerical
closure test is a roundoff allowance, not a physical tolerance or
a means of clipping a negative result.

The default virtual example Eeq=4, Em=12, ε=.005, R_A=.125, R_B=4,
H=2 yields a sudden-step bound .08 and equilibrium stress .02.
A ramp and hold end stress are .0764014867593942066 and
.0276331111855486755; B gives .0347252654166689873 and
.0219928479658991950. Ramp dissipation is approximately
1.1393541763e−5 for A and 4.7558691496e−5 for B; hold dissipation
is about 1.3011930510e−4 and 8.8692499407e−6 respectively. These are
dimensionless educational numbers, not oil or acrylic properties.
The independent high-precision reference uses a hereditary integral
and computes dissipations by external-work/branch-energy balance.
The source fixtures additionally verify exact zero loss in the elastic
control, exact zero work at zero strain, equal/reversed ramp histories,
duration admission, real plotted ramp/hold joints, refused draft
retention and real clipboard execution.

Both curves are drawn on the same linear stress and time scales from
the admitted samples, with 32 analytic intervals per phase and a marker
at each loading/hold transition. The copy receipt retains exact declared
integer provenance, decimal round-trip numerical results, each phase's
sampled strain and normalized stress, and the distinction between the
ideal step bound and actual ramp peaks. An edited or refused draft
does not replace the curves or receipt until evaluation succeeds.

<a name="finite-ramp-relaxation-study--before-using-this-for-an-actual-artist-material"></a>

### Before using this for an actual artist material

Measure stress as a function of time under known initial history,
finite strain ramps, specimen geometry and repeated fixed-strain holds
at controlled temperature, moisture and composition. Establish the
material's valid small-linear domain and the adequacy of one time
constant versus a relaxation spectrum; actual paint-age progression,
moisture/temperature changes, irreversible deformation, nonlinear
behavior and loading/unloading need separate validation. Creep (fixed
stress), free recovery, constrained swelling, cracking, damage and
chemical curing are separate boundary-value problems and not outputs
of this finite-ramp worksheet. No prediction of preservation
treatment, reworking or transport suitability is made.

<a name="oil-kendall-flexible-strip-study"></a>

## Flexible strip adhesion: detached Kendall equation calculator

The **Flexible strip adhesion** worksheet evaluates Kendall’s (1975) idealized tensile-strip energy balance using declared dimensional inputs or a deliberately selected synthetic example. No input is inferred from the painting, a pigment or adhesive name, virtual oil, a conservation assessment or an instrument.

<a name="oil-kendall-flexible-strip-study--published-arithmetic-and-units"></a>

### Published arithmetic and units

The original geometry is a thin elastic film of width b and thickness d
with Young's modulus E, separating from a rigid substrate under constant
tensile force F at angle θ. The paper's Eqs. (1) and (2) split the energy
balance into geometric work and an elastic-extension contribution. Define
T=F/b (force per strip width, N/m), K=Ed (extensional rigidity, N/m)
and A=1−cos θ. The calculation retains both terms:

    G_geometric = T A
    G_elastic = T²/(2K)
    G = G_geometric + G_elastic.

G is the modeled available energy release per interface area (J/m²,
equivalent to N/m). The article treats equality G=R as the effective
fracture-energy balance under the stated assumptions. R is not the
thermodynamic work of adhesion or a surface-free-energy measurement:
irreversible contributions and crack-speed dependence can matter.
The model also reports linear tensile strain ε=T/K and stress T/d.

For a declared nonnegative target R, the positive quadratic root can
be evaluated algebraically as T=K(√(A²+2R/K)−A). Direct subtraction is
very inaccurate when its terms nearly coincide. The implementation uses
the equivalent rationalized expression

    T = 2R / (A + √(A² + 2R/K)),  F = b T,

with explicit R=0 and A=0 branches. For small positive θ it computes
A=2 sin²(θ/2) to avoid the cancellation in 1−cos θ. Cardinal angles
0, π/2, π have exact factors 0, 1, 2.

The purely inextensible comparison omits the elastic term:
T=R/A at A>0. At θ=0 and R>0 no finite inextensible root exists, while
the full elastic equation has the mathematical limit T=√(2KR).
At θ=0 and R=0 the inextensible equation is indeterminate (every
nonnegative T satisfies it); the full elastic equation still has the
unique solution F=0. These are equation limits, not actual testing
configurations or a predicted failure mode. The fractional elastic
share is undefined when total modeled energy is zero.

<a name="oil-kendall-flexible-strip-study--admission-ownership-and-display"></a>

### Admission, ownership and display

The calculator starts with empty numbers. Width and thickness have
separate nm/µm/mm/cm/m selectors; modulus Pa/kPa/MPa/GPa; angle degrees
or radians; force µN/mN/N/kN; energy mJ/m², J/m², mN/m, N/m.
Changing units interprets the unchanged entered number, rather than
silently rewriting it. Normalization uses m, Pa, rad, N and J/m².
Zero is permitted for force, energy and angle. Blank, nonfinite, wrong
dimension, negative, underflow-to-zero from a nonzero decimal, or
outside the explicitly displayed numerical ranges is refused. The
positive nonzero minima and maxima are calculator bounds, not verified
physical-validity limits:

- length 10⁻¹²–10³ m, modulus 10⁻³–10¹² Pa;
- positive angle 10⁻¹⁵ rad through π (or explicit zero);
- positive entered force and target energy 10⁻¹⁵–10¹² N or J/m²,
  respectively (or explicit zero);
- thickness below width.

The thickness/width or calculated linear strain ratio at/above 0.1
independently triggers an explicit assumption diagnostic. The source
reports strains at most 10% in one rubber-strip verification; this
does not establish 0.1 as a universal validity limit. A relatively
large geometry/strain result is algebraic output, not evidence that a
physical strip remains linear, elastic or intact. Zero peel angle
is separately marked as the mathematical parallel-pull limit.
The number of displayed digits is not specimen uncertainty.

Forward mode uses supplied F, inverse mode uses supplied target R;
both keep the common geometry and distinct entered load/target fields.
No result is updated until explicit Calculate. Actual input, unit,
mode, provenance and synthetic-origin changes invalidate any older
receipt and copy action. A clearly named synthetic example uses
invented values; editing it never relabels it as measured. Only the
separate clear action starts a blank entered-data record. Global Reset
virtual examples deliberately preserves this dimensional record and its
current receipt, as it does the independent specimen-bending record.

The optional fixed seven-angle table uses the exact same specified
strip and load or target, changing angle alone. The geometric/elastic
bar shows actual numerical fractions (no bar for zero total). Report
copy includes entered units, normalized quantities, the mode, both
energy terms, tensile values, target if any, numerical residual and
applicable warnings/provenance. There is no simulation clock, file,
painting, or mechanical device control.

The synthetic illustration uses b=20 mm, d=100 µm, E=10 MPa and θ=90°.
F=1 N corresponds to T=50 N/m, K=1000 N/m, G_geometric=50 J/m²,
G_elastic=1.25 J/m² and G=51.25 J/m². Entering R=51.25 J/m² in inverse
mode returns the same model force to floating precision. These are
invented arithmetic test quantities, not measurements or a practical
adhesive instruction.

<a name="oil-kendall-flexible-strip-study--primary-research-and-distinct-limits"></a>

### Primary research and distinct limits

Kendall, K. (1975), [Thin-film peeling – the elastic term](https://doi.org/10.1088/0022-3727/8/13/005),
*Journal of Physics D: Applied Physics* 8, 1449–1452.
[Original paper scan](https://bdml.stanford.edu/twiki/pub/Rise/AdhesionModels/Kendall75peeling.pdf),
§2 Eqs. (1)–(2), p. 1451 distinction of fracture energy from
thermodynamic quantities, §4 verification and p. 1452 Eqs. (5)–(6).
The article considers small linear elastic strain, a rigid backing,
and effective energy that depends on crack speed in its experiment.
It compares a rubber strip peeling from glass with the model and notes
the increasing relative elastic contribution toward shallow angles.
It does not establish a conservation treatment protocol or general
paint-separation force.

This detached calculator does not model bending/transients, actual
interface geometry, residual stress, substrate compliance, viscoelastic
dissipation, stick-slip, mixed-mode fracture, an evolving crack-speed
law, material degradation, adhesion between artwork layers, a certified
peel test, or a failure/repair recommendation. Do not interpret its
numerical outputs as instructions to test, detach, clean, restore or
otherwise treat a real artwork or material.

<a name="channel-crack-energy-study"></a>

## Existing channel crack · elastic driving energy

Open **Scientific Atelier → Film Lab → Channel crack energy** to examine the steady-state opening-mode energy release of a long, isolated channel crack that already passes through a virtual film. The calculation concerns an existing crack; it does not predict nucleation, map damage, simulate a physical material or prescribe conservation treatment.

<a name="channel-crack-energy-study--why-a-different-exercise"></a>

### Why a different exercise?

Paint's free contraction may be restrained by its support. Existing
Shrinkage / restraint examines the uniform uniaxial resulting stress
and elastic energies; it cannot calculate local fracture driving
energy. The drying-skin study has fixed virtual coordinates and
evaporation/concentration but no stress field. Chemical curing and
retained wet-material transport have no admitted crack geometry,
elastic modulus evolution or fracture resistance. Their virtual
state must not silently become inputs to this different model.

[Janas et al., Shrinkage and mechanical properties of drying oil
paints (2022)](https://doi.org/10.1186/s40494-022-00814-2) measured
properties and accumulated shrinkage of aged films; different
formulations do not share one universal time-to-strain relation.
[Janas et al., Fracture toughness of aged oil paints (2024)](https://doi.org/10.1186/s40494-024-01224-2)
measured substantial variability in opening fracture properties
within and among naturally aged paint specimens.
[Bury and Bratasz, Development of craquelure patterns in paintings on
canvas (2024)](https://doi.org/10.1186/s40494-024-01493-x)
studied crack patterns in particular multilayer geometries with measured
or otherwise stated assumptions. Such geometry, defects, ageing,
fracture toughness, stress evolution, fracture paths and redistribution
are not represented by a uniform stress threshold alone.

<a name="channel-crack-energy-study--bounded-comparison-not-nucleation"></a>

### Bounded comparison, not nucleation

The single fixed geometry is an isolated straight channel through a
uniform isotropic linearly elastic film, long enough for steady-state
extension, on a thick elastically matched substrate. No crack enters
the substrate; the interface is assumed to remain perfectly bonded.
For the tensile case the classical steady-state result is
(see [Ye, Suo and Evans (1992), Thin film cracking and the roles of
substrate and interface, eqs. 4–5a, authors' institute PDF](https://suo.seas.harvard.edu/sites/g/files/omnuum4271/files/suo/files/026.pdf)
and [Mei, Pang and Huang, Influence of interfacial delamination on
channel cracking of elastic thin films (2008), eq. 1 and §2](https://doi.org/10.1007/s10704-008-9205-7),
[authors' institute PDF](https://sites.utexas.edu/ruihuang/wp-content/uploads/sites/6034/2021/03/IJF1.pdf)):

```text
G_ss = Z σ² h / Ebar = Z Ebar r² h
Ebar = plane-strain modulus E/(1−ν²)
r = σ/Ebar
```

The second paper reports Z≈1.976 at zero elastic mismatch. Our fixed
model uses that rounded coefficient as exactly 247/125 in its arithmetic.
It does not estimate Z for other substrate/film pairs, apply a measured
crack toughness, compute a crack length or assume a physical reference.
The assumption of no interfacial or substrate crack is explicit, not
a tested property of an artwork.

Declare a signed residual stress/modulus ratio r directly. This is
not a free shrinkage or imposed strain: converting an actual strain
to stress requires the actual restraint and constitutive geometry.
Use a notional positive reference modulus E_ref, length h_ref and
consistent energy per area E_ref h_ref. Then Ebar, h, G_ss and Γ in the
formula may all be expressed in normalized model units. The two films
differ only by the user-declared thicknesses A and B; the other inputs
are common. G_ss is normalized *energy release rate per crack area*,
not the entire stored elastic energy, nor released energy in time.
For positive tension compare G_ss/Γ with one, with Γ a declared
positive normalized opening fracture resistance. At zero stress
G_ss=0. Negative stress is outside this opening-mode model rather than
an equally positive drive obtained by squaring compression. The
positive tensile threshold r*_² = Γ/(Z Ebar h) is an algebraic
alternative at each thickness; under positive current tension only,
h* = Γ/(Z Ebar r²). At zero stress no finite thickness reaches
positive resistance. Values outside the admitted virtual ranges are
explicitly marked, not applied to either film.

All input and classification arithmetic is exact for the fixed
approximate model coefficient. Modulus and thickness use Q10
integers with bounds [1/16,64] and [1/16,16]. The signed stress/modulus
ratio uses basis-point integers [−500,+500] (±5%), and resistance
uses positive millionths up to 64. These bound the mathematical toy,
not measured paint. No arbitrary tolerance moves a result across
the criterion; the reduced exact fractions are stored in the copy
receipt and compared before any floating display rounding. The square
root threshold shown as a decimal is approximate, while its exact
square is retained in TSV. Neither equality nor above-threshold
status proves any crack nucleates or propagates in real materials.
Below-threshold status is not a general safety guarantee.

The illustrative default has Ebar=8, r=0.025, Γ=0.01976, h_A=1,
h_B=4. The modeled normalized drives 0.00988 and 0.03952 give
ratios 1/2 and 2; h*=2 gives exact virtual equality. At fixed
thickness/modulus, halving r quarters the drive. Refused drafts
preserve the previous admitted comparison and exact Copy; UI samples
state no real seconds or chemistry.

<a name="channel-crack-energy-study--prioritized-prerequisites-for-a-real-future-material-extension"></a>

### Prioritized prerequisites for a real future material extension

1. Admit separate actual film/support geometry, elastic/viscoelastic
   properties versus time, temperature and humidity, restrained
   free-strain history, and uncertainty with shared specimen identity.
2. Admit measured mixed-mode film, interface and substrate resistance,
   initial defects/flaw size/distribution and stress transfer. A
   long-channel equality alone cannot identify initiation.
3. Validate stress development and pre-existing crack extension
   against independent experiments of the specified material and
   geometry before any nucleation or spatial fracture simulation.
   Crack competition, multiple interactions, slip, buckling, aging,
   moisture and geometric redistribution need independent evidence.
4. Any eventual real-time reduced-order fracture/transport coupling
   would have to preserve representation of displaced material and
   explicitly account for elastic, fracture and dissipated energy.
   Do not infer its parameters from RGB, virtual curing clocks or
   pigment catalogue names. No existing painting owner is touched by
   this study.

<a name="elastic-wrinkle-onset-study"></a>

## Infinitesimal wrinkle onset of an elastic film on a half-space

Compression can destabilize an elastic film without describing a tensile channel crack. This independent Film Lab worksheet calculates a restricted elastic stability criterion. Free bending, flat stress/restraint and drying-skin mobility are separate studies; neither supplies a buckling criterion. This worksheet does not pass their virtual moisture or stresses into native paint.

<a name="elastic-wrinkle-onset-study--evidence-and-model-boundary"></a>

### Evidence and model boundary

* Huang, Hong and Suo (2005), [Nonlinear analyses of wrinkles in a film
  bonded to a compliant substrate](https://doi.org/10.1016/j.jmps.2005.03.007),
  section 3, equations (8)–(13) and the elastic half-space limit in
  equation (17). The quadratic term in the elastic-energy change
  includes membrane compression, film bending and sinusoidal substrate
  deformation. The optimum wavelength corresponds to the minimum
  compression required for instability. Their finite-thickness and
  multiaxial results do not reduce to this same constant foundation
  coefficient in general.
* Huang (2005), [Kinetic wrinkling of an elastic film on a viscoelastic
  substrate](https://doi.org/10.1016/j.jmps.2004.06.007), relates
  equilibrium instability and kinetic mode selection to material
  time-dependence. An elastic half-space threshold cannot predict the
  mode or time selected on a flowing interior.
* Ranquet et al. (2023), [A holistic view on the role of egg yolk in
  Old Masters' oil paints](https://doi.org/10.1038/s41467-023-36859-5),
  section “Wrinkling,” figure 7 and associated material experiments.
  The observed paint deformation relates to depth-dependent film
  formation and mobility/yield response of the underlying paint.
  These mechanisms make the elastic calculation a useful conceptual
  contrast but do not establish that real drying paint is a homogeneous
  elastic half-space.

The worksheet uses the single-direction, infinitesimal sinusoidal mode
of a stiff uniform thin linear-elastic film at a prescribed homogeneous
flat-state membrane compression, supported without separation by an
ideal infinite elastic half-space. The study adopts the paper's
sinusoidal normal foundation approximation with zero tangential
traction; it makes no general assertion that this approximation
models every possible adhered bilayer. There is no finite depth or
lateral-size correction, prescribed substrate predeformation, evolving
stiffness, viscous/yield flow, plasticity, residual-history inference,
nonlinear amplitude, actual texture or calibrated paint property.
No physical treatment or painting recipe is prescribed.

Declare independently for two films a high dimensionless contrast
R=Ebar_f/Ebar_s (plane-strain moduli, not plain Young's moduli) in
integer [375,192000], and a film thickness h in Q10 [1/4,4] of one
unassigned reference length. Declare one common positive normalized
initial compressive membrane-force magnitude

```text
e = |N_11^0| / (h Ebar_f)
Ebar_i = E_i/(1−ν_i²)
```

in integer millionths [0,10000]. If the flat-state transverse strain
is zero, e corresponds to the compressive axial strain magnitude in
the cited normal in-plane model. Do not substitute arbitrary uniaxial
stress/strain conventions or claim equal absolute force in the two
films. The small-load and high-contrast numerical range is an
intentional restriction, not a measured material's validity criterion:
the largest characteristic onset wavenumber times thickness is 0.2,
and all unstable-mode kh values are smaller than sqrt(0.12), since
the bending contribution alone is (kh)²/12. The ideal infinite
substrate has no thickness to infer from a picture.

<a name="elastic-wrinkle-onset-study--initial-sinusoidal-stability"></a>

### Initial sinusoidal stability

For dimensionless wavenumber x=kh>0, the thick elastic substrate
limit g=1/2 in the cited equations gives a normalized threshold function

```text
f(x) = x²/12 + 1/(2Rx)
x* = (3/R)^(1/3)
e_critical = f(x*) = x*²/4
λ* = 2πh/x*
```

The sign of the quadratic energy term for an infinitesimal sinusoid
is the sign of f(x)−e, with positive prefactor h Ebar_f k² A²/4.
The minimum threshold e_critical separates three cases: below it
there is no mode with a negative quadratic term in this restricted
model; equality gives one marginal mode with no open unstable
interval; above it an open band of wavelengths decreases the
quadratic elastic energy. This is a flat-state trial stability
classification, not stable finite post-buckled equilibria, amplitude
or the first real defect in a painting.

The threshold comparison avoids floating-point ambiguity. With
authored compression integer L and scale S=1,000,000:

```text
e³ ? e_critical³
64 L³ R² ? 9 S³
```

is evaluated with exact bounded u128 integers. Equality retains margin
zero and no open band, even if the displayed floating e_critical is
rounded. For the relative excess d=e/e_critical−1, use the exact
integer difference of the two comparison products divided by
9 S³ and by z²+z+1, where z=(64 L³ R²/(9 S³))^(1/3).
This avoids subtracting two nearly equal rounded cube roots.
The signed optimal margin f(x*)−e equals −e_critical d.

For d>0 solve the two roots in u=x/x* of

```text
f(ux*)/e_critical − 1 = (u−1)²(u+2)/(3u) = d
```

by deterministic bounded bisection on the monotonic intervals
(0,1) and [1,sqrt(3(1+d))]. The factored expression remains well
resolved near the touching roots. The root with larger u is the
shorter neutral-edge wavelength λ*/u; the smaller u is the longer
edge. The strictly open interval is unstable. Above onset, these
are the quadratic trial modes *consistent with* instability, not
an assertion that all those modes grow or that λ* would be selected
by a kinetic process. The residual test is a numerical roundoff
criterion, not a physical margin or clipping policy.

A and B are independent virtual elastic trials. At the same
contrast R, normalized compression thresholds are identical regardless
of h; onset and neutral-edge wavelengths scale with h. Increasing
R at fixed h decreases the threshold and increases the onset
wavelength. The diagram uses a common logarithmic wavelength axis,
marking λ* even for below-onset or marginal trials; the open bands
use separate colours and neutral edge markers. It does not draw
fictional wrinkles or arbitrary geometric amplitude.

Default A R=3000, h=1: e_critical=.0025, x*=.1, λ*=20π.
Default B R=24000, h=2: e_critical=.000625, x*=.05, λ*=80π.
At common e=.002 A is below onset; B is above with d=2.2,
neutral edges approximately 84.09996248424946 and
1200.867311411878 reference lengths (kh in ascending order
.010464412258490656 and .14942183376969576).
Changing common load to 2499, 2500 and 2501 millionths makes A
respectively below, exactly marginal and above. The closest
above-threshold integer pair in the specified contrast/load domain,
R=98389 and L=244, has relative excess 2.8119175894348977e−8,
with two resolved kh roots .031235759825038425 and
.031246237289391106. Zero compression has no unstable band for either
film. The virtual comparison remains frozen on draft changes and
refusal; Copy retains authored integer conditions, exact categorical
threshold comparison and round-trip values, with absent intervals
explicitly n/a. The study never changes a canvas or its material.

<a name="elastic-wrinkle-onset-study--preconditions-for-a-real-paint-wrinkling-study"></a>

### Preconditions for a real paint wrinkling study

A measured multilayer system would need actual geometry and depth
profile, the changing elastic/viscoelastic or yield properties,
adhesion and interfacial traction, substrate thickness and lateral
boundary conditions, curing/drying histories and associated residual
strain/stress, and independent observations of instability and its
growth. Real wrinkling may require coupling chemistry and spatial
transport to mechanics, with separate validation of energy and
material conservation. No measured time or nonlinear motion is
reported by this detached elastic limit.

[Documentation home](README.md)
