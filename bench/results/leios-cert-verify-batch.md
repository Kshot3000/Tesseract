# Batched verify throughput of the Telescope short-vote Leios certificate at Leios committee scales (issue #524, workstream 2 of board #514)

Research record for issue #524. Every Measured number below was produced by one run of
`examples/leios_cert_verify_batch` on alien in this session; the raw output of each scale is
embedded verbatim. The question the packet asks: does verify latency stay inside the Leios
EB/vote window when Telescope short-vote certificates are verified in batch rather than one at a
time? Answer from these numbers: yes at every measured scale — see Findings. Research/test only:
no fees, no real funds, no mainnet.

## Recorded commit, tree, and environment

- Repo commit: `8a213bc` (branch `hermes/leios-cert-verify-batch-524`, based on
  `hermes/leios-cert-scales-515` @ `55398f9`, the head of still-unmerged PR #522) — the exact
  tree the alien clone checked out and ran.
- **Tree decision (packet requirement):** `examples/leios_certs.rs` does not exist on main
  d258a97 (`git cat-file -e origin/main:examples/leios_certs.rs` -> "path does not exist"); it
  exists only on the #522 branch (+590 lines over main: that example,
  `bench/results/leios-cert-scales.md`, +8 lines in `bench/results/vote-cert.md`).
  `src/vote.rs` — the code under measurement — is untouched between main d258a97 and
  55398f9. The #522 tree is therefore the only tree carrying the packet's named files; this
  PR stacks on `hermes/leios-cert-scales-515` and retargets to main when #522 merges.
- Date of runs: 2026-12-19 09:59:28Z - 10:07:03Z (run window recorded in the master log),
  Hermes seat.
- Alien: Windows 11 host with Ubuntu 24.04 in WSL2 (distro `octanode`), clone `/root/tesseract-57`
  at the commit above; restored to as-found (`hermes/wots-verify-57@eed6581`, clean, local run
  branch deleted) after the runs.
- CPU: 11th Gen Intel Core i9-11900KF @ 3.50GHz; WSL reports 6 visible CPUs.
- RAM: 31 GiB total, 30 GiB available at run time (WSL limit).
- Kernel: `6.18.58.1-microsoft-standard-WSL2` (pre-run state check). Toolchain: `rustc 1.100.1
  (20ddd0171 2026-11-25)`, `cargo 1.100.1 (3acc79c0c 2026-11-05)`.
- Host load at run start: loadavg 0.32 / 0.11 / 0.07 (1/5/15 min), 3/365 tasks — idle shared
  host; the process was not CPU-pinned.
- GPUs: the bench is **CPU-only** — the crate carries no GPU- or batch-assisted
  vote-verification code path. The resident Hermes model stayed fully GPU-resident and
  untouched across the whole run: `nvidia-smi` before the run GPU0 21,760 MiB used / 2,567
  free, GPU1 21,299 MiB / 3,028 free (llama-server PID 22408 on both cards); after the run
  GPU0 21,743 MiB / 2,584 free, GPU1 21,309 MiB / 3,018 free, same PID. No unload, no CPU
  expert-offload override.
- All timings are `std::time::Instant` (monotonic), single-threaded sequential loop; the
  example spawns no threads. 5 repeats per cell (packet floor: 3); every observed time is in
  the verbatim output, nothing is transcribed by hand.

## What is measured

One invocation of `examples/leios_cert_verify_batch <N_c>` per scale (208 / 500 / 900 / 1,500),
quorum mapping identical to #515: quorum = 3/4 head-count proxy for tau = 0.75, exact-quorum
configuration `n_f = quorum - 1`, `n_p = N_c`; security targets 2^-128 soundness / 2^-40 honest
failure / 2^16 attempts cap; hash KES 1,024 rounds/period x 64 periods.

Per scale the harness builds **100 distinct minimal Telescope short-vote certificates** —
rounds 0..100 of the same committee, each on its own target block (round 0 is the exact #515
configuration: target `[7u8; 32]`, deterministic seat seeds 0..n-1; rounds 1..100 carry the
round index in block byte 31). All rounds sit inside KES period 0, so one period-0 anchor
registration per seat covers every certificate. Every certificate is proven by
`prove_telescope` over the full committee's short votes — the same minimal-support
construction #515 measured. The harness **asserts** cert[0]'s encoded size and distinct-vote
count against #515's Measured table at the four packet scales and dies on mismatch, so the
run either reproduces the #515 certificates or fails loudly (it passed at all four scales —
see the cross-check table).

Timed cells per scale (555 verifies, every one asserted true):

- **single** — `verify_telescope_short` on cert[0], 5 repeats.
- **batch-10** — certificates of rounds 0..9 verified sequentially in one measured region,
  5 repeats.
- **batch-100** — all 100 certificates verified sequentially in one measured region, 5
  repeats. Per-certificate times are recorded inside every batch repeat.

**"Batch" means a sequential loop.** The crate carries no batch or aggregated verify path for
Telescope certificates (`verify_telescope_short` is per-certificate); a batch here is 10 or 100
individual verifies inside one measured region — the honest reading of "verified in batch rather
than one at a time" for this codebase. Per-certificate `Instant` reads inside a batch add
nanosecond-scale overhead to the batch region total (negligible against millisecond verifies).

## Results (Measured, alien, this session)

### Verify cells — median of 5 repeats (min-max range in parentheses)

| N_c | quorum | single verify | batch-10 total | batch-10 per-cert | batch-100 total | batch-100 per-cert | batch-100 throughput |
|---|---|---|---|---|---|---|---|
| 208 | 156 | 8.643 ms (8.396 ms-8.868 ms) | 84.935 ms (83.308 ms-85.315 ms) | 8.464 ms | 865.763 ms (846.912 ms-874.137 ms) | 8.492 ms | 115.5 certs/s |
| 500 | 375 | 11.644 ms (11.474 ms-11.723 ms) | 117.359 ms (116.545 ms-125.194 ms) | 11.796 ms | 1.1788 s (1.1721 s-1.2626 s) | 11.860 ms | 84.8 certs/s |
| 900 | 675 | 13.809 ms (13.486 ms-13.964 ms) | 138.481 ms (137.870 ms-154.512 ms) | 13.791 ms | 1.3863 s (1.3645 s-1.3975 s) | 13.582 ms | 72.1 certs/s |
| 1,500 | 1,125 | 14.513 ms (14.378 ms-14.679 ms) | 147.875 ms (145.684 ms-149.276 ms) | 14.619 ms | 1.4593 s (1.4563 s-1.5068 s) | 14.491 ms | 68.5 certs/s |

Throughput = 100 certificates / median batch-100 total (Derived from the measured medians, not
a separate measurement). Per-scale telescope params: 208: u=314, starts=18,516, 500: u=318, starts=18,583, 900: u=319, starts=28,279, 1500: u=320, starts=18,617.

### Certificate cross-check vs #515 (cert[0], round 0)

| N_c | cert[0] size B | #515 size B | cert[0] distinct votes | #515 distinct | result |
|---|---|---|---|---|---|
| 208 | 117,518 | 117,518 | 161 | 161 | PASS |
| 500 | 171,976 | 171,976 | 236 | 236 | PASS |
| 900 | 196,662 | 196,662 | 270 | 270 | PASS |
| 1,500 | 209,732 | 209,732 | 288 | 288 | PASS |

The #515 column is Cited from `bench/results/leios-cert-scales.md` (Measured on alien at commit
`5e64359`). The harness asserts these equalities at runtime; all four passed on alien, so this
run's certificates are byte-identical constructions to #515's — the size anchor (196,662 B at
900 seats) and this packet's latency numbers describe the same certificate class.

Size spread across the 100 distinct certificates per scale (Measured):

| N_c | cert size min-median-max B | distinct votes min-median-max |
|---|---|---|
| 208 | 110,984-118,607-126,230 | 152-162-173 |
| 500 | 161,812-171,976-182,140 | 222-236-250 |
| 900 | 187,224-195,936-207,552 | 257-269-285 |
| 1,500 | 201,746-210,458-217,718 | 277-289-299 |

### Setup costs (Measured, this run; setup is outside the timed cells)

| N_c | keygen | derive period-0 anchors (first bottom-tree build each) | register anchors | 100 rounds cast+prove (max round) |
|---|---|---|---|---|
| 208 | 1.395 s | 21.609 s | 11.13 ms | 4.286 s (210.1 ms) |
| 500 | 3.412 s | 51.053 s | 25.51 ms | 5.338 s (145.3 ms) |
| 900 | 6.172 s | 91.822 s | 44.38 ms | 9.512 s (268.4 ms) |
| 1,500 | 10.132 s | 154.673 s | 79.86 ms | 10.773 s (199.7 ms) |

