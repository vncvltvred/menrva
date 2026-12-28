# Harmonic leveling: capillary curvature and stabilizing normal gravity

The existing Paint Film Lab Curvature study uses a bounded exact-integer
local energy minimization scheme, with virtual sweeps that explicitly
are not a continuous thin-film discretization. Oil sag is a gravity-only
tangential incline flux with a virtual yield threshold. The live wet
material height-leveling and mobile-film depth responses are separate
artistic solvers, not validated Laplace-pressure continuum evolution.
This worksheet instead implements one restricted *analytical linear*
long-wave comparison of two Fourier modes on a horizontal supported
liquid film. It changes none of those systems.

## Primary evidence and domain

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

## Exact authored variables and linear equation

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

## Mechanical excess energy of the virtual film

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
