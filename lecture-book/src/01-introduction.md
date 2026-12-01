# The 5/3 wavelet

The **Le Gall 5/3** transform turns a row or column into a coarse
approximation and a set of details. JPEG 2000 uses its reversible integer
form. Start with the linear transform to see where the algorithm comes from.

## 1. Analysis and synthesis functions

**Analysis** is the forward transform used by the encoder. In the linear
formulation, the analysis scaling function \\(\tilde\phi\\) extracts coarse
coefficients, and the analysis wavelet \\(\tilde\psi\\) extracts detail
coefficients.

**Synthesis** is the inverse transform used by the decoder to reconstruct
the signal. The coarse coefficients weight shifted copies of the synthesis
scaling function \\(\phi\\), and the detail coefficients weight shifted
copies of the synthesis wavelet \\(\psi\\).

The linear 5/3 transform is **biorthogonal**: the two pairs are different,
and the analysis functions recover the weights used by synthesis.

Using two pairs gives more design freedom than using the same orthogonal
pair in both directions. The 5/3 transform keeps all four filters short
and symmetric, gives zero detail on straight ramps, and uses simple
tents to interpolate the coarse approximation. The pairs are matched so
reconstruction is still exact.

## 2. From wavelet functions to convolution

### The two synthesis functions

Measure \\(t\\) in coarse-sample spacings. The **scaling function** \\(\phi\\)
is a triangular tent (a linear B-spline). The **wavelet** \\(\psi\\) adds a
half-width tent centered at \\(t=1/2\\) and subtracts a quarter of each
neighboring coarse tent:

\\[
\phi(t)=\max(1-|t|,0),
\qquad
\psi(t)=\phi(2t-1)-\tfrac14\phi(t)-\tfrac14\phi(t-1).
\\]

![Both synthesis curves with stems marking their nonzero half-step samples:
three on the scaling function and five on the wavelet.](figures/synthesis-functions.svg)

The dots are the **synthesis taps**: read the nonzero heights from left to
right at half-step intervals. Every corner lies on this grid, so joining
the dots and the zero endpoints recovers the curves exactly.

### The taps are weights on narrower tents

The scaling function also satisfies a two-scale equation:

\\[
\phi(t)=\tfrac12\phi(2t+1)+\phi(2t)+\tfrac12\phi(2t-1).
\\]

![Three half-width tents, with heights 1/2, 1, and 1/2, add to give the
original tent.](figures/refinement.svg)

The three weights are the synthesis low-pass taps. Applying the same
equation to the two coarse tents in \\(\psi\\) gives the five synthesis
high-pass weights, centered at \\(t=1/2\\).

### Convolve, then downsample

The **analysis filters** give the coefficients. The name **5/3** counts
their taps. For comparison, here are all four filters of the linear
transform, with taps listed left to right around each filter's center.

| Filter | Taps | Center |
|---|---|---|
| Analysis low-pass \\(h\\) | \\(\tfrac18[-1,2,6,2,-1]\\) | Even |
| Analysis high-pass \\(g\\) | \\(\tfrac12[-1,2,-1]\\) | Odd |
| Synthesis low-pass | \\(\tfrac12[1,2,1]\\) | Even |
| Synthesis high-pass | \\(\tfrac18[-1,-2,6,-2,-1]\\) | Odd |

Convolution slides a filter along \\(x[n]\\) and forms a weighted sum at each
position: \\((h\ast x)[n]=\sum_m h[m]x[n-m]\\), and likewise for \\(g\\).
Downsampling keeps only the outputs at the indicated parity for each
analysis filter. Away from the ends:

\\[
\begin{aligned}
a[k]&=(h\ast x)[2k]
     =\frac{-x[2k-2]+2x[2k-1]+6x[2k]+2x[2k+1]-x[2k+2]}{8},\\\\
d[k]&=(g\ast x)[2k+1]
     =\frac{-x[2k]+2x[2k+1]-x[2k+2]}{2}.
\end{aligned}
\\]

For example, take \\(x=(2,4,6,12,8,\ldots)\\) starting at index 0. The low-pass
filter centered on 6 gives \\(a[1]=(-2+8+36+24-8)/8=7.25\\). The high-pass
filter centered on 12 gives \\(d[1]=(-6+24-8)/2=5\\).

On a constant or a straight ramp the high-pass sum is zero: the filter has
**two vanishing moments**.

## 3. Reconstruct and measure with wavelet functions

### From coefficients to a curve

On a line without boundaries, the linear synthesis expansion is

\\[
f(t)=\sum_k a[k]\phi(t-k)+\sum_k d[k]\psi(t-k).
\\]

Here \\(a[0]=2\\), \\(a[1]=4\\), and \\(d[0]=4\\); the other coefficients are zero.

![The approximation connects the two coarse values. Adding the detail
raises the midpoint from 3 to 6 and lowers the adjacent coarse values
by 1.](figures/weighted-sum.svg)

Sampling at \\(t=n/2\\) gives the reconstructed samples. Set \\(d[0]=0\\) and
only the dashed approximation remains.

### The dual analysis functions

In the expansion above, \\(a[k]\\) is the inner product of \\(f\\) with
\\(\tilde\phi(t-k)\\), and \\(d[k]\\) uses \\(\tilde\psi(t-k)\\). For example,
\\(\langle\phi(t-k),\tilde\phi(t-\ell)\rangle=\delta_{k\ell}\\):
the matched analysis function selects its synthesis coefficient.

The analysis scaling function has unit integral. Its two-scale weights
are twice the analysis low-pass taps, compensating for the halved widths.
The analysis wavelet uses twice the high-pass taps:

\\[
\begin{aligned}
\tilde\phi(t)&=\sum_{n=-2}^{2} m[n]\tilde\phi(2t-n),
& m&=\tfrac14[-1,2,6,2,-1],\\\\
\tilde\psi(t)&=-\tilde\phi(2t)+2\tilde\phi(2t-1)-\tilde\phi(2t-2).
\end{aligned}
\\]

![Cascade estimates of the two dual functions after one and seven
refinements. The scaling function is symmetric about 0 and the wavelet
about 1/2.](figures/analysis-functions.svg)

The plots use different vertical scales. Start with a unit-area tent and
apply the scaling equation once for the dashed curves and seven times for
the solid curves (the **cascade algorithm**). At each stage, combine three
shifted copies of the scaling estimate at half width to get the wavelet.

### Repeat at a coarser scale

Split the coarse coefficients again to get the next level. With \\(u\\) in
original-sample spacings, the level-\\(j\\) shapes use the argument
\\(2^{-j}u-k\\): each new level doubles their width. After \\(J\\) levels,
the expansion is

\\[
f(u)=\sum_k a_J[k]\phi(2^{-J}u-k)
    +\sum_{j=1}^{J}\sum_k d_j[k]\psi(2^{-j}u-k).
\\]

[Lifting](02-lifting.md) computes the same linear transform in two steps
and lets JPEG 2000 adapt it to reversible integer arithmetic.
