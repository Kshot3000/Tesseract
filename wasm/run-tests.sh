#!/usr/bin/env bash
# Build the light client for wasm32, generate vectors natively, and run the
# suite in Node (and, if Playwright's Chromium is available, in Chromium).
#
#   wasm/run-tests.sh                 # Node; Chromium if it can be loaded
#   MAINNET=1 wasm/run-tests.sh       # also mainnet-size primitives (~20 s more)
#   REQUIRE_BROWSER=1 wasm/run-tests.sh   # fail if Chromium cannot run
set -euo pipefail
cd "$(dirname "$0")"

cargo build --release --lib --target wasm32-unknown-unknown
cargo build --release --bin vectors
wasm=target/wasm32-unknown-unknown/release/tesseract_wasm.wasm

vec=$(mktemp -d)
trap 'rm -rf "$vec"' EXIT
if [ "${MAINNET:-0}" = 1 ]; then
  ./target/release/vectors "$vec" --mainnet
else
  ./target/release/vectors "$vec"
fi

node tests/node.mjs "$wasm" "$vec"

if node -e 'require("playwright")' 2>/dev/null; then
  node tests/browser.mjs "$wasm" "$vec"
elif [ "${REQUIRE_BROWSER:-0}" = 1 ]; then
  echo "REQUIRE_BROWSER=1 but Playwright is not available" >&2
  exit 1
else
  echo "skipping Chromium: Playwright is not available"
fi
