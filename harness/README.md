# JPEG 2000 wavelet harness

From the repository root, run:

```bash
harness/run_harness.sh --sweep --levels 5 path/to/image.png
```

`--mode 53` selects reversible 5/3 (the default) and `--mode 97` selects
irreversible 9/7. `--sweep` runs both. `--levels` defaults to 5; the encoder
caps it to the image dimensions. Use `--no-mct` to inspect R, G, and B
instead of the transformed color components.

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
    pyramid.json
    component-0.png
    component-0.f32le
    ...                       one map and one coefficient plane per component
```

The harness captures the staged CPU encoder's coefficients after level shifting
and any color transform, and before quantization. It decodes the resulting
classic single-tile codestream and checks that 5/3 reproduces the input samples
exactly. `summary.json` records size, bits per pixel, and whether the samples
matched exactly.

Each map is the size of its component. Resolution 0 is the coarsest LL in the
top left. Each split places HL to the right of LL, LH below it, and HH to the
lower right. Higher resolution indices show finer details. LL uses linear
grayscale; detail bands use gray for zero, blue for positive, and orange for
negative, with log-scaled magnitude. Each band is scaled independently to its
own maximum absolute coefficient.

`pyramid.json` gives the component names, band rectangles in the maps, and
the coefficient ranges. The `.f32le` files contain the unscaled coefficients
in the same layout: little-endian 32-bit floats in row-major order, without
a header. For example, load a plane with NumPy using
`np.fromfile(path, dtype="<f4").reshape(height, width)`.
