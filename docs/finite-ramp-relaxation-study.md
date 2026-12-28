# Finite-rate tension and held-strain relaxation

This Paint Film Lab experiment compares two independent loading histories
of an initially relaxed, one-mode standard linear solid. It adds a
time-history distinction absent from the static shrinkage, anisotropic
moisture restraint, specimen bending and through-thickness curl studies.
The thixotropy model changes a virtual structure-dependent flow property;
it does not implement linear tensile stress memory. The new study does
not change any of those models or connect to a brush or canvas.

## Evidence and domain

* Lin, Chen, Lin and Chang (2022), [Constitutive Equations for Analyzing
  Stress Relaxation and Creep of Viscoelastic Materials Based on
  Standard Linear Solid Model Derived with Finite Loading Rate](https://doi.org/10.3390/polym14102124),
  section 2.2, equations (1), (3)–(6). The finite loading ramp, rather
  than a sudden step, is part of the state determining the start of
  relaxation. Here only the ordinary single exponential is used,
  not the paper's empirical stretched-exponential fit.
* Hagan, [Applied Mechanics and the Structural Treatment of Paintings
  on Canvas](https://www.getty.edu/publications/conserving-canvas/i-history/2/),
  sections “Stress Relaxation” and “Time-Temperature Superposition,”
  figures 2.3–2.4. Measured artist-paint specimens show relaxation after
  fixed-strain loading, and their histories and conditions matter.
  Hagan et al. (2009), [Tensile properties of latex paint films with
  TiO2 pigment](https://doi.org/10.1007/s11043-009-9076-y),
  document more general time- and condition-dependent responses.
  Hagan (2017), [Thermo-mechanical properties of white oil and acrylic
  artist paints](https://doi.org/10.1016/j.porgcoat.2016.10.019),
  establishes why a single universal paint stiffness or failure rate
  cannot be inferred.

The virtual model assumes uniform, uniaxial tensile strain, a homogeneous
isothermal nonaging material at fixed moisture and composition, and a
linear Maxwell branch (spring in series with dashpot) in parallel with an
equilibrium spring. It begins with both strain and internal stress zero.
No actual modulus, relaxation duration, viscosity, humidity, composition,
failure criterion or creep response is inferred.

The stress unit is an unassigned reference modulus. Equilibrium modulus
Eeq and nonnegative transient branch modulus Em are integer Q10 values
divided by 1024. The former has an admission range [1/16,64], the latter
[0,64]. The final tensile strain ε is 0–10000 in millionths of length
(0–1%). The two independent ramp times R_A and R_B are Q10 of a declared
relaxation reference time, bounded to [1/16,16]; their common hold H is
Q10 in [0,16]. These are intentionally small, finite virtual numerical
ranges, not an experimentally established range of linearity for paint.
When Em=0, the time unit is only a diagram parameter and there is no
active relaxing material branch. All input gates hold even at zero strain.

## Constitutive law and mechanical ledger

Let x=t/τ and τ=η/Em when the branch is active. Let q be the transient
spring stress in the common normalized stress unit. Then
σ=Eeq ε(t)+q and dq/dx=Em dε/dx−q. During a finite constant-rate ramp,
ε(x)=ε x/R; thereafter strain stays exactly ε. Integration yields

```text
a(R) = 1 − exp(−R)
q(x) = Em ε a(x)/R                        0 ≤ x ≤ R
q(R+h) = Em ε a(R) exp(−h)/R               0 ≤ h ≤ H
σ_step_peak = (Eeq + Em) ε                 ideal instantaneous upper bound
σ_equilibrium = Eeq ε                      infinite hold limit
```

The actual ramp peak is σ(R), not σ_step_peak. The ramp-end strain,
quantity held, material and hold duration are identical in A/B. A longer
ramp lowers the transient stress at ramp end for positive ε and Em;
equal ramp durations produce identical histories. The common hold
factor exp(−H) acts on the separate admitted ramp-end states. Plot time
is elapsed since the particular loading started. No extrapolation after
the end of either recorded hold or comparison at falsely identical total
elapsed times is implied.

Mechanical energy density shares the stress reference unit. It is not a
chemical reservoir, a measured joule density, or energy required for a
real treatment. For Em>0 the recoverable amount is Eeq ε²/2 + q²/(2Em).
Dissipated power with respect to normalized time x is q²/Em. Let
F=a(R)/R and B=Em ε²; then the implementation evaluates the following
integrals, with a continuous pure elastic limit at Em=0.

```text
U_eq = Eeq ε²/2
W_ramp = U_eq + B (R − a(R))/R²
U_ramp = U_eq + B F²/2
D_ramp = B (R − a(R) − a(R)²/2)/R²
U_hold = U_eq + B F² exp(−2H)/2
D_hold = B F² (1 − exp(−2H))/2
W_ramp = U_ramp + D_ramp = U_hold + D_ramp + D_hold
```

The held strain does no additional external work. Ramp loss and hold
loss are computed independently of the energy-balance subtraction.
The implementation uses expm1 for the one-minus-exponential term and
positive finite domain bounds; zero strain, zero transient modulus
and zero hold retain exact zero where appropriate. The numerical
closure test is a roundoff allowance, not a physical tolerance or
a means of clipping a negative result.

The default virtual example Eeq=4, Em=12, ε=.005, R_A=.125, R_B=4,
H=2 yields a sudden-step bound .08 and equilibrium stress .02.
A ramp and hold end stress are .0764014867593942066 and
.0276331111855486755; B gives .0347252654166689873 and
.0219928479658991950. Ramp dissipation is approximately
1.1393541763e−5 for A and 4.7558691496e−5 for B; hold dissipation
is about 1.3011930510e−4 and 8.8692499407e−6 respectively. These are
dimensionless educational numbers, not oil or acrylic properties.
The independent high-precision reference uses a hereditary integral
and computes dissipations by external-work/branch-energy balance.
The source fixtures additionally verify exact zero loss in the elastic
control, exact zero work at zero strain, equal/reversed ramp histories,
duration admission, real plotted ramp/hold joints, refused draft
retention and real clipboard execution.

Both curves are drawn on the same linear stress and time scales from
the admitted samples, with 32 analytic intervals per phase and a marker
at each loading/hold transition. The copy receipt retains exact declared
integer provenance, decimal round-trip numerical results, each phase's
sampled strain and normalized stress, and the distinction between the
ideal step bound and actual ramp peaks. An edited or refused draft
does not replace the curves or receipt until evaluation succeeds.

## Before using this for an actual artist material

Measure stress as a function of time under known initial history,
finite strain ramps, specimen geometry and repeated fixed-strain holds
at controlled temperature, moisture and composition. Establish the
material's valid small-linear domain and the adequacy of one time
constant versus a relaxation spectrum; actual paint-age progression,
moisture/temperature changes, irreversible deformation, nonlinear
behavior and loading/unloading need separate validation. Creep (fixed
stress), free recovery, constrained swelling, cracking, damage and
chemical curing are separate boundary-value problems and not outputs
of this finite-ramp worksheet. No prediction of preservation
treatment, reworking or transport suitability is made.
