# Visible fluorescence: a virtual spectral-power redistribution study

**Scientific Atelier → Pigment Lab → Explore visible fluorescence (virtual
photon budget)**, below the standard spectral mixture's Calculate control.
This independent optical study accepts either explicitly selected uniform
passive numerical reflectance or the parent's **current calculated**
passive K/S film spectrum. It does not modify a measured coefficient,
pigment identity, backing, existing diffuse or coherent optical model,
material inventory, prepared palette or brush color. A successful parent
calculation is required for the second choice; once that result expires,
the study refuses rather than using an older spectrum or a uniform
fallback. A current passive model is not asserted to physically fluoresce.

## Explicit Stokes-only model

The bounded common grid contains 81 equally spaced samples from 380 to
780 nm in increments of 5 nm. All outside-grid radiation (including
most UV excitation), fading, dye transfer, self-quenching, reabsorption,
scattering and directionality are omitted. The optional synthetic flat
visible incident weights are not an actual standard lamp. Alternatively,
explicitly choose the already admitted exact CIE D65 file's **visible
samples**; no UV or other wavelengths are fetched or inferred.

Normalize the selected incident weights once to a unit-summed relative
radiant-energy budget Eᵢ. A receives the full selected source; B removes
the declared excitation-band bins without renormalization. Both share
the original input scale and identical base Rᵢ ∈ [0,1]. The excitation
and emission ranges are separately declared inclusive exact-grid
intervals, with every emission wavelength strictly longer than every
excitation wavelength. Invalid, overlapping or anti-Stokes intervals
are refused.

Let f∈[0,1] be the synthetic redirect share and q∈[0,1] the virtual
escaping photon yield. At each input bin:

    elasticᵢ = Eᵢ Rᵢ
    excᵢ = Eᵢ (1−Rᵢ) f, if in excitation range; otherwise 0
    other_unreturnedᵢ = Eᵢ − elasticᵢ − excᵢ

This is a strictly co-located virtual energy allocation from the
otherwise unreturned base budget, not a physical layer over the base.
No extra fluorescence is added independently of available energy.
Rᵢ is unchanged even when excitation is enabled. Conceptual photon-count
proxies are excᵢ λᵢ (common hc factor omitted). Their sum N is the
collected proxy count. Uniform allocation of qN across M emission
bins produces

    emissionⱼ = qN / (M λⱼ), only in the emission range
    outgoingⱼ = elasticⱼ + emissionⱼ

Thus longer wavelength photons may redistribute power into a bin whose
incident power is low or even zero. This is outgoing power, not a
passive reflectance factor. The synthetic separable off-diagonal
radiant-power redistribution is equivalent to a wavelength-pair
operator with coefficients (1−Rᵢ) f q λᵢ/(M λⱼ)
for allowed source/destination bins. It is neither a measured
bispectral Donaldson matrix nor a dye's excitation/emission spectra.
The strict wavelength ordering and q≤1 guarantee emitted radiant power
does not exceed captured excitation power. The non-emitted captured
remainder is independently reported:

    excitation_unreturned = sum(excᵢ) − sum(emissionⱼ)
    total_input = total_outgoing + other_unreturned + excitation_unreturned

The unreturned terms are not assigned measured heat, chemistry or
transmission. The photon-count proxy is not radiant energy or actual
count in a known exposure. A white passive base, zero redirect, zero
yield, or absent excitation produces zero added emission. B necessarily
has no emission by this construction, not by claiming the actual
physical light would never excite a real dye.

## Comparative optical readouts

Two spectral plots share one numerical vertical power scale and the
same input reference. Incident, elastic return, fluorescence and
combined outgoing power are separate traces, with exact aggregate
incident, elastic, excitation, emitted, two unreturned and photon
proxy readouts. A local output can exceed the same incident wavelength
while the overall radiant-power ledger remains closed. The per-bin
data are finite model numbers, not a calibration or a material dose.

For the monochromatic synthetic case E400=1, base R=.25, capture=1,
yield=.5, one emission bin at 600 nm, the input, excitation and emitted
photon proxies are distinct. Reflected 400-nm power is .25; excitation
power .75 corresponds to proxy 300. The emitted proxy 150 at 600 nm
has power .25, leaving .5 excitation power unreturned. The 600-nm
incident value is zero while the outgoing value is .25. No division
by the unilluminated spectral bin or fictitious infinite reflectance
is performed.

