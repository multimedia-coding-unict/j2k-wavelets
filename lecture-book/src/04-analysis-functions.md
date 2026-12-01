# The analysis functions

In the linear transform, analysis measures the coefficients; synthesis uses
them to rebuild the signal. The 5/3 wavelet is **biorthogonal**: these two
tasks use different pairs of functions.

| Role | Scaling function | Wavelet function |
|---|---|---|
| Analysis | \\(\tilde\phi\\) | \\(\tilde\psi\\) |
| Synthesis | \\(\phi\\) | \\(\psi\\) |

For the unrounded expansion on the previous page, the coefficient
\\(a[k]\\) is the inner product of \\(f\\) with \\(\tilde\phi(t-k)\\), and
\\(d[k]\\) uses \\(\tilde\psi(t-k)\\). For example,
\\(\langle\phi(t-k),\tilde\phi(t-\ell)\rangle=\delta_{k\ell}\\):
the matched analysis function selects its synthesis coefficient.

## The dual two-scale equations

The analysis scaling function has unit integral. Its two-scale equation
uses the five-tap analysis low-pass filter multiplied by two:

\\[
\tilde\phi(t)=\sum_{n=-2}^{2} m[n]\tilde\phi(2t-n),
\qquad
m=\tfrac14[-1,2,6,2,-1].
\\]

The factor of two compensates for halving the width in the continuous
functions. The analysis wavelet is built using twice the high-pass taps:

\\[
\tilde\psi(t)=-\tilde\phi(2t)+2\tilde\phi(2t-1)-\tilde\phi(2t-2).
\\]

![Cascade estimates of the two dual functions. The analysis scaling function
is symmetric about 0 and the analysis wavelet about 1/2. Both have jagged
peaks and negative lobes.](figures/analysis-functions.svg)

The plots use different vertical scales. For both, start with a unit-area
tent and apply the scaling equation seven times (the **cascade algorithm**).
Then combine three shifted copies at half width to get the analysis wavelet.

## The four discrete filters

These are the taps for the unrounded lifting convention, listed left to
right around each filter's center. Low-pass is centered at an even sample,
high-pass at an odd sample.

| Filter | Taps |
|---|---|
| Analysis low-pass (5) | \\(\tfrac18[-1,2,6,2,-1]\\) |
| Analysis high-pass (3) | \\(\tfrac12[-1,2,-1]\\) |
| Synthesis low-pass (3) | \\(\tfrac12[1,2,1]\\) |
| Synthesis high-pass (5) | \\(\tfrac18[-1,-2,6,-2,-1]\\) |
