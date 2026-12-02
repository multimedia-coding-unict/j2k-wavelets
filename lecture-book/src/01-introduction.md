# The 5/3 wavelet

## 1. Wavelets in JPEG 2000

A **wavelet** is a localized shape that describes detail at a particular
position and scale. Shifting it brings a different part of the signal
into view, while stretching it brings out broader changes. A companion
**scaling function** describes the coarse approximation.

JPEG 2000 applies this idea along image rows and columns. The encoder
uses **analysis** to separate coarse structure from details. The decoder
uses **synthesis** to put them back together. The **Le Gall 5/3** takes its
name from the five taps in its low-pass analysis filter and the three in
its high-pass analysis filter. JPEG 2000 uses the reversible integer form
for lossless coding. The linear form shows how the functions and filters
are related.

## 2. Analysis: find the coefficients

### The two analysis functions

In the encoder's forward transform, the analysis scaling function
\\(\tilde\phi\\) measures the coarse part, and the analysis wavelet
\\(\tilde\psi\\) measures the detail. In the linear model, we form \\(f(t)\\)
by connecting the input samples with straight lines. With \\(t\\) measured
in coarse-sample spacings, \\(f(n/2)=x[n]\\). The coefficient at shift \\(k\\)
is the inner product of the signal with the shifted function:

\\[
a[k]=\langle f,\tilde\phi(\cdot-k)\rangle,
\qquad
d[k]=\langle f,\tilde\psi(\cdot-k)\rangle.
\\]

The analysis scaling function has unit integral. Its two-scale equation is
a **fixed-point equation**: it says that the finished curve equals a weighted
sum of half-width copies of itself. The wavelet uses three half-width
copies of that scaling function:

\\[
\begin{aligned}
\tilde\phi(t)&=\sum_{n=-2}^{2} m[n]\tilde\phi(2t-n),
& m&=\tfrac14[-1,2,6,2,-1],\\\\
\tilde\psi(t)&=-\tilde\phi(2t)+2\tilde\phi(2t-1)-\tilde\phi(2t-2).
\end{aligned}
\\]

The **cascade algorithm** approximates the fixed point. It begins with
a unit-area tent and builds each new curve from the previous one:

\\[
\begin{aligned}
\tilde\phi_0(t)&=\max(1-|t|,0),\\\\
\tilde\phi_{r+1}(t)&=\sum_{n=-2}^{2}m[n]\tilde\phi_r(2t-n).
\end{aligned}
\\]

The successive curves converge to \\(\tilde\phi\\). After \\(r\\) refinements,
substituting \\(\tilde\phi_r\\) into the three-copy equation gives an
estimate of \\(\tilde\psi\\).

![Cascade estimates of the two analysis functions. The scaling function
is symmetric about 0 and the wavelet about 1/2.](figures/analysis-functions.svg)

The dashed curves show one refinement, and the solid curves show seven.
The plots use different vertical scales.

> **Why is the wavelet centered at \\(1/2\\)?** Its three half-width
> scaling functions are centered at \\(0,1/2,1\\), with symmetric weights
> \\(-1,2,-1\\). This puts the wavelet at the odd sample \\(x[1]\\),
> halfway between the even samples \\(x[0]\\) and \\(x[2]\\). Shifting it by
> \\(k\\) aligns it with \\(x[2k+1]\\). A wavelet centered at zero would
> give the same detail coefficients if placed at \\(k+1/2\\) instead.

### Convolve, then downsample

The cascade gives us a picture of the analysis functions. For discrete
samples, it is convenient to work directly with the filter taps. The
half-width analysis functions select samples on the fine grid, with a factor
of \\(1/2\\) from the change of variable in the integral. The filter taps
are therefore half the weights in the two-scale equations.

| Analysis filter | Taps, left to right | Retained output indices |
|---|---|---|
| Low-pass \\(h\\) | \\(\tfrac18[-1,2,6,2,-1]\\) | Even indices |
| High-pass \\(g\\) | \\(\tfrac12[-1,2,-1]\\) | Odd indices |

