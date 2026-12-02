# Lifting: implementing the 5/3 transform

The [5/3 analysis filters](01-introduction.md#convolve-then-downsample)
compute both weighted sums from the original samples. **Lifting** factors
the filter bank into two local steps: predict and update. The update
reuses the details from prediction, saving arithmetic. Each step can
overwrite its target branch because it only reads neighbors from the other.

## 1. Predict and update

Split the signal into even samples \\(e[k]=x[2k]\\) and odd samples
\\(o[k]=x[2k+1]\\). The linear transform modifies one branch at a time:

\\[
d[k]=o[k]-\frac{e[k]+e[k+1]}{2},
\qquad
a[k]=e[k]+\frac{d[k-1]+d[k]}{4}.
\\]

**Predict** an odd sample by interpolating between its even neighbors; the
error is the detail. **Update** the even samples with a quarter of each
adjacent detail, so a change at an odd position also affects the coarse grid.

![Samples 6 and 8 predict the middle value 7. The actual middle sample is 12,
giving a detail of +5.](figures/prediction.svg)

On a periodic line of even length, the predictions sum to the even samples'
sum. Adding half of each detail across its two neighbors makes the coarse
sum half the input sum, preserving the mean on the half-size grid.

The prediction gives the same three-tap high-pass formula as convolution.
Substituting the two neighboring details into the update gives the five-tap
low-pass formula.

## 2. Reverse the steps

```text
Forward: (e, o) -- predict --> (e, d) -- update --> (a, d)
Inverse: (a, d) -- undo update --> (e, d) -- undo predict --> (e, o)
```

Each inverse step reads the same neighbors as its forward step and reverses
the sign of the correction. Interleave the recovered branches to rebuild the
line.

With one unit coarse coefficient and all other coefficients zero, the inverse
gives the half-step samples of the
[synthesis tent](01-introduction.md#the-two-synthesis-functions). With
one unit detail instead, undoing the update subtracts a quarter at each
adjacent coarse position. Undoing the prediction interpolates those
corrections and adds the detail at the midpoint, giving the synthesis wavelet.

## 3. Reversible lifting in JPEG 2000

JPEG 2000 rounds each correction so the reversible 5/3 maps integers to
integers (ITU-T T.800, Annex F.4):

\\[
d[k]=o[k]-\left\lfloor\frac{e[k]+e[k+1]}{2}\right\rfloor,
\qquad
a[k]=e[k]+\left\lfloor\frac{d[k-1]+d[k]+2}{4}\right\rfloor.
\\]

The floor rounds toward negative infinity. The update uses details computed
with the rounded prediction, so rounding the convolution outputs can give
different coefficients. Inversion still works: subtract the rounded update,
then add back the rounded prediction.

At either end of a line, JPEG 2000 reflects about the endpoint: when a
neighbor is missing, use the other neighbor twice. Parity comes from the
component coordinates, so a line starting at an odd coordinate starts in
the detail branch. A one-sample line is unchanged at an even coordinate and
doubled at an odd one.

### Example: an odd sample above its prediction

The line \\(x=(2,4,6,12,8,7,6,6)\\) starts at coordinate 0. Splitting by
coordinate gives even samples \\(e=(2,6,8,6)\\) and odd samples
\\(o=(4,12,7,6)\\).

**Predict.** Average the even neighbors and round down to get the prediction
\\(p[k]\\). Subtract it from the odd sample to get the detail:

\\[
p[k]=\left\lfloor\frac{e[k]+e[k+1]}{2}\right\rfloor,
\qquad d[k]=o[k]-p[k].
\\]

At the right endpoint, reflection gives \\(e[4]=e[3]=6\\), so the final
prediction uses 6 twice.

| Odd coordinate \\(2k+1\\) | Prediction \\(p[k]\\) | Detail \\(d[k]\\) |
|---|---|---|
| 1 | \\(\lfloor(2+6)/2\rfloor=4\\) | \\(4-4=0\\) |
| 3 | \\(\lfloor(6+8)/2\rfloor=7\\) | \\(12-7=5\\) |
| 5 | \\(\lfloor(8+6)/2\rfloor=7\\) | \\(7-7=0\\) |
| 7 | \\(\lfloor(6+6)/2\rfloor=6\\) | \\(6-6=0\\) |

**Update.** Sum the two adjacent details. Add 2, divide by 4, and round
down to get the update correction \\(u[k]\\). Adding 2 before division
rounds one quarter of the detail sum to the nearest integer, with ties
toward positive infinity. Add the correction to the original even sample:

\\[
u[k]=\left\lfloor\frac{d[k-1]+d[k]+2}{4}\right\rfloor,
\qquad a[k]=e[k]+u[k].
\\]

At the left endpoint, reflection gives \\(d[-1]=d[0]=0\\).

| Even coordinate \\(2k\\) | Update correction \\(u[k]\\) | Coarse coefficient \\(a[k]\\) |
|---|---|---|
| 0 | \\(\lfloor(0+0+2)/4\rfloor=\lfloor 2/4\rfloor=0\\) | \\(2+0=2\\) |
| 2 | \\(\lfloor(0+5+2)/4\rfloor=\lfloor 7/4\rfloor=1\\) | \\(6+1=7\\) |
| 4 | \\(\lfloor(5+0+2)/4\rfloor=\lfloor 7/4\rfloor=1\\) | \\(8+1=9\\) |
| 6 | \\(\lfloor(0+0+2)/4\rfloor=\lfloor 2/4\rfloor=0\\) | \\(6+0=6\\) |

The sample at coordinate 3 is 5 above its prediction. That detail raises
both neighboring coarse coefficients by 1. The output is
\\(a=(2,7,9,6)\\) and \\(d=(0,5,0,0)\\).

> **Note: Convolution agrees with unrounded lifting.** For the same line,
> reflect the samples needed at the ends: \\(x[-2]=6\\), \\(x[-1]=4\\), and
> \\(x[8]=6\\). Keep the low-pass sums at even coordinates and the high-pass
> sums at odd coordinates.
>
> | \\(k\\) | Coarse \\(a[k]\\) at \\(2k\\) | Detail \\(d[k]\\) at \\(2k+1\\) |
> |---|---|---|
> | 0 | \\((-6+8+12+8-6)/8=2\\) | \\((-2+8-6)/2=0\\) |
> | 1 | \\((-2+8+36+24-8)/8=7.25\\) | \\((-6+24-8)/2=5\\) |
> | 2 | \\((-6+24+48+14-6)/8=9.25\\) | \\((-8+14-6)/2=0\\) |
> | 3 | \\((-8+14+36+12-6)/8=6\\) | \\((-6+12-6)/2=0\\) |
>
> These coefficients match linear lifting exactly. In the reversible
> JPEG 2000 example above, the rounded update gives \\(7\\) and \\(9\\)
> instead of \\(7.25\\) and \\(9.25\\) for the two middle coarse coefficients.

## 4. How J2K runs the forward transform on the CPU

J2K lifts columns first, then rows. It packs the low-pass coefficients before
the high-pass coefficients along each axis and applies the next level to the
top-left (LL) band.

<details class="impl-ref" open>
<summary>Implementation reference</summary>

- **Exact integer path.** [The encoder's component preparation] calls
  [`try_forward_dwt_packed_i64`], which reuses one scratch line and calls
  [`forward_lift_53_i64_phase`]. With positive divisors, `div_euclid` gives
  floor division even for negative sums. For an even-length line at an even
  origin, [the fast path] subtracts the last odd sample's only even neighbor:
  the reflected average is that neighbor itself.
- **Packed `f32` path.** The [grayscale encoder call] uses the same rounded
  corrections on integer-valued `f32` samples. The [5/3 lifting kernel] runs
  predict on the high band and update on the low band. It handles mirrored
  edges separately so interior samples can use SIMD. [Column strips] put
  several adjacent columns in contiguous scratch memory for those operations.

[The encoder's component preparation]: https://github.com/frames-sg/j2k/blob/703620579329a7a2e2d516d38627b112c25b2142/crates/j2k-native/src/j2c/encode/typed_i64/prepare/transform.rs#L56-L63
[`try_forward_dwt_packed_i64`]: https://github.com/frames-sg/j2k/blob/703620579329a7a2e2d516d38627b112c25b2142/crates/j2k-native/src/j2c/fdwt/packed.rs#L782-L805
[`forward_lift_53_i64_phase`]: https://github.com/frames-sg/j2k/blob/703620579329a7a2e2d516d38627b112c25b2142/crates/j2k-native/src/j2c/fdwt.rs#L235-L252
[the fast path]: https://github.com/frames-sg/j2k/blob/703620579329a7a2e2d516d38627b112c25b2142/crates/j2k-native/src/j2c/fdwt.rs#L367-L393
[grayscale encoder call]: https://github.com/frames-sg/j2k/blob/703620579329a7a2e2d516d38627b112c25b2142/crates/j2k-native/src/j2c/encode/single_tile/accelerator.rs#L421-L433
[5/3 lifting kernel]: https://github.com/frames-sg/j2k/blob/703620579329a7a2e2d516d38627b112c25b2142/crates/j2k-native/src/j2c/fdwt/lifting.rs#L710-L751
[Column strips]: https://github.com/frames-sg/j2k/blob/703620579329a7a2e2d516d38627b112c25b2142/crates/j2k-native/src/j2c/fdwt/lifting.rs#L102-L114

</details>

Next: [see how the row and column transforms build an image pyramid](05-image-pyramid.md).
