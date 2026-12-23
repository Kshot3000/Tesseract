# Quantum Leios: A Post-Quantum Path for Ouroboros Leios Votes and Certificates

White paper, draft 0.1, 23 December 2026. Research proposal, not audited. Not written, reviewed or endorsed by the Leios team.

Draft 0.1 is the first version of this paper. What it contains:
- **One small change that has a deadline.** A one-byte scheme tag on the Leios voting key and certificate, so the vote signature can be changed later without redesigning the block (section 5.1).
- **One design that avoids the size problem.** Hash-signed votes that nodes check at the tip of the chain and never store in a block (section 5.2). This is a conjecture that needs the Leios researchers.
- **Measurements.** Certificate sizes at 900 seats, the Leios simulator run with larger votes, a lattice proof measured against the block budget, and bulk signature checking on two RTX 3090s (section 7).
- **What is not claimed.** No security proof, no node integration, no audit, and no statement that Leios will adopt any of this (section 8).

## Abstract

Ouroboros Leios, specified in CIP-0164, raises Cardano's throughput by letting a committee of up
to 900 stake pools vote on large transaction blocks. Each vote is a BLS12-381 signature, and the
votes are merged into one certificate of about 161 bytes that is placed in a normal block. A
large quantum computer breaks BLS, and the block format has no field that names the signature
scheme, so replacing it later means changing the format again. The obvious replacement does not
fit: the smallest hash-based certificate we have measured at 900 seats is 196,662 bytes, against
roughly 85,791 bytes of room in a 90,112-byte block body.

Quantum Leios is a three-step path around that wall. First, add a one-byte scheme tag before the
hard fork, which costs one byte and keeps every later option open. Second, have pools also sign
each vote with a hash-based signature of 454 to 726 bytes; nodes at the tip check those votes
directly and require them before accepting a certified block, while the compact BLS certificate
stays in the chain as the record. Nothing post-quantum is stored in a block, so the size limit
never applies. Third, keep a lattice-based proof (Aerie) as a later second line of defence: we
measured it at 81,356 bytes with a fifth of stake offline, which fits, and 99,296 bytes when
all 900 seats sign, which does not.

In Input Output's own Leios simulator, a 100-pool network produced the same results with
454-byte and 726-byte votes as with today's 94-byte votes. That shows the vote network can
carry the larger votes at that scale. It does not show that the new acceptance rule is safe.
The second step is a conjecture, and this paper lists the questions that would confirm or kill
it.

## 1. How to read this paper

This paper follows the Tesseract white paper's rule: every claim carries a label that says how
much stands behind it.

| Label | Meaning |
|---|---|
| **[Proven]** | Proved in this paper by arithmetic short enough to check by hand. Not peer reviewed. |
| **[Cited]** | Stated in a specification, standard or published paper, with the reference. |
| **[Measured]** | Produced by running code, with the commit and where the raw output is. |
| **[Estimate]** | Arithmetic from measured or published figures. Not itself measured. |
| **[Conjectured]** | We believe it and give the argument, but there is no proof and no review. |
| **[Gap]** | A known missing piece, stated so nobody assumes it is done. |

"Tesseract" means the research prototype at github.com/Kshot3000/Tesseract, which supplies the
hash-based signatures used here. "We" means the Tesseract contributors. Nothing in this paper
comes from Input Output, the Cardano Foundation or the Leios team, and where we describe Leios
we are describing our reading of public documents.

**Short answer to "does this make Leios quantum resistant?"** Not yet. Section 5.1 is a format
change that makes resistance possible later. Section 5.2 would protect nodes at the tip against
a forged certificate if its safety argument holds, and that argument is unreviewed. Leios also
inherits Praos's leader election and block signing, which are a separate problem covered by the
Tesseract white paper.

## 2. Leios in one page

**Blocks [Cited].** Leios keeps Praos's chain of normal blocks, which CIP-0164 calls ranking
blocks (RBs). A block producer may also announce a much larger endorser block (EB) that
references transactions. The EB's transactions join the ledger only if a later RB carries a
certificate for it.

**Votes [Cited].** Each epoch, the committee is the top pools by active stake, up to a
protocol parameter that CIP-0164's feasible parameter table sets at 900 seats. Every member may
vote on every EB, and a vote counts with its pool's stake. A certificate needs votes for 75% of
stake.