Convolution slides each filter along the signal and forms a weighted sum:
\\((h\ast x)[n]=\sum_m h[m]x[n-m]\\), and likewise for \\(g\\).
Downsampling keeps the even low-pass outputs and the odd high-pass
outputs. Away from the ends, we obtain the following coefficients:

\\[
\begin{aligned}
a[k]&=(h\ast x)[2k]
     =\frac{-x[2k-2]+2x[2k-1]+6x[2k]+2x[2k+1]-x[2k+2]}{8},\\\\
d[k]&=(g\ast x)[2k+1]
     =\frac{-x[2k]+2x[2k+1]-x[2k+2]}{2}.
\end{aligned}
\\]

The high-pass sum measures how far an odd sample is from the average of
its even neighbors. It is zero on constants and straight ramps: the
filter has **two vanishing moments**.

### Repeat at a coarser scale

One split gives a coarse sequence \\(a_1\\) on a grid with twice the
original spacing, plus the details \\(d_1\\) at that level. At the next
level, the same filters act on \\(a_1\\). We keep \\(d_1\\) for fine changes
and now have \\(d_2\\) for broader changes:

```text
x  -- analysis --> (a1, d1)
a1 -- analysis --> (a2, d2)
```

After two levels the encoder has \\(a_2,d_2,d_1\\). Each further level
splits only the current approximation. On images, this builds a
[pyramid of subbands](05-image-pyramid.md#split-only-ll-to-go-coarser).

## 3. Synthesis: reconstruct the signal

### The two synthesis functions

The decoder reverses the split. Each coarse coefficient weights a shifted
copy of the synthesis scaling function \\(\phi\\), a triangular tent. Each
detail coefficient weights a shifted copy of the synthesis wavelet
\\(\psi\\), which adds a half-width tent between two coarse tents and
subtracts a quarter of each coarse tent:

\\[
\phi(t)=\max(1-|t|,0),
\qquad
\psi(t)=\phi(2t-1)-\tfrac14\phi(t)-\tfrac14\phi(t-1).
\\]

![The two synthesis functions, with stems at their nonzero half-step samples.](figures/synthesis-functions.svg)

On a line without boundaries, the reconstructed function is the sum of
these weighted shapes:

\\[
f(t)=\sum_k a[k]\phi(t-k)+\sum_k d[k]\psi(t-k).
\\]

Sampling this sum at \\(t=n/2\\) recovers the values on the input grid.
With the detail coefficients set to zero, the tents just interpolate the
coarse coefficients. With all coefficients present, reconstruction is
exact: the different analysis and synthesis pairs are **biorthogonal**.
Each analysis function selects its matching synthesis weight. For example,
\\(\langle\phi(t-k),\tilde\phi(t-\ell)\rangle=\delta_{k\ell}\\) selects the
coarse weight at shift \\(\ell\\).

### Upsample, then convolve

The dots on the synthesis curves are the **synthesis taps**. They also
give the weights on narrower tents. For example, the scaling function
satisfies

\\[
\phi(t)=\tfrac12\phi(2t+1)+\phi(2t)+\tfrac12\phi(2t-1).
\\]

![Three half-width tents, with heights 1/2, 1, and 1/2, add to give the
original tent.](figures/refinement.svg)

Applying the same equation to the coarse tents in \\(\psi\\) gives the
five synthesis high-pass taps.

| Synthesis filter | Taps, left to right | Coefficient indices |
|---|---|---|
| Low-pass \\(p\\) | \\(\tfrac12[1,2,1]\\) | Even indices |
| High-pass \\(q\\) | \\(\tfrac18[-1,-2,6,-2,-1]\\) | Odd indices |

Upsampling onto the original grid gives two sequences: \\(A\\) has
\\(a[k]\\) at index \\(2k\\), and \\(D\\) has \\(d[k]\\) at index \\(2k+1\\).
The remaining entries in each sequence are zero. The reconstruction is the
sum of the two synthesis filter outputs:

\\[
\hat x[n]=(p\ast A)[n]+(q\ast D)[n].
\\]

### Reconstruct from coarse to fine

For a two-level transform, we first recover \\(a_1\\) from \\(a_2\\) and
\\(d_2\\), then recover \\(x\\) from \\(a_1\\) and \\(d_1\\). Each inverse step
doubles the grid resolution and adds back the details at that scale.

In the function view, \\(u=2t\\) measures position in original-sample
spacings. The level-\\(j\\) shapes use the argument \\(2^{-j}u-k\\). Each new
level doubles their width. The coarsest approximation and all the
detail bands give the full expansion:

\\[
f(u/2)=\sum_k a_J[k]\phi(2^{-J}u-k)
    +\sum_{j=1}^{J}\sum_k d_j[k]\psi(2^{-j}u-k).
\\]

## 4. Worked example: analyze and reconstruct a line

In this example, the input is \\(x=(2,4,6,12,8)\\), starting at index 0.
With just one level, we can follow every coefficient from analysis back
to the original sample grid.

### Analysis: one split

Reflection about the endpoints supplies the missing samples:
\\(x[-1]=4\\), \\(x[-2]=6\\), \\(x[5]=12\\), and \\(x[6]=6\\).
The low-pass filter gives the coarse coefficients at even indices, and
the high-pass filter gives the details at odd indices:

| \\(k\\) | Coarse coefficient at \\(2k\\) | Detail coefficient at \\(2k+1\\) |
|---|---|---|
| 0 | \\((-6+8+12+8-6)/8=2\\) | \\((-2+8-6)/2=0\\) |
| 1 | \\((-2+8+36+24-8)/8=29/4\\) | \\((-6+24-8)/2=5\\) |
| 2 | \\((-6+24+48+24-6)/8=21/2\\) | — |

The detail of 5 measures how far 12 is above the average of 6 and 8.
The three coarse coefficients are what we would split to go to level 2.

### Synthesis: recover the five samples

On the original grid, the coarse coefficients sit at indices 0, 2, and 4,
and the details at indices 1 and 3. With the same endpoint reflection,
the detail at index 1 mirrors to \\(-1\\) and the detail at index 3
mirrors to 5. The two filter contributions add up to the reconstructed
sample at each index:

| Index | Low-pass contribution | High-pass contribution | Sum |
|---|---|---|---|
| 0 | \\(2\\) | \\(0\\) | \\(2\\) |
| 1 | \\((2+29/4)/2=37/8\\) | \\(-5/8\\) | \\(4\\) |
| 2 | \\(29/4\\) | \\(-5/4\\) | \\(6\\) |
| 3 | \\((29/4+21/2)/2=71/8\\) | \\((6\cdot5-5)/8=25/8\\) | \\(12\\) |
| 4 | \\(21/2\\) | \\(-(5+5)/4=-5/2\\) | \\(8\\) |

The linear filters recover \\((2,4,6,12,8)\\) exactly when we keep the
fractional coefficients.

### The same round trip with reversible integers

[Reversible lifting](02-lifting.md#3-reversible-lifting-in-jpeg-2000)
implements the 5/3 with rounded corrections. In this example the
predictions are already integers (4 and 7), so the details stay \\((0,5)\\).
The rounded updates are \\((0,1,3)\\), giving coarse coefficients
\\((2,7,11)\\). At the right endpoint, reflection uses the detail 5 twice,
giving the update \\(\lfloor(5+5+2)/4\rfloor=3\\).

In the inverse transform, subtracting the same updates recovers the even
samples \\((2,6,8)\\). These samples give the same predictions as before.
Adding the details to those predictions recovers the odd samples
\\((4,12)\\), and interleaving gives the original line exactly.

Next: [see how lifting factors the filters into predict and update steps](02-lifting.md).
