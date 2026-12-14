# What composes, and what must change

**Proven · conditional finite-horizon statement.** Base ec9ac3f.
This composes a schedule failure game. It is neither UC emulation nor
a proof of persistence for the running chain. Read the [adaptive
selection proof](ivrf-adaptive-grinding.md) for D, Db, q, r, P, L, N,
and the two interrupted experiments. All charges may be clipped at one.

## 1. QROM and hidden honest leaves

**Proven.** The [independent-nonce theorem](ivrf-qrom-extraction.md)
covers arbitrary roots and one-sided domination at distinct addresses.
For chain nonces use the adaptive proof instead. Here is a sufficient
early secrecy lemma for its section 3. It does not require treating a
public Merkle root as independent of its leaves.

Fix one honest pool, contributing epoch a and index i in advance.
Consider a prefix ending when the private early accumulator list has
been computed, before the tree extraction at the later cut. The pool
has a uniform independent N-valued master M used only in the tagged
epoch-seed derivation in src/ivrf.rs. No master or target epoch seed
exposure, and no target value use other than constructing its leaf
and tree, through this prefix. Siblings, paths, public roots, other
epoch outputs and non-target openings may be visible. Honest internal
derivations have no timing, memory or query-log leakage. Use a fixed
finite universe of epochs and indices. Stop before forbidden exposure
or use, applying the lemma only to successful prefixes that reach the
list first. Count at most J remaining coherent hash calls after routing
and after bypassing the designated internal calls below. Include other
parties, setup, and any guessed secret checks. No other initial
information depends on the hidden coins.

For any list of at most L classical guesses at that point, the chance
that it contains the designated v is at most

    H = L/N + 2 J sqrt(3/N).

Proof. Sample M, all epoch seeds for this pool, all target-epoch values
and a target leaf digest independently uniformly. In a base random
table overwrite the following disjoint tagged cells:

* epoch-seed(M,e) with its sampled seed for each relevant e,
* value(S,a,k) with its sampled value for each k, S the sampled seed at a,
* leaf(V) with the sampled digest, V the sampled value at i.

Sequential lazy sampling gives the exact real distribution: each
address depends only on earlier tags, and cells within each group are
distinct. Coincidences with other parties are handled by the shared
overwritten oracle. Bypass these designated internal calls by reading
the sampled answers directly in both games. In the comparison game
all other calls see the unmodified table. The honest algorithm uses
only the sampled digest for the target leaf and other sampled values
for the remaining leaves. Thus the active comparison computation is
independent of M,S,V. Keep those coins outside its active registers.
Public tree computation need not be hidden. Each comparison query has
expected squared weight at most 3/N on the changed inputs by testing
the corresponding secret field for each tag. Telescope with comparison
prefix and overwritten suffix as in the slice proof. The mean norm
cost is at most 2 J sqrt(3/N). With the base table the list hits V
with probability at most L/N. Averaging the distinguishing test that
also knows V gives the claim.

The interrupted leader measurement acts on a different domain. The
private accumulator extractor acts on nonce/epoch, nonce/acc and
ivrf/nonce only. Both are allowed local channels relative to the three
changed tags. For this prefix the tree simulator has had no extraction
calls, so its externally visible marginal is exactly an ordinary oracle
(DFMS Thm. 4.3). Do not apply this argument to a list obtained after
tree extraction or to a leaked master. An early stop must be implementable
without reading hidden coins, e.g. stop at the first request to evaluate
the target value outside tree construction. If the implementation
precomputes all future outputs this sufficient condition needs revision.

**Proven.** Fix a universe of B possible honest contributing positions
(pool,epoch,index), independent of the coins, and union over it. In
each measured experiment with early list extraction let u upper-bound
the probability of a valid matching selection with no such contributor
still protected at the list point. A selected matching reverse path
containing a protected contributor includes that contributor's value
in its list. Dropping the later selection condition and applying the
prefix lemma separately gives

    g_j <= min(1, Db + u + B H).

This charges the list length once. No independence between contributors
or between the choice of contributor and the schedule is needed.
An erasure claim after the list is unnecessary for this prefix bound.

## 2. Rules 7.0 and 7.1

**Proven.** For e >= 2 let S=start(e-1), Dline=S-window when defined.
Use exact representable boundaries. The stake log with dates < S,
genesis included, fixes last assignments and totals. The first valid
root per pool through Dline fixes registration, including absence if
that slot range is closed. These are different deadlines. A sufficient
cut has common immutable prefixes for both inputs and forbids backfill.
With genesis-only stake the first condition is immediate. With dynamic
stake it requires a dated authenticated transition or externally frozen
log. See the [snapshot lemma](ivrf-chain-obligations.md) for the sibling
counterexample and rollback induction. Common tip height alone is
insufficient. A depth rule needs agreement on the same prefix first.

