# Phones, CPUs, GPUs, and "AI attacks"

## Does GPU hardware make a chain more quantum resistant?

**No.** Quantum resistance comes entirely from the cryptography. A chain is safe
from a quantum attacker when its signatures, leader election and hashes rest on
problems that quantum computers can't solve efficiently (lattices and hash
functions here). What hardware the honest nodes run makes no difference to
that. A GPU running Ed25519 is exactly as breakable as a phone running Ed25519.

Making GPUs matter would mean adding GPU-favouring **work** (proof of work).
That would hurt this design:

- **Centralisation.** Work that favours GPUs favours whoever owns the most GPUs:
  data centres and mining farms. Cardano's proof of stake exists partly to avoid that.
- **No quantum gain.** Grover's algorithm speeds up hash-based proof of work only
  quadratically, so PoW is not weaker under quantum attack, but it is not
  stronger either. It just adds energy cost.
- **Incompatibility.** Cardano and Midnight are proof-of-stake chains. A PoW
  component would be a different consensus protocol.

## Where each kind of device does fit

| Device | Best role | Why |
|---|---|---|
| **Phone** | Light client: verify headers and finality | Validating a Tesseract header is ~20 hashes plus one ML-DSA verify, about 0.1 ms on a server core and a few ms on a phone. Phones can check the chain themselves instead of trusting a server. |
| **CPU** | Block production (stake pools) | Signing is under 1 ms. Building an epoch's iVRF commitment is about 230 ms once every 5 days. Any modern CPU is plenty. |
| **GPU** | Optional batch verification at relays and indexers | Verifying thousands of ML-DSA signatures during chain sync is parallel work. A GPU speeds up sync, but it is an optimisation, not a security property. |

So the design goal is **hardware neutrality**: a phone should be able to
verify, any CPU should be able to produce blocks, and nothing should give an
advantage to whoever owns the most specialised hardware.

## What "AI attack resistance" can mean

AI does not break cryptography. ML models don't help invert hashes or solve
lattice problems. What AI can do is make known attacks cheaper and better
targeted. Concretely:

| AI-assisted attack | Defence in Tesseract |
|---|---|
| Predicting the next leader and knocking them offline (targeted DoS) | **Private leader election.** The iVRF reveals a leader only when they publish their block. |
| Searching for a favourable randomness nonce (grinding) | iVRF commitments are fixed before the nonce exists (SPEC rule 7.1), so a pool can't search over its own keys. Grinding the nonce itself (choosing which blocks to publish before the cutoff) is still possible, exactly as in Praos, and needs a PQ-sound anti-grinding measure (threat model Q5, A3). |
| Searching for protocol and implementation bugs | Small, spec-first code, a written validity rule for every check, and tests for each rejection path. Next: fuzzing and an external audit. |
| Learning keys from timing or power side channels | Hash-based signing by default (WOTS+ chain lengths depend only on the public message digest); constant-time ML-DSA where it is used. An end-to-end review is still to do. |
| Network-level eclipse attacks run by automated agents | Out of scope for consensus. Needs peer-selection hardening in the node. |
