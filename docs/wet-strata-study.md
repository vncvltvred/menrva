# Spectral Strata Study

Desktop: Scientific Atelier → Wet Material → Spectral Strata Study. After an actual full-spectral (kind4) material stroke, explicitly capture a settled cell in the selected material owner. Zero stock in a real spectral store is a valid transparent sample; a fresh ordinary RGB layer, merely prepared palette, legacy illustrative (kind3) store, missing/foreign binding, busy source, out-of-range coordinate or incompatible model owner is refused. Existing single oil-store admission is unchanged.

Capture reads the seven actual RGBA8 *data* planes for one pixel with the native read receipt and exact immutable palette binding, store ID and layer/plane revisions. All twenty stock bytes, opacity sentinels and reserved byte are admitted with the existing canonical codec. Chronological stores additionally decode their original bounded age book and compare its exact projected selected cell. This is a local cell witness, not a full-image validation claim; full native mutation and persistence checks remain independent. The sample retains original mobile and fixed amounts, palette and snapshot identity. Opening, capturing, calculating, recapturing or dismissing this study does not switch modes, finish a pending pen stroke, flush an edit, select a brush color, create a palette, advance model time, change a document or public material layer, or make an undo step. Changing selection/revision/planes or busy state makes an existing snapshot visibly detached/stale; an existing frozen study remains inspectable, not automatically refreshed.

The hypothetical stratum uses the same immutable palette and explicitly chosen five conserved model quantities, capped at 65,535 total, on a neutral flat reflectance backing [0,1]. It is never an inferred underlying surface, real material or second retained store. Actual mobile and fixed quantities are summed for optical projection exactly as in the existing Wet Material spectral renderer. The existing measured-declared / model protocol and assumed depth-unit scale are retained, not silently calibrated. Both captured and declared films use the actual existing 81-band isolated slab calculation, from identical K/S mixing and black-backed intrinsic two-flux routine; the existing RGBA conversion and rendering stay unchanged.

A reciprocal passive diffuse slab has reflectances r_f and r_b and shared transmittance t, satisfying r_f+t<=1, r_b+t<=1. For the current homogeneous slab, r_f=r_b. For each of 81 wavelengths, lower-stack return B_n=rho, D_i=(1-r_bi)+r_bi(1-B_i+1), B_i=r_fi+t_i*(t_i/D_i)*B_i+1. From unit downward incidence, d_i+1=d_i*(t_i/D_i), u_i+1=B_i+1*d_i+1; the slab's raw loss is a_fi d_i+a_bi u_i+1, and ground loss=(1-rho)d_n. Here a_f=1-r_f-t and a_b=1-r_b-t mathematically; for actual homogeneous K/S bands the trace retains their directly evaluated stable absorption in both directions instead of reconstructing it by subtracting rounded R/T. Ideal closed cavity limit with D=0 and t=0 passes no input into the lower cavity. Each band independently requires finite passive fractions and absolute energy residual <=2e-12; invalid results are not published. Model comparisons shown: captured alone; declared film above it; declared below it. All use the exact palette's original authenticated CIE D65 and CIE 1931 2° files, existing relative response and D65/sRGB numerical display conversion, separately marked gamut clipping. Relative Y shares are a luminance-weighted diagnostic, not per-band incident radiant power; the exact per-band loss arrays and balance maximum are kept independently. No spectral inference from ordinary RGB; no claims for wet/dry optical differences, directional transport, Fresnel interfaces, gloss, relief, physically calibrated thickness, actual stratigraphic order or print/monitor color proof.

## Optional transmissive backing

**Allow rear transmission (virtual backing)** is a separate detached
comparison mode. The default is the original opaque terminal and retains
its exact result. Declare neutral wavelength-independent diffuse backing
reflectance `rho` and transmission `tau`, both between zero and one with
`tau <= 1-rho`; invalid input is refused without clipping or renormalizing
the declared fractions. **Use maximum passive transmission** explicitly sets
`tau` to `1-rho` for a lossless backing without clipping another declaration.
There is no incident light from behind the terminal
and light escaping it does not return. The backing is not a real measured
transparent support, another actual layer, or inferred from RGB.

