# Existing channel crack · elastic driving energy

Scientific Atelier → Film Lab → **Channel crack energy** compares
the steady-state opening-mode energy release of an already present
long, isolated through-film channel crack. It is a virtual fracture
mechanics exercise, not the start of a crack, a damage map, a material
simulation, or advice for the treatment of physical artwork.

## Why a different exercise?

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

## Bounded comparison, not nucleation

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

## Prioritized prerequisites for a real future material extension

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
