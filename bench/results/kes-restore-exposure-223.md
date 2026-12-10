# Hash-KES restore/rollback exposure of the unwired paths (issue #223)

Measurement only (SPEC §12 anchor Gap follow-up to PR #222). Tree: 05cf337
(origin/main), branch `hermes/kes-restore-exposure-223`. No anchor wiring, no
new mechanism, no claim upgraded.

## Step 1 — inventory (as coded, tree 05cf337)

**Path 1 — Peras vote (`vote::cast`, src/vote.rs:88).**
- Key source: the caller passes `&mut HashKesSecret`; the key material is
  deterministic from a seed via `HashKesSecret::generate(seed, max_periods,
  rounds_per_period)` (src/hashkes.rs:297).
- Consulted before `sign`: in-memory state only — `evolve_to(period)` and the
  `Bottom.last_signed` guard inside `HashKesSecret::sign`
  (src/hashkes.rs:425: refuses `offset <= last_signed`). No `HashKesState`
  checkpoint, no `CheckpointStore`, no `MonotonicAnchor` is consulted:
  `cast`'s signature accepts nothing but the key, committee, seat, round,
  block.
- "Restore" as coded for this path: a fresh `HashKesSecret::generate` from
  the same seed — `bottom: None`, hence `last_signed: None`.
  (`HashKesSecret::restore` and the checkpoint/anchor wiring exist, but only
  `forge.rs`'s `Forger` uses them; nothing on this path calls them.)

**Path 2 — AURA seal (`aura::seal`, src/aura.rs:154).**
- Same shape: bare `&mut HashKesSecret`, key derived via
  `profile::vote_key_seed(.., Protocol::MidnightAura, session)` (module doc,
  src/aura.rs:43-47); guard is the same in-memory `last_signed`; no
  checkpoint/anchor consulted.
- "Restore" as coded: fresh `generate` from the same seal-key seed.
- Prior evidence (tests/aura.rs:159-177, pre-existing): a regenerated key
  from the same seed re-seals an already-released slot successfully
  (`.unwrap()`), and the refusal that test observes is
  `AuraChainState::SlotNotIncreasing` — branch import state, not the key's
  no-reuse guard.

**Path 3 — GRANDPA precommit (`grandpa::sign_precommit`, src/grandpa.rs:229).**
- Delegates to `vote::cast` (src/grandpa.rs:239) — identical guard chain.
  Key via `profile::vote_key_seed(.., Protocol::MidnightPrecommit, set_id)`
  (src/grandpa.rs test fixture pattern).

**Contrast (read-only reference).** `Forger::restored` (src/forge.rs:118)
wires a `CheckpointStore`; `Forger::restored_with_anchor` (src/forge.rs:176)
reserves each position on a `MonotonicAnchor` before `kes.sign` and fails
closed when the anchor refuses or is unavailable (src/forge.rs:524-538).
None of the three paths above has either defense. This matches the SPEC §12
limits sentence: "vote, AURA, and GRANDPA hash-KES keys are not wired to an
anchor".

## Step 1 model (frozen BEFORE coding)

For each path, with K1 = key generated from seed S, signing message M1 at
(period P, offset O):

1. K1 signs M1 at (P, O) → **released** (`Some`).
2. Control (same live key): K1 signs a different message M2 at the same
   (P, O) → **refused** (`None`) — the in-memory guard works in-process.
3. Restore as coded: K2 = fresh `generate` from the same seed S. K2 signs
   M2 at the same (P, O) → **predicted RELEASED** (`Some`): K2's
   `last_signed` is `None`, so the guard cannot fire.
4. Both signatures verify under the path's real verifier:
   - Vote: `verify_vote(c, R, B1, v1)` and `verify_vote(c, R, B2, v2)`
     (same round R, different blocks) → **predicted both true**.
   - AURA: `hashkes::verify_and_anchor` on the authority key for both full
     seals → **predicted both true**; via `AuraChainState::check_header`, a
     second seal for the same slot on the same branch is refused
     (`SlotNotIncreasing` — branch defense, not key reuse), while on a fresh
     branch state the re-signed full seal is **predicted accepted**.
   - GRANDPA: both precommits (same round, different targets → different
     signed points) **predicted released**; each verifies through the exact
     closure `GrandpaJustification::verify` uses
     (`vote::verify_vote` against the committee at the precommit point) →
     **predicted both true**.

Net prediction: all three paths release a re-sign at an already-released
(P, O) after a seed-only restore, and both signatures verify — pinning the
SPEC §12 "not wired to an anchor" exposure at the key-reuse level. The Gap
stays a Gap: measurement only, no wiring adopted in this packet.

## Step 2 — test + observed run

(to be appended from the run itself)