When the selected source is the existing byte-authenticated original
D65 and the exact admitted original CIE 1931 2° observer is also
available, optional synthetic output swatches are evaluated as
**outgoing spectral power**, not as passive reflectance. The relative
reference XYZ is the original full visible D65 perfect-diffuser
weighting with Y=100; A elastic-only, A combined and B combined use
that same white/exposure. Each outgoing spectrum is multiplied only
by the observer functions, with the common original normalization;
it is **not multiplied again by the original light spectrum**.
Raw relative XYZ can exceed its reference-white component, and raw
linear sRGB can lie outside the display gamut. The numerical display
uses the existing D65/Bradford and sRGB conversion constants in a
separate permissive radiance path, explicitly reporting clipping and
raw values. The old passive-object XYZ bounds/admission are unchanged.
B does not readapt to a new white. These are controlled displayed
reference numbers, not a measured fluorescent object's appearance,
calibrated image, physical light source or brush color.

With the original example settings, uniform .25 base and exact D65
visible source, independent numerical results on 81 points are
A elastic-only #898989 (Y=25), A combined #CFD07A (Y≈59.80441) and
B combined #878D00 (Y≈24.11194, clipped preview flagged). The synthetic
example is neither a real dye nor an artist paint formula.

## Primary evidence and boundaries

- Connors-Rowe, Morris & Whitmore (2005), [Evaluation of Appearance
  and Fading of Daylight Fluorescent Watercolors](https://cool.culturalheritage.org/jaic/articles/jaic44-02-002.html),
  full primary study, JAIC 44(2), 75–94, §2. The actual samples had
  distinct excitation/emission spectra, illumination-dependent
  fluorescence and sometimes self-quenching or donor/acceptor transfer.
  This study adopts only the longer-wavelength redistribution and
  illumination dependence, not those measured curves or complex dye
  mechanisms.
- Reiß, Prestel & Giering (2022), [The light aging behavior of daylight
  fluorescent paints](https://doi.org/10.1186/s40494-022-00812-4),
  actual mockup fluorescence spectra and color/aging experiments
  ([primary open full text](https://pmc.ncbi.nlm.nih.gov/articles/PMC9610339/)).
  Real fluorescence in paint can augment the reflected band intensity
  and vary with dye transformations. No aging, treatment recommendation,
  chemistry, measured spectra or material constants are modeled here.
- Beckett & Shugar (2022), [Following the Light: Use of Multimodal Imaging
  and Fiber Optic Spectroscopy to Evaluate Aging in Daylight Fluorescent
  Artists’ Pigments](https://doi.org/10.3390/colorants1020013), full
  primary publisher paper. Pigments' fluorescence depends on excitation
  and state; separate optical signal measurements are not obtainable
  from an ordinary color code.
- Donaldson (1954), [Spectrophotometry of fluorescent
  pigments](https://doi.org/10.1088/0508-3443/5/6/303), original publisher
  abstract, measured excitation/emission wavelength-pair tables and
  light-dependent color calculations. No measured table, efficiency or
  full bispectral model imported.

The existing exact
[CIE D65](https://doi.org/10.25039/CIE.DS.hjfjmt59) and
[CIE 1931 2°](https://doi.org/10.25039/CIE.DS.xvudnb9b)
receipts gate only this numerical preview. No new file or network
operation occurs in the child. Disabled means no calculation or cache;
enabled result is keyed on exact passive source spectral values,
source choice and virtual settings. The optional observer result
is invalidated on any expired optical result, missing original source
or missing authenticated observer. Nothing is installed into the
document, measured palette, brush or retained Wet Material.

Native selectors:
`fluorescence_single_bin_photon_budget_and_blocked_excitation`,
`fluorescence_uniform_reference_zero_controls_nonnegative_and_invalid`,
`fluorescence_synthetic_light_and_matching_functions_cannot_claim_standard`,
`fluorescence_original_d65_direct_power_colorimetry_not_passive_reflectance`
(original CIE paths), desktop
`native_visible_fluorescence_passive_parent_current_source_and_stale_refusal`
and `native_visible_fluorescence_exact_cie_direct_power_and_clear`
(same original paths).

For an independent authored temporal comparison, see [Three equal fluorescence gates](fluorescence-lifetime-gate-study.md). It neither modifies nor derives a lifetime from this steady-state spectral-power budget.
