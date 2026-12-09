# Post-quantum AURA block seals for Midnight

Measured 2026-12-09 on this VM (Intel Xeon, shared, release build) at
main e8d62ec plus this change:

    cargo run --release --example aura

Midnight's blocks are authored by AURA: slot `s` belongs to authority
`s mod n`, the header carries the slot in an `aura` pre-runtime digest,
and the author's sr25519 signature over the header's pre-hash is the last
digest item, the seal. A quantum computer that forges sr25519 can author
any slot. `src/aura.rs` replaces the seal with a hash-KES signature and
keeps Substrate's checks (`sc-consensus-aura`'s `check_header`): the seal
is the last digest item and is popped before hashing, exactly one AURA
slot digest, the slot not ahead of the clock beyond the allowed drift and
above the parent's, and the slot's author by `slot mod n`.

- **The key position comes from the author's turn**, not the slot: an
  author's turn `t = (slot - first_slot) / n` picks period
  `t / turns_per_period` and one-time key `t mod turns_per_period`. So a
  key of 64 periods of 1,024 turns lasts 65,536 of the author's blocks,
  whatever `n` is, and signs each turn once: a second block for the same
  slot (AURA equivocation) is refused by the key.
- **The seal signs a point bound to Midnight's chain id and the AURA tag**
  (`profile::Protocol::MidnightAura`), so it cannot be replayed on another
  chain or as a GRANDPA vote, and the key comes from its own
  (chain, protocol, epoch) seed.
- **Anchored seals (SPEC §7b).** An author's first block of a period on a
  branch carries the full hash-KES signature, which proves the period's
  anchor; the branch records it, and the author's other blocks of the
  period carry only the per-turn half. Each header has one valid form per
  branch: a full seal once the anchor is on the branch is refused
  (`AnchorAlreadyOnChain`), a short one before is refused (`NoAnchor`).
  The anchor lives in the branch's AURA state, so it needs no
  registration transaction and no gossip.

```
hash-KES AURA keys: 1024 turns/period x 64 periods, 6 s slots

keygen 10.9 ms; evolve 0.00 ms; first signature of a period builds its 1024-leaf tree: 153 ms (once per period, can run ahead of the turn)

| header seal | header B | seal and check |
|---|---|---|
| sr25519 / Ed25519 today (64 B, arithmetic) | 186 | |
| ML-DSA-44 (2,420 B, arithmetic) | 2542 | |
| hash-KES full: an author's first block of a period on a branch (measured) | 1527 | sign 120 ms with the tree build, check 126 µs |
| hash-KES short: every other block (measured) | 845 | sign 58 µs, check 56 µs |
| hash-KES average, one full per 1024 of an author's blocks | 846 | |

header bytes per day over sr25519 seals (14400 blocks, 14.1 full seals): hash-KES +9.5 MB, ML-DSA-44 +33.9 MB

| authorities | an author's turn every | KES period | key lifetime |
|---|---|---|---|
| 10 | 60 s | 17.1 h | 46 days |
| 30 | 180 s | 51.2 h | 137 days |
| 100 | 600 s | 170.7 h | 455 days |
```

How to read it:

- **Size.** A sealed header is 845 B, against 186 B with sr25519 today
  and 2,542 B with ML-DSA-44: a third of ML-DSA-44's size, and 4.5x
  today's. Full seals are one in 1,024 of an author's blocks, so the
  average is 846 B. At one block per 6 s slot that is 9.5 MB a day of
  extra header bytes, against 34 MB a day for ML-DSA-44.
- **Time.** Checking a seal takes 56 µs (short) or 126 µs (full), well
  inside a 6 s slot. Sealing takes 58 µs, except the first block of a
  period, whose signature first builds that period's 1,024-leaf tree
  (120 to 150 ms here). The author knows its turns in advance (AURA's
  schedule is public), so a node can build the tree ahead of its turn;
  `src/aura.rs` builds it on demand.
- **Key lifetime.** With 64 periods of 1,024 turns the key outlasts
  Midnight's sessions at every committee size above; a key is per
  (chain, protocol, epoch), so each session's authority set registers
  fresh keys anyway.

Labels: Measured sizes and times of real headers on one VM, built and
checked with the real code. The sr25519 and ML-DSA-44 rows are
arithmetic: the same header with a seal of the published signature
length. The Substrate encoding matches parity-scale-codec's compact test
vectors and BLAKE2b-256's empty-input vector but has not been checked
against headers from a Midnight node; the AURA rules follow
`sc-consensus-aura` as documented, without running it. Midnight's real
session length and slot duration are assumptions here (6 s slots).
