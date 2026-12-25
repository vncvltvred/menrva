# Experimental live oil relief

Live Oil Relief is a first-party painting mode, separate from the ordinary editable oil brush catalogue. It deposits material and unlit paint through the actual pressure-sensitive native stroke path, then derives a directional relief preview. The material and unlit paint remain separate from the displayed shaded result.

## Use

1. Open a built-in sRGB canvas with at most 4,194,304 pixels (the equivalent of 2048 × 2048).
2. Select an unlocked, visible ordinary paint layer without alpha lock, and choose the Paint tool.
3. Open the **Brushes +** menu. Choose **Live Oil / Low**, **Live Oil / Body**, or **Live Oil / Ridge**.
4. Paint with the normal pen/finger input and size and opacity sliders. The current oil-mode badge shows which preset is active. The ordinary selected brush is not replaced.
5. Choose **Exit Live Oil** from the same menu to return to the ordinary brush. Exiting the mode does not itself flatten the layer's material.

The three presets use different dimensionless deposition and color pickup shares, and the same original soft bristle mask. Low deposits less relief; Body deposits a fuller volume; Ridge deposits the largest amount. These are artistic controls of the simulated medium, not measurements of real oil thickness.

## Ownership and limitations

- One material-bearing relief paint layer per canvas is admitted. Unsupported tools, custom profiles, alpha-locked, hidden or locked layers, transformations, adjustments and symmetry are explicitly refused rather than silently replacing the stroke with normal flat paint.
- The virtual deposited amount is bounded and recorded separately from unlit premultiplied color. Local directional lighting is based on actual neighboring amount samples, not a decorative filter on otherwise unchanged pixels.
- Predictions do not deposit material. Undo/redo and saved project history retain the material planes and reproduce stored relief after reopening. The session's tool selection itself is not a document property.
- An ordinary edit that flattens the material leaves the displayed paint; undo restores the retained material state where history is available. Incompatible profile changes are refused while live material is present or retained in history.
- This is an early digital relief medium, not a calibrated pigment or solvent model.
