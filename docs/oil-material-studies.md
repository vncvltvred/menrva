# Oil material studies and deformable contact

The Scientific Atelier now offers two separate, opt-in model studios.

## Pigment Lab

The finite homogeneous diffuse two-flux model uses separate wavelength-dependent
absorption K and scattering S on the common 380–780 nm grid in 5 nm increments.
Mixtures use explicit normalized constituent volume parts under one compatible
declared formulation and protocol; they are not averaged RGB or K/S ratios.
Choose the original authored virtual set or import actual separate coefficient
CSV files. Set film thickness and an ideal or explicitly admitted backing
spectrum. An imported backing is reviewed in two steps: selecting a local
CSV freezes its bounded original bytes and shows its raw SHA-256, then scope
confirmation binds that exact selection to the declared complete method and
origin. Import uses the frozen snapshot (not a later file reopen) and validates
the CSV. New selection or method/origin changes require fresh confirmation;
cancellation, discarded/failed selection and refused import never replace
the admitted support or prior calculation. A successful import requires
recalculating the main mixture; independent finite-backing history remains
frozen. The model reports reflection, film absorption, backing absorption and
the original coefficient curves. Each successfully evaluated positive-volume
constituent also freezes its original 1-based slot identity. The visible
calculation and copied receipt distinguish the admitted CSV's original byte
length and SHA-256 from its parsed coefficients; same names and numerically
equivalent CSVs need not be identical byte sources. Virtual constituents
instead retain their original V1 profile number, not a fabricated CSV hash.
Zero-volume slots do not get listed as constituents. The independent
[Mass versus volume basis study](pigment-concentration-basis-study.md)
compares the direct mass-number proxy and an exact ratio of density-converted
volumes, using the same model, declared bulk densities and shared film/backing;
no measured model accuracy is inferred. The independent
[98% hiding-contrast study](pigment-hiding-contrast-study.md) compares
model film thicknesses on contrasting opaque supports: exact uniform
pure-scattering control or actual verified-source spectral mixture on
ideal black and a brighter support. It does not infer physical hiding
power, visibility or a calibrated spreading rate. Failed source replacement
preserves the existing admitted slot and result. A successful replacement
of an occupied zero-volume slot keeps it inactive and retains the calculated
positive-volume mixture, while the separate four-slot material preparation
is invalidated. Replacing a positive-volume constituent requires recalculation;
only first admission into a genuinely empty zero-amount slot defaults to one. The worksheet's source hash is not instrument calibration,
measurement uncertainty or physical pigment authentication. Exact original
bytes remain with the admitted slot (the separate native material palette
continues its existing custody). The kernel also supports constrained fitting
from two contrasting known drawdowns; that inverse method is not exposed as
a shortcut for identifying unknown pigments from RGB. The independent
[Two-backing inverse conditioning study](pigment-inverse-conditioning.md)
compares strict point fits and finite-resolution componentwise enclosures
without altering the admitted coefficient sources or preparing material. The
[Finite spectral backing comparison](finite-spectral-backing.md) stacks two
independently selected K/S sources over the actual chosen opaque support,
compares ideal white and the analytical infinite lower-layer limit, and
keeps distinct per-layer power shares without preparing or applying paint.
Both the spectral and three-band illustrative film models use the same
stable direct absorbed fraction. For x=d√(K(K+2S)), u=tanh(x)/√(K(K+2S))
(with its continuous zero limit), e=exp(−x), D=1+(K+S)u,
A=(K u+(1−e)²/(1+e²))/D; small x uses the accurate expm1 difference.
This is algebraically 1−R−T but avoids numerical cancellation. Exactly
lossless scattering (K=0) and zero thickness give exactly zero absorption;
tiny positive physical model losses retain their scale. Reflection,
transmission, backed reflection, source admissions and inverse equations
retain the original arithmetic. Per-layer passive traces carry admitted
direct loss rather than rebuilding it from rounded R/T.

For an sRGB preview import original CIE standard illuminant D65 and 1931 2°
matching-function CSVs from their source pages. Exact original byte digests and
full grids must pass the existing CIE parser. The app does not bundle CIE files,
fabricate observer values, or download anything automatically. The calculation
reports sampled relative XYZ, the small sampled-white adaptation to D65,
linear sRGB before clipping, and gamut status. An out-of-gamut or unverified
display result does not become a native paint color. An explicit in-gamut
preview selection only changes the next sRGB brush color, including the
existing RGB Live Oil brush; the current artwork and material history do not
change. It does not assign a spectral material to the canvas. A separate explicit
immutable palette preparation and native Wet Material mode can do that; see
[Full-spectrum Wet Material and chronological oil](spectral-chronological-material.md).

