# The synthesis functions

In the **linear** 5/3 transform, the inverse builds a signal by adding
shifted copies of two shapes. The coarse coefficients weight the scaling
function \\(\phi\\); the detail coefficients weight the wavelet \\(\psi\\).

## Two shapes, both piecewise linear

Measure \\(t\\) in coarse-sample spacings. The scaling function is a tent
centered at \\(0\\). The wavelet is centered halfway to the next coarse sample:

\\[
\phi(t)=\max(1-|t|,0),
\qquad
\psi(t)=\phi(2t-1)-\tfrac14\phi(t)-\tfrac14\phi(t-1).
\\]

![The scaling function is a tent peaking at t = 0. The wavelet has a positive
peak at t = 1/2 and negative lobes at t = 0 and t = 1.](figures/synthesis-functions.svg)

Set one coarse coefficient to 1 and everything else to 0: the inverse
interpolates a tent. Set one detail coefficient to 1 instead: undoing the
update subtracts a quarter-tent at each adjacent coarse position, then
undoing the prediction adds the narrower tent in the middle.

## The taps are weights on narrower tents

The tent satisfies a two-scale equation:

\\[
\phi(t)=\tfrac12\phi(2t+1)+\phi(2t)+\tfrac12\phi(2t-1).
\\]

![Three half-width tents, with heights 1/2, 1, and 1/2, add to give the
original tent.](figures/refinement.svg)

The three weights \\([1,2,1]/2\\) are the synthesis low-pass taps. Substitute
this equation for the two coarse tents in \\(\psi\\) and its five weights
become \\([-1,-2,6,-2,-1]/8\\), centered at \\(t=1/2\\). The taps are the
weights in the two-scale equations; the curves are the functions they build.

## From coefficients to a curve

\\[
f(t)=\sum_k a[k]\phi(t-k)+\sum_k d[k]\psi(t-k).
\\]

Here \\(a[0]=2\\), \\(a[1]=4\\), and \\(d[0]=4\\); the other coefficients are zero.

![The approximation connects the two coarse values. Adding the detail
raises the midpoint from 3 to 6 and lowers the adjacent coarse values
by 1.](figures/weighted-sum.svg)

Sampling this curve at \\(t=n/2\\) gives the reconstructed samples. Set
\\(d[0]=0\\) and only the dashed approximation remains.

## Repeat at a coarser scale

Split the coarse coefficients again to get the next level. With \\(u\\) in
original-sample spacings, the level-\\(j\\) shapes use the argument
\\(2^{-j}u-k\\): each new level doubles their width. After \\(J\\) levels on
a line without boundaries, the expansion is

\\[
f(u)=\sum_k a_J[k]\phi(2^{-J}u-k)
    +\sum_{j=1}^{J}\sum_k d_j[k]\psi(2^{-j}u-k).
\\]
