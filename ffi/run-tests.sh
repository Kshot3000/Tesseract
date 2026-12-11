#!/usr/bin/env bash
# Build the C ABI and test it from C and, if GHC is installed, from Haskell.
#   ffi/run-tests.sh            # C and Haskell (Haskell skipped without ghc)
#   REQUIRE_GHC=1 ffi/run-tests.sh   # fail instead of skipping Haskell
set -euo pipefail
cd "$(dirname "$0")"
cargo build --release --quiet
LIB=target/release
OUT=target/abi-tests
mkdir -p "$OUT"

# C: link the static library, with warnings as errors.
cc -std=c11 -Wall -Wextra -Werror -O2 -Iinclude tests/c/abi_test.c \
  "$LIB/libtesseract_ffi.a" -lpthread -ldl -lm -o "$OUT/abi_test_c"
"$OUT/abi_test_c"

# Haskell: the same library through the foreign imports in haskell/.
if command -v ghc >/dev/null; then
  # -threaded, run at -N1: the concurrency checks (issue #264) need real
  # Haskell threads, and a spare capability would hide a lock-waiting
  # unsafe import deadlocking the one the anchor callback needs. The
  # timeout turns such a regression into a failure, not a hung job.
  ghc -O1 -v0 -Wall -Werror -threaded -ihaskell -outputdir "$OUT/hs" -Iinclude \
    haskell/Main.hs "$LIB/libtesseract_ffi.a" -lpthread -ldl -lm -o "$OUT/abi_test_hs"
  if command -v timeout >/dev/null; then
    timeout -k 10 600 "$OUT/abi_test_hs" +RTS -N1
  else
    "$OUT/abi_test_hs" +RTS -N1
  fi
elif [ "${REQUIRE_GHC:-0}" = 1 ]; then
  echo "ghc not found and REQUIRE_GHC=1" >&2
  exit 1
else
  echo "ghc not found: Haskell test skipped"
fi
