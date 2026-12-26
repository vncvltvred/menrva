# Reversible structure · thixotropy

Scientific Atelier → Film Lab → **Thixotropy** is a study of a
hypothetical homogeneous material element, entirely separate from the
brush, painting clock and persistent Wet Material stock. It helps explore
why the same shear magnitude can have different rheological responses
after different imposed shear histories.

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

## Research grounding and model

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
