# From wavelets to image pyramids

Apply the 1D transform along columns and rows. One level produces four
subbands. The first letter names the horizontal filter, the second the
vertical filter. In the linear transform, each 2D synthesis shape is a
product of two 1D functions:

| Subband | Synthesis shape | What the coefficients track |
|---|---|---|
| LL | \\(\phi(x)\phi(y)\\) | Coarse approximation |
| HL | \\(\psi(x)\phi(y)\\) | Changes across columns, such as vertical edges |
| LH | \\(\phi(x)\psi(y)\\) | Changes across rows, such as horizontal edges |
| HH | \\(\psi(x)\psi(y)\\) | Changes in both directions, such as corners |

## Split only LL to go coarser

```text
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

![A synthetic house, its two-level 5/3 coefficient pyramid, and two full-size
reconstructions. LL₂ alone gives a smooth silhouette; adding the level-2
details sharpens the roof and walls.](figures/image-pyramid.svg)

The example uses a reversible 5/3 transform on a 32 × 32 image. In the
pyramid, gray marks zero detail, blue positive detail, and orange negative
detail. The approximation \\(\mathrm{LL}_2\\) uses the image's grayscale.

## Coefficients and residual images

Each detail subband is a smaller array of coefficients. To see the effect
of those coefficients on pixels, run the inverse transform. In the linear
case, the full-size image is the sum of the contributions:

\\[
I=A_2+D_2+D_1.
\\]

To get \\(A_2\\), keep only \\(\mathrm{LL}_2\\); to get \\(D_j\\), keep only
the three detail bands at level \\(j\\). In each case, set the other bands to
zero and reconstruct at the original size. The reversible integer transform
does not in general obey this addition rule because of rounding. It still
lets you reconstruct with selected bands, as in the figure, or use every
coefficient to recover the original exactly.

## Why this helps compression

The pyramid still holds \\(3\cdot16^2+4\cdot8^2=32^2\\) coefficients. What
changes is their distribution: smooth areas give many small or zero details.
Entropy coding can exploit the zeros without discarding coefficients.