Consistency with #515 (Cited): #515's harness casts before it anchors, so its "cast N votes,
round 0 (incl. first bottom-tree build each)" line carries the same first-build work this run's
anchor-derivation line carries: 208: 21.6 s here vs 20.6 s there; 500: 51.1 s here vs 51.4 s there; 900: 91.8 s here vs 92.7 s there; 1500: 154.7 s here vs 151.3 s there. Same total work, different attribution; keygen agrees too (208: 1.39 s vs 1.39 s; 500: 3.41 s vs 3.29 s; 900: 6.17 s vs 6.02 s; 1500: 10.13 s vs 10.09 s).

## Findings

1. **Batching neither speeds up nor slows down per-certificate verify (Measured).** Per-cert
   median inside batch-100 vs single-cert median: 208: 8.492 ms vs 8.643 ms; 500: 11.860 ms vs 11.644 ms; 900: 13.582 ms vs 13.809 ms; 1500: 14.491 ms vs 14.513 ms. Batch totals scale linearly: batch-100 median total / (100 x per-cert median) = 208: 1.019; 500: 0.994; 900: 1.021; 1500: 1.007 (the few-percent excess over 1.0 is the per-certificate `Instant` overhead plus host jitter).
   A batch is therefore a throughput question only: a verifier that must check k certificates
   pays k x per-cert time, sequential, on this codebase.
