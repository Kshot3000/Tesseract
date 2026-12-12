# Post-quantum vote certificates

Status: design note, 2026-12-08. This note picks the route Tesseract takes for
the open problem in `docs/signature-choice.md`: unaggregated post-quantum vote
certificates are far too large. Figures marked *estimate* are worked out here
from published numbers. They are not measurements.

## The problem

Peras (Cardano's fast-settlement layer) and GRANDPA (Midnight's finality
gadget) both finalise blocks with committee votes. A certificate is the set of
votes that proves a quorum signed. Today that is cheap because BLS signatures
aggregate into one 96-byte value. The preliminary Peras design puts
certificates at 7 to 10 kB, with a 500 to 1,000 seat committee and a 75%
quorum ([Peras design][peras]). No standardised post-quantum signature
aggregates like BLS. Every candidate route has a cost.

Baseline (*estimate*): a Tesseract vote signed with the hash-based KES is a
1,516-byte KES signature plus about 100 bytes of vote data, so roughly 1.6 kB.
A 500-seat committee at 75% quorum needs 375 votes, which comes to **about
600 kB per certificate**. The ML-DSA figure in `signature-choice.md` (887 KiB
for 500 voters) is the same problem with a larger signature.

## Candidate routes

| Route | Certificate size | New assumptions | Maturity |
|---|---|---|---|
| A. All votes (baseline) | ~600 kB (*est.*) | none | ready |
| B. ALBA certificate over hash-KES votes | 185–260 kB measured (Telescope, 500 seats) | random oracle only | paper + reference code |
| C. Hash signatures + STARK aggregation | 128–377 KiB measured | hash-based proof system, SNARK-friendly hash | Ethereum devnets |
| D. Lattice synchronized multisignature (Chipmunk, Lemur) | ~190–240 kB at 1,024 signers, 128-bit (*cited*, see below) | Module-SIS / MLWE; Lemur adds Dual Hint-MLWE | research code, not audited |
| E. Lattice synchronous signatures (Boneh–Chen–Datta 2026) | independent of lifetime | lattice **+ trusted setup** | paper |
| F. QUASI quorum attestation | not comparable — see "QUASI spike" below | hash only, no setup | papers (Nov–Dec 2026) |

**B. ALBA (Approximate Lower Bound Arguments).** ALBA lets an aggregator prove
"at least n_p valid votes exist" by revealing only a small, hash-selected
subset of them, under the random-oracle model alone ([ePrint 2023/1655][alba]).
The weighted Telescope construction at 128-bit security reveals 139 votes for
a 66/33 honest-to-adversary ratio, or 70 votes for 80/20 (paper, Figure 1).
That works out to 139 × 1.6 kB ≈ 225 kB, or 70 × 1.6 kB ≈ 112 kB. The votes
are ordinary Tesseract hash-KES signatures, so nothing new has to be trusted.
ALBA comes from the same research group as Peras and Mithril, and the ALBA
paper notes that its analysis applies to Mithril.

**C. STARK aggregation.** This is the route Ethereum is taking. Validators sign
with an XMSS variant ([ePrint 2025/055][dkkw]), and an aggregator proves in a
hash-based proof system that all signatures verified. Reported devnet numbers
are 128–377 KiB proofs, about 7 s to aggregate 10,000 signatures on an Apple
M4 Max, and ~2.5 kB per signature ([survey][lean]). These figures are
self-reported from a development branch. The catch for Tesseract is the hash.
Proving Blake2b inside a STARK is expensive, so signatures would need a
proof-friendly hash, and the survey records that Ethereum moved away from
Poseidon in August 2026. For a 500-seat committee the proof is no smaller than
route B, and the aggregator does far more work.

**D. Lattice synchronized multisignatures.** Chipmunk ([ePrint 2023/1820][chip])
and Squirrel aggregate signatures that share a time step, which is exactly
Tesseract's slot-indexed KES model. The earlier version of this note quoted
about 20 kB at 1,024 signers from a survey ([Lie & Marsh 2026][sei], Table 4).
That figure does not hold up. The survey labels its table "indicative" and gives
no parameter set for it, and the primary sources disagree with it by an order of
magnitude (settled 2026-12-09, see "Lattice spike" below).