For a fixed `rho`, repeated return above the terminal is unchanged. From
the same stable trace, let `d_n` be the downward flux incident on its front.
The terminal absorption is `(1-rho-tau)*d_n`; rear exiting transmission is
`tau*d_n`. Their sum equals the original opaque boundary's nonreturned
flux. At `tau=0` the original slab losses, ground loss, reflection and
numerical front display are exact. A clear film over `rho=0,tau=1` transmits
all incident flux; a perfectly reflecting film admits no rear flux. The
original directly evaluated finite-slab loss remains authoritative rather
than reconstructing it by subtracting rounded reflection and transmission.
All five shares (front return, captured-film loss, declared-film loss,
backing absorption, rear exit) must close each of 81 wavelengths within
the same 2e-12 absolute balance bound. Three film-order results show
separate numerical front reflection and rear transmission reference
swatches, relative D65/1931 Y diagnostics (sum 100), and expandable
per-band fractions. Rear transmission is a stimulus under the same declared
*front* illumination, not a simulated rear lamp, display-alpha value,
measured luminance or calibrated filter.

All actual and hypothetical film quantities remain the same independent
finite inventories. A nonzero charge of optically empty model binder has
positive assumed thickness but can transmit identically to an empty slab:
optical values never debit, infer or redefine material quantities. Neither
the current raw planes, visible paint, palette, brush, chronology, nor
undo history is changed. This is not a live optical layer compositor and
does not replace the existing RGBA preview or the separately declared
finite spectral backing-layer study. A real directional/refractive
boundary, fluorescence, specular interfaces, measured support spectra,
rear illumination, or calibrated heterogeneous paint transport would
require their own admitted data and model.

The compositional precedent includes [Hébert, Hersch and Becker (2007)](https://doi.org/10.1364/JOSAA.24.002628)
and the reflected/transmitted sheet comparisons of [Hébert, Hersch and
Simonot (2008)](https://doi.org/10.1364/JOSAA.25.002066).
[Prahl, van Gemert and Welch (1993)](https://doi.org/10.1364/AO.32.000559)
illustrate measuring distinct reflection and transmission and treating
different interfaces in a more general adding-doubling transport model.
No fitted optical coefficients, angular scattering, or measured interface
parameters from these studies are transplanted into this virtual terminal.

Scope: 28 bytes of material payload (GPU read staging may be larger), one bounded immutable palette, optional existing bounded age book (up to 64 cohorts and 65,536 fragments/2 MiB metadata envelope), two intrinsic 81-band films and three 81-band stacks per explicit calculation. The age book parser operates after releasing the State lock; actual GPU read and source identity capture are locked; there is no GPU read or re-render on ordinary UI frames. A later regional study or real optical layer compositor requires separate read/runtime budgeting and material store ownership; this first tranche deliberately does not change the single-owner guard.

Scientific sources and boundaries:
- P. Kubelka, *New Contributions to the Optics of Intensely Light-Scattering Materials*, JOSA 38 (1948), DOI [10.1364/JOSA.38.000448](https://doi.org/10.1364/JOSA.38.000448): finite diffuse layers and internal return model. This implementation reuses the existing stable finite-slab routine rather than deriving a new chemistry.
- M. Hébert et al., layered reflectance and transmittance, [JOSA A 25, 2066 (2008)](https://opg.optica.org/viewmedia.cfm?seq=0&uri=josaa-25-8-2066): layered reciprocal/asymmetric transfer. No claim the reduced-order slab represents specular glazing interfaces or all heterogeneous paint.
- Original CIE D65 and CIE 1931 2° data already authenticated by the immutable palette. Relative response and numerical display conversion use the existing software reference, not monitor calibration.

Native gates:
- cargo test --locked -p menrva-core --lib wet_strata_ -- --nocapture (require TWO PORT and SPLIT SLAB markers).
- PROCRAFT_PIGMENT_D65_CSV and PROCRAFT_PIGMENT_CMF_CSV point at the existing authorized original local files, then cargo test --locked -p menrva-core --lib actual_kind4_wet_strata_capture_native_untouched_and_stale -- --ignored --nocapture (require NATIVE CAPTURE marker; both palette-only and aged paint, actual raw+visible+immutable owner+history state, refusals, and post-undo frozen comparison).
- Same actual authorized CIE files and headless GPU, cargo test --locked -p menrva-desktop --bin menrva native_wet_strata_panel_actual_capture_and_compare_controls -- --ignored --nocapture (require UI marker; actual egui capture and compare buttons over native material, no editing changes).
- Re-run existing native spectral projector/unit tests, core age and original desktop Studio user journeys before claiming integration ready.
