# PROVE throughput of the Telescope short-vote Leios certificate at Leios committee scales (issue #528, workstream 2 of board #514)

Research record for issue #528. Every Measured number below was produced by
`examples/leios_cert_prove` on alien in this session; the raw output of all
eight invocations is embedded verbatim at the end. #515 measured certificate
sizes, #524 measured verify — this file supplies the prove-side latency.
Research/test only: no fees, no real funds, no mainnet.

## Recorded commit, tree, and environment

- Repo commit: `3650389` (branch `hermes/leios-cert-prove-528`, off
  origin/main `c95d82a`) — the exact tree the alien clone checked out and
  ran. `examples/leios_certs.rs` and `bench/results/leios-cert-verify-batch.md`
  were already merged on main when this session started (#522 and #526 merged
  2026-12-19T13:57Z), so the branch was rebased onto main before any run; the
  initial pre-run checkpoint naming `55398f9` was superseded by the rebase
  checkpoint on the issue.
- Date of runs: 2026-12-19T15:26:14Z – 15:38:39Z, Hermes seat.
- Alien: Windows 11 host with Ubuntu 24.04 in WSL2 (distro `octanode`), clone
  `/root/tesseract-57` at the commit above; restored to as-found after the
  runs.
- CPU: 11th Gen Intel Core i9-11900KF @ 3.50GHz; WSL reports 6 visible CPUs.
- RAM: 31 GiB total, 30 GiB free at run time.
- Kernel: `6.18.58.1-microsoft-standard-WSL2`. Toolchain: `rustc 1.100.1
  (20ddd0171 2026-11-25)`, `cargo 1.100.1 (3acc79c0c 2026-11-05)`.
- Host load at run start: loadavg 0.02 / 0.05 / 0.07 — idle shared host; the
  process was not CPU-pinned.
- GPUs: the bench is **CPU-only** — the crate carries no GPU-assisted
  vote-verification or prove path. The resident Hermes model stayed fully
  GPU-resident and untouched across the whole run: `nvidia-smi` before the
  run GPU0 19,490 MiB used / 4,837 MiB free, GPU1 18,295 MiB used / 6,032 MiB
  free (of 24,576 MiB each); after the run GPU0 19,489 MiB / 4,838 MiB,
  GPU1 18,295 MiB / 6,032 MiB. No unload, no CPU expert-offload override.
- All timings are `std::time::Instant` (monotonic), single-threaded
  sequential loop; the example spawns no threads.

## What is measured

One invocation of `examples/leios_cert_prove <N_c>` per run, 2 invocations
per scale (packet floor: >= 2 runs per scale), 5 distinct certificates per
invocation — 10 proves per scale, 40 proves in total. Quorum mapping
identical to #515/#524: quorum = 3/4 head-count proxy for tau = 0.75, exact-
quorum configuration `n_f = quorum - 1`, `n_p = N_c`; security targets
2^-128 soundness / 2^-40 honest failure / 2^16 attempts cap; hash KES
1,024 rounds/period x 64 periods.

Per scale the harness derives one period-0 anchor per seat (the first
bottom-tree build each — setup, not timed), registers them, then for each
round 0..5 casts the full committee's votes (setup, not timed), converts
them to short votes, and times **only** the `prove_telescope` call. Every
produced certificate is then verified with `verify_telescope_short` — the
#524 verify path — and asserted true. Round 0 is the exact #515
configuration (target `[7u8; 32]`); rounds 1..5 put the round index in
block byte 31. All rounds sit inside KES period 0, so one anchor
registration covers every certificate.

**Distinct rounds are essential.** `prove_telescope` is deterministic for a
given (round, block, vote set): it scans starts in order until a chain
passes. Re-proving the same certificate would only re-measure one start —
and indeed the two invocations at each scale reproduced identical start
values and sizes (see the verbatim output). Prove time is therefore a
function of the first successful start, not of committee size alone.

