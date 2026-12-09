# Side-channel review: secret-handling paths

**Scope.** The code-level side-channel review SPEC §12 asked for ("The ML-DSA
crate signs in constant time per attempt, but this has not been reviewed end
to end"). It covers every path in this repo that touches key material: the
hand-written hash KES (`src/hashkes.rs`), the ML-DSA KES (`src/kes.rs`), the
SLH-DSA cold key (`src/block.rs`), the checkpoint store (`src/checkpoint.rs`),
and the forger that holds and rotates the keys (`src/forge.rs`). Issue #83.

**Method.** Reading the code, function by function, against three questions:
does any branch, lookup, or allocation depend on secret material rather than
public values; is secret material erased when it is no longer needed; does
anything secret leave the process. Every finding cites file:line. Labels
follow the repo convention: **Observation** (what the code shows), **Risk**
(a live exposure), **Gap** (a protection that is missing).

**What this review is not.** It is not a measurement study. No cache, power,
EM, or timing measurements were taken; microarchitectural behaviour of the
hash function, the allocator, or the crates is out of scope and untested.
The crates' own constant-time claims (fips204/fips205 0.5.0, Cited in SPEC
§8a) are taken as cited and checked only for whether this repo's call sites
add secret-dependent behaviour around them. They do not (F6, F7).

---

## F1 [Observation] Hash KES signing: control flow is secret-independent

`src/hashkes.rs:107` (`wots_sign`), with `wots_sk` (`:59`), `chain` (`:70`),
`digits` (`:83`), `th` (`:45`).

The signing path branches only on public values:

- `digits(msg)` derives the chain lengths from the header digest, which is
  public input the verifier also computes.
- `chain` iterates `start..start+steps` where `steps` is one of those public
  digits; the loop count never depends on a key.
- Every secret value — the master secret, the per-chain `wots_sk` output, the
  intermediate chain values — is consumed exclusively as input to fixed-shape
  Blake2b calls (`th`, `h`). No secret indexes a table, selects a branch, or
  sizes an allocation. Allocation shapes (`LEN`, `N`) are public constants.

The same holds for the anchored signing entry points: `sign`
(`src/hashkes.rs:452`), `ensure_bottom` (`:424`), and `anchor_at` (`:610`,
which signs a future period's top key deterministically — the comment at
`:607` is accurate: it is not a second use of the one-time key).

**Limitation.** This is a code-level statement about control flow. It is not
a claim that the Blake2b implementation or the allocator is free of
microarchitectural leakage; that was not measured here.

## F2 [Observation] Verification paths carry no secrets

`src/hashkes.rs:479` (`verify`), `:648` (`verify_anchor`), `:663`
(`verify_slot`), `:114` (`wots_pk_from_sig`). Verification consumes only the
public signature, the public message, and the public key. There is no secret
state on any verify path, so there is nothing to leak.

## F3 [Gap] No erasure of secret material anywhere in the repo

A repo-wide search finds no zeroization: no `zeroize` dependency, no
`Zeroize`/`ZeroizeOnDrop` impls, no volatile writes, no explicit overwriting
of secret buffers before drop. Concretely:

- `HashKesSecret::evolve` (`src/hashkes.rs:404`) overwrites `self.chain`
  with the next period's value and drops `self.bottom`. The previous
  period's chain secret is replaced in place; the old bytes remain in the
  struct's memory, in copies the compiler may have made, and in allocator
  memory until reused. Nothing zeroes them.
- `KesSecret::evolve` (`src/kes.rs:100`) has the same shape, and its doc
  comment says "erasing the current one's secret" — the code replaces the
  chain value but does not erase anything. The comment overstates what the
  code does.
- `Forger::rotate_kes` (`src/forge.rs:171`) replaces `self.kes` with a fresh
  key after a compromise or exhaustion; the old key's chain secret is
  dropped, not zeroed. The one path whose stated purpose is responding to a
  secret compromise is the one that leaves the compromised secret in memory.
- Per-signature locals are never zeroed: `period_secret` outputs
  (`src/hashkes.rs:433`, `:438`, `:458`, `:630`, `:635`), the ML-DSA leaf
  secret key (`src/kes.rs:120`), the SLH-DSA cold key while held in
  `ColdKey` (`src/block.rs:21`).
- The forger's resident secrets — KES chain, cold key, Ed25519 signing key,
  iVRF master (`src/forge.rs:18`, `:44`) — live for the process lifetime and
  are dropped unzeroed at shutdown.

**Threat model this exposes:** cold-boot attacks, core dumps, hibernation
files, swap, and allocator reuse handing stale secret bytes to a later
allocation. `docs/threat-model.md` A5 (`:29`, `:291`) lists side channels as
a high-severity class for mobile signers but its mitigation list does not
mention memory erasure; if zeroization is adopted, A5's mitigations should
grow a line.

**Severity here.** For this prototype (research code, local seeds, no real
funds) the practical exposure is low. For any deployment where the process
runs on untrusted or shared hardware, or on a phone, this is the difference
between "secret in memory" and "secret gone from memory". Recorded as a Gap,
not a Risk, at prototype severity.