**Certificate [Cited].** A vote is a BLS12-381 signature of 48 bytes. Because BLS signatures
add together, the certificate is a 113-byte record of who signed plus one 48-byte signature:
161 bytes before framing. It goes inside an RB, whose body is limited to 90,112 bytes.

**What a certificate tells a node [Conjectured].** As we read CIP-0164, nodes choose their
chain from RBs alone, as in Praos, and treat the certificate as proof that the EB is available
and valid. This reading drives section 3.3, and a Leios researcher should confirm it.

## 3. The threat

### 3.1 A quantum computer breaks the vote signature [Cited]

BLS12-381 security rests on the discrete logarithm problem on an elliptic curve. Shor's
algorithm solves that problem on a large enough quantum computer. With it, an attacker computes
a pool's voting secret key from its public key, which is registered on chain, and can then sign
votes in that pool's name. Doing this for pools holding 75% of stake yields a valid certificate
for anything.

No such computer exists today. Vote signatures also carry no secrets, so there is nothing to
record now and decrypt later. The risk begins on the day a capable machine exists, and the
question is whether the protocol can change in time.

### 3.2 Advances that do not need a quantum computer [Cited]

On 5 December 2026, OpenAI and Anthropic stated that unreleased models had found weaknesses in
some widely used cryptography. They named no algorithms and said NIST's post-quantum standards
are unaffected. Separately, researchers have recommended planning to leave pairing-friendly
curves over the longer term (zkSecurity, section 11). Nothing public says BLS12-381 is broken, and we do not claim it
is. The point is narrower: the date by which Leios may need a different vote signature is less
predictable than a quantum hardware timeline suggests, which raises the value of being able to
switch.

### 3.3 What a forged certificate could do [Conjectured]

If a certificate is the node's only evidence that an EB is available, a forged certificate for
an EB that was never released points honest nodes at data they cannot fetch. We expect this to
stall nodes at the tip or split them between those that hold the EB and those that do not. A
forged certificate for an invalid EB is a second case: a node that trusts the certificate
without executing the transactions would accept an invalid ledger state. How bad each case is
depends on details of the node's behaviour that we have not verified.

### 3.4 What the specification fixes today [Cited]

In the CDDL of CIP-0164 (CIPs repository, commit f5edbd8):

- the certificate carries `leios_signature = bytes .size 48` with no indication of scheme;
- pool registration carries `bls_key`, a BLS public key and proof of possession, named and
  sized for BLS12-381.

A node cannot tell from the bytes which scheme a key or certificate uses. CIP-0164 says the
protocol is designed to accommodate any efficient aggregate signature scheme, but the on-chain
format accommodates one.

## 4. Why the direct fix does not fit

The direct fix is to replace the BLS certificate with a post-quantum one. The obstacle is size.

**The budget [Proven, conditional on stated inputs].** Take a 90,112-byte RB body, reserve
4,096 bytes for everything else in it, and subtract 225 bytes of encoding overhead for a
certificate envelope that carries a proof and identifies the prover. That leaves 85,791 bytes.
The reserve is an illustrative choice, and the arithmetic is in Tesseract's
`docs/leios-envelope.md`.

**The candidates.** All sizes are for one certificate.

<!-- fig:wall -->

| Certificate | Size | Fits 85,791 B? | Label |
|---|---:|---|---|
| BLS, 900 seats (today) | 161 B | Yes | Cited |
| Every hash-signed vote, 900 seats | 950,400 B | No | Measured |
| Tesseract hash-based certificate, 900 seats | 196,662 B | No | Measured |
| The same with smaller vote signatures, 900 seats | 123,222 B | No | Estimate |
| The same, committee cut to about 187 seats | 85,540 B | Yes, with an open security gap | Estimate |
| Aerie lattice proof, 900 signers | 99,296 B | No | Measured |
| Aerie lattice proof, 512 signers | 83,653 B | Yes, by 2,138 B | Measured |
| Aerie lattice proof, 455 signers (20% of modelled stake offline) | 81,356 B | Yes | Measured |
| General-purpose hash-based proof of all votes | 200,000 B or more | No | Cited |