**E. Boneh–Chen–Datta** ([ePrint 2026/2121][bcd]) removes Chipmunk's Merkle path
and supports threshold signing, but it needs a one-time trusted setup. A
setup ceremony is a single point of failure that Cardano's design has avoided
so far. **Rejected for Tesseract** unless the setup can be removed.

## Decision

1. **Ship route B: Telescope certificates over short votes.** Votes are
   hash-KES signatures over `domain || scheme_id || round || block point`, and
   certificates are ALBA Telescope proofs (`src/vote.rs`). Each seat registers
   a period anchor once per KES period, so a vote carries only its 726-byte
   slot half. This needs only hash functions and reuses the KES Tesseract
   already has. Measured at 500 seats with realistic assurance: 134 kB against
   634 kB for all 450 full votes, verified in 10 ms. That is smaller than the
   best cited lattice figure (~190 kB). Without anchors the certificate is
   252–260 kB. The earlier "3 to 5 times" estimate assumed a wider honest
   margin than finality allows (see the measured section). Choose the
   committee size and quorum margin together with `n_f`: a wider margin still
   shrinks the proof sharply.
2. **Research track D.** At verified 128-bit parameters, lattice synchronized
   multisignatures are no smaller than route B's measured Telescope over short
   votes (~190 kB at 1,024 signers against 134 kB at 500), and about 1.35
   times smaller than Telescope over full votes; not 10 to 30 times (see "Lattice spike"). Their real advantage is an exact
   quorum, with no `n_p`/`n_f` gap. Revisit Lemur once its parameters have
   outside review and its code is audited. Because these schemes are
   slot-indexed like the KES, they would slot in as a new `scheme_id`, not as a
   redesign.
3. **Keep C as an optional compression layer, not the base.** A STARK over the
   route B certificate could later compress it for light clients and bridges.
   That is the honest role for GPUs here: they make *proving* faster, while
   security still comes from the hash function.
4. **Do not adopt E** while it needs a trusted setup.

## Measured: lottery and Telescope certificates (2026-12-09)

`src/vote.rs` implements the vote type: a hash-KES signature over
`domain || scheme id || round || block`, one KES slot per round, so the
one-time-key guard refuses a second vote in a round. On top of it are two ALBA
certificates (ePrint 2023/1655):

