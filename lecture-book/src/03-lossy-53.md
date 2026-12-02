# Lossy encoding with the 5/3 wavelet

The [5/3 lifting steps](02-lifting.md) can recover every sample if the decoder
gets the original coefficients. The teaching fork keeps those lifting steps
and lets us reduce the precision of their output before block coding.

## 1. The public API: a third combination

In the original j2k implementation (branch `source`), `EncodeOptions::reversible`
chose both the wavelet and how to carry its coefficients. The teaching fork
adds an opt-in flag, `reversible_deadzone_quantization`.

| Mode | `reversible` | Deadzone flag | Coefficients before block coding |
|---|---|---|---|
| 5/3 (original default) | `true` | `false` | Keep each integer |
| 9/7 (original lossy path) | `false` | `false` | Quantize with band-dependent steps |
| 5/3 with deadzone (new) | `true` | `true` | Request one absolute step for all bands |

<details class="impl-ref" open>
<summary>Implementation reference</summary>

Compare [`EncodeOptions` in `source`] with [the new option] in the
[feature diff]. In the new mode, `irreversible_quantization_scale` is the
requested absolute step in coefficient units. For 9/7 it still multiplies
the codec's existing steps.

```rust,ignore
let options = j2k_native::EncodeOptions {
    reversible: true,
    reversible_deadzone_quantization: true,
    irreversible_quantization_scale: 2.0,
    ..Default::default()
};
```

The new flag defaults to `false`. It requires raw pixels with at most
20 bits per sample.

[`EncodeOptions` in `source`]: https://github.com/frames-sg/j2k/blob/703620579329a7a2e2d516d38627b112c25b2142/crates/j2k-native/src/j2c/encode/options.rs#L19-L24
[the new option]: https://github.com/multimedia-coding-unict/j2k-wavelets/blob/ad6304e2e94d80430d15786e45c740aaa668a922/crates/j2k-native/src/j2c/encode/options.rs#L19-L40
[feature diff]: https://github.com/multimedia-coding-unict/j2k-wavelets/compare/703620579329a7a2e2d516d38627b112c25b2142...ad6304e2e94d80430d15786e45c740aaa668a922

</details>

## 2. Where the step is used

```text
Encode: 5/3 coefficients -> quantize (divide by step) -> bins -> block coder
Decode: block decoder -> bins -> rescale (multiply by step) -> inverse 5/3
```

**Before block coding.** The encoder computes the effective step
\\(\Delta\\) from the exponent and mantissa it will write to the header.
It turns each coefficient \\(c\\) into a signed bin index
\\(q=\operatorname{sign}(c)\lfloor |c|/\Delta\rfloor\\), the forward rule
from [JPEG 2000 Part 1], §E.2, Eq. E‑9.
Coefficients with \\(|c|<\Delta\\) all map to zero: that's the **deadzone**.

