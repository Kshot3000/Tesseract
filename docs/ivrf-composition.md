# What composes, and what must change

**Conjectured — proof submitted for review.** Base ec9ac3f.
This composes a schedule failure game. It is neither UC emulation nor
a proof of persistence for the running chain. Read the [adaptive
selection proof](ivrf-adaptive-grinding.md) for D, Db, q, r, P, L, N,
and the two interrupted experiments. All charges may be clipped at one.

## 1. QROM and hidden honest leaves

**Conjectured — proof submitted for review.** The [independent-nonce theorem](ivrf-qrom-extraction.md)
covers arbitrary roots and one-sided domination at distinct addresses.
For chain nonces use the adaptive proof instead. Here is a sufficient
early secrecy lemma for its section 3. It does not require treating a
public Merkle root as independent of its leaves.

Fix one honest pool, contributing epoch a and index i in advance.
**Gap — setup boundary.** The following independent-master experiment
excludes the shared seed in Forger::new. No numerical charge derived
here transfers to that setup without accounting for joint derivation
and its accessible oracle inputs.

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

**Conjectured — proof submitted for review.** Fix a universe of B possible honest contributing positions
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
For registrations require authenticated block inclusion at the actual
slot in chain order. Direct caller-supplied dates are outside the lemma.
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

**Conjectured — proof submitted for review.** With immutable cut records, the per-epoch theorem permits
the next cut to depend on all earlier public outcomes. Fresh addresses
within that cut suffice for its product-row test. Across epochs no
claim of independence is needed for the union in section 4. Replayed
nonces or known future rows are charged by early prediction, not silently
declared fresh. The ideal array equivalence in the chain note applies
only under identical leakage and availability, with the full input
(including candidate nonce) retained in the table and exposure model.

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

**Conjectured — proof submitted for review.** Fix E target games before execution, e.g. one per target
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

## 5. Stronger version with an instrumented witness filter

**Conjectured — proof submitted for review.** The interrupted-experiment term u can be removed if the
following monitor is available. Before execution fix a finite universe
of honest positions and an immutable classical audit log. For each
position record any disqualifying exposure, evaluation, corruption or
nonstandard use through the cut. Define these by operations and access
requests, not tests of the hidden value. Include all private computation
by the modeled honest parties. A position qualifies only when it meets
the entire prefix lemma through the cut and belongs to the honest
pool's actual generated tree. Require a matching recorded honest
contribution from that position in the checked transition, including
the actual secret value and its nonce input. Verify this correspondence
after selection using a research monitor's private state. Never supply
that state to the adversary. Count all monitor calls. A mere pool label
or syntactically valid path is insufficient. Use authenticated attribution
or an explicit equality check to the honest record.

Make this a necessary condition of the valid-selection flag in section
2 of the adaptive proof. It is computed inside the circuit, independently
of both private extractors. In every interrupted experiment, any counted
selection now has a protected contributor by construction: the measured
call precedes the cut, the operational log cannot be rewritten, and
matching the honest record is checked on that very run. On a match of
the reverse list at least one eligible position reached list time before
its disqualifying operation. The per-position stopped-prefix argument
therefore applies even if the continuation changes which contributor
is selected. Hence use

    G_e = min(1, Db_e + B_e H_e)

and charge real target failures for which no qualifying witness exists
to beta. There is no conditioning on the filter passing, no assumption
of a helpful scheduler in a switched experiment, and no extra factor
for the probability of acceptance. The filter is a proof device, not
an instruction to disclose secrets or reject blocks in the ledger.

**Proven · deterministic sufficient inclusion test.** On a selected
branch let m count actual pre-cutoff contributions in the relevant
window. If m >= b+1 and at most b come from positions outside the
qualifying honest set, at least one qualifies, by subtraction. This
uses contributions on that branch, not total messages, a local tip
height or scheduled leaders. If separately proved real-execution tails
for m <= b and for more than b nonqualifying contributions are x and
y, their contribution to beta is at most x+y. A stronger protocol could
enforce this directly with an externally verifiable source of protected
entropy, with separate liveness obligations. The present ledger does
not verify the monitor's private predicate.

**Conjectured — proof submitted for review.** On a subset of cut addresses require
the game to supply and verify a genuine opening for every address after
selection regardless of whether it wins. Record its eligibility bit from
the oracle, not its publication bit. Include those openings in W and
all calls in the budgets. For these coordinates terminal matching gives
equality, not just domination. Consequently the test may be arbitrary
on these coordinates and need only be upward-closed on the other
reported wins. The terminal implication in the adaptive proof holds
coordinate by coordinate and the rest of that proof is unchanged.
This covers predicates combining too few honest eligible slots with
too many adversarial opportunities, provided the required honest
openings are available to the proof game. It does not count actual
delivery or convert eligibility to chain growth.

**Gap.** The stronger version moves the missing contribution estimate
to ordinary executions. It does not estimate x or y, prove any monitor
qualification frequency, or supply the deterministic consensus failure
inclusion. In particular, a pool that evaluates all its slots before
the cut cannot qualify by this lemma. For that case move the freeze
earlier, prove a secrecy hybrid covering that access pattern, or add a
separate source of entropy. No one of those changes is silently assumed.

## 6. Proven counterexample to universal pre-beacon timing

Consider a genesis-known eta1 and a pool with an eligible epoch-0
block at a slot permitted for epoch-2 registration. Assume no earlier
epoch-2 registration for that pool, a known prefix, and an execution
where that block is the final contributor before epoch 2 on the chosen
history. In particular epoch 1 can have no contributing blocks. Assume
the block and its payload are otherwise valid, and the pool can choose
its payload before signing. This is a schedule counterexample, not a
claim about its likelihood under any stake distribution.

**Proven — conditional continuation only.** On ec9ac3f the producer
can compute a possible final accumulator before choosing that payload.
Finality of the contribution is a retrospective assumption. The
producer need not know whether the empty continuation will occur. Its own contribution uses the epoch-0 root,
value, nonce and index, not the epoch-2 registration inside the body.
If outside cutoff it contributes nothing. With no further contributions
the conditional eta2 is computable. After the intended epoch-0 fix an empty
epoch-1 window makes this even simpler: the initial accumulator is zero.
The producer can evaluate multiple candidate epoch-2 roots against
this same eta2 and include just one. For n distinct fresh leader cells
at one target index, assume the stake and threshold are already fixed,
each cell has bias p, and all cells are mutually independent and
independent of the fixed history. Under these assumptions the
chance of at least one win is 1-(1-p)^n by multiplying the miss
probabilities. This calculation is for the fixed opportunity experiment,
not conditional on a later chain winning a fork race. The first-wins
map and the slot deadline are respected. No rollback is required.

Thus even perfect agreement on that registration does not imply that
its producer chose it before learning a possible beacon outcome.
A universal fresh-beacon premise requires a later unpredictable step
or an explicit exception for such histories. A probabilistic theorem
must pay for their adoption or limit their effect using a separate
grinding argument. Repairing #285, authentication and a deeper deadline
alone do not resolve the empty-window example.
