# Bigger headers and block diffusion: a model (white paper §8.1, Δ)

Run 2026-12-09, release build, `examples/diffusion.rs`:

    cargo run --release --example diffusion                              # base
    cargo run --release --example diffusion -- slow=0.5 slowmbps=10      # slow uplinks
    cargo run --release --example diffusion -- peers=5                   # sparser graph
    cargo run --release --example diffusion -- peers=20                  # denser graph

**This is a model, not a measurement of Cardano's network [Estimate].**
Cardano's own propagation data (the Cardano Foundation's blockperf datasets,
and Intersect's node benchmark reports) could not be reached from the
environment this was built in, so the model's baseline times are not
calibrated against mainnet. What the model can show is the *difference*
that header size and header-check time make, everything else held fixed.

## Model

- 3,000 relays. Each dials `peers` others at random (10 by default, about
  20 links per node; Cardano operator guidance targets about 20 active
  peers).
- Five regions with assumed relay shares: Europe 40%, North America east
  25%, west 10%, Asia 15%, Oceania 10%. Assumed one-way latency is 8 ms
  within a region and 35 to 130 ms between regions.
- Assumed uplinks: 20% of relays at 20 Mbit/s, the rest split between
  100 Mbit/s and 1 Gbit/s. Each uplink is one FIFO queue shared by headers
  and bodies.
- Header-first diffusion, as in Ouroboros:
  - A node that has adopted a block sends its header to every peer, one
    copy after another.
  - A peer validates the first copy it receives and asks that announcer
    for the body.
  - The announcer sends the body. The peer validates it (assumed 50 ms
    for a full 90 KB block, 5 ms for an empty one), adopts the block and
    announces it in turn.
- Header-check times: Tesseract's are measured on one core
  (`bench/results/parallel-sync.md`): 0.065 ms anchored, 0.121 ms full hash
  KES. Praos's (0.3 ms) and ML-DSA's (0.15 ms) are assumptions.
- 20 blocks from random origins on one graph, the same for every header
  configuration. The figures are means over blocks of the time until
  50/90/95/99% of relays have adopted the block.

## Empty blocks: the header's own cost

With a 1 KB body nearly all the time is latency, header transfer and
checks, so this isolates what the header costs. Change in p95 against the
Praos row:

| header | base | slow uplinks (50% at 10 Mbit/s) | 5 peers dialled | 20 peers dialled |
| --- | --- | --- | --- | --- |
| Praos today, ~0.9 KB | 460.3 ms | 470.1 ms | 527.8 ms | 425.2 ms |
| Tesseract anchored, 1,598 B | +1.5 ms (+0.3%) | +9.7 ms (+2.1%) | +1.8 ms (+0.3%) | +3.1 ms (+0.7%) |
| Tesseract hash KES, 2,280 B | +4.4 ms (+0.9%) | +20.3 ms (+4.3%) | +4.5 ms (+0.8%) | +7.3 ms (+1.7%) |
| ML-DSA-44 KES, 4,693 B | +15.0 ms (+3.3%) | +53.9 ms (+11.5%) | +11.9 ms (+2.2%) | +19.4 ms (+4.6%) |
| CIP draft estimate, ~6 KB | +19.6 ms (+4.3%) | +68.9 ms (+14.7%) | +15.5 ms (+2.9%) | +26.3 ms (+6.2%) |

The cost grows with header size and with how slow and how busy uplinks are.
It comes from each relay sending a copy to every peer over its uplink, not
from latency: the header fits in one TCP initial window (about 14 KB) at
every size here. Tesseract's anchored header adds about 2 to 10 ms to the
time a block reaches 95% of relays, against a 1-second slot. A 6 KB header
adds 7 to 13 times as much.

## Full 90 KB blocks

| header | base p95 | slow uplinks p95 | 5 peers p95 | 20 peers p95 |
| --- | --- | --- | --- | --- |
| Praos today, ~0.9 KB | 753.2 ms | 1,344.3 ms | 835.9 ms | 808.8 ms |
| Tesseract anchored, 1,598 B | −0.5% | −0.5% | −0.1% | −3.3% |
| Tesseract hash KES, 2,280 B | −0.6% | −0.7% | +0.0% | −5.0% |
| ML-DSA-44 KES, 4,693 B | −0.7% | −1.6% | +0.4% | −9.8% |
| CIP draft estimate, ~6 KB | −0.5% | −2.9% | +0.6% | −12.0% |