With a step of 2, the
[lifting example's detail of +5](02-lifting.md#example-an-odd-sample-above-its-prediction)
becomes bin `+2`: \\(\lfloor 5/2\rfloor=2\\). The block coder encodes that
index. A step of 1 preserves every integer at this stage; larger steps
usually create more zeros at the cost of more reconstruction error.

<details class="impl-ref" open>
<summary>Implementation reference</summary>

The [forward DWT call] still uses `options.reversible` to choose 5/3.
Where [`band_settings` used the same flag in `source`], the fork uses
[`reversible_quantization()`] so these coefficients go to the
[existing deadzone quantizer]. [`Quantizer::new`] computes the effective
step from the fields before quantizing.

[forward DWT call]: https://github.com/multimedia-coding-unict/j2k-wavelets/blob/ad6304e2e94d80430d15786e45c740aaa668a922/crates/j2k-native/src/j2c/encode/single_tile/accelerator.rs#L421-L433
[`band_settings` used the same flag in `source`]: https://github.com/frames-sg/j2k/blob/703620579329a7a2e2d516d38627b112c25b2142/crates/j2k-native/src/j2c/encode/single_tile/tile_encode/components.rs#L654-L666
[`reversible_quantization()`]: https://github.com/multimedia-coding-unict/j2k-wavelets/blob/ad6304e2e94d80430d15786e45c740aaa668a922/crates/j2k-native/src/j2c/encode/single_tile/tile_encode/components.rs#L654-L666
[existing deadzone quantizer]: https://github.com/frames-sg/j2k/blob/703620579329a7a2e2d516d38627b112c25b2142/crates/j2k-native/src/j2c/quantize.rs#L884-L894
[`Quantizer::new`]: https://github.com/multimedia-coding-unict/j2k-wavelets/blob/ad6304e2e94d80430d15786e45c740aaa668a922/crates/j2k-native/src/j2c/quantize.rs#L840-L851

</details>

**After block decoding.** The fork's native decoder recovers the same step
from the header fields and the subband's nominal range. When it has decoded
all bits of a bin index, it reconstructs the coefficient as
\\(\hat c=q\Delta\\). Here `+2 × 2 = +4`, so `+4` goes into inverse 5/3 lifting.

<details class="impl-ref" open>
<summary>Implementation reference</summary>

The [native decoder reads the step] for each subband. It uses the wavelet
choice separately to select the reconstruction rule. The
[5/3 reconstruction path] multiplies the reconstructed bin value by the step.

[native decoder reads the step]: https://github.com/frames-sg/j2k/blob/703620579329a7a2e2d516d38627b112c25b2142/crates/j2k-native/src/j2c/decode/subband_params.rs#L19-L49
[5/3 reconstruction path]: https://github.com/frames-sg/j2k/blob/703620579329a7a2e2d516d38627b112c25b2142/crates/j2k-native/src/j2c/bitplane/reconstruction.rs#L92-L112

</details>

## 3. How the step is stored

| Marker | What the fork writes in 5/3 deadzone mode |
|---|---|
| COD (coding style default) | Transform `1`: use reversible 5/3 lifting |
| QCD (quantization default) / QCC (component override) | Quantization style `2` (scalar expounded): one exponent/mantissa pair per subband |

**Part 1 compatibility.** [JPEG 2000 Part 1] (ITU-T T.800, 06/2019)
defines COD transform `1` as reversible 5/3 (Table A.20) and gives it a
step of 1, meaning no quantization (§E.1.2.1). The exponent/mantissa format
is for irreversible transforms (§§A.6.4–A.6.5, Tables A.28–A.30). The
fork's combination falls outside Part 1. A Part 1 encoder can still produce
lossy 5/3 output by truncating coding passes while keeping the step at 1
(§E.1, note; §E.1.2.2).

<details class="impl-ref" open>
<summary>Implementation reference</summary>

The [original QCD writer] signalled no quantization for 5/3. The fork's
[QCD/QCC writers] use `expounded_quantization` to select the marker format.
The [COD writer] still uses `reversible` to select the transform.

[original QCD writer]: https://github.com/frames-sg/j2k/blob/703620579329a7a2e2d516d38627b112c25b2142/crates/j2k-native/src/j2c/codestream_write.rs#L582-L628
[QCD/QCC writers]: https://github.com/multimedia-coding-unict/j2k-wavelets/blob/ad6304e2e94d80430d15786e45c740aaa668a922/crates/j2k-native/src/j2c/codestream_write.rs#L586-L696
[COD writer]: https://github.com/frames-sg/j2k/blob/703620579329a7a2e2d516d38627b112c25b2142/crates/j2k-native/src/j2c/codestream_write.rs#L522-L536

</details>

### Reading the step from the fields

The scalar-expounded format packs a 5-bit exponent \\(\epsilon_b\\) and an
11-bit mantissa \\(\mu_b\\) for each subband \\(b\\). The fork uses the Part 1
formula (§E.1.1.1, Eqs. E‑3/E‑4 and Table E.1) to recover the step:

\\[
\Delta_b = 2^{R_b-\epsilon_b}\left(1+\frac{\mu_b}{2048}\right)
\\]

The nominal range \\(R_b\\) is the component's sample depth from SIZ plus
the subband gain in bits: 0 for LL, 1 for HL/LH, and 2 for HH. For steps 2
and 3 the encoder chooses the same base of 2, so the exponent is
\\(R_b-1\\). A mantissa of 0 keeps that base; a mantissa of 1024 adds half
of it. For 8-bit samples:

| Band | Range bits | Exponent (both steps) | Mantissa (step 2) | Mantissa (step 3) |
|---|---:|---:|---:|---:|
| LL | 8 | 7 | 0 | 1024 |
| HL and LH | 9 | 8 | 0 | 1024 |
| HH | 10 | 9 | 0 | 1024 |

For example, the HL pair `(8, 1024)` gives
\\(2^{9-8}(1+1024/2048)=3\\). The exponents differ across bands so that the
same absolute step is recovered in each one.

<details class="impl-ref" open>
<summary>Implementation reference</summary>

The [step builder] passes each band's range bits and the requested step to
[`QuantStepSize`]. Its `from_delta` method chooses the marker fields;
`delta` converts them back to the effective step.

[step builder]: https://github.com/multimedia-coding-unict/j2k-wavelets/blob/ad6304e2e94d80430d15786e45c740aaa668a922/crates/j2k-native/src/j2c/quantize.rs#L369-L397
[`QuantStepSize`]: https://github.com/multimedia-coding-unict/j2k-wavelets/blob/ad6304e2e94d80430d15786e45c740aaa668a922/crates/j2k-native/src/j2c/quantize.rs#L50-L114

</details>

Next: [compare quantized 5/3 with the standard lossy 9/7 path](04-53-vs-97.md).

[JPEG 2000 Part 1]: https://www.itu.int/rec/T-REC-T.800-201906-S/en "ITU-T T.800 (06/2019) / ISO/IEC 15444-1:2019"
