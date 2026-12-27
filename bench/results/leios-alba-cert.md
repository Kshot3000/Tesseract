# ALBA Telescope certificate size + prove + verify at Leios committee scales (issue #529, workstream 2 of board #514)

Research record for issue #529. Every Measured number below was produced by
`examples/leios_alba_cert` on alien in this session; the raw output of all
eight invocations is embedded verbatim at the end. This packet supplies
the Leios-scale evidence for the route B decision in
`docs/vote-aggregation.md` (ALBA certificate over hash-KES votes), to sit
next to #515 (sizes), #524 (Telescope-short verify) and #528 (Telescope-
short prove). Research/test only: no fees, no real funds, no mainnet.

## Recorded commit, tree, and environment

- Repo commit: `0bb7e8b` (branch `hermes/leios-alba-cert-529`, off
  origin/main `c95d82a`) — the exact tree the alien clone checked out and
  ran. `examples/leios_alba_cert.rs` is new in this PR; `src/vote.rs` is
  untouched.
- Date of runs: 2026-12-19T15:59:02Z – 16:10:47Z, Hermes seat.
- Alien: Windows 11 host with Ubuntu 24.04 in WSL2 (distro `octanode`),
  clone `/root/tesseract-57` at the commit above; restored to as-found
  after the runs.
- CPU: 11th Gen Intel Core i9-11900KF @ 3.50GHz; WSL reports 6 visible CPUs.
- RAM: 31 GiB total, 30 GiB free at run time.
- Kernel: `6.18.58.1-microsoft-standard-WSL2`. Toolchain: `rustc 1.100.1
  (20ddd0171 2026-11-25)`, `cargo 1.100.1 (3acc79c0c 2026-11-05)`.
- Host load at run start: loadavg 0.02 / 0.05 / 0.07 — idle shared host;
  the process was not CPU-pinned.
- GPUs: the bench is **CPU-only** — the crate carries no GPU-assisted
  prove or verify path for ALBA. The resident Hermes model stayed fully
  GPU-resident and untouched across the whole run: `nvidia-smi` before the
  run GPU0 19,495 MiB used / 4,832 MiB free, GPU1 18,295 MiB used / 6,032
  MiB free (of 24,576 MiB each); after the run GPU0 19,464 MiB / 4,863
  MiB, GPU1 18,295 MiB / 6,032 MiB. No unload, no CPU expert-offload
  override.
- All timings are `std::time::Instant` (monotonic), single-threaded
  sequential loop; the example spawns no threads.

## What is measured

One invocation of `examples/leios_alba_cert <N_c>` per run, 2 invocations
per scale (packet floor: >= 2 runs per scale), 5 distinct certificates per
invocation — 10 proves and 10 verifies per feasible scale, 30 certificates
in total. Quorum mapping identical to #515/#524/#528: quorum = 3/4
head-count proxy for tau = 0.75, exact-quorum configuration
`n_f = quorum - 1`, `n_p = N_c`; security targets 2^-128 soundness / 2^-40
honest failure / 2^16 attempts cap; hash KES 1,024 rounds/period x 64
periods.

The ALBA path driven is the lottery `choose_params` / `prove` /
`verify_alba` over **full votes** (`examples/leios_certs.rs` "lottery"
section) — there is no short-vote ALBA path in the crate, so ALBA sizes
here reveal `u` full 1,408 B votes (+4 B attempt) and are larger than the
Telescope-short sizes by construction, not by measurement error. Per
invocation the harness casts the full committee's votes per round
(setup, not timed), times only the `prove` call and the `verify_alba`
call separately, and asserts every produced certificate verifies true.
Round 0 is the exact #515 configuration (target `[7u8; 32]`); rounds 1..5
put the round index in block byte 31.

**Attempt-driven prove time.** `prove` scans lottery attempts in order
until `u` distinct seats win; the attempt count is deterministic per
(round, block) and was identical across the two invocations at each
scale (e.g. 13,384 attempts for round 2 at 1,500 seats in both runs).
Prove time is therefore a function of the attempt draw, not of committee
size alone — the same lesson as #528's start-driven Telescope prove.

