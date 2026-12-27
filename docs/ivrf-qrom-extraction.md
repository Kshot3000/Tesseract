# Arbitrary roots in the independent-nonce game

**Conjectured — proof submitted for review.**
For independent review. This is a single classical cut, single fresh
nonce statement. It does not model a selected beacon or prove Praos.
Read the [slice switch](ivrf-proof-supplement.md) first.

**Gap — application to the adaptive game.** [Review item 9](https://github.com/Kshot3000/Tesseract/pull/392#issuecomment-7750994814)
remains open. A model of the remaining test does not establish equality
of the full acceptance effects. Specify the retained record for
selection, rejection, the test and the monitor, including dummy
records. Show that each omitted dependency is redundant. Supply the
actual call inventory, raw-call accounting, per-slot bounds and
transport to the same interrupted experiments before using the claim.

## Game and conclusion

Use N = 2^256. Model the tagged hash as an ideal XOR random oracle on
a finite injectively encoded domain. The leaf and ordered binary node
inputs form one subdomain T with disjoint unambiguous parses. Leader
inputs are disjoint from T and encode (root,value,eta,index) injectively.
Use canonical fixed depth d and in-range indices with deterministic path
directions as in src/ivrf.rs and src/merkle.rs. The nonce is uniform,
independent of all prior state and oracle tables. No oracle-dependent
initial advice outside the query budget. Arbitrary coherent queries,
classical cut, classical openings, ordinary deterministic verification.

At the cut fix a classical list of at most P distinct (root,index)
addresses and their thresholds in [0,N]. Roots are arbitrary, even
unopenable. Include every allowed address, not just later winners.
At most W opening attempts follow, including repeats. Count all oracle
work by all parties. Let q be the early full-oracle budget, Q the
whole-game T-query budget after separation, and R its post-cut portion,
including verification. Use fixed upper bounds, padding if needed.
A mixed query can compute T into scratch at its T input or a dummy T
input, conditionally XOR the result, then uncompute, using two T calls.
Other domains can be sampled independently as private auxiliary tables.
Implement classical path verification with explicit classical T calls
and retain their inputs and answers. Include these calls in Q and R.

There is a coupling of the real reported wins with coins independent
conditional on the public cut, each of bias threshold/N, in which any
win without its coin occurs with probability at most

    min(1, 2q/sqrt(N)
           + 8 P(d+1) R sqrt(2/N)
           + W(d+1) [40 exp(2) (Q+2)^3 + 2] / N).

The probability is averaged over cuts. No independence of reported wins,
no public extractor, no practical security level and no tightness claim.

## Cited inputs

Don, Fehr, Majenz and Schaffner, [Online-Extractability in the Quantum
Random-Oracle Model](https://arxiv.org/pdf/2103.03085), Def. 4.1,
Thm. 4.3, Prop. 4.5 (single pair), Remark 4.6. Use their simulator S
on T only with f(x,y)=y. Both multiplicities are one. Without extraction
the RO interface is exact. Swapping independent adjacent extraction and
RO calls costs at most 8 sqrt(2/N) in trace distance. Extraction E(t)
measures the first stored input with digest t or returns empty. All
such measurements are diagonal in the same compressed database basis.
With no prior extraction, for an algorithm producing a target t and
input x with a recorded classical RO call on x, the probability that
its answer equals t yet subsequent E(t) differs from x is at most
[40 exp(2)(Q+2)^3 + 2]/N. The remark allows the recorded call within
the run. We use the single-pair result separately, avoiding any vector
convention. Related prior work on Merkle extraction is Islam Faisal,
[Interactive Oracle Arguments in the QROM](https://eprint.iacr.org/2023/421.pdf),
section on online extraction of Merkle trees. The following accounting
uses the DFMS statements directly.

## Proof

1. **Switch.** Replace the entire leader slice at eta after the cut
   by independent G as in the supplement, at cost 2q/sqrt(N) for the
   classical observable law. Keep the T oracle unchanged. Real and
   switched cuts have identical marginal. Simulate T in the switched
   game by S. The independent auxiliary tables, including G, can be
   fixed for the extraction analysis and averaged afterwards. Keep G
   random for the coin argument.

2. **Extract at the end first.** After all outcomes have been recorded,
   for each allowed address query E(root). At internal levels require a
   node input and follow the indexed child digest, repeating until the
   leaf level where a leaf input yields its value. On missing or wrong
   type return bottom. Use exactly d+1 calls per address by ignoring
   dummy results. This also covers d=0. Keep the list private. These
   terminal measurements do not alter the earlier marginal.

   For each attempt and level use the verifier's recorded input x and
   returned digest t. For absent records use a fixed dummy pair and
   charge only actual records (or pad verification with classical calls).
   Consider a separate experiment with just E(t) after the entire run.
   Prop. 4.5 and Remark 4.6 apply before any extraction. These separate
   error probabilities also hold for reading the same entries from a
   single terminal database sample. Indeed conditioned on the classical
   verification transcript, all E measurements and any adaptive sequence
   of them are equivalent in outcome to sampling the database basis once
   and answering deterministically. This is only a terminal distribution
   argument. It does not expose a query history during the game.

   Union bound over W(d+1) records. Outside that error, each verified
   root lookup gives exactly the verifier's top input. Parsing it and
   following the correct child yields the next verified digest. Induct
   down the fixed path to recover the submitted leaf value. Repeated
   digests cause no exception because the same lookup must agree with
   every recorded input on the good event. Thus every accepted opening
   matches the terminal list, even for an adversarially constructed root.

3. **Move the whole extraction computation to the cut.** Its only
   external input is a classical copy of the cut. Give it separate
   workspace, separate query registers and private outcomes. Neither
   the continuation nor verification reads those outcomes. Preserve
   order within each computation. Move the first extraction left past
   each post-cut T call, then the second, and so on. Local operations on
   disjoint registers commute. Each crossing uses Thm. 4.3(2.c) because
   the two queries do not consume one another's results. The next
   extraction can depend on the preceding extraction, which it never
   crosses. This costs at most P(d+1)R swaps. Pad unused address slots
   with ignored lookups. Trace distance bounds the change in any joint
   event involving the extracted list and reported wins.

4. **Assign coins.** In the moved experiment the extracted list is
   independent of G given the cut and eta. Threshold G at the extracted
   leader addresses and use fresh independent coins for bottom. Distinct
   (root,index) ensures distinct cells. This is an exact product law
   conditional on the cut, regardless of how the later algorithm queries
   G. Evaluate the same coin rule in the terminal experiment, where it
   need not have product law. There a win without its coin implies a
   mismatched opening, bounded in step 2. The final
   coupling uses only one swap charge, as follows.

   Start with the terminal joint law of cut, wins and coins. Its wins
   are exactly switched wins. Its (cut,coins) marginal is within the
   step 3 distance of the moved product-coin marginal, since G and dummy
   randomness can be retained in the comparison. Couple terminal coins
   maximally to moved coins given the same cut. Separately couple terminal
   wins maximally to real wins given the same cut. Attach both kernels
   to the terminal joint sample, each reading only its own coordinate
   and the cut. All cut marginals agree, so the two mean mismatch
   probabilities are the corresponding joint total variation distances.
   Outside those mismatches and the step 2 error, real wins are dominated
   by the moved coins. Union bounding gives the displayed expression.

## Gap · protocol boundary

One can group repeated addresses into a single common uniform word with
multiple threshold tests, using independent words only between groups.
That does not yield independent coins for separate pools sharing a root.
The theorem requires a pre-exposure address set and a genuinely fresh
nonce. It does not justify reusing this budget after adaptive beacon
selection, changing a registry across branches, or conditioning on a
rare transcript. It is not a standard-model claim for the concrete hash.
Independent review should check the cut copy, terminal measurement
argument, mixed-query accounting and joint coupling before promotion.

## Conjectured — proof submitted for review · finite independent candidate menu

Suppose instead a menu of at most r nonce values is drawn at the cut
from randomness independent of all oracle tables and early state,
with each position uniform (dependence between positions is allowed).
Use the same cut addresses for every candidate. Give the adversary the
entire menu, allow adaptive evaluation and selection, and count W and R
across the whole experiment. Include the menu in the shared classical
conditioning data. The domination statement holds simultaneously for
all distinct (nonce,root,index) triples with the first term replaced by

    min(1, 2q sqrt(min(1,r/N))).

Indeed the mean squared weight of each all-original early query on the
union of menu slices is at most min(1,r/N) by the union bound for each
basis input. Replace that union once by independent cells. For every
fixed menu the patched early oracle in the real comparison is still
uniform. The T extractor is indexed only by (root,index), so it is
reused across the menu. Distinct nonce values give disjoint cells,
duplicates share cells. The two marginal couplings work given cut and
menu, with costs averaged over both. No postselection on the winner.

For any upward-closed bad schedule predicate per candidate fixed by
cut and menu, if its ideal product probability is at most p for each,
the probability of selecting a reported schedule satisfying it is at
most min(1, r p + the simultaneous domination error). On successful
coupling some ideal row must satisfy its predicate, so a union bound
suffices even for a selection algorithm with full lookahead. A predicate
rewarding omitted wins need not be upward-closed. No such transfer is
asserted there.

**Gap.** The branch-support bound in [the chain note](ivrf-chain-obligations.md)
does not give an independent menu. An accumulator generated using the
same oracle and adaptively selected histories cannot simply be inserted
into this corollary. Even a singleton of marginally uniform nonces can
depend on the early table. The independence premise is substantive.