**Hash-based certificates [Measured].** Tesseract compresses hash-signed votes with an ALBA
Telescope proof. At 900 seats and a three-quarters quorum the certificate is 196,662 bytes and
verifies in 14.18 ms on one CPU thread (Tesseract `bench/results/leios-cert-scales.md`).
Switching to a more compact signature setting brings the estimate to 123,222 bytes (Tesseract
pull request 600, not merged). Both are over budget.

**Smaller committees [Gap].** Sampling about 187 seats would fit. Forging such a certificate
stays hard, but an adversary near one third of stake would hold a third of a sampled committee
about half the time (Tesseract pull request 601, not merged). That is not a drop-in replacement
for a 900-seat committee.

**Proving instead of carrying [Cited].** Published general-purpose hash-based proofs of batches
of post-quantum signatures are 200 kB and up (Tesseract pull request 602, not merged).

So no post-quantum certificate that rests on hash functions alone fits a Leios block at full
committee size today. The design below does not wait for one.

## 5. The design

<!-- fig:steps -->

### 5.1 Step one: a scheme tag before the hard fork

Add a one-byte scheme identifier to the voting key and to the certificate. A sketch, not a
final encoding:

```cddl
leios_voting_key =
  [ scheme           : uint .size 1      ; 0 = BLS12-381 MinSig
  , pubkey           : bytes
  , possession_proof : bytes
  ]

leios_certificate =
  [ scheme    : uint .size 1             ; must match the era's active scheme
  , signers   : bytes .size (0 .. 8192)
  , signature : bytes
  ]
```

**Cost [Proven].** Scheme 0 keeps today's sizes for the key, the proof of possession and the
signature. The addition is one byte per certificate and one per registered key.

**Benefit [Conjectured].** The active scheme would be fixed per era or by a protocol parameter,
so validation cost stays bounded and nothing changes in the first Leios release. A later era, or
an emergency response, could then change scheme without altering the block and pool
registration formats a second time. The hard fork that introduces Leios is the cheapest moment
to add the byte, because the format is being changed then anyway.

This step is independent of everything that follows and is worth doing even if the rest of this
paper is wrong.

### 5.2 Step two: hash-signed votes checked at the tip

The idea is to stop trying to put post-quantum evidence in a block.

**The rule [Conjectured].**

1. Each committee member signs every vote twice: with BLS as today, and with a Tesseract
   hash-based one-time signature.
2. The hash-signed votes travel over the vote network Leios already has. They are never
   placed in a block.
3. A node following the tip accepts an RB that certifies an EB only if the BLS certificate
   verifies as today **and** the node either holds valid hash-signed votes for 75% of stake on
   that EB, or has fetched and validated the EB itself.
4. A node that joins later and replays history validates the transactions themselves. For it,
   an old certificate carries no security weight, so nothing post-quantum needs to have been
   stored.

**Why this would help [Conjectured].** An attacker who has broken BLS can forge the certificate
but not the hash-signed votes, so rule 3 fails at every honest node and the forged block is not
adopted. An attacker who cannot break BLS gains nothing new, because the BLS check is unchanged.
The post-quantum evidence is checked when it matters, at the tip, and discarded afterwards.

**The vote [Measured].** A Tesseract short vote is 726 bytes, and it relies on a per-period
anchor of 694 bytes that a verifier must already hold. A vote that carries its own anchor is
1,408 bytes. A more compact signature setting would give 454, 422 and 864 bytes, derived from
measured parts in pull request 600 and not yet run end to end **[Estimate]**.

**Traffic [Estimate].** At 900 seats, one EB's votes come to 408,600 to 653,400 bytes, against
84,600 bytes for today's 94-byte votes. That is five to eight times more vote traffic, spread
across the committee.

**Checking speed [Measured].** A 900-seat hash-based certificate verifies in 14.18 ms on one
CPU thread, so checking votes is not the limit. Section 7.4 gives the GPU figure.

**Open questions.** Each of these could change or sink the design.

- **Different views [Gap].** Two honest nodes may hold different sets of votes when an RB
  arrives. One may accept it and the other wait. Whether this only delays a node or can split
  the network needs analysis by people who know the Leios proofs.
- **Syncing nodes [Gap].** Rule 4 assumes a syncing node validates every transaction in full.
  If any fast-sync path trusts certificates instead, that path needs its own answer.
