# The 5/3 wavelet

A **wavelet** looks for a change in a small part of a signal. Slide it to
look in a different place; stretch it to see broader changes. A **scaling
function** gives a coarser view of the same signal.

JPEG 2000 applies this split along image rows and columns. The **5/3** name
comes from the five weights, or *taps*, in the low-pass analysis filter and
the three in the high-pass filter. The formulas below use the linear form.
For lossless coding, JPEG 2000 uses [reversible integer lifting](02-lifting.md).

## 1. Analysis: split coarse structure and detail

### The two analysis functions

Join the input samples \\(x[n]\\) with straight lines to get a curve
\\(f\\), with \\(f(n/2)=x[n]\\). To get a coefficient away from the ends,
shift an analysis shape by \\(k\\), multiply it by the signal, and
integrate the product:

\\[
a[k]=\int f(t)\tilde\phi(t-k)\\,dt,
\qquad
d[k]=\int f(t)\tilde\psi(t-k)\\,dt.
\\]

The coarse shape \\(\tilde\phi\\) has unit integral and is built from five
half-width copies of itself. The detail shape \\(\tilde\psi\\) uses three
half-width copies of that same coarse shape:

\\[
\begin{aligned}
\tilde\phi(t)&=\sum_{n=-2}^{2} m[n]\tilde\phi(2t-n),
& m&=\tfrac14[-1,2,6,2,-1],\\\\
\tilde\psi(t)&=-\tilde\phi(2t)+2\tilde\phi(2t-1)-\tilde\phi(2t-2).
\end{aligned}
\\]

![Approximate analysis shapes: the scaling function is centered at 0 and
the wavelet at 1/2.](figures/analysis-functions.svg)

> **Why is the wavelet centered at \\(1/2\\) instead of zero?** Its three
> half-width copies are centered at \\(0, 1/2, 1\\), with symmetric weights
> \\(-1, 2, -1\\). Shifting it by \\(k\\) puts its center on the odd sample
> \\(x[2k+1]\\), while the scaling function lines up with the even sample
> \\(x[2k]\\). A wavelet centered at zero would give the same detail
> coefficients if shifted by \\(k+1/2\\) instead.

### Convolve, then downsample

Write the interpolated signal as a sum of triangular tents, one per
sample. Each analysis tap is then a signed overlap: integrate the product
of a unit-height tent and the shifted analysis shape. The two-scale
equations and a change of variable reduce these integrals to overlaps
between a tent and an analysis scaling function at the same scale. By
**biorthogonality**, the overlap is one for matching shifts and zero
otherwise. The remaining weights give the short sums used in convolution.

| Analysis filter | Taps (middle weight at offset zero) | Keep |
|---|---|---|
| Low-pass \\(h\\) | \\(\tfrac18[-1,2,6,2,-1]\\) | Even outputs |
| High-pass \\(g\\) | \\(\tfrac12[-1,2,-1]\\) | Odd outputs |

\\[
a[k]=(h\ast x)[2k],\qquad d[k]=(g\ast x)[2k+1].
\\]

The detail is the odd sample minus the average of its two even
neighbors. On a straight ramp the odd sample matches that average, so
the detail is zero.

For more on the connection between wavelet shapes and filters, see
Vetterli and Kovačević, [*Wavelets and Subband Coding*][wavelets-book],
§ 4.6.1, especially Example 4.7 on the linear spline.

[wavelets-book]: https://waveletsandsubbandcoding.org/Repository/VetterliKovacevic95_Manuscript.pdf

## 2. Synthesis: put the signal back together

### The two synthesis functions

The coarse coefficients set the heights of triangular tents. The detail
coefficients weight wavelet shapes centered between those tents.

\\[
\phi(t)=\max(1-|t|,0),
\qquad
\psi(t)=\phi(2t-1)-\tfrac14\phi(t)-\tfrac14\phi(t-1).
\\]

Shift each shape into place and add the weighted copies:

\\[
\hat f(t)=\sum_k a[k]\phi(t-k)+\sum_k d[k]\psi(t-k).
\\]

The tents connect the coarse values with straight lines. Adding the
wavelets brings back the original samples at \\(t=n/2\\).

### Upsample, then convolve

For the 5/3 synthesis taps, evaluate \\(\phi\\) and \\(\psi\\) at half-step
intervals on the original sample grid. The dots below mark those heights.