- the *simple lottery with retries*: reveal `u` votes that win a hash lottery;
- *Telescope* (the paper's §3): a chain of `u` seat references, each seat's
  hash bin fixed by a hash of the chain so far, ending in a final filter.
  Seats may repeat in the chain, and each distinct vote is sent once.

Both key their hashes by **seat index, never by signature bytes**. A malicious
seat can reuse its own one-time keys to make many valid votes for one round. If
the signature were hashed, it could keep whichever variant wins and so buy
extra lottery tickets, breaking the `n_f` bound. The first lottery version
(earlier the same day) had this flaw. `tests::lottery_ignores_signature_bytes`
pins the fix.

Parameters are chosen at 128-bit soundness and 2^-40 honest failure. The
lottery uses exact binomial tails. Telescope's soundness uses the union bound
`starts * q * (n_f/n_p)^u`, and its completeness uses a branching-process
model, which `tests::telescope_model_matches` checks against the real search
over 4,000 rounds. Votes are 1,408 B (1,024 rounds per KES period). Telescope
byte counts come from the real search over 20 rounds, with mean distinct
votes. Raw output: `bench/results/vote-cert.md`
(`cargo run --release --example certs`, one shared Xeon core).

| Honest votes `n_p` | No cert at or below `n_f` | All `n_p` votes | Lottery | Telescope |
|---|---|---|---|---|
| 450 | 350 | 634 kB | 482 kB | 355 kB |
| 450 | 300 | 634 kB | 376 kB | 252 kB |
| 450 | 250 | 634 kB | 280 kB | 185 kB |
| 375 | 125 | 528 kB | 134 kB | 107 kB |

Real 500-seat run (`n_p` = 450, `n_f` = 300): the Telescope cert is 259,532 B
(228 chain links, 184 distinct votes), proves in 9 ms and verifies in 20 ms.
The lottery cert is 375,940 B and verifies in 29 ms. The 375-vote full cert is
528,000 B and verifies in 42 ms.

**What a certificate proves.** It shows that *more than `n_f`* valid votes
existed, not that `n_p` did. To assure `h` honest votes against `a`
adversarial seats, set `n_f = h + a - 1`. That narrows the gap, and the
earlier 3–5 times estimate holds only for gaps too wide to be useful for
finality. Soundness is per (round, block): an adversary that tries `B`
candidate blocks gets at most `B` times the error, so 128 bits leaves
2^-64 even at 2^64 tries.

Label: Measured (sizes, times, model check); Proven only in the sense of the
union-bound argument in the `vote.rs` doc comment, not machine-checked.

## The 500-seat map: what `> n_f` guarantees against the exact 3/4 quorum (issue #145)

Status: design note, 2026-12-10. Labels and arithmetic only — no `n_f`, no
committee size and no Telescope adoption for Peras is taken here; choosing
any of them is a protocol decision (DECISION NEEDED, SPEC §8a/§12).
Equal-weight seats throughout; stake-weighted committees are kept distinct
and left as Gaps at the end.

### What the exact certificate buys

The exact certificate (`PerasCert`, `src/peras.rs`) proves that at least 3/4
of committee weight voted for one exact block point in one round: every
signature is checked against `vote_point(chain, round, point)` — bound to the
chain id, the protocol tag, the round, the slot and the header hash — and the
weight check is exact (`weight * 4 >= total * 3`, i.e. ≥ 3/4; 375 at 500
seats). That is one seat weaker than CIP-0140's literal parameter constraint
τ > 3n/4 at n = 500 (τ ≥ 376); the arithmetic below maps the repo's exact
form, not a CIP-conformant threshold.
Measured at 500 equal-weight seats: 528,050 B full, 272,300 B short
(`bench/results/chains.md`).

Three parts of Peras's safety and weight arguments use the quorum *size*
itself, not merely that a certificate exists (all Cited):

1. **Uniqueness — at most one certificate per round.** "For every Peras
   round, there is at most one block that has a valid certificate in that
   round. This assumption is justified by an appropriate parameterization of
   perasQuorumThreshold and perasTargetCommitteeSize, such that an adversary
   never attains sufficient weight in the committee to equivocate
   certificates" (design doc §2.2.2 [peras]). The value comes from quorum
   intersection (CIP-0140: "τ > 3n/4 — Guard against a minority (< 50%) of
   adversarial voters" [cip140]). Two 3/4 certificates must overlap in at
   least 1/2 of the
   committee, so at α < 1/2 the overlap contains honest weight — and an
   honest seat votes once per round, so it cannot be in both.
2. **The fast-path boundary.** A 3/4 quorum is attainable only when honest
   weight reaches it: fast settlement is claimed for adversaries up to one
   quarter of stake, above which Praos-like safety holds with a cool-down
   whenever quorums are blocked (CIP-0140 [cip140]); the design doc
   parameterizes the cooldown-restart windows T_cq/T_cp for "at most
   1 − perasQuorumThreshold = 25 % stake" (§A.2.1 [peras]). The repo
   measures a case past that boundary: at a 30% coordinating adversary each
   network half plus the adversary's equivocated vote for that half sums to
   roughly 65% of stake, honest nodes record only 4 certificates in the whole
   run, and the fast path stays off on the split branches (SPEC §8a;
   Measured).
3. **Why the cooldown exists.** Stopping voting after a failed round is what
   stops the certificate-up-the-sleeve and balancing attacks: without it,
   "adversaries can execute a balancing attack by growing two forks with
   equal weight, violating safety in the form of the common prefix property"
   (§A.2.1 [peras]). The design doc also warns that quorum-prevention
   attacks "get more effective if the cryptographic scheme used for
   certificates requires votes of weight larger than perasQuorumThreshold to
   certify a quorum, which is for example the case for ALBA due to its
   n_p/n_f parameters" (§A.1 [peras]). The measured rows below set `n_p`
   equal to the repo quorum rather than above it, so that warning does not
   transfer as a larger vote-count requirement; probabilistic proof failure
   is the added completeness cost.

The boost formula itself contains no threshold term (chain weight = length
+ B per certificate [cip140]; the repo's `record_boost`/`chain_weight`, SPEC
§8a). That does not make the surrounding safety parameters threshold-free:
whether a certificate is trustworthy evidence, and how often one can form or
be withheld, is where the quorum size enters.

Committee context (Cited, versions kept distinct): TR#2's 2024 example used
900 parties with τ = ⌈3n/4⌉ = 675 and a ~1 ppm no-quorum probability if 10%
do not vote for the majority block [tr2]. The current design doc instead
lists a feasible target of 500 to 1000 seats and says the exact weighted
committee-election scheme is not yet decided; it must be one where "an
adversary with total stake α can not get significantly more than α relative
weight" (§2.2.1 [peras]). Its τ(r) = (τ_base + τ_margin) · expected total
voting weight (§2.1 [peras]); actual weight may be known only a posteriori
for some schemes, VRF eligibility being the example.

### Seat arithmetic at 500 equal-weight seats

Stated assumptions (Arithmetic, not measured): n = 500 equal-weight seats —
the measured setting of `bench/results/chains.md`; the Telescope path
requires equal weights (`PerasTelescopeCert::verify` rejects unequal ones).
The adversary holds `a` seats. An honest seat votes at most once per round
(one KES slot); a malicious seat can reuse its one-time key to make many valid votes
in one round (`src/vote.rs` doc), but certificates count *distinct seats*
(votes are deduped by seat; Telescope hashes key by seat). Soundness errors
are conditioned out of the seat arithmetic: Telescope's union bound is
≤ 2^-128 per (round, block), times the number of candidate blocks tried; the
exact form adds nothing beyond signature unforgeability.

**Honest votes one valid certificate guarantees.** Conditional on the
soundness bound, a Telescope certificate proves ≥ `n_f + 1` distinct seats
voted (exact: ≥ 375); at most `a` of them are adversarial, so it guarantees
≥ max(0, `n_f + 1 − a`) honest votes (exact: ≥ max(0, 375 − a)). This is the rule above — "set `n_f = h + a - 1` to assure `h` honest
votes" — inverted.

| adversarial seats `a` | exact 375 | `> 250` | `> 300` |
|---|---|---|---|
| 0 | 375 | 251 | 301 |
| 50 (10%) | 325 | 201 | 251 |
| 125 (25%) | 250 | 126 | 176 |
| 150 (30%) | 225 | 101 | 151 |
| 249 (49.8%) | 126 | 2 | 52 |

**Where two conflicting certificates become arithmetically possible.** Two
certificates for different blocks in the same round each imply ≥ `n_f + 1`
distinct voting seats, conditional on soundness (a Telescope certificate
does not list that full set). An honest seat is in at most one; only
adversarial seats can be in both, so 2(`n_f` + 1) ≤ n + `a` is required,
i.e. `a` ≥ 2(`n_f` + 1) − n. Equivalently, the implied sets overlap in at
least that many seats; below the bound the overlap is forced to contain an
honest seat, which is impossible.

| form | overlap bound | conflicts possible from | safe adversary share |
|---|---|---|---|
| exact 375 | 2·375 − 500 = 250 seats | a ≥ 250 (50%) | α < 50% |
| `> 250` | 2·251 − 500 = 2 seats | a ≥ 2 (0.4%) | α < 0.4% |
| `> 300` | 2·301 − 500 = 102 seats | a ≥ 102 (20.4%) | α < 20.4% |

At n = 500 the counting is tight: two disjoint 251-seat sets need 502 seats,
so `> 250` forbids *disjoint* conflicting sets by arithmetic alone; two
conflicting `> 250` certificates can exist only through key-reuse overlap on
≥ 2 adversarial seats. The exact form's 250-seat overlap bound is exactly
the α < 1/2 intersection argument.

**What the prover needs.** The measured rows (`bench/results/chains.md`)
choose `n_p` = 375 — the exact quorum count — for both `n_f` values
(`choose_telescope(375, n_f, 128, 40, 2^16)`; u = 228 at `n_f` = 250, u =
413 at `n_f` = 300, Measured). So as measured, the modeled ≤ 2^-40 proof
failure assumes 375 valid votes on the (round, block), even though the
certificate then proves only `> 250` (or `> 300`). Below `n_p` a proof may
still be found, but that failure bound is not established. The repo's
exact-target partition run is a toy-scale instance of below-`n_p` failure:
the original figures were 1,655 of 1,678 proofs failed, with recorded drift
to 1,625 of 1,658 on main 91ffeba (SPEC §12). `choose_telescope` requires
`n_f < n_p`; whether a smaller `n_p` meets the same soundness, reliability
and start cap, and at what chain length and size, is unmeasured here.

**Fast-path attainability.** The proved floor is not the prover's input
requirement. If the adversary abstains and all honest seats concentrate on
one block, honest votes alone can exceed 300 only at a ≤ 199 and exceed 250
only at a ≤ 249; those are necessary vote-count ceilings, not certificate
attainability. For the measured Telescope parameters, the modeled
completeness bound assumes `n_p` = 375 votes, so it applies only at a ≤ 125
— the same honest-only ceiling as the repo's exact form, plus proof-failure
probability. These rows therefore do **not** show a weaker `n_f` keeping the
fast path alive at a higher adversary share; that would require different,
feasible `n_p` parameters and a new measurement.

### What remains unsettled (Gaps)

- **Which `n_f`, if any, Peras's safety argument tolerates.** The original
  Gap (SPEC §8a/§12). The map above prices the choice; it does not make it.
  Protocol decision — DECISION NEEDED.
- **Committee selection / sortition fit.** The current design has a weighted
  committee whose exact election scheme is undecided, a feasible target of
  500 to 1000 seats, and τ from *expected* weight plus a safety margin
  (design doc §2.1–2.2 [peras]). The Telescope path requires
  equal-weight seats and the measured setting is 500 equal-weight seats. The
  seat arithmetic does not transfer to a stake-weighted committee without
  re-derivation (weight fractions, not seat counts).
- **Cooldown interaction.** The design doc's warning applies when a scheme
  requires more voting weight than the quorum threshold (§A.1 [peras]); the
  measured `n_p` equals the repo quorum, and no number here measures how
  proof failure or different parameters change cooldown frequency, healing
  or the 25% boundary in the netsim, which models cooldown only behind the
  exact 3/4 quorum (SPEC §8a).
- **Stake weighting.** Every figure above counts equal-weight seats. The
  exact Peras quorum is a weight fraction of *expected* total voting weight
  with a margin; mapping `> n_f` seat guarantees onto weighted committees is
  open.

Label: Cited = CIP-0140 [cip140], the Peras design doc [peras] and Peras
Technical Report #2 [tr2], as quoted; Measured = repo figures quoted from
`bench/results/chains.md` and SPEC, unchanged; Arithmetic = derived above
from the stated assumptions; Gap = unsettled, listed. No parameter adopted;
no existing number or label changed.

## Measured: short votes with period anchors (2026-12-09)

About half of every vote is the same for all votes a seat casts in one KES
period: the top WOTS+ signature that certifies the period's bottom root, and
its path to the public key. `hashkes::PeriodAnchor` is that half, and
`hashkes::SlotSig` is the rest. Each seat registers its anchor once per period
(`vote::AnchorBook`, ledger state like an iVRF commitment), and a
`ShortVote` carries only the slot half. `verify_anchor` followed by
`verify_slot` checks exactly what full verification checks, and
`tests::anchor_plus_slot_equals_full_verification` pins that. Building an
anchor signs nothing new: it republishes the certificate the top key made
once, when the period's tree was built.

The first valid anchor for a (public key, period) wins (issue #319: keyed by key, not seat, so a book outliving a rotation neither verifies a retired seat-holder nor locks out its successor; AURA chain state likewise). A seat that reuses its top
one-time key to certify a second bottom root cannot replace its anchor, so
every verifier checks its votes against the same root. Telescope still keys
its hashes by seat, so short votes cannot be ground either.

| | Bytes | Notes |
|---|---|---|
| Full vote | 1,408 | per seat per round |
| Short vote | 726 | per seat per round |
| Period anchor | 694 | per seat per period (1,024 rounds) |
| Anchors, 500 seats | 347,000 | per period |

Real 500-seat run (`n_p` = 450, `n_f` = 300): the Telescope certificate over
short votes is **134,044 B** (184 distinct votes) and verifies in **10 ms**.
Over full votes it is 259,532 B and 20 ms. Registering all 500 anchors took
27 ms. Means over 20 rounds for the other settings are in
`bench/results/vote-cert.md`: 55 kB to 184 kB.

**When anchors pay.** Each certificate saves about 125 kB, and the committee's
anchors cost 347 kB per period. So anchors pay for themselves once one
verifier checks about 3 certificates per period. A node that follows every
round checks up to 1,024 per period. An archive that stores only the
occasional certificate on chain may not reach 3, and for it full votes stay
cheaper. Two knobs shift the balance:
- Rounds per period: each doubling adds 16 B to every vote (one more path
  node) and halves anchor traffic.
- Who carries anchors: gossip and node cache, or chain state.

That is a protocol decision, not settled here.

Label: Measured (sizes, times); the equivalence with full verification is
tested, not proven.

## Lattice spike: what the primary sources say (2026-12-09)

Sources read: the Lemur preview writeup v0.2 submitted to NIST's threshold call
([Lemur-PW02][lemur]) and its NIST talk page, plus the survey above. The
Chipmunk and Squirrel PDFs on ePrint sat behind a bot check and could not be
read from this environment, so their figures below are as the Lemur writeup
quotes them. All figures are *cited*, none measured here.

| Scheme | Security | Signers | Aggregate | Source |
|---|---|---|---|---|
| Squirrel | 112-bit (claimed) | 4,096 | 771 KB | Lemur-PW02 §1, quoting [FSZ22] |
| Chipmunk | 112-bit (claimed) | 8,192 | 136 KB | Lemur-PW02 §1, quoting [FHSZ23] |
| Chipmunk, re-parameterised to 128-bit (d = 1024) | 128-bit | 1,024 | 237 KB | Lemur-PW02 Table 1 |
| Chipmunk, same | 128-bit | 2^20 | > 831 KB (lower bound) | Lemur-PW02 Table 1 |
| Lemur (d = 256, τ = 20) | 128-bit | 1,024 | 190.3 KB | Lemur-PW02 Table 1 |
| Lemur | 128-bit | 2^20 | 378.4 KB | Lemur-PW02 Table 1 |

Findings:

1. **The survey's ~20 kB is not supported** by any primary figure found. At
   128-bit, 1,024 signers costs about 190 KB (Lemur) or 237 KB (Chipmunk).
2. **Chipmunk's published parameters fall short of their claim.** The Lemur
   authors re-ran them through the Lattice Estimator and report about 30-bit
   security for the 112-bit set and about 40-bit for the proposed 128-bit
   (d = 512) set. This is a competing team's analysis and has not been checked
   independently here, but it is enough to stop treating 136 KB as a 112-bit
   figure.
3. **Lemur** is the current best lattice candidate: 190 KB at 1,024 signers
   at 128-bit, about 15 ms to verify an aggregate on a 24-thread laptop CPU, and
   about 1.1 s to aggregate with pre-verification. Its costs:
   - a new assumption, Dual Hint-MLWE, which the full paper ([ePrint
     2026/1161][lemur-paper], abstract) reduces to standard Module-LWE, so the
     scheme rests on Module-LWE and Module-SIS;
   - research code (Rust and Python) whose discrete-Gaussian sampler is not yet
     constant time;
   - no audit;
   - 2^20 time steps per key (at one vote round per step, a key lasts
     2^20 rounds);
   - a 134 KB signer cache, or about 8 GiB for millisecond signing.
4. **Hash and lattice routes land in the same range.** Route B's measured
   Telescope is 185–260 KB at realistic assurance for 500 seats, and Lemur is
   about 190 KB for 1,024. Neither comes near BLS's 96 bytes. **Plan the
   protocol for post-quantum certificates of 100 to 400 kB**: keep them out of
   headers and carry them only when a block actually needs one.

## QUASI spike: quorum attestation is not a finality certificate (2026-12-09)

Issue #66 asked whether QUASI ([arXiv 2611.10403][quasi1], Ioffe–Malkhi;
deterministic constructions in [arXiv 2612.06526][quasi2], Ioffe–Malkhi–
Marsh–Ranchal-Pedrosa) belongs in this comparison. Sources read for this
spike: the two arXiv abstracts, checked 2026-12-09. The full papers'
parameter tables were not read, so no total attestation size at this repo's
parameters is computed here — only what the abstracts state, labelled
*cited*.

**What QUASI is.** A hash-only, post-quantum primitive with no trusted setup
and no SNARKs: each party authenticates only a small assigned subset of a
statement's symbols (error-correcting-code coordinate assignments), and a
quorum of those shares jointly attests to the whole statement. The
randomized construction claims reductions of more than 10× in per-party
contribution size and in hash computations for generation and verification,
against a collection of full hash-based signatures (*cited*, authors'
figure). The deterministic paper's headline point: for a 32-byte statement,
two authenticated bytes per party with 70 parties, or one byte per party
with 94 or more parties (*cited*, abstract). A finality vote's target — a
block point — is 32 bytes, so the statement size fits.

**Why the sizes do not transfer to a finality certificate.** The authors
state the limit themselves: QUASI is *not* a signature aggregation scheme
and does not provide threshold-signature guarantees. It attests that a
quorum of parties pre-validated *one* statement. A Tesseract finality
certificate must do more, and the gap is in properties, not bytes:

| Finality needs | QUASI, per its papers |
|---|---|
| Count *distinct stake* past a threshold (>2/3 for one target) | No — parties are unweighted in the construction; stake weighting would have to be layered on top, and the counting argument would be that layer's, not QUASI's |
| Bind attesters to one target against competing targets (equivocation) | Not addressed — nothing in the abstracts prevents or exposes a party attesting two competing statements; Tesseract's one-time-key vote guard is a separate mechanism QUASI does not replace |
| Evidence the attesters actually validated the block | Assumed, not proven — pre-validation is an input to the primitive ("attestation of pre-validated statements"), so the attestation carries the attesters' claim, not a checkable record of validation |
| Small, publicly verifiable evidence about committed state for clients | Yes — this is the authors' own named use case (external attestation for signature-free consensus) |

**The formalization does not close this repo's Gap either.** Issue #66
reports a Lean 4 formalization of the deterministic paper (111
theorems/lemmas, no `sorry`; reported there, not re-verified in this spike)
— but it explicitly provides no concrete polynomial-time adversary proof
for an instantiated hash function, so it does not upgrade SPEC §12's
"union-bound soundness argument only, no machine-checked proof" Gap for
Telescope, and QUASI's own soundness at an instantiated hash rests on the
papers' arguments as cited.

**Verdict.** Not a Telescope replacement and not a route to a smaller
finality certificate: the 134,044 B measured Telescope-over-short-votes
certificate buys stake-weighted counting and exact-target binding that
QUASI does not sell at any size. QUASI's plausible role here is the one
its authors name — a cheap client-facing attestation that a quorum
pre-validated a statement about already-committed state — which is a
different layer from finality and needs no change to the vote design.
No parameter, claim or task changes from this spike; track the papers for
outside review.

Label: Cited (sizes and properties, from the two abstracts); the property
comparison is this note's analysis of the abstracts' own statements.

## Next steps

- **Decide where anchors live** (gossip cache or ledger state) and how many
  rounds a period holds, against the expected number of certificates each
  verifier checks per period.
- Shrink further: a vote-only WOTS+ with Winternitz w = 256 cuts the
  slot signature from 560 to 288 B, at 9.0 times the verification hashing
  (2,365 vs 264 chain hashes per verify; sign hashing rises 8.6 times too).
  Measured 2026-12-09, bench-only prototype, production `W` unchanged:
  `bench/results/wots-w256.md`. The verify cost side is now measured on
  alien hardware too (issue #117, 2026-12-09): a single w=256 verify runs
  463.0–467.9 µs single-threaded, 8.7×–9.7× the w=16 figure on the same
  machine (`bench/results/wots-verify.md`).
- Size the committee down. An iVRF-sampled committee reduces certificate size
  on every route; check it against the threat model's adversary-stake
  assumption.
- Wire certificates into a finality round in `netsim`. Done 2026-12-09
  (`fincert=1`; `bench/results/finality-cert.md`): identical to the
  tally in honest and private-chain regimes, but exact-target
  certification stalls under a coordinating-equivocator partition
  where ancestor counting finalizes one branch. Follow-up done
  2026-12-09 (`findesc=1`, `seats=40`; `bench/results/finality-desc.md`):
  descendant-support certificates, where a vote for a descendant certifies
  its ancestors, finalize exactly what the tally finalizes in every measured
  scenario at stake-proportional seats. The stall was mostly a
  one-seat-per-pool artefact.
- Build the finality certificate over short votes. Done 2026-12-09
  (`finsv=1`; `bench/results/finality-cert.md`): outcomes identical
  to the full-vote certificate in every measured scenario, evidence
  per finalization ~6.5 KB vs ~12.5 KB at 10 seats. Anchors are
  registered at startup in the simulator; where they live in a
  deployment stays the open item above.
- Ship the headers a descendant certificate needs. Done 2026-12-09
  (issue #88, `src/justification.rs`; `bench/results/finality-desc.md`):
  verifying from shipped headers alone changes no decision in 20 runs,
  at 0.02 to 1.29 headers per finalization.
- Fit the certificates to each chain. Done 2026-12-09
  (`src/grandpa.rs`, `src/peras.rs`, `src/profile.rs`;
  `bench/results/chains.md`): post-quantum GRANDPA justifications with
  Substrate's verification rules for Midnight (54 KB short at 100
  authorities), Peras certificates for Cardano (272 KB short at 500
  seats, 128 KB as Telescope at `n_f` = 250), and per-chain vote keys
  for operators who vote on both. Open: the `n_f` Peras can accept.
- Track Lemur through NIST's threshold call, and re-check once there is
  outside review of its parameters, a constant-time sampler and an audit.
- QUASI compared 2026-12-09 (see "QUASI spike" above): not a finality
  certificate — no stake-weighted counting, no equivocation binding — so
  no adoption path; revisit only for client-facing attestation of
  committed state, the use case its authors name.
- Measure the vote and certificate code on a phone-class core.

Credit: the scheme-tag binding follows UMBRA's crypto-agility rule
(Kshot3000/UMBRA, `docs/ARCHITECTURE_CRITIQUE.md` §6).

[peras]: https://tweag.github.io/cardano-peras/peras-design.pdf
[cip140]: https://cips.cardano.org/cip/CIP-0140
[tr2]: https://peras.cardano-scaling.org/assets/files/tech-report-2-2d49ec6ee63d53a98a885e9109950e99.pdf
[alba]: https://eprint.iacr.org/2023/1655
[dkkw]: https://eprint.iacr.org/2025/055
[lean]: https://hackmd.io/@goatresearch/H1G2tOCwGx
[chip]: https://eprint.iacr.org/2023/1820
[sei]: https://arxiv.org/pdf/2609.24689
[lemur-paper]: https://eprint.iacr.org/2026/1161
[lemur]: https://csrc.nist.gov/csrc/media/Projects/threshold-cryptography/documents/TCall-1/Lemur-PW02.pdf
[bcd]: https://eprint.iacr.org/2026/2121
[quasi1]: https://arxiv.org/abs/2611.10403
[quasi2]: https://arxiv.org/abs/2612.06526
