# Through-thickness strain · free curl and flat restraint

Scientific Atelier → Film Lab → **Through-thickness curl** compares
three prescribed, one-axis preferred strain profiles of a homogeneous
virtual sheet. Two of them have exactly the same preferred-strain
averages in each depth half, but different curl and elastic mismatch.
The other is a uniform mean control. Each profile is evaluated both
free to bend and held flat while free to extend axially. This is a
detached, static, small-strain beam exercise, not a model of actual
wetting, paper strength, cockling, paper treatment or painting damage.

## Primary evidence and distinct scope

[Dave et al. (2024), Accuracy of hygro-expansive curl predictions for
paper sheets based on homogenised 2D and 3D network representations](https://doi.org/10.1016/j.euromechsol.2024.105339),
[authors' institution full text](https://research.tue.nl/files/347513771/1-s2.0-S0997753824001190-main.pdf),
§2.3 and §2.4.4 equations 9–12, compared linear and piecewise constant
through-thickness moisture changes matched in the two half-thicknesses.
They derived the curvature from an Euler–Bernoulli homogeneous beam,
with the two-band free curvature three quarters of the linear value;
the linear preferred-strain field can be accommodated without stress,
while the discontinuous one cannot. Their source paper separately
compared actual computational fibre networks against that simple
continuum prediction. They report substantial disagreement when
effective material properties are inaccurately homogenized. Their
network, fibre properties, moisture loading and estimates have not
been incorporated into this worksheet.

[Bosco et al. (2018), On the role of moisture in triggering out-of-plane
displacement in paper: From the network level to the macroscopic scale](https://www.sciencedirect.com/science/article/pii/S0020768317301567)
examined through-thickness gradients, manufacturing history and
irreversible strain. [Erkkilä et al. (2015), Hygro-elasto-plastic model
for planar orthotropic material](https://doi.org/10.1016/j.ijsolstr.2015.02.001)
studied mechanical restraint, anisotropy and buckling, none of which
can be determined completely by this uniform axial bending exercise.

The existing Curvature study is gradient-energy liquid redistribution,
Specimen bending is a specific dimensional inverse calculation for an
entered coating specimen, and Anisotropic moisture restraint explicitly
omits bending. The present virtual study isolates through-thickness
variation of preferred axial strain and the possible release of normal
elastic energy by allowing curvature. It does not replace or feed
into those other owners.

## Exact normalized two-profile model

Take one unit reference full thickness h, with normalized coordinate
z∈[-1/2,+1/2], bottom negative and top positive. Choose virtual
positive modulus E in Q10 of an unassigned positive reference
modulus, and bottom/top **half-averaged** signed preferred strain
a_b, a_t in microstrain (per million). These are prescribed strain
values, not RH, water contents, expansion coefficients or endpoint
strain values. Let m=(a_b+a_t)/2 and d=a_t−a_b. The uniform mean
control has preferred strain a(z)=m. Compare two distinct profiles with
exactly the same two half means:

```text
linear:      a(z)=m+2 d z
two-band:    a(z)=m + (d/2) sign(z)
```

The two-band interface has distinct one-sided values at z=0.
The linear surface values are m±d and can be more extreme than either
entered half-average. The actual axial strain is constrained by the
beam assumption to remain continuous and affine, e(z)=e0+k z,
where k is curvature times reference thickness. Elastic offset δ=e−a,
normalized axial stress σ=Eδ. For axial-free trials ∫σ dz=0,
hence e0=m for all profiles. To minimize elastic energy:

```text
N = ∫ σ dz
M = ∫ σ z dz
U = (E/2) ∫ δ² dz
```

Free bend imposes M=0, held flat imposes k=0 and requires a balancing
holding moment −M. N and M are respectively normalized by the
reference modulus times h and reference modulus times h². U is
elastic energy of the cross-section per unit reference in-plane area,
normalized by reference modulus times h. No physical unit or
thickness is assigned. Exact derived comparisons are:

- Uniform mean: k=0, σ=0, U=0 in either trial.
- Linear free: k=2d, σ=0, U=0. Linear flat: M=−Ed/6, U=Ed²/6.
- Two-band free: k=3d/2, U=Ed²/32, and at bottom, lower
  interface, upper interface, top the elastic offsets are
  [−d/4,+d/2,−d/2,+d/4]. The two stress values at the interface
  may jump, while total strain is continuous. Two-band flat:
  M=−Ed/8, U=Ed²/8.

The program independently integrates the four exact endpoint samples
over two half-intervals. If their normalized stresses are s0..s3,
N=(s0+s1+s2+s3)/4 and M=(−2s0−s1+s2+2s3)/24. An affine
offset's square integrates to (x²+xy+y²)/6 on a half interval; summing
both and multiplying by E/2 gives exact integrated energy. No
simulated energy release or external work history is calculated. The
free and held-flat trial must have exactly zero axial resultant; free
moment must be exactly zero. The held-flat reaction is −M. Free
elastic energy cannot exceed the held-flat energy. These are the
static mathematical equilibrium and minimum-energy invariants, not
physical dissipation or a crack threshold.

All classifications and receipts use bounded signed integer fractions;
no rounding threshold selects a regime. Modulus is 1/16..64, each
authored half mean ±50000 microstrain. Every preferred, total and
elastic strain endpoint in *both* profile halves is admitted only
within ±5%, including the extrapolated linear surface values. This
bounds all affine segments and explicitly admits both sides of the
discontinuous profile. The displayed reference span is 16..64 full
thicknesses. The linear free curvature is the greatest absolute
curve; for this local beam sketch use the linearized slope gate
|d| times span ≤1/8, with d a fraction. Both endpoints and all
source ranges are checked before replacing a loaded evaluation. These
are deliberately restricted virtual/model ranges, not experimental
criteria that guarantee an actual sheet stays flat or elastic.

The diagram is a centerline sketch, not physical geometry at large
rotation. In normalized reference longitudinal coordinate x, choose
midpoint displacement and slope zero. With the sign used for the
strain gradient, w/h=−k x²/2, so the end deflection fraction is
−k span²/8. All sketches use a common span/scale with vertical
deflection shown ×4 only for legibility; the separate mean axial
strain is reported, not embedded in the sketch's horizontal scale.
The reference horizontal line is the held-flat centerline. No actual
paper length, radius or thickness follows from this normalized ratio.

Illustrative default a_b=.001,a_t=.003, E=8, span=32; m=d=.002.
Free curvature linear 1/250, two-band 3/1000; free energies 0
and 1/1000000. Held-flat moments −1/375 and −1/500 and bending
holding moments of opposite sign. Exact energies 1/187500 and
1/250000 respectively. Reversing only top/bottom swaps curvature
and moment signs, retaining energies; equal half means leave all
stress and curvature zero. The evaluated source and complete exact
fraction results remain frozen until a fully valid comparison is
admitted; Copy exports each profile and branch, both interface-side
samples and moment, energy and integrated resultants, not an edited draft.

## Requirements before real coupling

Measure the actual through-thickness moisture history and moisture
convention, dimensions, effective modulus and preferential strains
versus moisture and direction, initial stored stress, shear, bending,
out-of-plane geometry, drying history and restraint. Validate actual
measured curvature and stress evolution independently for specified
material, environment and boundary conditions. A realistic
two-dimensional sheet requires coupled membrane and bending
constitutive behavior, nonlinear rotations where appropriate,
buckling/crease/contact behavior, and moisture transport with
conservation and physical time; irreversible and viscoelastic
response may be important. Neither RGB, pigment label, brush strength
nor a virtual carrier ledger identifies those quantities. No artwork
or other science study can be modified by this worksheet.
