# Spectral grid sensitivity — a recorded-sample holdout experiment

Open **Munsell → Study → Measurements → Spectral Pair Lab → Spectral grid
sensitivity**. Choose one admitted A or B reflectance and the existing
reference SPD and observer. The other reflectance and alternate conditions
are not required. The admitted complete passive method remains required for measured-declared
or explicitly synthetic samples. No higher-resolution physical spectrum
is inferred or authenticated.

Choose nominal spacing 5–100 nm in 5 nm increments and an interior phase
(offset from 380 nm, in 5 nm steps, below the nominal spacing). Keep exactly
the original rows whose grid index modulo the stride equals the offset.
Always retain both original 380 and 780 nm endpoints; with an offset or
non-divisor spacing the edge intervals can be shorter. Between every pair
of retained readings, use a convex linear interpolation at the omitted
original 5 nm coordinates. Retained rows and endpoints stay bit-exact;
constant segments stay exact; all interpolated values lie in their two
endpoint bounds. No extrapolated wavelengths, overshooting higher-order
fit, imported coarse spectrum, or fabricated source receipt. A 5 nm
baseline keeps all 81 rows.

Both curves are evaluated with the same unchanged admitted SPD, observer
and existing 81-band equal-spacing weighted sum (not coarse integration).
This deliberately isolates reflectance sampling and reconstruction from
changing quadrature, illuminant, observer, or normalization simultaneously.
Calculation A is the original and B the reconstruction; show same-condition
sampled response/white, signed B−A, max and RMS record differences. Verified original CIE 1931/1964 observers
and suitable sampled white enable XYZ, common-white L*a*b*, ΔE00 and ΔE76;
generic functions still have relative responses only. D65 is never
substituted for a different reference light.

A graph marks exact retained readings. Evaluate all possible 5 nm offsets
(at most 20) on the same record/conditions to show alignment sensitivity. Largest observed
sample RMS, relative response L2 and available ΔE00 are reported separately,
ties keeping the smallest phase. This finite tested-phase spread is
**not** a bound on unobserved reflectance, instrument error or physical
colorimetric accuracy. A narrow retained feature can be incorrectly spread
to nearby dropped bins by linear interpolation; a shifted grid can entirely
miss the feature. An apparently identical weighted response does not imply
spectral equality.

Original numerical control with exact official CIE D65 and 1931 2° tables:
all 81 original fractions .25 except one authored spike to 1 at 565 nm.
The full 5 nm sampled XYZ is (26.124048274, 28.409097552, 27.229593703)
and sampled white is (95.042966940,100,108.880054703). At nominal 20 nm,
phase 0 drops the spike and produces XYZ (23.760741735,25,27.220013676),
ΔE00 ≈ 7.143939904 and ΔE76 ≈ 7.278650231. Phase 5 retains the spike
but linearly spreads it, giving XYZ (33.202027916,38.526428555,27.268313853),
ΔE00 ≈ 12.397271313 and ΔE76 ≈ 18.098454211. These fixtures are not
measured paint, a representative pigment or a universal error claim.

Reports own the exact source reflectance and reference SPD/observer receipts.
Successful selected-source/reference replacement or clear, or changing
the sample/grid controls, expires this independent report; malformed
replacement, unrelated sample/alternate changes and other Spectral Pair or
CAM16 operations leave it unchanged. Copy explicitly retains all 81
original/estimated values, retained-node markers, source receipts, chosen
comparison and each phase diagnostic. None of the reconstructed values
becomes an admitted spectral table or brush/palette/atlas/document input.

Scientific context:
- [ISO/CIE 11664-3:2019, CIE tristimulus values](https://www.cie.co.at/publications/colorimetry-part-3-cie-tristimulus-values-2):
  standard calculation uses 1 nm over 360–830 nm, with documented abridged
  methods up to 5 nm and 380–780 nm when appropriate. This larger-interval
  numerical holdout into the app's existing 5 nm approximation is not a
  certified standard procedure or a replacement for appropriate measurement.
- [CIE 167:2005, recommended spectral tabulation practice](https://cie.co.at/publications/recommended-practice-tabulating-spectral-data-use-colour-computations):
  choice of grid and compatible tabulations matters. Linear reconstruction
  here is an explicit bounded educational choice, not a claim that it is
  the CIE-recommended reconstruction for every measurement.
- [Y. Ohno, Obtaining Spectral Data for Colorimetry (2003)](https://www.nist.gov/publications/obtaining-spectral-data-colorimetry-0):
  evaluates interval, bandpass and wavelength errors as distinct mechanisms.
- [Lehtonen, Parkkinen and Jääskeläinen, Optimal sampling of color spectra (2006)](https://doi.org/10.1364/JOSAA.23.002983):
  sampling needs depend on spectral content and illuminant. The holdout
  changes only reflectance and cannot recover instrument bandpass, unknown
  intervening narrow features, spectral tails or true specimen variation.

Official files remain local and unbundled. Set MENRVA_TEST_CIE1931_CSV
and MENRVA_TEST_D65_CSV, then run ignored tests
spectral_grid_verified_d65_cie1931_independent_holdout_xyz_lab_and_deltae
and munsell_native_spectral_grid_verified_cie_source_xyz_lab_and_copy.
Default fixtures cover exact nodes/endpoints, generic refusal and source custody.