Body transfer dominates, and bigger headers come out *faster*. That is an
artefact of the model and is **not** a benefit. In the model a peer fetches
the body from whichever peer announced first. Bigger headers delay
announcements most from slow uplinks, which pushes body requests towards
fast ones. Cardano's block fetch chooses peers by measured performance,
which removes that effect. So with full blocks the model shows no header
cost it can separate from its fetch-peer choice, and the empty-block table
is the bound to use.

## Sensitivity: does the Δ conclusion survive changing the assumptions? (issue #109)

Run 2026-12-09, same build and host as the tables above (release, rustc
1.100.0), same graph and origins (Rng(7)), empty-blocks table only — the
bound to use. The four control columns were re-run and reproduce the tables
above exactly. One assumption varied at a time; `latmul` scales every
inter-region one-way latency, the 8 ms within-region value unchanged.
Δp95 is against the Praos row of the same variant. **Model estimates
[Estimate], not network measurements.**

| variant (one assumption changed) | Praos p95 | Δ 1,598 B | Δ 2,280 B |
| --- | --- | --- | --- |
| control: base | 460.3 ms | +1.5 ms (+0.3%) | +4.4 ms (+0.9%) |
| slow-uplink share 20% → 40% (20 Mbit/s) | 462.8 ms | +2.5 ms (+0.5%) | +7.1 ms (+1.5%) |
| slow uplinks 50% at 10 Mbit/s (table above) | 470.1 ms | +9.7 ms (+2.1%) | +20.3 ms (+4.3%) |
| inter-region latency ×0.5 (17.5–65 ms) | 265.8 ms | +1.3 ms (+0.5%) | +3.8 ms (+1.4%) |
| inter-region latency ×2 (70–260 ms) | 810.0 ms | +1.9 ms (+0.2%) | +5.9 ms (+0.7%) |
| peers dialled 10 → 5 | 527.8 ms | +1.8 ms (+0.3%) | +4.5 ms (+0.8%) |
| peers dialled 10 → 20 | 425.2 ms | +3.1 ms (+0.7%) | +7.3 ms (+1.7%) |

- **The conclusion survives.** The anchored 1,598 B header stays within
  +0.2 to +0.7% of p95 in every variant except the harshest uplink column
  (+2.1%); the 2,280 B hash-KES header stays within +0.7 to +4.3%. The size
  ordering (Praos < anchored < hash KES < ML-DSA-44 < CIP draft) holds in
  all seven columns. Anchored Δ across all variants is 1.3 to 9.7 ms —
  milliseconds of a 1,000 ms slot budget.
- **The uplink mix moves the answer most.** Moving 20 points of relay share
  onto 20 Mbit/s uplinks roughly doubles Δ (4.4 → 7.1 ms at 2,280 B); half
  the relays at 10 Mbit/s multiplies it about 4.6× (→ 20.3 ms).
- **Inter-region latency moves it least.** ×0.5 changes Δ by −0.6 ms
  (4.4 → 3.8), ×2 by +1.5 ms (→ 5.9): Δ is set by uplink serialisation of
  header copies, not by path latency. Δ% moves inversely with the baseline
  (×2: baseline 810 ms, Δ 0.7%).
- Graph density moves Δ modestly (peers 5/20: 4.5/7.3 ms at 2,280 B).

## What this changes in the paper

- The open question "does Δ grow under 1.6 to 2.3 KB headers?" now has an
  estimate. In this model, anchored headers add well under 1% to the time
  a block reaches 95% of relays, and about 2% when half the relays have
  10 Mbit/s uplinks. Δ is counted in 1-second slots, so this is a few
  milliseconds of a budget measured in seconds.
- The sensitivity sweep (issue #109, table above) does not move this
  conclusion: the uplink mix dominates Δ, inter-region latency moves it
  least, and the size ordering holds in every variant.
- It stays an estimate until checked on a real network: Cardano's
  blockperf data or a benchmark cluster with Tesseract headers. The model
  leaves out TCP slow start after idle, packet loss, relay CPU contention,
  and pipelining of header announcements before body validation.
