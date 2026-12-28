# Ideal finite-column sedimentation–diffusion equilibrium

The existing Paint Film Lab pigment settling worksheet tracks virtual
sedimentation and compensating displacement; Pigment Clusters compares
aggregation/splitting; drying-skin, rim and lateral transport are
different material ledgers. They do not derive the normalized
sedimentation–diffusion equilibrium of dilute noninteracting spheres
in a finite vertical column. This independent study adds that
comparison rather than changing any actual paint, pigment or flow model.

## Evidence and scope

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

## Normalized authored model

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

## Finite-column integrals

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

## Before using the approach with measured pigments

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