- **Where anchors live [Gap].** Short votes need each seat's anchor for the current period. At
  900 seats that is 624,600 bytes per period in the faster setting. Registering it on chain,
  gossiping it, or sending self-contained votes are all possible, and we have not chosen.
- **Key lifetime [Estimate].** A Tesseract vote key in the measured configuration signs 65,536
  rounds. At one EB per RB and about 21,600 RBs per epoch, a key lasts about three epochs.
- **One signature per key [Gap].** A one-time key that signs two different messages is
  compromised. The round numbering must guarantee one hash-signed vote per key even when two
  EBs compete for the same slot, and a pool must never lose track of which keys it has used.
- **Two schemes, one voter [Gap].** A pool that sends one signature and withholds the other
  must be handled without creating a new way to stall.

### 5.3 Step three: a carried lattice proof as a second bet

Aerie is a research system released by a16z that compresses many Falcon-512 signatures into one
lattice-based proof. If it survives audit, an RB could later require both the BLS certificate
and an Aerie proof.

**Size [Measured].** On our hardware the proof is 75,239 bytes at 302 signers, 83,653 at 512,
85,802 at 562, 99,296 at 900 and 104,253 at 1,024 (Aerie commit 49b6c21, CPU, four threads,
median of seven runs). It fits the 85,791-byte budget up to about 560 signers. Creating a proof
took about 0.3 seconds and checking one about 9 ms.

<!-- fig:aerie -->

**A smaller mode [Measured, with a caveat].** Aerie's common-salt mode stayed near 63,300 bytes
at every size, including 900 signers. Its own documentation says not to assume a production
signer for that mode, and it relies on an extra assumption that is not proven.

**With Leios's rules around it [Measured].** A second test wrapped Aerie in Leios-style
checks: every voter signs the same block hash, 900 seats carry stake modelled on the figures in
CIP-0164, and the threshold is 75% of stake. A forged vote, a proof with one bit flipped, a
certificate reused for another block, a certificate under 75%, a signer counted twice and a key
from outside the committee were all rejected: 38 checks, all passed. The proof was 75,228 bytes
with every pool online (302 signers reach 75%), 77,398 with 10% of stake offline (356 signers),
81,356 with 20% offline (455) and 99,346 at all 900 seats. So a certificate built from the
fewest large pools that reach the threshold fits with a fifth of stake offline.

**A finding for any real design [Measured].** Aerie on its own accepted a proof in which one
signer appeared seven times, which made 73.24% of stake look like 75.11%. The rejection above
came from our test code, not from Aerie. A Cardano version must itself check for duplicates,
committee membership and stake.

**Limits [Gap].** Aerie is unaudited and its authors say it has not met their own criteria for
production. It rests on lattice assumptions, the family that recent quantum-attack research has
targeted, although not at a practical level. The stake distribution in our test is a model, not
mainnet data. The tests measure size, speed and behaviour on the cases we thought of. They do
not test security.

We include Aerie because it is a different kind of bet from hash functions. A design that has
both is not ended by one mathematical surprise.

### 5.4 If BLS fails before any of this ships [Conjectured]

As we read CIP-0164, the committee size is a protocol parameter. Setting it to zero through
governance would stop EBs being certified, and Cardano would run at Praos throughput until a
replacement is ready. We have not confirmed that every implementation handles a zero committee
cleanly, so this should be tested before anyone relies on it.

## 6. What each step defends against [Conjectured]

| If this breaks | Leios today | With the tag (5.1) | With tip-checked votes (5.2) | With both proofs (5.3) |
|---|---|---|---|---|
| BLS12-381, by quantum computer or new mathematics | Certificates forgeable; format change needed | Certificates forgeable; scheme can be switched | Forged certificates rejected at the tip | Forged certificates rejected in the block |
| Lattice assumptions | No effect | No effect | No effect | Falls back to BLS alone |
| The hash function | Already fatal to Cardano | Already fatal | Already fatal | Already fatal |

The last row is the reason to prefer hash-based signatures where they fit. Cardano already
depends on its hash function for block and transaction identity, so a signature that depends
only on the same function adds no new assumption.

## 7. Measurements

### 7.1 Certificate sizes at Leios scales [Measured]

