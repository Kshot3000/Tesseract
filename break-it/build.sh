#!/bin/sh
# Builds site/break/break.wasm, or the file named as the first argument.
# The same toolchain gives the same bytes wherever the repository is.
set -eu
cd "$(dirname "$0")"
out=${1:-../site/break/break.wasm}
root=$(cd .. && pwd)
home=${CARGO_HOME:-$HOME/.cargo}
sysroot=$(rustc --print sysroot)
# Cargo mixes the full path of `..` into the names in the binary, because that
# crate is outside this workspace. So it builds through a link at a fixed path.
link=/tmp/tesseract-break-it
if ! ln -s "$root" "$link"; then
  echo "$link exists: another build is running, or one was cut off. If so, remove it." >&2
  exit 1
fi
trap 'rm "$link"' EXIT
trap 'exit 1' HUP INT TERM
RUSTFLAGS="--remap-path-prefix=$link=. --remap-path-prefix=$root=. --remap-path-prefix=$home=cargo --remap-path-prefix=$sysroot=rust -C link-arg=--strip-all" \
  cargo build --release --locked --lib --target wasm32-unknown-unknown \
  --manifest-path "$link/break-it/Cargo.toml" --target-dir target
cp target/wasm32-unknown-unknown/release/tesseract_break_it.wasm "$out"
chmod 644 "$out"
sha256sum "$out"
