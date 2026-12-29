# Scientific studies

The experimental Scientific Studio brings three read-only studies together. Use a study to inspect a source without choosing a brush colour, editing a palette, moving wet material or advancing its clock. Only a request for a reading starts a capture. The window retains one reading at a time.

## Value and contrast

Choose the whole sample, its centre, left and right halves, or top and bottom halves. A split compares the second area B against the first area A. For odd dimensions B includes the extra row or column. Centre removes a quarter of each dimension, rounded down, at each edge. A one-pixel dimension cannot be split.

**Alpha weighted** keeps visible colours and weights them by coverage. Transparent samples have no weight. Black, Grey 128 and White place the sample on an opaque sRGB neutral in linear light. Choose a source to calculate a new reading. Changing a control leaves the last completed reading labelled with the settings used for that reading.

- **Canvas** uses the core's settled Reference composite. The receipt identifies built-in sRGB, a clipped Display P3 conversion or a clipped press-proof preview. The core refuses unsupported profiles.
- **Model albedo** uses the selected unlit base-colour texture. Lighting and material-channel data are excluded.
- **Stored reference** uses the picture retained in the chosen Reference window. Its proxy dimensions and sRGB interpretation do not establish the imported file's original dimensions or ICC profile.

Sample coordinates start at zero in the bounded study image. Its longer side is at most 512 pixels. The source and sample dimensions are reported separately. Counts describe admitted sample pixels. Dividing the coverage sum by 255 gives their equivalent fully covered area in sample pixels. A completely transparent side under alpha weighting leaves the comparison unavailable.

Mean Y is relative linear-sRGB luminance on the 0–1 scale. The standard deviation σ describes contrast. Edge values summarize local differences in Y and in the Oklab a,b plane. The signed difference is B minus A. Michelson uses the absolute difference divided by the sum of the means, with zero for two black regions. Oklab distance compares the two mean vectors. These are image statistics, independent of a physical luminance measurement.

## Munsell source

Stage a row in the Colour inspector. The source study follows that exact atlas index, including when multiple clipped previews share a display code. It shows Illuminant C chromaticity, the historical MgO-relative Y where available, normalized Y and Bradford-adapted D65 XYZ and Lab. The reference white has Y of 100. Ideal neutrals have no hue page or historical MgO value. N 0/ also has undefined stimulus chromaticity.

The opposite page holds value and chroma constant. A missing row stays missing. The context example places the atlas sRGB preview at 50% opacity over opaque black and white. Encoded-channel and linear-light results illustrate two hypothetical calculations. Neither result predicts the document compositor or a physical paint mixture. See the [packaged atlas provenance](../../crates/core/src/munsell-data-PROVENANCE.md) for source conventions and licensing.

## Spectral cell

Choose a settled spectral Wet Material layer. Read the centre or the exact pixel supplied by the host. These zero-based coordinates belong to the full material layer. A brush preset, prepared palette, ordinary colour, relief or unbound virtual wet layer provides no bound spectral sample.

The core checks the selected layer, binding, private plane versions and, when present, the matching age projection. The reading identifies the layer and binding revision, palette ID, coefficient protocol and origin, plus the standard illuminant and observer receipts. An age-book clock is in model ticks. It describes retained simulation state and says nothing about real drying times. Prior restore failures are separate from current custody.

Mobile and fixed stock are shown separately for each of four pigment slots and the binder. The displayed K and S values at 550 nm are one sample of the absorption and scattering inputs. The finite diffuse calculation uses all 81 bands from 380 to 780 nm. It compares the same captured cell on hypothetical opaque black and white grounds, adding no second film. A zero-stock cell can therefore show the ground itself.

Returned light, film loss and ground loss are relative Y shares under D65 and the CIE 1931 2° observer. The maximum per-band residual reports numerical closure. The sRGB approximation identifies clipping. The protocol supplies the coefficient and thickness units. A declared measured input is a source declaration. The study provides no independent calibration, chemical identification or prediction of the actual substrate.
