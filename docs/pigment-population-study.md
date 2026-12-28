# Pigment clusters · reversible population

Scientific Atelier → Film Lab → **Pigment clusters** is a detached,
prescribed population-accounting exercise. It is not a shared material
solver. Begin with virtual equal primary-particle units, distributed
among five exact cluster masses. Load a seed, enter merger and split
quotas, and apply one explicit ledger pulse at a time. Compare the number
of objects to conserved total pigment stock; the bars show the latter
with the same denominator for initial and current populations.

The exercise deliberately separates a change in the number and grouping
of particles from a change in pigment mass, a change in rheology, and
the movement of pigment through a film. The thixotropy study evolves a
scalar structure parameter but contains no pigment particles, while the
settling and transport studies move virtual pigment stock without this
population mechanism. None is automatically coupled to this exercise.

## Research grounding and scope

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

## Exact study rules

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
