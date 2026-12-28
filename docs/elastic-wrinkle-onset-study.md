# Infinitesimal wrinkle onset of an elastic film on a half-space

The independent Paint Film Lab worksheet distinguishes elastic stability
under compression from tension-driven channel crack energy, free bending,
paper restraint and drying-skin mobility. In particular, neither the
existing flat stress trial nor the virtual drying-skin distribution
provides a buckling criterion. This study does not alter either and does
not feed their virtual moisture or stress numbers into a paint simulation.

## Evidence and model boundary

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

## Initial sinusoidal stability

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

## Preconditions for a real paint wrinkling study

A measured multilayer system would need actual geometry and depth
profile, the changing elastic/viscoelastic or yield properties,
adhesion and interfacial traction, substrate thickness and lateral
boundary conditions, curing/drying histories and associated residual
strain/stress, and independent observations of instability and its
growth. Real wrinkling may require coupling chemistry and spatial
transport to mechanics, with separate validation of energy and
material conservation. No measured time or nonlinear motion is
reported by this detached elastic limit.
