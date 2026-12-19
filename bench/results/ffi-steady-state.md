# C ABI steady-state hash-KES signing time on alien (issue #234)

Packet: measure on alien the steady-state C ABI hash-KES signing time after
the first signature. PR #229's review states explicitly that no steady-state
time was measured: its 15.8–16.0 s range covers one first `tess_hkes_sign`
call including the sequential bottom-tree build (key generation excluded).

Labels: everything below is **Measured** for the single recorded run on this
machine. Research prototype, not audited, not for production; no
node-integration claim. No ABI or `src/` behaviour change in this packet.

## Steady state, defined from the code first (per the issue)

Read before any run, in `src/hashkes.rs`:

- The key handle caches the period's bottom tree (`Bottom { period, tree,
  top_sig, last_signed }`). `sign` calls `ensure_bottom`, which returns
  early when the cached tree belongs to the current period — so the
  129,600-leaf bottom tree is built once per period, on that period's first
  sign call, and every later sign in the same period is a period-secret
  derivation + one WOTS+ signature + a merkle path. **No rebuild per call.**
- `evolve`/`evolve_to` sets `bottom = None`: the next sign after a period
  boundary rebuilds the tree for the new period (measured here).
- The checkpoint (`HashKesState`) carries only period + last_signed — no
  tree; `restore` regenerates and fast-forwards.
- The `last_signed` guard refuses offsets at or below the highest signed in
  the period (strictly increasing within a period; a fresh period resets it).

So "steady-state" = the cached-tree path, and the harness below times exactly
that, plus the boundary rebuild legs.

## Machine (alien seat, observed 2026-12-19 ~08:16 UTC)

- WSL2 distro `octanode` on the council host; kernel 6.18.58.1-microsoft-standard-WSL2, x86_64.
- CPU: 11th Gen Intel Core i9-11900KF @ 3.50GHz; WSL reports **6 visible CPUs** this session.
- RAM: **31 GB** visible to WSL this session. Disk: 735 GB free on `/`.
- Ubuntu 24.04 LTS; rustc 1.100.1 (20ddd0171 2026-11-25), cargo 1.100.1.
- Load at run start: 0.15 / 0.16 / 0.52 (1/5/15 min), no other bench process running.
- The resident llama model (127.0.0.1:18434, fully GPU-resident) was untouched by this
  CPU-only bench and health-checked around the run: `{"status":"ok"}` before and after.
- Clone used: the shared alien clone `/root/tesseract-57` (restored to its
  as-found state after the #232 run); the branch under test was fetched for
  the run and the clone is restored afterwards.

## Design and pre-run checkpoint

Harness: `ffi/tests/steady_state.rs`, commit 0472c1d on branch
`hermes/ffi-steady-state-234` (stacked on `hermes/ffi-anchor-overhead-232`
@ c4e2139; base d258a97 = origin/main). The pre-run checkpoint on issue #234
(comment, 2026-12-19 ~08:12 UTC) fixed the design, offsets and repeat counts
before any run; the counts below were not tuned after seeing numbers.

- Parameters: `Params::cardano_mainnet_like()` — 64 periods x 129,600
  slots/period; full signature length 1,516 B (asserted).
- One key (seed 0x34 x 32), one fixed message for every call; key generation
  is outside every timer (same scope as the #226/#232 records); signature and
  checkpoint buffers reused, so the timed region is the call, not an
  allocation.
- Period 0: first signature at offset 0 (builds the bottom tree, printed);
  then 128 steady-state signatures at strictly increasing offsets 1..128.
- Period boundary: `tess_hkes_evolve_to(k, 1)` timed; `tess_hkes_period`
  asserted to be 1.
- Period 1: first signature at offset 0 (the rebuild, printed); then 8
  steady-state signatures at offsets 1..8.
- Untimed sanity: re-signing a spent slot (offset 5, period 1) must be
  refused `TESS_ERR_REUSE`; the last signature (period 1, offset 8) must
  verify through the ABI; the checkpoint must decode to period 1,
  last_signed 8.
- Timing: `std::time::Instant` (monotonic) around each individual ABI call;
  steady-state calls printed in microseconds, build/first calls in seconds;
  min/median/mean/max per phase.

## Recorded run (alien, 2026-12-19 08:16:45Z)

`cargo build --release` in `ffi/`: 38 crates compiled from scratch, finished
in 15.91 s (BUILD_RC=0), then:

    cargo test --release --test steady_state -- --nocapture

Exit 0 (BENCH_RC=0). Verbatim output, every observed time (the cargo build
lines above the test are not reproduced):

```
running 1 test
period 0 first signature offset 0 (bottom-tree build, 129,600 leaves): 13.43 s
steady 001 offset 001:      61.2 us
steady 002 offset 002:      63.5 us
steady 003 offset 003:      53.8 us
steady 004 offset 004:      43.8 us
steady 005 offset 005:      61.2 us
steady 006 offset 006:      52.1 us
steady 007 offset 007:      48.5 us
steady 008 offset 008:      64.0 us
steady 009 offset 009:      55.4 us
steady 010 offset 010:      46.1 us
steady 011 offset 011:      53.5 us
steady 012 offset 012:      58.1 us
steady 013 offset 013:      54.3 us
steady 014 offset 014:      63.3 us
steady 015 offset 015:      73.3 us
steady 016 offset 016:      39.5 us
steady 017 offset 017:      46.5 us
steady 018 offset 018:      63.3 us
steady 019 offset 019:      46.5 us
steady 020 offset 020:      60.4 us
steady 021 offset 021:      67.5 us
steady 022 offset 022:      63.7 us
steady 023 offset 023:      44.2 us
steady 024 offset 024:      97.9 us
steady 025 offset 025:      47.2 us
steady 026 offset 026:      59.6 us
steady 027 offset 027:      55.3 us
steady 028 offset 028:      50.8 us
steady 029 offset 029:      59.0 us
steady 030 offset 030:      46.1 us
steady 031 offset 031:      46.5 us
steady 032 offset 032:      53.0 us
steady 033 offset 033:      36.8 us
steady 034 offset 034:      46.0 us
steady 035 offset 035:      48.1 us
steady 036 offset 036:      42.4 us
steady 037 offset 037:      49.3 us
steady 038 offset 038:      45.8 us
steady 039 offset 039:      48.3 us
steady 040 offset 040:      39.0 us
steady 041 offset 041:      48.4 us
steady 042 offset 042:      50.8 us
steady 043 offset 043:      41.7 us
steady 044 offset 044:      36.5 us
steady 045 offset 045:      48.3 us
steady 046 offset 046:      48.2 us
steady 047 offset 047:      48.6 us
steady 048 offset 048:      62.7 us
steady 049 offset 049:      52.0 us
steady 050 offset 050:      57.6 us
steady 051 offset 051:      44.9 us
steady 052 offset 052:      45.1 us
steady 053 offset 053:      50.0 us
steady 054 offset 054:      63.8 us
steady 055 offset 055:      43.7 us
steady 056 offset 056:      98.8 us
steady 057 offset 057:      57.8 us
steady 058 offset 058:      61.7 us
steady 059 offset 059:      54.0 us
steady 060 offset 060:      61.4 us
steady 061 offset 061:      77.3 us
steady 062 offset 062:      87.5 us
steady 063 offset 063:      89.7 us
steady 064 offset 064:      65.2 us
steady 065 offset 065:      58.6 us
steady 066 offset 066:      62.4 us
steady 067 offset 067:      79.2 us
steady 068 offset 068:      39.6 us
steady 069 offset 069:      56.4 us
steady 070 offset 070:      55.4 us
steady 071 offset 071:      64.5 us
steady 072 offset 072:      47.8 us
steady 073 offset 073:      48.8 us
steady 074 offset 074:      46.6 us
steady 075 offset 075:      45.9 us
steady 076 offset 076:      49.5 us
steady 077 offset 077:      50.9 us
steady 078 offset 078:      46.3 us
steady 079 offset 079:      39.3 us
steady 080 offset 080:      41.5 us
steady 081 offset 081:      58.1 us
steady 082 offset 082:      39.5 us
steady 083 offset 083:      71.2 us
steady 084 offset 084:      57.4 us
steady 085 offset 085:      66.0 us
steady 086 offset 086:      42.5 us
steady 087 offset 087:      53.5 us
steady 088 offset 088:      45.7 us
steady 089 offset 089:      55.3 us
steady 090 offset 090:      41.4 us
steady 091 offset 091:      64.1 us
steady 092 offset 092:      68.2 us
steady 093 offset 093:      48.4 us
steady 094 offset 094:      57.6 us
steady 095 offset 095:      54.2 us
steady 096 offset 096:      48.1 us
steady 097 offset 097:      59.6 us
steady 098 offset 098:      52.8 us
steady 099 offset 099:      50.8 us
steady 100 offset 100:      46.9 us
steady 101 offset 101:      58.5 us
steady 102 offset 102:      42.0 us
steady 103 offset 103:      46.4 us
steady 104 offset 104:      50.2 us
steady 105 offset 105:      38.7 us
steady 106 offset 106:      38.9 us
steady 107 offset 107:      55.3 us
steady 108 offset 108:      36.3 us
steady 109 offset 109:      50.7 us
steady 110 offset 110:      46.1 us
steady 111 offset 111:      52.6 us
steady 112 offset 112:      37.1 us
steady 113 offset 113:      45.8 us
steady 114 offset 114:      52.8 us
steady 115 offset 115:      77.4 us
steady 116 offset 116:      67.9 us
steady 117 offset 117:      48.1 us
steady 118 offset 118:      57.9 us
steady 119 offset 119:      41.8 us
steady 120 offset 120:      46.0 us
steady 121 offset 121:      38.8 us
steady 122 offset 122:      46.1 us
steady 123 offset 123:      40.9 us
steady 124 offset 124:      36.6 us
steady 125 offset 125:      46.0 us
steady 126 offset 126:      50.5 us
steady 127 offset 127:      56.6 us
steady 128 offset 128:      51.6 us
period 0 steady summary: 128 calls, offsets 1..128; min/median/mean/max = 36.3/50.8/53.3/98.8 us
tess_hkes_evolve_to(1): 284.0 us
period 1 first signature offset 0 (bottom-tree rebuild): 12.86 s
boundary steady 01 offset 01:      51.7 us
boundary steady 02 offset 02:      46.8 us
boundary steady 03 offset 03:      41.7 us
boundary steady 04 offset 04:      41.4 us
boundary steady 05 offset 05:      41.1 us
boundary steady 06 offset 06:      41.7 us
boundary steady 07 offset 07:      41.4 us
boundary steady 08 offset 08:      49.2 us
period 1 steady summary: 8 calls, offsets 1..8; min/median/mean/max = 41.1/41.7/44.4/51.7 us
spent-slot refusal: offset 5 in period 1 -> TESS_ERR_REUSE
last signature (period 1 offset 8) verifies through the ABI
checkpoint: period 1 last_signed 8 (no tree in the checkpoint)
test steady_state_mainnet ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 26.30s
```

## What the run shows (Measured, this machine, this tree)

- **The figure #234 asked for**: after the period's first signature, each
  subsequent plain `tess_hkes_sign` call at mainnet parameters is
  **36.3/50.8/53.3/98.8 us min/median/mean/max** over 128 calls (offsets
  1..128) — ~50 us median on this machine. This is the steady-state time PR
  #229's review left unmeasured.
- Period 0 first signature (129,600-leaf bottom-tree build): **13.43 s** —
  the same scope as the 15.8–16.0 s record (`ffi-alien.md`, #226/#229) and
  the 14.89 s of the #232 recorded run; different runs on different machine
  states, all Measured, none superseding the others.
- Period boundary: `tess_hkes_evolve_to(1)` took **284.0 us** — the
  chain-hash step that drops the cached tree; it is not the rebuild.
- Period 1 first signature (the rebuild): **12.86 s** — the same scope as
  the build above.
- Steady state re-established in period 1: **41.1/41.7/44.4/51.7 us** over 8
  calls — consistent with period 0's steady state (small sample; the
  128-call period-0 sample is the record).
- Sanity (untimed): the spent-slot refusal returned `TESS_ERR_REUSE`; the
  last signature verified through the ABI; the checkpoint decoded to
  period 1, last_signed 8 — period + offset only, no tree, as the code says.
- Cross-check: the #232 recorded run's 64 steady-state plain calls (the same
  cached-tree path) medianed 49.9 us; this run's 128-call median is 50.8 us.
  Two independent runs, same order — both Measured.

## ffi suite and C leg (same tree, immediately after, 08:17–08:18Z)

`cargo test --release` in `ffi/`: exit 0 (SUITE_RC=0), 16 passed, 0 failed.
Verbatim test-result lines:

```
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 13.32s
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 12.97s
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.83s
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.66s
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.45s
test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 26.60s
test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s
```

By binary: lib 0; `tests/abi.rs` 9; `tests/anchor_overhead.rs` 1;
`tests/concurrency.rs` 3; `tests/opcert_classical_key.rs` 1;
`tests/opcert_scheme_gate.rs` 1; `tests/steady_state.rs` 1 (the bench test
again — printed times not captured in this run, so they are not a second
timing record); doc-tests 0.

`./run-tests.sh` (C leg): exit 0 (CLEG_RC=0). Verbatim:

```
leader check: 221 of 4000 slots led at f = 1/20 with all the stake
C ABI test: 168 checks, 0 failures
ghc not found: Haskell test skipped
```

Haskell leg: **not run on alien** — ghc absent (same as the #226 record);
not installed for this packet.

## Limits

- One recorded run, one machine, one key, mainnet parameters, the offsets
  stated above. No repeat of the full run was checkpointed; the counts above
  are the record.
- The steady-state figure is for the cached-tree path of this implementation
  on this machine. A deployment also pays checkpoint persistence (write-ahead
  before releasing a signature) and any production anchor's work — those are
  not measured here (Gap for a production signer).
- The period-1 steady sample is 8 calls; the period-0 sample (128 calls) is
  the record.
- Research prototype, not audited, not for production; no node-integration
  claim.