From Tesseract `bench/results/leios-cert-scales.md`: one run per committee size on an Intel Core
i9-11900KF, single-threaded, three-quarters quorum by head count.

| Seats | Every vote | Telescope certificate | Telescope over short votes | Verify, short votes |
|---:|---:|---:|---:|---:|
| 208 | 219,648 B | 227,320 B | 117,518 B | 7.89 ms |
| 448 | 473,088 B | 321,662 B | 166,166 B | 11.69 ms |
| 500 | 528,000 B | 332,928 B | 171,976 B | 11.63 ms |
| 900 | 950,400 B | 380,802 B | 196,662 B | 14.18 ms |
| 1,500 | 1,584,000 B | 406,148 B | 209,732 B | 14.72 ms |

Limits: head count stands in for stake, which is only exact when every seat has equal weight;
timings are single runs.

### 7.2 The Leios simulator with larger votes [Measured]

We ran Input Output's Leios simulator (leios-tools, sim-rs, commit d689217) with the vote size
and the vote checking time changed to Tesseract's figures and everything else left alone.

| Run (100 pools, 900 slots, same seed) | Vote size | EBs certified into the chain | Average wait to reach a block |
|---|---:|---:|---:|
| BLS votes | 94 B | 5 of 39 | 94.5 s |
| Hash votes, compact setting | 454 B | 5 of 39 | 94.5 s |
| Hash votes, faster setting | 726 B | 5 of 39 | 94.5 s |

On fast links (125 MB/s) the three runs matched to the last digit. On slow links (1 MB/s) vote
counts moved by under half a percent and the outcome was again the same: 2 of 39 in all three.

Limits **[Gap]**: this is a 100-pool network with equal stake, not a 900-seat committee, and it
certifies few EBs even with BLS. The 750-node mainnet-like network did not finish on the
machine we used. The run models vote size and checking time only. It does not model the
acceptance rule of section 5.2 or any attack. The raw output is on the project's test machine
and is not yet in the repository.

### 7.3 Aerie against the block budget [Measured]

The figures in section 5.3 come from two sessions on 23 December 2026 at Aerie commit 49b6c21.

| Case (75% stake threshold, modelled stake) | Signers | Proof size | Fits 85,791 B? |
|---|---:|---:|---|
| Every pool online | 302 | 75,228 B | Yes |
| 10% of stake offline | 356 | 77,398 B | Yes |
| 20% of stake offline | 455 | 81,356 B | Yes |
| All 900 seats sign | 900 | 99,346 B | No |

The raw output and the test code are on the project's test machine and are not yet in the
repository, so treat these as reproducible claims that have not been independently reproduced.

### 7.4 Bulk signature checking on a GPU [Measured]

Each of two RTX 3090 cards checked about 3.5 to 4.3 million Tesseract one-time signatures per
second, against about 80,000 on six CPU threads: roughly 50 times faster, with every output
matching the CPU reference byte for byte (Tesseract `bench/gpu-wots`, commit c95d82a). The
timing covers the signature step only.

A GPU adds speed, never security. For Leios it does not solve the size problem, and a
validating node must not need one. It would matter for a relay that checks very large numbers
of votes, and for building hash-based proofs if a small enough one is found.

## 8. Limits

- **No proof [Gap].** Section 5.2 has no security proof and no model. Leios's published
  analysis assumes a certificate is the evidence, and this design adds a second condition that
  analysis has never considered.
- **No integration [Gap].** Nothing here runs in a Leios node. The simulator run changes two
  numbers in a configuration file.
- **No audit [Gap].** Tesseract's hash-based signatures are hand-written and unaudited. Aerie is
  unaudited.
- **Praos is out of scope.** Leader election, block signing and pool cold keys are also
  breakable by a quantum computer. The Tesseract white paper covers them and states its own
  open proofs.
- **Readings of the specification.** Sections 2, 3.3 and 5.4 rest on our reading of CIP-0164
  and may be wrong.
- **Not a Leios proposal.** Changing Cardano needs its own governance and a hard fork. This
  paper offers evidence and questions.

## 9. Path to review

1. **Raise the scheme tag first.** It is small, has a deadline, and stands alone. The Leios team
   takes feedback through issues on the ouroboros-leios repository and through the CIP process.
