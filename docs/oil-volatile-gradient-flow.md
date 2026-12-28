# Wet Material: chronological volatile-gradient flow

This optional live control is a reduced-order, contact-driven directional
redistribution of actual retained age-tracked mobile paint. It is not a
new drying or chemical time simulation. The separate Film Lab Marangoni
experiment still owns its own detached area, volume and tracer fields and
its independent diffusion; it never supplies these native artwork values.

## Physical motivation and limits

Cavadini, Erz, Sachsenheimer, Kowalczyk, Willenbacher, Scharfer and Schabel,
*Investigation of the flow field in thin polymer films due to inhomogeneous
drying*, Journal of Coatings Technology and Research 12 (2015), 921–926,
[DOI 10.1007/s11998-015-9725-9](https://doi.org/10.1007/s11998-015-9725-9),
[university-hosted full paper](https://www.mvm.kit.edu/download/ame/AME_Veroeffentlichung_J_Coat_Technol_Res_Kowalczyk_Sachsenheimer_2015.pdf),
Fig. 1, results and discussion, and Figs. 9–12: they measure liquid surface
and subsurface motion under locally different drying conditions and observe
bulk material transport and a remaining surface-height feature. Viscous
resistance suppresses this motion during solidification. Their experiment
is a specific polymer coating, not artists' oils or a brush stroke.

Miyamoto, Kaneda and Fukai, *Specific Behaviors of Polymer Solution Droplets
on Surfaces due to Solutal Marangoni Effect*, J. Chemical Engineering of
Japan 43 (2010), 618–622, [DOI 10.1252/jcej.43.618](https://doi.org/10.1252/jcej.43.618),
[publisher abstract](https://www.jstage.jst.go.jp/article/jcej/43/7/43_43.618/_article/-char/en),
report opposite flow direction under different material systems. This source
is used only for the stated qualitative result, not inferred coefficients.

The present model already has an explicitly virtual volatile-like
concentration at each retained cohort's exposed depth cell and independently
scales that cohort's offered mobile stock by its surface workability.
A distinct **lateral comparison** of actual neighboring cohort-derived
values can influence direction even on level paint and a stationary brush
dab. It is not another scalar workability multiplier, a measured surface
tension coefficient, a chemical mixing formula or a full Marangoni,
lubrication or viscoelastic fluid solver. The model cannot resolve which
cohort physically sits on top or an actual shared interface. It uses the
mobile binder-weighted proxy described below, not measured stratification,
temperature or real solvent concentration. The direction is explicitly
selected because it cannot be inferred without actual surface-tension
measurements for the formulation.

## Native ownership and arithmetic

- Signed session control S in [-1024,1024]. Default zero is the exact earlier
  behavior. Positive chooses movement toward higher retained tracer; negative
  chooses lower. Both exist only for chronological spectral material.
  Core refuses the nonzero control on legacy/palette-only material or an
  ordinary untracked Film step, rather than inventing its chemical history.
- For each known cohort take its current canonical exposed-depth-cell
  volatile value v, within the model's original dimensionless bounds.
  Quantize to q=floor(65535 v). A writable cell with original mobile binder
  amounts b_i has T=floor(sum(b_i q_i)/sum(b_i)). A cell with no mobile binder
  has no comparison, not zero. Fixed material and the not-yet-deposited fresh
  brush charge do not contribute. Cohorts retain their own chemistry after
  any movement; the model does not assign newly mixed reaction states or
  exchange separate local tracer molecules.
- On a writable cardinal face with two comparable original values let D be
  the positive selected-direction difference, otherwise zero. Let Q=1024,
  g=floor(D Q / 65535), and d=floor(floor(abs(S) g / Q) touch / Q), with touch
  the existing effective donor contact after paper/relief and stamp controls.
  Gradient volume offer is floor(floor(C d / Q)/4), where C is the original
  responsive age-eligible mobile donor budget, including independent global
  viscosity, mobility and optional pigment crowding. Equal tracer, no real
  touch, absent mobile binder and integer sub-quantum differences give no
  separate offer. It is an original bounded virtual face response inspired
  by the measured qualitative directional mechanism, not its SI equation.
- This offer and its drive join the existing donor face sum and yield
  response. The combined accepted face flux still shares the same single
  original C and the receiver's original capacity. Other established
  directional drag, height leveling and pressure squeeze retain their own
  equations; mobile-film depth only attenuates its existing leveling and
  squeeze pair. Capture the original local age rows for each real pulse,
  and do not relay arrivals within that pulse. Subsequent real dabs observe
  the new distribution through the same chronological owner.
- The accepted material moves with its exact cohort identity and proportional
  channel stock, never fixed network. No autonomous flow or elapsed time is
  introduced. No extra pressure, solvent stock, pigment stock, oxygen or
  chemistry mutation; the separate explicit advance alone evolves cohorts.
  As with earlier flow, existing pickup/deposit is a distinct later phase
  and may independently change canvas/brush stock. No format change.
- Allocate one small optional cohort table and lazy bounded per-ROI tracer
  rows only when the signed option is nonzero. The maximum 256×256 raster
  ROI and existing cumulative work/custody limits remain in force; optional
  work is explicitly charged. No default-path new buffer or timer.

Primary-source measurements motivate the mechanism only. Values are virtual
artistic settings, not prescriptions for paint formulation, solvent handling,
drying schedules or real-world treatment.
