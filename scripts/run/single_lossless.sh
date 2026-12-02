#!/usr/bin/env bash
set -euo pipefail

cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.."
exec harness/run_harness.sh --out .local/results/kodak01 "$@" -- .local/test_images/kodak/1.png
