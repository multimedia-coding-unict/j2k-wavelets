# Lifting: implementing the 5/3 transform

The [5/3 analysis filters](01-introduction.md#convolution-and-downsampling)
compute a five-tap sum for each coarse coefficient and a three-tap sum for
each detail. Both sums are computed separately from the original samples.

**Lifting** shares work between the two outputs. The **prediction** step
estimates each odd sample from its even neighbors. The prediction error
becomes the detail. The **update** step then adjusts each even sample
using the two details next to it. Since those details are already computed,
the five-tap sum reduces to adding a correction based on two known values.
Without rounding, the coefficients are the same as with direct filtering.

The two steps can run in place. Prediction replaces the odd samples with
details while leaving the even samples intact. Update then replaces the even
samples with coarse coefficients while leaving the details intact. With
direct filtering, overwriting an input too early would change later sums.

Each step leaves one branch alone, so the inverse can recompute the same
correction from that branch and reverse the operation. This works even when
the correction is rounded, so JPEG 2000 can keep integer coefficients and
still recover the original samples exactly.

## Prediction and update

The signal splits into even samples \\(e[k]=x[2k]\\) and odd samples
\\(o[k]=x[2k+1]\\). The linear transform modifies one branch at a time:

\\[
p[k]=\frac{e[k]+e[k+1]}{2},
\qquad
d[k]=o[k]-p[k],
\qquad
a[k]=e[k]+\frac{d[k-1]+d[k]}{4}.
\\]

The **prediction** \\(p[k]\\) estimates the odd sample from its even
neighbors. The **detail coefficient** \\(d[k]\\) is the prediction error.
The **coarse coefficient** \\(a[k]\\) is the even sample updated with a
quarter of each adjacent detail.

![Samples 6 and 8 predict the middle value 7. The actual middle sample is 12,
giving a detail of +5.](figures/prediction.svg)

On a periodic line of even length, the predictions sum to the even samples'
sum. Adding half of each detail across its two neighbors makes the coarse
sum half the input sum, preserving the mean on the half-size grid.

The prediction gives the same three-tap high-pass formula as convolution.
Substituting the two neighboring details into the update gives the five-tap
low-pass formula.

Acharya and Tsai derive these steps from the taps in
[*JPEG2000 Standard for Image Compression*][acharya-tsai-dwt], § 4.4.4.5,
pp. 99–101. The worked Le Gall 5/3 example groups the taps by parity into a
polyphase matrix, then factors it into the predict and update steps.

[acharya-tsai-dwt]: https://doi.org/10.1002/0471653748.ch4

The inverse subtracts the update and then adds back the prediction. The
recovered even and odd samples are interleaved to reconstruct the line.

JPEG 2000's reversible 5/3 rounds each correction to keep the coefficients
integer (ITU-T T.800, Annex F.4):

\\[
d[k]=o[k]-\left\lfloor\frac{e[k]+e[k+1]}{2}\right\rfloor,
\qquad
a[k]=e[k]+\left\lfloor\frac{d[k-1]+d[k]+2}{4}\right\rfloor.
\\]

The floor rounds toward negative infinity. Adding 2 before dividing by 4
rounds the update to the nearest integer, with ties toward positive
infinity. The update uses details computed from the rounded prediction,
so rounding the convolution outputs can give different coefficients. The
inverse recomputes the same rounded corrections in reverse order.

Parity follows the component coordinates: a line starting at an odd
coordinate starts in the detail branch. A one-sample line is unchanged
at an even coordinate and doubled at an odd one.

<details class="impl-ref" open>
<summary>Implementation reference</summary>

- [`forward_lift_53_i64_phase`] selects the branches by origin. With positive
  divisors, `div_euclid` rounds down even when the sum is negative.
- The [packed 5/3 kernel] applies the same rounded corrections to
  integer-valued `f32` samples. It handles mirrored edges separately so
  interior samples can use SIMD.

[`forward_lift_53_i64_phase`]: https://github.com/frames-sg/j2k/blob/703620579329a7a2e2d516d38627b112c25b2142/crates/j2k-native/src/j2c/fdwt.rs#L235-L252
[packed 5/3 kernel]: https://github.com/frames-sg/j2k/blob/703620579329a7a2e2d516d38627b112c25b2142/crates/j2k-native/src/j2c/fdwt/lifting.rs#L710-L751

</details>

## Example: an odd sample above its prediction

This example uses the
[same five samples as the convolution example][convolution-example]:
\\(x=(2,4,6,12,8)\\), starting at index 0. The even samples are
\\(e=(2,6,8)\\), and the odd samples are \\(o=(4,12)\\).

[convolution-example]: 01-introduction.md#3-worked-example-analysis-and-reconstruction

**Analysis (without rounding).** The
[linear lifting formulas](#prediction-and-update) predict each odd sample
from its even neighbors. The detail \\(d[k]\\) is the original odd sample
\\(o[k]\\) minus the prediction \\(p[k]\\).

| Odd index \\(2k+1\\) | Prediction \\(p[k]\\) | Detail \\(d[k]\\) |
|---|---|---|
| 1 | \\((e[0]+e[1])/2=(2+6)/2=4\\) | \\(d[0]=o[0]-p[0]=4-4=0\\) |
| 3 | \\((e[1]+e[2])/2=(6+8)/2=7\\) | \\(d[1]=o[1]-p[1]=12-7=5\\) |

The two adjacent details \\(d[k-1]\\) and \\(d[k]\\) determine the update
correction. Adding it to the original even sample \\(e[k]\\) gives the
coarse coefficient \\(a[k]\\).

As in convolution, reflection at the endpoints makes \\(x[-1]=x[1]\\)
and \\(x[5]=x[3]\\). The corresponding details are \\(d[-1]=d[0]=0\\)
and \\(d[2]=d[1]=5\\).

| Even index \\(2k\\) | Update correction | Coarse coefficient \\(a[k]\\) |
|---|---|---|
| 0 | \\((d[-1]+d[0])/4=(0+0)/4=0\\) | \\(a[0]=e[0]+0=2+0=2\\) |
| 2 | \\((d[0]+d[1])/4=(0+5)/4=5/4\\) | \\(a[1]=e[1]+5/4=6+5/4=29/4\\) |
| 4 | \\((d[1]+d[2])/4=(5+5)/4=5/2\\) | \\(a[2]=e[2]+5/2=8+5/2=21/2\\) |

The detail \\(d[1]=5\\) at odd index 3 feeds both neighboring coarse
coefficients: \\(a[1]\\) at index 2 and \\(a[2]\\) at index 4.

This gives the same coefficients as convolution: \\(a=(2,29/4,21/2)\\)
and \\(d=(0,5)\\).

<details class="impl-ref" open>
<summary>Implementation reference</summary>

For an even-length line starting at an even coordinate, the
[integer fast path] subtracts the last odd sample's only even neighbor
directly: reflection would average that neighbor with itself.

[integer fast path]: https://github.com/frames-sg/j2k/blob/703620579329a7a2e2d516d38627b112c25b2142/crates/j2k-native/src/j2c/fdwt.rs#L367-L393

</details>

**Synthesis.** The details give the same update correction as before.
Subtracting it recovers the even samples, which in turn give the same
predictions. Adding those predictions back to the details recovers the
odd samples:

\\[
\begin{aligned}
e &= (2-0,\;29/4-5/4,\;21/2-5/2)=(2,6,8),\\\\
o &= (0+(2+6)/2,\;5+(6+8)/2)=(4,12).
\end{aligned}
\\]

The two branches interleave to give \\(\hat{x}=(2,4,6,12,8)\\).

**With JPEG 2000 rounding.** Both predictions are already integers, so
the details stay at \\(d=(0,5)\\). The update corrections round to
\\((0,1,3)\\), giving \\(a=(2,7,11)\\). Subtracting those corrections
recovers \\(e=(2,6,8)\\), so the inverse adds back the same predictions.

**Operation count.** The table counts the operations in the linear formulas
as written, including unit taps and repeated endpoint terms. Each
convolution tap takes one multiplication. Each lifting correction takes
one division and two additions or subtractions: one to sum the neighbors
and one to apply the correction.

| Pass | Method | Adds/subtracts | Multiplications or divisions | Total |
|---|---|---:|---:|---:|
| Analysis | Convolution (3 five-tap and 2 three-tap sums) | 16 | 21 | 37 |
| Analysis | Lifting (2 predictions and 3 updates) | 10 | 5 | 15 |
| Synthesis | Convolution (2 dot products and a sum at each index) | 35 | 40 | 75 |
| Synthesis | Lifting (3 undo updates and 2 undo predictions) | 10 | 5 | 15 |

Skipping the zeros inserted by upsampling brings convolution synthesis
down to 14 additions and 19 multiplications (33 operations).

The \\(+2\\) in the reversible update adds one operation per coarse
sample: three extra additions in each direction on this line.

Next: [From wavelets to image pyramids](05-image-pyramid.md).
