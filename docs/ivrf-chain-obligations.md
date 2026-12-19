# From fresh cells to branch histories

Research only at ec9ac3f. Read [the quantum game](ivrf-proof-supplement.md)
first. Each result below is deterministic unless explicitly qualified.

## §4.6(5) · Proven support bound

Fix a finite family of possible branch histories in one realization of
the oracle, with strictly increasing slots per chain. Partition by the
starting pair (current nonce, accumulator) into B classes. For class b
and each pre-cutoff slot i let D_bi contain every distinct nonce output
that a valid block there can supply across **all** histories in that
class. Write d_bi for its size. Include an empty choice even if infeasible.
Then the number of different next nonces is at most

    min(2^256, sum_b product_i (1 + d_bi)).

Indeed project a history to its class and one symbol per slot, using
empty for omission. SPEC §8 folds the same initial state and symbols
in the same order, hence equal projections imply equal results. Parent,
payload and release choices matter only through these symbols or future
state. No injectivity, independence or longest-chain assumption is used.
For the live genesis exception count both contributing windows for eta2,
or include the epoch-0 accumulator in B. For a skipped epoch with no
blocks the product is one per class.

**Proven refinement.** With common fixed registry and unique opened
values across the considered histories, d_bi is at most the number of
distinct eligible roots there (same nonce and index). Without uniqueness
it is bounded by the number of distinct (root,value) pairs, at most
2^512, and trivially by 2^256 outputs. For a finite trace with at most
A slots containing a possible contribution and at most M such pairs per
slot per class, B(1+M)^A suffices. One possible opened (root,value) pair
per such slot and prefix gives
at most B times 2^A even with arbitrarily many payload twins. Counting
only adversarial slots fails whenever an optional honest contribution
produces a different result. To propagate across epochs retain registry,
stake and other validity state, or union the alphabets across all such
states sharing the starting pair. Merging by nonce and keeping just one
representative ledger can discard options.

**Gap · from support to probability.** For a list fixed independently
of the tested oracle slice, if conditional on that list each test fails
with probability at most p, the indicator of any failure is at most
their sum, giving at most list size times p. This needs no independence
between tests. The realized support above need not satisfy the premise.
Selecting one winning cell after inspecting n independent Bernoulli(p)
cells gives a singleton with success 1-(1-p)^n (choose the first on total
failure). Need a pre-exposure cover or adaptive query reduction, tails
for its size under honest growth and adversarial scheduling, corruption
and work budgets, and iteration across correlated beacons. No Praos
resampling factor follows.

## §4.6(8) · Proven conditional snapshot lemma

For representable epoch boundaries, e >= 2, put S = start(e-1).
Ledger::stake_for takes genesis and entries dated strictly before S.
Equal such prefixes imply equal last assignments per pool by induction
on entries, hence equal checked totals and, for positive total and fixed
parameters, equal eligibility cutoffs. For e=0,1 only genesis counts.
This fixes stake across later forks **if** no caller can subsequently
insert an earlier entry. Sorted log order alone cannot prevent a caller
whose last timestamp is below S from appending another timestamp below S.
Current block bodies do not append stake. A ledger clock or authenticated
ordered transition is needed for dynamic stake.

For first-wins roots let D=S-window with no underflow. Assume before
any relevant beacon exposure all candidate chains extend one immutable
prefix through the deadline (no later extension may fill a slot <=D),
and share the same genesis. Require every registration to be carried
by an authenticated block and applied at that block's actual slot
in chain order. Exclude backdated direct ledger calls. Under these
hypotheses every admissible registration is
already determined by that prefix since later slots fail rule 7.1.
This includes absence. A sufficient local persistence condition for a
particular included block is depth >= k **descendants** at the cut,
nondecreasing tip height and rollback <= k at every switch. Removing
it costs depth+1 and its depth cannot fall while retained. This does
not establish initial agreement, or apply to unrestricted bootstrap.

**Proven countermodel to timing alone.** For k>=1 fork just before
a permissible registration slot, put different first roots in two
siblings, then leave slots empty through S. Both satisfy the deadline,
yet switching siblings costs one block. Slot distance alone cannot imply
the settlement sentence in SPEC §7.1. This is a possible schedule given
a capable equivocating producer, not a frequency estimate.

**Gap.** Need common prefix plus density at the deadline, log finality,
a stake-shift bound and online honest participation. Exposure must include
private candidate computation, not merely publication. In particular
the empty-contribution candidate is computable from the prior nonce
and zero accumulator before any contributor appears. Genesis eta1 is
deterministic from eta0. Neither case supplies independent sampling by
chronology alone. See #285 for the additional live exception.

## §4.6(9) · Proven conditional rotation reduction

Consider a finite horizon of E epochs in an ideal functionality with
one random table per persistent pool identity indexed by (epoch,slot,role,input),
where input includes the candidate nonce and all other varying inputs.
Compare allocating fresh independent tables per epoch. Assume identical
public registration transcripts or a perfect simulator for them, immutable
pre-exposure active sets and weights per epoch, distinct addresses across
all applicable identities and epochs, identical missed-registration
semantics, no other key-dependent observations, and identical corruption
interfaces (including access to future and past rows). Sample one array
indexed by identity and these four coordinates. Repeated requests
for the same tuple read the same cell. Include the input coordinate
in every corruption response and in each epoch hybrid. Both games read the same entries. Given
equal histories and shared environment coins the next request and response
agree, including adaptive requests, so induction gives identical histories.
If each successive epoch hybrid instead differs by at most a_j against
the full environment including continuation, telescoping gives at most
sum_j a_j. Marginal per-epoch tests alone do not suffice.

**Proven obstruction.** src/ivrf.rs hashes root, value, nonce and index,
without pool ID or explicit epoch. Duplicate roots with a shared opening
at one slot violate independent pool rows as in the supplement. Reuse
across epochs also aliases if nonce and index repeat. Even distinct
addresses cannot restore an honest pool with a missing or substituted
root. For an always-active ideal pool of positive win probability p,
forcing it inactive changes the probability of its eligibility to zero.

**Gap.** Need authenticated registration and inclusion or explicit
downtime accounting, collision/alias handling, a quantum hybrid for
master-derived trees and exposed paths, a corruption and erasure model
(master disclosure permits future derivation), and joint simulation of
beacon, registration and stake. The array proof does not implement a
long-lived Praos VRF or discharge Conjecture 9.
