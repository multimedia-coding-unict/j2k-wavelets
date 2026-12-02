# JPEG 2000 wavelet harness

From the repository root, run:

```bash
harness/run_harness.sh --sweep --levels 5 path/to/image.png
```

`--mode 53` selects reversible 5/3 (the default), `--mode 53d` selects 5/3
with deadzone quantization, and `--mode 97` selects irreversible 9/7.
`--sweep` runs `53` and `97`. `--scale` sets the quantization scale for
`53d` and `97` (default: 1). In `53d`, a scale of 1 keeps the coefficients
exact, while larger scales coarsen quantization:

```bash
harness/run_harness.sh --mode 53d --scale 2 path/to/image.png
```

The harness uses the native decoder for `53d`. OpenJPEG decoded the
lossy `53d` codestreams from Kodak #1 to different samples.

`--levels` defaults to 5; the encoder caps it to the image dimensions.
Use `--no-mct` to inspect R, G, and B instead of the transformed color
components.

Pass one or more PNGs or directories. Directories are searched recursively;
relative paths are preserved inside `results/<directory>/`. Use `--out` to
choose another output root. Paths passed to the wrapper are relative to the
repository root. Each file gets a directory named after its stem, with a
subdirectory for each selected mode:

```text
results/image/53/
  encoded.j2c
  decoded.png
  summary.json
  debug/
    unquantized/
      pyramid.json
      components.png
      component-0.png
      component-0.f32le
      ...
    quantized/
      pyramid.json
      components.png
      component-0.png
      component-0.i32le
      ...
    diff.png
```

The harness captures the staged CPU encoder's coefficients after level shifting
and any color transform, both before and after quantization. It decodes the resulting
classic single-tile codestream and checks that `53` and `53d` at scale 1
reproduce the input samples exactly. `summary.json` records size, bits per
pixel, quantization mode and scale, whether the samples matched exactly,
and PSNR in dB across all channels (`null` for an exact match). It also
records CPU wall time in milliseconds: `encode_ms` measures a separate
encode without wavelet capture, and `decode_ms` includes codestream parsing
and native decode. The timings exclude PNG I/O, PSNR calculation, and
debug output. `--timing-runs N` (default: 1) records `N` in the summary and,
for `N` greater than 1, reports the median after a warm-up for each operation.

Each map is the size of its component. Resolution 0 is the coarsest LL in the
top left. Each split places HL to the right of LL, LH below it, and HH to the
lower right. Higher resolution indices show finer details. In each grayscale
map, zero is mid-gray, negative coefficients shade toward black, and positive
coefficients shade toward white. The quantized maps show reconstructed
coefficients in the original units: by default, nonzero 9/7 values use the bin
midpoint, and 5/3 values use the bin index times the step. LL scales magnitude
linearly; detail bands scale it logarithmically. Both maps use the maximum
absolute unquantized coefficient in each band, so the scale stays fixed
across runs that only vary `--scale`.

Each `components.png` places all component maps side by side in channel order
with 8-pixel black borders and gutters. `diff.png` uses the same layout and
per-band scaling to show the absolute coefficient error. Black means no
visible difference; brighter pixels show larger errors.

`pyramid.json` gives the component names, band rectangles, and coefficient
ranges, plus the step size for each quantized band. The `.f32le` files store
unquantized 32-bit floats; the `.i32le` files store signed 32-bit quantizer
outputs. Both are little-endian and row-major with no header. To load a plane
in NumPy, use `np.fromfile(path, dtype="<f4").reshape(height, width)` for
unquantized coefficients or `dtype="<i4"` for quantized coefficients.

## Comparing rate and distortion

Use `--wavelet-only` with `--mode 53d` and `--mode 97` to hold quantization
and color processing fixed. Both modes apply the irreversible color transform
(ICT) to the input pixels before encoding: the codec pairs its own ICT with
the irreversible 9/7 wavelet only, so the harness runs the matrix itself and
stores each centered component biased by 256 as unsigned samples at one extra
bit of depth. Images with fewer than three channels keep coding their channels
directly. `--scale` is the same absolute deadzone step in every band, in each
wavelet's native coefficient units. It must be an exactly representable whole
number between 1 and `2^bit_depth`. Both modes reconstruct each coefficient as
the signed bin index times the step, apply the inverse ICT, and clip the
samples to the source depth. This applies to the harness's `decoded.png`, PSNR,
and quantized maps; a regular decoder uses the bin midpoint for the 9/7
codestream. Both modes write PLT packet lengths. The ICT is irreversible, so a
wavelet-only round trip is not exact: even at a unit step, `summary.json`
reports the transform's own rounding as a finite PSNR.

```bash
image=.local/test_images/kodak/1.png  # or another PNG
for mode in 53d 97; do
    for scale in 4 8 16 32 64; do
        harness/run_harness.sh --mode "$mode" --wavelet-only --scale "$scale" \
            --out "results/comparison/$mode/scale-$scale" -- "$image"
    done
done
harness/compare_bpp_psnr.py results/comparison/53d results/comparison/97 > results/comparison.csv
```

The comparison script reads `summary.json` files recursively and writes
the measured points in order of increasing bits per pixel within each
image and mode. Timing columns are blank for older summaries. Use a fresh
output directory for a different sweep, and use the same input paths for
both modes so their per-image results line up. Add `--plot results/comparison.svg`
with Matplotlib installed to plot PSNR versus bit rate, one panel per image.
Exact matches are `inf` in the CSV and are left off the plot. Compare PSNR
at similar measured bit rates as well as at identical steps: the wavelets
can give different rates at the same step. In the regular modes, `--no-mct`
alone leaves the usual mode-specific steps and reconstruction rules in place.