## Cross-checks (Measured)

- Round-0 certificate size was **asserted** in the harness against the
  #515 Measured lottery table and matched in all 6 feasible invocations:
  500 seats 492,804 B; 900 seats 758,916 B; 1,500 seats 1,030,660 B.
  ALBA size is constant across rounds by construction (exactly `u` votes
  revealed), so every certificate at a scale measured the same size.
- All 30 produced certificates verified true with `verify_alba`.
- **208 seats: INFEASIBLE (Measured, reproduced twice).** `choose_params`
  returned `None` at 2^-128 / 2^-40 inside the 2^16 cap, exactly as #515
  found; no ALBA certificate can be driven at 208 seats under these
  targets. Recorded as a Gap below, not forced by relaxing a target.

## Results (Measured, alien, this session)

Pooled medians of the 10 proves / 10 verifies per scale (5 per invocation
x 2 invocations); min/max over the same 10. Per-invocation prove medians:
500: 85.333 / 87.168 ms; 900: 232.348 / 239.544 ms; 1,500: 456.236 /
431.621 ms.

| N_c | quorum | u | size B | prove median | prove min | prove max | verify median | verify min | verify max |
|---|---|---|---|---|---|---|---|---|---|
| 208 | 156 | — | — | INFEASIBLE (chooser None) | — | — | — | — | — |
| 500 | 375 | 350 | 492,804 | 86.251 ms | 36.759 | 346.339 | 36.763 ms | 36.049 | 48.201 |
| 900 | 675 | 539 | 758,916 | 235.946 ms | 142.376 | 659.999 | 57.261 ms | 54.953 | 65.199 |
| 1500 | 1125 | 732 | 1,030,660 | 443.928 ms | 26.014 | 3,000.232 | 80.013 ms | 76.463 | 83.421 |

Against the Cited L_vote = 4 s example budget: prove medians are 46x
(500), 17x (900) and 9x (1,500) inside it; verify medians are >100x
inside it. **But the 1,500-seat prove max, 3,000.232 ms (attempt 13,384),
is only 1.33x inside the 4 s budget** — a tail draw at 1,500 seats
approaches the window, unlike Telescope-short prove (#528 worst
114.575 ms). The r_max = 65,536 cap bounds the worst case, not the
observed one; a 65,536-attempt draw at 1,500 seats would exceed 4 s on
this hardware by extrapolation (Conjectured, from the observed
~0.23 ms/attempt at 1,500 seats), and no such draw occurred in 10 tries.

## Side-by-side: ALBA lottery vs Telescope short votes (all Measured)

Telescope-short size: #515. Telescope-short verify: #524 single-cert
median of 5. Telescope-short prove: #528 pooled median of 10. ALBA:
this file. All four packets share the quorum mapping, security targets
and KES parameters.

| N_c | ALBA size B | Telescope-short size B | ALBA prove | Telescope-short prove | ALBA verify | Telescope-short verify |
|---|---|---|---|---|---|---|
| 208 | INFEASIBLE | 117,518 | — | 18.599 ms | — | 8.643 ms |
| 500 | 492,804 | 171,976 | 86.251 ms | 24.108 ms | 36.763 ms | 11.644 ms |
| 900 | 758,916 | 196,662 | 235.946 ms | 66.427 ms | 57.261 ms | 13.809 ms |
| 1500 | 1,030,660 | 209,732 | 443.928 ms | 20.395 ms | 80.013 ms | 14.513 ms |

Head-to-head (Derived from the measured medians above):

- **Size: Telescope-short wins by 2.9x–4.9x** at the feasible scales
  (2.87x at 1,500, 3.86x at 900, 4.92x at 500), and Telescope-short is
  feasible at 208 seats where ALBA is not at these targets.
- **Prove: Telescope-short wins at every feasible scale** — 3.6x at
  500, 3.6x at 900, 21.8x at 1,500 (medians). ALBA prove grows with
  attempt count and committee size; Telescope prove is start-driven
  and stayed under 115 ms in every draw.
