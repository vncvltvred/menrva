# Oil sag · incline study

Open **Scientific Atelier → Film Lab → Oil sag · incline**. This is an
independent scratch strip; no actual wet material, palette, brush, layer,
chemistry, history or ICC data is read or changed.

Choose a first/last-row patch, uniform film, two ridges or a fixed island.
Rows, initial mobile height and fixed underlay/island are an explicit setup
draft. **Load virtual strip** replaces the study only if the resulting
virtual thickness is admitted. **Reset to loaded strip** returns to that
baseline. Subsequent signed inclination, virtual yield and step controls
apply only when **Advance 1 / 16 / 64 pulses** is pressed. No timer runs.
The loaded/current charts and exact mobile/fixed ledger share one height
scale; hovering a chart row reports its quantities. Their mobile centroid
is an index along the strip, not a physical distance. The signed moment
change is an independent integer movement receipt.

## Research foundation and reduced-order law

Richard R. Eley and Leonard W. Schwartz,
[Interaction of Rheology, Geometry, and Process in Coating Flow (2002)](https://www.paint.org/wp-content/uploads/2021/09/jctSEPT02-Eley.pdf),
study the interaction of thickness, gravity and non-Newtonian rheology in
architectural coating flow. Their measurements support distinguishing these
mechanisms but do not calibrate artists' oils.

Hinton, Hewitt and Hogg,
[Obstructed free-surface viscoplastic flow on an inclined plane (2023)](https://doi.org/10.1017/jfm.2023.389),
JFM 964 A35, equations 2.3–2.5, derive the yielded-depth and depth-integrated
flux of an ideal Bingham film. This original study takes only the flat
gravity-driven limit, with no free-surface gradient or cross-slope dynamics.
A single homogeneous mixture and resistance is declared for the entire
mobile film; each quantum contains that same virtual mixture. It does not
claim calibrated binder/pigment separation or reformulate an actual color.

Let h = mobile / 4096, s = absolute inclination sine, Y = virtual yield
resistance, and C = explicit normalized step coefficient. If s·h ≤ Y,
the local film does not yield. Otherwise its yielded depth is d = h − Y/s,
and the normalized flux is

    q = C · s · d² · (3h − d) / 2.

This factorization avoids cancellation near yield and is equivalent to
q = C(s h³ − 1.5Yh² + Y³/(2s²)). With Y=0 it reduces to q=C s h³.
Above yield, dq/dh=3C h(s h−Y) ≤3C for h,s∈[0,1]; C≤1/3 therefore bounds
the scalar upwind donor response. The actual normalized integer Q10 controls
are signed inclination −1024..1024, yield 0..1024 and step 0..341.
The largest C is slightly below one third.

If m is the integer donor mobile amount, S and Yq are absolute inclination
and yield controls in Q10, H=4096, Q=1024, and A=S·m−Yq·H>0, the exact
requested integer volume is

    floor(Cq · A² · (3 m S − A) / (2 Q² H² S²)).

The denominator is never used for zero slope or a below-yield donor.
The products fit u128 at all admitted inputs. The quantization floor
does not create stock; a tiny positive mathematical flux can become a zero
virtual-unit offer.

Each explicit pulse samples the original strip before moving anything.
A donor sends to its adjacent downslope cell only; the receiving cell admits
at most its original empty height. Incoming stock cannot move again that
pulse and outgoing stock cannot lend new receiver capacity. Fixed material
cannot move or dry further. The ends are closed; capacity-clipped volume
stays in its donor and is reported. Mobile and fixed inventories, and the
signed first-moment change, are independently checked before publishing a
batch. This is a discrete virtual enclosure, not a physical maximum
film thickness or a claim of global stability for fully coupled real flow.
The core admits up to 128 cells, 64 pulses per action and 4096 per strip
(≤8192 original cell evaluations per action); the UI presents 3–32 rows.

For a single 4096-unit patch toward an increasing index, s=1,Y=0.5,C=0.25,
the exact first accepted flux is 320; the next is 213. In the three-cell example with two empty
starting positions behind it, the first two profiles are
[3776,320,0] and [3563,533,0]. Zero yield gives 1024 in the first pulse;
horizontal or within-yield conditions give zero. Reversing inclination
mirrors the result. A fixed island and a saturated receiver are separate
closed-capacity controls, not a surface-tension or substrate absorption
calibration.

No pressure-gradient smoothing, capillary/contact-line motion, cross-slope
flow, inertia, evaporation, oxidation, wall-clock time, temperature coupling,
thixotropic recovery, differential migration of carrier/pigment, real
surface geometry or deformable brush physics is modeled here. This isolated
study does not automatically integrate with live Wet Material or chronological
cohorts, and uses no model coefficients fitted to measured oil paint.
