## GPU asymmetry at matched clocks, larger sample under thermal control (issue #576)

Follow-up to #569 (PR #575), on alien (WSL2 `octanode`, dedicated clone
`/root/tesseract-576h` @ `81332ca`, stacked on PR #575 head `9ebf2e6`). The
probe was rebuilt from this head
(`nvcc -O3 -std=c++17 -arch=sm_86 -Werror all-warnings bench/gpu-wots/probe.cu`,
RC 0) and extended only as the packet specified: `capture.py --interleave`
alternates GPU0/GPU1 blocks, `probe.cu --cooldown <temp>` waits (200 ms
checks, 20 s cap) until the poller temperature falls below the threshold
before each next timed rep, and per-rep `# rep` lines record the rep-start
SM clock and temperature (last poller sample at or before the bracket
start) plus `cool_s`. Runs: 2 orders x 6 blocks x 60 reps, batch 131072,
BLAKE2b, `CUDA_VISIBLE_DEVICES` one card at a time, oracle byte-check per
block (all passed), 30 s idle cooldown between blocks, between-rep
cooldown threshold 75 C. The resident model stayed GPU-resident throughout
(`curl 127.0.0.1:18434/health` returned `{"status":"ok"}` from the Windows
host before and after; the WSL-loopback check inside the sweep script is
expected to fail and proves nothing). Traces:
`/root/576-runs/{orderA,orderB}/{0,1}/block*/capture-poller.tsv`.
Matched-subset figures below were recomputed independently from the raw
traces with a fresh parser (no `capture.py` import) and match
`capture.py`'s `interleave_analysis` exactly: orderA n=44, ratio 1.173885x;
orderB n=45, ratio 1.196799x. Interleave runs are poller-only by design;
#569 established that no-poller controls do not systematically track
poller runs under thermal drift, so the matched subset uses poller
traces only.

Matched-clock subset (per-rep during-kernel SM medians, |difference|
<= 50 MHz, paired by block ordinal then rep index):

| Order | matched n | GPU0 kern median (ms) | GPU1 kern median (ms) | ratio GPU0/GPU1 | matched SM diff range (MHz) |
|---|---:|---:|---:|---:|---:|
| orderA (GPU0 first) | 44 | 17.706752 | 15.083888 | 1.173885x | 0-45 |
| orderB (GPU1 first) | 45 | 17.841728 | 14.907872 | 1.196799x | 0-45 |
| combined | 89 | - | - | - | - |

All-rep poller kern medians (context; orderA block 0 was thermally
collapsed, see below):

| Order | GPU0 kern median (ms) | GPU0 total cool_s | GPU1 kern median (ms) | GPU1 total cool_s |
|---|---:|---:|---:|---:|
| orderA | 18.272880 | 378.129 | 15.003584 | 0.016 |
| orderB | 17.825552 | 0.030 | 14.988384 | 0.013 |

Per-block during-kernel medians (poller; mem clock 9501 MHz on both
cards in every block):

| Order / block | card | during-kernel SM (MHz) | temp (C) | power (W) | util (%) |
|---|---|---:|---:|---:|---:|
| orderA block 0 | GPU0 | 450 | 76.0 | 113.9 | 73 |
| orderA block 1 | GPU1 | 1770 | 56.0 | 105.3 | 60 |
| orderA block 2 | GPU0 | 1800 | 74.0 | 202.5 | 51 |
| orderA block 3 | GPU1 | 1860 | 58.0 | 200.7 | 77 |
| orderA block 4 | GPU0 | 1830 | 68.0 | 227.1 | 62 |
| orderA block 5 | GPU1 | 1785 | 56.0 | 207.3 | 70 |
| orderB block 0 | GPU1 | 1860 | 57.0 | 223.0 | 79 |
| orderB block 1 | GPU0 | 1860 | 66.0 | 224.8 | 62 |
| orderB block 2 | GPU1 | 1875 | 54.0 | 199.5 | 75 |
| orderB block 3 | GPU0 | 1785 | 65.0 | 227.2 | 63 |
| orderB block 4 | GPU1 | 1785 | 48.0 | 107.7 | 79 |
| orderB block 5 | GPU0 | 1770 | 65.0 | 173.8 | 65 |

GPU0 rep-start state (last poller sample at or before each bracket
start): orderA 180 records, temp range 61-80 C, start-SM range
210-1935 MHz; 146 records started at >= 1650 MHz, at temps 61-79 C.
orderB 180 records, temp range 59-67 C, start-SM range 405-1965 MHz;
176 records started at >= 1650 MHz, at temps 59-67 C. Combined, GPU0
started 322 of 360 reps at >= 1650 MHz, over 59-79 C.

Thermal-collapse boundary, as observed: orderA started with GPU0 at
80.9 C and `SW Thermal Slowdown: Active`; block 0 ran at a
during-kernel SM median of 450 MHz despite between-rep cooldown waits
(378.129 s total across orderA's GPU0 blocks, all effectively in
block 0), and 6 of the 44 matched pairs still came from ordinal block 0,
where individual reps briefly recovered to matched clocks. After the
30 s inter-block cooldown, GPU0's later orderA blocks held 1800-1830 MHz
during-kernel. In orderB, where GPU0 never exceeded 67 C at rep start,
no between-rep cooldown fired (total cool_s 0.030 s) and every GPU0
block held 1770-1860 MHz. PCIe state was re-confirmed in every trace
header: both cards gen 4 current / 4 max, width 8 current / 16 max.
Locked clocks were not attempted (RC 4 in #569; not escalated).

**Measured:** the matched-clock sample is enlarged from #569's combined
n=4 (n=1 and n=3) to n=89 (n=44 orderA, n=45 orderB), and at matched
SM clocks GPU0 kernels remain slower by 1.173885x (orderA) and
1.196799x (orderB) — consistent with #569's 1.0616x-1.2218x range at
larger n, with the same sign in both orders. The thermal-collapse
mechanism is pinned as state, not card identity: GPU0 recovers to
>= 1650 MHz start clocks across 59-79 C once cooled, but a block
started at 80.9 C under SW Thermal Slowdown collapses to ~450 MHz
during-kernel despite the 75 C between-rep rule.
**Gap:** the residual's root cause at matched clocks (binning, other
unmeasured factors) and any locked-clock result. Credit: kshot.
