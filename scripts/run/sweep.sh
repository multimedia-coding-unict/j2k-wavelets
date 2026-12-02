#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../.."

# Space-separated Kodak PNG filenames (e.g. "1.png 8.png"). Empty selects all.
IMAGES="${IMAGES-1.png 7.png 8.png 20.png 24.png}"
# Set MODES (or MODE for a single mode) to restrict the wavelets.
read -r -a modes <<< "${MODES:-${MODE:-53d 97}}"
read -r -a scales <<< "${SCALES:-1 2 4 8 16 32 64 128}"
if ((${#modes[@]} == 0 || ${#scales[@]} == 0)); then
    printf 'Select at least one mode and scale\n' >&2
    exit 1
fi
for mode in "${modes[@]}"; do
    if [[ "$mode" != 53d && "$mode" != 97 ]]; then
        printf 'Unknown lossy mode: %s\n' "$mode" >&2
        exit 1
    fi
done
for arg in "$@"; do
    case "$arg" in
        --subband-weighted|--midpoint|--)
            printf 'The sweep controls %s; pass images via IMAGES\n' "$arg" >&2
            exit 1
            ;;
    esac
done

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

out="${OUT_DIR:-./results/kodak-lossy}"
if [[ -e "$out" ]]; then
    printf 'Output path already exists: %s (set OUT_DIR to a fresh path)\n' "$out" >&2
    exit 1
fi

variants=()
for weighting in uniform weighted; do
    for reconstruction in edge midpoint; do
        flags=()
        if [[ "$weighting" == weighted ]]; then
            flags+=(--subband-weighted)
        fi
        if [[ "$reconstruction" == midpoint ]]; then
            flags+=(--midpoint)
        fi
        variant="$out/$weighting-$reconstruction"
        variants+=("$variant")
        for scale in "${scales[@]}"; do
            for mode in "${modes[@]}"; do
                harness/run_harness.sh --wavelet-only "$@" "${flags[@]}" --mode "$mode" \
                    --scale "$scale" --out "$variant/scale-$scale" -- "${images[@]}"
            done
        done
    done
done
harness/compare_bpp_psnr.py "${variants[@]}" > "$out/comparison.csv"
