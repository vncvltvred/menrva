# Three equal fluorescence gates: authored lifetime arithmetic

**Scientific Atelier → Pigment Lab → Explore time-gated fluorescence (authored
counts)** is a detached educational worksheet, not an acquisition, a calibrated
FLIM estimator, a multi-emitter decomposition, a pigment identity database or a
paint operation. It is deliberately independent of the existing visible
fluorescence spectral-power budget, Kubelka–Munk mixture, authentic CIE inputs,
brush color and live paint.

## Declared model

Assume one ideal excitation impulse, equal sensitivity/exposure, a positive
common gate width (d) equal to the separation of adjacent gate starts, and an
identical, explicitly authored background count in each gate. No subsequent
excitation, measured detector response or real specimen is represented.
The user supplies three nonnegative integer integrated counts (G_1,G_2,G_3)
(including that background (g)), not point intensity samples.

If the emission is (A e^{-t/\tau}), its ideal corrected integral in consecutive
gate (j) (indexed from zero) is

```text
D_j = integral[j*d to (j+1)*d] A*exp(-t/tau) dt
    = A*tau*(1-exp(-d/tau))*exp(-j*d/tau).
D_j = G_j-g
b/a = exp(-d/tau_12),  c/b = exp(-d/tau_23)
tau_12 = d/log(a/b),  tau_23 = d/log(b/c)
```

where `(a,b,c) = (D_0,D_1,D_2)`. Here `d` is supplied in integer ps and
the displayed lifetime uses ns. Each pair gives an apparent lifetime conditional
on the single-exponential assumption in that pair. The first two gates predict
a third corrected integral of exactly (b^2/a). A common ideal lifetime is
reported only when the exact integers satisfy (a c=b^2). Otherwise both
pairwise values remain visible but there is no shared lifetime result.
This is exact synthetic algebra, not a noise tolerance, likelihood, model
selection, confidence interval or evidence of physical significance.
A matching three-gate progression does not prove one physical emitter.

Bounded input: gate width 1–1,000,000 ps, integer observed/background counts
0–1,000,000,000. Each corrected count must be positive; both corrected pairs
must strictly decrease for a finite positive lifetime in this model. Equal or
increasing counts are refused rather than returning infinity, a signed
nonphysical lifetime or an ideal zero. All count products fit in signed
64-bit storage. The exact residual is represented as `(a*c-b*b)/a`;
its sign is computed before floating division, not by subtracting rounded
values. Near-equal ratios use `log1p((a-b)/b)`. A finite positive lifetime
is checked explicitly; the input bounds are software limits only.

## Source and chart custody

The actual chart uses three equal consecutive time slots and a common linear
count scale. Background and corrected signal form stacked bars; the third
gold line is the predicted *total* (corrected prediction plus background).
No pictorial curve is reconstructed. Numeric ratios, prediction and residual
appear both as exact count fractions and derived floating values. Copy emits
exact input integers, fractions and round-tripping numeric values, including
the active model limits and missing uncertainty/instrument-response status.
The separate draft cannot relabel a previously evaluated chart or receipt;
only a successful Evaluate replaces it. The default is an original authored
synthetic example, not a published/material specimen record.

```text
d=2000 ps, observed=[105,55,30], background=5
corrected=[100,50,25], common lifetime 2/ln(2)=2.885390081777927 ns
predicted corrected third=2500/100=25, residual=0/100
```

Changing only observed third count to 40 yields corrected `[100,50,35]`,
the same first-pair lifetime and a longer second-pair apparent lifetime;
residual `1000/100=10`, no common result. Setting it to 5 (zero corrected
signal) or 55 (flat second pair) refuses the draft and retains the former
admitted report. For exact integer `[1000000000,999999999,999999998]` and no
background, the residual numerator is **−1**, even when binary floating
division rounds the predicted third integral to the observed integer;
no common result is emitted. The exact rational `-1/1000000000` preserves
the discrepancy even if it cannot be visually separated on a chart.

## Research basis and limits

* [Silva, Domingues and Morgado (2018), Accurate Rapid Lifetime
  Determination on Time-Gated FLIM Microscopy with Optical Sectioning,
  Eq. 1 and §4](https://doi.org/10.1155/2018/1371386).
  Derives the equal-duration integrated-pair relation and studies response
  deconvolution. Real excitation and detector timing spread influence the
  measured decay; an uncorrected ratio need not be a physical lifetime.
* [Chang and Mycek (2010), Enhancing precision in time-domain
  fluorescence lifetime imaging, §§3–4](https://doi.org/10.1117/1.3494566).
  An actual acquisition and uncertainty study shows dependencies on gate
  placement, signal level and detection noise, including non-Poisson
  contributions. This worksheet does not assume that an authored integer
  count supplies a real measurement variance.
* [Mattana et al. (2022), Automated Phasor Segmentation of Fluorescence
  Lifetime Imaging Data for Discriminating Pigments and Binders Used in
  Artworks](https://doi.org/10.3390/molecules27051475).
  Studies physical artistic samples and time-correlated detection with
  phasor analysis. Pigment/binder combinations, optical interference,
  quenching and sample conditions complicate interpretation. Our worksheet
  has neither those measurements nor their analysis.
* [Wilda et al. (2023), Visualising Varnish Removal for Conservation of
  Paintings by Fluorescence Lifetime Imaging](https://doi.org/10.1186/s40494-023-00957-w).
  Actual collection-conservation imaging motivates why temporal information
  can supplement steady-state emission; it does not establish that this
  authored worksheet can characterize any varnish or artwork.

Measured interpretation would require admitted timing/response calibration,
pulse and acquisition conditions, filter/detector metadata, raw count
provenance, known uncertainty/background model, appropriate decay fitting
and independent sample evidence. No IRF or uncertainty is supplied,
estimated or inferred here. Multi-exponential emitters, optical reabsorption,
quenching, spectral response, acquisition saturation, gain/time-varying
background and measurement noise are out of scope. No real measurement
or optical correction is claimed.

## Qualification selectors

* Core: `fluorescence_gate_integral_and_exact_single_decay_consistency`,
  `fluorescence_gate_near_unity_exact_residual_and_refusals`.
* Desktop: `native_fluorescence_lifetime_gates_actual_chart_clipboard_refusal`
  checks actual egui stacked rectangles and prediction line, native
  AccessKit edit, actual Copy, changed/refused/recovered draft.
  `native_lifetime_gate_route_preserves_spectral_pigment_owner` checks
  the actual opt-in Pigment Lab route remains separate from the mixture.
* The companion independent high-precision oracle supplied with the
  source handoff uses exact rational count arithmetic and integrates the
  ideal exponential over all three equal gates. Native fixtures must be
  run separately; source checks do not establish platform results.
