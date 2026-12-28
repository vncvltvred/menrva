# Evaporation and counterflow · one-pulse ledger

Scientific Atelier → Film Lab → **Evaporation counterflow** is a
deliberately detached four-compartment accounting exercise. It compares
one prescribed wet snapshot of reference replenishment alone with the
same replenishment plus a prescribed counterflow loop. It illustrates
why the net radial *solvent* transfer need not reveal the net transfer
of nonvolatile tracer in two depth regions. It does not predict how
actual paint dries or where a final ring deposit forms.

## Research and scope

- [Deegan et al. (1997), Capillary flow as the cause of ring stains from
  dried liquid drops](https://doi.org/10.1038/39827) and
  [Deegan et al. (2000), Contact line deposits in an evaporating drop](https://doi.org/10.1103/PhysRevE.62.756),
  [author-hosted full text](https://public.websites.umich.edu/rddeegan/PDF/Coffee_Rings_3_PRE.pdf)
  describe the continuity-driven replenishment accompanying spatially
  nonuniform evaporation in a pinned droplet. The existing Evaporative
  rim study already uses a depth-integrated virtual version with
  mobile-pigment and local capture. Here the film footprint and
  reference height are not actual capillary geometry or measured flux.
- [Hu and Larson (2006), Marangoni effect reverses coffee-ring
  depositions](https://doi.org/10.1021/jp0609232) reported the effect of
  internal thermal surface-tension-driven recirculation on deposition
  in specific fluids. [Still, Yunker and Yodh (2012), Surfactant-induced
  Marangoni eddies alter the coffee-rings of evaporating colloidal drops](https://doi.org/10.1021/la204928m)
  visualized radial recirculation induced by surfactant concentration
  differences. There is no single universal Marangoni correction.
- [Ristenpart et al. (2007), Influence of substrate conductivity on
  circulation reversal in evaporating drops](https://doi.org/10.1103/PhysRevLett.99.234502),
  [author-hosted paper](https://www.princeton.edu/~stonelab/Publications/pdfs/ristenpart%20-%20influence%20of%20substrate%20conductivity.pdf),
  distinguished radial directions at different depths and investigated
  substrate/liquid thermal properties and contact angle. Flow reversed
  between liquids in their experiments. Both directions could affect
  deposition; neither direction by itself determines the final pattern.
- [Evaporation of a sessile colloidal water–glycerol droplet: Marangoni
  ring formation (2022)](https://doi.org/10.1021/acs.langmuir.2c01949),
  [authors' preprint](https://arxiv.org/abs/2208.14396), demonstrated
  additional particle accumulation near the liquid–air interface and
  explicitly reported limitations of simulated particle distributions
  despite credible simulated general flow and volume evolution.

The existing Marangoni study is a separate two-stock free-surface
gradient and diffusion experiment with no evaporation or pigment stock.
Lateral Paper models surface-to-pore admission and transport with
fixed pore constraints; the present closed wet-liquid loop is neither
porous flow nor a replacement for those solvers. The physical studies
above motivate the distinction between the depth-integrated continuity
constraint and depth-dependent recirculation. This worksheet uses
explicitly authored volume transfers, not a Marangoni constitutive
law, Reynolds-number model, heat transfer solver, concentration-gradient
closure or empirical scaling of viscosity.

## Exact snapshot ledger

Consider a fixed disk of radius 2 in arbitrary coordinates. Its inner
radius interval [0,1] has projected area 1; its rim interval [1,2] has
area 3 (common pi omitted). Each radial interval has one upper and one
lower virtual liquid compartment. All four start at the same authored
solvent height H per projected area, within the virtual range 1..1024.
The upper and lower initial nonvolatile tracer-to-solvent ratios are
separately authored Q10 values 0..1024, constant radially within a
depth. Actual initial tracer stock is floor(V * ratio / 1024), not a
declared continuous concentration. The virtual liquid capacity of
each compartment is area * 1024; tracer stock is separate numerical
units, not a volume contribution or saturation law.

In the fixed order inner upper, rim upper, inner lower, rim lower, the
prescribed evaporation demand is E=[B,3(B+X),0,0] where B and X each
range 0..256. B is the upper loss per projected area and X an extra rim
loss per area. There is no lower-layer evaporation and no tracer loss
into vapor. This is a finite illustrative loss input, not a predicted
evaporative flux. The flat reference requires the inner disk's share of
total loss to be 1/4; rounded-down inner reference loss differs from its
prescribed local loss by Q=floor(sum(E)/4)-E[0]. This nonnegative mismatch
is the requested net outward radial replenishment across the internal
face, inspired by the continuity argument. No physical velocity,
pressure or meniscus is computed. With a declared Q10 upper share p,
assign U=floor(Q*p/1024), L=Q-U. The integer remainder is explicitly
assigned lower, not discarded. Face order and positive orientation are:

```text
                  upper radial       lower radial       inner down       rim down
reference-only          U                 L                 0                0
with circulation        U-C               L+C               C               -C
```

C is an independently prescribed signed loop volume within ±512
units, not a derived surface-tension difference or real time step.
Positive loop orientation is inward at upper depth, downward in inner
disk, outward lower, upward near the rim. Negative C reverses its
components. These one-net-face sums cancel the loop's divergence at
*every* compartment and preserve the same total radial solvent Q.
One cannot add an additional inward liquid volume independently of its
return flow without changing the volume accounting.

Both branches must be completely admissible. Reserve each exact local
evaporation loss plus the sum of all outgoing net faces from the original
solvent. All incoming faces together must fit original capacity
headroom. No arrival can be re-donated; no departing solvent or
evaporation can free room for a simultaneous arrival. Every resulting
compartment must still have positive solvent. A failed donor, recipient
or wet-stock check refuses the entire comparison, rather than separately
clipping one edge and changing the loop constraint. Every admitted face
advects floor(old donor tracer * |net volume| / old donor solvent) tracer
units with its signed liquid transfer. Opposing radial components are
summed before sampling old concentrations; vertical return faces are
explicit. Internal fluxes are equal debits and credits. Outgoing tracer
never exceeds the old donor stock because the corresponding outgoing
solvent sum never exceeds old solvent. Whole-unit floors are intentional
model quantization. Thus:

- exact initial solvent = final solvent + emitted solvent;
- exact initial nonvolatile tracer = final nonvolatile tracer;
- all four individual final solvent stocks and net radial solvent
  are identical in the two admitted branches;
- tracer distribution can differ, despite unchanged overall liquid
  replenishment and evaporation.

No iterative simulation occurs, no uptake/diffusion/deposition or
newly concentrated donor is inferred, and no wall clock or canvas can
be reached. The result and Copy describe the last fully admitted
source and both branches, not edited draft inputs. TSV contains exact
integer initial/current compartments, loss, individual signed faces,
both net radial transfers and conserved totals. The plot bars show
nonvolatile tracer stocks with a common total denominator, not opacity
or color.

Independent example H=512, B=0, X=128, p=512, C=96, upper/lower ratio
512/128: initial V=[512,1536,512,1536], tracer=[256,768,64,192].
Loss E=[0,384,0,0], Q=96, U=L=48. Reference radial tracer faces
+24,+6 give net +30; circulation face volumes [−48,144,96,−96]
advect tracer [−24,18,48,−12], giving net −6. Both final solvent fields
are [464,1200,464,1584], with total 3712 plus emitted384=4096.
Both tracer totals remain1280. Reversing the authored depth
concentrations yields net +66 under circulation and +30 without it.
Neither result is a prediction of actual deposition: it is a deliberately
restricted wet-stock ledger.

## Evidence required for a future physical model

Admit independent measured contact angle and contact-line history,
temperature/solvent/surfactant transport and interfacial tension
derivatives, solvent loss fields, actual viscosity, geometry and
solute/particle location and settling/adsorption data. Then validate
actual height and velocity profiles against independent microscopy
before integrating particle pathways and final dry deposition. Match
the specific formulation, substrate properties and boundary conditions.
Account for conservation across changing geometry and separate porous
uptake, diffusion, adhesion and evaporation. A copied arbitrary loop
volume, hue or virtual paint recipe cannot determine a physical flow
coefficient. No existing renderer or material owner is touched.