Numerical context: [Kubelka's two-flux theory](https://opg.optica.org/josa/abstract.cfm?uri=josa-38-5-448),
[effective absorption/scattering determination](https://pubmed.ncbi.nlm.nih.gov/19531287/),
[two-constant model](https://www.tandfonline.com/doi/abs/10.1179/sic.2007.52.4.299),
[oil-paint calibration limits](https://www.nature.com/articles/s40494-018-0181-6).
Data: [CIE D65](https://doi.org/10.25039/CIE.DS.hjfjmt59) and
[CIE 1931](https://doi.org/10.25039/CIE.DS.xvudnb9b), both separately licensed
CC BY-SA 4.0. Original files are not bundled. In the native spectral material mode, the
explicitly admitted source bytes are retained in the artwork and history.

## Oil Curing

Two independently created virtual film columns have eight depth cells,
explicit oxygen and volatile transport budgets, precursor, network and retained
non-network binder-site inventories. Actual oxygen availability limits
activation; network formation is irreversible in this model. Thickness,
illustrative oil/medium, boundary oxygen, temperature and reversible humidity
conditioning affect the modeled profiles. Volatile loss is separate from
chemical-network development. Time is advanced only by explicit fixed-step
model controls; nothing advances on render, sleep, reopening or wall-clock
elapsed time. The studio compares depth curves and numerical inventories, and
can prepare a model sample's absolute fixed-fraction target. **Copy setting
proposal** identifies that immutable sample's admitted film depth, starting
oxygen activity and starting conditioning proxy at round-trip numeric
precision. Editing a new-sample or climate draft, advancing the other film,
or refusing a reset does not rewrite the admitted starting setup or its
proposal. A successful reset or advance of the prepared film invalidates its
proposal; explicitly prepare again to copy the new state. The starting
values are not the evolving oxygen or conditioning, and a proposal is not a
complete recorded climate schedule. Volatile loss can change workability
without creating network or fixed material.

Canonical saved chemistry now also checks necessary oxygen-depth causality:
reaction only partitions local oxygen/consumed equivalents, a boundary
disturbance reaches at most one adjacent depth cell per tick, and cumulative
suffix inventories are bounded by the actual face diffusion and top exchange
parameters.
With initially zero dissolved oxygen, a stronger repeated-summation bound
limits arrival at each depth. A balanced but physically unreachable deep
oxygen snapshot is refused, not repaired or re-simulated. This does not
authenticate a historical climate schedule, calibrate real paint, change the
wire format, or change any valid model advance or stored pigment quantities.
The independently transported volatile tracer has analogous necessary
depletion-depth ceilings and a cumulative one-way top-emission limit.
A ledger cannot release an entire deep tracer reservoir in one tick just
because its sum balances. This is admission against the existing virtual
model's maximum rates, not a real solvent evaporation measurement or cure.

The next-advance conditions begin with the original linked exposed-surface
factor. **Independent boundary exchange** optionally separates oxygen
entry/exit, one-way volatile loss, and the reversible humidity-conditioning
proxy. Each factor lies in 0–1. Activating the independent controls copies
the existing linked factor; returning to linked mode uses the oxygen factor
for all three. No sample changes until explicit advance. Closing oxygen
exchange does not erase dissolved oxygen or stop reactions already underway.
Closing volatile loss does not replenish tracer or stop its internal
redistribution; the virtual exterior tracer reservoir remains zero. Closing
conditioning exchange freezes only the reversible conditioning variable.
These are distinct boundary assumptions, not a physical ventilation, vapor
pressure, real covering/varnish permeance, or environmental drying model.
Humidity still is not modeled as calibrated oxidation or hydrolysis.

These are original illustrative parameters, not measured oil kinetics,
chemical identification, a laboratory drying schedule, conservation advice or
a physical viscosity calibration. A uniform sample does not identify the
chemical history of a real painting. The previous RGB relief layer does not
gain chemical state from this study; no canvas material is changed by the
study or its transient target.

Research: [Thomson, Oxygen Starvation in Paint and Other Films](https://www.nationalgallery.org.uk/media/15858/thomson1978.pdf),
[DePolo et al., Comprehensive Characterization of Drying Oil Oxidation and Polymerization](https://doi.org/10.1021/acs.macromol.4c01164),
[Modugno et al., Relative humidity effects](https://doi.org/10.1038/s41598-019-41893-9),
[Ranquet et al., Egg yolk in Old Masters' oil paints](https://doi.org/10.1038/s41467-023-36859-5),
[Structure characterization of cured drying-oil films](https://doi.org/10.1002/app.31260).

Deformable Live Oil round, flat and fan contacts are documented separately in
[live oil relief](live-oil-relief.md). They work through the real native paint
path; exact spectral pigments and aged chemistry are not inferred from their
existing RGB/relief storage. Wet-film material transport and chronological material are separately owned
native modes: see [Wet Material](wet-material.md) and [Full-spectrum Wet Material
and chronological oil](spectral-chronological-material.md).
