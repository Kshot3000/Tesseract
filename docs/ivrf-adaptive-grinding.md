# Adaptive beacon selection without an independent candidate menu

**Conjectured — proof submitted for review.**
Base ec9ac3f. Uses the [DFMS extraction conventions](ivrf-qrom-extraction.md)
and [branch count](ivrf-chain-obligations.md). The following is a direct
query argument. No Praos reset count is assumed.

## 1. What the adversary can choose

Fix a finite padded circuit for all participants including chain selection
and verification. Initial advice is oracle independent. Work in the tagged
ideal QROM, with independent leader table F and other domains. Split
mixed queries by reversible routing as in the extraction note. Count
every actual interface call including routing, verification and setup.
Classical records can be purified with immutable copies. At a specified
cut freeze up to P distinct (root,index) addresses, their thresholds and
a test. They can depend on the entire early computation. The test for
each possible nonce is an upward-closed family of reported win vectors,
specified at the cut without subsequent oracle access by the test itself.
**Gap — admissibility interface.** Fix the description class in advance.
Every experiment must compute a budgeted total admission flag. A
rejected or malformed cut loses, including in interrupted experiments.
Never condition on admission. The following guarantee is a uniform
hypothesis on admitted descriptions, not a run-time probability test.

For every allowed cut and nonce its probability under independent coins
at the cut biases is <= p. Use actual accepting fractions of uniform
words if the implementation differs from an ideal real-valued threshold.

Allow arbitrary forks, withholding, private schedules and adaptive oracle
access. Output one selected nonce y with a valid history and at most W
opening attempts at the fixed addresses for that nonce. Invalid outputs
lose. Count q leader queries before the cut and r after it. For any
attempt budget and height d use the extraction charge

    D = 8 P(d+1) R sqrt(2/N)
        + W(d+1) [40 exp(2) (Q+2)^3 + 2] / N,

where Q,R count tree calls overall and after the cut and N = 2^256.
Extra verification on other branches counts in query budgets. For
duplicate addresses use shared uniform words and calculate p in that
law. Per-pool independent biases are then generally wrong.

**Conjectured — proof submitted for review.** In the experiment with private tree extraction at the cut,
define g_j for each early leader call j as follows. Measure just its
nonce coordinate z before the call, keep a private copy, and resume
the same circuit including that call. Count success if the final valid
selected nonce equals z. Use this exact event throughout section 3.
The checked witness must certify that same selected history and nonce
in both switch experiments. An enlargement requires a separate proof.
Replace row z of the leader table by a fresh independent row either
immediately before or immediately after that call, permanently. Take
g_j to be the larger of these two probabilities. All other rows stay
unchanged. Include any checked witness from section 3 in the circuit. This is an interrupted-query probability,
not the chance of guessing a value from the unmodified final transcript.
Then

    Pr[valid selected reported vector passes]
      <= min(1, D + ((1+2r) sqrt(p) + 2 sum_{j=1..q} sqrt(g_j))^2).

In particular if g_j <= g, the last sum is at most q sqrt(g).
The bound is allowed to be vacuous. The selection need not be uniform
and the number of histories need not be small.

## 2. Proof

**Conjectured — proof submitted for review.** In terminal tree extraction, except for the collision term
of D, all accepted attempts match the extracted values. For a bottom
entry use a fixed dummy value at the same root and index. Test the full
eligibility vector computed from F on the resulting list, even for
unopened entries. Its event contains the reported event on a match by
monotonicity. Move extraction to the cut for that event only, paying the
swap term of D. Keep the valid-history flag and selected y in the event.
This transport is valid with F fixed as auxiliary data. No extraction
outcome is fed to the protocol. No need to assume the cut list independent
of F.

Purify this moved circuit. Write A^F for its final state and B_y(F) for
the diagonal projection checking valid selection of y and passage of
the full test using the frozen list and row F_y. Retain any classical
randomness needed for the check. Validity has already been computed
inside the circuit. The remaining test only reads frozen data and F_y.
The square root of the probability is the norm of the direct sum over
y of B_y(F) A^F, with squared norms averaged over random tables. Use
this same norm for all terms below.

