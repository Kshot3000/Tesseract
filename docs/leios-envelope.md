# Linear Leios certificate sizing and schedule checks

**Gap** — Research model for [#514](https://github.com/Kshot3000/Tesseract/issues/514).
No ledger integration, proof validation, economic rules or adoption decision.
No STARK or Falcon proof has been produced by this model. Run from the repository root.

```sh
python3 scripts/leios_envelope.py --reserve 4096 --epoch 700 --proof 85000 85791 85792 87040 150000
python3 -m unittest discover -s scripts -p 'test_leios_envelope.py' -v
```

## Byte accounting

**Cited** — [CIP shape](https://github.com/cardano-foundation/CIPs/blob/69fa4808e71479ba034caa2a29c6444ab558d221/CIP-0164/README.md#L3465-L3503),
[example parameters](https://github.com/cardano-foundation/CIPs/blob/69fa4808e71479ba034caa2a29c6444ab558d221/CIP-0164/README.md#L2525-L2529) and
[trace configuration](https://github.com/input-output-hk/ouroboros-leios/blob/695a34109b2d517f86d2ee0f9a0afe65d857212a/leios-trace-hs/src/LeiosConfig.hs#L194). The pair model uses an array of
two byte strings. The BLS baseline at 900 seats is a 113-byte bitmap and a
48-byte signature plus five bytes of framing. Other payloads in that pair
are hypothetical. The CIP does not specify these PQ encodings.

**Conjectured** — To compare alternatives, assume a 90,112-byte RB body with
4,096 bytes reserved for all other body data. The reserve is illustrative.
The draft profile models six integer keys (0 through 5), a 32-byte hash,
epoch 700, a 113-byte bitmap, null or a 28-byte ID, a 29-byte account
and a proof byte string of 65,536 through 204,800 bytes. All CBOR lengths
use shortest definite encodings. The ID and account fields are opaque
lengths only. No registration or transfer occurs. The header is outside
this budget. Recompute with actual non-certificate bytes for each fixture.

**Proven** — Conditional on these inputs, the payload limit is the body
minus reserve minus encoded overhead. In this range the proof length
header takes five bytes. The draft with ID uses 7 + 34 + 3 + 115 + 30 +
31 + 5 = 225 overhead bytes. Positive margins mean room remains.

| Envelope | Maximum payload in bytes | Margin at 85,000 B | Margin at 85 KiB |
|---|---:|---:|---:|
| Pair | 85,895 | +895 | −1,145 |
| Draft with null | 85,820 | +820 | −1,220 |
| Draft with ID | 85,791 | +791 | −1,249 |

**Proven** — The draft with ID at a 150,000-byte payload exceeds this
scenario by 64,209 bytes. Even a zero reserve cannot accommodate that
payload. A size estimate for the complete certificate must be compared
directly with remaining body space. Adding this framing to an already
framed estimate would double count it.

## Protocol checks separate from serialization

**Cited** — [Vote and certificate binding](https://github.com/cardano-foundation/CIPs/blob/69fa4808e71479ba034caa2a29c6444ab558d221/CIP-0164/README.md#L3486-L3505)
requires the announcing RB header hash. An EB hash alone does not identify
the required signed message. [Inclusion](https://github.com/cardano-foundation/CIPs/blob/69fa4808e71479ba034caa2a29c6444ab558d221/CIP-0164/README.md#L391-L421)
also requires a pending announcement on the selected chain, a same-epoch
successor, sufficient elapsed slots, and the certificate/transaction choice.

**Proven** — The weight helper follows the [displayed inequality](https://github.com/cardano-foundation/CIPs/blob/69fa4808e71479ba034caa2a29c6444ab558d221/CIP-0164/README.md#L373-L380).
For positive denominator d and total active stake T, integer signed stake
meets fraction n/d exactly when it reaches ceil(nT/d). A bitmap selects
MSB-first from an already ordered snapshot. The model rejects nonzero
unused low bits as a local canonicalization rule. It assumes distinct,
eligible, authenticated seats. It cannot establish those assumptions.

**Proven** — For one-second slots and the example durations, the first
eligible offset is ceil((3×1000 + 4000 + 7000)/1000) = 14. Inclusive
comparison through first + 1 admits both offsets 14 and 15. The optional
draft timing model instead uses half-open windows of one slot each,
giving primary at 14, standby at 15 and fallback from 16 only while the
announcement is pending in the same epoch. These tiers are outside the CIP.
The minimum inclusion delay is not a guaranteed post-quorum proving budget.

## What an implementation still needs

**Gap** — Treat a missing verifier as unavailable. Never substitute a
constant successful result. Bind the verified announcement to the
ledger-selected predecessor and its epoch snapshot. Require actual
signature evidence, unique seat mapping, key availability, canonical
serialization, and negative integration tests before any acceptance path.
A deterministic list of the first registered IDs does not implement
weighted rotation. This model does not choose provers.

**Cited** — [Aerie batch rules](https://github.com/a16z/aerie/blob/49b6c212c209286c536196f53618823ffdf0e899/README.md#L154-L163) distinguish
padded batches and salt modes. Its [signer caveats](https://github.com/a16z/aerie/blob/49b6c212c209286c536196f53618823ffdf0e899/README.md#L59-L70)
exclude assuming a production common-salt signer. Keep ordinary per-record
salts as a separate experimental profile.

**Gap** — For each candidate record the pinned implementation, actual
signer count and stake coverage, full serialized payload, total encoded
body, remaining bytes, vote traffic, and timing from quorum to readiness.
Measure proving and verification separately on the stated hardware.
Do not infer a 900-signer result from another batch or substitute
committee size for signer count. See [#515](https://github.com/Kshot3000/Tesseract/issues/515)
for the separate Telescope measurements.
