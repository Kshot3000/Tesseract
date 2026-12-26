
# Tesseract: Post-Quantum Ouroboros Consensus for Cardano and Midnight

White paper, draft 0.12, 26 December 2026. Research prototype, not audited.

Draft 0.12 adds a second part to Tesseract, a layer 2 for Cardano and Midnight, and brings the consensus sections up to date with main at [`01d0589`](https://github.com/Kshot3000/Tesseract/commit/01d0589e7c28d502d00e42f43eb4081bf91a0064) (25 December 2026):
- **A layer 2 that has run on both test networks.** It settles on Cardano Preprod, pays out on Midnight Preview and comes back, with no fee for the user inside it (PRs #608 to #624; section 12).
- **820 transfers in one Cardano transaction.** The first version fitted 280 (PR #617; section 12.3).
- **Post-quantum accounts, checked on Cardano.** Accounts sign with ML-DSA-44. Plutus has no built-in for it, so a script checks one signature in two transactions (PR #624; section 12.4).
- **A price on cheating.** A false batch costs its author a bond, and only the watcher who found the fault can be paid for it (PRs #618 and #622; section 12.2).
- **Two gaps closed and one edge measured.** GRANDPA justifications have a strict decoder, a Genesis switch can no longer leave a finalized block, and finality breaks at one third of stake under an even split, where the arithmetic puts it (PRs #504, #507 and #508; sections 3.8, 8.5 and 9).
- **What did not change.** All four Praos proof gaps remain open, issue #285 still qualifies older simulator numbers, and nothing here is audited, adopted or in production (sections 6.3, 10 and 12.6).

## Abstract

Ouroboros Praos, the consensus protocol behind Cardano, depends on elliptic-curve cryptography
in three places: the verifiable random function (VRF) that privately elects slot leaders, the
key-evolving signature (KES) that signs block headers, and the cold key that authorises a pool's
hot keys. Shor's algorithm breaks all three. Tesseract keeps the structure of Praos and replaces
each of these with a post-quantum primitive whose security rests on hash functions alone: a
Merkle-committed indexed VRF (iVRF, Esgin et al., ePrint 2022/993) for leader election, a
WOTS+/XMSS^MT-style KES for block signing, and SLH-DSA (FIPS 205) for cold keys. It moves
operational certificates on chain, and registers the per-period half of each pool's KES
signatures once per period, which brings a post-quantum header to 1,598 bytes (2,280 without the
anchors).
It adds a migration path with scheme-tagged headers, a hybrid era in which both classical and
post-quantum signatures must verify, and a checkpointed post-quantum-only cutover. For committee
votes (Peras on Cardano, GRANDPA on Midnight) it uses hash-KES votes compressed with
Approximate Lower Bound Arguments (ALBA): measured at 134 KB per certificate for a 500-seat
committee, below the best published lattice multisignature we found (about 190 KB), with hash
functions as the only assumption. It builds each chain's finality evidence in that chain's own
format: GRANDPA justifications with Substrate's verification rules for Midnight (54 KB at 100
authorities) and Peras certificates for Cardano. In a simulator that runs real nodes, finality runs on these
certificates, and the strongest withholding attacker tried, one that plans from its own leader
schedule, gains a few points of chain share without breaking settlement. Registration gossip that is
eclipsed, bounded, adversarially routed or confined to a sparse graph changed no recorded chain
outcome there, and blocks confined to a sparse graph cost rollbacks but not settlement.

New in this draft is a layer 2: an optimistic rollup that settles on Cardano and pays out on
Midnight and back. Its accounts sign with ML-DSA-44, its operator pays the fees on both chains,
and a false batch is reverted by one Cardano transaction. It has run from end to end on Cardano
Preprod and Midnight Preview with test funds. It is separate from the consensus protocol and does
not rest on the proof gaps below, and it has trust assumptions of its own.

This paper says exactly how much of that is proven. The central claim, that Praos keeps its
guarantees when its VRF is replaced by the iVRF under Tesseract's commitment-timing rules, is
**not yet proven**. Later review found that section 4.3's printed classical proof misses child
targets and needs explicit distinct-root scope; a repair is open and unmerged. All four
iVRF-to-Praos proof gaps remain gaps, and seeded simulator numbers spanning three or more epochs
predate the open epoch-nonce defect in issue #285 and may move.

## Since draft 0.10

| What | In draft 0.10 | In draft 0.12 | Where |
|---|---|---|---|
| Layer 2 for Cardano and Midnight | None | Run on both test networks | [Section 12](#12-a-layer-2-for-cardano-and-midnight) |
| Transfers in one Cardano transaction | None | 820 | [Section 12.3](#123-what-fits-in-a-batch-measured) |
| Moving funds to Midnight and back | None | Full round trip, on test networks | [Section 12.5](#125-to-midnight-and-back) |
| ML-DSA-44 signature checked on Cardano | None | In two transactions | [Section 12.4](#124-checking-a-post-quantum-signature-on-cardano-measured) |
| GRANDPA justifications from the wire | No strict decoder | Decoded, 0 of 32,256 altered copies accepted | [Section 9](#9-hardware-and-ai-attacks) |
| A Genesis switch away from a finalized block | Possible | Refused | [Section 3.8](#38-chain-selection-spec-8a-pr-13) |
| Finality under an even split of honest stake | Not tested | Breaks at 1/3, as predicted | [Section 8.5](#85-finality-with-post-quantum-votes-measured-weak-evidence) |
| Labelled claims | 40 | 52 | [Section 14](#14-claim-register) |
| Praos proof gaps still open | 4 | 4 | [Section 6.3](#63-proof-strategy) |

## 1. How to read this paper

"Provable" in cryptography means: a precise statement, a precise model, and a proof that
reduces the statement to well-studied assumptions. Most of a consensus protocol's security
case is a chain of such statements, and a chain is only as strong as its weakest link. So every
claim below carries one of these labels:

| Label | Meaning |
|---|---|
| **[Proven]** | Proved in this paper. The proof is written out here, and is short enough to check by hand. It has not been peer reviewed. |
| **[Cited]** | Proved in a peer-reviewed paper or fixed by a standard. We give the reference and the exact conditions under which it applies. |
| **[Measured]** | Produced by code in the repository, with the file that holds the raw result. |
| **[Estimate]** | Arithmetic from published figures. Not measured. |
| **[Conjectured]** | We believe it and give a proof sketch or an argument, but no complete proof exists. |
| **[Gap]** | A known missing piece in the design or code, with where it is tracked. |

"The prototype" means the Rust code at github.com/Kshot3000/Tesseract. Where a result depends on
code in the repository, the PR number is given. Merged progress is described as merged; open
PRs #392, #394 and #395 and their repair comments are labelled open and unmerged wherever they
are mentioned.

**Short answer to "is Tesseract provably secure?"** Not yet. The hand-written hash KES still
needs a proof for its exact construction or an audit, section 4.3's printed classical lemma is
under repair, and the composition, "Praos with the iVRF", is a conjecture (section 6). The
protocol is also not yet proven against quantum adversaries in the formal sense (section 7).

## 2. Background and threat

### 2.1 Ouroboros Praos

Praos (David, Gaži, Kiayias and Russell, Eurocrypt 2018, ePrint 2017/573) divides time into slots
grouped into epochs. A stake pool with relative stake $\sigma$ leads a slot if its VRF output on
(epoch nonce, slot) falls below $\phi_f(\sigma) = 1-(1-f)^\sigma$, where $f$ is the active-slot
coefficient (1/20 on Cardano). Leaders sign headers with a KES key whose old periods are erased,
so a pool corrupted later cannot re-sign the past. VRF outputs from the first part of each epoch
feed the next epoch's nonce. Nodes follow the longest valid chain and never roll back more than
$k$ blocks.

Praos's security theorems, which Tesseract aims to inherit, are stated in section 6.1.

### 2.2 What a quantum computer breaks

**[Cited]** A cryptographically relevant quantum computer running Shor's algorithm recovers an
elliptic-curve secret key from its public key. Babbush, Zalcman, Gidney et al. (arXiv
2603.28846, 2026) estimate fewer than 1,200 logical qubits and under 90M Toffoli gates for
256-bit ECDLP, which is under 500,000 physical qubits at a $10^{-3}$ error rate, running in
minutes. Independent review of this citation (issue #6, VERIFY-1) confirmed these figures.

| Praos component | Primitive today | Effect of Shor |
|---|---|---|
| Leader election | ECVRF over Ed25519 | Learn every pool's private schedule; produce valid proofs for victims' slots |
| Block signing (KES) | Sum6KES over Ed25519 | Recover past leaf keys from public leaf keys, so forward security fails and long-range forks return |
| Cold key, operational certificate | Ed25519 | Impersonate any pool |
| Committee votes (Mithril, Peras, Leios) | BLS12-381 | Forge stake certificates |
| Hashes | Blake2b-256 | Not broken. Grover gives at most a square-root speed-up on preimage search |

Every item above needs only public data, so historical blocks are as exposed as future ones.
That is why the migration (section 5) ends with a checkpoint.

### 2.3 Adversary model

Tesseract targets the following adversary, which is Praos's adversary with quantum power added:

1. It controls less than half of the active stake (more precisely, the honest-stake condition of
   Praos's theorem in section 6.1 must hold).
2. It can delay messages by up to $\Delta$ slots (the semi-synchronous model) and corrupt parties
   adaptively.
3. It runs in quantum polynomial time (QPT): it can run Shor and Grover, and may query hash
   functions in superposition.
4. It may use any strategy. In particular, machine-learning-driven strategies are covered by
   this definition (section 9).

Out of scope for the consensus protocol: wallet and transaction signatures (ledger layer; ML-DSA is
the intended choice, and section 12 uses it for layer 2 accounts), the network layer (eclipse attacks, peer selection), and Midnight's zero-knowledge proof system.

## 3. The protocol

This section summarises `docs/SPEC.md`. Section numbers in brackets refer to the SPEC.

### 3.1 Primitives

| Role | Instantiation | Assumption |
|---|---|---|
| Hash `H` | Blake2b-256, domain-separated, length-prefixed inputs | Collision and preimage resistance; random oracle in proofs |
| Leader election | iVRF: Merkle commitment to per-slot secrets (ePrint 2022/993) | Hash only |
| Block signing, default | Hash KES: WOTS+ one-time key per slot, two-layer tree (XMSS^MT profile, n = 16 B, w = 16) | Hash only (tweakable hash) |
| Block signing, option | Merkle tree of 64 ML-DSA-44 period keys (FIPS 204) | Module-LWE/SIS |
| Cold key | SLH-DSA-SHA2-128s (FIPS 205) | Hash only |
| Committee votes | Hash-KES votes with an ALBA Telescope certificate (ePrint 2023/1655) | Hash only (random oracle) |
| Classical leg in the hybrid era | Ed25519 | Discrete log (not post-quantum) |

### 3.2 Keys

Each pool holds an SLH-DSA cold key (pool id = $H(\text{cvk})$), a KES key covering 64 periods of
36 hours, and an iVRF master seed from which one iVRF key per epoch is derived. The cold key
signs an operational certificate $(\text{kes\_pk}, \text{counter}, \text{start\_period},
\text{scheme\_id})$, which is **registered on chain** rather than carried in every header [SPEC
§7a]. A new certificate with a higher counter becomes current a fixed activation delay after the
slot its registration landed in (equal to the stability window), so every node agrees on which
certificate was current at every slot, even across rollbacks (PR #24). The price: revoking a
compromised hot key also takes that delay.

### 3.3 Leader election with the iVRF [SPEC §5]

For pool $P$ and epoch $e$ with $N$ slots:

$$v_i = H(\texttt{ivrf/value}, \text{seed}_e, e, i), \qquad C_{P,e} = \mathrm{MerkleRoot}\big(H(\texttt{ivrf/leaf}, v_i)\big)_{i<N}.$$

The pool registers $C_{P,e}$ on chain. To claim slot index $i$ under epoch nonce $\eta_e$ it reveals
$\pi = (v_i, \text{path}_i)$, and everyone computes

$$y^{\text{lead}} = H(\texttt{ivrf/leader}, C, v_i, \eta_e, i), \qquad y^{\text{nonce}} = H(\texttt{ivrf/nonce}, C, v_i, \eta_e, i).$$

$P$ leads slot $i$ iff $y^{\text{lead}} / 2^{256} < \phi_f(\sigma_P)$. The comparison is exact, with
big-integer fixed-point arithmetic in the style of Cardano's `checkLeaderValue` (PR #10). (Independent review: PASS, issue #6 VERIFY-2.)

The proof is $32 + 32\lceil\log_2 N\rceil$ bytes, 640 bytes at $N = 432{,}000$.

<!-- fig:ivrf -->

### 3.4 The commitment-timing rules [SPEC §7, PR #14]

The iVRF's committed secrets and openings are fixed the moment $C_{P,e}$ is fixed; leader and nonce values also depend on $\eta_e$. So the commitment, and the stake it is
weighted by, are intended to be fixed before anything that influences $\eta_e$ exists. $\eta_e$ is built
from blocks in epoch $e-1$. Two rules aim at that condition; section 6.3 records an open,
unmerged-research empty-window trace in which they do not give a fresh beacon:

- **Rule 7.0 (stake snapshot).** $\sigma_P$ for epoch $e$ is the stake at the first slot of
  epoch $e-1$.
- **Rule 7.1 (settled commitments).** $C_{P,e}$ must be registered at a slot $s$ with
  $s + \text{stability\_window} \le$ the first slot of epoch $e-1$. The stability window
  ($3k/f$ = 129,600 slots on mainnet) is deeper than any rollback, so a fork cannot swap a
  commitment. The first registration for an epoch is final.

Both rules are implemented (PR #14), including the two fixes independent review (VERIFY-2)
asked for (PR #28): a pool registered after genesis now waits for the next snapshot instead of
entering the current one, and the test parameters' stability window (1,200 slots, about 60
blocks) now sits well above the simulator's $k = 20$. Registrations ride inside block bodies
(PR #23), so they exist only on the branch that carries them and are re-submitted from a mempool if
that branch rolls back (PR #26). The security argument in section 6 still has to settle when both rules give its beacon condition; the empty-window trace shows timing alone is not universal.

Two simulator tests pin what happens when a registration goes wrong (PRs #52, #56). A pool that
never submits its commitment for an epoch, or whose commitment is rolled back after rule 7.1's
window closes and re-submitted too late, forges no valid block in that epoch, while every other
pool forges normally. A missed registration costs the pool one epoch and cannot be repaired late:
the rule working as intended. The mempool that carries registrations is bounded at 1,024 pending
entries (PR #58). On overflow it evicts the oldest fresh submission first and keeps re-broadcasts
after a rollback, so a pool's only recovery path is the last thing dropped. That is an
implementation choice, not a security proof, and fees are out of scope.

### 3.5 Block signing [SPEC §4, §4b]

The default KES is a two-layer hash-based tree. The top layer has one WOTS+ key per KES period.
Each period's bottom layer has one WOTS+ key per slot, and the period's top key signs the bottom
root once. A header signature is (period, slot offset, pub_seed, WOTS+ signature on the header
digest, bottom path, top WOTS+ signature on the bottom root, top path): 1,516 bytes at mainnet
parameters. Everything after the bottom path is the same for a whole period, so the anchored
schemes (ids 0x06 and 0x07, SPEC §7b) register that half once per pool per period, as a 727-byte
registration, and a header carries only the 834-byte slot half (or, if its branch lacks the
anchor, the full signature, which registers it; section 8.1). All hashing inside the KES is a tweakable hash keyed by a per-key public seed and a
structured address (layer, period, key index, chain, step), as in SPHINCS+.

Each WOTS+ key may sign only once. The signer refuses to sign at or below the last slot offset it
signed in a period. Forward security comes from a seed chain $s_{t+1} = H(s_t)$ whose old values are
erased.

<!-- fig:kes -->

### 3.6 Header and validity rules

A header is `scheme_id ‖ HeaderBody ‖ credentials`, where every signature covers
`"tesseract-header-v1" ‖ HeaderBody` and `HeaderBody` contains the scheme id (PR #16). A header at
slot $s$ from pool $P$ is valid iff [SPEC §7 on PR #16]: the stake and commitment rules above
hold; the slot, parent hash and block number extend the tip; the iVRF proof verifies against
$C_{P,e}$; the leader check passes; `scheme_id` equals the id the era schedule assigns to slot $s$
and the header carries exactly that id's credentials (checked before any cryptography); the pool's
registered certificate for that id matches; each required signature verifies; and, at the
checkpoint height, the block matches the checkpoint.

### 3.7 Epoch randomness [SPEC §8]

$\eta_0$ is fixed at genesis and $\eta_1 = H(\eta_0)$. During epoch $e$, each valid block in the first
`nonce_cutoff` slots (288,000 of 432,000 on mainnet) updates $\text{acc} \leftarrow H(\text{acc},
y^{\text{nonce}})$, and $\eta_{e+1} = H(\eta_e, \text{acc})$. This is Praos's construction with the
iVRF's nonce output.

### 3.8 Chain selection [SPEC §8a, PR #13]

Longest valid chain, with no rollback deeper than $k$ (2,160 on mainnet). Two blocks for the same
slot on the same parent are ordered by leader output, smaller wins, so the winner does not depend on
arrival order (PR #40); other equal-length forks keep the current chain. A node bootstrapping from
scratch instead compares candidate chains by Ouroboros Genesis's density rule: more blocks in the
stability window after the fork point wins (PR #42). Nine deterministic bootstrap scenarios
measure that rule's decisions **[Measured]** (PR #192, `bench/results/genesis-density.md`): a
denser but shorter chain beats a longer sparse one when the rollback it needs is within $k$ and is
refused when it is not, with the boundary exactly at $k$; equal density falls back to length, and
a full tie keeps the current chain. This measures selection among chains a node already holds, not
how a bootstrapping node finds them. An optional finality gadget (section 8.5)
pins the ordinary chain-selection path at a block that more than two thirds of stake voted for.
The
bootstrap switch now has the same guard: it refuses a denser chain that does not descend from the
finalized block, which closes issue #197 (PR #504). Tests pin the refusal in the chain store; the
simulator has not measured the two rules together.

## 4. Security of the building blocks

Throughout, $\lambda$ is the security parameter, $H$ is modelled as a random oracle with
256-bit output where stated, and "negligible" means smaller than any inverse polynomial in
$\lambda$.

### 4.1 Hash assumptions

**[Cited]** For a 256-bit hash, the best known classical attacks need about $2^{256}$ work for
preimages and $2^{128}$ for collisions. Grover's algorithm reduces preimage search to about
$2^{128}$ quantum queries. The Brassard-Høyer-Tapp collision algorithm needs about $2^{85}$ queries
but also $2^{85}$ qubits of quantum-accessible memory, so in practice quantum collision search on
256-bit outputs is not believed to beat $2^{128}$. Zhandry (QIC 2015) proved that $\Theta(2^{n/3})$
queries are necessary and sufficient to find a collision in a random function with $n$-bit output.

The hash KES uses 16-byte ($n = 128$-bit) chain values with tweakable hashing, the same setting as
SLH-DSA-128, which NIST places in security category 1. Its security rests on (multi-target)
second-preimage resistance and one-wayness of the tweakable hash, not on collision resistance.

### 4.2 iVRF uniqueness

**Lemma 1 (uniqueness) [Cited, and Proven for Tesseract's encoding].** For any commitment $C$,
any index $i$ and any adversary that outputs two valid openings $(v, \text{path}) \neq (v',
\text{path}')$ for $(C, i)$, one can extract a collision in $H$.

*Source.* Esgin et al., ePrint 2022/993 (AsiaCCS 2023), Theorem 5.1: computational full
uniqueness from collision resistance, for an **adversarially generated** public key.

*Proof for Tesseract's encoding.* The verifier requires a path of exactly
$\lceil\log_2 N\rceil$ nodes and uses the bits of $i$ to decide left or right at each level, so two
valid openings for the same $i$ recompute the root along the same tree positions. Leaf and inner
nodes use distinct domain tags (`ivrf/leaf`, `merkle/node`). If $v \neq v'$, the two leaf hashes
either differ, in which case the first level at which the two recomputed values agree gives a
collision of `merkle/node`, or they are equal, which is a collision of `ivrf/leaf`. If $v = v'$
but the paths differ, the first differing sibling gives a collision by the same argument. ∎

Consequence: for each $(C, i)$ there is at most one $v$ an efficient adversary can open, so at most
one $(y^{\text{lead}}, y^{\text{nonce}})$ pair per pool per slot.

### 4.3 iVRF leader election under adversarial keys

Praos needs more than uniqueness. It needs leader outputs that are **unpredictable even when the
adversary generates its own keys** (Praos's $\mathcal{F}_{\text{VRF}}$ guarantees this). The iVRF
paper proves pseudorandomness only for honestly generated keys (Theorem 5.2 there), so we cannot
cite it for this. Tesseract's intended schedule fixes the commitment before a fresh nonce and
hashes that nonce into the output; section 6.3 records an empty-window trace in which the current
timing rules do not give that freshness. The following lemma states the intended distinct-root game.

**Lemma 2 (leader outputs are fresh coins) [Conjectured, classical random-oracle model; proof text under repair].** Model $H$
as a random oracle with 256-bit output. Consider an adversary $\mathcal{A}$ making at most $q$
oracle queries, in the following game:

1. $\mathcal{A}$ outputs a set of commitments $C_1, \ldots, C_m$ (its pools for the epoch).
2. A nonce $\eta$ is sampled uniformly from $\{0,1\}^{256}$, independently of $\mathcal{A}$'s view,
   and given to $\mathcal{A}$.
3. $\mathcal{A}$ outputs openings for any set of pairs $(j, i)$.

For each $(j, i)$, let $L_{j,i}$ be the event that $\mathcal{A}$ outputs a valid opening $v$ for
$(C_j, i)$ with $H(\texttt{ivrf/leader}, C_j, v, \eta, i) < T_j$, for thresholds $T_j$ fixed in step 1.
Then there are independent events $L^*_{j,i}$ with $\Pr[L^*_{j,i}] = T_j / 2^{256}$ such that

$$\Pr\big[\exists (j,i): L_{j,i} \wedge \neg L^*_{j,i}\big] \;\le\; \varepsilon,$$

for a negligible $\varepsilon$ whose exact budget and constant the open repair must settle. Draft 0.8 printed $(2q^2+q)/2^{256}$ here; that constant is not certified.

In words, the intended statement is that, up to a negligible error, distinct adversarial roots
give independent coins with the honest probability. **Correction [Gap].** Open
[issue #390](https://github.com/Kshot3000/Tesseract/issues/390) shows that the `Late` step below
misses child targets: an adversary can query a parent on an arbitrary child digest early and
obtain that digest late. The issue does not by itself refute a distinct-root numerical theorem,
but it refutes the printed implication and does not certify draft 0.8's constant. An independently
reviewed repair comment with deterministic early, late and verification budgets is open and
unmerged; it covers a classical distinct-root game only, not the live cut, duplicate-pool
independence, QROM, an adaptive beacon or Praos. The proof below is retained so the defect can be
checked, not as a completed proof.

*Proof.* Call the oracle queries $\mathcal{A}$ makes before $\eta$ is sampled *early*, and the rest
*late*. For each $(j, i)$, let $v^*_{j,i}$ be the value, if any, for which the early queries
already contain a valid opening for $(C_j, i)$: a query $H(\texttt{ivrf/leaf}, v^*)$ and node
queries that recompute $C_j$ along the path for $i$. If there is none, $v^*_{j,i} = \bot$. Note that
$v^*_{j,i}$ is fixed before $\eta$ exists. Consider three bad events:

- $\mathsf{Coll}$: two queries (early or late) collide. $\Pr \le q^2/2^{257}$. Outside it,
  Lemma 1 says at most one opening exists among the queries for each $(C_j, i)$.
- $\mathsf{Late}$: some late query returns a value equal to the output of an earlier query or to a
  commitment $C_j$. This is how $\mathcal{A}$ would open a $(C_j, i)$ whose leaf it did not compute
  early (it put an arbitrary value in its tree and later found a preimage). Each late answer is
  uniform, and there are at most $q$ values to hit, so $\Pr \le q^2/2^{256}$.
- $\mathsf{Pre}$: some early query has $\eta$ in the nonce position of an `ivrf/leader` input. Since
  $\eta$ is uniform and independent of the early queries, $\Pr \le q/2^{256}$.

Outside these events, any valid opening $\mathcal{A}$ outputs for $(C_j, i)$ uses exactly
$v^*_{j,i}$. The points $x_{j,i} = (\texttt{ivrf/leader}, C_j, v^*_{j,i}, \eta, i)$ were not queried
early, and they are distinct for distinct $(j, i)$ when the commitments are distinct. So the oracle
answers at these points are independent and uniform. Define $L^*_{j,i}$ as "the answer at $x_{j,i}$
is below $T_j$" (and choose it as an independent coin of the same bias when
$v^*_{j,i} = \bot$). Then $L_{j,i} \Rightarrow L^*_{j,i}$ outside the bad events, and the sum of
their probabilities is at most $(2q^2 + q)/2^{256}$. *(Defective draft 0.8 proof retained for checking; the `Late` step is the hole.)*

*Duplicate commitments.* If two identities register the same root and use the same opening and
equal threshold, their leader events coincide: joint eligibility is $p$, not $p^2$ for independent
coins (open [issue #390](https://github.com/Kshot3000/Tesseract/issues/390)). The ledger's
per-pool map does not supply the distinct-root scope the repaired game needs. Identity binding or
an explicit duplicate rule is therefore part of the open proof and protocol work, not a detail the
lemma already covers.

*Notes on the lemma.*

- **Where the timing rules enter.** Step 2 requires $\eta$ to be independent of $\mathcal{A}$'s
  view when the commitments **and thresholds** are fixed. Rule 7.1 fixes the commitments and rule
  7.0 fixes the stake, hence the thresholds $T_j$, on the intended schedule. The empty-window
  trace in section 6.3 shows that schedule does not universally make $\eta$ fresh. Without
  rule 7.0 an adversary could register many zero-stake pools, wait, and move stake to the pool with
  the best schedule. That was the grinding path VERIFY-1 found.
- **The nonce is not uniform in reality.** The adversary influences $\eta_e$ by choosing which of
  its blocks to publish before the cutoff. Praos models this with a *resettable leaky beacon*
  $\mathcal{F}^{\tau,r}_{\text{RLB}}$: the adversary may see the next nonce early and resample it up
  to $r$ times. The intended Lemma 2 would have to apply to each of the $r$ candidate nonces before one could say the adversary is choosing
  among at most $r$ independent draws of the whole leader schedule, which is exactly what
  $\mathcal{F}_{\text{RLB}}$ grants it in Praos. Section 6 relies on this.
- **Honest pools.** For an honestly generated key, $v_i = H(\texttt{ivrf/value}, \text{seed}_e, e, i)$
  with a secret seed, so in the random-oracle model each unrevealed $v_i$ is uniform and independent
  of everything the adversary sees until the pool reveals it or is corrupted. Hence honest
  leaders stay private until they publish, which is what Praos's adaptive-corruption argument uses.
  **[Proven, ROM]** by that secret-seed argument. In the standard model, the iVRF paper's Theorem
  5.2 gives the analogous property from PRG and PRF security **[Cited]**.
- **Range extension.** $y^{\text{lead}}$ and $y^{\text{nonce}}$ are oracle answers on inputs with
  different tags, so they are independent, as with Praos's range-extended VRF since Babbage.

### 4.4 Forward-secure block signing

**Proposition 3 (hash KES is forward secure) [Conjectured, proof sketch].** If the tweakable hash
is a multi-target second-preimage-resistant, one-way function family (or a random oracle), and
the signer never uses a WOTS+ key twice, then an adversary that corrupts the signer at slot $s$
cannot forge a signature for any slot before $s$ that the signer did not already sign, except with
negligible probability.

*Sketch.* This is the forward-security argument for XMSS (Buchmann, Dahmen and Hülsing, PQCrypto
2011) applied to Tesseract's two-layer profile. (1) Seeds for periods before $t$ are erased, and
recovering $s_{t'}$ for $t' < t$ from $s_t$ inverts a hash chain (a forward-secure PRG in the
sense of Bellare and Yee, CT-RSA 2003). (2) Without those seeds, the WOTS+ secret keys for earlier
slots are pseudorandom to the adversary. (3) A forgery then yields either a WOTS+ forgery under an
unused or once-used key, which breaks WOTS+ one-time unforgeability (Hülsing, AFRICACRYPT 2013), or
a second Merkle opening of an existing root, which breaks second-preimage resistance of the
tweakable hash. Tesseract's tweakable hash and addressing follow SPHINCS+, whose tight
random-oracle proof was given by Hülsing and Kudinov (Asiacrypt 2022).

*Why only conjectured.* The code is hand-written, and its exact derivation of secrets
($H(s_t, \texttt{top})$, $H(s_t, \texttt{bottom})$) and its address layout have not been checked
against a written proof or by an outside reviewer. Independent review found the size arithmetic
and the forward-security reasoning sound (VERIFY-1), but that is not a proof.

**Remark (message digest).** The WOTS+ key signs a 128-bit tweakable-hash digest of the header. A
malicious pool can find two headers with the same digest with about $2^{64}$ classical work and use
one signature for both. This lets a pool equivocate without burning its one-time key, but it does
not affect Praos's properties, which already allow adversarial pools to equivocate. It does matter
if equivocation evidence is ever used for slashing; a 256-bit randomised digest would remove it.

The one-time property depends on remembering the last signed slot across restarts, which
VERIFY-1 rated the most important implementation item. It is persisted write-ahead: the forger
writes a checkpoint atomically to disk *before* releasing each signature, refuses to sign if the
write fails, and restores from it on startup (PRs #30, #31). That local guarantee covers a crash
and restart, not a restore from an older disk image (PR #152).

**External monotonic anchor [Measured, reference model].** The adopted primary defense is state
outside the restorable image. An opt-in anchored forger reserves each hash-KES position on the
anchor before creating a signature, releases nothing on refusal or unavailability, and treats an
anchor ahead of local state as authoritative ([PR #222](https://github.com/Kshot3000/Tesseract/pull/222)).
Against an in-memory reference adapter kept alive across a simulated rollback of only the local
file, same- and cross-period rollbacks reopened nothing, wrong-key and unavailable-anchor cases
failed closed, and cloned signers racing one slot produced one release. Persisted local history
and a signer-scoped anchor history now also refuse reused keys, stale clones and a rollback past a
rotation in separate instances sharing that in-memory model
([PR #262](https://github.com/Kshot3000/Tesseract/pull/262); rotation-seed refusal began in
[PR #230](https://github.com/Kshot3000/Tesseract/pull/230)). Hash-KES derivation v2 binds tree
parameters into key identity, so parameter drift fails identity checks; earlier timings were
measured on v1 keys and were not remeasured for v2
([PR #284](https://github.com/Kshot3000/Tesseract/pull/284)).

The limits are part of the claim **[Gap]**. The trait and in-memory adapter do not prove a
production TPM, HSM, separate signer or witness adapter's atomicity, durability or separation from
the image. Anchoring is opt-in, lost-anchor recovery is not built, the C ABI per-key callback has
no key history, and a malicious holder of an exportable key can sign around software checks.
Vote, AURA and GRANDPA hash-KES paths are not wired to a checkpoint or anchor: seed-only restore
released a different message at an already-used position on each path in
[PR #227](https://github.com/Kshot3000/Tesseract/pull/227). The original unanchored cross-period
pin remains [issue #158](https://github.com/Kshot3000/Tesseract/issues/158).

**Proposition 4 (ML-DSA KES) [Cited components, Proven composition by standard argument].** The
optional KES is a Merkle tree over 64 ML-DSA-44 public keys with a hash-chain seed. Its forward
security follows from EUF-CMA of ML-DSA (FIPS 204; security proofs in the quantum random-oracle
model are given by Kiltz, Lyubashevsky and Schaffner, Eurocrypt 2018, for the Fiat-Shamir-with-aborts framework ML-DSA follows) plus the same seed-chain and Merkle-binding
arguments as above. The composition is standard and short; we do not reproduce it.

### 4.5 Cold keys

**[Cited]** SLH-DSA-SHA2-128s (FIPS 205) is EUF-CMA secure at NIST category 1 under hash
assumptions only. It signs an operational certificate a few times a year, so its 7,856-byte
signature never appears in a header.

### 4.6 The hybrid era

In the hybrid era a header carries an Ed25519 signature **and** a post-quantum KES signature over
the same bytes, and both must verify.

**Theorem 5 (AND-combiner) [Proven].** Let $\Sigma_1, \Sigma_2$ be signature schemes and let
$\Sigma_\wedge$ sign $m$ with both and accept iff both verify. If either $\Sigma_1$ or $\Sigma_2$ is
EUF-CMA secure, so is $\Sigma_\wedge$.

*Proof.* Suppose $\Sigma_1$ is secure (the other case is symmetric) and $\mathcal{A}$ forges for
$\Sigma_\wedge$ with probability $\epsilon$. Build $\mathcal{B}$ against $\Sigma_1$: it receives
$pk_1$, generates $(pk_2, sk_2)$ itself, answers each signing query $m$ with
$(\text{Sign}_1\text{-oracle}(m), \text{Sign}_2(sk_2, m))$, and when $\mathcal{A}$ outputs a forgery
$(m^*, \sigma^*_1, \sigma^*_2)$ on a fresh $m^*$, outputs $(m^*, \sigma^*_1)$. Since $\Sigma_\wedge$
accepts only if $\sigma^*_1$ verifies, and $m^*$ was never queried, $\mathcal{B}$ wins with
probability $\epsilon$. ∎

This is the "concatenation" combiner analysed by Bindel, Herath, McKague and Stebila (PQCrypto
2017). The point for migration: the hybrid era is secure against a quantum attacker as long as the
PQ scheme holds, and against a flaw in a young PQ scheme or in Tesseract's own hash-KES code as
long as Ed25519 holds. An OR-combiner would only be as strong as the weaker scheme.

### 4.7 Scheme binding and no downgrade

**Proposition 6 (no cross-era reuse) [Proven].** Assume each component signature scheme is
EUF-CMA. Then no efficient adversary can produce a header that validates under scheme id $a$ from a
signature the honest pool produced under scheme id $b \ne a$, and no header is accepted with a
scheme id other than the one the era schedule assigns to its slot.

*Proof.* The second claim is a rule check: validation looks the expected id up in the era
schedule (rule 5) and rejects any other value before any signature is checked; the header cannot
influence the lookup. For the first, the signed bytes are
`"tesseract-header-v1" ‖ HeaderBody` and `HeaderBody` contains the scheme id, so a header with id
$a$ has different signed bytes from every honest header with id $b$. Accepting it needs a valid
signature on a message the honest pool never signed, which is a forgery. In particular, stripping
the Ed25519 signature off a hybrid header and relabelling it PQ-only fails twice: the schedule
rejects the label, and the PQ signature does not cover the new bytes. ∎

### 4.8 The checkpoint

**Proposition 7 (checkpoint pins history) [Proven, under collision resistance].** If a node is
configured with checkpoint $(n, c)$ with $c = H(\texttt{checkpoint}, \text{hash}(B_n),
\text{hash}(\text{schedule}))$, then every chain the node accepts contains $B_n$ at height $n$, and
hence (by the hash chain of `prev` pointers) the exact history before it, unless the adversary
finds a collision in $H$.

*Proof.* Rule 9 rejects any block at height $n$ whose checkpoint value differs from $c$. Two
different blocks (or schedules) giving the same value is a collision. Each block names its
parent's hash, so equal blocks at height $n$ imply equal histories below $n$, again up to
collision. ∎

What this does **not** prove: that the checkpoint value nodes are configured with is the right
one. That is a social and release-engineering assumption, as with Cardano's hard-fork
combinator and Genesis bootstrap. Section 6 of `docs/ouroboros-pq.md` proposes attesting it with a
PQ Mithril-style certificate.

### 4.9 Vote certificates

Fast settlement on Cardano (Peras) and finality on Midnight (GRANDPA) need a committee to vote on
blocks, and a compact certificate that enough of it did. Today both use BLS12-381 aggregate
signatures, which Shor breaks. Hash-based signatures do not aggregate, so a quorum of 450 raw
1.4 KB votes is 634 KB. Tesseract replaces aggregation with an *argument of knowledge of many
votes* that reveals only a small, hash-selected sample.

**Votes [SPEC §12, `src/vote.rs`].** A seat signs $H(\texttt{tesseract/vote/v1}, \text{scheme\_id},
r, B)$ for round $r$ and block $B$ with its hash-KES key, using KES slot $r$. Each WOTS+ key signs
once, so the signer's one-time-key guard also refuses a second vote in the same round: an honest
seat cannot equivocate by accident.

**[Cited]** Chaidos, Kiayias, Reyzin and Zinovyev (Eurocrypt 2024, ePrint 2023/1655) define
Approximate Lower Bound Arguments (ALBA): a prover holding at least $n_p$ valid elements convinces a
verifier that more than $n_f < n_p$ exist, by revealing a small subset chosen by the random oracle.
No trusted setup, no new assumption.

<!-- fig:telescope -->

**Telescope, as implemented.** Each seat falls in a bin $b(s) = H(\texttt{bin}, r, B, s) \bmod n_p$. A
proof is a start index $j < \text{starts}$ and a chain of seats $s_1, \ldots, s_u$ such that, with
$c_0 = H(\texttt{start}, r, B, j)$ and $c_i = H(c_{i-1}, s_i)$, every step lands in the bin the
chain so far points to, $b(s_{i}) = c_{i-1} \bmod n_p$, and a final filter passes,
$H(\texttt{final}, c_u) < q \cdot 2^{64}$. Seats may repeat; each distinct vote is sent once. The
prover finds a chain by depth-first search over its votes; the verifier recomputes about $2u$
hashes and checks each distinct vote.

**Proposition 10 (certificate soundness) [Proven, classical ROM, for the parameters used].** Fix a
round $r$ and block $B$, and let $S$ be the set of seats holding a valid vote for $(r, B)$: every
corrupted seat, and every honest seat that voted for $B$. Unless the adversary forges a hash-KES
signature, every seat in an accepted certificate lies in $S$. If $|S| \le n_f$, the probability
over the random oracle that any accepting certificate for $(r, B)$ exists is at most

$$\text{starts} \cdot q \cdot \left(\frac{n_f}{n_p}\right)^{u} + \frac{Q^2}{2^{256}},$$

where $Q$ counts oracle queries. The parameters in use push the first term below $2^{-128}$.

*Proof.* Every hash in the certificate is computed from $(r, B, j)$ and seat indices, never from
signature bytes, so the set of candidate chains is fixed by $S$. Outside an oracle collision (the
second term), each $c_i$ is a fresh uniform answer on a distinct input, independent of the bins,
which use a different domain tag. A
fixed sequence of $u$ seats from $S$ therefore passes step $i$ with probability $1/n_p$, and the
filter with probability $q$. Summing over the $\text{starts} \cdot |S|^u$ sequences bounds the
expected number of accepting chains by $\text{starts} \cdot q \cdot (n_f/n_p)^u$, and Markov's
inequality bounds the chance that one exists. ∎

Three remarks on the proposition:

- **Why seats, not signatures.** A malicious seat can reuse its own one-time keys to produce many
  distinct valid signatures for one vote. If those bytes fed the hash, it could keep whichever
  variant wins and so buy extra tickets. The first prototype had that flaw; a test now pins the
  fix (`lottery_ignores_signature_bytes`).
- **What a certificate proves.** More than $n_f$ seats signed $B$, not that $n_p$ did, and not
  that they are honest. To assure $h$ honest votes against $a$ corrupted seats, set
  $n_f = h + a - 1$. That narrows the gap $n_p - n_f$, and size grows quickly as it narrows.
- **Grinding over blocks.** An adversary may try many candidate blocks. Each try costs at least one
  oracle query and succeeds with probability below $2^{-128}$, so 128-bit soundness is per query,
  as in ALBA.

**Completeness [Measured].** An honest prover with $n_p$ votes fails only if no start yields a
chain. We bound this by a branching process with $\text{Binomial}(n_p, 1/n_p)$ offspring and pick
$\text{starts}$ for failure below $2^{-40}$. A test checks the model against the real search over
4,000 rounds (`telescope_model_matches`).

**Short votes [Measured].** About half of every vote is the same for all votes a seat casts in one
KES period: the top WOTS+ signature on the period's bottom root, and its path. Tesseract registers
that half once per seat per period as a *period anchor* (694 B; the first valid anchor wins), and
a *short vote* carries only the per-slot half (726 B instead of 1,408 B). Checking a short vote
against its anchor checks exactly what full verification checks; a test pins the equivalence.

**[Cited]** The nearest lattice alternative we found, the Lemur multisignature submitted to NIST's
threshold call, reports 190.3 KB at 1,024 signers for 128-bit security under Module-LWE/SIS
(research code). Section 8.4 has the measured Telescope figures: 134 KB, on hash functions alone.

**[Conjectured]** Composed with the finality rule, a certificate gives the same guarantee as the
votes it samples. The proposition covers one certificate; a protocol proof also needs how the
committee is sampled, and the finality protocol's own analysis (section 8.5).

## 5. Migration: classical, hybrid, post-quantum-only

PR #16 implements the route chosen for the project:

1. **Classical era (today).** Scheme id 0x01: Ed25519 only.
2. **Hybrid era.** Ids 0x02 (hash KES), 0x04 (ML-DSA KES) or 0x06 (anchored hash KES): both
   credentials required, both verified (Theorem 5). Cost: 64 bytes per header.
3. **Post-quantum-only era.** Ids 0x03, 0x05 or 0x07: Ed25519 forbidden.
4. **Checkpoint at cutover.** Classical-era history can be forged by a quantum adversary, so the
   hard fork that ends the hybrid era names a checkpoint at or after the last classical-only
   block (Proposition 7). Hybrid-era blocks stay safe without it, because their PQ signatures
   still bind them.

The scheme-id registry is append-only: an id's meaning never changes, unknown ids are rejected,
and the expected id comes only from the era schedule, so there is no negotiation to downgrade
(Proposition 6). Operational certificates are bound to one id, so a hybrid-era certificate is
useless after cutover.

<!-- fig:migration -->

**[Conjectured]** The protocol stays secure across the era boundaries. The per-era argument is
Praos's, and Propositions 6 and 7 cover the boundary-specific attacks we know of (relabelling,
cross-era signature reuse, history replacement). A full argument needs the hard-fork combinator's
own analysis, which Cardano has not published as a formal proof either.

**[Gap]** The prototype's classical leg is a plain Ed25519 key per certificate, not Sum6 KES, and
it uses the iVRF in every era. On Cardano the ECVRF would be replaced by the iVRF at the start of
the hybrid era, with its own registration lead time (rule 7.1).

**Deadlines [Cited, checked 9 December 2026].** NIST IR 8547 (final, October 2026) deprecates
quantum-vulnerable public-key algorithms after 2030 and disallows them after 2035. Neither
ecosystem has chosen a scheme. Cardano's CPS-0030 (consensus) and CPS-0027 (Plutus) are problem
statements with empty lists of proposed solutions; Midnight's MPS-0050 (post-quantum confidentiality
for shielded notes, accepted November 2026) and MPS-0051 (post-quantum authorisation for unshielded
spending) are open. So Tesseract's choices conflict with no adopted direction. That is a statement
about the public record, not a security claim (`docs/threat-model.md`).

**Owners who never migrate [Cited; Gap].** The cutover says when classical keys stop counting, not
what happens to the funds and pools of owners who never move. Three Cardano CIP drafts opened on
7 December 2026 (cardano-foundation/CIPs PRs #1346 to #1348; proposed, not adopted) give the most
complete public answer we found. First, a post-quantum key is attached to an existing credential,
so nothing is forced to move. Then governance and new inflows to legacy addresses are cut off,
then staking rewards. Only years later, and by a fresh governance decision, are legacy signatures
retired, with a quantum-safe recovery proof (knowledge of a parent key above a hardened derivation
step) that stays available until the final stage. Tesseract records that ordering as a candidate
pattern and adopts none of it; the question stays open.

## 6. Main security claim and the open proof

### 6.1 What Praos proves

**Theorem 8 (Praos, dynamic stake) [Cited].** David, Gaži, Kiayias and Russell, *Ouroboros Praos*,
Eurocrypt 2018, Theorem 9 (numbering as in the author manuscript of the Eurocrypt version). Let $R \ge 16k/(1+\epsilon)$ be the epoch
length and $L$ the system's lifetime in slots. If the honest stake fraction $\alpha_H$ satisfies

$$\alpha_H (1-f)^{\Delta} \;\ge\; \frac{1+\epsilon}{2} + \sigma,$$

where $\sigma$ is the maximum stake shift over $R$ slots, then the protocol with access to the
resettable leaky beacon $\mathcal{F}^{\tau,r}_{\text{RLB}}$ ($\tau \le 8k/(1+\epsilon)$) achieves
persistence with parameter $k$ and liveness with parameter $u = 8k/(1+\epsilon)$ throughout $L$
slots of $\Delta$-semi-synchronous execution, with probability
$1 - \exp(\ln L + \Delta + \log r - \Omega(k))$. Instantiating the beacon from the chain's own VRF
outputs (Corollary 3 there) sets $r \approx 8tkq/(1+\epsilon)$ for $t$ adversarial parties making
$q$ queries per slot, with error $\exp(\ln L + \Delta - \Omega(k - \log tkq))$.

The protocol in that theorem is proven in a hybrid model with ideal functionalities for the
VRF ($\mathcal{F}_{\text{VRF}}$, which stays unpredictable under malicious key generation), the KES
($\mathcal{F}_{\text{KES}}$), and genesis ($\mathcal{F}_{\text{INIT}}$). The real protocol replaces
those with concrete constructions proven to realise them in the UC framework. The adversary is
classical PPT.

### 6.2 The claim

**Conjecture 9 (Tesseract inherits Praos) [Conjectured].** Under the conditions of Theorem 8,
against classical PPT adversaries, and with $H$ modelled as a random oracle, Tesseract's PQ-only
era achieves persistence with parameter $k$ and liveness with parameter $u$, with error at most
the Praos bound plus the repaired Lemma 2 error, once that repair is settled, times the number of epochs and beacon resets, plus the forgery advantage
against the KES. Issue #390 does not certify draft 0.8's $(2q^2 + q)/2^{256}$ constant, so this draft does not carry it into the conjecture. The claim is also conditional on rules 7.0 and 7.1 holding with the stability window at least the rollback
bound, and registrations are carried on chain.

### 6.3 Proof strategy

The Praos proof uses its VRF functionality for three things. If the iVRF, under the timing rules,
supplies each of them, the Praos combinatorial analysis (the characteristic-string and fork
arguments) applies unchanged, because that analysis only sees the induced distribution of
slot leaders.

| What Praos needs from $\mathcal{F}_{\text{VRF}}$ | iVRF under rules 7.0 and 7.1 | Status |
|---|---|---|
| (a) One output per party per slot | Lemma 1 | **Proven** (collision resistance) |
| (b) Adversarial parties' leader events are independent coins with probability $\phi_f(\sigma)$, even for keys they generate, given the beacon value | Lemma 2, per beacon value | **Gap** (printed proof under repair, issue #390) |
| (c) Honest parties' outputs hidden until published, so adaptive corruption cannot target future leaders | Note to Lemma 2; iVRF Thm 5.2 | **Proven** (ROM) / **Cited** (standard model) |
| (d) Beacon resets: the adversary's power to bias $\eta$ is no more than Praos's $r$ | Nonce construction and candidate bound still to redo | **Gap** |
| (e) Per-epoch keys and registration fit Praos's dynamic-stake model | Rules 7.0, 7.1 | **Gap**; implemented (PRs #14, #28), model fit unproved |
| (f) KES realises $\mathcal{F}_{\text{KES}}$ | Proposition 3 / 4 | **Conjectured** (hash KES) / standard (ML-DSA KES) |

`docs/ouroboros-pq.md` section 4.6 (PR #54) checks the same question from the other side. It lists
the nine assumptions the iVRF paper's own argument makes in Algorand's setting and labels each for
Praos. That map predates issue #390's correction to Lemma 2's printed proof, so its classical
adversarial-key entry must not be read as unqualified. The four named iVRF-to-Praos gaps remain
**Gap**: Lemma 2 against a quantum adversary, the nonce-grinding bound redone for iVRF outputs,
and whether rule 7.0's stake snapshot and rule 7.1's per-epoch keys fit Praos's dynamic-stake
model. They are items 1 and 2 below, and section 7.

**Open proof research [Gap, unmerged].** [PR #392](https://github.com/Kshot3000/Tesseract/pull/392)
submits QROM, adaptive-beacon, snapshot, rotation and composition arguments, but its review
records nine blocking proof-boundary items and no live Praos bound. Its independently checked
empty-window counterexample matters: a final epoch-0 contributor, with epoch 1 empty, can compute
$\eta_2$ before choosing its epoch-2 root and grind candidate roots, with no rollback needed.
Timing rules alone therefore do not give a fresh beacon in that trace.
[PR #394](https://github.com/Kshot3000/Tesseract/pull/394) proposes a recoverable committee
beacon and [PR #395](https://github.com/Kshot3000/Tesseract/pull/395) identity-bound iVRF with
polynomial protected entropy. Both are open research under blocking review; neither is adopted
protocol, implemented consensus or a merged election bound. Repair comments posted after review
narrow definitions and interfaces, but the PR heads and all four gaps are unmoved.

The remaining work, item by item:

1. **(d) Grinding bound.** Bound the distinct $\eta_e$ values the adversary can induce, with the
   iVRF's output definition and commitment schedule. The empty-window trace means this is not only
   a counting exercise for the current rules: it needs a protocol change such as protected entropy
   or an exceptional-trace tail, plus identity binding, or an explicit exclusion whose cost is
   proved. Those are candidate requirements from open, unmerged research, not adopted design.
2. **(e) Key lifecycle.** Praos assumes long-lived VRF keys registered with the stake. Tesseract
   registers a fresh commitment per pool per epoch. The current registration schedule, stake
   snapshot and stability window do not universally give the "commitment and threshold fixed before
   a fresh beacon" condition, as the empty-window trace shows. A repaired protocol and proof must
   cover every chain an honest node might adopt, including rollbacks of up to $k$ blocks.
   `docs/ouroboros-pq.md` section 7 lists this as open problem 2.
3. **Simulation.** Write a UC simulator (or a direct game-hopping proof) showing that an execution
   with the iVRF is indistinguishable from one with $\mathcal{F}_{\text{VRF}}$ to the Praos
   analysis. An alternative that may be simpler: define an "indexed VRF functionality" capturing
   (a) to (c), prove Praos secure in that hybrid by re-checking each place Praos uses
   $\mathcal{F}_{\text{VRF}}$, and prove the iVRF realises it.
4. **(f) Hash KES.** Turn Proposition 3's sketch into a proof for the exact construction in
   `src/hashkes.rs`, or replace the code with a vetted XMSS/LMS implementation and cite its proof.

This is the open proof that makes Tesseract's security a conjecture rather than a theorem. It
overlaps with the IOG/IOR 2026 research programme's deliverables on a post-quantum VRF and an
end-to-end proof for an improved Ouroboros, so external work may close part of it.

## 7. Quantum adversaries: what changes in the proofs

Everything in section 6 is against classical adversaries. Extending it to QPT adversaries raises
three issues, none of which is resolved here.

1. **Quantum random oracles.** A quantum adversary can query $H$ in superposition. Lemma 2's
   "never queried before $\eta$" step does not transfer directly. **[Conjectured]** The one-way to
   hiding lemma (Unruh, JACM 2015; Ambainis, Hamburg and Unruh, Crypto 2019) bounds the chance a
   quantum adversary's queries touch inputs containing a high-min-entropy value it had not seen,
   which may be one ingredient in a QROM version. Open, unmerged PR #392 explores that route under blocking review; this draft claims no QROM error term.
   Uniqueness (Lemma 1) holds against quantum adversaries because collision resistance of a random
   function does (Zhandry 2015).
2. **Composition.** Praos's modular proof uses UC composition. Classical UC composition does not
   automatically hold against quantum adversaries. Unruh (Eurocrypt 2010) gives a quantum UC
   framework in which classical protocols built from quantum-secure components can be analysed.
   **[Conjectured]** Praos's combinatorial analysis is statistical once the functionalities are in
   place, so it should carry over, but nobody has checked this.
3. **Component assumptions.** ML-DSA and SLH-DSA have security arguments in the quantum
   random-oracle model **[Cited]**. The hash KES's argument would need the QROM version of the
   SPHINCS+-style tweakable-hash analysis **[Conjectured]**.

Ed25519 and the ECVRF are, of course, broken by a QPT adversary. That is why the post-quantum-only
era and the checkpoint exist.

## 8. Performance

Timings are from a shared cloud Xeon VM (4 vCPU, 2.1 to 2.3 GHz) unless a desktop result is stated, and VM timings are noisy; treat
differences under about 20% as noise. There is no measurement on a real phone yet.

**Epoch-nonce warning [Gap].** Open [issue #285](https://github.com/Kshot3000/Tesseract/issues/285)
shows that epoch-0 outputs leak into $\eta_2$ because the accumulator does not reset at the genesis
boundary, although SPEC section 8 intends $\eta_2$ to come from epoch-1 outputs alone. Existing
seeded simulator numbers spanning three or more epochs are therefore pre-fix. The issue's
candidate-guard probe changed default honest rollbacks from 75 (deepest 1) to 86 (deepest 2),
the honest chain from 323 to 322 and settlement median from 455 to 463. This draft does not
silently patch the code or regenerate only some tables; affected numbers and conclusions may move
in a coordinated fix-plus-regeneration slice.

### 8.1 Headers [Measured]

Header sizes are deterministic: `examples/bench.rs` forges each header at mainnet parameters,
validates it, and prints its encoded size.

| Configuration | Header bytes | Source |
|---|---|---|
| PQ-only, anchored hash KES (+ one 727 B anchor per pool per KES period) | **1,598** | bench |
| Hybrid, anchored hash KES (+ Ed25519) | 1,662 | bench |
| PQ-only, hash KES | 2,280 | bench |
| Hybrid, hash KES (+ Ed25519) | 2,344 | bench |
| PQ-only, ML-DSA-44 KES | 4,693 | bench |
| Hybrid, ML-DSA-44 KES | 4,757 | bench |
| Praos today (not PQ) | ~0.9 KB | `docs/ouroboros-pq.md` |
| Cardano CIPs PR #1341 draft (ML-DSA-44 KES leaf, opcert in header) | ~6 KB | **[Cited]**, the draft's own estimate |

Breakdown (PQ-only, hash KES): fixed fields 121 B, iVRF proof 641 B (value, count byte,
19-hash path), KES signature 1,516 B, KES tag and Ed25519 flag 2 B. The anchored scheme replaces
the 1,516 B signature with its 834 B slot half. Earlier drafts listed every size one byte higher:
the bench summed field sizes and counted the iVRF count byte twice.

The anchored scheme moves bytes off the latency-critical path rather than deleting them: a
period has about 6,480 blocks, so headers shrink by about 4.4 MB per period, while anchors cost
727 B per pool per period in block bodies, about 2.2 MB if 3,000 pools each registered one. A pool
knows its leader slots once the epoch nonce is fixed, so it needs anchors only for periods in which
it leads. A header whose period anchor is not on its branch carries the full 1,516 B signature
instead and registers the anchor itself, so a pool never depends on another block to publish; the
full form is refused once the anchor is on the branch, so each header has exactly one valid
encoding (SPEC §7b).

Cardano mainnet's `maxBlockHeaderSize` is 1,100 bytes; 5,000 bytes is the ceiling in the
constitution's guardrail MBHS-01. So a 1.6 to 2.3 KB header needs a parameter change but not a
guardrail change. Praos's security depends on $\Delta$, and $\Delta$ grows with header size. A
header-first diffusion model with 3,000 relays bounds that growth **[Estimate]** (`examples/diffusion.rs`,
`bench/results/header-diffusion.md`). With empty blocks, which isolate the header's cost, the anchored
1,598 B header adds 1.5 to 3 ms (0.3 to 0.7%) to the time a block reaches 95% of relays. With half
the relays on 10 Mbit/s uplinks it adds 10 ms (2.1%). A 6 KB header adds 7 to 13 times as much.
With full 90 KB blocks, body transfer swamps the header. The model's latencies and bandwidths are
assumptions, not calibrated to Cardano's blockperf data, so the effect on the real stake-pool
network is still unmeasured **[Gap]**. Varying one assumption at a time (PR #114) keeps the
anchored header's cost at 0.2 to 0.7% of the 95% time in every variant but the slowest uplink mix
(2.1%); the share of slow uplinks moves the answer most and inter-region latency least.

### 8.2 Computation [Measured]

From the README (`cargo run --release --example bench`) and `bench/results/xeon-4core.md`:

| Operation | Time |
|---|---|
| Build an epoch's iVRF commitment (432,000 slots, once per 5 days) | ~230 ms |
| iVRF verify | ~4 µs |
| Hash KES sign / verify | ~0.06 ms / ~0.11 ms |
| Hash KES: build one period's 2^17-leaf tree (once per 36 h, ahead of time) | ~15 s |
| ML-DSA-44 KES sign / verify | ~0.4 ms / ~0.09 ms |
| Full header validation in the simulator | ~0.1 ms |
| ML-DSA-44 verify (liboqs) | 39.5 µs |
| SLH-DSA-128s sign (cold key, a few times a year) | ~213 ms |

**A second machine [Measured].** On an Intel Core i9-11900KF, single-threaded (PR #86,
`bench/results/wots-verify.md`, two runs): a full hash-KES header verify takes 0.11 to 0.13 ms
(7,680 to 9,045 per second), the same order as on the Xeon; with the period anchor cached, the
steady-state per-header check is 56 to 60 µs, because the anchor is verified once per pool per
period instead of in every header; and 1,000 verifies back to back keep the single-verify rate.
A node catching up can now spread this work across cores (SPEC §7c, `bench/results/parallel-sync.md`).
It runs the leader-proof and signature checks of a run of blocks ahead, in parallel, against the
inputs each header will meet, then applies the run in order and reuses a check only where its
inputs match exactly. So it accepts and rejects exactly the blocks that checking one at a time
does. On a 4-core cloud VM, 2,000 mainnet-parameter headers go from 15,500 to 35,000 a second with
anchored hash KES (×2.3), and from 8,300 to 21,900 with full hash KES (×2.7), with every check
reused. The in-order pass that remains costs about 4 µs a header, which caps the gain at roughly
200,000 headers a second. On the i9 desktop (16 cores, PR #118, `bench/results/preverify.md`),
4,000 anchored headers go from 62 to 64 µs a header in order to ×2.8 to ×2.9 at four threads and ×3.8
to ×3.9 at eight, still rising but sub-linear, with the same 4 µs in-order floor. The same machine
verifies a $w = 256$ WOTS+ signature in 463 to 468 µs, 8.7 to 9.7 times its $w = 16$ figure,
which brackets the 9.0 times the hash count predicts (PR #119).

`scripts/check_evidence.py` (PR #15) checks three published tables (`bench/results/cert-model.md`,
`bench/results/xeon-4core.md` and the measured table in `docs/signature-choice.md`) against the raw
JSON in CI, plus specified header sizes in SPEC, this paper and the site chart against
`bench/results/header-sizes.md`. It does not check every published or simulator number.

**[Cited]** Published measurements on an Apple M4 core put ML-DSA-44 verification at 0.04 ms, and
a Cortex-A72 (low-end phone class) about 19 times slower (arXiv 2505.02239). By that estimate, a
low-end phone validates a Tesseract header in a few milliseconds **[Estimate]**.

### 8.3 Simulation [Measured, weak evidence]

The network simulator (`src/bin/netsim.rs`: 10 pools, 3 epochs of 2,400 slots, $f = 1/20$,
$k = 20$, 2-slot delivery delay) runs real Tesseract nodes: every block is forged with real iVRF
proofs and hash-KES signatures, carried with its registrations, and validated by every node. Common
prefix is checked on every slot at depth 20.

| Adversary, 30% stake | Common prefix at depth 20 | Adversary share of honest chain |
|---|---|---|
| None (all honest) | held | n/a |
| Private chain: forks, extends in secret, releases once it forces a deep reorg | held | 0% |
| Equivocating: two blocks for every slot it leads | held | 32.5% |
| Nonce grinding: drops blocks whose nonce contribution is unfavourable | held | 29.1% |
| Lookahead-aware withholding: plans from its own known leader schedule | held | 31.0% |
| Coordinating equivocation: one block on each half's tip, the other half sees it 200 slots late | **violated** | 47.3% |

The equivocating row was 3.0% in earlier drafts. That number was a simulator bug: the
adversary's own node never received its twin's rival block, so after losing its first race it
forged on a branch nobody followed. Fixed, the equivocator takes 30.8% to 36.5% of the chain over
three seeds, about its stake, and forces 549 to 668 honest rollbacks (at most 3 blocks deep)
against 75 without it: churn, not a safety failure, at this stake. Every row gives identical chains
with anchored hash KES (`netsim kes=anchored`), at a mean header size of 1,246 B against 1,928 B
at the simulator's parameters.

The lookahead row is the strongest strategy the simulator has run (PR #70; raw runs in
`bench/results/lam-withholding.md`). Once the epoch nonce is fixed, a pool can compute its own leader
slots for the whole epoch. Leader privacy hides a pool's schedule from other pools, not from itself,
in Praos as here. Cai (ePrint 2025/1428) turns that knowledge into an optimal withholding plan,
Lookahead-Aware Mining (LAM), and reports miners with 5% of stake beating honest mining in his
model. Our adversary adapts his mapping: weighted interval scheduling over its own slots picks the
withholding segments expected to displace the most honest blocks, and outside them it publishes
honestly. Over three seeds at each stake:

| Adversary stake | LAM share of honest chain | Private-chain baseline | Common prefix at depth 20 |
|---|---|---|---|
| 5% | 4.3% to 6.5% | 0% | held (6 of 6 runs) |
| 20% | 19.3% to 25.2% | 0% | held (6 of 6 runs) |
| 30% | 31.0% to 34.0% | 0% to 18.5% | held (6 of 6 runs) |

<!-- fig:lam -->

At 30% LAM beats its stake in every seed, by 1 to 4 points; at 20% in two seeds of three; at 5% it
is within noise, so Cai's 5% result does not reproduce at these parameters. Common prefix held in
all 18 runs, so the edge is a chain-quality effect, not a settlement break. Honest nodes pay for it
in rollbacks: 121 to 187 at 20% and 30% stake, against 75 without an adversary. The plan prices
honest blocks at their expected rate, so it adapts Cai's strategy rather than reproducing his exact
optimum. No mitigation is adopted: shorter epochs would shrink the lookahead window, at the cost of
more nonce and registration churn (`docs/threat-model.md` A7).

The harness detects failures. With nodes allowed to roll back 40 blocks, a 45% private-chain
attacker breaks common prefix at depth 20 in all four seeds tried, and takes up to 59% of the
chain, above its stake. A 20% attacker breaks depth 6 in two of four seeds, and depth 20 in none. Settlement depth has to grow
with adversarial stake and delay, as Praos's analysis says; that is why mainnet uses $k = 2{,}160$.

The coordinating equivocator breaks common prefix at 30% because it is given a network capability:
it delivers each block to one half of the network 200 slots before the other. That is outside
Praos's $\Delta$-synchrony assumption for $\Delta = 2$, so it is not a counterexample to Praos; it
shows what a partition-capable adversary does to a longest-chain protocol, and why finality
(section 8.5) needs a vote threshold rather than chain length. With a 20- or 50-slot window the fork
heals, at the cost of hundreds of rollbacks.

**This is not evidence of security.** It is one network, one parameter set and a handful of
adversary shapes, in a simulator written by the same authors as the protocol.

### 8.4 Votes and certificates [Measured]

A 500-seat committee with 450 honest votes, certificates proving more than 300
(`examples/certs.rs`, raw output in `bench/results/vote-cert.md`, one shared Xeon core). Hash-KES
vote keys have 1,024 rounds per period and 64 periods.

| Certificate | Votes revealed | Bytes | Verify |
|---|---|---|---|
| Every vote of the quorum | 450 | 633,600 | not timed (375 votes: 41 ms) |
| ALBA lottery with retries | 267 | 375,940 | 29 ms |
| ALBA Telescope | 184 distinct (228 links) | 259,532 | 20 ms |
| Telescope over short votes | 184 distinct | **134,044** | **10 ms** |

<!-- fig:sizes -->

Short votes need each seat's period anchor (694 B) registered once per KES period, 347 KB for the
whole committee. A certificate over short votes saves about 125 KB, so the anchors pay for
themselves once a verifier checks about three certificates per period; a node following every
round checks up to 1,024. Proving takes about 9 ms. Across the other committee settings measured,
Telescope over short votes ranges from 55 KB (375 honest, proving more than 125) to 184 KB (450
honest, proving more than 350).

**Smaller one-time signatures [Measured].** A vote's WOTS+ signature uses Winternitz parameter
$w = 16$: 35 chains of 16 bytes, 560 B. A vote-only key with $w = 256$ needs 18 chains, 288 B, and
saves 272 B per vote, but each chain is 16 times longer. Verification takes 9.0 times the hashes
(2,365 against 264) and signing 8.6 times: about 0.75 ms each against 0.09 ms, on a shared AMD EPYC
VM (`bench/results/wots-w256.md`, PR #60). Production stays at $w = 16$. Whether 272 B per vote is
worth that hashing is a protocol decision, not taken here.

For comparison **[Cited]**: BLS aggregate certificates are a few hundred bytes but are broken by
Shor; the Lemur lattice multisignature reports 190.3 KB at 1,024 signers.

### 8.5 Finality with post-quantum votes [Measured, weak evidence]

A GRANDPA-style gadget runs on top of chain selection in the simulator (`netsim fin=1`). Every 20
slots each pool signs a real hash-KES vote for the block two behind its tip; every node verifies
every vote. A node finalizes the highest block whose voters hold more than two thirds of stake
among the last three rounds' votes (a vote counts for all ancestors), and then never leaves it.
Finality safety, that no two honest nodes finalize conflicting blocks, is checked on every slot.

<!-- fig:finality -->

| Run (coordinating equivocator, which also equivocates its votes) | Finality safety | Finalized height, honest nodes (min / max) |
|---|---|---|
| No adversary | held | 319 / 319 |
| 30% | held | 3 / 243 |
| 33% to 39%, two seeds | held | 0–5 / 250–268 |
| 41% and 45%, two seeds | **violated** | 224–247 / 266–276 |

The threshold is the stake arithmetic. The nine honest pools split 4 against 5; the smaller half
finalizes its own branch once its honest stake plus the adversary's passes two thirds,
$\tfrac{4}{9}(1-a) + a > \tfrac{2}{3}$, which needs $a > 0.40$, and violations start exactly
there. Below it, the larger half finalizes and the smaller half stalls: a loss of liveness, never
of safety. GRANDPA's bound is one third for an adversary that splits honest stake evenly, and this
network's uneven split moves the edge to 40%.

**The one-third edge itself [Measured, weak evidence].** A run with eleven pools splits the ten
honest ones 5 against 5 (PR #507, `bench/results/even-split-edge-196.md`). The arithmetic was fixed
before any run and put the break at one third. At 30% and 33% safety held on both seeds, and both
halves stalled at the same height. At 1/3, 33.34%, 34% and 40% it was violated on both seeds. At
exactly 1/3 the simulator already breaks, because truncating honest stake to whole units leaves
each half three units above two thirds, as the arithmetic had said it would.

Without an adversary, finality trails the tip by about 5 blocks, and a block is final for every
honest node a mean of 60.3 slots after it is forged, against 450.2 slots to reach depth 20 (PR #49;
seeds 1 and 2: 55.6 and 58.5 against 412.7 and 434.7). Against a 20% private chain it is 70.6
against 551.7.

**Certificates inside the finality rule [Measured, weak evidence].** With `netsim fincert=1`
(PR #64), a block finalizes only behind a verified Telescope certificate built from one round's
votes. Draft 0.5 used votes for exactly the finalized block and reported that this path stalls
under a network split. Two later changes (raw runs in `bench/results/finality-desc.md`):

- **Descendant support** (`findesc=1`). The certificate counts a round vote for a block or any of
  its descendants toward that block, which is the tally's rule and GRANDPA's. Each ballot carries
  the block it signs (32 B more). The verifier checks the signature on that block and that the
  block descends from the certified one. The Telescope hashes stay keyed by the certified block,
  so a seat cannot grind its choice of descendant, and a seat still has one vote per round.
- **Stake-proportional seats** (`seats=40`). The simulator gave each of its 10 pools one seat, so
  a 30% adversary was a single seat. A certificate counts seats while the two-thirds trigger
  counts stake, so the two disagreed. With 40 seats dealt in proportion to stake, the adversary
  holds 12 and the Telescope parameters reach the production target: model soundness $2^{-128}$,
  against $2^{-64}$ at 10 seats.

| Run (40 stake-proportional seats) | Tally | Exact-block certificate | Descendant certificate |
|---|---|---|---|
| No adversary, seeds 0 to 2: finalized height; mean latency | 319, 353, 331; 60.3, 55.6, 58.5 | same; same | same; same |
| 20% private chain | 257; 70.6 | 257; 70.8 | 257; 70.6 |
| 20% coordinating equivocator: finalizations; mean latency | 253; 211.6 | 135; 317.8 | 253; 211.6 |
| 30% coordinating equivocator: finalized height; mean latency | 3 to 243; 112.3 | 2 to 243; 131.0 | 3 to 243; 112.3 |
| 33% coordinating equivocator | 0 to 268, safety held | not run | 0 to 268, safety held |
| 41% and 45% coordinating equivocator | safety **violated** | not run | safety **violated**, identically |
| Failed proofs | n/a | 0 of 9,860 | 0 of 24,605 (full and short votes) |

The descendant certificate finalizes exactly what the tally finalizes in every run, including
the tally's own safety break above 40%. A certificate is evidence for the tally's decision; it is
not a stronger rule, and the safety threshold is still the stake arithmetic above.

**Correction to draft 0.5.** Draft 0.5 reported that the exact-block certificate stalls at the
prefix before the split (heights 2 to 6). With stake-proportional seats it does not: it finalizes
the larger half's branch (2 to 243), at a cost of fewer finalizations and slower finality under a
split (at 20%: 135 against 253 finalizations, 317.8 against 211.6 slots). Descendant support
removes that cost. The 10-seat figure itself has also moved: since per-node mempools entered the
simulator (PR #78), the same run gives heights 2 to 162; a rebuild one commit earlier reproduces 2
to 6. At 10 seats the descendant certificate reaches 162 too, and refuses the 41% and 45%
finalizations the tally makes; both effects come from the seat and stake mismatch, not from the
rule.

**Certificates over short votes [Measured, weak evidence].** With `netsim finsv=1` (PR #74,
issue #67), the same certificate is built from short votes, each checked against its seat's period
anchor; in the simulator every seat's anchor for every vote period is registered before slot 0,
and where anchors live in a deployment is the open item of section 10. In every scenario, at 10
seats and at 40, the short-vote path reproduces the full-vote certificate's finalized heights and
latency exactly, and it halves the evidence: about 6.5 KB against 12.5 KB per finalization at 10
seats, and about 20 to 25 KB against about 49 to 52 KB for the round's full vote collection at 40.
Full-vote certificates save little at 40 seats, because a certificate then reveals most of the
committee; the 500-seat compression of section 8.4 needs a large committee and is not claimed here.

**Justifications [Measured, weak evidence].** A descendant certificate is only useful to a verifier
without the chain, such as a light client, a node catching up or a bridge, if it carries the
headers between the certified block and each voted block, as GRANDPA's justifications do (issue #88, `src/justification.rs`).
The verifier hashes each shipped header itself and follows the
parent links; a forged link needs a hash collision. In the simulator every descendant certificate
is now checked from its shipped headers alone. In all 20 runs (full and short votes over the nine
scenarios above, plus two with anchored KES headers) every finalized height, finalization, latency
and safety verdict is identical to the store-based runs, and 0 of 32,350 proofs failed. The
justification is almost free because votes are cast two blocks behind the tip and the certified
block is the highest one a supermajority supports, so nearly every vote is for the certified
block itself: 0.02 to 0.13 headers per finalization (37 to 261 B), about 1% of a short-vote
certificate. The exception is the 20% coordinating split, where the larger half's votes spread
over up to 14 blocks: 1.29 headers on average, 2.5 KB (`bench/results/finality-desc.md`). The
certificate's soundness is still the union-bound argument of Proposition 10.

**Under a registration eclipse [Measured, weak evidence].** Run with one pool cut off from
registration gossip (PR #143, 36 runs, `bench/results/desc-cert-eclipse.md`), descendant
certificates finalize exactly what they do without the eclipse in 17 of 18 cells, and 0 of 61,506
proofs fail. In the one exception, a 30% coordinating split, the eclipsed pool's epoch-2
registration never lands on a surviving branch, so it forgoes that epoch and finality reaches
height 234 instead of 244; safety held. The short-vote evidence figure moved from 6,485 to
6,447 B per finalization when per-node mempools entered the simulator; that change re-hashes the
chain from the first finalization on, while every finalized height, vote and latency stays the
same, and a certificate is exactly $116 + 662k$ bytes for $k$ votes (PR #156,
`bench/results/evidence-bytes-drift.md`).

**[Gap]** GRANDPA's prevote and precommit phases and catch-up messages are not modelled, so a
stalled half never recovers, and recorded equivocations are not slashed. Slashing alone would
not close this: Chung and Liu-Zhang show that under algorithmic slashing a coalition at or above
the monopoly threshold can coordinate equivocation without risk (arXiv:2609.30509, Thm 3.3); SPEC
§8c maps their result onto both Tesseract settings point by point (PR #146) **[Cited]**.

### 8.6 Fast settlement with Peras [Measured, weak evidence]

Ouroboros Peras settles blocks faster without a finality gadget: a block that a quorum of voters
certifies gets extra weight in chain selection, so a certified chain is hard to displace long
before it is $k$ deep. The simulator's `peras=1` mode (PRs #47, #48) runs it with the same hash-KES
votes: a quorum of three quarters of stake certifies a block with a boost of 15 (the CIP-140
example value), and a node that sees no quorum cools down for 3 rounds.

| Run (seed 0) | Mean slots to settle: depth 20 only | With Peras | With the finality gadget |
|---|---|---|---|
| No adversary | 450.2 | 272.6 (146 of 323 blocks early) | 60.3 (every finalized block early) |
| 20% private chain | 551.7 | 306.0 (130 early) | 70.6 (257 early) |
| 20% coordinating equivocator | 671.8 | 626.7 (6 early); common prefix violated | finality stalls at the fork; safety held |
| 30% coordinating equivocator | n/a | 4 certificates in the run; common prefix violated | 3 to 243; safety held |

Peras pays where it claims to, in networks that converge with less than a quarter of the stake
adversarial: about 40% faster settlement in these runs. It does not rescue a partition. Each half
of the network plus the adversary's equivocated votes reaches about 60% to 65% of stake, short of
the 75% quorum on either branch, so the fast path switches off and the protocol falls back to
plain Praos, exactly as Peras's own analysis predicts above its 25% fast-path bound. The gadget
settles faster still, and under a split it stalls explicitly instead of falling back: safety kept,
liveness lost. Neither makes the two halves converge; that is the Praos split underneath.

**Post-quantum Peras certificates [Measured].** A Peras certificate is a quorum of votes for one
block in one round; unlike GRANDPA, votes for different blocks never combine, so it needs no
headers. `src/peras.rs` builds it from hash-KES votes bound to Cardano's chain id and the Peras
round and block point, and checks the 3/4 quorum exactly. For 500 equal-weight seats
(`bench/results/chains.md`; the preliminary Peras design's BLS certificates are 7 to 10 kB and
not quantum safe):

| Certificate (500 seats) | What it proves | Size | Verify |
|---|---|---|---|
| ML-DSA-44 votes (arithmetic) | 375 of 500 voted | 909 KB | |
| Hash-KES votes | 375 of 500 voted | 528 KB | 41 to 57 ms |
| Hash-KES short votes | 375 of 500 voted | 272 KB | 20 to 29 ms |
| Telescope, short votes | more than 250 of 500 voted | 128 KB | 10 ms |
| Telescope, short votes | more than 300 of 500 voted | 184 KB | 14 ms |

A Telescope certificate proves less than the quorum: that more than $n_f$ seats voted. Whether
Peras's safety argument can work at $n_f$ = 250 or 300 instead of 375 is a protocol question
this paper does not settle **[Gap]**; until it is, the exact 272 KB short-vote certificate is the
safe choice. `docs/vote-aggregation.md` now lists the three parts of Peras's argument that use the
quorum's size, not just a certificate's existence: at most one certificate per round, by quorum
intersection against less than half the stake; the 25% fast-path bound; and the cool-down against
certificates held back (PR #151). Each would have to be redone for a smaller $n_f$.

**Gossip-layer eclipse [Measured, weak evidence].** `netsim eclipse=<pool>` (PR #85,
`bench/results/gossip-eclipse.md`) cuts one pool off from registration gossip in both directions;
blocks still propagate. Honest and equivocating-adversary runs end with the same chain as their
uneclipsed controls, because a pool that leads regularly carries its own registrations in its own
blocks, and its own node re-queues them after a rollback. Where the only timely carrier was another
pool's block (a commitment submitted 10 slots before its deadline), the eclipsed pool's commitment
never lands and its 50 blocks that epoch are invalid, the same outcome as never submitting. The
network layer stays out of scope (section 2.3): this shows what one eclipse costs, not that eclipse
is prevented or detected.

**Period-anchor eclipse [Measured, weak evidence].** `netsim aeclipse=<pool>` (PR #92,
`bench/results/anchor-eclipse.md`) gossips period anchors per node and stops one pool's from
leaving its own node. As first built, this locked the pool out. A header is checked before its own
block's registrations apply, so once the blocks that carried the pool's anchor were rolled back, no
header the pool forged could validate: 2, 0 and 0 blocks per epoch instead of 9, 18 and 10, and
with an equivocating adversary 1, 0 and 0, which raised the adversary's share of the chain from
33.3% to 38.9%. The fix is a self-anchoring header (section 8.1, SPEC §7b): when the anchor is
missing from the branch, the header carries the full signature and registers it. With that rule
the eclipsed pool keeps its control output in all three scenarios, the adversary's share is back
to 33.3%, and only 3 to 11 of 334 to 485 headers pay for the full form
(`bench/results/anchor-eclipse-fix.md`).

**Registration gossip under adversity [Measured, weak evidence].** Since draft 0.7 the
simulator's registration gossip has been cut and constrained in every way its model allows, each
time against a control that reproduces the published baseline exactly
(`bench/results/partial-gossip.md`, `multi-hop-gossip.md`, `two-pool-eclipse.md`,
`eclipse-fanout-combined.md`, `adversarial-fanout.md`, `adversarial-fanout-knowledge.md`,
`gossip-topology.md`):

| Constraint | Chain outcomes | Gossip traffic |
|---|---|---|
| Each send reaches at most 2 or 3 peers (PR #94) | identical | pool 1 deliveries 27 to 8 or 15 |
| An adversary picks which peers, from pending sets (PR #116) or from everything it can see, settled and in flight (PR #131) | identical in all runs | moves both ways: down when honest, up in equivocation recovery |
| Relay over 2 or 3 hops (PRs #101, #111) | identical | re-submissions collapse (18 to 1), all accounted for: the registration had landed or was already pending |
| Two pools eclipsed at once (PR #103); eclipse and bounded fanout together (PR #110) | identical to one eclipse | the cuts overlap rather than compound |
| Ring and random gossip graphs, alone and with adversarial selection (PRs #127, #141, #150) | identical in every recorded figure | re-submissions move both ways |
| A pending set of fewer than 16 registrations (PR #99) | common prefix held; the chain shortens (294 to 274 at a bound of 8, 236 at 2) | fresh registrations are evicted before they are carried |

So in this model, how registrations travel changes traffic, not what the chain records: a pool
that leads regularly carries its own registrations, and its own node re-queues them after a
rollback. The one outcome-changing cut remains the late commitment of the eclipse runs above.
A small pending set costs liveness, not safety.

**Blocks over a sparse graph [Measured, weak evidence].** With `netsim blocktopo=` (PR #170,
`bench/results/block-topology.md`), honest blocks travel only along a ring or a random graph, each
node relaying a block once after accepting it. At these densities the honest chain shortens (323
to 296, or 357 to 336) and rollbacks rise (75 to 124 and 259 at one seed, 71 to 115 at another; deepest 3, within $k$), while common
prefix at depth 20 holds in every run. Instrumented (PR #185), 75% to 84% of those rollbacks come
from blocks arriving late, 12% to 24% from tie-breaks, and up to 4% from forging on a stale tip.
An adversary confined to the graph is not modelled yet **[Gap]**.

Other simulator changes since draft 0.5, which move no result in this paper beyond the 10-seat
certificate figure in section 8.5: each node now has
its own mempool, with registrations gossiped and re-broadcast only by nodes that saw the rollback
(PR #78, `bench/results/per-node-mempools.md`); and QUASI, a recent quorum-attestation scheme, was
compared and is not a finality certificate (PR #77, `docs/vote-aggregation.md`).

### 8.7 Recent implementation benchmarks [Measured]

These are component measurements from the repository's Alien workstation
(Intel Core i9-11900KF, WSL2, CPU only). They supplement the preceding
sections; they are not end-to-end node benchmarks.

| Component | Observed result | Scope and evidence |
|---|---|---|
| Cardano hash-KES signing through the C ABI | **50.8 µs** median over 128 steady-state calls. First signature of period 0: **13.43 s**; first signature of period 1: **12.86 s**. | One key at Cardano mainnet KES parameters; key generation not timed. Neither checkpoint persistence nor a production anchor was measured. [Raw record](https://github.com/Kshot3000/Tesseract/blob/4b5f2d46f69f211340fea6be3d02728337903f2b/bench/results/ffi-steady-state.md). |
| C ABI in-memory anchor callback | **49.9 µs** median plain, **50.2 µs** median with the callback (64 matched pairs). | Difference is within call-to-call jitter. No TPM, HSM or remote witness was measured. [Raw record](https://github.com/Kshot3000/Tesseract/blob/4b5f2d46f69f211340fea6be3d02728337903f2b/bench/results/ffi-anchor-overhead.md). |
| Leios short-vote certificate prototype | **117,518 B** at 208 seats and **209,732 B** at 1,500 seats in the size run. In a separate run, median wall time for 100 sequential verifications was **0.866 s** and **1.459 s** at those two scales. | Two local experiments with different scopes; batches are sequential, not a parallel verifier. No network latency or throughput, node integration, or timing under load is established. [Size record](https://github.com/Kshot3000/Tesseract/blob/4b5f2d46f69f211340fea6be3d02728337903f2b/bench/results/leios-cert-scales.md) and [verification record](https://github.com/Kshot3000/Tesseract/blob/4b5f2d46f69f211340fea6be3d02728337903f2b/bench/results/leios-cert-verify-batch.md). |
| Midnight AURA reference seal verifier | **55.3–57.4 µs** per seal across two 10,000-operation runs; **52.6–55.2 ms** total for 1,000 sequential verifications. | Single-threaded measurements of the reference `check_header` path, not chain sync or finality. [Raw record](https://github.com/Kshot3000/Tesseract/blob/4b5f2d46f69f211340fea6be3d02728337903f2b/bench/results/aura-verify.md). |

**First signature against the rest.** The two signing figures above describe one operation at two
moments. The first signature of a period builds that period's 129,600-leaf tree, which takes about
13 seconds, and every later one reuses it. A pool has 36 hours to build the next tree ahead of time.

**Leios certificates at four committee sizes.** Telescope certificates over short votes, each
proving a three-quarter quorum by head count, on one thread
([sizes](https://github.com/Kshot3000/Tesseract/blob/main/bench/results/leios-cert-scales.md),
[verification](https://github.com/Kshot3000/Tesseract/blob/main/bench/results/leios-cert-verify-batch.md)):

| Seats | Quorum | Every vote | Certificate | One check (median of 5) | 100 checks in a row |
|---|---|---|---|---|---|
| 208 | 156 | 219,648 B | 117,518 B | 8.6 ms | 0.866 s |
| 500 | 375 | 528,000 B | 171,976 B | 11.6 ms | 1.179 s |
| 900 | 675 | 950,400 B | 196,662 B | 13.8 ms | 1.386 s |
| 1,500 | 1,125 | 1,584,000 B | 209,732 B | 14.5 ms | 1.459 s |

The certificate grows by 78% while the committee grows sevenfold. It still does not fit where Leios
wants it: a ranking block body holds 90,112 bytes, and today's BLS certificate at 900 seats is 161
bytes. A companion paper, [Quantum Leios](https://github.com/Kshot3000/Tesseract/blob/main/docs/quantum-leios.md)
(draft 0.1, 23 December 2026), sets out a path that keeps hash-signed votes out of the block. Its
central step is a conjecture, and nobody on the Leios team has reviewed it.

## 9. Hardware and "AI attacks"

**Hardware adds no cryptographic security [Proven, by definition].** The theorems and
conjectures above quantify over all adversaries of bounded running time. Which device the honest
parties run on does not appear in any of them. A signature verified on a GPU is exactly as hard to
forge as one verified on a phone. GPUs are useful for throughput (batch verification at relays,
STARK proving if certificates are ever compressed) but not for security. Tesseract is designed to
be hardware-neutral: phones verify (about 20 hashes and one KES verification per header), any
CPU produces blocks, and no part of security depends on owning specialised hardware. Making
security depend on GPU work would turn the protocol into proof of work, which is a different
security model and gains nothing against quantum attackers.

**Bindings, light client and hardware measurements [Measured, scoped].**
[PR #225](https://github.com/Kshot3000/Tesseract/pull/225) adds a C ABI and Haskell bindings for
hash KES, anchored signing through a host callback, iVRF, the leader check and SLH-DSA operational
certificates. Its record lists 36 exported functions, 168 C checks, 47 Haskell checks and 9 Rust
ABI tests; no Cardano or Midnight node uses them, and the iVRF still needs ledger rules rather than
only a crypto instance. [PR #235](https://github.com/Kshot3000/Tesseract/pull/235) adds a
verify-only WebAssembly client with no imports: 62 checks and 0 failures in Node and Chromium in
its record, and 348 anchored blocks in 36 ms in Node 22 and 37 ms in Chromium 158 on the stated
machine. It has no fork choice, rollback or networking, starts from a trusted genesis hash, and
was not measured on a phone.

[PR #316](https://github.com/Kshot3000/Tesseract/pull/316) checked CUDA Merkle parity on real
hardware: every output matched the BLAKE2b-256 oracle on CPU, GPU0 and GPU1. At 524,288 pairs the
end-to-end medians were 111.700 ms on the single-threaded C++ CPU baseline, 164.788 ms on GPU0 and
164.397 ms on GPU1, so the GPU was slower end to end in that fresh-process setup. The inputs were
synthetic and public, with no keys or consensus integration. GPU WOTS+ verifier code and timing
fixes merged in PRs #273 and #276 do not by themselves establish GPU WOTS+ execution or speed.

Implementation hardening since draft 0.8 includes the 69,000,000-case decoder fuzz record in
[PR #217](https://github.com/Kshot3000/Tesseract/pull/217), atomic public ledger application,
malformed weight, stake, timing and arithmetic refusal, exact chain-record duplicate handling (not duplicate iVRF roots or unauthenticated commitments), bounded
Telescope search work and preflight before forward-only keys are touched. These merged tests and
fixes narrow implementation risk; they are not an external audit or a consensus proof.

**Every altered copy refused [Measured, fixed test inputs].** Each sweep takes valid messages,
changes them one place at a time, and checks that none is accepted:

| Sweep | Altered copies | Accepted |
|---|---|---|
| Full-vote certificate, every single bit (PR #607) | 126,720 | 0 |
| Peras certificates with unequal weights, three masks a byte (PR #510) | 33,240 | 0 |
| GRANDPA justifications, both forms, three masks a byte (PR #512) | 32,256 | 0 |
| Midnight AURA headers, both seals, three masks a byte (PR #513) | 6,234 | 0 |

The first sweep earns its cost. With a deliberate fault planted in the code, the older three-mask
test still passed and the single-bit one failed. Separately, a debug build that traps integer
overflow ran 2,400,000 fuzz cases over 24 targets without a trap or a panic (PR #611). These are
fixed inputs and fixed seeds: evidence, not proof.

**AI adversaries are inside the model [Proven, by definition].** A machine-learning system that
searches for attack strategies is a particular PPT (or QPT) algorithm. If Conjecture 9 holds, it
holds against that algorithm too. No known learning method gives a speed-up against hash
functions or lattice problems, and we make no claim of "AI resistance" beyond that.

**Where AI does matter [not a cryptographic claim].** AI makes attackers cheaper and faster at
finding the gaps *between* the model and the deployed system:

| Risk | Status in Tesseract |
|---|---|
| Implementation bugs found by automated audit and fuzzing | Small, spec-first code, one written rule per check, a test per rejection path. Every peer message goes through a total, bounded, canonical decoder (SPEC §6a): since draft 0.7 that includes standalone registration gossip, Substrate headers end to end into AURA, descendant-support certificates and their justifications, full-collection and lottery certificates, and all four Peras certificate forms (PRs #165, #171, #179, #182, #186). GRANDPA justifications, the last format without one, have a decoder since PR #508. CI flips bits at every byte of valid headers, votes, certificates and Midnight AURA seals and checks none is accepted, and fuzzes every decoder for panics and non-canonical encodings, then runs whatever decodes through the full verifier, the parallel sync path included, and checks it neither panics nor is accepted **[Measured]**. That found one remote stall, now fixed: a commitment for a far-future epoch, then a header for that epoch, made every node fold the epoch nonce through every epoch in between, about $2^{40}$ hashes for 70 bytes; commitments now reach at most four epochs ahead and such headers are refused first (SPEC §6a). No coverage-guided fuzzing or external audit yet. |
| Side channels on PQ signing, especially on phones | ML-DSA signing is constant time per attempt in the crate used. The Rust key paths named in PR #84 (`src/hashkes.rs`, `src/kes.rs`, `src/block.rs`, `src/checkpoint.rs`, `src/forge.rs`; `docs/side-channel-review.md`) have had a code-level review: signing branches only on public values, verification holds no secrets, and the checkpoint store holds no keys. That review predates the FFI/bindings paths. Reviewed Rust key types zero key material on drop and both KES keys zero the old period's secret when they evolve, with a test pinning that behaviour; Rust also zeroizes key state it owns when an FFI handle is freed, but Haskell `ByteString` seeds are not mlocked or zeroized (`ffi/README.md`). Copies the compiler or allocator made earlier are out of reach. No timing, cache or power measurements were taken. FN-DSA excluded as default partly for this reason. |
| Learned strategies that push parameters to the edge of the assumptions | Keep margins on $\Delta$ and the stake condition. The simulator now runs an optimising adversary as well as fixed heuristics: LAM plans its withholding from its own schedule and gains 1 to 4 points at 30% stake without breaking settlement (section 8.3) **[Measured]**. It is a planner, not a search over all strategies. |
| Targeted DoS on predicted leaders | Private leader election (Lemma 2, note on honest pools). |
| Social engineering of key holders | Out of scope for consensus. |

## 10. Known gaps

| Gap | Where tracked | Affects |
|---|---|---|
| Praos-with-iVRF proof (Conjecture 9): all four named proof gaps remain Gap; section 4.3's printed `Late` step and duplicate-root scope are under repair, and open, unmerged PRs #392, #394 and #395 establish no merged live bound | Sections 4.3, 6.3; issue #390; SPEC §12 | The main security claim |
| Epoch-0 outputs leak into $\eta_2$; seeded simulator numbers spanning three or more epochs are pre-fix and may move | Issue #285; section 8 | Published simulator numbers and nonce freshness |
| Commitment registrations carry no signature: a bogus root naming another pool, if it lands first, is kept, and that pool's genuine headers are refused for the epoch (pinned by a test, PR #176); no fix chosen | SPEC §12; `tests/registrations.rs` | Liveness of a targeted pool |
| Anchored block forger is a reference model: no production adapter, anchoring is opt-in, lost-anchor recovery and exportable-key protection are missing, and vote/AURA/GRANDPA paths are unwired (PRs #222, #227, #262) | Section 4.4; SPEC §12; issue #158 | Forward security in operation |
| QROM and quantum composition | Section 7 | Security against quantum adversaries, formally |
| Hash KES proof and audit | Proposition 3; SPEC §12 | Forward security |
| Finality protocol: prevote/precommit, catch-up, slashing, authority-set handover; slashing alone would not deter a coordinated equivocation (arXiv:2609.30509) | Section 8.5; SPEC §8b, §8c | Peras and GRANDPA finality |
| The vote threshold $n_f$ a compressed Peras certificate may prove | Section 8.6; SPEC §8a | Peras certificate size |
| Substrate encoding not checked against a running Midnight node | Section 11; `bench/results/chains.md` | Midnight integration |
| WOTS+ verification in a Midnight contract: no BLAKE2b in Compact; one transaction is a $k = 23$ circuit Midnight's tooling cannot prove on 16 GB, so Preview verification takes 14 transactions. Over the field hash it takes one, with a key that is not Tesseract's and a hash not promised across upgrades | Section 11; `demo/midnight-preview`; issue #126 | Midnight integration |
| Own-schedule lookahead: LAM gains above its stake at 20% to 30%; no mitigation adopted | Section 8.3; `docs/threat-model.md` A7 | Chain quality and rewards |
| No multi-pool Tesseract testnet and no Cardano or Midnight node integration; Cardano migration text is unsubmitted draft preparation (PR #393) | Sections 5, 9, 11 | Deployment evidence |
| Layer 2: two dishonest attestors of three can mint unbacked tokens on Midnight, or hold up every return from it | Section 12.5; `docs/layer2.md` §4 | Holders of the Midnight token |
| Layer 2: no written proof, one sequencer, and an on-chain ML-DSA check nobody outside the project has reviewed | Section 12.6; `docs/layer2.md` §7 | Funds in the layer 2 |
| Funds and pools whose owners never migrate | Section 5; `docs/threat-model.md` §8 | Cutover policy |
| Committee sampling for vote certificates | Section 4.9 | Certificate soundness inside a protocol |
| Who carries period anchors (chain state or gossip) | Section 4.9; `docs/vote-aggregation.md` | Short-vote bandwidth |
| $\Delta$ under 1.6 to 2.3 KB headers: modelled (+0.3 to 2% at p95), not measured on a real network | Section 8.1; `bench/results/header-diffusion.md` | Praos's honest-stake condition |
| No phone measurement | `docs/signature-choice.md` | Light-client claims |
| Simulator: one network model, partition capability assumed, no adaptive corruption; honest blocks can follow a sparse graph, the adversary's cannot yet (issue #173) | Sections 8.3, 8.6 | Empirical evidence only |
| Anti-grinding (Phalanx) uses class-group VDFs, which a quantum computer can shortcut | `docs/threat-model.md` Q5 | Grinding cost if Phalanx is adopted |

Closed since draft 0.2: the VERIFY-2 must-fixes (PR #28), registrations in block bodies (PR #23)
with mempool re-submission (PR #26), the operational-certificate activation delay (PR #24), durable
`last_signed` state for the hash KES (PRs #30, #31), a real private-chain attacker (PR #28), and an
implemented vote certificate (PRs #39, #41). Closed in draft 0.4: strict wire decoding with an
adversarial test harness (PR #69), and anchored hash KES, which takes headers from 2,280 to 1,598
bytes (issue #33, PR #71). Closed in draft 0.5: finality by Telescope certificate in the simulator
(PR #64), finality certificates over short votes (issue #67, PR #74), a lookahead-aware attacker
(PR #70), a bounded registration mempool (PR #58), simulator
tests for missed and late registrations (PRs #52, #56), the $w = 256$ vote-signature measurement
(PR #60), and the iVRF assumption map (PR #54). Closed in draft 0.6: finality certificates that
survive a partition (descendant support with stake-proportional seats), and the Peras and
finality latency measurements (PRs #47 to #49). Closed in draft 0.7: shipping the ancestry headers
with descendant certificates (issue #88), and post-quantum finality evidence in each chain's own
format, GRANDPA justifications for Midnight and Peras certificates for Cardano (PR #91), and the
code-level side-channel review of the Rust key paths named at the time (PR #84), with reviewed
Rust key types erasing secrets when dropped or evolved (later FFI/bindings are outside that review,
and Haskell `ByteString` seeds are not mlocked or zeroized); the period-anchor lockout under eclipse (PR #98);
single-core header sync, now pre-checked in parallel (SPEC §7c); post-quantum AURA block
seals for Midnight (section 11); a remote stall through far-future commitments, found by
fuzzing the verifier (section 9, SPEC §6a); and WOTS+ verification inside a Midnight contract,
run on Midnight Preview (section 11, issue #126). Closed in draft 0.8: strict decoders for every
remaining peer format but GRANDPA justifications (PRs #165 to #186), the relay-suppression
mechanism (PR #111), the evidence-bytes drift (PR #156), a measurement of the Genesis density rule
(PR #192), and a Midnight many-time key the size of Tesseract's bottom tree (section 11). Added in draft 0.9,
without upgrading the proof: the external monotonic-anchor reference model and key history
(PRs #222, #262), measured unwired-path exposure (PR #227), C/Haskell bindings (PR #225), the
verify-only WebAssembly client (PR #235), the recorded decoder fuzz run (PR #217), CUDA Merkle
parity with a slower end-to-end GPU result (PR #316), and unsubmitted Cardano migration draft
preparation (PR #393). Closed in draft 0.12: the strict decoder for GRANDPA justifications
(issue #195, PR #508), the finalized-block check on Genesis adoption (issue #197, PR #504) and the
even-split finality edge (issue #196, PR #507). The first two were already merged when draft 0.10
listed them as open. A draft 0.11 was prepared but never merged; section 8.7 covers the same
measurements.

## 11. Midnight

Midnight is a Substrate partner chain with AURA (round-robin authorship, sr25519) and GRANDPA
(finality votes, Ed25519). AURA's schedule is public, so it needs no VRF: replacing sr25519 with
ML-DSA-44 or the hash KES is the main block-production change, and Tesseract's iVRF would add
optional private leader selection.

**Post-quantum AURA seals [Measured].** A Midnight block's seal is its author's signature over the
header, and a quantum computer that forges sr25519 can author any slot. `src/aura.rs` makes the
seal a hash-KES signature bound to Midnight's chain id and an AURA tag, and keeps Substrate's
header checks: the seal is the last digest item, exactly one slot digest, the slot not ahead of
the clock and above the parent's, and the slot's author by round robin. The one-time key is chosen
by the author's turn, not the slot, so a key of 64 periods of 1,024 turns lasts 65,536 of the
author's blocks at any committee size, and it refuses to seal two blocks for one slot. Seals are
anchored as in section 3.5: an author's first block of a period on a branch carries the full
signature and records the period's anchor in the branch's own state, with no registration
transaction or gossip, and its other blocks carry only the per-turn half
(`bench/results/aura-seals.md`):

| Header seal | Header size | Check |
|---|---|---|
| sr25519 today (arithmetic) | 186 B | |
| ML-DSA-44 (arithmetic) | 2,542 B | |
| Hash KES, first block of an author's period (1 in 1,024) | 1,527 B | 0.13 ms |
| Hash KES, every other block | 845 B | 0.06 ms |

That is a third of ML-DSA-44's header and 4.5 times today's: 9.5 MB a day of extra header bytes at
6-second slots, against 34 MB for ML-DSA-44. The first seal of each period builds that period's key
tree (about 0.15 s), which a node can do ahead of its turn because AURA's schedule is public.

For GRANDPA, the prototype's votes are hash-KES votes with one-vote-per-round
built into the key, its certificates are Telescope proofs of about 134 KB for a 500-seat committee
(section 8.4), and a GRANDPA-style finality rule over those votes keeps finality safety in the
simulator up to the stake threshold its network split predicts (section 8.5). Finality in the
simulator now runs on those certificates, and with GRANDPA's own rule, a vote for a block counts for
its ancestors, they finalize exactly what the vote tally does, partitions included (section 8.5).

**Post-quantum GRANDPA justifications [Measured].** A GRANDPA justification is the proof a light
client, a syncing node or a bridge checks that a Midnight block is final: the round, the target,
the authorities' signed precommits, and the headers between the target and each precommitted
block. Today each precommit is an Ed25519 signature, so a quantum computer that forges two thirds
of them finalizes anything. `src/grandpa.rs` keeps the justification's structure, with the
headers in Substrate's own format (SCALE-encoded, BLAKE2b-256), and Substrate's verification
rules: right authority set and target, known authorities at most once, valid signatures, every
precommitted block descending from the target through the shipped headers with matching heights,
the $\text{total} - \lfloor(\text{total}-1)/3\rfloor$ threshold, and no unused or duplicate
headers, so a justification cannot be padded. Each precommit is a hash-KES vote bound to
Midnight's chain id, the authority set and the round (`bench/results/chains.md`):

| Authorities (threshold) | Ed25519 today (arithmetic) | ML-DSA-44 in Substrate's format (arithmetic) | Hash-KES precommits | Hash-KES short precommits | Verify (short) |
|---|---|---|---|---|---|
| 10 (7) | 1.2 KB | 29 KB | 12.7 KB | 7.9 KB | 0.4 ms |
| 30 (21) | 3.0 KB | 82 KB | 32.9 KB | 18.6 KB | 1.2 ms |
| 100 (67) | 9.1 KB | 255 KB | 99.4 KB | 53.7 KB | 3.8 ms |

ML-DSA-44 is large here because Substrate's signed precommit carries the authority's public key
(1,312 B) beside its signature (2,420 B). Post-quantum precommits cost about six times today's
Ed25519 with short votes. Midnight's authority set is small, so shipping every precommit is
affordable, and no Telescope compression is needed.

**Operators on both chains.** Midnight's block producers include registered Cardano stake pool
operators, who would also vote in Peras. Every vote therefore signs a point bound to its chain's
genesis hash and its protocol, so a Peras vote never verifies as a GRANDPA precommit or on a
testnet. Binding the message is not enough on its own: a hash-KES vote key is a tree of WOTS+
one-time keys, one per round, and a one-time key that signs two different messages can be forged.
So each operator derives a separate vote key for each chain, protocol and key epoch from one
master secret (`src/profile.rs`), and GRANDPA's prevote and precommit, both cast every round, get
separate keys too.

**Tesseract's WOTS+ inside a Midnight contract [Measured, on Midnight Preview].** To test
whether the primitive runs on Midnight's own stack, `demo/midnight-preview` verifies a WOTS+
signature inside a Compact contract and registers post-quantum key commitments with section 3's
counter and activation-delay rules. On Midnight Preview, a testnet, it deployed the contract,
registered a key and verified a signature on chain: 16 transactions, all successful, with their
ids in the demo's README (issue #126). Four findings shape any Midnight integration:

- *No BLAKE2b in Compact.* Compact's hashes are SHA-256 (`persistentHash`), Keccak-256,
  SHA-512 and a field-native hash, and it has no bitwise operators to build BLAKE2b from. The
  contract verifies the same WOTS+ construction with SHA-256 in place of BLAKE2b
  (`src/wots.rs`); the contract and the Rust reference agree on all six shared test vectors. A
  Tesseract key verifies on Midnight unchanged only if Midnight adds BLAKE2b or Tesseract adds a
  SHA-256 parameter set.
- *Verification in one transaction is too large a circuit.* All 35 chains of 15 steps are
  computed and selected, 1,065 SHA-256 blocks. Compiled with Compact 0.37.0 it is a $k = 23$
  circuit (about 8.4 million rows; Midnight's public parameters stop at $k = 25$), against
  $k = 13$ for a registration. Generating its proving keys did not complete on a 16 GB
  machine. Extrapolating from smaller circuits, it would not prove either: prover keys double with each
  $k$ (722 MB at $k = 19$, 1.44 GB at $k = 20$, so about 11.5 GB at $k = 23$), Midnight.js
  cannot send a prover key over about 1 GiB to the proof server, and the proof server needed
  9 GB to prove at $k = 19$ and more than 14.6 GB at $k = 20$. Past 2 GiB a third wall appears:
  Midnight.js loads prover keys with Node's file reader, which refuses larger files. The demo
  works around the two client-side walls: it reads large keys in chunks, checks them against the
  compiler's manifest, and builds the proving request without Midnight.js's 32-bit WebAssembly.
  This path was tested with a 4.4 GB stand-in key. Whether the proof server can prove the
  $k = 23$ circuit on a larger machine has not been measured.
- *Split, it runs.* The contract's split form checks the same signature in 14 transactions:
  one fixes the digest and its digits, 12 each walk 3 chains ($k = 19$, 484,107 rows), and one
  compresses the 35 chain ends and checks them against the registered key. On Preview a
  verification took 138,183 B in 14 transactions and 939 s of proving on four cores (73 to 78 s
  for each 3-chain group); a registration took one transaction of 9,406 B and a 1.5 s proof.
  The chain ends are public between steps, but they are public-key values, not signature
  values, and a verification is no longer atomic.
- *Over Midnight's field hash, it fits in one transaction.* Almost all of the cost is SHA-256 in
  a circuit. One 15-step chain is a $k = 17$ circuit with SHA-256, $k = 16$ with Keccak-256 and
  $k = 10$ with `transientHash`, Compact's hash for circuits, whose output is a field element.
  With the chains and the key compression over `transientHash`, and the digest, digits,
  checksum, registry and one-time rule unchanged, the whole verification is one $k = 17$
  circuit. On Preview it took one transaction of 9,646 B and a 19.5 s proof, against 14
  transactions and 939 s. Three catches. The key is a third parameter set, neither BLAKE2b nor
  SHA-256, and its signature is 35 field elements (about 1,120 B). Midnight documents
  `transientHash` as "not guaranteed to persist between upgrades" and not for deriving state, so
  a change would leave every registered key unable to verify until it is registered again (a
  loss of liveness, not of safety). And the hash is algebraic, with far less cryptanalysis behind
  it than SHA-256 or BLAKE2b. It is the cheap way to check a post-quantum signature inside
  Midnight; the SHA-256 split contract is the conservative one.
- *One registration, many signatures.* As in hash KES, the one-time keys can sit under a Merkle
  tree whose root is registered. Over the field hash, a tree of $2^{10}$ keys, with nodes
  addressed as in `hashkes::Tree`, adds 10 hashes to the circuit and leaves it at $k = 17$. On
  Preview one registration was followed by two verifications, of different leaves, each one
  transaction of 9,645 B with an 18.6 s proof. The cost moves to key generation: about 575,000
  field hashes for the tree, 101 to 104 s on four cores through Midnight's JavaScript runtime.
- *A key the size of Tesseract's bottom tree.* At $2^{17}$ keys the circuit still has $k = 17$
  (7 more field hashes), and on Preview one registration was followed by verifications of leaf 7
  and of leaf 131,071, the last, each one transaction (9,645 B and 9,640 B; 19.1 s and 19.4 s
  proofs). The tree is about 74 million field hashes. Through the JavaScript runtime that would be
  some 3.6 hours on four cores; a small Rust builder over Midnight's own Poseidon crate
  (`demo/midnight-preview/native`) computes the same outputs in 812 to 818 s, with the round
  constants precomputed once and each key's fixed input prefix absorbed once. It is not trusted:
  every node above the leaves is recomputed in JavaScript, seven leaves are rederived from the
  secret, and its 2^10 output is byte-identical to the JavaScript build. Tesseract's own
  BLAKE2b bottom tree takes 14.3 s on one core of the same machine, so the field hash costs some
  230 times more core time; once per 36-hour period, under 14 minutes on four cores fits.
- *The proof is classical.* Midnight attests "this WOTS+ signature verifies" with its
  elliptic-curve zk-SNARK, and fees are paid with classical wallet keys, so on Midnight today
  the check is post-quantum but the evidence for it is not. In exchange, the signature stays a
  private input: the ledger records only that it verified, and on which digest.

The demo shows the primitive executes on Midnight's stack. It does not deploy Tesseract
consensus on Midnight.

What is still missing for Midnight: GRANDPA's two-phase rounds and catch-up, the authority-set
handover, and an integration with Substrate itself; the Substrate encoding here has not been
checked against headers from a running Midnight node. Midnight's ledger proof system is also curve-based and needs its
own plan. Midnight has opened two problem statements on the ledger side, MPS-0050 (post-quantum
confidentiality for shielded notes, the harvest-now, decrypt-later risk) and MPS-0051 (post-quantum
authorisation for unshielded spending); both are outside consensus and outside Tesseract's scope.

## 12. A layer 2 for Cardano and Midnight

Sections 3 to 11 change how a chain agrees on blocks, which only the chain's own community can
adopt. A layer 2 needs no such change. It is a set of contracts that anyone can put on Cardano
and Midnight as they are today, and it brings post-quantum signatures to payments first.

This one is a prototype in `l2/`, separate from the consensus protocol. It does not use the iVRF
or the hash KES, nothing in it rests on the open Praos proof, and it closes none of the four gaps.
`docs/layer2.md` is its full description. Every run below used test funds.

### 12.1 What it is

An **optimistic rollup**: an operator, the *sequencer*, collects payments, posts them to Cardano in
batches, and each batch counts unless someone shows within a set time that it is wrong.

- **Post-quantum accounts.** Moving funds inside the layer 2 takes an ML-DSA-44 signature
  (FIPS 204), never an elliptic-curve one. A key can sign as often as its owner likes.
- **No fee for the user inside it.** There is no fee field. The operator pays ada on Cardano and
  DUST on Midnight, and a quota of 16 transactions per account and batch limits spam. Depositing,
  or forcing an exit, is an ordinary Cardano transaction that the user pays for.
- **The data is on Cardano.** The contract hashes every record and every state root itself, so the
  operator cannot hide them, and anyone can rebuild every balance from Cardano alone.
- **No trust in the operator for safety**, as long as one honest watcher can reach Cardano in time
  (section 12.6).

### 12.2 How a false batch falls

A batch is a list of records in steps of up to six, with the state root after each step. Signatures
are left out, because with its key each one takes 3,732 bytes against about 18 for a transfer. Four
rules make up for that:

| Dishonest act | What stops it |
|---|---|
| A wrong balance, or a record the rules forbid | **Fraud proof.** The contract runs that one step again and reverts the batch and every later one, in one transaction |
| A payment its owner never signed | **Demand.** The sequencer must show the owner's signature on Cardano in time, or the batch is reverted |
| Ignoring a user | **Forced exit.** The user has their signature checked on Cardano, then posts the record to an inbox there that batches must consume in order |
| Going silent | After a set time without a final batch, anyone may post one |

<!-- fig:rollup -->

**Cheating has a price.** The sequencer locks a bond, 100 ada on the test networks, and loses it
when a batch is reverted. Half goes to whoever found the fault and half stays in the contract for
good. If all of it were paid out, a dishonest sequencer could revert its own batch and lose nothing.

**Only the finder is paid.** A fraud proof waiting to land is public, so anyone could copy it and
put their own name in. A watcher therefore first posts a *notice*, a small token that shows they
have something but not what. The proof opens the notice, and the reward needs one that is an hour
old, which a copier does not have. Safety never waits for this: a proof without a notice still
reverts the batch at once and simply pays nobody. A dishonest sequencer can give notice first and
win back half of its own bond, so a watcher cannot count on the reward. That is one more reason why half is never
paid out.

### 12.3 What fits in a batch [Measured]

One Cardano transaction holds 820 transfers. The first version held 280.

<!-- fig:capacity -->

Most of the gain comes from posting one state root for up to six records instead of one for each. A
transfer went from 51.3 bytes to 18.1. On Preprod the full batch was a transaction of 15,827 bytes
that cost 1.40 test ada, about 0.0017 ada a transfer before finalising. One full batch in every
20-second block would be 41 transfers a second **[Estimate]**. No run tried for that rate.

### 12.4 Checking a post-quantum signature on Cardano [Measured]

Plutus has no built-in for ML-DSA. One is proposed (CIP-0206, open, not merged) **[Cited]**. Until
then a script does the arithmetic itself, and the check is too large for one transaction, so it is
split in two. The first half computes two of the four rows of $Az - c \cdot t_1 \cdot 2^{13}$ and
mints a token that records what it found. The second computes the other two rows and the hashing,
looks for the first token, and mints a token that says this key signed this message. The settlement
contract only looks for that second token.

| On Cardano Preprod, 25 December 2026 | Bytes | Fee (test ada) | Memory | Steps |
|---|---|---|---|---|
| [Post 820 transfers](https://preprod.cardanoscan.io/transaction/f112829de1dc315a6e901005a21a2f6416639cea1b034d4154b31421a23825ef) | 15,827 | 1.40 | 21.8% | 13.7% |
| [Fraud proof, a step of six](https://preprod.cardanoscan.io/transaction/b6a2efde1f2f2178ace1c0a0956c075debb82126bf784f0153973940897f5983) | 11,970 | 1.40 | 33.8% | 22.1% |
| [ML-DSA check, first half](https://preprod.cardanoscan.io/transaction/2ba5c905d6021f1b4553d65ca25f64f26ecd6e55472515c6c4b096243c248070) | 10,300 | 1.35 | 30.9% | 31.1% |
| [ML-DSA check, second half](https://preprod.cardanoscan.io/transaction/dfacf44b94ac2b79d0fb322e92c406bc8a0d9e3f14bd3823925c28171ff52851) | 12,465 | 1.78 | 55.5% | 45.4% |
| [Force an exit](https://preprod.cardanoscan.io/transaction/8b0097f032a5854f15e6f23238d060c2f27eb99a7e08c90457c38d87ed97207c) | 1,773 | 0.52 | 3.6% | 2.1% |
| [Return from Midnight](https://preprod.cardanoscan.io/transaction/a60592a1c5456f86c01f32f9a9364bee8b27e16d36687d1df55497a49dc94b8f) | 3,559 | 0.95 | 28.1% | 18.4% |

Memory and steps are shares of what one transaction may use. The whole run took 33 transactions and
23.64 test ada in fees. It posted a batch of 820 false balances and reverted it, answered a demand
with a real ML-DSA-44 signature, and paid a user who forced an exit past the operator. A signature
costs three transactions wherever one is needed, 3.67 to 3.84 test ada in this run. A built-in would
bring that back to one. The same run in an emulator, which CI repeats, also tried 166 altered
transactions, and the contract refused all of them.

### 12.5 To Midnight and back

Neither chain can read the other, so a group of three *attestors* carries two facts across, and two
of the three must agree. Going out, they state a final batch's withdrawals to a Midnight contract,
which mints a token for each while the ada stays locked on Cardano. Coming back, the holder gives
the tokens to that contract, the attestors sign the entry, and it enters the layer 2 as a deposit.
Their signatures on returns are hash-based, from the same WOTS+ construction as Tesseract's KES,
with SHA-256 so that both chains can compute it.

<!-- fig:bridge -->

**On Midnight Preview [Measured].** A wallet that held no NIGHT and no DUST received a withdrawal of
5 test ada and gave 4 of them back. The operator's DUST paid every fee, including that wallet's.
The proof for the payout took 68.0 seconds and the one for the return 2.3 seconds, on a machine
that was also syncing a wallet.

**What the attestors are trusted with [Gap].** Two dishonest attestors can mint tokens that nothing
backs, or bring back tokens that nobody gave up, and holders of the Midnight token lose. If two
refuse to sign, a return is stuck, and so are the ones after it. They cannot reach the money of
anyone who stayed on the layer 2: the Cardano contract adds up what final batches sent to Midnight
and never lets more than that come back.

### 12.6 What is claimed, and what is not

**[Conjectured]** Funds in the layer 2 are safe if ML-DSA-44 is unforgeable, SHA-256 resists the
attacks that WOTS+ and Merkle trees assume away, Cardano works, attestors never sign twice at one
number, and at least one honest watcher can get a transaction into Cardano before a batch is final.
There is no written proof.

What it is not:

- **Not quantum-safe from end to end.** Every signature the layer 2 itself relies on for payments and
  returns is post-quantum. The chains under it are not: Cardano's and Midnight's signatures and Midnight's
  proofs are classical, and an attacker who can rewrite Cardano can rewrite this. That is the
  problem sections 3 to 11 address.
- **Not decentralised.** There is one sequencer.
- **Not covered by its bond.** The bond makes a false batch cost something. A fraud nobody notices
  in time could still take everything in the contract.
- **Not private.** Amounts and receivers are public on Cardano.
- **Not reviewed.** The ML-DSA check accepted all 124 signatures that a separate library made and
  refused every altered field tried, but nobody outside the project has read it.
- **Not a service.** One operator played every part in these runs, the attestors included, and the
  waiting times were cut to minutes. The runs show that the transactions work and what they cost.
  They do not test the trust assumptions.

The test-network values are a 100 ada bond, 24 hours to dispute a batch, 12 hours to answer a
demand, and 72 hours of silence before someone else may post. Each has its reason in
`l2/src/defaults.rs`. They are not recommendations for real funds.

## 13. Roadmap to a proven protocol

In order:

1. Repair Lemma 2's classical text and duplicate-root scope, fix and regenerate issue #285's affected numbers, then write the full proof of Conjecture 9 (section 6.3, items 1 to 3).
2. Replace or prove the hash KES (item 4), build a production anchor adapter, and wire vote, AURA and GRANDPA keys to it.
3. Lift Lemma 2 and Proposition 10 to the QROM (section 7) and settle quantum composition.
4. Get outside review: submit the proof to cryptographers who work on Ouroboros, and to a venue.
   Until then, every "Proven" in this paper means "proved here, not yet peer reviewed".
5. Complete the finality protocol: prevote and precommit, catch-up, the authority-set handover,
   committee sampling, and the threshold a compressed Peras certificate may prove.
6. Measure $\Delta$ with realistic header sizes and run the benchmarks on phones.
7. Decide the never-migrate policy, and whether own-schedule lookahead needs a mitigation.
8. For the layer 2, write its safety argument down as a proof, have the on-chain ML-DSA check
   reviewed, and settle who the attestors are and what the bond should be before any real funds.

## 14. Claim register

| # | Claim | Label |
|---|---|---|
| 1 | Shor breaks every elliptic-curve component of Praos | Cited |
| 2 | iVRF openings are unique (adversarial keys) | Proven for Tesseract's encoding; Cited (2022/993 Thm 5.1) |
| 3 | Distinct adversarial roots give fresh leader coins given commitment and stake fixed before the nonce | Conjectured (classical ROM; printed proof under repair, issue #390) |
| 4 | Honest leaders stay private until they publish | Proven (ROM); Cited (standard model) |
| 5 | Hash KES is forward secure | Conjectured |
| 6 | ML-DSA KES is forward secure | Cited components, standard composition |
| 7 | Hybrid AND is unforgeable if either scheme is | Proven |
| 8 | No cross-era signature reuse or downgrade | Proven |
| 9 | The checkpoint pins pre-cutover history | Proven (given the right checkpoint value) |
| 10 | Praos's persistence and liveness theorem | Cited |
| 11 | Tesseract inherits Praos's guarantees | **Conjectured (the open proof)** |
| 12 | Same against quantum adversaries | Conjectured |
| 13 | Header sizes 1,598 B / 1,662 B (anchored hash KES) and 2,280 B / 2,344 B (hash KES) | Measured |
| 14 | Timings in section 8.2, on two machines | Measured (noisy VM; single-threaded desktop) |
| 15 | A Telescope certificate over short hash-KES votes is 134 KB and verifies in 10 ms (500 seats, proving more than 300 of 450) | Measured |
| 16 | Simulator: common prefix holds at 30% stake against private-chain, equivocating, grinding and lookahead-aware adversaries, and breaks against a partition-capable one | Measured, pre-#285 where the run spans 3+ epochs, but the simulator is too weak to count as evidence of security |
| 17 | Hardware choice does not affect security | Proven (by definition of the model) |
| 18 | AI-driven attackers are covered by the model; AI's real impact is on implementations | Proven (by definition) / not a cryptographic claim |
| 19 | A certificate cannot be accepted for a block that at most $n_f$ seats signed, except with probability below $2^{-128}$ per query | Proven (Proposition 10, classical ROM) |
| 20 | Finality with PQ votes stays safe below the stake threshold and breaks above it, in the simulator | Measured, pre-#285 where the run spans 3+ epochs, weak evidence |
| 21 | A lookahead-aware withholding adversary takes 1 to 4 points more than its 30% stake, without breaking common prefix, in the simulator | Measured, pre-#285 where the run spans 3+ epochs, weak evidence |
| 22 | Finality by descendant-support Telescope certificate matches the vote tally in every measured run, partitions included, at stake-proportional seats and 128-bit model soundness, in the simulator | Measured, pre-#285 where the run spans 3+ epochs, weak evidence |
| 23 | A $w = 256$ vote signature is 288 B and costs 9.0 times the verification hashes of $w = 16$ | Measured |
| 24 | A finality certificate over short votes reproduces the full-vote certificate's simulator outcomes at about half the evidence per finalization | Measured, pre-#285 where the run spans 3+ epochs, weak evidence |
| 25 | Peras certification settles blocks about 40% faster in converging networks and does not rescue a 30% partition, in the simulator | Measured, pre-#285 where the run spans 3+ epochs, weak evidence |
| 26 | Checking descendant certificates from shipped headers alone, without the chain, changes no simulator decision, at 0.02 to 1.29 headers per finalization | Measured, pre-#285 where the run spans 3+ epochs, weak evidence |
| 27 | A post-quantum GRANDPA justification with Substrate's verification rules is 54 KB with short hash-KES precommits at 100 authorities | Measured |
| 28 | A post-quantum Peras certificate with the exact 3/4 quorum is 272 KB with short hash-KES votes at 500 seats | Measured |
| 29 | A Midnight header sealed with hash KES under Substrate's AURA checks is 845 B (1,527 B for an author's first block of a period), against 186 B with sr25519 and 2,542 B with ML-DSA-44 | Measured |
| 30 | Tesseract's WOTS+ (SHA-256 instance) verifies inside a Midnight Compact contract, agreeing with the Rust reference on all test vectors; on Midnight Preview one verification took 14 transactions (138,183 B, 939 s of proving), a registration one (9,406 B) | Measured on Midnight Preview (testnet); the one-transaction $k = 23$ form is compiled and executed locally but not proven |
| 31 | With its chains over Midnight's field hash (`transientHash`), a WOTS+ verification is one $k = 17$ circuit; on Midnight Preview it took one transaction of 9,646 B and a 19.5 s proof | Measured on Midnight Preview (testnet); a different key from Tesseract's, and `transientHash` is not guaranteed to persist between Midnight upgrades |
| 32 | Under a Merkle tree of $2^{10}$ such keys, one registration covers 1,024 signatures and each verification stays one $k = 17$ transaction; on Midnight Preview two leaves verified under one registration (9,645 B and an 18.6 s proof each) | Measured on Midnight Preview (testnet); the same caveats as claim 31 |
| 33 | Under a tree of $2^{17}$ such keys, Tesseract's bottom-tree size, each verification is still one $k = 17$ transaction; on Midnight Preview leaves 7 and 131,071 verified under one registration (9,645 B and 9,640 B; 19.1 s and 19.4 s proofs), and a native build of the field hash makes the tree in 812 to 818 s on four cores | Measured on Midnight Preview (testnet) and locally; the same caveats as claim 31 |
| 34 | Registration gossip limited to 2 or 3 peers a send, adversarially routed, relayed over several hops, confined to ring or random graphs, or eclipsed for one or two pools changes no recorded chain outcome, in the simulator | Measured, pre-#285 where the run spans 3+ epochs, weak evidence |
| 35 | Honest blocks relayed only along a sparse graph shorten the chain and raise rollbacks (deepest 3) while common prefix at depth 20 holds, in the simulator | Measured, pre-#285 where the run spans 3+ epochs, weak evidence |
| 36 | Ouroboros Genesis's density rule, as implemented, adopts a denser chain exactly when the rollback is within $k$, falls back to length on equal density and keeps the current chain on a full tie, in nine bootstrap scenarios | Measured (chain-store scale, not the simulator) |
| 37 | An opt-in anchored block forger reopened nothing across simulated same- and cross-period local rollbacks, with signer-scoped key history | Measured (in-memory reference model; no production adapter, vote/AURA/GRANDPA unwired) |
| 38 | C and Haskell bindings expose the primitives, and a verify-only WebAssembly client validates a chain from public genesis in Node and Chromium | Measured (prototype; no node integration, fork choice, networking or phone result) |
| 39 | A recorded decoder fuzz run covered 69,000,000 cases with zero decoder panics or canonical re-encoding violations in its stated scope | Measured (PR #217; not an audit) |
| 40 | CUDA Merkle outputs matched the BLAKE2b-256 oracle, while GPU end-to-end medians were slower than the CPU baseline at 524,288 pairs | Measured (synthetic public inputs; parity, not speed or security) |
| 41 | A Telescope certificate over short votes, at a three-quarter head-count quorum, is 117,518 B at 208 seats and 209,732 B at 1,500, with a median check of 8.6 to 14.5 ms | Measured (one machine, one thread; not a Leios integration) |
| 42 | Through the C ABI a hash-KES signature takes 50.8 µs once the period's tree exists; the first of a period took 12.86 to 13.43 s | Measured (one key; no checkpoint or production anchor) |
| 43 | The reference verifier checks a post-quantum Midnight AURA seal in 55.3 to 57.4 µs | Measured (one thread; not chain sync) |
| 44 | With honest stake split evenly, finality safety holds at 33% adversarial stake and breaks at 1/3, where the arithmetic fixed beforehand puts it, in the simulator | Measured, pre-#285 where the run spans 3+ epochs, weak evidence |
| 45 | No altered copy was accepted in sweeps of a full-vote certificate (every bit), Peras certificates, GRANDPA justifications and Midnight AURA headers: 198,450 in all | Measured (fixed test inputs; not a proof) |
| 46 | 2,400,000 fuzz cases over 24 targets in an overflow-trapping build gave no trap or panic | Measured (fixed seeds; not an audit) |
| 47 | One Cardano transaction settles 820 layer 2 transfers, in 15,827 B and for 1.40 test ada | Measured on Cardano Preprod (testnet) |
| 48 | One Cardano transaction reverts a false layer 2 batch and pays the watcher half of the bond, and a user can force an exit past the operator | Measured on Cardano Preprod (testnet); one operator played every part |
| 49 | An ML-DSA-44 signature is checked on Cardano without a built-in, in two transactions of 10,300 B and 12,465 B | Measured on Cardano Preprod (testnet); the check is unreviewed code |
| 50 | Layer 2 funds went to Midnight and back, with the operator's DUST paying for a wallet that had none | Measured on Cardano Preprod and Midnight Preview (testnets) |
| 51 | Layer 2 funds are safe if ML-DSA-44 and SHA-256 hold, Cardano works, attestors never reuse a one-time key, and one honest watcher can reach Cardano in time | Conjectured (no written proof) |
| 52 | The Midnight side of the layer 2 needs no trusted group | Gap (two of three attestors are trusted) |

## References

- Babbush, Zalcman, Gidney, Broughton, Khattar, Neven, Bergamaschi, Drake, Boneh. *Securing
  Elliptic Curve Cryptocurrencies against Quantum Vulnerabilities: Resource Estimates and
  Mitigations.* arXiv:2603.28846, 2026.
- Ambainis, Hamburg, Unruh. *Quantum Security Proofs Using Semi-classical Oracles.* Crypto 2019.
- Badertscher, Gaži, Kiayias, Russell, Zikas. *Ouroboros Genesis: Composable Proof-of-Stake
  Blockchains with Dynamic Availability.* CCS 2018; ePrint 2018/378.
- Bellare, Yee. *Forward-Security in Private-Key Cryptography.* CT-RSA 2003.
- Bindel, Herath, McKague, Stebila. *Transitioning to a Quantum-Resistant Public Key
  Infrastructure.* PQCrypto 2017.
- Brassard, Høyer, Tapp. *Quantum Cryptanalysis of Hash and Claw-Free Functions.* LATIN 1998.
- Buchmann, Dahmen, Hülsing. *XMSS: A Practical Forward Secure Signature Scheme Based on Minimal
  Security Assumptions.* PQCrypto 2011.
- Cai. *Strategic Mining in Proof-of-Stake with Practical Random Election* (Lookahead-Aware
  Mining). Cryptology ePrint Archive 2025/1428.
- Cardano Problem Statements CPS-0030 (*Quantum-secure settlement layer*) and CPS-0027 (Plutus
  scope); Rusch, Wiley, Leathers, Dean, *Post-Quantum Credential Migration*, *Legacy Signature
  Retirement* and *Unclaimed Property for Unrecovered Legacy Value*, CIP drafts,
  cardano-foundation/CIPs PRs #1346 to #1348 (December 2026, proposed).
- Chaidos, Kiayias, Reyzin, Zinovyev. *Approximate Lower Bound Arguments.* Eurocrypt 2024; ePrint
  2023/1655.
- David, Gaži, Kiayias, Russell. *Ouroboros Praos: An Adaptively-Secure, Semi-synchronous
  Proof-of-Stake Blockchain.* Eurocrypt 2018; ePrint 2017/573.
- Esgin, Ersoy, Kuchta, Loss, Sakzad, Steinfeld, Yang, Zhao. *A New Look at Blockchain Leader
  Election: Simple, Efficient, Sustainable and Post-Quantum.* AsiaCCS 2023; ePrint 2022/993.
- Kiltz, Lyubashevsky, Schaffner. *A Concrete Treatment of Fiat-Shamir Signatures in the Quantum
  Random-Oracle Model.* Eurocrypt 2018.
- Lemur: preview writeup v0.2, submitted to the NIST multi-party threshold call (lattice
  multisignature; figures as reported there).
- Stewart, Kokoris-Kogias. *GRANDPA: a Byzantine Finality Gadget.* arXiv:2007.01560, 2020.
- Hülsing. *W-OTS+: Shorter Signatures for Hash-Based Signature Schemes.* AFRICACRYPT 2013.
- Hülsing, Kudinov. *Recovering the Tight Security Proof of SPHINCS+.* Asiacrypt 2022.
- Midnight Proposals MPS-0050 (post-quantum confidentiality for shielded note delivery) and
  MPS-0051 (post-quantum authorisation for unshielded spending).
- Cardano Improvement Proposal CIP-0206 (ML-DSA built-in for Plutus; cardano-foundation/CIPs PR
  #1300, open), and CIP-0164 (Ouroboros Leios, proposed).
- Midnight documentation: *DUST sponsorship* and *DUST architecture*, docs.midnight.network.
- NIST FIPS 204 (ML-DSA), FIPS 205 (SLH-DSA), SP 800-208 (stateful hash-based signatures).
- NIST IR 8547, *Transition to Post-Quantum Cryptography Standards* (final, October 2026).
- Unruh. *Universally Composable Quantum Multi-Party Computation.* Eurocrypt 2010.
- Unruh. *Revocable Quantum Timed-Release Encryption.* Journal of the ACM, 2015 (one-way to hiding
  lemma).
- Zhandry. *A Note on the Quantum Collision and Set Equality Problems.* Quantum Information and
  Computation, 2015.
- Repository documents: `docs/SPEC.md`, `docs/layer2.md`, `docs/quantum-leios.md`, `docs/threat-model.md`, `docs/ouroboros-pq.md`,
  `docs/signature-choice.md`, `docs/HARDWARE.md`, `docs/vote-aggregation.md`,
  `bench/results/vote-cert.md`, `bench/results/lam-withholding.md`, `bench/results/finality-cert.md`,
  `bench/results/wots-w256.md`, `bench/results/finality-desc.md`, `bench/results/per-node-mempools.md`; independent reviews VERIFY-1 and VERIFY-2 on issue #6.