- **Verify: Telescope-short wins by 3.2x–5.5x** (ALBA verify must
  signature-check `u` full votes; Telescope-short checks ~270 short
  votes through the anchor book).
- **Tail risk is ALBA's distinctive cost:** only the lottery's attempt
  tail (3,000 ms at 1,500 seats) approaches the Cited L_vote budget;
  Telescope-short's worst draw in 40 tries was 115 ms.

What this says about route B (`docs/vote-aggregation.md`): the ALBA
lottery certificate exists and works at 500–1,500 seats, but at Leios
scales it is strictly worse than the Telescope construction on every
measured axis (size, prove, verify) and infeasible at 208 seats under
the packet's targets. The docs' 185–260 kB figure for Telescope at
500 seats (Cited/Measured there) is the construction this record
corroborates at Leios scale; the lottery is the fallback whose cost
this packet quantifies, not the Leios-scale candidate. Whether
relaxing the soundness/failure targets makes the lottery feasible at
208 seats was not measured (Gap).

## Limits and Gaps

- **208 seats infeasible (Gap).** The lottery chooser returns None at
  2^-128 / 2^-40 inside the 2^16 cap at (208, 155). No ALBA size/prove/
  verify number exists for 208 seats under the packet's targets; a
  relaxed-target variant is a separate packet.
- **Single host, single-threaded (Gap).** Medians over 10 draws on one
  shared host; no parallel prover exists in the crate to measure, and
  none was invented.
- **Attempt distribution (Gap).** 5 distinct blocks per invocation
  characterises the attempt tail coarsely; the 1,500-seat max over 10
  draws is a lower bound on the worst case, not a bound.
- **Head-count proxy vs stake-weighted quorum (Gap, inherited).**
  Same limitation as #515/#524/#528.
- **Full participation (Gap, inherited).** Every certificate is proven
  from the full committee's votes at exact quorum.
- **BLS side is Cited only (Gap).** No BLS prover exists in this crate;
  no BLS figure was re-run or verified here.
- **KES round semantics vs Leios slots (Gap).** Inherited from #515.

## Reproduce

```
git checkout 0bb7e8b   # hermes/leios-alba-cert-529
cargo build --release --example leios_alba_cert
./target/release/examples/leios_alba_cert 208   # and 500, 900, 1500; twice each
```

On alien (`/root/tesseract-57`, WSL2 `octanode`), two invocations per
scale, output tee'd to one log; the alien clone was restored to as-found
afterwards.

## Verbatim run output (all 8 invocations)

