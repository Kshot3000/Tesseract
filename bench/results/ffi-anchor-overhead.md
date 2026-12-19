# FFI C ABI anchored vs unanchored signing overhead on alien (issue #232)

Packet: measure on alien the anchored signing path's overhead over the plain path
through the C ABI, at Cardano's mainnet KES parameters. The `ffi-alien.md` record
(#226) printed first-signature times but not the anchored leg's duration, and no
file carried per-call steady-state numbers for either path.

Labels: everything below is **Measured** for the single recorded run on this machine,
with the crate's reference in-memory monotonic anchor as the reserve callback. The
in-memory callback is not a production TPM/HSM/witness anchor and proves no
durability or separation (`src/anchor.rs`); a production anchor's cost is not
measured here (Gap). Research prototype, not audited, not for production; no
node-integration claim. No ABI or `src/` behaviour change in this packet.

## Machine (alien seat, observed 2026-12-19 ~07:40 UTC)

- WSL2 distro `octanode` on the council host; kernel 6.18.58.1-microsoft-standard-WSL2, x86_64.
- CPU: 11th Gen Intel Core i9-11900KF @ 3.50GHz; WSL reports **6 visible CPUs** this
  session (the 2026-12-10 record saw 16; WSL CPU/memory reporting varies between sessions).
- RAM: **31 GB** visible to WSL this session (the 2026-12-10 record saw 122 GB).
- Disk: 735 GB free on `/`.
- Ubuntu 24.04 LTS; rustc 1.100.1 (20ddd0171 2026-11-25), cargo 1.100.1 (3acc79c0c 2026-11-05);
  cc = gcc 13.3.0 (Ubuntu 13.3.0-6ubuntu2~24.04.1); git 2.43.0.
- Load at run start: 0.19 / 0.16 / 0.12 (1/5/15 min), no other bench process running.
- The resident llama model (127.0.0.1:18434, fully GPU-resident) was untouched by this
  CPU-only bench and health-checked around the run: `{"status":"ok"}` before (07:36 UTC)
  and after (07:43 UTC).
- Clone used: the shared alien clone `/root/tesseract-57`. As found: branch
  `hermes/wots-verify-57` at eed6581, plus an untracked `ffi/target` build-artifact
  directory from an earlier session's prep (moved aside for the run, deleted after;
  the clone was restored to its original state afterwards). The branch under test was
  fetched for the run.

## Design and pre-run checkpoint

Harness: `ffi/tests/anchor_overhead.rs`, commit d166fc7 on branch
`hermes/ffi-anchor-overhead-232` (base d258a97 = origin/main). The pre-run checkpoint
on issue #232 (comment, 2026-12-19 07:12:56Z) fixed the design and repeat counts
before any run; the counts below were not tuned after seeing numbers.

- Parameters: `Params::cardano_mainnet_like()` — 64 periods x 129,600 slots/period;
  full signature length 1,516 B (asserted in the harness).
- One key (seed 0x23 x 32), one period, one bottom tree. Key generation is outside
  every timer, the same scope as the #226 record.
- Warm-up: plain `tess_hkes_sign` at offset 0 builds the 129,600-leaf bottom tree;
  printed, same scope as the #226 record.
- Then 64 matched pairs: plain `tess_hkes_sign` at odd offsets 1..127, anchored
  `tess_hkes_sign_anchored` at the next even offsets 2..128, strictly increasing
  throughout, so neither the one-time-key rule nor the monotonic anchor refuses a
  call. A pair differs by one slot (identical positions would re-sign a spent slot);
  the WOTS+ work per slot does not depend on the offset.
- Same fixed message for every call; signature and checkpoint buffers reused across
  calls, so the timed region is the call, not an allocation.
- Timing: `std::time::Instant` (monotonic) around each individual ABI call, printed in
  microseconds; min/median/mean/max per path in the summary.
- The anchored path's reserve callback is the crate's reference `InMemoryMonotonicAnchor`
  bridged through the ABI exactly as `tests/abi.rs` does for the rollback scenario.
- The harness asserts the last anchored signature verifies through the ABI and that the
  callback ran: the anchor's high-water mark must end at the last offset (printed).

## Recorded run (alien, 2026-12-19 07:42:03Z)

`cargo build --release` in `ffi/` finished in 16.36 s (warm cache; `tesseract` +
`tesseract-ffi` recompiled, BUILD_RC=0), then:

    cargo test --release --test anchor_overhead -- --nocapture

Exit 0 (BENCH_RC=0). Verbatim output, every observed time (the cargo build lines
above the test are not reproduced):

