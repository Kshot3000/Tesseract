
# Tesseract: Post-Quantum Ouroboros Consensus for Cardano and Midnight

White paper, draft 0.3, 9 December 2026. Research prototype, not audited.

Draft 0.3 changes: hash-KES header sizes re-measured after the top-material hoist (issue #33) —
PQ-only 1,623 B, hybrid 1,687 B (was 2,281 / 2,345); the top material (694 B encoded) is now a
once-per-period on-chain registration, so headers carry only the bottom material. Sections 3.5
and 8.1, the open-questions table and the evidence table updated.

Draft 0.2 changes: header sizes corrected to the bench-measured values on the merged tree
(2,281 / 2,345 / 4,694 / 4,758 B); section 8.3 updated with the equivocation and nonce-grinding
adversaries merged in PR #20; roadmap item 1 updated to the merged state of PRs #10–#16, with
PR #14's two VERIFY-2 must-fixes still open.

## Abstract

Ouroboros Praos, the consensus protocol behind Cardano, depends on elliptic-curve cryptography
in three places: the verifiable random function (VRF) that privately elects slot leaders, the
key-evolving signature (KES) that signs block headers, and the cold key that authorises a pool's
hot keys. Shor's algorithm breaks all three. Tesseract keeps the structure of Praos and replaces
each of these with a post-quantum primitive whose security rests on hash functions alone: a
Merkle-committed indexed VRF (iVRF, Esgin et al., ePrint 2022/993) for leader election, a
WOTS+/XMSS^MT-style KES for block signing, and SLH-DSA (FIPS 205) for cold keys. It moves
operational certificates on chain, and the KES top material once per period, which brings a post-quantum header to about 1.6 KB.
It adds a migration path with scheme-tagged headers, a hybrid era in which both classical and
post-quantum signatures must verify, and a checkpointed post-quantum-only cutover. For committee
votes (Peras on Cardano, GRANDPA on Midnight) it proposes hash-KES votes compressed with
Approximate Lower Bound Arguments (ALBA).

This paper says exactly how much of that is proven. The properties of the individual building
blocks are either proven here or cited from peer-reviewed work. The central claim, that Praos
keeps its guarantees when its VRF is replaced by the iVRF under Tesseract's commitment-timing
rules, is **not yet proven**. We state it as a conjecture, prove the key lemma it rests on in the
classical random-oracle model, and list exactly what a full proof still needs.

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
code in an open pull request rather than on `main`, the PR number is given. As of this draft,
PRs #10, #11, #13, #14, #15 and #16 were open; all have since merged to `main`.

**Short answer to "is Tesseract provably secure?"** Not yet. Its building blocks are, under
standard hash assumptions (with one exception, the hand-written hash KES, whose proof is
by analogy to XMSS and SPHINCS+). The composition, "Praos with the iVRF", is a conjecture
with a clear proof strategy (section 6). The protocol is also not yet proven against quantum
adversaries in the formal sense, because the Praos proof and our key lemma are in the classical
random-oracle model (section 7).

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

Out of scope: wallet and transaction signatures (ledger layer; ML-DSA is the intended choice),
the network layer (eclipse attacks, peer selection), and Midnight's zero-knowledge proof system.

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
| Committee votes (design) | Hash-KES votes with an ALBA certificate (ePrint 2023/1655) | Random oracle |
| Classical leg in the hybrid era | Ed25519 | Discrete log (not post-quantum) |

### 3.2 Keys

Each pool holds an SLH-DSA cold key (pool id = $H(\text{cvk})$), a KES key covering 64 periods of
36 hours, and an iVRF master seed from which one iVRF key per epoch is derived. The cold key
signs an operational certificate $(\text{kes\_pk}, \text{counter}, \text{start\_period},
\text{scheme\_id})$, which is **registered on chain** rather than carried in every header [SPEC
§7a]. A new certificate with a higher counter replaces the old one immediately, which is also a
revocation mechanism.

### 3.3 Leader election with the iVRF [SPEC §5]

For pool $P$ and epoch $e$ with $N$ slots:

$$v_i = H(\texttt{ivrf/value}, \text{seed}_e, e, i), \qquad C_{P,e} = \mathrm{MerkleRoot}\big(H(\texttt{ivrf/leaf}, v_i)\big)_{i<N}.$$

The pool registers $C_{P,e}$ on chain. To claim slot index $i$ under epoch nonce $\eta_e$ it reveals
$\pi = (v_i, \text{path}_i)$, and everyone computes

$$y^{\text{lead}} = H(\texttt{ivrf/leader}, C, v_i, \eta_e, i), \qquad y^{\text{nonce}} = H(\texttt{ivrf/nonce}, C, v_i, \eta_e, i).$$

$P$ leads slot $i$ iff $y^{\text{lead}} / 2^{256} < \phi_f(\sigma_P)$. On `main` this comparison uses the
first 64 bits and floating point. PR #10 makes it exact, with big-integer fixed-point arithmetic
in the style of Cardano's `checkLeaderValue`. (Independent review: PASS, issue #6 VERIFY-2.)

The proof is $32 + 32\lceil\log_2 N\rceil$ bytes, 640 bytes at $N = 432{,}000$.

### 3.4 The timing rules that make the iVRF safe [SPEC §7, PR #14]

The iVRF's outputs are fixed the moment $C_{P,e}$ is fixed. So the commitment, and the stake it is
weighted by, must both be fixed before anything that influences $\eta_e$ exists. $\eta_e$ is built
from blocks in epoch $e-1$. Two rules enforce this:

- **Rule 7.0 (stake snapshot).** $\sigma_P$ for epoch $e$ is the stake at the first slot of
  epoch $e-1$.
- **Rule 7.1 (settled commitments).** $C_{P,e}$ must be registered at a slot $s$ with
  $s + \text{stability\_window} \le$ the first slot of epoch $e-1$. The stability window
  ($3k/f$ = 129,600 slots on mainnet) is deeper than any rollback, so a fork cannot swap a
  commitment. The first registration for an epoch is final.

**[Gap]** Rule 7.1 exists on `main` only in the weaker form "registered in an epoch $\le e-2$".
PR #14 implements both rules, but independent review (VERIFY-2) found two must-fix issues: a pool
registered after genesis enters the current and next epoch's snapshot, which reopens the grinding
lever rule 7.0 closes; and the small test parameters set a stability window of about 5 blocks,
below the simulator's $k = 20$. Registrations are also not yet carried as transactions inside
blocks. The security argument in section 6 assumes both rules hold as stated above.

### 3.5 Block signing [SPEC §4, §4b]

The default KES is a two-layer hash-based tree. The top layer has one WOTS+ key per KES period.
Each period's bottom layer has one WOTS+ key per slot, and the period's top key signs the bottom
root once. A header signature is (period, slot offset, pub_seed, WOTS+ signature on the header
digest, bottom path): 858 bytes at mainnet parameters. The top WOTS+ signature on the bottom
root and the top path are constant within a period, so they are a once-per-period on-chain
registration (694 bytes encoded) rather than part of every header. All hashing inside the KES is a tweakable hash keyed by a per-key public seed and a
structured address (layer, period, key index, chain, step), as in SPHINCS+.

Each WOTS+ key may sign only once. The signer refuses to sign at or below the last slot offset it
signed in a period. Forward security comes from a seed chain $s_{t+1} = H(s_t)$ whose old values are
erased.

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

Longest valid chain, with no rollback deeper than $k$ (2,160 on mainnet). Ties keep the current
chain. Not yet modelled: Praos's tie-break by leader output and Ouroboros Genesis's density rule.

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
cite it for this. Tesseract instead relies on the timing rule: the commitment is fixed before the
nonce exists, and the nonce is hashed into the output. The following lemma makes that precise.

**Lemma 2 (leader outputs are fresh coins) [Proven, classical random-oracle model].** Model $H$
as a random oracle with 256-bit output. Consider an adversary $\mathcal{A}$ making at most $q$
oracle queries, in the following game:

1. $\mathcal{A}$ outputs a set of commitments $C_1, \ldots, C_m$ (its pools for the epoch).
2. A nonce $\eta$ is sampled uniformly from $\{0,1\}^{256}$, independently of $\mathcal{A}$'s view,
   and given to $\mathcal{A}$.
3. $\mathcal{A}$ outputs openings for any set of pairs $(j, i)$.

For each $(j, i)$, let $L_{j,i}$ be the event that $\mathcal{A}$ outputs a valid opening $v$ for
$(C_j, i)$ with $H(\texttt{ivrf/leader}, C_j, v, \eta, i) < T_j$, for thresholds $T_j$ fixed in step 1.
Then there are independent events $L^*_{j,i}$ with $\Pr[L^*_{j,i}] = T_j / 2^{256}$ such that

$$\Pr\big[\exists (j,i): L_{j,i} \wedge \neg L^*_{j,i}\big] \;\le\; \frac{2q^2 + q}{2^{256}}.$$

In words: up to a negligible error, each adversarial pool's leader events are independent coins
with the honest probability, exactly as with an ideal VRF.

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
their probabilities is at most $(2q^2 + q)/2^{256}$. ∎

*Duplicate commitments.* If two adversarial pools register the same commitment, their coins for a
slot coincide, and the chance that either leads is $\max(\phi_f(\sigma_1), \phi_f(\sigma_2)) \le
\phi_f(\sigma_1 + \sigma_2)$. So sharing commitments never helps the adversary lead more often,
and the node could simply reject a duplicate commitment.

*Notes on the lemma.*

- **Where the timing rules enter.** Step 2 requires $\eta$ to be independent of $\mathcal{A}$'s
  view when the commitments **and thresholds** are fixed. Rule 7.1 fixes the commitments and rule
  7.0 fixes the stake, hence the thresholds $T_j$, before any block feeding $\eta_e$ exists. Without
  rule 7.0 an adversary could register many zero-stake pools, wait, and move stake to the pool with
  the best schedule. That was the grinding path VERIFY-1 found.
- **The nonce is not uniform in reality.** The adversary influences $\eta_e$ by choosing which of
  its blocks to publish before the cutoff. Praos models this with a *resettable leaky beacon*
  $\mathcal{F}^{\tau,r}_{\text{RLB}}$: the adversary may see the next nonce early and resample it up
  to $r$ times. Lemma 2 applies to each of the $r$ candidate nonces, so the adversary is choosing
  among at most $r$ independent draws of the whole leader schedule, which is exactly what
  $\mathcal{F}_{\text{RLB}}$ grants it in Praos. Section 6 relies on this.
- **Honest pools.** For an honestly generated key, $v_i = H(\texttt{ivrf/value}, \text{seed}_e, e, i)$
  with a secret seed, so in the random-oracle model each unrevealed $v_i$ is uniform and independent
  of everything the adversary sees until the pool reveals it or is corrupted. Hence honest
  leaders stay private until they publish, which is what Praos's adaptive-corruption argument uses.
  **[Proven, ROM]** by the same freshness argument. In the standard model, the iVRF paper's Theorem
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

**[Gap]** The one-time property depends on persisting `last_signed` across restarts. The
prototype resets it whenever the bottom tree is rebuilt. VERIFY-1 rated this the most important
implementation item before any real use.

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

### 4.9 Vote certificates (design, not implemented)

**[Cited]** Chaidos, Kiayias, Reyzin and Zinovyev (Eurocrypt 2024, ePrint 2023/1655) define
Approximate Lower Bound Arguments: a prover holding at least $n_p$ valid elements (here, votes)
convinces a verifier that at least $n_f < n_p$ exist, by revealing a small, hash-selected subset.
The non-interactive Telescope construction is sound in the random-oracle model: an adversary
holding fewer than $n_f$ valid elements succeeds with probability about $2^{-\lambda_{\text{sec}}}$
per oracle query. It needs no trusted setup.

**[Estimate]** At 128-bit security the paper's weighted construction reveals 139 votes at a
66/33 honest-to-adversarial ratio, or 70 at 80/20. With 1.6 kB hash-KES votes that is about 225 kB
or 112 kB per certificate, against about 600 kB for sending all 375 votes of a 500-seat committee
at 75% quorum (`docs/vote-aggregation.md`, PR #15). None of this is implemented or measured yet.

**[Conjectured]** Combining ALBA with hash-KES votes gives a certificate whose soundness rests on
the random oracle and the KES alone. A proof needs ALBA's soundness composed with the KES's
unforgeability, plus an analysis of how the committee is sampled.

## 5. Migration: classical, hybrid, post-quantum-only

PR #16 implements the route chosen for the project:

1. **Classical era (today).** Scheme id 0x01: Ed25519 only.
2. **Hybrid era.** Ids 0x02 (hash KES) or 0x04 (ML-DSA KES): both credentials required, both
   verified (Theorem 5). Cost: 64 bytes per header.
3. **Post-quantum-only era.** Ids 0x03 or 0x05: Ed25519 forbidden.
4. **Checkpoint at cutover.** Classical-era history can be forged by a quantum adversary, so the
   hard fork that ends the hybrid era names a checkpoint at or after the last classical-only
   block (Proposition 7). Hybrid-era blocks stay safe without it, because their PQ signatures
   still bind them.

The scheme-id registry is append-only: an id's meaning never changes, unknown ids are rejected,
and the expected id comes only from the era schedule, so there is no negotiation to downgrade
(Proposition 6). Operational certificates are bound to one id, so a hybrid-era certificate is
useless after cutover.

**[Conjectured]** The protocol stays secure across the era boundaries. The per-era argument is
Praos's, and Propositions 6 and 7 cover the boundary-specific attacks we know of (relabelling,
cross-era signature reuse, history replacement). A full argument needs the hard-fork combinator's
own analysis, which Cardano has not published as a formal proof either.

**[Gap]** The prototype's classical leg is a plain Ed25519 key per certificate, not Sum6 KES, and
it uses the iVRF in every era. On Cardano the ECVRF would be replaced by the iVRF at the start of
the hybrid era, with its own registration lead time (rule 7.1).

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
the Praos bound plus $(2q^2 + q)/2^{256}$ times the number of epochs and beacon resets, plus the forgery advantage
against the KES, provided rules 7.0 and 7.1 hold with the stability window at least the rollback
bound, and registrations are carried on chain.

### 6.3 Proof strategy

The Praos proof uses its VRF functionality for three things. If the iVRF, under the timing rules,
supplies each of them, the Praos combinatorial analysis (the characteristic-string and fork
arguments) applies unchanged, because that analysis only sees the induced distribution of
slot leaders.

| What Praos needs from $\mathcal{F}_{\text{VRF}}$ | iVRF under rules 7.0 and 7.1 | Status |
|---|---|---|
| (a) One output per party per slot | Lemma 1 | **Proven** (collision resistance) |
| (b) Adversarial parties' leader events are independent coins with probability $\phi_f(\sigma)$, even for keys they generate, given the beacon value | Lemma 2, per beacon value | **Proven** (classical ROM) |
| (c) Honest parties' outputs hidden until published, so adaptive corruption cannot target future leaders | Note to Lemma 2; iVRF Thm 5.2 | **Proven** (ROM) / **Cited** (standard model) |
| (d) Beacon resets: the adversary's power to bias $\eta$ is no more than Praos's $r$ | Same nonce construction as Praos; Lemma 2 applies to each candidate | **Conjectured** |
| (e) Per-epoch keys and registration fit Praos's dynamic-stake model | Rules 7.0, 7.1 | **Conjectured**; implementation [Gap] (PR #14 must-fixes) |
| (f) KES realises $\mathcal{F}_{\text{KES}}$ | Proposition 3 / 4 | **Conjectured** (hash KES) / standard (ML-DSA KES) |

The remaining work, item by item:

1. **(d) Grinding bound.** Show that the number of distinct $\eta_e$ values the adversary can
   induce is bounded as in Praos's Corollary 3. The iVRF's nonce outputs enter $\eta$ exactly as
   ECVRF outputs do in Praos, so we expect the same counting argument to work, but it must be redone
   with the iVRF's output definition and with the fact that the adversary's per-slot options are
   fixed by its commitment.
2. **(e) Key lifecycle.** Praos assumes long-lived VRF keys registered with the stake. Tesseract
   registers a fresh commitment per pool per epoch. The proof must show that the registration
   schedule (rule 7.1), the stake snapshot (rule 7.0) and the stability window together give the
   "commitment and threshold fixed before the beacon" condition of Lemma 2 on every chain an honest
   node might adopt, including across rollbacks of up to $k$ blocks. `docs/ouroboros-pq.md`
   section 7 lists this as open problem 2.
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
   which should give a version of Lemma 2 with error about $q\sqrt{q/2^{256}}$ in place of $q/2^{256}$.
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

All timings are from a shared cloud Xeon VM (4 vCPU, 2.1 to 2.3 GHz) and are noisy; treat
differences under about 20% as noise. There is no measurement on a real phone yet.

### 8.1 Headers [Measured]

Header sizes are deterministic (byte counts at mainnet parameters, `examples/bench.rs`).

| Configuration | Header bytes | Source |
|---|---|---|
| PQ-only, hash KES | 1,623 | bench on #33 branch |
| Hybrid, hash KES (+ Ed25519) | 1,687 | bench on #33 branch |
| PQ-only, ML-DSA-44 KES | 4,694 | bench on merged main |
| Hybrid, ML-DSA-44 KES | 4,758 | bench on merged main |
| Praos today (not PQ) | ~0.9 KB | `docs/ouroboros-pq.md` |
| Cardano CIPs PR #1341 draft (ML-DSA-44 KES leaf, opcert in header) | ~6 KB | **[Cited]**, the draft's own estimate |

Breakdown (PQ-only, hash KES): fixed fields, scheme id and flags 123 B, iVRF proof (value +
depth + 19-hash path) 642 B, KES signature 858 B. The top material (top WOTS+ signature and top
path, 694 B encoded) is registered once per period instead of riding in every header.

Cardano mainnet's `maxBlockHeaderSize` is 1,100 bytes; 5,000 bytes is the ceiling in the
constitution's guardrail MBHS-01. So a ~1.6 KB header needs a parameter change but not a guardrail
change. **[Gap]** Praos's security depends on $\Delta$, and $\Delta$ grows with header size. The
effect of ~1.6 KB headers on propagation over the real stake-pool network has not been measured.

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

`scripts/check_evidence.py` (PR #15) checks every row of the published benchmark tables against
the raw JSON in CI, so the numbers in the docs cannot drift from the measurements.

**[Cited]** Published measurements on an Apple M4 core put ML-DSA-44 verification at 0.04 ms, and
a Cortex-A72 (low-end phone class) about 19 times slower (arXiv 2505.02239). By that estimate, a
low-end phone validates a Tesseract header in a few milliseconds **[Estimate]**.

### 8.3 Simulation [Measured, weak evidence]

The network simulator (PR #13; 10 pools, 3,600 slots, 3-slot delay, $k = 20$) shows common prefix
holding with a 30% withholding adversary, which takes 28.1% of the chain. **This is not evidence
of security.** Independent review (VERIFY-2) found that the simulated withholding adversary never
breaks common prefix even at 80% stake, so that mode is too weak to test the bound; it is a smoke
test of the chain-selection code only. PR #20 added the two stronger adversary modes VERIFY-2
asked for, at 30% stake: equivocation, which leaves the adversary 7.1% of the honest chain with
common prefix holding, and nonce grinding, under which the adversary took 25.6% of the chain
after dropping 11 blocks — at or below its stake share in both modes, with no amplification.
A private-chain adversary that releases at the optimal moment is still not modelled.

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

**AI adversaries are inside the model [Proven, by definition].** A machine-learning system that
searches for attack strategies is a particular PPT (or QPT) algorithm. If Conjecture 9 holds, it
holds against that algorithm too. No known learning method gives a speed-up against hash
functions or lattice problems, and we make no claim of "AI resistance" beyond that.

**Where AI does matter [not a cryptographic claim].** AI makes attackers cheaper and faster at
finding the gaps *between* the model and the deployed system:

| Risk | Status in Tesseract |
|---|---|
| Implementation bugs found by automated audit and fuzzing | Small, spec-first code, one written rule per check, a test per rejection path. Fuzzing and an external audit are not done yet. |
| Side channels on PQ signing, especially on phones | ML-DSA signing is constant time per attempt in the crate used; not reviewed end to end. FN-DSA excluded as default partly for this reason. |
| Learned strategies that push parameters to the edge of the assumptions | Keep margins on $\Delta$ and the stake condition; a stronger simulated adversary is planned. |
| Targeted DoS on predicted leaders | Private leader election (Lemma 2, note on honest pools). |
| Social engineering of key holders | Out of scope for consensus. |

## 10. Known gaps

| Gap | Where tracked | Affects |
|---|---|---|
| Praos-with-iVRF proof (Conjecture 9) | Section 6.3; SPEC §12 | The main security claim |
| QROM and quantum composition | Section 7 | Security against quantum adversaries, formally |
| Hash KES proof and audit; `last_signed` persistence | Proposition 3; SPEC §12; VERIFY-1 | Forward security; one-time key reuse |
| Stake snapshot bug for post-genesis pools; small stability window in test params | PR #14, VERIFY-2 | Rule 7.0 / 7.1 in code |
| Registrations not carried as transactions in blocks | SPEC §12 | Rule 7.1 across rollbacks |
| Operational certificates take effect immediately | SPEC §7a | Agreement on the current certificate across rollbacks |
| Simulator adversaries still weak (no private-chain release-timing attack) | PR #13, PR #20, VERIFY-2 | Empirical evidence only |
| $\Delta$ under ~1.6 KB headers not measured | Section 8.1 | Praos's honest-stake condition |
| Vote certificates not implemented | PR #15 | Peras and GRANDPA finality |
| No phone measurement | `docs/signature-choice.md` | Light-client claims |
| Anti-grinding (Phalanx) uses class-group VDFs, which a quantum computer can shortcut | `docs/threat-model.md` Q5 | Grinding cost if Phalanx is adopted |

## 11. Midnight

Midnight is a Substrate partner chain with AURA (round-robin authorship, sr25519) and GRANDPA
(finality votes, Ed25519). AURA's schedule is public, so it needs no VRF: replacing sr25519 with
ML-DSA-44 or the hash KES is the main block-production change, and Tesseract's iVRF would add
optional private leader selection. GRANDPA finality is the harder part, with the same
certificate-size problem as Peras; the ALBA route of section 4.9 applies. None of this is
implemented. Midnight's ledger proof system is also curve-based and needs its own plan.

## 12. Roadmap to a proven protocol

In order:

1. Land PR #14's two remaining VERIFY-2 must-fixes (a post-genesis pool entering the current
   and next epochs' stake snapshots; the small test parameters' stability window sitting below
   the simulator's $k$), then re-verify and close issue #6. PRs #10, #11, #13 and #16 from the
   original review list have merged.
2. Write the full proof of Conjecture 9 (section 6.3, items 1 to 3), first as a game-based proof in
   the classical ROM.
3. Replace or prove the hash KES (item 4), and persist `last_signed`.
4. Lift Lemma 2 to the QROM (section 7) and settle quantum composition.
5. Get outside review: submit the proof to cryptographers who work on Ouroboros, and to a venue.
   Until then, every "Proven" in this paper means "proved here, not yet peer reviewed".
6. Measure $\Delta$ with realistic header sizes, run the benchmarks on phones, and implement the
   ALBA vote certificate.

## 13. Claim register

| # | Claim | Label |
|---|---|---|
| 1 | Shor breaks every elliptic-curve component of Praos | Cited |
| 2 | iVRF openings are unique (adversarial keys) | Cited (2022/993 Thm 5.1); Proven for Tesseract's encoding |
| 3 | Adversarial leader events are fresh coins given commitment and stake fixed before the nonce | Proven (classical ROM) |
| 4 | Honest leaders stay private until they publish | Proven (ROM); Cited (standard model) |
| 5 | Hash KES is forward secure | Conjectured |
| 6 | ML-DSA KES is forward secure | Cited components, standard composition |
| 7 | Hybrid AND is unforgeable if either scheme is | Proven |
| 8 | No cross-era signature reuse or downgrade | Proven |
| 9 | The checkpoint pins pre-cutover history | Proven (given the right checkpoint value) |
| 10 | Praos's persistence and liveness theorem | Cited |
| 11 | Tesseract inherits Praos's guarantees | **Conjectured (the open proof)** |
| 12 | Same against quantum adversaries | Conjectured |
| 13 | Header sizes 1,623 B / 1,687 B (hash KES, top material hoisted) | Measured |
| 14 | Timings in section 8.2 | Measured (noisy VM) |
| 15 | ALBA certificates of about 110 to 230 kB | Estimate |
| 16 | Simulator: common prefix holds under withholding, equivocation and nonce-grinding adversaries at 30% stake, with no amplification above stake share | Measured, but the simulator is still too weak to count as evidence of security |
| 17 | Hardware choice does not affect security | Proven (by definition of the model) |
| 18 | AI-driven attackers are covered by the model; AI's real impact is on implementations | Proven (by definition) / not a cryptographic claim |

## References

- Babbush, Zalcman, Gidney, Broughton, Khattar, Neven, Bergamaschi, Drake, Boneh. *Securing
  Elliptic Curve Cryptocurrencies against Quantum Vulnerabilities: Resource Estimates and
  Mitigations.* arXiv:2603.28846, 2026.
- Ambainis, Hamburg, Unruh. *Quantum Security Proofs Using Semi-classical Oracles.* Crypto 2019.
- Bellare, Yee. *Forward-Security in Private-Key Cryptography.* CT-RSA 2003.
- Bindel, Herath, McKague, Stebila. *Transitioning to a Quantum-Resistant Public Key
  Infrastructure.* PQCrypto 2017.
- Brassard, Høyer, Tapp. *Quantum Cryptanalysis of Hash and Claw-Free Functions.* LATIN 1998.
- Buchmann, Dahmen, Hülsing. *XMSS: A Practical Forward Secure Signature Scheme Based on Minimal
  Security Assumptions.* PQCrypto 2011.
- Chaidos, Kiayias, Reyzin, Zinovyev. *Approximate Lower Bound Arguments.* Eurocrypt 2024; ePrint
  2023/1655.
- David, Gaži, Kiayias, Russell. *Ouroboros Praos: An Adaptively-Secure, Semi-synchronous
  Proof-of-Stake Blockchain.* Eurocrypt 2018; ePrint 2017/573.
- Esgin, Ersoy, Kuchta, Loss, Sakzad, Steinfeld, Yang, Zhao. *A New Look at Blockchain Leader
  Election: Simple, Efficient, Sustainable and Post-Quantum.* AsiaCCS 2023; ePrint 2022/993.
- Kiltz, Lyubashevsky, Schaffner. *A Concrete Treatment of Fiat-Shamir Signatures in the Quantum
  Random-Oracle Model.* Eurocrypt 2018.
- Hülsing. *W-OTS+: Shorter Signatures for Hash-Based Signature Schemes.* AFRICACRYPT 2013.
- Hülsing, Kudinov. *Recovering the Tight Security Proof of SPHINCS+.* Asiacrypt 2022.
- NIST FIPS 204 (ML-DSA), FIPS 205 (SLH-DSA), SP 800-208 (stateful hash-based signatures).
- Unruh. *Universally Composable Quantum Multi-Party Computation.* Eurocrypt 2010.
- Unruh. *Revocable Quantum Timed-Release Encryption.* Journal of the ACM, 2015 (one-way to hiding
  lemma).
- Zhandry. *A Note on the Quantum Collision and Set Equality Problems.* Quantum Information and
  Computation, 2015.
- Repository documents: `docs/SPEC.md`, `docs/threat-model.md`, `docs/ouroboros-pq.md`,
  `docs/signature-choice.md`, `docs/HARDWARE.md`, `docs/vote-aggregation.md` (PR #15); independent
  reviews VERIFY-1 and VERIFY-2 on issue #6.
