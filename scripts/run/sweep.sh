#!/usr/bin/env bash
set -euo pipefail

# Space-separated Kodak PNG filenames (e.g. "1.png 8.png"). Empty selects all.
IMAGES="${IMAGES:-}"
# --wavelet-only holds the color transform fixed (the harness applies the ICT
# itself), so MODE changes only the wavelet: 53d or 97.
MODE="${MODE:-53d}"

kodak_dir=.local/test_images/kodak
read -r -a selected <<< "$IMAGES"
images=()
if ((${#selected[@]})); then
    for image in "${selected[@]}"; do
        images+=("$kodak_dir/$image")
    done
else
    shopt -s nullglob
    images=("$kodak_dir"/*.png)
    if ((${#images[@]} == 0)); then
        printf 'No Kodak PNGs found in %s\n' "$kodak_dir" >&2
        exit 1
    fi
fi

read -r -a scales <<< "1 2 4 8 16 32"
out="${OUT_DIR:-./results/kodak-lossy}"

for scale in "${scales[@]}"; do
    harness/run_harness.sh --mode "$MODE" --wavelet-only "$@" --scale "$scale" \
        --out "$out/scale-$scale" -- "${images[@]}"
done
