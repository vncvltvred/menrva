# Spectral Pair Lab — explicit imported numerical data

**Source-ready, native qualification pending.** Open Munsell > Study > Measurements > Spectral Pair Lab. This is distinct from the existing Measurement Lab (declared tristimulus values), Color Context/Optics (screen stimulus experiments), CAM16 (global hypothetical appearance conditions), Shadow and the Munsell Solid (historical reference geometry). It never changes the atlas, underlying brush/color, palette, ICC/profile, paint film, geometry, or document. It neither recovers a spectral reflectance from RGB nor derives a pigment, physical light or thickness from a hue label.

## Input and real ownership

Select A/B reflectance, reference SPD, optional alternate SPD, reference observer, and optional alternate observer. Use an actual regular local CSV file, chosen explicitly or typed path, with an artist's source label. No data fetch or built-in physical sample. Each import attempts a new immutable typed source; only a successful import replaces that slot. Failed imports preserve both prior receipt and prior calculated result. Changes to draft fields are not applied to admitted sources; the panel labels the admitted source and its exact SHA256 separately. Clear is explicit. Recalculate after successful replacement; no stale combinations.

For generic user files, use one exact header and 81 ascending rows (380,385,…,780 nm). No gaps, interpolation, repeated wavelengths, extra columns, NaN or hidden metadata. Maximum 128 KiB; regular file checked before and after open, existing safe Unix nonblocking fd opening, bounded byte read; no book/image/clipboard scanning. Fields:
- reflectance: `wavelength_nm,reflectance_fraction` (finite 0..1) or `wavelength_nm,reflectance_percent` (finite 0..100, normalized once).
- relative illuminant power: `wavelength_nm,relative_spd` (finite nonnegative, positive values present, bounded up to 1e12).
- three nonnegative matching functions: `wavelength_nm,x_bar,y_bar,z_bar` (each channel finite in 0..1e6 and positive somewhere on the common grid). These user-declared functions are not automatically CIE data even if the file label claims it.

Both reflectance files require explicit passive opaque/nonfluorescent/non-emissive scope. They need the same declared specific instrument/setup/geometry, backing and UV, all reported, and same origin type. “Declared measured values” are not independently verified instrument readings. “Authored synthetic exercise” is explicitly not measured. The other two table types carry a declared source label and independently hashed original numeric bytes. No default standard or custom data inserted. The separate
[Spectral grid sensitivity](spectral-grid-sensitivity.md) experiment retains
real wavelengths from this complete record, then estimates omitted rows
inside the same endpoints without importing, replacing or authenticating
a reconstructed spectrum. Import requirements are unchanged. The
[Paired illuminant mismatch attribution](spectral-mismatch-attribution.md)
keeps both admitted SPDs and the same observer, decomposing signed linear
per-wavelength changes in within-condition mismatch without a spectral
correction or a standardized metamerism index. The separate Pigment Lab
[Visible fluorescence study](visible-fluorescence-study.md) models an
explicitly hypothetical longer-wavelength redistribution as outgoing
power; it does not relax this lab's passive/nonfluorescent admission.

## Official datasets, optional and not bundled

If the actual raw original CIE CSV is supplied by the user, the source's hardcoded SHA256 recognition is from CIE-published metadata for only six exact versions. It accepts the headerless original format only if the full raw SHA matches, the role and complete original grid validate, values are present in supported columns, and the fixed common computation grid can be extracted exactly. For known CIE 1964 only the documented unsupported z-bar tail at ≥560 nm may use NaN→0 and only with the exact original recognized SHA. Generic NaN is always refused. C and D65 metadata description/column bounds differ; validated exact original bytes must match one enumerated grid, and the receipt reports actual original grid. No arbitrary file renamed as CIE passes the branch. No original CIE data bytes are distributed with this code, downloaded, reconstructed from source snippets, or claimed sampled already. Actual original-file end-to-end admission requires the supplied raw file; metadata-only identity branch is not yet qualified against a real original file. Synthetic standard claims fail; generic strict-format processing has its own native tests.

