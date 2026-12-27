# Selected normal-map orientation

Canvas Information → Layers includes a collapsed **Selected normal-map
orientation** study for the current model texture set. Analyze explicitly
reads the retained RGBA8 normal texture associated with that material, not a
detached example normal or an image of the lit model.

The report identifies every retained raw byte by SHA-256, with exact whole-map
texel counts for the renderer's eight neutral-centre zero-direction RGB8
triplets, valid negative-Z directions, and nonopaque/zero alpha. A normal
texture's alpha is not interpreted as coverage by the normal shader. The
report describes the retained data which the renderer reads, not necessarily
the undecoded original image's bytes. Negative-Z orientations are reported,
not declared invalid art.

For angular work, maps through 256 pixels square use every texel. Larger
maps use a deterministic centre of each of 256×256 equal texture-coordinate
strata, so isolated defects may be missed in the angular results (not in the
exact integrity scan or digest). Vectors decode as (2R−255,2G−255,2B−255)/255,
with no display gamma or ICC transform. The eight zero-direction RGB8
triplets are excluded from normalized angles. Reported tilt is degrees from
encoded +Z, and azimuth is divided into eight 45-degree sectors centred on
encoded +U and +V directions. Samples within five degrees of either pole
have no stable azimuth for this study. The pre-normalization vector length
and mean normalized vector are dimensionless. The resultant length
(0–1) summarizes directional agreement, not physical roughness.

The retained byte owner is borrowed under the session lock and analyzed
outside it, with a maximum of 4096² texels and 65,536 angular samples. The
report has a weak identity receipt; replacing the map or selecting another
texture set invalidates the displayed study. Reopening a model does not
carry over an old report even if the bytes match. No continuous scanning,
GPU work, repaint/readback, repair of the map or artwork change is performed.

This is texture-space data analysis; the shader's actual differential
tangent frame, interpolated and filtered samples, transformed world normals,
lighting, UV islands and mesh areas are not measured by it. Unused texture
texels are included, and negative encoded Z is not an inferred normal-map
convention or geometry failure. No displacement height, calibrated material
roughness, or pigment property is inferred.

Background: Jim Blinn, *Simulation of Wrinkled Surfaces*, SIGGRAPH 1978
(https://www.microsoft.com/en-us/research/wp-content/uploads/1978/01/p286-blinn.pdf);
Morten Mikkelsen, *Simulation of Wrinkled Surfaces Revisited*, 2008
(https://page.mi.fu-berlin.de/block/htw-lehre/wise2012_2013/bel_und_rend/skripte/mikkelsen2008.pdf);
Khronos glTF 2.0 linear tangent-space normal texture conventions
(https://registry.khronos.org/glTF/specs/2.0/glTF-2.0.html). The diagnostic
uses Menrva's actual shader byte interpretation and its current zero-vector
refusal, not an assumption that every imported file conforms to glTF.