**Gap.** In live code a producer may know its own contributing schedule
before S. At a cut after S, the early secrecy premise needs at least
one protected contributor still ahead, or a separate proof for hidden
precomputed evaluations. At an earlier cut the dynamic stake prefix
may still change. Neither a slot window nor a late settlement certificate
alone supplies both conditions. At eta2 the extra epoch-0 folds on this
base also invalidate the stated single-window chronology. Use both
windows until repaired. Empty skipped windows need explicit treatment.

**Required proof interface.** Freeze the effective stake and root map
together before the protected entropy step. Reject backdating. Cover
all admissible recovery paths or exclude them explicitly from the
theorem. Prove a joint settlement and inclusion tail under the chosen
network and corruption schedule, including the interrupted experiments,
or specify an explicit checkpoint and participation assumption. Count
missing or substituted honest roots against available honest stake.
Any change to snapshot dates is a protocol decision, not made here.

## 3. Rotation

**Proven.** With immutable cut records, the per-epoch theorem permits
the next cut to depend on all earlier public outcomes. Fresh addresses
within that cut suffice for its product-row test. Across epochs no
claim of independence is needed for the union in section 4. Replayed
nonces or known future rows are charged by early prediction, not silently
declared fresh. The ideal array equivalence in the chain note applies
only under identical leakage and availability.

**Proven obstruction.** The same root and opening can be used by two
controlled identities at the same index. Equal positive nontrivial
bias p gives joint eligibility p rather than p², a distinguishing gap
p(1-p). The per-pool map does not prohibit this. A bogus root can also
eliminate an honest pool's effective participation. Finally, learning M
allows evaluation of all epoch seeds, so an ideal rotation oracle hiding
future rows after master exposure is distinguishable by recomputation
once an opening is published. Rotation alone gives no recovery from
that exposure.

**Required proof interface.** For independent per-identity rows bind
the pool identity to leader and nonce inputs or enforce globally unique
active roots with a rule preventing copy-based exclusion. Bind epoch
and network for explicit cross-context separation, or price address
reuse. Authenticate registration with replay scope and enforce inclusion
or account for absence. Model master compromise as exposing all derived
rows, or change key generation and recovery to match a stronger claim.
These alternatives require design review. No credential choice is made.

## 4. Finite-horizon composition

**Proven.** Fix E target games before execution, e.g. one per target
epoch and honest observer. Use a separate game per observation time
if needed, or a checked selector returning one failing history for that
epoch. Budget the selector, witness reconstruction, and all computation
from genesis in every game. Include early setup and earlier epochs in q.
Pad to fixed cuts or supply a bounded causal cut construction with the
same query accounting. The proof below assumes fixed circuit cuts.

Suppose deterministic trace reasoning gives the following inclusion:
every target failure either falls in an exceptional event of total
probability <= beta, or has a selected valid witness in some game e
whose reported vector passes its frozen upward test. This inclusion
must be proved for the desired property. For example, existence of
at least t distinct adversarial winning addresses on the selected row
is such a test. For independent biases p_i its ideal probability is
the sum of coefficients of degrees >= t in the product of
(1-p_i + p_i X), by expanding the independent Bernoulli generating
functions. Use a uniform upper bound p_e over allowed cut records.
An invalid cut must be mapped to a losing test in the game, not
postselected away. Bound exceptional real traces separately. If cut
restrictions are needed in interrupted experiments enforce them in
the circuit or charge their failure there too.

For each game set

    G_e = min(1, Db_e + u_e + B_e H_e)
    A_e = min(1, D_e + ((1+2r_e) sqrt(p_e) + 2q_e sqrt(G_e))^2).

Then

    Pr[target failure] <= min(1, beta + sum_e A_e).

Proof. For each fixed game use the prefix lemma and reverse path
extraction to bound each interrupted prediction. Apply the adaptive
row theorem to its selected witness. Union bound the trace inclusion.
All bounds are unconditional over full executions, so no step resets
the random oracle, assumes independence between epochs, or conditions
on rare successful histories. For genesis games without a protected
setup use a separate failure charge or the trivial bound one.

**Gap · why this does not prove Praos.** Common-prefix failure is not
itself an upward test of reported adversarial wins. Even with the same
adversarial wins, different honest delivery, availability and branch
choices can change it. A useful beta needs an actual honest-growth,
network, stake-shift, registration and fork argument linking failures
to schedules. A useful u needs mandatory hidden input or a tail for
absence, under the measured and switched executions, not only in
ordinary runs. A protocol requiring an authenticated independent
unpredictable contribution after a settled cut could replace that
premise if its availability, non-abort and distribution are proved.
Otherwise retain these terms as open. Do not use a target common-prefix
theorem to justify its own snapshot assumption without a first-failure
induction. No Praos percentage, hash-KES theorem or end-to-end quantum
composition follows from this inequality.