**Recommendation (DECISION NEEDED — not applied):** add the `zeroize` crate;
implement `ZeroizeOnDrop` for `HashKesSecret`, `KesSecret`, `ColdKey`, and
`Forger`; zero `self.chain` before overwriting it in both `evolve`s. This is
a code change to crypto-adjacent structs and is deliberately not made here;
see the DECISION NEEDED comment on issue #83.

## F4 [Observation] The checkpoint store is clean, and write-ahead is enforced at the call site

- The persisted state is 13 bytes — period and highest signed offset
  (`HashKesState`, `src/hashkes.rs:289`) — and contains no key material.
  Encoding and decoding reject anything out of range (`:314`).
- `CheckpointStore::save` (`src/checkpoint.rs:54`) is write-ahead: temp file
  next to the live one, `sync_all`, then rename. A crash mid-write leaves
  the previous checkpoint intact; this is pinned by a test
  (`src/checkpoint.rs:143`).
- `load` (`:72`) fails loudly on a corrupt or out-of-range file rather than
  restoring a too-early state (test at `:164`).
- The forger persists the checkpoint **before** releasing the signature
  (`src/forge.rs:343`): if the save fails, the header is not returned at
  all. The no-reuse guard (a WOTS+ key never signs twice,
  `src/hashkes.rs:462`) therefore survives restarts, which is the property
  the checkpoint exists for. Restore semantics are pinned by tests
  (`src/hashkes.rs:726`, `:751`).

## F5 [Observation] Checkpoint files get default permissions; the at-rest secret lives outside the repo

`CheckpointStore::save` creates directories and files with default
permissions (`src/checkpoint.rs:55`). The checkpoint contents are low-
sensitivity metadata (period, offset — no key material), so default
permissions are defensible. The secret that must survive a restart is the KES
seed, which `Forger::restore` needs (`src/forge.rs:81`); where that seed is
stored is the caller's responsibility and is outside this repo (in tests and
the simulators the seeds are local). Noted so the boundary is explicit:
this repo persists no secrets, and protects none at rest.

## F6 [Observation] ML-DSA KES call site adds no secret-dependent behaviour; one comment overstates

`KesSecret::sign` (`src/kes.rs:119`) makes a single `try_sign` call per
signature, with no retry loop and no secret-dependent error handling — the
`.expect` at `:122` panics identically whatever the secret state is. fips204
0.5.0 (`Cargo.lock`) has no hedged-signing flag: `try_sign(message, ctx)`
uses OS randomness for the nonce, i.e. standard randomized ML-DSA signing.

The code comment at `src/kes.rs:121` says "Hedged signing: fresh OS
randomness mixed into ML-DSA's nonce." The mechanism described (fresh OS
randomness per signature) is accurate; the word "hedged" is loose — in
fips205's sense (the flag at `src/block.rs:64`) hedging means key material
is mixed into the nonce as well, which fips204 does not do. Wording only;
no behavioural finding.

## F7 [Observation] The cold key signs hedged, and rarely

`ColdKey::issue_opcert` (`src/block.rs:63`) passes `hedged: true` to
fips205 0.5.0's `try_sign` (the trait's third parameter,
`fips205-0.5.0/src/traits.rs:232`, forwards to `try_sign_with_rng` with
`OsRng`). Cold-key signing happens only at opcert issuance — registration
and rotation — so its exposure frequency is low by design, which matches
`docs/threat-model.md:359` (cold keys kept offline/protected). The key is
held in `ColdKey.sk` (`src/block.rs:23`) for the forger's lifetime; its
lack of zeroization is covered by F3.

## F8 [Observation] The forger derives keys from one seed and keeps no seed resident

`Forger::new` (`src/forge.rs:44`) derives the cold key, KES key, Ed25519 key,
and iVRF master from the seed and does not store the seed in the struct. The
seed must be kept by the caller for `restore` after a restart; inside the
process, only the derived secrets are resident (F3 covers their erasure).
The iVRF master (`src/forge.rs:20`) is the root secret of leader election —
in the hash-based iVRF design it is a plain 32-byte value, so it falls under
F3 like everything else; worth naming explicitly because leader-election
secrets are the highest-value target of an eclipse-style adversary.

---

## Summary

| # | Label | Finding |
|---|-------|---------|
| F1 | Observation | Hash KES signing control flow depends only on public values |
| F2 | Observation | Verification paths carry no secrets |
| F3 | Gap | No zeroization of any secret material; `rotate_kes` leaves a compromised key's secret in memory |
| F4 | Observation | Checkpoint store: no key material, atomic, write-ahead enforced at the call site |
| F5 | Observation | Checkpoint files use default permissions; at-rest seed protection is the caller's job |
| F6 | Observation | ML-DSA call site clean; "hedged" comment overstates fips204's randomization |
| F7 | Observation | Cold key signs hedged, rarely |
| F8 | Observation | Forger keeps derived secrets resident, not the seed; iVRF master named |

No Risk findings at prototype severity. One Gap (F3) with a DECISION NEEDED
recommendation. Nothing in this review upgrades or downgrades any claim in
the white paper: the crate constant-time claims remain Cited, and this review
adds no new security claim — it records what the code shows.

**Not reviewed:** microarchitectural/measurement-based analysis (cache,
power, EM, timing) of any component; fips204/fips205 crate internals (taken
as cited); the ed25519-dalek classical path (its constant-time claims are
also Cited; out of PQ scope); allocator behaviour; the simulators' seed
handling (test code, local seeds).