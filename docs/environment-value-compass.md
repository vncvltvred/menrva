# Environment value compass

The Lighting Studio's Environment menu includes an optional, initially
collapsed **Environment value compass**. It examines six virtual white matte
planes facing right, left, up, down, toward and away from the viewer. Use it
to see the diffuse value balance and colour casts supplied by the current
environment before changing lights, texture paint or exposure.

The study borrows the actual applied environment's nine cosine-convolved
spherical-harmonic coefficients, and uses the same axis transform and
nonnegative irradiance evaluator as the model's diffuse environment light.
Studio camera axes are used while the studio is open; otherwise the model's
current camera-relative lighting turn is used. A selected or saved environment
name alone is not enough to establish that a panorama has been applied. While
the replacement waits for its ordinary renderer frame, the study explicitly
reports that it is waiting. It does not force a prefilter, render a picture,
read pixels back or reparse a panorama.

The six samples are relative linear RGB. Y uses the linear sRGB luminance
weights (0.2126, 0.7152, 0.0722). The value bars share the largest of these
six sampled Y values. The illustrative sRGB swatches share one maximum RGB
channel, not independent normalization or a measured display appearance.
Exposure is shown separately, including the six Y values multiplied by its
current setting. Signed opposite-plane contrast is (A−B)/(A+B), with a dark
pair reported as undefined. The six-plane minimum/maximum Y ratio is similarly
undefined at zero light. These six directions do not establish global extrema.

This is a bounded numerical study of the renderer's low-order diffuse
environment approximation, not lux, instrument measurements, a calibrated
monitor, incident radiance at an actual surface, or a complete rendering of
the model. It excludes point lights, gloss, normal and occlusion maps,
surface geometry and pigment. No artwork, model texture, brush, profile,
lighting parameter or undo state is changed by reading the study.

The low-frequency irradiance representation is described by Ravi Ramamoorthi
and Pat Hanrahan, *An Efficient Representation for Irradiance Environment
Maps*, SIGGRAPH 2001, pp. 497–500,
https://graphics.stanford.edu/papers/envmap/ .
