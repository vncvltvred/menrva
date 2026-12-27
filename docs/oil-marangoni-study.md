# Paint Film Lab — Surface-tension gradient / ridge

Open Scientific Atelier → Paint Film Lab → Marangoni. This detached
closed virtual study has an annular or planar profile and separate finite
liquid volume and surface-tracer mass. Choose an outward patch, inward
clean center, surface band, uniform tracer, or height step with uniform
tracer. Draft height/density and response controls use virtual integer units.
Load/replay explicitly; advance, return or reset the loaded sample. The
diffusion-only comparison uses the exact same seed, topology, pulse count,
sensitivity and diffusion coefficient, but no Marangoni response.

The two fixed-scale charts separately show H (liquid volume / projected
area) and Γ (surface tracer mass / projected area). Color is a profile key,
not pigment appearance. Hover for exact area/stock ratios, virtual tension
index and signed accepted outward/right face flows. The maximum-height
cell report includes all exact ties; the marker interval is at a chosen
positive density threshold and can contain gaps. Neither is a measured
front. Inventory reports are exact area-weighted sums, not a naive sum
of heights or concentrations. No artwork, brush, actual-surface identity,
file owner, wall clock, optical model or chemical state can enter this study.

## Reduced-order mathematical model

ONE=1024. For zero-based annular cell i, area A=2i+1 and face length to
i+1 is B=2(i+1) (common π factor omitted); in a planar strip A=B=1.
Store V_i and T_i as integer film-volume and surface-tracer masses:
A_i≤V_i≤ONE*A_i, 0≤T_i≤ONE*A_i. The strictly positive lower film
height and upper bound are explicit numerical/virtual limits, not a
physical wetting or rupture condition.

For adjacent cells i,j, cross X=T_i*A_j−T_j*A_i is the exact
signed areal-concentration difference numerator. Equal density in unequal
areas gives no gradient even if stock amounts differ. A bounded illustrative
positive tension index decreases linearly with density, with sensitivity
K∈[0,ONE/2]. Its gradient points from higher tracer density / lower tension
towards lower density / higher tension. Set dσ=floor(K*|X|/(ONE*A_i*A_j)).
The donor d is the high-density cell; let h=floor(V_d/A_d),
c=floor(T_d/A_d). With virtual Marangoni and independent surface diffusion
weights M,D∈[0,ONE], define signed proposals:

- Liquid: sign(X)*floor(B*M*h²*dσ/(2*ONE³)).
- Surface tracer advection: sign(X)*floor(B*M*h*c*dσ/ONE³).
- Surface tracer diffusion: sign(X)*floor(B*D*|X|/(4*ONE*A_i*A_j)).

The separate h² and hΓ factors are research-inspired but the virtual pulse
scaling is not an experimentally calibrated law or a convergent numerical
implementation of the full thin-film PDE. No curvature/gravity return,
contact-line dynamics, thermal field, real surface activity, solubility,
evaporation, age, pigment or binder transfer. Height-only variation at
uniform tracer density intentionally does not drive this model.

Using the original state for each pulse, each stock has independent donor
quotas and receiver caps on the signed closed faces. Sum surface advection
and diffusion offers before admitting the single finite surface stock;
report their offered amounts separately, but do not invent decomposition
of the accepted combined amount. No receiving room borrowed from outgoing
volume or newly arriving stock re-donated in this pulse. Exact equal signed
debits/credits and full inventory/height checks precede publication.
Diffusion-only updates the tracer monotonically within original local/global
density extrema: incident face lengths sum to at most 2*A, the quarter
coefficient gives total incident convex weights at most 1/2, and integer
rounding/cap admission only reduce exchange. In D-only, this also bounds
the area-weighted tracer squared density. This is not an energy monotonicity
claim for combined advection.

Closed 2–64 cells, 256 explicit pulses, two fixed stock arrays and bounded
O(n) scratch. Annular volume and surface tracer capacities each total at
most 4,194,304 units. No background simulation; a fully stationary admitted
state reuses the identical receipt for remaining explicit pulses. An earlier
state is exact replay from the immutable seed, not reverse physical time.

## Primary evidence and limitations

- [Fallest et al., *Fluorescent visualization of a spreading surfactant*
  (2010), DOI 10.1088/1367-2630/12/7/073029](https://arxiv.org/pdf/0911.4160)
  directly observed height and surface marker distribution using independent
  measurements. An outward surface-tension-gradient flow can create a ridge
  near the marker front; their positions need not coincide.
- [Swanson et al., *Surfactant spreading on a thin liquid film: reconciling
  models and experiments* (2015), DOI 10.1007/s10665-014-9735-0](https://repository.lib.ncsu.edu/server/api/core/bitstreams/8a654fbd-d219-4dd2-a1f2-9b8b1bf94dca/content)
  §3 equations 2a/b distinguishes radial height flux and separate areal
  surfactant advection/diffusion. Their measured marker distributions,
  timescales and low-concentration behavior differed substantially from
  the classical model; a ridge was not universal.
- [Strickland et al., *Self-healing dynamics of surfactant coatings on
  thin viscous films* (2014)](https://arxiv.org/pdf/1309.3537) measured inward
  movement and central height rise; later decay and real closure depend on
  additional physics. Here only the early virtual directional example is
  represented; a saturated center is a numerical cap, not physical
  equilibration or predicted later decay.
- [Evans, Schwartz & Roy, *A mathematical model for crater defect
  formation in a drying paint layer* (2000), DOI 10.1006/jcis.2000.6877](https://citeseerx.ist.psu.edu/document?doi=832062feb18991350142acb62a7efc7f7e127384&repid=rep1&type=pdf)
  models paint-coating craters with surfactant gradients plus volatile and
  nonvolatile drying/viscosity effects. This simpler two-stock experiment
  deliberately omits those additional mechanisms, measured material
  constants and physical coating predictions.
- [Curak, Saranjam & Chandra, *Colour variation in drying paint films*
  (2019), DOI 10.1016/j.porgcoat.2019.06.019](https://www.sciencedirect.com/science/article/abs/pii/S0300944019300505)
  reports measured pigment motion from surface-tension-driven convection
  in industrial coatings (publisher abstract/snippets, full text not
  accessed). It motivates separate future bulk pigment studies; the
  virtual surface tracer here is **not** pigment or an RGB color.

Exact core fixtures include uniform areal density at unequal annular stock,
radial outward/inward signed ridge from a level field, diffusion-only tracer
movement with unchanged V, full original recipient and positive film floor,
separate tracer acceptance, converging/diverging original quotas, no
outgoing-space borrowing, independent area-weighted inventory, exact
diffusion-only extrema/variance, random custody and maximum bounds. Native
UI fixtures exercise actual loading, replay/back/reset, invalid draft
refusal, planar/annular controls and no idle advance. This mathematical and
UI acceptance does not establish physical calibration of artist oil paint.