For each y draw an independent replacement row and call the changed
table F'. Expand A^F around A^F' by telescoping with F' in the prefix
and F in the suffix. F' depends on y, but **its law is identical for
each y** and the original F_y is independent of that prefix. The base
term B_y(F) A^F' has squared norm at most p after summing: condition
on the replacement computation's classical records, average the test
over the unused original row, then sum the selection probabilities.
The sum is at most one by identical table law and single output.

For a changed call the difference of the two XOR unitaries is supported
on input row y and has norm at most two. Insert the row projector there.
For a post-cut call discard the final selection and validity requirements
but retain the full test on the frozen records. This test commutes back
through the suffix and the changed call because those records are
immutable classical copies. Bound the squared difference by four times
the squared projected prefix norm restricted to passing records. Average
over F_y, still independent of the prefix, obtaining a factor p. Summing
over y costs at most one in projected prefix mass by identical prefix law
and orthogonal query rows. Thus each such term has norm <= 2 sqrt(p).

For a pre-cut call discard the test but retain valid selection of y.
Split the changed call into its two unitary terms. One has F' through
the call and F afterwards, the other has F' strictly before and F from
that call onward. Here the oracle changes on the measured row, so
**ordinary interrupted execution alone does not bound both terms**.
This is why the theorem specifies both switch times. Indeed for fixed y the pair (F',F) has exactly
this joint law on branch z=y. Summing the squared projected branch
norms is the probability of the corresponding measured experiment.
Each of the two terms therefore costs <= sqrt(g_j). Triangle inequality
and squaring prove the result. No union bound over quantum query logs
or conditioning on successful selection occurs.

## 3. Turning the early term into a chain obligation

**Conjectured — proof submitted for review.** For an epoch e >= 2 require a checked witness for the
selected transition. It gives the nonce/epoch input (prior nonce,
final accumulator), and at most L ordered folds. Each fold supplies
the nonce/acc input (previous accumulator, contribution) and the
ivrf/nonce input (root,value,prior nonce,index) producing that
contribution. Check the complete path from zero with explicit classical
queries. For the current eta2 use both contributing windows and the
actual per-window nonce in each ivrf input. Count all calls. This
witness can be recorded by the game from the adopted history. It need
not be sent on the wire.

In each early measured experiment simulate these three disjoint hash
domains jointly by a second, independent DFMS simulator. Its extraction
is separate from the tree extractor. Let Qb count its RO calls overall
and Rb an upper bound after measuring z. Set b = 1+2L and

    Db = 8 b Rb sqrt(2/N) + b [40 exp(2) (Qb+2)^3 + 2] / N.

Immediately after measuring z, privately recover a list by querying
E(z) for the epoch input, then E(acc) for each preceding fold and
E(contribution) for that fold's ivrf input. Follow the previous
accumulator even if it is zero, up to L steps. Ignore extra entries,
pad malformed paths and never need the eventual length in advance.
Do not feed back the list. Use the same before/after leader-row switch
as in section 2. Let a_j be the maximum over both switches of the
probability that a valid selected history has its entire checked
transition represented by the corresponding prefix of this early list,
in reverse order, including the epoch input. Then g_j <= Db + a_j.

Proof: terminal extraction matches all b or fewer recorded calls by the
single-pair DFMS bound and union bound. On selection of z, induction
from the epoch digest down the recorded folds gives exactly that list
prefix, even for zero folds. Move the padded extraction to the measured
point by the independent-interface swap argument. The leader-row switch
uses only z and independent randomness. The separate tree simulation is
local computation relative to this second interface. Both the selected
history and the early list are retained in the comparison. This proves
the inequality. The witness requirement is essential: accepting an
unverified arbitrary nonce would defeat the reduction.

**Conjectured — proof submitted for review.** Suppose except with probability u
in each early-list experiment the selected transition must contain a
designated honest contribution whose value is unpredictable at list
time. Precisely, for every classical guess based on the list-time view
(including private extraction), the joint probability of the required
event and guessing the designated value is <= h. The designation must
be defined even under adaptive scheduling, or union over all possible
designations. Each of the at most L recovered value fields is one guess,
so a_j <= u + L h. For an independent uniform future value with no
selection bias h=1/N. A precomputed Merkle leaf is **not** such a value
by assertion. This separates a chain inclusion obligation from an
early prediction obligation.

**Gap.** No bound below one on u or useful h is established for live
Tesseract. A possible empty window has a computable transition. An
adversary can precompute the empty candidate and conditionally try roots
against it. Feasibility of that history must be priced, not assumed
certain or impossible. Epochs 0 and 1 need a separate setup game.
The path count bounds support, the query inequality bounds adaptive
selection, and neither supplies an honest contribution theorem.

## 4. Numerical price at the two repository presets

**Gap. The bound is vacuous for live consensus.** There is no established
upper bound below one for the missing-contributor term u or the real
exceptional-trace term beta. Neither preset specifies query budgets.
The table assumes an independent master. Its hidden-leaf charge does
not cover the shared-seed setup used by the forger.
Even granting an ideal monitor, the conjectured expression can saturate
before any schedule probability is added. The following is sensitivity
analysis of a submitted formula, not measured security or a stake limit.

**Cited · repository inputs.** src/params.rs sets f=1/20 in both cases.
For a normal single-window transition use the following values. K is the
rollback limit, not a bound on oracle work. At the contaminated eta2
boundary these single-window inputs do not apply.

| Preset | slots s | cutoff L | depth d | K | stability slots |
|---|---:|---:|---:|---:|---:|
| small | 2,400 | 1,600 | 12 | 20 | 1,200 |
| cardano_mainnet_like | 432,000 | 288,000 | 19 | 2,160 | 129,600 |

**Conjectured — proof submitted for review.** Price the monitored case
of [composition §5](ivrf-composition.md) for a single selected history.
For illustration use ten pools, all indices, one attempt per address,
P=W=10s, B=10L possible protected positions and b=1+2L. Set each of
q,r,Q,R,Qb,Rb,J to the same upper budget m. These are independent
caps for the corresponding counters, not a claim that each counter
equals m on one trace. Count all participants, verifier work and all
prior epochs. More forks, attempts, pools or setup can require larger
caps. Assume beta=0 solely to expose the best-case price. Use N=2^256.

    C(m) = [40 exp(2) (m+2)^3 + 2]/N
    D    = 8 P(d+1) m sqrt(2/N) + W(d+1) C(m)
    Db   = 8 b m sqrt(2/N) + b C(m)
    H    = L/N + 2m sqrt(3/N)
    G    = min(1, Db + B H)
    F    = D + 4m² G
    A(p) = D + [(1+2m) sqrt(p) + 2m sqrt(G)]²

**Proven arithmetic.** F is the unclipped floor at p=0. If F >= 1
there is no nonnegative p giving a nontrivial result. Otherwise
A(p) < 1 exactly when p < [(sqrt(1-D)-2m sqrt(G))/(1+2m)]², by taking
the nonnegative square root. Values below are rounded evaluations
before clipping. A dash means the admissible range is empty.

| Preset | m | F | strict upper limit on p | A(2^-80) |
|---|---:|---:|---:|---:|
| small | 2^32 | 0.00008535 | 1.330e-20 | 0.0002907 |
| small | 2^36 | 0.3496 | 8.845e-24 | 0.5130 |
| small | 2^40 | 1432 | — | 1587 |
| cardano_mainnet_like | 2^32 | 0.01536 | 1.040e-20 | 0.01736 |
| cardano_mainnet_like | 2^36 | 62.92 | — | 64.92 |
| cardano_mainnet_like | 2^40 | 257710 | — | 259740 |

The example p=2^-80 is a hypothetical rare-event cap. For scale,
under distinct independent addresses with individual bias at most
1/20, winning all 19 preselected addresses has probability at most
(1/20)^19 < 2^-80. That predicate is not a chain failure reduction.
A single event of probability 1/20 already saturates every row.
At the larger preset even the 2^32 example adds to more than one
over 58 identical games by the proposed union bound. A nonzero beta
only worsens it. The B H charge multiplied by 4m² is the dominant
floor in these examples. A protocol change or a tighter reduction must
address that amplification before these expressions can support a
security claim.
