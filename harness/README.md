# JPEG 2000 wavelet harness

From the repository root, run:

```bash
harness/run_harness.sh --sweep --levels 5 path/to/image.png
```

`--mode 53` selects reversible 5/3 (the default), `--mode 53d` selects 5/3
with deadzone quantization, and `--mode 97` selects irreversible 9/7.
`--sweep` runs `53` and `97`. `--scale` sets the quantization scale for
`53d` and `97` (default: 1). With uniform `53d` quantization, a scale of 1
keeps the coefficients exact, while larger scales coarsen quantization:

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
reproduce the input samples exactly when the harness ICT is off. `summary.json`
records size, bits per pixel, quantization mode, weighting and scale, the
reconstruction rule, whether the samples matched exactly, and PSNR in dB
across all channels (`null` for an exact match). It also
records CPU wall time in milliseconds: `encode_ms` measures a separate
encode without wavelet capture, and `decode_ms` includes codestream parsing
and native decode. The timings exclude PNG I/O, PSNR calculation, and
debug output. `--timing-runs N` (default: 1) records `N` in the summary and,
for `N` greater than 1, reports the median after a warm-up for each operation.
Use `--summary-only` to save the measurements without the codestream, PNGs,
or coefficient dumps.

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

Use `--wavelet-only` with `--mode 53d` and `--mode 97` to compare wavelets
with the same color input, coder, and quantizer settings. Both modes apply the
irreversible color transform (ICT) before encoding: the codec pairs its own ICT with
the irreversible 9/7 wavelet only, so the harness runs the matrix itself and
stores each centered component biased by 256 as unsigned samples at one extra
bit of depth. Images with fewer than three channels keep coding their channels
directly. Both modes write PLT packet lengths and share quantization markers
across components.

By default, the whole-number `--scale` (1 to `2^bit_depth`) is the exact
deadzone step in every band, and coefficients reconstruct at the bin edge
(`index × step`). Two independent switches change that setup:

- `--subband-weighted` divides the scale by the L2 norm of each wavelet's
  synthesis basis in that band. This gives bands with larger pixel-domain
  gain a finer step. The 5/3 gains use the linearized inverse lifting
  filters, and steps round to the nearest integer, at least 1. The 9/7
  steps use the native 9/7 gains in the encoder's coefficient units. Both
  wavelets signal the rounded steps in QCD.
- `--midpoint` changes reconstruction without changing the codestream.
  For a nonzero 9/7 bin it uses the real midpoint. For 5/3 it uses the
  midpoint of the integers in the bin, with ties toward zero (a positive
  index of 1 at step 4 reconstructs to 5). Zero stays zero.

The reconstruction choice affects `decoded.png`, PSNR, and the coefficient
maps. A regular decoder uses midpoint for 9/7 and the native decoder uses
the bin edge for 5/3. The harness applies the inverse ICT and clips to the
source depth. The ICT itself introduces rounding even when quantization is
exact.

`scripts/run/sweep.sh` runs all four weighting/reconstruction combinations
for both wavelets and writes `comparison.csv` alongside the four variant
directories. The default input is Kodak #1; `IMAGES=''` selects all Kodak
PNGs. `SCALES` and `MODES` accept space-separated lists; `MODE` still
selects a single wavelet. `OUT_DIR` must be a fresh path.

```bash
scripts/run/sweep.sh --summary-only --timing-runs 3
```

The comparison script reads `summary.json` files recursively and writes
the measured points in order of increasing bits per pixel within each
image and mode. Pass each variant directory as a separate argument to compare
their curves. Add `--plot results/comparison.svg` with Matplotlib installed
to plot PSNR versus bit rate, one panel per image. Exact matches are `inf`
in the CSV and are left off the plot. Compare PSNR at matched measured
bitrates: the same `--scale` can give different rates. In the regular modes,
`--no-mct` alone leaves the usual mode-specific quantization and reconstruction
in place.
