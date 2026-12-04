#!/usr/bin/env bash
# Build the WebAssembly engine into www/engine.wasm.
#   ./build.sh          build only
#   ./build.sh serve    build, then serve www/ on http://localhost:8000
set -euo pipefail
cd "$(dirname "$0")"

rustup target add wasm32-unknown-unknown >/dev/null 2>&1 || true
cargo build --release --lib --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/avb_engine.wasm www/engine.wasm
if command -v wasm-opt >/dev/null 2>&1; then
  wasm-opt -O3 www/engine.wasm -o www/engine.wasm
fi
echo "www/engine.wasm: $(wc -c < www/engine.wasm) bytes"

if [[ "${1:-}" == "serve" ]]; then
  cd www
  python3 -m http.server "${PORT:-8000}"
fi