```
running 1 test
warmup plain offset 0 (bottom-tree build, 129,600 leaves): 14.89 s
pair 001 plain    offset 001:      49.9 us
pair 001 anchored offset 002:      46.9 us
pair 002 plain    offset 003:      66.3 us
pair 002 anchored offset 004:      51.5 us
pair 003 plain    offset 005:      72.0 us
pair 003 anchored offset 006:      72.8 us
pair 004 plain    offset 007:      53.7 us
pair 004 anchored offset 008:      77.1 us
pair 005 plain    offset 009:      51.5 us
pair 005 anchored offset 010:      48.0 us
pair 006 plain    offset 011:      56.6 us
pair 006 anchored offset 012:     104.8 us
pair 007 plain    offset 013:      96.4 us
pair 007 anchored offset 014:      83.2 us
pair 008 plain    offset 015:      45.4 us
pair 008 anchored offset 016:      57.0 us
pair 009 plain    offset 017:      71.8 us
pair 009 anchored offset 018:      49.4 us
pair 010 plain    offset 019:      46.7 us
pair 010 anchored offset 020:      54.7 us
pair 011 plain    offset 021:      64.8 us
pair 011 anchored offset 022:      51.1 us
pair 012 plain    offset 023:      48.0 us
pair 012 anchored offset 024:      41.2 us
pair 013 plain    offset 025:      55.9 us
pair 013 anchored offset 026:      36.0 us
pair 014 plain    offset 027:      51.8 us
pair 014 anchored offset 028:      50.4 us
pair 015 plain    offset 029:      45.0 us
pair 015 anchored offset 030:      48.0 us
pair 016 plain    offset 031:      45.2 us
pair 016 anchored offset 032:      55.4 us
pair 017 plain    offset 033:      45.2 us
pair 017 anchored offset 034:      50.4 us
pair 018 plain    offset 035:      47.4 us
pair 018 anchored offset 036:      48.1 us
pair 019 plain    offset 037:      38.2 us
pair 019 anchored offset 038:      48.1 us
pair 020 plain    offset 039:      52.2 us
pair 020 anchored offset 040:      50.5 us
pair 021 plain    offset 041:      45.2 us
pair 021 anchored offset 042:      48.3 us
pair 022 plain    offset 043:      50.4 us
pair 022 anchored offset 044:      50.0 us
pair 023 plain    offset 045:      40.7 us
pair 023 anchored offset 046:      40.5 us
pair 024 plain    offset 047:      49.9 us
pair 024 anchored offset 048:      47.9 us
pair 025 plain    offset 049:      47.4 us
pair 025 anchored offset 050:      40.9 us
pair 026 plain    offset 051:      45.1 us
pair 026 anchored offset 052:      39.2 us
pair 027 plain    offset 053:      49.8 us
pair 027 anchored offset 054:      47.9 us
pair 028 plain    offset 055:      54.6 us
pair 028 anchored offset 056:      60.4 us
pair 029 plain    offset 057:      38.7 us
pair 029 anchored offset 058:      48.0 us
pair 030 plain    offset 059:      45.2 us
pair 030 anchored offset 060:      45.7 us
pair 031 plain    offset 061:      41.6 us
pair 031 anchored offset 062:      45.4 us
pair 032 plain    offset 063:      47.4 us
pair 032 anchored offset 064:      45.7 us
pair 033 plain    offset 065:      45.2 us
pair 033 anchored offset 066:      45.7 us
pair 034 plain    offset 067:      38.2 us
pair 034 anchored offset 068:      38.5 us
pair 035 plain    offset 069:      45.2 us
pair 035 anchored offset 070:      40.8 us
pair 036 plain    offset 071:      57.1 us
pair 036 anchored offset 072:      41.0 us
pair 037 plain    offset 073:      35.8 us
pair 037 anchored offset 074:      45.5 us
pair 038 plain    offset 075:      40.8 us
pair 038 anchored offset 076:      40.9 us
pair 039 plain    offset 077:      47.8 us
pair 039 anchored offset 078:      48.0 us
pair 040 plain    offset 079:      35.9 us
pair 040 anchored offset 080:      53.4 us
pair 041 plain    offset 081:      39.8 us
pair 041 anchored offset 082:      57.4 us
pair 042 plain    offset 083:      47.5 us
pair 042 anchored offset 084:      38.8 us
pair 043 plain    offset 085:      52.1 us
pair 043 anchored offset 086:      45.7 us
pair 044 plain    offset 087:      75.9 us
pair 044 anchored offset 088:      86.0 us
pair 045 plain    offset 089:      70.6 us
pair 045 anchored offset 090:      49.1 us
pair 046 plain    offset 091:      64.1 us
pair 046 anchored offset 092:      50.7 us
pair 047 plain    offset 093:      50.2 us
pair 047 anchored offset 094:      56.4 us
pair 048 plain    offset 095:     100.3 us
pair 048 anchored offset 096:      74.9 us
pair 049 plain    offset 097:      52.6 us
pair 049 anchored offset 098:      49.0 us
pair 050 plain    offset 099:      56.1 us
pair 050 anchored offset 100:      51.7 us
pair 051 plain    offset 101:      42.3 us
pair 051 anchored offset 102:      55.8 us
pair 052 plain    offset 103:      60.1 us
pair 052 anchored offset 104:      67.3 us
pair 053 plain    offset 105:      50.6 us
pair 053 anchored offset 106:      59.3 us
pair 054 plain    offset 107:      53.9 us
pair 054 anchored offset 108:      51.5 us
pair 055 plain    offset 109:      38.2 us
pair 055 anchored offset 110:      46.6 us
pair 056 plain    offset 111:      51.0 us
pair 056 anchored offset 112:      51.4 us
pair 057 plain    offset 113:      51.4 us
pair 057 anchored offset 114:      52.9 us
pair 058 plain    offset 115:      65.0 us
pair 058 anchored offset 116:      64.2 us
pair 059 plain    offset 117:      55.6 us
pair 059 anchored offset 118:      55.0 us
pair 060 plain    offset 119:      37.3 us
pair 060 anchored offset 120:      56.3 us
pair 061 plain    offset 121:      48.3 us
pair 061 anchored offset 122:      51.8 us
pair 062 plain    offset 123:      56.1 us
pair 062 anchored offset 124:      74.7 us
pair 063 plain    offset 125:      46.9 us
pair 063 anchored offset 126:      47.7 us
pair 064 plain    offset 127:      49.8 us
pair 064 anchored offset 128:      56.6 us
tess_hkes_anchor (bottom tree already built): 0.000 s
anchor high-water after 64 anchored reserves: period 0 offset 128
summary: 64 matched pairs (reps=64); plain min/median/mean/max = 35.8/49.9/51.9/100.3 us; anchored min/median/mean/max = 36.0/50.2/53.0/104.8 us; median delta = +0.3 us
test anchor_reserve_overhead_mainnet ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 14.90s
```

