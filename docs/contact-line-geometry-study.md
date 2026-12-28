# Contact-line mobility · equal-volume cap geometry

Scientific Atelier → Film Lab → **Contact-line geometry** compares three
idealized spherical-cap shapes at exactly the same declared remaining
liquid volume. The pinned radius, constant initial angle and single
prescribed pinned-to-receding paths are detached geometrical examples,
not evaporation time predictions or a wetting/paint solver.

## Research basis and limitation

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

## Geometry and exact source conditions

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

## Requirements before a future material coupling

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