**No aggregated/shortcut prove path.** `prove_telescope` is the crate's
sequential start-scan; this harness invents no faster construction. A
parallel or aggregated prover is a Gap, not something measured here.

## Cross-checks (Measured)

- Round-0 certificate size and distinct-vote count were **asserted** in the
  harness against the #515 Measured table at all four scales and matched in
  all 8 invocations: 208 seats 117,518 B / 161 distinct; 500 seats
  171,976 B / 236; 900 seats 196,662 B / 270; 1,500 seats 209,732 B / 288.
- All 40 produced certificates verified true with `verify_telescope_short`;
  no mismatch was observed or smoothed over.
- Non-round-0 certificates are slightly larger (up to +5,000 B at 900 seats,
  +3,630 B at 1,500 seats) because the first successful start differs per
  block; round 0 is the #515 configuration and is the only one asserted.

## Results (Measured, alien, this session)

Pooled median of the 10 proves per scale (5 per invocation x 2 invocations);
min/max are over the same 10. Per-invocation medians: 208: 16.879 / 20.919 ms;
500: 24.346 / 23.871 ms; 900: 67.542 / 65.312 ms; 1,500: 22.456 / 18.907 ms.

| N_c | quorum | n_f | prove median (10) | prove min | prove max | vs Cited L_vote = 4 s budget |
|---|---|---|---|---|---|---|
| 208 | 156 | 155 | 18.599 ms | 15.600 | 39.100 | 102x headroom (max 39.1 ms vs 4,000 ms) |
| 500 | 375 | 374 | 24.108 ms | 14.062 | 72.536 | 55x headroom (max 72.5 ms vs 4,000 ms) |
| 900 | 675 | 674 | 66.427 ms | 10.719 | 114.575 | 35x headroom (max 114.6 ms vs 4,000 ms) |
| 1500 | 1125 | 1124 | 20.395 ms | 14.744 | 41.639 | 96x headroom (max 41.6 ms vs 4,000 ms) |
Comparison with the neighbouring measurements (Measured, same tree lineage):
#515's single-shot short-vote prove figures were 14.62 ms (208), 28.83 ms
(500), 102.97 ms (900), 18.00 ms (1,500) — each one start, one run; the
medians here sit inside the observed ranges, and the 900-seat median is
lower than #515's single draw because #515 happened to draw start 3022
(112.6–114.6 ms in both invocations here, the max of the 900-seat set).
#524's single-certificate verify medians were 8.643 ms (208) to ~15 ms
(1,500) class; the prove medians here are the same order as verify, not
orders of magnitude above it.

## Findings

1. **Prove fits the vote window with large headroom (Measured vs Cited).**
   The worst prove observed in 40 attempts was 114.575 ms (900 seats) —
   35x inside the Cited L_vote = 4 s example budget (CIP-164); the slowest
   scale median (900 seats, 66.427 ms) is 60x inside it. A prover that
   cannot build the certificate inside the vote window is not the failure
   mode at these scales; certificate size on the wire remains the binding
   constraint (#515).
2. **Prove time is start-driven, not scale-driven (Measured).** Medians are
   non-monotonic in N_c (66.427 ms at 900 seats vs 20.395 ms at 1,500):
   the 900-seat round-0 start (3022) costs ~113 ms while the 1,500-seat
   round-0 start (276) costs ~19–22 ms. Any latency claim quoted per scale
   without its start distribution is misleading; the range, not just the
   median, is part of the record.
3. **Prove is the same order as verify (Measured).** Short-vote prove
   medians (18.6–66.4 ms) sit alongside #524's verify medians (~9–15 ms
   single-cert) and #515's verify figures — proving a Telescope
   short-vote certificate is not the expensive side of the pair at Leios
   scales.
