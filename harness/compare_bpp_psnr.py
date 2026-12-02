#!/usr/bin/env python3
# SPDX-License-Identifier: MIT OR Apache-2.0
"""Compare rate–distortion points from wavelet harness output directories."""

from __future__ import annotations

import argparse
import csv
import json
import math
import sys
from dataclasses import dataclass
from itertools import cycle, groupby
from pathlib import Path


@dataclass(frozen=True)
class Point:
    image: str
    mode: str
    run: Path
    scale: float | None
    bpp: float
    psnr: float
    encode_ms: float | None
    decode_ms: float | None
    timing_runs: int | None
    weighting: str | None
    reconstruction: str | None


def read_points(root: Path) -> list[Point]:
    if not root.is_dir():
        raise ValueError(f"{root}: not a directory")

    points = []
    for path in sorted(root.rglob("summary.json")):
        try:
            data = json.loads(path.read_text(encoding="utf-8"))
            bpp = data["bits_per_pixel"]
            psnr = data["psnr_db"]
            scale = data.get("quantization_scale")
            encode_ms = data.get("encode_ms")
            decode_ms = data.get("decode_ms")
            timing_runs = data.get("timing_runs")
            weighting = data.get("quantization_weighting")
            reconstruction = data.get("reconstruction")
            if not math.isfinite(bpp) or bpp <= 0:
                raise ValueError("bits_per_pixel must be finite and positive")
            if psnr is not None and not math.isfinite(psnr):
                raise ValueError("psnr_db must be finite or null for an exact match")
            for name, duration in (("encode_ms", encode_ms), ("decode_ms", decode_ms)):
                if duration is not None and (not math.isfinite(duration) or duration < 0):
                    raise ValueError(f"{name} must be finite and nonnegative")
            if timing_runs is not None and (type(timing_runs) is not int or timing_runs < 1):
                raise ValueError("timing_runs must be a positive integer")
        except (KeyError, TypeError, ValueError) as exc:
            raise ValueError(f"{path}: {exc}") from exc

        run = path.parent.relative_to(root)
        parts = list(run.parts)
        mode = parts.pop() if parts and parts[-1] in ("53", "53d", "97") else ""
        if len(parts) > 1 and parts[0].startswith("scale-"):
            parts.pop(0)
        image = Path(*parts).as_posix()
        psnr = math.inf if psnr is None else psnr
        points.append(
            Point(image, mode, run, scale, bpp, psnr, encode_ms, decode_ms, timing_runs,
                  weighting, reconstruction)
        )

    if not points:
        raise ValueError(f"{root}: no summary.json files found")
    return sorted(points, key=lambda point: (point.image, point.mode, point.bpp))


def save_plot(runs: list[tuple[Path, list[Point]]], output: Path) -> None:
    try:
        import matplotlib
    except ModuleNotFoundError as exc:
        raise ValueError("--plot requires Matplotlib; CSV output uses only Python") from exc
    matplotlib.use("Agg")
    import matplotlib.pyplot as plt

    images = sorted({point.image for _, points in runs for point in points})
    figure, grid = plt.subplots(
        len(images), 1, squeeze=False, figsize=(7, 3.8 * len(images)), layout="constrained"
    )
    axes = dict(zip(images, grid[:, 0]))
    labels = [root.name or str(root) for root, _ in runs]
    if len(set(labels)) != len(labels):
        labels = [str(root) for root, _ in runs]
    for (_, points), folder, marker in zip(runs, labels, cycle(("o", "s", "^", "D"))):
        for (image, mode), group in groupby(points, key=lambda point: (point.image, point.mode)):
            finite = [point for point in group if math.isfinite(point.psnr)]
            label = f"{folder} ({mode})" if mode else folder
            if not finite:
                label += " — exact only"
            axes[image].plot(
                [point.bpp for point in finite],
                [point.psnr for point in finite],
                marker=marker,
                label=label,
            )
    for image, axis in axes.items():
        if image != ".":
            axis.set_title(image)
        axis.set(xlabel="Codestream bits per pixel", ylabel="PSNR (dB)")
        axis.grid(alpha=0.25)
        axis.legend()
    figure.savefig(output, dpi=150)
    plt.close(figure)


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directories", type=Path, nargs="+", help="harness output directories")
    parser.add_argument("--plot", type=Path, help="also save a plot (e.g. comparison.svg)")
    args = parser.parse_args()

    try:
        runs = [(root, read_points(root)) for root in args.directories]
        if args.plot:
            save_plot(runs, args.plot)
    except (OSError, ValueError) as exc:
        parser.exit(1, f"{parser.prog}: {exc}\n")

    writer = csv.writer(sys.stdout, lineterminator="\n")
    writer.writerow(
        (
            "directory", "image", "mode", "run", "scale", "bits_per_pixel", "psnr_db",
            "encode_ms", "decode_ms", "timing_runs", "quantization_weighting", "reconstruction",
        )
    )
    for root, points in runs:
        for point in points:
            writer.writerow(
                (
                    root, point.image, point.mode, point.run, point.scale, point.bpp, point.psnr,
                    point.encode_ms, point.decode_ms, point.timing_runs,
                    point.weighting, point.reconstruction,
                )
            )


if __name__ == "__main__":
    main()