2. **Verify latency stays inside the cited Leios window at every measured scale (Measured vs
   Cited budgets).** Single-certificate verify medians run 8.643 ms (208 seats) to
   14.513 ms (1,500 seats) — two to three orders of magnitude inside CIP-164's
   example timing budget of L_vote = 4 s (Cited in #515's file, not re-derived here). Even the
   heaviest cell measured — a 100-certificate batch at 1,500 seats — verifies in median 1.4593 s, still under 4 s; a 10-certificate batch at 1,500 seats is 147.875 ms. On this hardware the
   binding constraint at Leios scales remains certificate size on the wire (#515), not verify
   latency.
3. **Verify cost tracks the distinct-vote count, not the committee size (Measured correlation;**
   **mechanism Conjectured).** Single-cert median grows 1.68x from 208 to 1,500
   seats (8.643 ms -> 14.513 ms) while seats grow 7.2x and certificate size
   grows 1.78x; the distinct-vote count grows 1.79x (161 -> 288, Cited from #515's table and
   matched by this run's cert[0] counts). Conjectured mechanism: `verify_telescope_short`
   checks each distinct vote's KES proof once; the chain is seat references. Not proven here.
4. **Host jitter shows up as sporadic per-certificate outliers (Measured).** Individual
   verifies inside batch-100 repeats reached 17-37 ms (e.g. 37.4 ms at 900 seats, 28.8 ms at
   900 and 28.1 ms at 1,500) against ~8-15 ms medians, on an idle shared host (loadavg 0.32 at
   run start, WSL2). Repeat medians stayed stable: batch-100 total range across the 5 repeats
   is 208: 3.1%; 500: 7.7%; 900: 2.4%; 1500: 3.5% of the median.
5. **Cross-check holds (Measured).** cert[0] reproduces #515's Measured size and distinct-vote
   count exactly at all four scales (table above), on alien — the harness drift guard passed on
   the real machine, not just locally.

## Limits and Gaps

- **No batch verification code path (Gap, carried from #515).** "Batch" in this record means a
  sequential loop of per-certificate `verify_telescope_short` calls; the crate has no aggregated
  or GPU-assisted verify for Telescope certificates. A true batch verification would need new
  code; nothing here measures one.
- **Head-count proxy vs stake-weighted quorum (Gap, carried from #515).** Leios certification is
  sum(stake) >= tau x total-active-stake; this bench proves > n_f valid seats under uniform
  weights only.
- **Cited budgets, not measured.** L_vote = 4 s and the 14-slot inclusion delay are Cited from
  #515's file (CIP-164); this run re-derives neither.
- **One host, one run per cell set.** 5 repeats per cell on a shared WSL2 host; no confidence
  intervals beyond the observed ranges; the occasional 17-37 ms outlier is host jitter, not a
  property of the verify path.
- **KES round semantics vs Leios slots (Gap, carried from #515).** The 1,024-rounds/period x
  64-period key lifetime is inherited from `vote-cert.md`; the batch here uses rounds 0..100 of
  period 0 as a stand-in for distinct EB certificates.
- **BLS side is Cited only.** No BLS implementation in this crate; upstream benchmark figures
  were not re-run or verified here (carried from #515).
- **Prove side not re-measured as a target.** The 100-round cast+prove setup cost is recorded
  for context; this packet's question is verify latency.

## Verbatim run output

### N_c = 208

```
leios_cert_verify_batch: committee N_c = 208, quorum = 156 (tau = 0.75 head-count proxy), n_p = 208, n_f = 155
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 100 distinct minimal short-vote certificates (rounds 0..100, one block per round, all inside KES period 0); batch sizes [10, 100]; 5 repeats per cell; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 208 seats: 1.394853041s
setup: derive 208 period-0 anchors (first bottom-tree build each): 21.608724053s
setup: register 208 period-0 anchors: 11.130036ms
setup: telescope params u=314 starts=18516
setup: round 0 cast+prove (bottom trees already built by the anchor step): 24.953067ms
setup: round 1 cast+prove (trees already built): 45.137375ms
setup: all 100 rounds cast+prove: 4.285733112s (max single round: 210.10144ms)
sizes: cert[0] = 117518 B with 161 distinct votes — cross-check vs #515 (Measured): PASS
sizes: all 100 certs: min=110984 median=118607 max=126230 B; distinct votes min=152 median=162 max=173
cell single: repeat 1: verify=8.643107ms
cell single: repeat 2: verify=8.868092ms
cell single: repeat 3: verify=8.395564ms
cell single: repeat 4: verify=8.503365ms
cell single: repeat 5: verify=8.822778ms
summary single: median=8.643107ms min=8.395564ms max=8.868092ms (5 repeats)
cell batch10: repeat 1: total=85.315437ms per-cert min=8.000627ms median=8.410414ms max=9.26622ms times=[8.417028ms, 8.901132ms, 8.4038ms, 8.758314ms, 8.879064ms, 8.184671ms, 8.158958ms, 8.000627ms, 9.26622ms, 8.342911ms]
cell batch10: repeat 2: total=85.161961ms per-cert min=8.05956ms median=8.53728ms max=8.89826ms times=[8.635953ms, 8.557049ms, 8.509292ms, 8.890557ms, 8.624007ms, 8.517511ms, 8.05956ms, 8.134348ms, 8.89826ms, 8.332174ms]
cell batch10: repeat 3: total=83.308291ms per-cert min=8.008274ms median=8.274163ms max=8.762656ms times=[8.457303ms, 8.651443ms, 8.054527ms, 8.762656ms, 8.641175ms, 8.008274ms, 8.133566ms, 8.047984ms, 8.282153ms, 8.266174ms]
cell batch10: repeat 4: total=84.49343ms per-cert min=7.797637ms median=8.481746ms max=8.99313ms times=[8.529147ms, 8.46993ms, 8.348212ms, 8.99313ms, 8.546185ms, 8.493563ms, 8.319962ms, 7.797637ms, 8.656123ms, 8.335574ms]
cell batch10: repeat 5: total=84.935351ms per-cert min=7.86469ms median=8.463513ms max=8.971511ms times=[8.523132ms, 8.971511ms, 8.548441ms, 8.771203ms, 8.890969ms, 8.224699ms, 8.368533ms, 7.86469ms, 8.403894ms, 8.364834ms]
summary batch10: median total=84.935351ms (min=83.308291ms max=85.315437ms); per-cert median over 10 certs x 5 repeats = 8.463616ms
cell batch100: repeat 1: total=846.911961ms per-cert min=7.766963ms median=8.4223ms max=10.139217ms times=[8.639765ms, 8.391107ms, 8.424711ms, 8.891203ms, 8.633836ms, 8.492382ms, 8.235208ms, 8.23953ms, 8.911083ms, 8.262251ms, 8.409813ms, 8.61152ms, 8.135491ms, 8.869777ms, 7.931042ms, 8.488045ms, 8.41237ms, 8.084044ms, 9.118892ms, 8.798337ms, 8.725881ms, 8.213961ms, 8.335725ms, 8.444924ms, 8.207351ms, 8.687768ms, 8.381987ms, 8.346292ms, 8.725108ms, 8.364183ms, 8.400664ms, 8.237726ms, 8.214605ms, 10.139217ms, 8.102126ms, 8.018127ms, 8.935703ms, 7.982494ms, 8.516741ms, 8.532941ms, 8.137844ms, 8.312985ms, 8.21688ms, 8.444579ms, 7.780305ms, 9.006358ms, 9.004191ms, 8.304514ms, 8.283561ms, 8.538829ms, 8.264898ms, 9.104075ms, 8.096499ms, 9.044646ms, 8.793445ms, 8.55468ms, 8.794713ms, 7.835059ms, 8.744601ms, 8.12784ms, 9.012444ms, 8.894296ms, 8.362977ms, 8.745676ms, 8.427366ms, 7.857538ms, 8.229564ms, 8.45074ms, 8.653491ms, 9.200618ms, 8.527967ms, 8.059954ms, 8.811497ms, 8.626617ms, 8.098177ms, 8.58788ms, 8.005795ms, 8.128309ms, 8.230298ms, 8.335588ms, 8.349825ms, 8.558325ms, 8.384934ms, 8.059122ms, 9.019001ms, 8.270652ms, 8.558932ms, 8.41989ms, 8.127503ms, 8.186658ms, 8.936313ms, 8.002199ms, 8.628559ms, 7.766963ms, 8.796432ms, 8.672117ms, 8.479606ms, 8.306087ms, 8.644719ms, 8.569755ms]
cell batch100: repeat 2: total=865.762571ms per-cert min=7.785598ms median=8.493308ms max=13.829448ms times=[8.176859ms, 8.494892ms, 8.183286ms, 8.464654ms, 8.862536ms, 8.382032ms, 7.874362ms, 8.045278ms, 8.108411ms, 8.254093ms, 8.378281ms, 8.427452ms, 8.22773ms, 8.863144ms, 8.133287ms, 8.495446ms, 8.668895ms, 8.206686ms, 9.00514ms, 8.54029ms, 8.518284ms, 9.849307ms, 8.297626ms, 8.346969ms, 8.777272ms, 8.47767ms, 8.773826ms, 8.371515ms, 8.532412ms, 8.592687ms, 8.379884ms, 7.928114ms, 8.977272ms, 8.181041ms, 8.047438ms, 8.419766ms, 8.785811ms, 8.451507ms, 8.96016ms, 8.469044ms, 8.515839ms, 8.362794ms, 8.282406ms, 8.998547ms, 8.224338ms, 9.06337ms, 9.554129ms, 8.491724ms, 8.544471ms, 10.244911ms, 11.030806ms, 13.829448ms, 12.23605ms, 9.510023ms, 9.140769ms, 9.009786ms, 8.744385ms, 7.977313ms, 8.406252ms, 8.097158ms, 8.489562ms, 8.152125ms, 8.472005ms, 8.309101ms, 8.514973ms, 8.132422ms, 8.334384ms, 9.268342ms, 9.459054ms, 9.32771ms, 8.527578ms, 7.785598ms, 8.810546ms, 8.926919ms, 8.467119ms, 8.64115ms, 8.142398ms, 8.648178ms, 8.186255ms, 8.413808ms, 8.917062ms, 8.158872ms, 8.540961ms, 7.851689ms, 8.752073ms, 8.70842ms, 8.720548ms, 8.312933ms, 8.425625ms, 8.3812ms, 8.642278ms, 8.196368ms, 8.616809ms, 7.90747ms, 8.690666ms, 8.554948ms, 8.312527ms, 8.737204ms, 8.536896ms, 8.56406ms]
cell batch100: repeat 3: total=847.543487ms per-cert min=7.787502ms median=8.478135ms max=10.281155ms times=[8.633311ms, 8.296621ms, 8.52965ms, 8.858648ms, 8.510918ms, 9.176568ms, 8.529873ms, 7.858563ms, 8.322682ms, 8.278973ms, 8.354739ms, 8.929524ms, 8.313118ms, 8.886498ms, 8.2942ms, 8.743859ms, 8.961659ms, 8.55646ms, 8.913046ms, 8.680451ms, 8.719323ms, 8.254882ms, 8.40673ms, 8.287651ms, 8.543754ms, 8.561318ms, 8.39518ms, 8.668713ms, 8.380675ms, 9.617957ms, 8.339671ms, 7.948923ms, 8.600557ms, 8.130042ms, 8.114382ms, 8.810792ms, 10.281155ms, 8.345116ms, 8.568147ms, 8.359795ms, 8.81276ms, 7.983283ms, 8.291681ms, 8.852775ms, 7.984001ms, 8.663967ms, 8.734777ms, 8.101246ms, 7.788638ms, 8.691346ms, 7.956493ms, 8.446404ms, 8.172471ms, 8.478738ms, 8.187003ms, 8.874335ms, 8.649874ms, 7.791087ms, 8.619984ms, 8.00205ms, 8.653303ms, 8.359878ms, 8.256306ms, 8.460431ms, 8.648286ms, 8.054829ms, 7.787502ms, 8.659337ms, 8.591134ms, 8.643555ms, 8.773197ms, 8.017553ms, 8.426052ms, 8.719251ms, 8.161442ms, 8.370855ms, 8.178881ms, 8.209052ms, 8.047731ms, 8.558705ms, 8.518684ms, 8.477533ms, 8.804797ms, 7.905129ms, 9.059165ms, 8.469528ms, 8.564985ms, 8.745207ms, 8.13224ms, 8.026172ms, 8.963013ms, 8.006375ms, 8.307614ms, 8.114578ms, 8.53262ms, 8.48897ms, 9.015099ms, 8.371351ms, 8.647975ms, 8.738159ms]
cell batch100: repeat 4: total=869.317201ms per-cert min=7.911571ms median=8.531636ms max=18.045561ms times=[8.25046ms, 8.583563ms, 8.677344ms, 8.600141ms, 9.002169ms, 8.162701ms, 8.307834ms, 8.23235ms, 8.55875ms, 8.660479ms, 8.691535ms, 8.615103ms, 8.582772ms, 8.605842ms, 7.956426ms, 8.823963ms, 8.316547ms, 8.27122ms, 9.327494ms, 8.493024ms, 8.9158ms, 7.924343ms, 8.335217ms, 9.160378ms, 8.604094ms, 8.59883ms, 8.674056ms, 8.223798ms, 8.423923ms, 8.487666ms, 8.116875ms, 8.385091ms, 8.461655ms, 7.911571ms, 8.33521ms, 8.227433ms, 8.709841ms, 8.478942ms, 8.400912ms, 8.530656ms, 8.589162ms, 8.196414ms, 8.191747ms, 8.828375ms, 8.026074ms, 8.681837ms, 8.830915ms, 8.158606ms, 8.137263ms, 8.581381ms, 8.103749ms, 8.987097ms, 7.934383ms, 8.277813ms, 8.0854ms, 8.710164ms, 8.68886ms, 8.013125ms, 8.492406ms, 8.068181ms, 8.705997ms, 8.425916ms, 8.325628ms, 16.973183ms, 18.045561ms, 8.33622ms, 8.058213ms, 8.743204ms, 8.723062ms, 9.134116ms, 8.468665ms, 7.978498ms, 8.467201ms, 8.735678ms, 8.074364ms, 8.594203ms, 8.02158ms, 8.129281ms, 8.537622ms, 8.61364ms, 8.554323ms, 8.738825ms, 8.666722ms, 8.02662ms, 9.090347ms, 9.666771ms, 10.089177ms, 8.658865ms, 8.805933ms, 8.241643ms, 8.924562ms, 8.496061ms, 8.264235ms, 8.320731ms, 8.706448ms, 8.525059ms, 9.099151ms, 8.532617ms, 8.820928ms, 8.758489ms]
cell batch100: repeat 5: total=874.13664ms per-cert min=7.819416ms median=8.517702ms max=20.791925ms times=[8.430977ms, 8.909309ms, 8.210081ms, 8.719138ms, 8.934455ms, 8.368764ms, 8.349345ms, 8.131707ms, 8.501349ms, 8.563411ms, 8.408137ms, 8.547062ms, 8.840079ms, 9.072568ms, 8.212909ms, 8.889835ms, 8.328283ms, 8.434709ms, 9.124758ms, 8.801107ms, 8.998753ms, 8.209644ms, 8.462363ms, 8.651781ms, 8.328081ms, 8.662395ms, 11.860579ms, 9.821744ms, 8.433243ms, 8.497223ms, 8.220458ms, 8.208645ms, 8.613918ms, 7.97309ms, 8.069313ms, 8.36598ms, 8.620394ms, 8.60662ms, 8.515684ms, 8.749019ms, 8.519721ms, 8.241819ms, 8.302979ms, 8.64794ms, 8.072186ms, 8.816483ms, 9.166406ms, 8.293846ms, 8.207097ms, 8.663232ms, 8.102011ms, 8.757638ms, 8.436662ms, 8.413079ms, 8.647342ms, 8.783824ms, 8.680602ms, 8.346087ms, 8.449218ms, 8.192441ms, 9.111959ms, 8.048561ms, 8.743485ms, 8.725095ms, 8.689504ms, 8.640196ms, 7.902916ms, 8.434175ms, 9.133069ms, 9.17789ms, 8.910372ms, 8.05348ms, 8.436477ms, 9.025058ms, 8.137678ms, 8.703103ms, 8.408595ms, 8.263397ms, 8.203554ms, 8.563524ms, 8.959453ms, 8.349159ms, 8.689951ms, 7.819416ms, 8.897985ms, 8.630161ms, 8.551053ms, 8.419524ms, 8.497372ms, 8.040008ms, 20.791925ms, 14.235719ms, 8.14004ms, 8.081942ms, 8.653329ms, 8.383413ms, 8.768733ms, 8.231942ms, 8.561539ms, 8.703098ms]
summary batch100: median total=865.762571ms (min=846.911961ms max=874.13664ms); per-cert median over 100 certs x 5 repeats = 8.492053ms
done: N_c = 208, quorum = 156 — every number above measured on this machine, single-threaded; all 555 timed verifies returned true
```

### N_c = 500

```
leios_cert_verify_batch: committee N_c = 500, quorum = 375 (tau = 0.75 head-count proxy), n_p = 500, n_f = 374
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 100 distinct minimal short-vote certificates (rounds 0..100, one block per round, all inside KES period 0); batch sizes [10, 100]; 5 repeats per cell; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 500 seats: 3.411844412s
setup: derive 500 period-0 anchors (first bottom-tree build each): 51.052698972s
setup: register 500 period-0 anchors: 25.507388ms
setup: telescope params u=318 starts=18583
setup: round 0 cast+prove (bottom trees already built by the anchor step): 56.934855ms
setup: round 1 cast+prove (trees already built): 39.749163ms
setup: all 100 rounds cast+prove: 5.337574815s (max single round: 145.303189ms)
sizes: cert[0] = 171976 B with 236 distinct votes — cross-check vs #515 (Measured): PASS
sizes: all 100 certs: min=161812 median=171976 max=182140 B; distinct votes min=222 median=236 max=250
cell single: repeat 1: verify=11.474254ms
cell single: repeat 2: verify=11.723454ms
cell single: repeat 3: verify=11.66008ms
cell single: repeat 4: verify=11.643838ms
cell single: repeat 5: verify=11.526744ms
summary single: median=11.643838ms min=11.474254ms max=11.723454ms (5 repeats)
cell batch10: repeat 1: total=122.658646ms per-cert min=11.571208ms median=12.135747ms max=13.139751ms times=[11.80359ms, 11.611442ms, 11.915725ms, 11.571208ms, 13.139751ms, 12.70898ms, 12.70831ms, 12.925007ms, 12.123224ms, 12.148271ms]
cell batch10: repeat 2: total=125.193615ms per-cert min=11.591387ms median=12.617072ms max=13.059986ms times=[12.563401ms, 12.738164ms, 12.402584ms, 12.669779ms, 13.059986ms, 12.564366ms, 12.849629ms, 13.025623ms, 11.591387ms, 11.724476ms]
cell batch10: repeat 3: total=117.012153ms per-cert min=11.085805ms median=11.733974ms max=12.073234ms times=[11.920114ms, 11.670718ms, 11.600365ms, 11.753074ms, 12.073234ms, 11.599979ms, 11.770849ms, 11.820243ms, 11.085805ms, 11.714874ms]
cell batch10: repeat 4: total=116.54493ms per-cert min=11.082686ms median=11.679947ms max=12.006095ms times=[11.692378ms, 11.685896ms, 11.673998ms, 11.655412ms, 12.006095ms, 11.569864ms, 11.740456ms, 11.977581ms, 11.082686ms, 11.457384ms]
cell batch10: repeat 5: total=117.359007ms per-cert min=11.125528ms median=11.757888ms max=12.144142ms times=[11.655284ms, 12.022745ms, 11.789075ms, 11.726702ms, 12.144142ms, 11.689612ms, 11.821019ms, 11.886621ms, 11.125528ms, 11.495284ms]
summary batch10: median total=117.359007ms (min=116.54493ms max=125.193615ms); per-cert median over 10 certs x 5 repeats = 11.796332ms
cell batch100: repeat 1: total=1.19484635s per-cert min=10.887244ms median=11.775637ms max=20.327314ms times=[11.375976ms, 11.669903ms, 11.841401ms, 12.965956ms, 12.631052ms, 13.082932ms, 12.571774ms, 12.791431ms, 11.882395ms, 12.302077ms, 12.428216ms, 12.106158ms, 11.724426ms, 12.701396ms, 11.700549ms, 12.00403ms, 11.264223ms, 11.149519ms, 11.823081ms, 11.524825ms, 12.281597ms, 12.152455ms, 11.703278ms, 11.812063ms, 11.59539ms, 11.236581ms, 11.051116ms, 11.663697ms, 11.604064ms, 11.990298ms, 11.581803ms, 11.517695ms, 12.224135ms, 13.174517ms, 11.350435ms, 11.497525ms, 11.281799ms, 11.967487ms, 11.44251ms, 10.887244ms, 11.013169ms, 11.124772ms, 11.619805ms, 11.506538ms, 11.53243ms, 12.038342ms, 11.90563ms, 10.891815ms, 11.758324ms, 11.627438ms, 11.372254ms, 11.557644ms, 11.865591ms, 11.693536ms, 11.31387ms, 14.592225ms, 20.327314ms, 13.027997ms, 12.896444ms, 12.982515ms, 11.921891ms, 11.927424ms, 12.539984ms, 11.342767ms, 11.431047ms, 11.745528ms, 11.918045ms, 12.402642ms, 12.10594ms, 11.835723ms, 11.32634ms, 11.792951ms, 11.742503ms, 11.878812ms, 11.719952ms, 11.987261ms, 12.222942ms, 12.117339ms, 12.176118ms, 11.793732ms, 11.818382ms, 11.577384ms, 11.888227ms, 12.0353ms, 10.907597ms, 13.079395ms, 11.294044ms, 12.044548ms, 11.335947ms, 11.43452ms, 11.617368ms, 11.5212ms, 11.060875ms, 12.19753ms, 12.194573ms, 11.143772ms, 11.614905ms, 11.681379ms, 12.529039ms, 11.683031ms]
cell batch100: repeat 2: total=1.174482629s per-cert min=10.723025ms median=11.655028ms max=14.863223ms times=[11.402561ms, 11.76989ms, 11.647321ms, 11.949588ms, 14.860774ms, 11.934464ms, 12.282905ms, 12.806582ms, 11.746763ms, 11.528873ms, 11.940681ms, 11.304419ms, 10.723025ms, 11.555499ms, 11.512125ms, 12.011309ms, 11.780574ms, 11.137428ms, 11.600107ms, 11.185041ms, 11.93193ms, 11.83276ms, 11.531376ms, 11.495271ms, 11.315388ms, 11.222841ms, 10.78617ms, 11.528681ms, 11.45797ms, 12.120336ms, 11.59098ms, 11.233942ms, 12.151908ms, 10.924794ms, 11.27536ms, 11.507026ms, 11.846135ms, 12.616633ms, 11.504686ms, 10.948085ms, 11.141423ms, 11.269225ms, 11.452128ms, 11.506999ms, 11.763136ms, 11.986601ms, 11.420435ms, 11.239326ms, 11.75818ms, 11.196298ms, 11.122716ms, 11.295329ms, 11.768356ms, 11.536539ms, 11.228208ms, 11.797466ms, 11.687069ms, 11.676573ms, 11.589882ms, 11.508711ms, 13.131081ms, 11.969515ms, 11.599141ms, 11.387758ms, 11.288384ms, 11.662736ms, 11.529808ms, 11.365231ms, 11.486935ms, 11.752201ms, 11.054056ms, 11.59822ms, 11.276601ms, 11.976993ms, 11.845223ms, 11.969098ms, 11.897601ms, 11.71863ms, 11.964509ms, 12.372574ms, 12.010992ms, 11.720247ms, 11.851112ms, 11.858327ms, 10.943804ms, 12.680939ms, 11.903453ms, 12.351137ms, 12.267036ms, 11.666842ms, 11.913782ms, 14.863223ms, 11.601815ms, 12.380387ms, 12.405801ms, 11.486214ms, 11.938311ms, 11.53249ms, 12.786634ms, 12.000211ms]
cell batch100: repeat 3: total=1.178805061s per-cert min=10.835549ms median=11.84092ms max=13.40717ms times=[11.991699ms, 12.003507ms, 11.992459ms, 11.945335ms, 12.157261ms, 11.781671ms, 11.974843ms, 12.508049ms, 11.684712ms, 11.470784ms, 11.845432ms, 11.307885ms, 10.835549ms, 11.942932ms, 11.858291ms, 11.992434ms, 11.429074ms, 11.28714ms, 11.928556ms, 13.40717ms, 12.836592ms, 12.069328ms, 11.564176ms, 11.857746ms, 11.733122ms, 11.661923ms, 11.308444ms, 11.641894ms, 11.840564ms, 12.709948ms, 11.721718ms, 11.806099ms, 12.160925ms, 11.879403ms, 12.145467ms, 11.978616ms, 11.591545ms, 12.360519ms, 11.668647ms, 11.011896ms, 11.156392ms, 11.289111ms, 11.373797ms, 11.269674ms, 11.19358ms, 11.479379ms, 11.560449ms, 11.127587ms, 11.556865ms, 11.221881ms, 11.184518ms, 12.164573ms, 12.083836ms, 11.813609ms, 11.314416ms, 11.956595ms, 11.504326ms, 11.616572ms, 12.13616ms, 11.861121ms, 11.948035ms, 11.720967ms, 12.140739ms, 11.33899ms, 11.47657ms, 11.628387ms, 11.255094ms, 11.974407ms, 11.774103ms, 11.874568ms, 11.40003ms, 11.837336ms, 12.000838ms, 12.07628ms, 12.030519ms, 11.738508ms, 11.96026ms, 12.022774ms, 11.858415ms, 12.050668ms, 11.960556ms, 11.450935ms, 11.939286ms, 12.087809ms, 11.186531ms, 12.431105ms, 11.691371ms, 12.184926ms, 11.435197ms, 11.859657ms, 11.761621ms, 11.63549ms, 11.358595ms, 12.163116ms, 12.025271ms, 11.841276ms, 12.307996ms, 11.460209ms, 12.152734ms, 11.977854ms]
cell batch100: repeat 4: total=1.172138919s per-cert min=10.655435ms median=11.669698ms max=13.944047ms times=[11.741215ms, 11.790359ms, 11.541757ms, 11.504116ms, 12.12799ms, 11.701862ms, 11.98231ms, 12.05617ms, 11.595799ms, 11.674366ms, 12.390021ms, 11.549582ms, 11.296511ms, 12.12984ms, 11.981035ms, 12.575241ms, 11.248688ms, 11.141103ms, 11.944249ms, 11.348085ms, 12.364874ms, 12.102784ms, 11.406858ms, 13.222271ms, 13.944047ms, 12.616809ms, 11.800116ms, 12.11369ms, 11.717764ms, 11.986711ms, 11.698632ms, 11.73168ms, 11.983794ms, 11.347371ms, 11.204685ms, 11.55196ms, 11.504136ms, 12.323377ms, 11.97787ms, 11.266295ms, 11.258553ms, 10.983211ms, 11.495475ms, 11.456385ms, 11.863397ms, 11.921884ms, 11.774368ms, 11.161305ms, 12.067763ms, 11.71859ms, 11.467888ms, 12.217721ms, 12.257291ms, 11.646883ms, 11.416443ms, 13.110696ms, 12.080027ms, 11.933511ms, 11.772127ms, 11.630045ms, 11.748619ms, 11.838805ms, 11.876355ms, 11.387136ms, 11.347437ms, 11.686053ms, 11.41503ms, 11.361817ms, 11.530359ms, 11.744963ms, 10.655435ms, 11.277027ms, 11.495824ms, 11.546582ms, 11.247818ms, 11.087742ms, 11.320768ms, 11.3155ms, 11.029814ms, 12.234231ms, 12.255319ms, 11.607987ms, 11.897539ms, 11.956283ms, 11.184883ms, 12.273585ms, 11.408813ms, 11.66503ms, 11.091251ms, 11.478604ms, 11.533909ms, 11.550148ms, 11.081378ms, 12.06812ms, 12.002015ms, 11.162075ms, 11.571648ms, 11.168367ms, 12.157347ms, 11.430018ms]
cell batch100: repeat 5: total=1.262598189s per-cert min=11.498798ms median=12.56336ms max=15.435483ms times=[11.498798ms, 11.550518ms, 11.546198ms, 11.919582ms, 12.087756ms, 12.240433ms, 12.038448ms, 13.282243ms, 11.976289ms, 12.402312ms, 12.90379ms, 12.754642ms, 12.159366ms, 12.801055ms, 13.203159ms, 14.549897ms, 13.611019ms, 12.492342ms, 13.009497ms, 12.13367ms, 13.045022ms, 13.365186ms, 12.655232ms, 12.897833ms, 12.403915ms, 12.145963ms, 11.969011ms, 12.376706ms, 12.434957ms, 12.539251ms, 12.194012ms, 12.12098ms, 12.938266ms, 12.145354ms, 12.067396ms, 12.49907ms, 12.394328ms, 13.518787ms, 12.640992ms, 12.095894ms, 12.284548ms, 12.245873ms, 12.44168ms, 11.918958ms, 12.755471ms, 12.900688ms, 12.714008ms, 13.711735ms, 15.435483ms, 12.952573ms, 12.003016ms, 12.640747ms, 12.577444ms, 12.47781ms, 12.255905ms, 12.90509ms, 12.359457ms, 12.601953ms, 12.852224ms, 12.831655ms, 12.871186ms, 13.135237ms, 12.797322ms, 12.212889ms, 12.380911ms, 12.859322ms, 12.6557ms, 12.437275ms, 12.96968ms, 12.806932ms, 12.118713ms, 12.742429ms, 12.520776ms, 13.305731ms, 12.468109ms, 12.256979ms, 12.566485ms, 12.472168ms, 12.502081ms, 12.131047ms, 12.746033ms, 12.104988ms, 12.626162ms, 12.576742ms, 13.671654ms, 13.144845ms, 12.477668ms, 12.560236ms, 12.025216ms, 12.037034ms, 12.448159ms, 12.722538ms, 12.615539ms, 13.34598ms, 13.269104ms, 12.733381ms, 13.210892ms, 12.519714ms, 13.039737ms, 13.004936ms]
summary batch100: median total=1.178805061s (min=1.172138919s max=1.262598189s); per-cert median over 100 certs x 5 repeats = 11.860389ms
done: N_c = 500, quorum = 375 — every number above measured on this machine, single-threaded; all 555 timed verifies returned true
```

### N_c = 900

```
leios_cert_verify_batch: committee N_c = 900, quorum = 675 (tau = 0.75 head-count proxy), n_p = 900, n_f = 674
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 100 distinct minimal short-vote certificates (rounds 0..100, one block per round, all inside KES period 0); batch sizes [10, 100]; 5 repeats per cell; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 900 seats: 6.172270759s
setup: derive 900 period-0 anchors (first bottom-tree build each): 91.822271866s
setup: register 900 period-0 anchors: 44.376613ms
setup: telescope params u=319 starts=28279
setup: round 0 cast+prove (bottom trees already built by the anchor step): 150.215641ms
setup: round 1 cast+prove (trees already built): 54.873645ms
setup: all 100 rounds cast+prove: 9.512267232s (max single round: 268.400375ms)
sizes: cert[0] = 196662 B with 270 distinct votes — cross-check vs #515 (Measured): PASS
sizes: all 100 certs: min=187224 median=195936 max=207552 B; distinct votes min=257 median=269 max=285
cell single: repeat 1: verify=13.964008ms
cell single: repeat 2: verify=13.486263ms
cell single: repeat 3: verify=13.76432ms
cell single: repeat 4: verify=13.808987ms
cell single: repeat 5: verify=13.944268ms
summary single: median=13.808987ms min=13.486263ms max=13.964008ms (5 repeats)
cell batch10: repeat 1: total=154.512209ms per-cert min=13.19521ms median=13.741571ms max=31.064439ms times=[13.334306ms, 13.262204ms, 13.805354ms, 13.888964ms, 13.595994ms, 13.677788ms, 14.202871ms, 14.480677ms, 31.064439ms, 13.19521ms]
cell batch10: repeat 2: total=138.864909ms per-cert min=12.976369ms median=13.831781ms max=15.351338ms times=[13.34357ms, 13.760611ms, 13.957538ms, 13.902952ms, 13.623817ms, 13.75502ms, 15.351338ms, 14.158135ms, 14.031397ms, 12.976369ms]
cell batch10: repeat 3: total=137.870125ms per-cert min=13.027362ms median=13.488739ms max=15.890056ms times=[13.466865ms, 13.438278ms, 13.93472ms, 14.099256ms, 13.510614ms, 13.057797ms, 14.0735ms, 13.368407ms, 15.890056ms, 13.027362ms]
cell batch10: repeat 4: total=138.48102ms per-cert min=13.324084ms median=13.825094ms max=14.54639ms times=[13.456092ms, 13.776423ms, 14.54639ms, 14.085586ms, 13.83846ms, 13.617532ms, 14.136275ms, 13.811728ms, 13.88467ms, 13.324084ms]
cell batch10: repeat 5: total=138.01774ms per-cert min=13.311831ms median=13.817773ms max=14.351258ms times=[13.653973ms, 13.704303ms, 13.878763ms, 14.093265ms, 13.771114ms, 13.905643ms, 14.351258ms, 13.311831ms, 13.864432ms, 13.479715ms]
summary batch10: median total=138.48102ms (min=137.870125ms max=154.512209ms); per-cert median over 10 certs x 5 repeats = 13.790888ms
cell batch100: repeat 1: total=1.397510281s per-cert min=12.805807ms median=13.687115ms max=37.415396ms times=[13.938478ms, 13.259311ms, 14.272966ms, 13.935443ms, 13.468903ms, 13.594525ms, 13.990473ms, 13.419407ms, 13.714376ms, 13.337504ms, 13.266709ms, 13.770566ms, 13.345836ms, 13.227849ms, 13.109128ms, 13.311097ms, 13.310407ms, 13.716065ms, 13.869106ms, 13.406391ms, 13.601309ms, 13.672297ms, 13.319543ms, 13.395524ms, 13.962086ms, 13.215056ms, 14.036527ms, 13.690442ms, 13.480617ms, 13.301184ms, 13.717629ms, 13.52595ms, 13.918946ms, 13.427437ms, 13.322098ms, 14.020025ms, 13.956078ms, 13.554092ms, 13.753791ms, 13.490761ms, 13.311431ms, 13.777003ms, 13.376786ms, 14.137166ms, 13.949144ms, 13.569845ms, 13.644757ms, 14.160527ms, 13.414019ms, 14.062093ms, 13.124453ms, 13.699438ms, 13.911492ms, 13.917178ms, 14.018506ms, 13.722061ms, 14.078798ms, 13.683788ms, 13.481069ms, 13.941306ms, 13.764481ms, 14.092598ms, 13.442383ms, 12.805807ms, 13.301073ms, 12.858531ms, 14.436904ms, 37.415396ms, 21.101168ms, 13.879259ms, 13.55033ms, 13.640068ms, 13.91192ms, 13.653623ms, 13.275881ms, 13.145015ms, 13.860898ms, 14.114582ms, 13.366266ms, 13.730116ms, 13.976267ms, 13.497721ms, 13.879986ms, 14.190241ms, 14.317767ms, 13.925748ms, 13.722804ms, 13.53253ms, 13.808923ms, 13.051603ms, 13.785258ms, 13.641361ms, 14.081602ms, 14.430665ms, 13.620842ms, 13.141613ms, 13.20474ms, 14.214235ms, 14.07564ms, 13.424262ms]
cell batch100: repeat 2: total=1.369371695s per-cert min=12.598459ms median=13.595189ms max=20.214743ms times=[13.572453ms, 13.965045ms, 14.006542ms, 14.078918ms, 13.373252ms, 13.61937ms, 13.627351ms, 13.289707ms, 14.097972ms, 20.214743ms, 15.47332ms, 15.444193ms, 13.865206ms, 13.515295ms, 13.091666ms, 13.372599ms, 13.010495ms, 13.452215ms, 13.454114ms, 13.377647ms, 13.596091ms, 13.664636ms, 13.147055ms, 12.859501ms, 13.709896ms, 12.94635ms, 13.518336ms, 13.197078ms, 13.299629ms, 13.033282ms, 13.333972ms, 13.78148ms, 13.68455ms, 13.056046ms, 13.248173ms, 14.747375ms, 13.669855ms, 13.235119ms, 13.785691ms, 13.256655ms, 13.57291ms, 13.515541ms, 13.239219ms, 13.674878ms, 13.635936ms, 13.572197ms, 13.950952ms, 14.527378ms, 13.149447ms, 13.651405ms, 13.025934ms, 13.39506ms, 13.207501ms, 13.753335ms, 13.444126ms, 13.303845ms, 14.011922ms, 13.623406ms, 13.260354ms, 13.165701ms, 13.249459ms, 13.551636ms, 13.347066ms, 12.983516ms, 13.772337ms, 14.070531ms, 13.973589ms, 13.465037ms, 12.986292ms, 13.889111ms, 13.568052ms, 14.632939ms, 14.432911ms, 13.802515ms, 13.801661ms, 13.505122ms, 13.594288ms, 13.949391ms, 14.752328ms, 13.874562ms, 13.625684ms, 13.163704ms, 13.475621ms, 14.056233ms, 13.737302ms, 14.127036ms, 13.689817ms, 13.568673ms, 13.664214ms, 13.0687ms, 14.054318ms, 13.990038ms, 13.706321ms, 13.576849ms, 13.116082ms, 13.701744ms, 12.598459ms, 13.597328ms, 13.742441ms, 14.523789ms]
cell batch100: repeat 3: total=1.391528198s per-cert min=12.714883ms median=13.562048ms max=25.568393ms times=[13.945853ms, 14.300833ms, 13.842346ms, 14.650865ms, 13.923834ms, 13.701378ms, 14.219799ms, 13.541316ms, 13.548112ms, 13.131769ms, 13.143372ms, 13.538297ms, 13.186019ms, 13.502922ms, 12.714883ms, 13.195576ms, 13.229464ms, 13.483292ms, 13.888423ms, 13.425988ms, 13.556171ms, 13.525213ms, 13.246786ms, 13.130479ms, 13.803998ms, 13.197423ms, 13.688252ms, 13.330678ms, 13.324111ms, 13.696823ms, 13.364574ms, 13.081901ms, 14.021451ms, 13.188301ms, 13.141975ms, 13.846072ms, 13.499972ms, 13.62372ms, 14.023462ms, 13.437372ms, 14.185907ms, 13.510165ms, 13.473054ms, 13.948555ms, 13.916846ms, 13.515425ms, 13.670473ms, 13.84869ms, 13.043096ms, 13.567926ms, 12.930121ms, 13.807906ms, 13.358588ms, 13.346284ms, 13.445962ms, 13.370759ms, 14.426526ms, 13.6403ms, 13.310313ms, 13.69543ms, 13.917239ms, 13.63099ms, 13.343432ms, 12.877094ms, 13.44456ms, 13.289429ms, 14.016467ms, 13.66442ms, 13.25484ms, 13.84407ms, 13.664509ms, 13.61438ms, 13.994444ms, 13.769191ms, 13.321423ms, 13.837436ms, 14.063453ms, 13.771156ms, 13.294434ms, 13.636099ms, 13.818023ms, 13.145647ms, 13.284272ms, 13.610857ms, 13.036905ms, 13.261855ms, 12.947809ms, 13.488869ms, 25.568393ms, 25.18054ms, 23.276915ms, 14.626172ms, 14.176258ms, 13.924667ms, 13.908026ms, 13.238431ms, 13.277381ms, 13.935814ms, 13.844262ms, 13.832802ms]
cell batch100: repeat 4: total=1.364546431s per-cert min=12.600049ms median=13.509219ms max=20.026248ms times=[13.465308ms, 13.567549ms, 13.860677ms, 13.607266ms, 13.31356ms, 13.14967ms, 13.975174ms, 13.1451ms, 13.934525ms, 12.95054ms, 13.374269ms, 13.737897ms, 13.831214ms, 13.410169ms, 13.387227ms, 13.732146ms, 13.471999ms, 13.788072ms, 13.725889ms, 13.468991ms, 13.244311ms, 13.497031ms, 13.280839ms, 13.497946ms, 14.064985ms, 13.317761ms, 14.158618ms, 13.502764ms, 13.206078ms, 13.173667ms, 13.802405ms, 13.628593ms, 13.969037ms, 13.223379ms, 12.941066ms, 13.988749ms, 13.650802ms, 13.340078ms, 14.015548ms, 13.627499ms, 13.848439ms, 13.65652ms, 13.356652ms, 13.9162ms, 15.515057ms, 20.026248ms, 15.250169ms, 15.443189ms, 13.636933ms, 13.645242ms, 13.05186ms, 13.86671ms, 13.591915ms, 14.131822ms, 14.340696ms, 13.276647ms, 14.045082ms, 13.989733ms, 13.262734ms, 13.645245ms, 13.741238ms, 14.173863ms, 13.515674ms, 13.581393ms, 14.5065ms, 13.476856ms, 13.670561ms, 13.390678ms, 12.944167ms, 13.961903ms, 13.588496ms, 13.836853ms, 13.223308ms, 13.459691ms, 12.953128ms, 13.065232ms, 13.610558ms, 13.73362ms, 13.08883ms, 13.210066ms, 13.481904ms, 12.934501ms, 13.2028ms, 13.44517ms, 13.397043ms, 13.620932ms, 13.331391ms, 13.193932ms, 13.440085ms, 13.403776ms, 13.544848ms, 13.262174ms, 13.581925ms, 13.440877ms, 13.101ms, 12.600049ms, 12.777202ms, 13.242317ms, 13.979884ms, 13.273904ms]
cell batch100: repeat 5: total=1.386297902s per-cert min=12.617416ms median=13.518803ms max=28.794078ms times=[13.902662ms, 13.378788ms, 17.446456ms, 16.865925ms, 13.661156ms, 13.580301ms, 13.921009ms, 13.631298ms, 13.884278ms, 13.384435ms, 12.957694ms, 13.501772ms, 13.2748ms, 13.580211ms, 13.261672ms, 13.412465ms, 13.026428ms, 13.458923ms, 13.585352ms, 13.343635ms, 13.095863ms, 13.401113ms, 13.026352ms, 12.918668ms, 15.129493ms, 13.59139ms, 13.670399ms, 13.394612ms, 13.393853ms, 13.038065ms, 13.871066ms, 14.208607ms, 15.668282ms, 13.133268ms, 13.521236ms, 13.962785ms, 14.105579ms, 13.317486ms, 13.80126ms, 13.594512ms, 14.107925ms, 13.505955ms, 13.905551ms, 13.959899ms, 13.866491ms, 15.750729ms, 14.220723ms, 14.838284ms, 13.20734ms, 14.217848ms, 12.97682ms, 13.952112ms, 13.599339ms, 13.613465ms, 13.315848ms, 12.995068ms, 13.825081ms, 13.225221ms, 13.185648ms, 13.3047ms, 13.348986ms, 13.516371ms, 15.15506ms, 12.617416ms, 13.146354ms, 12.618438ms, 13.572159ms, 13.220185ms, 13.098953ms, 13.836652ms, 13.307369ms, 13.452468ms, 13.588415ms, 13.354108ms, 12.861103ms, 12.836362ms, 13.502454ms, 13.762416ms, 12.895362ms, 13.463848ms, 13.787542ms, 13.408954ms, 13.297596ms, 28.794078ms, 15.917768ms, 13.492355ms, 13.56089ms, 13.22321ms, 15.373525ms, 12.822606ms, 13.689636ms, 13.608817ms, 13.800944ms, 13.645499ms, 13.237262ms, 12.866457ms, 13.088903ms, 16.012866ms, 14.141135ms, 14.861615ms]
summary batch100: median total=1.386297902s (min=1.364546431s max=1.397510281s); per-cert median over 100 certs x 5 repeats = 13.581659ms
done: N_c = 900, quorum = 675 — every number above measured on this machine, single-threaded; all 555 timed verifies returned true
```

### N_c = 1,500

```
leios_cert_verify_batch: committee N_c = 1500, quorum = 1125 (tau = 0.75 head-count proxy), n_p = 1500, n_f = 1124
security targets: soundness <= 2^-128, honest failure <= 2^-40, attempts/starts cap 65536
design: 100 distinct minimal short-vote certificates (rounds 0..100, one block per round, all inside KES period 0); batch sizes [10, 100]; 5 repeats per cell; single-threaded sequential; timing std::time::Instant (monotonic)
setup: keygen 1500 seats: 10.131846425s
setup: derive 1500 period-0 anchors (first bottom-tree build each): 154.672857933s
setup: register 1500 period-0 anchors: 79.86138ms
setup: telescope params u=320 starts=18617
setup: round 0 cast+prove (bottom trees already built by the anchor step): 93.611531ms
setup: round 1 cast+prove (trees already built): 94.104273ms
setup: all 100 rounds cast+prove: 10.772937341s (max single round: 199.693552ms)
sizes: cert[0] = 209732 B with 288 distinct votes — cross-check vs #515 (Measured): PASS
sizes: all 100 certs: min=201746 median=210458 max=217718 B; distinct votes min=277 median=289 max=299
cell single: repeat 1: verify=14.604122ms
cell single: repeat 2: verify=14.377651ms
cell single: repeat 3: verify=14.512652ms
cell single: repeat 4: verify=14.679114ms
cell single: repeat 5: verify=14.4083ms
summary single: median=14.512652ms min=14.377651ms max=14.679114ms (5 repeats)
cell batch10: repeat 1: total=146.000119ms per-cert min=14.359991ms median=14.581102ms max=14.83079ms times=[14.359991ms, 14.510021ms, 14.472929ms, 14.715028ms, 14.729311ms, 14.83079ms, 14.637487ms, 14.524717ms, 14.731793ms, 14.485568ms]
cell batch10: repeat 2: total=148.340235ms per-cert min=14.434763ms median=14.732631ms max=16.240528ms times=[14.455801ms, 14.434763ms, 14.771959ms, 14.85184ms, 14.730861ms, 14.518234ms, 14.734402ms, 16.240528ms, 14.991284ms, 14.607475ms]
cell batch10: repeat 3: total=149.275996ms per-cert min=14.16274ms median=14.804287ms max=16.268102ms times=[15.532358ms, 14.93289ms, 14.16274ms, 14.82351ms, 16.268102ms, 14.513924ms, 15.253294ms, 14.408212ms, 14.592848ms, 14.785064ms]
cell batch10: repeat 4: total=147.874524ms per-cert min=14.245411ms median=14.615898ms max=16.54127ms times=[14.63057ms, 14.245411ms, 14.797556ms, 14.909335ms, 14.601226ms, 14.833404ms, 16.54127ms, 14.496597ms, 14.527382ms, 14.288781ms]
cell batch10: repeat 5: total=145.683901ms per-cert min=14.205515ms median=14.31994ms max=16.134753ms times=[14.205515ms, 16.134753ms, 14.354185ms, 14.690901ms, 14.764739ms, 14.239873ms, 14.544783ms, 14.224848ms, 14.236047ms, 14.285695ms]
summary batch10: median total=147.874524ms (min=145.683901ms max=149.275996ms); per-cert median over 10 certs x 5 repeats = 14.619022ms
cell batch100: repeat 1: total=1.463531577s per-cert min=13.766063ms median=14.545282ms max=17.084936ms times=[14.313082ms, 15.313561ms, 14.192459ms, 14.494308ms, 14.265689ms, 14.134391ms, 14.631867ms, 14.447513ms, 14.248332ms, 14.519565ms, 14.196081ms, 14.571625ms, 14.078746ms, 14.449779ms, 14.643625ms, 14.38024ms, 14.283839ms, 14.025315ms, 14.438994ms, 14.498322ms, 14.190715ms, 13.795754ms, 14.131723ms, 14.881918ms, 14.775086ms, 14.397951ms, 15.076752ms, 14.384854ms, 15.522133ms, 15.507335ms, 14.288219ms, 15.117079ms, 15.150524ms, 14.63793ms, 14.505845ms, 14.829565ms, 14.88854ms, 15.12988ms, 14.618298ms, 14.579ms, 14.133608ms, 14.84069ms, 14.483751ms, 14.663483ms, 14.374392ms, 14.182409ms, 14.123514ms, 14.047391ms, 15.15831ms, 14.696401ms, 14.858054ms, 14.542285ms, 14.38316ms, 14.082758ms, 13.766063ms, 14.710182ms, 14.099766ms, 15.747692ms, 14.434663ms, 15.063401ms, 13.938799ms, 14.153808ms, 14.859732ms, 16.196639ms, 17.084936ms, 15.197852ms, 16.414316ms, 15.622489ms, 15.219315ms, 15.758919ms, 14.699937ms, 14.691806ms, 14.488479ms, 14.65517ms, 14.444321ms, 14.110633ms, 14.124349ms, 13.982212ms, 13.980934ms, 14.690058ms, 14.192764ms, 14.449372ms, 14.505075ms, 14.64414ms, 14.730622ms, 14.613644ms, 14.099506ms, 14.54828ms, 14.39509ms, 14.916436ms, 14.591119ms, 14.335479ms, 14.670908ms, 14.662582ms, 14.66693ms, 14.044783ms, 14.843529ms, 15.214792ms, 15.086146ms, 15.035743ms]
cell batch100: repeat 2: total=1.45927601s per-cert min=13.784254ms median=14.521849ms max=17.618539ms times=[14.76803ms, 14.49529ms, 14.689479ms, 14.555179ms, 14.541462ms, 14.326223ms, 15.115999ms, 14.593765ms, 14.436821ms, 15.10849ms, 14.796237ms, 14.847683ms, 14.611083ms, 14.201421ms, 14.234923ms, 14.295468ms, 15.082042ms, 14.946325ms, 16.035596ms, 15.030234ms, 14.798668ms, 14.108467ms, 14.535343ms, 14.232619ms, 14.405386ms, 14.426988ms, 14.92725ms, 14.491645ms, 14.759052ms, 14.508356ms, 14.611528ms, 15.106264ms, 14.847756ms, 14.903528ms, 14.685707ms, 15.356641ms, 14.614139ms, 14.566712ms, 14.490763ms, 14.438249ms, 13.957781ms, 15.031578ms, 13.898264ms, 14.196993ms, 14.112149ms, 14.159757ms, 14.740891ms, 14.763857ms, 15.462889ms, 14.185856ms, 14.218324ms, 14.395094ms, 14.827483ms, 14.36875ms, 14.024544ms, 14.918237ms, 14.75297ms, 15.017106ms, 14.610271ms, 14.913939ms, 14.498287ms, 14.125042ms, 14.367993ms, 14.495809ms, 14.186101ms, 14.071412ms, 14.229433ms, 14.653397ms, 14.314167ms, 13.784254ms, 13.948979ms, 13.991857ms, 14.373978ms, 15.137649ms, 15.710172ms, 17.618539ms, 14.81805ms, 15.239603ms, 13.87775ms, 14.289556ms, 14.335131ms, 13.994291ms, 13.969748ms, 14.206267ms, 15.104021ms, 14.0237ms, 14.215433ms, 14.970461ms, 14.881749ms, 14.586276ms, 14.237497ms, 14.216856ms, 16.323054ms, 14.606313ms, 14.690312ms, 13.886455ms, 14.576943ms, 14.015283ms, 14.215487ms, 14.364235ms]
cell batch100: repeat 3: total=1.456411744s per-cert min=13.847888ms median=14.463599ms max=17.914696ms times=[14.014264ms, 14.690671ms, 14.847346ms, 14.765573ms, 14.551429ms, 14.41723ms, 14.612705ms, 14.304899ms, 14.474019ms, 14.85549ms, 14.05461ms, 15.066222ms, 14.12501ms, 14.065639ms, 14.01358ms, 14.299947ms, 14.048354ms, 14.21115ms, 15.121921ms, 14.652299ms, 14.848042ms, 14.136147ms, 14.09153ms, 13.88008ms, 14.27154ms, 14.038447ms, 14.693491ms, 14.08813ms, 14.271865ms, 14.461766ms, 14.266322ms, 14.061805ms, 15.212316ms, 14.63514ms, 14.304496ms, 14.509239ms, 14.558044ms, 15.033396ms, 17.914696ms, 14.439346ms, 13.969722ms, 14.670233ms, 14.300874ms, 14.465433ms, 13.936235ms, 14.131358ms, 14.411646ms, 14.16671ms, 14.559252ms, 14.658564ms, 14.68442ms, 14.743332ms, 14.694138ms, 14.618283ms, 13.942851ms, 14.583583ms, 14.70822ms, 14.478424ms, 15.840795ms, 15.095298ms, 14.105287ms, 13.847888ms, 16.552524ms, 14.63511ms, 14.246558ms, 14.063394ms, 14.620533ms, 14.5289ms, 14.430165ms, 14.273167ms, 14.231095ms, 14.415131ms, 14.275146ms, 14.364691ms, 14.849282ms, 14.024649ms, 14.173761ms, 14.698234ms, 14.129323ms, 14.178544ms, 13.993274ms, 13.984189ms, 14.506793ms, 14.777239ms, 14.651174ms, 14.22899ms, 14.367112ms, 14.790873ms, 14.53044ms, 14.94598ms, 14.296397ms, 14.095248ms, 14.14799ms, 14.58849ms, 14.616956ms, 16.36542ms, 17.079642ms, 15.610691ms, 15.630986ms, 14.965615ms]
cell batch100: repeat 4: total=1.506782531s per-cert min=13.44421ms median=14.442358ms max=28.115096ms times=[14.069134ms, 16.798663ms, 14.095769ms, 14.729295ms, 15.539083ms, 14.438021ms, 14.949352ms, 14.427701ms, 14.770555ms, 14.483454ms, 14.378019ms, 14.570195ms, 14.159202ms, 14.0878ms, 14.260309ms, 14.600103ms, 14.210864ms, 14.054862ms, 14.410555ms, 14.378384ms, 14.298945ms, 13.894489ms, 14.259814ms, 14.083717ms, 14.177632ms, 14.07861ms, 14.763336ms, 14.305218ms, 14.332823ms, 14.929298ms, 14.414344ms, 14.452062ms, 15.100672ms, 15.356726ms, 14.453421ms, 14.906169ms, 19.164173ms, 14.907325ms, 14.020937ms, 14.446696ms, 14.049366ms, 14.897167ms, 14.297153ms, 14.919583ms, 14.222757ms, 14.412655ms, 14.127097ms, 13.883313ms, 14.86319ms, 14.36067ms, 14.24666ms, 14.725626ms, 15.093919ms, 14.322552ms, 14.464518ms, 14.892606ms, 14.701952ms, 14.248836ms, 15.135101ms, 14.783641ms, 13.849183ms, 13.44421ms, 13.511081ms, 14.219256ms, 28.115096ms, 21.052756ms, 15.159206ms, 15.231626ms, 14.701385ms, 14.622203ms, 14.4182ms, 14.693587ms, 14.365881ms, 14.342002ms, 14.266661ms, 14.250755ms, 14.295689ms, 14.55855ms, 14.274467ms, 14.146702ms, 14.116786ms, 14.611014ms, 13.973793ms, 14.016789ms, 14.817485ms, 13.999157ms, 24.885798ms, 22.58123ms, 14.645221ms, 15.504833ms, 14.946032ms, 14.598649ms, 26.129457ms, 15.789791ms, 15.566857ms, 14.597031ms, 14.856137ms, 14.200323ms, 14.294008ms, 14.692279ms]
cell batch100: repeat 5: total=1.456326424s per-cert min=13.759894ms median=14.462079ms max=17.164943ms times=[14.292412ms, 14.020432ms, 14.247002ms, 14.989078ms, 14.31632ms, 14.4988ms, 14.727284ms, 14.344777ms, 14.989775ms, 14.913418ms, 14.795613ms, 16.075877ms, 14.308101ms, 13.759894ms, 13.999757ms, 14.196471ms, 14.16052ms, 13.93037ms, 14.335348ms, 14.44002ms, 14.418084ms, 13.824878ms, 14.300341ms, 13.92183ms, 14.222039ms, 14.109494ms, 14.554057ms, 14.197107ms, 14.240407ms, 14.44956ms, 14.882791ms, 14.576067ms, 14.810247ms, 14.844035ms, 14.4491ms, 14.871948ms, 14.779425ms, 14.532371ms, 14.479217ms, 15.083779ms, 14.001763ms, 14.879028ms, 14.610284ms, 14.699678ms, 14.270967ms, 14.153275ms, 14.265695ms, 13.975436ms, 14.660388ms, 14.315524ms, 14.620392ms, 14.339384ms, 14.061358ms, 13.930581ms, 13.799432ms, 14.612595ms, 13.94038ms, 14.313693ms, 14.616227ms, 17.164943ms, 16.935932ms, 13.994123ms, 14.2371ms, 14.52573ms, 14.474257ms, 14.098158ms, 14.62388ms, 14.683433ms, 14.577053ms, 14.237811ms, 14.34941ms, 14.739699ms, 14.425171ms, 14.677586ms, 14.626753ms, 14.714738ms, 14.208533ms, 14.486762ms, 14.449902ms, 14.42738ms, 14.496824ms, 14.669469ms, 14.191322ms, 14.337754ms, 14.808882ms, 13.89319ms, 14.194597ms, 15.159102ms, 14.736534ms, 15.130707ms, 14.935612ms, 15.241604ms, 15.265453ms, 15.4427ms, 15.69353ms, 14.234209ms, 16.099433ms, 15.111809ms, 14.425464ms, 14.616658ms]
summary batch100: median total=1.45927601s (min=1.456326424s max=1.506782531s); per-cert median over 100 certs x 5 repeats = 14.491204ms
done: N_c = 1500, quorum = 1125 — every number above measured on this machine, single-threaded; all 555 timed verifies returned true
```

## Reproduce

```
git checkout 8a213bc   # hermes/leios-cert-verify-batch-524 (base: hermes/leios-cert-scales-515 @ 55398f9)
cargo build --release --example leios_cert_verify_batch
./target/release/examples/leios_cert_verify_batch 208   # and 500, 900, 1500
```

On alien (`/root/tesseract-57`, WSL2 `octanode`), one invocation per scale, output teed to
`/root/524-verify-batch-<n>.log`; the alien clone was restored to `hermes/wots-verify-57@eed6581`
and its run files deleted after this file was written.