2. **Ask the tip-check question second**, as a question with the simulator numbers attached and
   the open questions of section 5.2 listed, not as a claim.
3. **Publish the raw runs.** Move the simulator and Aerie outputs into the repository so others
   can reproduce them.
4. **Run the full-size network.** Repeat section 7.2 on the 750-node mainnet-like topology.
5. **Model the acceptance rule.** Add rule 3 of section 5.2 to the simulator, including nodes
   that see different votes and an attacker with a forged certificate.
6. **Watch the size frontier.** A hash-based certificate under 85,791 bytes at 900 seats would
   make step two unnecessary. We have not found one.

## 10. Claim register

| # | Claim | Label |
|---|---|---|
| 1 | Leios votes are BLS12-381 signatures of 48 bytes, certified at 75% of stake | Cited |
| 2 | The Leios certificate and voting key carry no scheme identifier | Cited |
| 3 | Shor's algorithm breaks BLS12-381 on a large quantum computer | Cited |
| 4 | A forged certificate could stall or split nodes at the tip | Conjectured |
| 5 | The certificate budget is 85,791 bytes under the stated reserve | Proven (conditional) |
| 6 | A hash-based certificate at 900 seats is 196,662 bytes | Measured |
| 7 | With compact signatures it is 123,222 bytes | Estimate |
| 8 | A sampled committee of about 187 seats fits, with unresolved security | Gap |
| 9 | A scheme tag costs one byte per certificate and per key | Proven |
| 10 | A scheme tag lets a later era change scheme without a second format change | Conjectured |
| 11 | Tip-checked hash votes stop a forged certificate being adopted | Conjectured (the open question) |
| 12 | A syncing node needs no stored post-quantum evidence | Conjectured |
| 13 | A hash-signed vote is 726 bytes, or 454 in the compact setting | Measured (726), Estimate (454) |
| 14 | Vote traffic at 900 seats rises to 408,600 to 653,400 bytes per EB | Estimate |
| 15 | A 100-pool simulated network behaves the same with 454 B and 726 B votes | Measured |
| 16 | An Aerie proof is 83,653 bytes at 512 signers and 99,296 at 900 | Measured |
| 17 | Aerie's common-salt mode is near 63,300 bytes at 900 signers | Measured (unproven mode) |
| 18 | With 20% of modelled stake offline, an Aerie certificate is 81,356 bytes | Measured |
| 19 | Aerie alone accepts a repeated signer; the protocol must check duplicates and stake | Measured |
| 20 | A 3090 checks about 4 million one-time signatures per second | Measured |
| 21 | Setting the committee size to zero falls back to Praos throughput | Conjectured |
| 22 | Behaviour when honest nodes hold different vote sets | Gap |
| 23 | Anchor registration, key lifetime and one-time key safety in Leios | Gap |
| 24 | A security proof or model of the tip-check rule | Gap |

## 11. References

- CIP-0164, Ouroboros Linear Leios. Cardano Foundation CIPs repository.
  <https://github.com/cardano-foundation/CIPs/tree/master/CIP-0164>
- Ouroboros Leios research and design repository. <https://github.com/input-output-hk/ouroboros-leios>
- Leios simulator, leios-tools. <https://github.com/input-output-hk/leios-tools>
- Draft post-quantum migration roadmap for Cardano, CIPs pull request 1371.
  <https://github.com/cardano-foundation/CIPs/pull/1371>
- Aerie. <https://github.com/a16z/aerie>
- Tesseract white paper. <https://kshot3000.github.io/Tesseract/paper/>
- Tesseract measurements: `bench/results/leios-cert-scales.md`, `docs/leios-envelope.md`,
  `docs/vote-aggregation.md`, `bench/gpu-wots`, and pull requests 600 to 602.
  <https://github.com/Kshot3000/Tesseract>
- Chaidos, Kiayias, Reyzin and Zinovyev. Approximate Lower Bound Arguments. Eurocrypt 2024.
- OpenAI and Anthropic, joint statement on recent advances in cryptography, 5 December 2026.
  <https://openai.com/index/joint-statement-recent-advances-cryptography/>
- zkSecurity, on migrating from BN254 and the outlook for pairing-friendly curves.
  <https://blog.zksecurity.xyz/posts/migrating-from-bn254/>
