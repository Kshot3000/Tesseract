# Sampled committees for the Leios PQ certificate — costing (issue #598, Track B2)

Desk computation; no new bench was run. Reproduce with
`python3 scripts/cert_sampled.py` (exact binomial tails; the script
asserts the envelope bound). Research/test only: no fees, no real
funds, no mainnet.

## Inputs

- w=256 short vote **454 B** and framing overhead **642 B** (900-seat
  scale): Derived in Track B1 (`bench/results/leios-cert-w256.md`,
  PR #600) from Measured data on main (`leios-cert-scales.md`,
  `wots-w256.md`). B1 is not yet merged; if its figures change, this
  table must be recomputed.
- Modelled Leios payload capacity **85,791 B**: `docs/leios-envelope.md`.
- Full-committee w=256 Telescope at 900 seats: **123,222 B** (B1) —
  the gap this sub-track tries to close.

## Model (Conjectured — read before the numbers)

A committee of **s** seats is sampled from the full committee; only
sampled seats vote into the certificate, which carries at most s
distinct short votes (worst case costed here: every sampled seat
votes), so size ≤ s × 454 + 642 B. Quorum q = ⌈2s/3⌉. Two failure
events, with X ~ Binomial(s, f) for adversarial seat fraction f:

- **forge** — the adversary alone reaches quorum: X ≥ q. A forged
  certificate exists.
- **compose** — the adversary reaches one third of the sample:
  X ≥ ⌈s/3⌉. The BFT composition assumption fails for that sample;
  equivalently the honest sampled seats can fall below quorum, so
  this is also the liveness-failure event.

The binomial model is **Conjectured**, not Proven: real sampling is
stake-weighted (this costing keeps B1's head-count proxy), without
replacement (binomial tails are the standard conservative stand-in;
the finite-population correction is small at these scales and does
not change any conclusion below), and driven by epoch randomness
whose post-quantum security is exactly the iVRF Gap — assumption 4
(QROM) and assumption 5 (nonce grinding) in `docs/ouroboros-pq.md`
§4.6 / issue #593. If the adversary can bias the sample, none of the
probabilities below hold. Adaptive corruption after the sample is
revealed is also outside this model (Gap).

## Results (Derived from the inputs under the Conjectured model)

| s | q | worst-case cert | headroom vs 85,791 B | log₂ P(forge) at f = .20 / .25 / ⅓ | log₂ P(compose) at f = .20 / .25 / ⅓ |
|---|---|---|---|---|---|
| 48 | 32 | 22,434 B | +63,357 B | −38.2 / −29.4 / −18.7 | −5.6 / −3.0 / −0.9 |
| 72 | 48 | 33,330 B | +52,461 B | −56.2 / −42.9 / −26.9 | −7.5 / −3.8 / −0.9 |
| 96 | 64 | 44,226 B | +41,565 B | −74.1 / −56.4 / −35.1 | −9.4 / −4.6 / −0.9 |
| 120 | 80 | 55,122 B | +30,669 B | −91.9 / −69.8 / −43.3 | −11.2 / −5.3 / −0.9 |
| 150 | 100 | 68,742 B | +17,049 B | −114.2 / −86.6 / −53.5 | −13.5 / −6.2 / −0.9 |
| 180 | 120 | 82,362 B | +3,429 B | −136.5 / −103.3 / −63.6 | −15.7 / −7.1 / −0.9 |
| 187 | 125 | 85,540 B | +251 B | −142.6 / −108.1 / −66.6 | −16.9 / −7.7 / −1.0 |

The envelope holds at most **187 sampled seats** in the worst case
((85,791 − 642) / 454 ≈ 187.6). The smallest sample whose forgery
probability at f = ⅓ is ≤ 2⁻⁴⁰ is **s = 107** (worst-case cert
49,220 B).

## Verdict — fits on size and forgery; composition is the Gap

- **Size: fits.** Any s ≤ 187 fits the modelled envelope in the
  worst case, with real headroom from s ≤ 180 down.
- **Forgery: strong.** At s = 180 an adversary holding a full third
  of seats forges a certificate with probability ≈ 2⁻⁶³·⁶ per
  sample under the model; at f = 0.25 it is ≈ 2⁻¹⁰³·³. Unforgeability
  is not the weak side of sampling.
- **Composition: does not hold at BFT margins (Gap).** P(compose)
  barely moves with s, because it is a deviation *at the mean*, not
  in the far tail: at f = ⅓ the adversary is expected to hold a
  third of any sample, so the event sits near 2⁻⁰·⁹ (≈ 54%) at every
  size. Even at f = 0.25 it is ≈ 2⁻⁷·¹ (≈ 0.7%) per sample at
  s = 180 — and certificates are produced repeatedly, so a per-sample
  rate of 0.7% is a routine occurrence over a chain's lifetime, not
  a cryptographic rarity. At f = 0.20 it is ≈ 2⁻¹⁵·⁷ (≈ 1.9 × 10⁻⁵)
  per sample: rare per sample, still expected many times over
  10⁵–10⁶ samples.

So sampling trades the full committee's deterministic composition
for a probabilistic one, and the probability that matters (compose)
does not improve with sample size anywhere near as fast as the one
that doesn't (forge). **A sampled committee is therefore not, by
itself, a defensible drop-in replacement for the full-committee
certificate at adversarial fractions near the BFT bound.** It
becomes defensible only with an additional argument this note does
not supply — for example that a compose-failed sample degrades to a
liveness stall (honest seats withhold, no conflicting certificate
can be forged, per the forge row) rather than a safety break, with
recovery by re-sampling. That argument is plausible from the forge
numbers but is **Conjectured** here: it depends on the voting rule's
behaviour under a ≥⅓-adversarial sample, which has not been modelled
or simulated in this repo (Gap).

## Limits

- Head-count proxy and every limit in `leios-cert-scales.md`
  (stake weighting, completeness scope, KES round semantics) apply
  unchanged; stake-weighted sampling changes the effective f per
  sample and is unmodelled (Gap).
- Worst-case size assumes every sampled seat's vote is carried
  distinctly; a Telescope-style aggregate over the sample could
  carry fewer, which would relax the 187 bound — uncomputed here.
- No sampled certificate was built, timed, or simulated. The next
  evidence step is a simulation of the voting rule under
  compose-failed samples (safety vs stall), not more size arithmetic.