## What the run shows (Measured, this machine, this callback)

- Plain path: min/median/mean/max = 35.8/49.9/51.9/100.3 us over 64 calls.
- Anchored path: min/median/mean/max = 36.0/50.2/53.0/104.8 us over 64 calls.
- Median delta = +0.3 us (49.9 -> 50.2). The per-call spread on both paths (tens of
  us; maxima ~100 us) is far larger than the delta, so this run resolves no overhead
  of the anchored path beyond per-call jitter; the in-memory reserve callback's cost
  is below this machine's measurement resolution at this scale. The anchored path
  does strictly more work (the callback plus the monotonic check) and still lands
  inside the plain path's jitter.
- Warm-up (first plain signature, 129,600-leaf bottom-tree build): 14.89 s — the same
  scope as the 15.8–16.0 s record in `ffi-alien.md` (2026-12-10, a different run on a
  different machine state; both are Measured, neither supersedes the other).
- `tess_hkes_anchor` with the bottom tree already built: **0.000 s** as printed (3
  decimals, so < 0.5 ms) — the leg the #226 record asserted to take under 1.0 s
  without printing a number. The harness's `anchor_s < 1.0` assertion passed.
- Callback proof: after the 64 anchored reserves the anchor's high-water mark is
  period 0, offset 128 — the last signed offset. The callback path ran on every
  anchored call.

## ffi suite and C leg (same tree, immediately after, 07:42:19Z)

`cargo test --release` in `ffi/`: exit 0 (SUITE_RC=0), 15 passed, 0 failed.
Verbatim test-result lines:

```
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 13.52s
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 13.30s
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.85s
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.68s
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.46s
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

By binary: lib 0; `tests/abi.rs` 9 (header constants, header/exported set, null
pointers, iVRF+leader, image rollback, anchors, hash-KES, opcerts, mainnet
end-to-end); `tests/anchor_overhead.rs` 1 (the bench test again — printed times not
captured in this run, so they are not a second timing record); `tests/concurrency.rs`
3; `tests/opcert_classical_key.rs` 1; `tests/opcert_scheme_gate.rs` 1; doc-tests 0.

`./run-tests.sh` (C leg): exit 0 (CLEG_RC=0). Verbatim:

```
leader check: 221 of 4000 slots led at f = 1/20 with all the stake
C ABI test: 168 checks, 0 failures
ghc not found: Haskell test skipped
```

Haskell leg: **not run on alien** — ghc absent (same as the #226 record); not
installed for this packet.

## Limits

- One recorded run, one machine, one key, one period, offsets 0..128. No repeat of
  the full run was checkpointed; the counts above are the record.
- The reserve callback is the signer's own in-memory reference anchor: it models the
  protocol, not a production TPM/HSM/witness anchor, and proves no durability or
  separation (`src/anchor.rs`). A production anchor's cost is not measured here (Gap).
- The checkpoint state returned by the calls is not persisted in the bench; a
  deployment must persist it write-ahead before releasing a signature.
- Research prototype, not audited, not for production; no node-integration claim.