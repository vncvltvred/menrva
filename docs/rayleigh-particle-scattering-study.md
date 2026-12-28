# Rayleigh sphere scattering: per sphere versus equal particle volume

The existing Paint Film Lab Hiding & Coverage takes declared illustrative
two-flux coefficients, clear/angular interface experiments use dielectric
boundary reflection, and measured/model pigment-mixture and coherent-film
tools use different optical mechanisms. None derives the dilute
single-sphere scattering cross section from a declared particle radius
and real dielectric contrast. This independent leading-order experiment
does not replace K/S, Fresnel, appearance models, or actual paint.

## Primary evidence and limits

* Su et al. (2021), [Simultaneous and independent capture of multiple Rayleigh dielectric nanospheres with sine-modulated Gaussian beams](https://doi.org/10.1038/s41598-020-80470-3),
  equation (8), gives the Rayleigh scattering cross section of a
  dielectric sphere in a medium with relative refractive index.
  The present experiment uses only that optical cross section, no
  optical force, trapping or beam model.
* Cox, DeWeerd and Linden (2002), [An experiment to measure Mie and
  Rayleigh total scattering cross sections](https://doi.org/10.1119/1.1466815),
  report visible-range experimental comparisons for dielectric
  spheres in suspension. Larger particles need the more general
  Lorenz–Mie solution. This worksheet does not fit their data.
* Labidi et al. (2025), [Dipole-like scattering by Rayleigh-sized
  particles with medium-matched real and general imaginary part of the
  refractive index](https://doi.org/10.1016/j.optcom.2025.131515),
  introduction, explicitly distinguishes the external size requirement
  x≪1 and internal requirement |m x|≪1. Real index matching alone
  does not eliminate scattering by absorbing particles. Here no
  imaginary refractive index or absorption is allowed.
* [Effect of particle size on pigments colour](https://doi.org/10.1002/col.22062)
  reports optical/colorimetric studies of differently ground
  historical-pigment specimens. Actual optical properties depend on
  more than radius; the present hypothetical nanospheres cannot
  represent those paint specimens. Independent particle scattering
  also depends on dispersion state and correlations, as illustrated
  by [Multiscale dispersion-state characterization of nanocomposites
  using optical coherence tomography](https://pmc.ncbi.nlm.nih.gov/articles/PMC4997610/).

The worksheet assumes isolated homogeneous isotropic, lossless,
nonmagnetic dielectric spheres embedded in an infinite homogeneous
lossless medium with constant real absolute refractive indices across
the considered vacuum wavelengths. Two independent monodisperse
populations have the same medium, sphere material and particle-volume
fraction but independently authored radii. Neither interactions,
near-field coupling, particle correlations, shape, size distribution,
multiple scattering, absorption, spectral dispersion, path length
or detector acceptance is modeled. At nanometer sizes an actual bulk
dielectric index may not even describe a real particle; it is a declared
hypothetical continuum property here. The radii admitted by the
conservative size gate are much smaller than most ordinary artists'
pigments. No inference from an RGB color or named pigment, no
calibrated actual scattering or color prediction is made.

## Exact declared conditions and small-particle admission

Q=1024. The two sphere radii a_q are Q10 nanometers in [1,16].
The medium and particle real absolute indices n_m,q and n_p,q are
Q10 in [1,2]. The shared sphere volume fraction φ is authored in
ppm [0,1000] (0–0.1%). This is a deliberately low virtual concentration,
not a proof of independent scattering for real suspensions.

For vacuum wavelength λ0, wavenumber k_m=2π n_m/λ0, relative
index m=n_p/n_m, exterior size x=k_m a and interior size m x.
The modeled wavelengths are all 81 points 380–780 nm, step 5 nm.
Both size parameters decrease with wavelength because the declared
indices are constant. The exact admission using π<22/7 is

```text
upper = 44 a_q max(n_m,q,n_p,q)/(7*380*Q²)
upper ≤ 1/10
```

for both radii. This guarantees the external and internal
dimensionless parameters are each below one tenth over the entire
declared waveband. It is an intentionally restrictive numerical
domain for a leading-order approximation, not a guarantee of an
actual optical accuracy or proof of material validity. Even zero
contrast or zero concentration cannot bypass it. Both actual
shortest-wavelength parameters and the exact rational upper bound
are included in the receipt.

## Distinguishing the quantities

For these real lossless dielectric indices, define the signed
polarizability factor exactly as a ratio of integer squares,

```text
D = (n_p² − n_m²)/(n_p² + 2 n_m²)
  = (m²−1)/(m²+2)
Q_sca = (8/3) x⁴ D²
C_sca = π a² Q_sca
N = φ / ((4π/3) a³)
β_s = N C_sca
```

Q_sca is the dimensionless scattering efficiency (scattering cross
section divided by geometric cross section). C_sca is a total
single-sphere scattering cross section, reported in nm². N is the
number of spheres per cubic metre at the common volume fraction,
with a converted to metres. β_s is the independent-sphere scattering
coefficient per metre; equivalently (3φ/(4a_nm)) Q_sca × 10⁹.
The code checks this direct expression against N times C_sca with
explicit nm²→m² conversion. This is **not** a Kubelka–Munk diffuse-
flux coefficient, material reflectance, visual color, proportion of
scatter detected in a particular direction, nor actual extinction
of a finite optical layer.

The per-sphere cross section varies with a⁶, corresponding to
equal particle count if other inputs were fixed. Actual two-population
comparison instead holds particle-volume fraction φ fixed, so N
scales as a⁻³ and β_s as a³. Both scale with λ0⁻⁴ at the assumed
constant indices. Ratios for A/B are exact rational powers of the
authored radius ratio, and 380/780 per-sphere wavelength ratio is
(780/380)⁴. If the two real indices match exactly, D and all scattering
outputs are zero with nonzero N still possible; ratio of zero
scattering quantities is undefined. A zero particle-volume fraction
leaves the hypothetical per-sphere cross section unchanged, N and
β_s zero, and makes their A/B ratios undefined. Adjacent real-index
quanta on either side of an exact match retain a small positive
cross section; they are not rounded to zero.

The default A radius 1 nm, B radius 3 nm, n_m=1.25, n_p=1.5,
φ=500 ppm has D=11/86. Cross-section B/A is 729, bulk B/A 27,
number density B/A 1/27. At 550 nm A C_sca≈5.6992254912804e−9 nm²,
B C_sca≈4.154735383143412e−6 nm², A β_s≈6.802949315494585e−4 m⁻¹,
B β_s≈1.836796315183538e−2 m⁻¹. At these indices, an authored B
radius of 4127/1024 nm passes the conservative rational gate;
4128/1024 nm fails, rather than rounded or clipped to fit.
These are illustrative dielectric numerical results, not actual
oil, watercolour or synthetic pigment specifications.

Independent high-precision verification compares the production
cross section against the electric dipole polarizability volume
form k⁴ α²/(6π), α=4π a³ D, and the direct physical number-density
product. A separate set of independent 55-digit Lorenz–Mie series
controls checks the size of the approximation difference at 96 chosen admitted points (including index contrast and the short-wave
admission edge). The largest observed relative leading-order/full-series
difference in those controls was about 0.934%, at external size .099951
and internal size .0499755. It is not the production model or a proof
of a global error bound. The sampled full-series differences are
expected because the Rayleigh formula is only leading order.

Both plotted spectra use one A/B linear scale per quantity, with
independent units and explicit zero scale fallback. The user can
inspect any of the 81 admitted wavelengths without altering inputs.
The Copy receipt retains exact declared Q10 radii and indices,
concentration, signed ratio, size-bound ratio, defined/undefined
cross-section/number/bulk ratios and selected wavelength plus all
round-trip spectral values. Refused or changed drafts leave the
admitted spectrum and receipt intact until Evaluate succeeds.
The worksheet never changes artwork or material properties.

## Before a real pigment optical model

Measure wavelength-dependent complex refractive indices, shape and
size distributions, binder properties, particle interactions and
aggregation, actual layer structure/thickness, surface/interface
reflection, substrate and optical measurement geometry. Validate
the individual and collective scattering/absorption response with
primary measurements and a model appropriate to its size and
concentration regime. Dependent scattering, multiple scattering
and spectral appearance require additional transport and colorimetric
steps. None is obtained from a declared radius/real index, and none
is implemented here.
