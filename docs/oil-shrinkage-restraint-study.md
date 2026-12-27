# Paint Film Lab — shrinkage and restraint

Open Scientific Atelier → Film Lab → **Shrinkage / restraint**. The four
rows share the exact same virtual film, including its chosen fraction of
preferred free strain. Compare an unsupported film, a floating bonded
film/backing pair, a pair with a finite frame spring, and a pair held at
an exact chosen reference length. A free film can contract without developing
elastic force. An attached film can retain almost all its original length
while storing internal tensile energy. A backing that contracts more than
the film can instead produce film compression.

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

## Independent virtual model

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

## Research basis and limitations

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
