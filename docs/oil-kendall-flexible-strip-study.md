# Flexible strip adhesion: detached Kendall equation calculator

The **Flexible strip adhesion** page evaluates the idealized tensile-strip
energy balance of Kendall (1975). It accepts user-entered dimensional values
or an explicitly requested synthetic example. No values are inferred from
a digital painting, a real pigment or adhesive name, the virtual oil model,
a conservation assessment, or an actual instrument.

## Published arithmetic and units

The original geometry is a thin elastic film of width b and thickness d
with Young's modulus E, separating from a rigid substrate under constant
tensile force F at angle θ. The paper's Eqs. (1) and (2) split the energy
balance into geometric work and an elastic-extension contribution. Define
T=F/b (force per strip width, N/m), K=Ed (extensional rigidity, N/m)
and A=1−cos θ. The calculation retains both terms:

    G_geometric = T A
    G_elastic = T²/(2K)
    G = G_geometric + G_elastic.

G is the modeled available energy release per interface area (J/m²,
equivalent to N/m). The article treats equality G=R as the effective
fracture-energy balance under the stated assumptions. R is not the
thermodynamic work of adhesion or a surface-free-energy measurement:
irreversible contributions and crack-speed dependence can matter.
The model also reports linear tensile strain ε=T/K and stress T/d.

For a declared nonnegative target R, the positive quadratic root can
be evaluated algebraically as T=K(√(A²+2R/K)−A). Direct subtraction is
very inaccurate when its terms nearly coincide. The implementation uses
the equivalent rationalized expression

    T = 2R / (A + √(A² + 2R/K)),  F = b T,

with explicit R=0 and A=0 branches. For small positive θ it computes
A=2 sin²(θ/2) to avoid the cancellation in 1−cos θ. Cardinal angles
0, π/2, π have exact factors 0, 1, 2.

The purely inextensible comparison omits the elastic term:
T=R/A at A>0. At θ=0 and R>0 no finite inextensible root exists, while
the full elastic equation has the mathematical limit T=√(2KR).
At θ=0 and R=0 the inextensible equation is indeterminate (every
nonnegative T satisfies it); the full elastic equation still has the
unique solution F=0. These are equation limits, not actual testing
configurations or a predicted failure mode. The fractional elastic
share is undefined when total modeled energy is zero.

## Admission, ownership and display

The calculator starts with empty numbers. Width and thickness have
separate nm/µm/mm/cm/m selectors; modulus Pa/kPa/MPa/GPa; angle degrees
or radians; force µN/mN/N/kN; energy mJ/m², J/m², mN/m, N/m.
Changing units interprets the unchanged entered number, rather than
silently rewriting it. Normalization uses m, Pa, rad, N and J/m².
Zero is permitted for force, energy and angle. Blank, nonfinite, wrong
dimension, negative, underflow-to-zero from a nonzero decimal, or
outside the explicitly displayed numerical ranges is refused. The
positive nonzero minima and maxima are calculator bounds, not verified
physical-validity limits:

- length 10⁻¹²–10³ m, modulus 10⁻³–10¹² Pa;
- positive angle 10⁻¹⁵ rad through π (or explicit zero);
- positive entered force and target energy 10⁻¹⁵–10¹² N or J/m²,
  respectively (or explicit zero);
- thickness below width.

The thickness/width or calculated linear strain ratio at/above 0.1
independently triggers an explicit assumption diagnostic. The source
reports strains at most 10% in one rubber-strip verification; this
does not establish 0.1 as a universal validity limit. A relatively
large geometry/strain result is algebraic output, not evidence that a
physical strip remains linear, elastic or intact. Zero peel angle
is separately marked as the mathematical parallel-pull limit.
The number of displayed digits is not specimen uncertainty.

Forward mode uses supplied F, inverse mode uses supplied target R;
both keep the common geometry and distinct entered load/target fields.
No result is updated until explicit Calculate. Actual input, unit,
mode, provenance and synthetic-origin changes invalidate any older
receipt and copy action. A clearly named synthetic example uses
invented values; editing it never relabels it as measured. Only the
separate clear action starts a blank entered-data record. Global Reset
virtual examples deliberately preserves this dimensional record and its
current receipt, as it does the independent specimen-bending record.

The optional fixed seven-angle table uses the exact same specified
strip and load or target, changing angle alone. The geometric/elastic
bar shows actual numerical fractions (no bar for zero total). Report
copy includes entered units, normalized quantities, the mode, both
energy terms, tensile values, target if any, numerical residual and
applicable warnings/provenance. There is no simulation clock, file,
painting, or mechanical device control.

The synthetic illustration uses b=20 mm, d=100 µm, E=10 MPa and θ=90°.
F=1 N corresponds to T=50 N/m, K=1000 N/m, G_geometric=50 J/m²,
G_elastic=1.25 J/m² and G=51.25 J/m². Entering R=51.25 J/m² in inverse
mode returns the same model force to floating precision. These are
invented arithmetic test quantities, not measurements or a practical
adhesive instruction.

## Primary research and distinct limits

Kendall, K. (1975), [Thin-film peeling – the elastic term](https://doi.org/10.1088/0022-3727/8/13/005),
*Journal of Physics D: Applied Physics* 8, 1449–1452.
[Original paper scan](https://bdml.stanford.edu/twiki/pub/Rise/AdhesionModels/Kendall75peeling.pdf),
§2 Eqs. (1)–(2), p. 1451 distinction of fracture energy from
thermodynamic quantities, §4 verification and p. 1452 Eqs. (5)–(6).
The article considers small linear elastic strain, a rigid backing,
and effective energy that depends on crack speed in its experiment.
It compares a rubber strip peeling from glass with the model and notes
the increasing relative elastic contribution toward shallow angles.
It does not establish a conservation treatment protocol or general
paint-separation force.

This detached calculator does not model bending/transients, actual
interface geometry, residual stress, substrate compliance, viscoelastic
dissipation, stick-slip, mixed-mode fracture, an evolving crack-speed
law, material degradation, adhesion between artwork layers, a certified
peel test, or a failure/repair recommendation. Do not interpret its
numerical outputs as instructions to test, detach, clean, restore or
otherwise treat a real artwork or material.
