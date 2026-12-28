# Anisotropic moisture strain · four flat restraints

Scientific Atelier → Film Lab → **Anisotropic moisture restraint**
compares four uniform normal in-plane restraint conditions for a
declared virtual orthotropic sheet. It separates the preferred
hygroscopic strain from the elastic mismatch and signed trial stress.
This is not a model of paper manufacturing, paint drying, actual
moisture uptake, cockling, curling, fracture, or conservation advice.

## Research justification and limitations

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

## Exact domain and normal plane-stress comparison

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

## Prerequisites before actual moisture-mechanical simulation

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
