# Finality evidence for Midnight and Cardano with post-quantum votes

Measured 2026-12-09 on this VM (Intel Xeon, shared, release build) at
main 165ef39 plus this change:

    cargo run --release --example chains

Two chain profiles, each built, signed and verified with the real code:

- **Midnight: GRANDPA justifications** (`src/grandpa.rs`). The round, a
  commit (target, signed precommits) and `votes_ancestries` in
  Substrate's header format (SCALE-encoded, BLAKE2b-256), with each
  precommit a hash-KES vote bound to Midnight's chain id, the authority
  set id and the round. Verification follows Substrate's
  `verify_with_voter_set`: set id, target, known voters at most once,
  signatures, ancestry with heights through the shipped headers, the
  `total - (total - 1) / 3` threshold, and no unused or duplicate headers.
- **Cardano: Peras certificates** (`src/peras.rs`). Votes for one block
  point in one round, bound to Cardano's chain id and the Peras tag,
  with Peras's 3/4 quorum checked exactly, or a Telescope certificate
  proving that more than `n_f` equal-weight seats voted.
- **Shared operators** (`src/profile.rs`). Midnight's producers include
  Cardano stake pool operators. Every vote signs a point bound to its
  chain and protocol, and every (chain, protocol, key epoch) gets its own
  vote key from the operator's master secret, so no one-time key ever
  signs for two protocols (a WOTS+ key that signs two messages can be
  forged). GRANDPA prevotes and precommits get separate keys too.

```
hash-KES vote keys: 1024 rounds/period x 64 periods

Midnight GRANDPA justification (precommits from the threshold; 2/3 of them for the target, 1/3 for its child, so one header ships)
Substrate header with an AURA slot and an ML-DSA-44 seal: 2542 B (Ed25519 seal: 186 B)
| authorities | threshold | Ed25519 today (arithmetic) | ML-DSA-44 as Substrate carries it (arithmetic) | hash-KES full (measured) | hash-KES short (measured) | verify full | verify short |
|---|---|---|---|---|---|---|---|
| 10 | 7 | 1174 | 28982 | 12714 | 7940 | 759.94µs | 396.29µs |
| 30 | 21 | 3022 | 81734 | 32930 | 18608 | 2.33ms | 1.22ms |
| 100 | 67 | 9094 | 255062 | 99354 | 53660 | 7.25ms | 3.76ms |
short precommits need each authority's period anchor (694 B) registered once per 1024 rounds

Cardano Peras certificate, 500 equal-weight seats (keygen 3.8s)
| form | proves | size B | verify |
|---|---|---|---|
| Ed25519 votes (arithmetic) | 375 of 500 voted | 25550 | |
| ML-DSA-44 votes (arithmetic) | 375 of 500 voted | 909050 | |
| hash-KES votes | 375 of 500 voted | 528050 | 57.4ms |
| hash-KES short votes | 375 of 500 voted | 272300 | 22.7ms |
| Telescope, hash-KES votes (u 228, prove 6.7ms) | more than 250 of 500 voted, 2^-128 | 248316 | 19.2ms |
| Telescope, hash-KES short votes | more than 250 of 500 voted, 2^-128 | 128284 | 9.8ms |
| Telescope, hash-KES votes (u 413, prove 188.5ms) | more than 300 of 500 voted, 2^-128 | 355694 | 27.4ms |
| Telescope, hash-KES short votes | more than 300 of 500 voted, 2^-128 | 183830 | 13.9ms |
```

How to read it:

- **Midnight.** Hash-KES precommits make a 100-authority justification
  99 KB (full) or 54 KB (short), against 255 KB if ML-DSA-44 replaced
  Ed25519 inside Substrate's `SignedPrecommit`, which carries each
  authority's public key (1,312 B) with its signature (2,420 B). The
  Ed25519 justification today is 9 KB: post-quantum precommits cost about
  6x (short) to 11x (full). One header ships per justification here
  (the ML-DSA-sealed header is 2,542 B); `finality-desc.md` measures
  how many ship in practice (0.02 to 1.29 per finalization). Verification
  takes 4 to 7 ms at 100 authorities.
- **Cardano.** A 500-seat Peras certificate is 528 KB with full votes and
  272 KB with short votes. Telescope compresses it to 128 KB (short votes)
  if Peras's safety argument can work with "more than 250 of 500 voted"
  instead of "375 of 500 voted"; at "more than 300" it is 184 KB. The
  classical baselines are 25.6 KB of individual Ed25519 votes, and the
  7 to 10 kB BLS certificates of Peras's preliminary design
  (`docs/vote-aggregation.md`), which a quantum computer can forge.
- **The gap is the committee.** Midnight's authority set is small, so
  shipping every precommit is affordable. Cardano's Peras committee is
  large, so it needs either short votes plus Telescope at a weaker
  threshold or a better aggregate.

Labels: Measured sizes and verify times of real objects on one VM.
Classical and ML-DSA rows are arithmetic from published sizes. The
Substrate encoding matches parity-scale-codec's compact test vectors and
BLAKE2b-256's empty-input vector but has not been checked against headers
from a running Midnight node. Which `n_f` Peras's safety needs is a Gap
(SPEC §12). Neither profile is a Cardano or Midnight specification.
