# Paired-illuminant spectral mismatch attribution

**Munsell → Study → Measurements → Spectral Pair Lab → Paired illuminant
mismatch attribution.** The existing pair calculation already shows residual
and alternate-condition mismatch. This separate diagnostic explains the
signed wavelength contributions to that change. It needs admitted A/B
reflectance records (the same complete scope/method and origin), two
explicitly admitted reference and alternate SPD records, and one admitted
reference observer. An alternate observer is deliberately not used.
Pigment drawdowns or mixture spectra may be imported as their actual
measured-declared or authored reflectance records; no spectrum is derived
from RGB, a Munsell chip, a color match or a mixture's numerical color.

For each recorded wavelength i and component j, let d_i=R_B(i)−R_A(i).
With the exact same sampled observer c_j, raw weight w_i=L_i c_j and
normalization k=100/Σ_i L_i c_2, each condition has normalized weights
W^r and W^t. Each illuminant has its **own** actual sampled diffuser white.
The existing integration safely scales SPD and matching functions by common
maxima first; both pair calculation and attribution share that kernel.

Reference signed contribution C^r_ij=d_i W^r_ij; alternate C^t_ij=d_i W^t_ij.
Direct illumination reweighting C^s_ij=d_i(W^t_ij−W^r_ij). Therefore the
alternate within-condition pair response is the reference within-condition
residual plus the signed reweighting sum. The reweighting is not an
absolute physical power change, a cross-white Lab difference, or an
adaptation transform. Neither source is modified to force an exact match.

For each linear component and each condition independently show positive
sum P, magnitude N of negative terms, compensated signed net and total
activity P+N. Algebraic cancellation is 2 min(P,N)/(P+N) when activity
is positive; undefined when both sums vanish. This ratio is not a
perceptual metric. The signed plot uses a common component scale across
all three modes; the selected band displays actual reflectance difference,
two normalized weights and all three contributions. Signed sums and
positive/negative partitions must close against the ordinary pair vectors
and their difference within an arithmetic roundoff allowance, scaled to
the sampled diffuser whites (512 f64 machine epsilons per condition).
The displayed closure is a numerical check, not instrument error.

The two ordinary pair responses and CIE Lab/ΔE if permitted remain
separate under their respective whites. A residual in the reference
condition is retained and never declared an exact metameric match.
Generic functions have relative response components only. The exact
standard observer identity gates are unchanged. Exact original SPD receipts
are retained, along with peak-normalized SPD shape difference and L1
change in observer weights. A different label, globally scaled SPD or
different power only at an observer-unweighted wavelength need not
produce changed effective weights.

Original controls (not physical measured paint):
- Toy three-component weighting: reference contributions cancel to zero;
  the authored alternate SPD doubles the fourth weighted bin. Each
  alternate component mismatch is −25/3, comprising +25/3 and −50/3
  contributions. The reweighting sum is −25/3; cancellation fractions
  are 1 reference, 2/3 alternate, 0 for the reweighting. Identical spectra
  have zero activity, not 100% cancellation.
- Independently computed original four-bin numerical nullspace fixture on
  actual admitted D65/CIE 1931: A=.5 at all bands; B differs only at
  460 (.4979630783729242), 530 (.5939390425121143), 580 (.3293209158650963)
  and 630 nm (.75). Reference mismatch is numerical zero. Explicit
  authored test SPD uniform 1 except 630 nm=3 yields sampled signed
  XYZ mismatch approximately (1.554067101, .598650627, .001444295), with
  within-condition ΔE00 ≈3.334089956. The 630 nm signed reweighting alone
  is (1.566962251, .646396321, .0001219615); other wavelengths offset
  it. The alternate is not a physical lamp or a standard illuminant.

The independent frozen report preserves exact original A/B, both SPD
records and observer. Successful relevant import/clear expires it;
failed import, alternate-observer replacement and other study controls
do not. Copy the complete 81-row receipt including exact source hashes,
actual conditions, weights, signed contributions and closure statistics.
No computation commits a color, changes artwork, or replaces an
admitted source. This is not ISO/CIE's special metamerism index, a
correction of an initially non-matching pair, a color-rendering quality
assessment or prediction about an individual observer.

Research: [CIE metamerism index terminology](https://cie.co.at/eilvterm/17-23-007);
[CIE special metamerism index and change in illuminant/observer](https://cie.co.at/publications/special-metamerism-index-change-observer);
[ISO/CIE daylight-simulator assessment](https://cie.co.at/publications/standard-method-assessing-spectral-quality-daylight-simulators-visual-appraisal-and);
[Wyszecki (1968), intersections of spectral reflectance curves](https://doi.org/10.1364/JOSA.58.000032);
[Metamer mismatching underlies color difference sensitivity (2021)](https://pmc.ncbi.nlm.nih.gov/articles/PMC8626845/);
[NIST metamerism definition](https://www.nist.gov/glossary-term/39341).
The signed linear accounting is an educational diagnostic, not their
published standardized metamerism index methods.

For exact original CIE positive fixtures, set MENRVA_TEST_CIE1931_CSV
and MENRVA_TEST_D65_CSV; run the named ignored
spectral_mismatch_attribution_verified_cie_d65_authored_nullspace_control
and munsell_native_spectral_mismatch_attribution_verified_d65_separate_test_spd.
No original CIE bytes acquired or bundled by this study.