![The two synthesis functions with dots marking their filter
taps.](figures/synthesis-functions.svg)

| Synthesis filter | Taps (middle weight at offset zero) |
|---|---|
| Low-pass \\(p\\) | \\(\tfrac12[1,2,1]\\) |
| High-pass \\(q\\) | \\(\tfrac18[-1,-2,6,-2,-1]\\) |

Put the coarse coefficients at even positions in \\(A\\) and the details
at odd positions in \\(D\\). Fill the gaps in each sequence with zeros,
filter each sequence, and add the results:

\\[
\hat x[n]=(p\ast A)[n]+(q\ast D)[n].
\\]

## 3. Worked example: analyze and reconstruct a line

Start with \\(x=(2,4,6,12,8)\\) at index 0. When a filter reaches past an
endpoint, reflect the line there. On the left this gives \\(x[-1]=4\\)
and \\(x[-2]=6\\); on the right, \\(x[5]=12\\) and \\(x[6]=6\\).

**Analysis.** Center the five low-pass taps at each even index and the
three high-pass taps at each odd index. Write each weighted sum as a dot
product: the tap vector on the left and the sample window on the right.
The taps are symmetric, so read each window from left to right.

| Center in \\(x\\) | Coefficient | Taps · samples |
|---|---|---|
| 0 | \\(a[0]\\) | \\(\tfrac18[-1,2,6,2,-1]\cdot(6,4,2,4,6)=2\\) |
| 1 | \\(d[0]\\) | \\(\tfrac12[-1,2,-1]\cdot(2,4,6)=0\\) |
| 2 | \\(a[1]\\) | \\(\tfrac18[-1,2,6,2,-1]\cdot(2,4,6,12,8)=29/4\\) |
| 3 | \\(d[1]\\) | \\(\tfrac12[-1,2,-1]\cdot(6,12,8)=5\\) |
| 4 | \\(a[2]\\) | \\(\tfrac18[-1,2,6,2,-1]\cdot(6,12,8,12,6)=21/2\\) |

The detail at index 3 is \\(12-(6+8)/2=5\\): the sample is 5 above
the average of its neighbors.

**Synthesis.** Put the coarse values back at even positions and the
details at odd positions: \\(A=(2,0,29/4,0,21/2)\\) and
\\(D=(0,0,0,5,0)\\). Reflect both sequences at the endpoints, so
\\(D[5]=D[3]=5\\). Center both synthesis filters at each index, take
their dot products with the corresponding windows, and add the results.

For example, at index 1 the low-pass filter sees \\(A[0]=2\\),
\\(A[1]=0\\), and \\(A[2]=29/4\\). The two side taps each have weight
\\(1/2\\), so the coarse contribution is \\((2+29/4)/2=37/8\\).

| Index | Low-pass \\((p\ast A)[n]\\) | High-pass \\((q\ast D)[n]\\) | Sum \\(\hat x[n]\\) |
|---|---|---|---|
| 0 | \\(\tfrac12[1,2,1]\cdot(0,2,0)=2\\) | \\(\tfrac18[-1,-2,6,-2,-1]\cdot(0,0,0,0,0)=0\\) | \\(2\\) |
| 1 | \\(\tfrac12[1,2,1]\cdot(2,0,29/4)=37/8\\) | \\(\tfrac18[-1,-2,6,-2,-1]\cdot(0,0,0,0,5)=-5/8\\) | \\(4\\) |
| 2 | \\(\tfrac12[1,2,1]\cdot(0,29/4,0)=29/4\\) | \\(\tfrac18[-1,-2,6,-2,-1]\cdot(0,0,0,5,0)=-5/4\\) | \\(6\\) |
| 3 | \\(\tfrac12[1,2,1]\cdot(29/4,0,21/2)=71/8\\) | \\(\tfrac18[-1,-2,6,-2,-1]\cdot(0,0,5,0,5)=25/8\\) | \\(12\\) |
| 4 | \\(\tfrac12[1,2,1]\cdot(0,21/2,0)=21/2\\) | \\(\tfrac18[-1,-2,6,-2,-1]\cdot(0,5,0,5,0)=-5/2\\) | \\(8\\) |

Next: [see how lifting factors the filters into predict and update steps](02-lifting.md).
