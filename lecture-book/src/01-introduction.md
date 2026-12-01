# The 5/3 wavelet

The reversible **Le Gall 5/3** wavelet transform lets JPEG 2000 represent an
image as a coarse approximation plus details at several scales. Start with
one row or column: split it into even samples \\(e[k]=x[2k]\\) and odd samples
\\(o[k]=x[2k+1]\\). The even samples already give a rough picture on a grid
with twice the spacing.

## Predict: what does the coarse grid miss?

Estimate each odd sample by linear interpolation between its even neighbors.
Keep the error as the **detail coefficient**:

\\[
d[k]=o[k]-\frac{e[k]+e[k+1]}{2}.
\\]

![Samples 6 and 8 predict the middle value 7. The actual middle sample is 12,
giving a detail of +5.](figures/prediction.svg)

For a constant or a straight ramp, the prediction is exact wherever both
neighbors are present. This cancellation is what **two vanishing moments**
means for the high-pass filter. A spike or a sharp edge can leave a large
error.

## Update: let the detail inform the coarse grid

Keeping just the even samples would miss a spike at an odd position. Add a
quarter of each neighboring detail to get the **coarse coefficient**:

\\[
a[k]=e[k]+\frac{d[k-1]+d[k]}{4}.
\\]

Why a quarter? On a periodic line of even length, every detail is shared
between two coarse samples, so half its value goes into the coarse sum.
The predicted odd samples sum to the same value as the even samples. Thus
the coarse sum is half the input sum, and the two grids have the same mean.

## Why lifting is easy to reverse

Each **lifting step** changes one branch by adding or subtracting a
correction computed from the other branch. That other branch stays available
to compute exactly the same correction on the way back.

```text
Forward: (e, o) -- predict --> (e, d) -- update --> (a, d)
Inverse: (a, d) -- undo update --> (e, d) -- undo predict --> (e, o)
```

In the inverse, subtract the update from the coarse values first. Use the
recovered even samples to add back the prediction, then interleave.

## JPEG 2000: round each correction

The reversible 5/3 uses these integer corrections inside the same two steps:

\\[
d[k]=o[k]-\left\lfloor\frac{e[k]+e[k+1]}{2}\right\rfloor,
\qquad
a[k]=e[k]+\left\lfloor\frac{d[k-1]+d[k]+2}{4}\right\rfloor.
\\]

The floor rounds toward negative infinity. Rounding makes the transform
nonlinear, but the inverse recomputes the same rounded corrections, so it
recovers the original integers exactly.

## Example: one spike in a short signal

This line starts at coordinate 0.

| Sequence | Samples |
|---|---|
| Input \\(x\\) | 2, 4, 6, 12, 8, 7, 6, 6 |
| Even samples \\(e\\) | 2, 6, 8, 6 |
| Odd samples \\(o\\) | 4, 12, 7, 6 |
| Predictions | 4, 7, 7, 6 |
| Details \\(d\\) | 0, 5, 0, 0 |
| Coarse coefficients \\(a\\) | 2, 7, 9, 6 |

The detail of 5 adds \\(\lfloor(5+2)/4\rfloor=1\\) to each adjacent even
sample. At either end of this line, reflect about the endpoint: when a
neighbor is missing, use the other neighbor twice. Parity comes from JPEG
2000 component coordinates; with an odd origin, the first sample feeds the
detail branch.

## Two lifting steps factor the 5/3 filter bank

Return to the unrounded equations. The detail uses three input samples.
Substitute the two neighboring details into the update and the coarse
coefficient uses five. Away from the ends, the weights are:

| Analysis filter | Weights on consecutive input samples | Keep outputs at |
|---|---|---|
| Low-pass | \\(\tfrac18[-1,2,6,2,-1]\\) | Even positions |
| High-pass | \\(\tfrac12[-1,2,-1]\\) | Odd positions |

These are the **5/3** taps. Filtering and keeping every other output gives
the same coefficients as the split, predict, and update. **Lifting** factors
that filter bank into simpler, individually invertible steps.

## From filters to wavelet functions

On a line without boundaries, view the fine samples as weights on narrow
tents. Invert one unit coefficient with all others zero. A unit coarse
coefficient builds a wider tent \\(\phi\\); a unit detail builds a localized
wavelet \\(\psi\\). Moving the unit coefficient shifts its shape. By linearity,
the inverse adds those shapes with the coefficient weights:

\\[
f(t)=\sum_k a[k]\phi(t-k)+\sum_k d[k]\psi(t-k),
\\]

where \\(t\\) is measured in coarse-sample spacings. This is a change of
basis: the dual [analysis functions](04-analysis-functions.md) pick out the
weights by inner products, and the [synthesis functions](03-synthesis-functions.md)
build the signal. Split the coarse coefficients again to get wider wavelets
at the next scale. The fixed-shape expansion applies to unrounded lifting,
where superposition holds.
