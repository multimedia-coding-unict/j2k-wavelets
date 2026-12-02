# From wavelets to image pyramids

In the [lifting example](02-lifting.md#example-an-odd-sample-above-its-prediction),
we described a line of samples with a coarse approximation and the details
needed to recover the original. We want the same kind of description for
an image. A coarse view of a house can already show its silhouette; adding
detail sharpens the roofline and walls. Separating the image by scale lets
the encoder choose how much precision to give each scale.

An image can change across a row or down a column. At a vertical edge,
for example, pixel values change as we move across it horizontally.
To capture both directions, we first transform each column into low-pass
and high-pass parts. We then transform the rows in both parts, splitting
each into low and high again. This gives four groups of coefficients,
called **subbands**.

The first letter names the horizontal filter, the second the vertical
filter. In the linear transform, the corresponding 2D synthesis shape is
a product of two 1D functions:

| Subband | Synthesis shape | What the coefficients track |
|---|---|---|
| LL | \\(\phi(x)\phi(y)\\) | Coarse approximation |
| HL | \\(\psi(x)\phi(y)\\) | Changes across columns, such as vertical edges |
| LH | \\(\phi(x)\psi(y)\\) | Changes across rows, such as horizontal edges |
| HH | \\(\psi(x)\psi(y)\\) | Changes in both directions, such as corners |

## Split only LL to go coarser

After level 1, the top-left quadrant holds \\(\mathrm{LL}_1\\). Apply the
same 2D transform to that band alone to get level 2. The four new subbands
replace \\(\mathrm{LL}_1\\) in the grid.

```text
  LL₁ split again
+--------+--------+-----------------+
| LL₂    | HL₂    |                 |
+--------+--------+       HL₁       |
| LH₂    | HH₂    |                 |
+--------+--------+-----------------+
|                 |                 |
|       LH₁       |       HH₁       |
|                 |                 |
+-----------------+-----------------+
```

## What the detail bands add

![A synthetic house, its two-level 5/3 coefficient pyramid, and two full-size
reconstructions. LL₂ alone gives a smooth silhouette; adding the level-2
details sharpens the roof and walls.](figures/image-pyramid.svg)

The example uses a reversible 5/3 transform on a 32 × 32 image. In the
pyramid, gray marks zero detail, blue positive detail, and orange negative
detail. The approximation \\(\mathrm{LL}_2\\) uses the image's grayscale.

The bands hold coefficients. To see what they contribute to the image,
we set the bands we leave out to zero and run the inverse transform at
the original image size:

- **LL₂ only:** zero all the detail bands. The house has a smooth silhouette.
- **LL₂ + level-2 details:** keep the three level-2 detail bands as well.
  The roof and walls sharpen even with the level-1 details still at zero.

With all the original coefficients, the reversible 5/3 transform recovers
the original image exactly.

**Why this helps compression.** The pyramid still holds
\\(3\cdot16^2+4\cdot8^2=32^2\\) coefficients, but smooth regions produce
many small or zero details. JPEG 2000 divides each subband into code-blocks.
The coder skips leading bit planes that are all zero in a block and encodes
patterns of zeros efficiently in the remaining planes. This saves bits even
in lossless coding. In the lossy 9/7 path, quantization can turn more small
coefficients into zeros, saving bits at the cost of some detail.

Next: [see what happens when we quantize the 5/3 coefficients](03-lossy-53.md).
