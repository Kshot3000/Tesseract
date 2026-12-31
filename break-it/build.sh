#!/bin/sh
# Builds site/break/break.wasm, or the file named as the first argument.
# The same toolchain gives the same bytes wherever it runs.
set -eu
cd "$(dirname "$0")"
out=${1:-../site/break/break.wasm}
home=${CARGO_HOME:-$HOME/.cargo}
sysroot=$(rustc --print sysroot)
root=$(cd .. && pwd)
RUSTFLAGS="--remap-path-prefix=$root=. --remap-path-prefix=$home=cargo --remap-path-prefix=$sysroot=rust -C link-arg=--strip-all" \
  cargo build --release --locked --lib --target wasm32-unknown-unknown
cp target/wasm32-unknown-unknown/release/tesseract_break_it.wasm "$out"
chmod 644 "$out"
sha256sum "$out"