4. **Setup dominates wall time (Measured, not the packet's question).**
   Deriving period-0 anchors (first bottom-tree build each) took 23.2 s
(208 seats) to 168.3 s (1,500 seats) per invocation; the 40 proves
   together took under 2 s. Anchor derivation is a one-time per-period,
   per-seat cost, amortised over the period's certificates — but it is
   real prover-side work that a deployment must budget separately from
   per-certificate prove time. This record does not fold it into prove
   time, and does not claim a per-certificate end-to-end figure.

## Limits and Gaps

- **Single host, single-threaded (Gap).** Medians over 10 proves on one
  shared host; no parallel prover exists in the crate to measure, and none
  was invented. CPU pinning and multi-host replication were not run.
- **Head-count proxy vs stake-weighted quorum (Gap, inherited).** Same
  limitation as #515/#524: seats are counted, not stake-weighted.
- **Full participation (Gap, inherited).** Every certificate is proven
  from the full committee's votes at exact quorum; partial-participation
  and adversarial-seat effects on start search are not measured.
- **Start distribution (Gap).** 5 distinct blocks per invocation is enough
  to show start-driven variance, not enough to characterise the full
  distribution over blocks at each scale; the max over 10 draws is a lower
  bound on the worst case, not a bound.
- **BLS side is Cited only (Gap).** No BLS prover exists in this crate;
  no BLS prove figure was re-run or verified here.
- **KES round semantics vs Leios slots (Gap).** Inherited from #515.

## Reproduce

```
git checkout 3650389   # hermes/leios-cert-prove-528
cargo build --release --example leios_cert_prove
./target/release/examples/leios_cert_prove 208   # and 500, 900, 1500; twice each
```

On alien (`/root/tesseract-57`, WSL2 `octanode`), two invocations per
scale, output tee'd to one log; the alien clone was restored to as-found
afterwards.

## Verbatim run output (all 8 invocations)

```
HEAD: 3650389 bench: Telescope short-vote certificate PROVE harness (issue #528)
state: 2026-12-19T15:26:02Z nproc=6 loadavg=0.02 0.05 0.07 1/354 803162
rustc 1.100.1 (20ddd0171 2026-11-25)
cargo 1.100.1 (3acc79c0c 2026-11-05)
0, 19490 MiB, 4837 MiB, 24576 MiB
1, 18295 MiB, 6032 MiB, 24576 MiB
   Compiling tesseract v0.1.0 (/root/tesseract-57)
    Finished `release` profile [optimized] target(s) in 9.17s
BUILD_RC=0
=== RUN scale=208 run=1 at 2026-12-19T15:26:14Z ===
leios_cert_prove: committee N_c = 208, quorum = 156 (tau = 0.75 head-count proxy), n_p = 208, n_f = 155
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 208 seats: 1.503970611s
setup: derive 208 period-0 anchors (first bottom-tree build each): 23.185530872s
setup: register 208 period-0 anchors: 12.07787ms
setup: telescope params u=314 starts=18516
round 0: cast 208 votes on target block[0] (setup, not timed): 11.372912ms
round 0: prove=15.60049ms size=117518 B distinct votes=161 start=146 verify=true (8.912878ms)
cross-check: round-0 size=117518 B, distinct=161 — matches #515 Measured table at N_c=208
round 1: cast 208 votes on target block[1] (setup, not timed): 11.168505ms
round 1: prove=38.542229ms size=121148 B distinct votes=166 start=456 verify=true (9.101056ms)
round 2: cast 208 votes on target block[2] (setup, not timed): 11.714054ms
round 2: prove=16.610322ms size=117518 B distinct votes=161 start=463 verify=true (8.970345ms)
round 3: cast 208 votes on target block[3] (setup, not timed): 11.434429ms
round 3: prove=20.064713ms size=122600 B distinct votes=168 start=743 verify=true (8.929587ms)
round 4: cast 208 votes on target block[4] (setup, not timed): 11.569044ms
round 4: prove=16.878823ms size=122600 B distinct votes=168 start=152 verify=true (9.289563ms)
prove median of 5: 16.878823ms (min 15.60049ms, max 38.542229ms)
done: N_c = 208 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
RUN_RC=0
=== RUN scale=208 run=2 at 2026-12-19T15:26:39Z ===
leios_cert_prove: committee N_c = 208, quorum = 156 (tau = 0.75 head-count proxy), n_p = 208, n_f = 155
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 208 seats: 1.548706979s
setup: derive 208 period-0 anchors (first bottom-tree build each): 22.727088976s
setup: register 208 period-0 anchors: 12.29266ms
setup: telescope params u=314 starts=18516
round 0: cast 208 votes on target block[0] (setup, not timed): 11.476039ms
round 0: prove=15.934615ms size=117518 B distinct votes=161 start=146 verify=true (9.15166ms)
cross-check: round-0 size=117518 B, distinct=161 — matches #515 Measured table at N_c=208
round 1: cast 208 votes on target block[1] (setup, not timed): 11.507275ms
round 1: prove=39.099803ms size=121148 B distinct votes=166 start=456 verify=true (9.460073ms)
round 2: cast 208 votes on target block[2] (setup, not timed): 12.436931ms
round 2: prove=33.277639ms size=117518 B distinct votes=161 start=463 verify=true (11.976409ms)
round 3: cast 208 votes on target block[3] (setup, not timed): 11.315708ms
round 3: prove=20.918525ms size=122600 B distinct votes=168 start=743 verify=true (9.189107ms)
round 4: cast 208 votes on target block[4] (setup, not timed): 11.765077ms
round 4: prove=17.133305ms size=122600 B distinct votes=168 start=152 verify=true (9.372104ms)
prove median of 5: 20.918525ms (min 15.934615ms, max 39.099803ms)
done: N_c = 208 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
RUN_RC=0
=== RUN scale=500 run=1 at 2026-12-19T15:27:04Z ===
leios_cert_prove: committee N_c = 500, quorum = 375 (tau = 0.75 head-count proxy), n_p = 500, n_f = 374
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 500 seats: 3.694320339s
setup: derive 500 period-0 anchors (first bottom-tree build each): 55.212082199s
setup: register 500 period-0 anchors: 25.708569ms
setup: telescope params u=318 starts=18583
round 0: cast 500 votes on target block[0] (setup, not timed): 27.33949ms
round 0: prove=29.805594ms size=171976 B distinct votes=236 start=957 verify=true (12.478291ms)
cross-check: round-0 size=171976 B, distinct=236 — matches #515 Measured table at N_c=500
round 1: cast 500 votes on target block[1] (setup, not timed): 27.513994ms
round 1: prove=16.526554ms size=174154 B distinct votes=239 start=493 verify=true (12.877263ms)
round 2: cast 500 votes on target block[2] (setup, not timed): 27.818525ms
round 2: prove=14.6209ms size=169798 B distinct votes=233 start=488 verify=true (12.644813ms)
round 3: cast 500 votes on target block[3] (setup, not timed): 26.905113ms
round 3: prove=24.345821ms size=172702 B distinct votes=237 start=629 verify=true (13.386777ms)
round 4: cast 500 votes on target block[4] (setup, not timed): 27.306481ms
round 4: prove=72.536012ms size=178510 B distinct votes=245 start=1521 verify=true (13.732996ms)
prove median of 5: 24.345821ms (min 14.6209ms, max 72.536012ms)
done: N_c = 500 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
RUN_RC=0
=== RUN scale=500 run=2 at 2026-12-19T15:28:03Z ===
leios_cert_prove: committee N_c = 500, quorum = 375 (tau = 0.75 head-count proxy), n_p = 500, n_f = 374
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 500 seats: 3.661494068s
setup: derive 500 period-0 anchors (first bottom-tree build each): 55.067106154s
setup: register 500 period-0 anchors: 26.581846ms
setup: telescope params u=318 starts=18583
round 0: cast 500 votes on target block[0] (setup, not timed): 27.422324ms
round 0: prove=30.569943ms size=171976 B distinct votes=236 start=957 verify=true (12.76785ms)
cross-check: round-0 size=171976 B, distinct=236 — matches #515 Measured table at N_c=500
round 1: cast 500 votes on target block[1] (setup, not timed): 27.559669ms
round 1: prove=16.154377ms size=174154 B distinct votes=239 start=493 verify=true (12.683937ms)
round 2: cast 500 votes on target block[2] (setup, not timed): 27.549172ms
round 2: prove=14.061771ms size=169798 B distinct votes=233 start=488 verify=true (12.56601ms)
round 3: cast 500 votes on target block[3] (setup, not timed): 26.844722ms
round 3: prove=23.871069ms size=172702 B distinct votes=237 start=629 verify=true (13.153384ms)
round 4: cast 500 votes on target block[4] (setup, not timed): 30.429325ms
round 4: prove=71.238241ms size=178510 B distinct votes=245 start=1521 verify=true (13.429808ms)
prove median of 5: 23.871069ms (min 14.061771ms, max 71.238241ms)
done: N_c = 500 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
RUN_RC=0
=== RUN scale=900 run=1 at 2026-12-19T15:29:02Z ===
leios_cert_prove: committee N_c = 900, quorum = 675 (tau = 0.75 head-count proxy), n_p = 900, n_f = 674
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 900 seats: 6.661982884s
setup: derive 900 period-0 anchors (first bottom-tree build each): 100.813489931s
setup: register 900 period-0 anchors: 49.762413ms
setup: telescope params u=319 starts=28279
round 0: cast 900 votes on target block[0] (setup, not timed): 50.719999ms
round 0: prove=114.575412ms size=196662 B distinct votes=270 start=3022 verify=true (22.428176ms)
cross-check: round-0 size=196662 B, distinct=270 — matches #515 Measured table at N_c=900
round 1: cast 900 votes on target block[1] (setup, not timed): 58.170698ms
round 1: prove=10.718745ms size=195936 B distinct votes=269 start=584 verify=true (18.650889ms)
round 2: cast 900 votes on target block[2] (setup, not timed): 51.306571ms
round 2: prove=52.807959ms size=201018 B distinct votes=276 start=1137 verify=true (15.747075ms)
round 3: cast 900 votes on target block[3] (setup, not timed): 51.034032ms
round 3: prove=67.542181ms size=201744 B distinct votes=277 start=629 verify=true (15.395933ms)
round 4: cast 900 votes on target block[4] (setup, not timed): 50.624742ms
round 4: prove=72.814081ms size=195210 B distinct votes=268 start=1520 verify=true (14.702651ms)
prove median of 5: 67.542181ms (min 10.718745ms, max 114.575412ms)
done: N_c = 900 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
RUN_RC=0
=== RUN scale=900 run=2 at 2026-12-19T15:30:51Z ===
leios_cert_prove: committee N_c = 900, quorum = 675 (tau = 0.75 head-count proxy), n_p = 900, n_f = 674
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 900 seats: 6.690759238s
setup: derive 900 period-0 anchors (first bottom-tree build each): 100.832302958s
setup: register 900 period-0 anchors: 49.216448ms
setup: telescope params u=319 starts=28279
round 0: cast 900 votes on target block[0] (setup, not timed): 49.666095ms
round 0: prove=112.603219ms size=196662 B distinct votes=270 start=3022 verify=true (14.877278ms)
cross-check: round-0 size=196662 B, distinct=270 — matches #515 Measured table at N_c=900
round 1: cast 900 votes on target block[1] (setup, not timed): 49.655703ms
round 1: prove=10.737858ms size=195936 B distinct votes=269 start=584 verify=true (14.328365ms)
round 2: cast 900 votes on target block[2] (setup, not timed): 51.468036ms
round 2: prove=52.014219ms size=201018 B distinct votes=276 start=1137 verify=true (15.164987ms)
round 3: cast 900 votes on target block[3] (setup, not timed): 50.747068ms
round 3: prove=65.311729ms size=201744 B distinct votes=277 start=629 verify=true (15.464942ms)
round 4: cast 900 votes on target block[4] (setup, not timed): 50.442471ms
round 4: prove=73.370129ms size=195210 B distinct votes=268 start=1520 verify=true (14.575254ms)
prove median of 5: 65.311729ms (min 10.737858ms, max 112.603219ms)
done: N_c = 900 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
RUN_RC=0
=== RUN scale=1500 run=1 at 2026-12-19T15:32:39Z ===
leios_cert_prove: committee N_c = 1500, quorum = 1125 (tau = 0.75 head-count proxy), n_p = 1500, n_f = 1124
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 1500 seats: 10.921070792s
setup: derive 1500 period-0 anchors (first bottom-tree build each): 168.254064521s
setup: register 1500 period-0 anchors: 88.23216ms
setup: telescope params u=320 starts=18617
round 0: cast 1500 votes on target block[0] (setup, not timed): 86.555326ms
round 0: prove=19.369702ms size=209732 B distinct votes=288 start=276 verify=true (16.35616ms)
cross-check: round-0 size=209732 B, distinct=288 — matches #515 Measured table at N_c=1500
round 1: cast 1500 votes on target block[1] (setup, not timed): 85.075568ms
round 1: prove=19.681722ms size=209732 B distinct votes=288 start=561 verify=true (16.094128ms)
round 2: cast 1500 votes on target block[2] (setup, not timed): 104.767508ms
round 2: prove=41.639311ms size=210458 B distinct votes=289 start=482 verify=true (16.344136ms)
round 3: cast 1500 votes on target block[3] (setup, not timed): 84.482304ms
round 3: prove=22.455549ms size=213362 B distinct votes=293 start=171 verify=true (16.236179ms)
round 4: cast 1500 votes on target block[4] (setup, not timed): 85.309299ms
round 4: prove=33.204663ms size=211910 B distinct votes=291 start=537 verify=true (20.789294ms)
prove median of 5: 22.455549ms (min 19.369702ms, max 41.639311ms)
done: N_c = 1500 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
RUN_RC=0
=== RUN scale=1500 run=2 at 2026-12-19T15:35:39Z ===
leios_cert_prove: committee N_c = 1500, quorum = 1125 (tau = 0.75 head-count proxy), n_p = 1500, n_f = 1124
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct minimal short-vote certificates (rounds 0..5, one block per round, all inside KES period 0); prove_telescope timed alone; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 1500 seats: 11.323751696s
setup: derive 1500 period-0 anchors (first bottom-tree build each): 168.548974687s
setup: register 1500 period-0 anchors: 86.524748ms
setup: telescope params u=320 starts=18617
round 0: cast 1500 votes on target block[0] (setup, not timed): 81.235073ms
round 0: prove=18.907447ms size=209732 B distinct votes=288 start=276 verify=true (15.822975ms)
cross-check: round-0 size=209732 B, distinct=288 — matches #515 Measured table at N_c=1500
round 1: cast 1500 votes on target block[1] (setup, not timed): 81.243559ms
round 1: prove=18.246272ms size=209732 B distinct votes=288 start=561 verify=true (15.378635ms)
round 2: cast 1500 votes on target block[2] (setup, not timed): 81.924288ms
round 2: prove=21.108786ms size=210458 B distinct votes=289 start=482 verify=true (15.987342ms)
round 3: cast 1500 votes on target block[3] (setup, not timed): 81.777386ms
round 3: prove=21.198478ms size=213362 B distinct votes=293 start=171 verify=true (15.660249ms)
round 4: cast 1500 votes on target block[4] (setup, not timed): 82.304013ms
round 4: prove=14.744193ms size=211910 B distinct votes=291 start=537 verify=true (15.686546ms)
prove median of 5: 18.907447ms (min 14.744193ms, max 21.198478ms)
done: N_c = 1500 — every prove above measured on this machine, single-threaded; all 5 certificates verified true
RUN_RC=0
ALL_DONE at 2026-12-19T15:38:39Z
0, 19489 MiB, 4838 MiB, 24576 MiB
1, 18295 MiB, 6032 MiB, 24576 MiB

```