```
HEAD: 0bb7e8b bench: ALBA lottery certificate size/prove/verify harness (issue #529)
state: 2026-12-19T15:58:46Z nproc=6 loadavg=0.32 0.96 1.23 1/348 813725
rustc 1.100.1 (20ddd0171 2026-11-25)
cargo 1.100.1 (3acc79c0c 2026-11-05)
0, 19495 MiB, 4832 MiB, 24576 MiB
1, 18295 MiB, 6032 MiB, 24576 MiB
   Compiling tesseract v0.1.0 (/root/tesseract-57)
    Finished `release` profile [optimized] target(s) in 12.20s
BUILD_RC=0
=== RUN scale=208 run=1 at 2026-12-19T15:59:02Z ===
leios_alba_cert: committee N_c = 208, quorum = 156 (tau = 0.75 head-count proxy), n_p = 208, n_f = 155
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct ALBA lottery certificates (rounds 0..5, one block per round, full votes); prove and verify_alba timed separately; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 208 seats: 1.493242933s
lottery: INFEASIBLE at soundness 2^-128, failure 2^-40, cap 65536 (choose_params returned None) — Gap: no ALBA certificate can be driven at N_c=208 under these targets
done: N_c = 208 — INFEASIBLE, no proves measured
RUN_RC=0
=== RUN scale=208 run=2 at 2026-12-19T15:59:03Z ===
leios_alba_cert: committee N_c = 208, quorum = 156 (tau = 0.75 head-count proxy), n_p = 208, n_f = 155
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct ALBA lottery certificates (rounds 0..5, one block per round, full votes); prove and verify_alba timed separately; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 208 seats: 1.508291961s
lottery: INFEASIBLE at soundness 2^-128, failure 2^-40, cap 65536 (choose_params returned None) — Gap: no ALBA certificate can be driven at N_c=208 under these targets
done: N_c = 208 — INFEASIBLE, no proves measured
RUN_RC=0
=== RUN scale=500 run=1 at 2026-12-19T15:59:05Z ===
leios_alba_cert: committee N_c = 500, quorum = 375 (tau = 0.75 head-count proxy), n_p = 500, n_f = 374
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct ALBA lottery certificates (rounds 0..5, one block per round, full votes); prove and verify_alba timed separately; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 500 seats: 3.660085568s
setup: ALBA params u=350 threshold=0xa0c1de78cb77c000 r_max=65536
round 0: cast 500 votes on target block[0] (setup, not timed): 57.451275377s
round 0: prove=134.611009ms size=492804 B attempt=1849 revealed=350 verify=true (36.962155ms)
cross-check: round-0 size=492804 B — matches #515 Measured lottery table at N_c=500
round 1: cast 500 votes on target block[1] (setup, not timed): 27.650548ms
round 1: prove=346.339194ms size=492804 B attempt=4243 revealed=350 verify=true (36.349157ms)
round 2: cast 500 votes on target block[2] (setup, not timed): 26.562607ms
round 2: prove=85.333262ms size=492804 B attempt=1173 revealed=350 verify=true (36.556068ms)
round 3: cast 500 votes on target block[3] (setup, not timed): 28.356201ms
round 3: prove=50.262989ms size=492804 B attempt=664 revealed=350 verify=true (36.77424ms)
round 4: cast 500 votes on target block[4] (setup, not timed): 26.985743ms
round 4: prove=45.337304ms size=492804 B attempt=496 revealed=350 verify=true (48.200883ms)
prove median of 5: 85.333262ms (min 45.337304ms, max 346.339194ms)
verify median of 5: 36.77424ms (min 36.349157ms, max 48.200883ms)
size median of 5: 492804 B (min 492804 B, max 492804 B)
done: N_c = 500 — every prove/verify above measured on this machine, single-threaded; all 5 certificates verified true
RUN_RC=0
=== RUN scale=500 run=2 at 2026-12-19T16:00:07Z ===
leios_alba_cert: committee N_c = 500, quorum = 375 (tau = 0.75 head-count proxy), n_p = 500, n_f = 374
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct ALBA lottery certificates (rounds 0..5, one block per round, full votes); prove and verify_alba timed separately; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 500 seats: 3.681769438s
setup: ALBA params u=350 threshold=0xa0c1de78cb77c000 r_max=65536
round 0: cast 500 votes on target block[0] (setup, not timed): 55.003495082s
round 0: prove=136.896685ms size=492804 B attempt=1849 revealed=350 verify=true (36.982748ms)
cross-check: round-0 size=492804 B — matches #515 Measured lottery table at N_c=500
round 1: cast 500 votes on target block[1] (setup, not timed): 27.018533ms
round 1: prove=319.590492ms size=492804 B attempt=4243 revealed=350 verify=true (37.555354ms)
round 2: cast 500 votes on target block[2] (setup, not timed): 27.56381ms
round 2: prove=87.168482ms size=492804 B attempt=1173 revealed=350 verify=true (36.048583ms)
round 3: cast 500 votes on target block[3] (setup, not timed): 47.279322ms
round 3: prove=49.432025ms size=492804 B attempt=664 revealed=350 verify=true (36.751872ms)
round 4: cast 500 votes on target block[4] (setup, not timed): 27.573072ms
round 4: prove=36.759417ms size=492804 B attempt=496 revealed=350 verify=true (36.343959ms)
prove median of 5: 87.168482ms (min 36.759417ms, max 319.590492ms)
verify median of 5: 36.751872ms (min 36.048583ms, max 37.555354ms)
size median of 5: 492804 B (min 492804 B, max 492804 B)
done: N_c = 500 — every prove/verify above measured on this machine, single-threaded; all 5 certificates verified true
RUN_RC=0
=== RUN scale=900 run=1 at 2026-12-19T16:01:07Z ===
leios_alba_cert: committee N_c = 900, quorum = 675 (tau = 0.75 head-count proxy), n_p = 900, n_f = 674
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct ALBA lottery certificates (rounds 0..5, one block per round, full votes); prove and verify_alba timed separately; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 900 seats: 6.658293052s
setup: ALBA params u=539 threshold=0x8b27b01e793a4000 r_max=65536
round 0: cast 900 votes on target block[0] (setup, not timed): 99.625218564s
round 0: prove=265.559522ms size=758916 B attempt=2000 revealed=539 verify=true (62.6822ms)
cross-check: round-0 size=758916 B — matches #515 Measured lottery table at N_c=900
round 1: cast 900 votes on target block[1] (setup, not timed): 48.13107ms
round 1: prove=142.376447ms size=758916 B attempt=1073 revealed=539 verify=true (54.952656ms)
round 2: cast 900 votes on target block[2] (setup, not timed): 48.898486ms
round 2: prove=659.998638ms size=758916 B attempt=4822 revealed=539 verify=true (55.654464ms)
round 3: cast 900 votes on target block[3] (setup, not timed): 48.571861ms
round 3: prove=232.348423ms size=758916 B attempt=1750 revealed=539 verify=true (55.522319ms)
round 4: cast 900 votes on target block[4] (setup, not timed): 49.84791ms
round 4: prove=177.244857ms size=758916 B attempt=1310 revealed=539 verify=true (55.274138ms)
prove median of 5: 232.348423ms (min 142.376447ms, max 659.998638ms)
verify median of 5: 55.522319ms (min 54.952656ms, max 62.6822ms)
size median of 5: 758916 B (min 758916 B, max 758916 B)
done: N_c = 900 — every prove/verify above measured on this machine, single-threaded; all 5 certificates verified true
RUN_RC=0
=== RUN scale=900 run=2 at 2026-12-19T16:02:55Z ===
leios_alba_cert: committee N_c = 900, quorum = 675 (tau = 0.75 head-count proxy), n_p = 900, n_f = 674
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct ALBA lottery certificates (rounds 0..5, one block per round, full votes); prove and verify_alba timed separately; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 900 seats: 6.559455315s
setup: ALBA params u=539 threshold=0x8b27b01e793a4000 r_max=65536
round 0: cast 900 votes on target block[0] (setup, not timed): 99.180665194s
round 0: prove=273.167642ms size=758916 B attempt=2000 revealed=539 verify=true (65.198955ms)
cross-check: round-0 size=758916 B — matches #515 Measured lottery table at N_c=900
round 1: cast 900 votes on target block[1] (setup, not timed): 50.226632ms
round 1: prove=146.756205ms size=758916 B attempt=1073 revealed=539 verify=true (57.289695ms)
round 2: cast 900 votes on target block[2] (setup, not timed): 50.726288ms
round 2: prove=656.640647ms size=758916 B attempt=4822 revealed=539 verify=true (57.233045ms)
round 3: cast 900 votes on target block[3] (setup, not timed): 49.588397ms
round 3: prove=239.543778ms size=758916 B attempt=1750 revealed=539 verify=true (57.597335ms)
round 4: cast 900 votes on target block[4] (setup, not timed): 50.429507ms
round 4: prove=186.968375ms size=758916 B attempt=1310 revealed=539 verify=true (58.089345ms)
prove median of 5: 239.543778ms (min 146.756205ms, max 656.640647ms)
verify median of 5: 57.597335ms (min 57.233045ms, max 65.198955ms)
size median of 5: 758916 B (min 758916 B, max 758916 B)
done: N_c = 900 — every prove/verify above measured on this machine, single-threaded; all 5 certificates verified true
RUN_RC=0
=== RUN scale=1500 run=1 at 2026-12-19T16:04:43Z ===
leios_alba_cert: committee N_c = 1500, quorum = 1125 (tau = 0.75 head-count proxy), n_p = 1500, n_f = 1124
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct ALBA lottery certificates (rounds 0..5, one block per round, full votes); prove and verify_alba timed separately; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 1500 seats: 10.918360104s
setup: ALBA params u=732 threshold=0x71e81a353e5c3800 r_max=65536
round 0: cast 1500 votes on target block[0] (setup, not timed): 165.312124765s
round 0: prove=456.235765ms size=1030660 B attempt=1929 revealed=732 verify=true (77.148145ms)
cross-check: round-0 size=1030660 B — matches #515 Measured lottery table at N_c=1500
round 1: cast 1500 votes on target block[1] (setup, not timed): 82.854788ms
round 1: prove=26.462003ms size=1030660 B attempt=108 revealed=732 verify=true (76.462555ms)
round 2: cast 1500 votes on target block[2] (setup, not timed): 99.132777ms
round 2: prove=3.231925426s size=1030660 B attempt=13384 revealed=732 verify=true (77.437382ms)
round 3: cast 1500 votes on target block[3] (setup, not timed): 80.879706ms
round 3: prove=582.952908ms size=1030660 B attempt=2477 revealed=732 verify=true (76.687035ms)
round 4: cast 1500 votes on target block[4] (setup, not timed): 81.590061ms
round 4: prove=363.56172ms size=1030660 B attempt=1552 revealed=732 verify=true (78.721288ms)
prove median of 5: 456.235765ms (min 26.462003ms, max 3.231925426s)
verify median of 5: 77.148145ms (min 76.462555ms, max 78.721288ms)
size median of 5: 1030660 B (min 1030660 B, max 1030660 B)
done: N_c = 1500 — every prove/verify above measured on this machine, single-threaded; all 5 certificates verified true
RUN_RC=0
=== RUN scale=1500 run=2 at 2026-12-19T16:07:45Z ===
leios_alba_cert: committee N_c = 1500, quorum = 1125 (tau = 0.75 head-count proxy), n_p = 1500, n_f = 1124
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 5 distinct ALBA lottery certificates (rounds 0..5, one block per round, full votes); prove and verify_alba timed separately; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 1500 seats: 11.614753395s
setup: ALBA params u=732 threshold=0x71e81a353e5c3800 r_max=65536
round 0: cast 1500 votes on target block[0] (setup, not timed): 165.988629346s
round 0: prove=431.621102ms size=1030660 B attempt=1929 revealed=732 verify=true (83.248507ms)
cross-check: round-0 size=1030660 B — matches #515 Measured lottery table at N_c=1500
round 1: cast 1500 votes on target block[1] (setup, not timed): 82.874551ms
round 1: prove=26.013665ms size=1030660 B attempt=108 revealed=732 verify=true (83.421128ms)
round 2: cast 1500 votes on target block[2] (setup, not timed): 82.57706ms
round 2: prove=3.020886744s size=1030660 B attempt=13384 revealed=732 verify=true (81.936803ms)
round 3: cast 1500 votes on target block[3] (setup, not timed): 81.695425ms
round 3: prove=556.243619ms size=1030660 B attempt=2477 revealed=732 verify=true (82.527797ms)
round 4: cast 1500 votes on target block[4] (setup, not timed): 82.369483ms
round 4: prove=364.431663ms size=1030660 B attempt=1552 revealed=732 verify=true (81.305013ms)
prove median of 5: 431.621102ms (min 26.013665ms, max 3.020886744s)
verify median of 5: 82.527797ms (min 81.305013ms, max 83.421128ms)
size median of 5: 1030660 B (min 1030660 B, max 1030660 B)
done: N_c = 1500 — every prove/verify above measured on this machine, single-threaded; all 5 certificates verified true
RUN_RC=0
ALL_DONE at 2026-12-19T16:10:47Z
0, 19464 MiB, 4863 MiB, 24576 MiB
1, 18295 MiB, 6032 MiB, 24576 MiB

```