CIE original numerical datasets are separately CC BY-SA 4.0 International; DOI metadata and attribution displayed upon exact original SHA recognition. [Dataset index](https://www.cie.co.at/data-tables), [license](https://creativecommons.org/licenses/by-sa/4.0/). Optional source DOI links are user-clickable in the UI; no network action occurs without the user's own click in the application.

| Original file / DOI | Published metadata SHA256 |
|---|---|
| CIE_xyz_1931_2deg.csv, [CIE 1931 2°](https://doi.org/10.25039/CIE.DS.xvudnb9b) | fa663e3535a7e0763a745993a1f0a192eb0275ac46ad2d1befd7626841e713c1 |
| CIE_xyz_1964_10deg.csv, [CIE 1964 10°](https://doi.org/10.25039/CIE.DS.sqksu2n5) | 1b27fd4e8ca1167b47c3a6aee3aafe56abc57eae51fa20032cb83704224a27dc |
| CIE_std_illum_A_1nm.csv, [illuminant A](https://doi.org/10.25039/CIE.DS.8jsxjrsn) | 61ef23fe146b8b665c74706717ab28cec7db6c9022993490bdc71991f43cb59b |
| CIE_std_illum_D50.csv, [illuminant D50](https://doi.org/10.25039/CIE.DS.etgmuqt5) | b23049c6f7b266c1c1fbe147aa271e8930ca02d6e569c5ae1804c036faea4193 |
| CIE_std_illum_D65.csv, [illuminant D65](https://doi.org/10.25039/CIE.DS.hjfjmt59) | e76f210bffff3d552ef7113025da5f325d5dfec200dd4b878b1a2f3a507032cb |
| CIE_illum_C.csv, [historical illuminant C](https://doi.org/10.25039/CIE.DS.mjdd2enu) | 51c53bf065345fc1fb9d50aff40fb0a2ce370bcf35121a3dc4bafc0888602f0b |

University of Eastern Finland's actual historical matte/glossy Munsell spectra expressly limit their use to research and do not grant commercial licensing; none bundled ([source](https://sites.uef.fi/spectral/databases-software/munsell-colors-matt-spectrofotometer-measured/)). This app permits an authorized user's own measurements/values only and imports no institution's protected sample scans. RIT numerical renotation is not a reflectance table of measured present-day cards; no such spectrum is inferred from its xyY. No external experimental book plates or copyrighted images are reproduced.

## Calculation and limitations

On the common equal-weight wavelength grid let L(λ) be the actual imported relative SPD and functions c₁,c₂,c₃. For ordinary passive scalar R(λ) compute weighted sums Σ R L cᵢ over exactly 81 samples, normalizing to the same perfect diffuser reference by k=100/Σ L c₂. Equal 5nm Δλ cancels in this ratio. A global positive SPD scale and a common global positive scale of the function set cancel as well; normalized source maxima avoid overflow without altering energy ratios. Require actual positive stable overlap (normalized denominator ≥1e-12), finite normalized values and bound numeric response at 1e9. Extreme or degenerate inputs refuse. This is a sampled rectangular/equal-spacing approximation, not instrument calibration or proof of every ASTM E308 integration or spectral interpolation method. It never fabricates missing endband or transforms XYZ from another white. Show each relative sample response, exact computed white, signed B–A vector, nonperceptual Euclidean response L2 and exact per-band max/RMS fraction difference.

Only an exact verified original CIE1931 or 1964 matching-function source, with positive suitable reference white, enables sampled CIE XYZ, common-reference-white CIELAB and existing audited numerical ΔE00/76. Generic user inputs provide normalized 3-channel responses, *not* standardized CIELAB or CIEDE2000. The output is a numerical approximation under the stated imported conditions, not a guaranteed perceptual match, metamer index, threshold, personal vision model, physical paint formula, or screen color. Same-reference residual and alternate-condition result are displayed independently. Reference SPD + observer is held fixed; alternate SPD changes only the illumination; alternate observer changes only observer. If both alternates are present, they are separately tested, not combined into a confounded new condition. Neither the two Lab distances nor the generic response differences are universal measures of visibility under disparate adaptation, whites or observers. A computed original C white may differ from the historical atlas's fixed source C white because of actual grid and normalization; this feature never commits a Munsell source lookup or relabels computed white as that exact atlas basis.

Read: [ISO/CIE 11664-3](https://www.cie.co.at/publications/colorimetry-part-3-cie-tristimulus-values-2) regarding spectral sampling and tristimulus values; [CIE 11664-1](https://www.cie.co.at/publications/colorimetry-part-1-cie-standard-colorimetric-observers-0) regarding 2° and 10° observers; [CIE changes in observer](https://cie.co.at/publications/special-metamerism-index-change-observer) and [CIE metamerism terminology](https://cie.co.at/eilvterm/17-23-007) distinguish same-condition matching from alternate conditions. [Original theoretical chromaticity-mismatch boundaries](https://opg.optica.org/josa/abstract.cfm?uri=josa-65-3-327) motivate the independent nullspace test; no envelope/solver is claimed. [NIST surface color](https://www.nist.gov/publications/045-surface-color?pub_id=906902) motivates known geometry and calibrated physical instrument documentation. Earlier reviewed Fairchild third edition and Wyszecki/Stiles second edition distinguish stimulus, colorimetry and appearance; the existing optical and context studies already teach surroundings without changing code. See the deeper physical measurement/data rights research note for full bibliography and the broader 26-mechanism plan.

## Original independent mathematical control, not a fabricated physical spectrum

The test set uses four nonzero bins of *fictional* three-component numerical matching functions (clearly synthetic test only), not a standard observer. Reference scalar SPD weights all unity, first three function rows coordinate unit vectors, fourth all ones. Sample A R=.5, B changes the first three bins to .75 and fourth to .25. Under reference weights A=B=(50,50,50), white=(100,100,100); B differs spectrally (max .25 and RMS 1/18). Alternate SPD doubles the fourth relative weight: A stays 50 in each channel and B becomes 125/3≈41.66667. Alternate observer with only fourth x coefficient doubled instead with reference SPD: white=(150,100,100), A=(75,50,50), B=(62.5,50,50), x-only difference -12.5. Rescaling SPD by 7 preserves responses. Black, ideal diffuser, flat neutral scaling and same-spectrum zero difference are separate gates. All generic outputs explicitly omit CIE Lab/ΔE00 even if the label claims a standard observer. A future real official-CIE numerical fixture requires the independently sourced exact original tables, not fabricated test metadata.

Native tests exercise real temp-file imports through actual buttons, malformed replacement refusing while preserving exact prior admitted receipt/report, valid replacement clearing report and recalculating, independent condition changes, explicit source clear, and actual nested UI route. No actual measured paint or commercial physical sample is claimed from those original mathematical test files. No write to or implicit use of an artist's real canvas; optional explicit copy of the report with source receipts.

## Spectral CAM16 appearance (separate calculation)

The Spectral Pair Lab can also calculate CAM16 for the admitted pair, only
when that calculation uses the exact hash-verified CIE 1931 2° observer.
The existing CIE 1964 10° and generic function comparisons remain separate.
Each reference or alternate SPD uses its actual sampled XYZ and normalized
diffuser white (Y=100), not D65 substituted by name. Relative SPD is not
absolute adapting luminance; choose LA, Yb, surround and optional full
illuminant discount as explicit hypothetical viewing conditions. No RGB
reinterpretation, physical relighting, or display color is generated.
The existing display-referred D65 Appearance Lab is unchanged.

Each compatible condition reports J, C, h, Q, M, s for A and B plus signed
within-condition differences. Hue difference is undefined if either hue is
undefined. This is not a universal appearance difference or cross-white
Lab distance. A numerical condition outside the supported CAM16 domain
does not invalidate its independent spectral colorimetry. Changing an
appearance condition clears only that appearance result, while a successful
source replacement clears both reports; a refused import preserves them.
Copy a source/condition receipt explicitly, without touching the canvas.

Model references: [CIE 248:2022 CIECAM16](https://www.cie.co.at/publications/cie-2016-colour-appearance-model-colour-management-systems-ciecam16)
uses the CIE 1931 standard observer; [Li et al. 2017 CAM16/CAT16/UCS](https://doi.org/10.1002/col.22131).
The model correlates are conditional numerical quantities, not an observer's
measured response, a temporal adaptation model, or calibrated lamp/display output.

Additional default tests reject generic observer data (including a claimed
standard name) and the 1964 observer identity. The exact official-file
positive fixtures are kept explicit, not silently skipped by an optional
lookup inside a normal test. They need external original CIE CSV files;
their known hashes and provenance are already documented above. Set
MENRVA_TEST_CIE1931_CSV and MENRVA_TEST_D65_CSV to the exact files and
run the named ignored core test
spectral_appearance_verified_cie1931_d65_and_alternate_spd and native desktop
test munsell_native_spectral_appearance_verified_white_and_independent_viewing_conditions
with the test runner's --ignored argument. A separately selected
spectral_appearance_verified_cie1964_still_refuses fixture requires
MENRVA_TEST_CIE1964_CSV. Missing explicit input fails that selected test;
the app and patch do not bundle or acquire those datasets. The numerical
oracle uses authored ramp reflectances and an authored alternate SPD with
the real standard observer, not measured paint or a real lamp.
