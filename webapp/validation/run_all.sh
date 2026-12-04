#!/usr/bin/env bash
# Validate the Rust engine against the original R scripts for every case in
# validation/cases. Requires R with dplyr + tibble (set R_LIBS_USER if needed).
#   R_NSIM  simulations for the (slow) R reference run   [default 1000]
#   NSIM    simulations for the Rust run                 [default 5000]
set -euo pipefail
cd "$(dirname "$0")/.."
R_NSIM="${R_NSIM:-1000}"
NSIM="${NSIM:-5000}"
OUT="${OUT:-$(mktemp -d)}"

cargo build --release -q
status=0
for case in validation/cases/*.json; do
  name="$(basename "$case" .json)"
  echo "=== $name"
  ./target/release/avb export "$case" > "$OUT/$name.export.csv"
  ./target/release/avb results "$case" "$NSIM" > "$OUT/$name.rust.csv"
  Rscript validation/r_reference.R "$OUT/$name.export.csv" "$R_NSIM" "$OUT/$name.r.csv" 2>/dev/null | tail -1
  python3 validation/compare.py "$OUT/$name.rust.csv" "$OUT/$name.r.csv" || status=1
done
exit $status
