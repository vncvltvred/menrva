# Experimental live oil relief

Live Oil Relief is a first-party painting mode, separate from the ordinary editable oil brush catalogue. It deposits material and unlit paint through the actual pressure-sensitive native stroke path, then derives a directional relief preview. The material and unlit paint remain separate from the displayed shaded result.

## Use

1. Open a built-in sRGB canvas with at most 4,194,304 pixels (the equivalent of 2048 × 2048).
2. Select an unlocked, visible ordinary paint layer without alpha lock, and choose the Paint tool.
3. Open the **Brushes +** menu. Choose **Live Oil / Low**, **Live Oil / Body**, **Live Oil / Ridge**, or one of the three deformable bristle layouts (Round, Flat, Fan).
4. Paint with the normal pen/finger input and size and opacity sliders. The current oil-mode badge shows which preset is active. The ordinary selected brush is not replaced.
5. Choose **Exit Live Oil** from the same menu to return to the ordinary brush. Exiting the mode does not itself flatten the layer's material.

The original three presets use different dimensionless deposition and color pickup shares, and the same original soft bristle mask. Low deposits less relief; Body deposits a fuller volume; Ridge deposits the largest amount. These are artistic controls of the simulated medium, not measurements of real oil thickness.

## Deformable bristle layouts

Round, Flat, and Fan retain a stroke-local reduced-order elastic contact model of twelve authored bristle bundles. Pressure spreads and engages contacts, pen lean offsets them, direction and causal motion bend the tuft with an overdamped spring and a bounded relaxation time. The engine supplies actual settled stroke geometry and time; no elapsed time is invented for repeated sample timestamps. A fresh stroke resets the contact model. Predicted geometry is processed on a cloned builder rather than advancing committed paint.

Each layout has a cached bank of 36 original 64 × 64 relative contact masks covering four pressure tiers and nine directional deformation classes. A settled stamp selects the mask once; its actual orientation and native pressure flow drive the same contact through both unlit paint and relief. This is a quantized rendering of a continuous reduced-order contact model, not a mesh-based 3D individual-hair or calibrated force simulation. Original Low/Body/Ridge brushes keep their old geometry and selected brush library behavior.

Research context: [DAB](https://gamma-web.iacs.umd.edu/DAB/), [A Versatile Interactive 3D Brush Model](https://gamma-web.iacs.umd.edu/BRUSH/), [An Efficient Brush Model for Physically-Based 3D Painting](https://cse.hkust.edu.hk/VCB/), [Industrial-Strength Painting with a Virtual Bristle Brush](https://research.adobe.com/publication/industrial-strength-painting-with-a-virtual-bristle-brush/) and [WetBrush](https://wanghmin.github.io/publication/chen-2015-wgb/). The implementation and authored coefficients are independent and are not reproductions of those systems.

## Ownership and limitations

- One material-bearing relief paint layer per canvas is admitted. Unsupported tools, custom profiles, alpha-locked, hidden or locked layers, transformations, adjustments and symmetry are explicitly refused rather than silently replacing the stroke with normal flat paint.
- The virtual deposited amount is bounded and recorded separately from unlit premultiplied color. Local directional lighting is based on actual neighboring amount samples, not a decorative filter on otherwise unchanged pixels.
- Predictions do not deposit material. Undo/redo and saved project history retain the material planes and reproduce stored relief after reopening. The session's tool selection itself is not a document property.
- An ordinary edit that flattens the material leaves the displayed paint; undo restores the retained material state where history is available. Incompatible profile changes are refused while live material is present or retained in history.
- This is an early digital relief medium, not a calibrated pigment or solvent model. The three new contact layouts model reduced-order bristle deformation; they do not simulate every individual hair, real material contact or three-dimensional fluid flow.
