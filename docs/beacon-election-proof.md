# From a locked recovery round to one election row

**Conjectured — proof submitted for review.** Applies to
[the recovery proposal](beacon-recovery.md), not ec9ac3f's ledger.
Companion to [PR #392's arbitrary-root argument](https://github.com/Kshot3000/Tesseract/blob/b1c03c00f4e2f776304f347518c4f953e5ee13d6/docs/ivrf-qrom-extraction.md).
Here the lock precedes release. A malicious party can still evaluate
the whole schedule once release starts. That does not give it another
nonce to choose.

## Game

Assume the proposal's static faults, one common election map and lock,
confidential authenticated fixed-shape delivery, and no abort or retry
option changing the decision. Use ideal private channels and independent
uniform honest samples. Let N=2^256. The ideal hash uses independent,
injectively tagged domains for beacon pieces, iVRF tree, and leader
outputs. Include the full network, epoch, identity, root, value, nonce
and index in the proposed leader input. Use one address per pool/index.
This added identity field is essential when roots repeat. Use a fixed
finite padded circuit including setup, verification, mixed-query routing,
and any adaptive scheduling. Oracle-dependent advice must be charged.

Allow at most P target addresses at the lock, depth d, W post-lock
verification attempts, Q tree calls overall, R tree calls after lock,
J pre-release calls to the piece domain besides the private designated
calls below, and q pre-release leader calls. Count through the last
pre-release barrier, not just public announcement. Stop at a bounded
observation horizon. No lock means no accepted target election and is
a separate liveness failure. Consider tests fixed by the lock that are
upward-closed in reported wins and have probability at most p under
independent words at the actual accepting fractions for every map.
They may depend on the nonce but must satisfy this bound pointwise
without querying the tested leader table to define the test.

Define beta as an upper bound on real executions with an accepted
election violating the required lock, attribution, binding or recovery
conditions. In particular include any two accepted inconsistent
openings, or any reconstruction different from the canonical one below.
The privacy, static-fault and oracle interface hypotheses are game
assumptions, not retrospective success conditions. A real channel
replacement needs its own distinguishing cost. Do not condition the
random oracle on no collision.

**Conjectured — proof submitted for review.** The probability of an accepted
passing test is at most

    min(1, beta + p + 2J/sqrt(N) + 2q/sqrt(N)
           + 8 P(d+1) R sqrt(2/N)
           + W(d+1) [40 exp(2) (Q+2)^3 + 2] / N).

This is an unconditional event bound. It is not a claim that revealing
a nonce together with all of its shares looks like publishing an
independent nonce next to the same shares.

## Proof

**1. Fix the value before release.** Choose a fixed honest dealer and
a fixed t-subset containing every corrupt member, padding with honest
ones when necessary. These are proof choices made before sampling, not
an election by the protocol. Write U for that dealer's word at this
subset. No corrupt member is an assigned holder. Honest assigned
holders learn U privately. They send no information about it except
the digest and the prescribed successful acknowledgement.

For every position in the locked set define a canonical word by the
first honest assigned affirmative holder in roster order. A research
monitor can read these records. No participant has to identify honest
members. Under the recovery lemma such a holder exists, including for
every malicious dealer. The chosen honest dealer is always included.
For the special position use U. Bad real executions are charged to
beta. Thus the nonce on a good accepted execution is U XOR Z, where Z
is the XOR of all the other canonical words at lock. Other words need
not be unbiased. In particular a malicious dealer may condition its
shares on the honest manifest. Context binding prevents counting a
copied commitment as an opening in another position.

**2. Eliminate post-release discretion before hiding U.** Use the
terminal tree extraction argument of #392. For each submitted path
record the verifier's classical tree inputs and answers. In a terminal
compressed database measurement each accepted path agrees with the
corresponding extracted leaf except for the W term. Replace the reported
event by the full eligibility test on extracted values and the
canonical lock nonce, using a fixed dummy value for bottom. Monotonicity
makes this an upper bound outside the charged failures. No later choice
of an opening or of a publication subset is needed in this larger event.

Move the P(d+1) private extraction calls to just before release across
at most R tree calls, at the displayed swap cost. They read only the
frozen map. Now the enlarged test depends only on lock records, private
extraction and the leader table. Discard the entire release continuation.
This order matters: comparing transcripts after disclosing U against an
unprogrammed digest would be distinguishable. Define the enlarged test
to lose on an ill-formed lock where the canonical rule cannot be used.
Check lock structure using frozen records only. Do not rehash the
designated opening inside this comparison.

**Cited.** The extractor facts used here are Don, Fehr, Majenz and
Schaffner, [Online-Extractability in the Quantum Random-Oracle
Model](https://arxiv.org/pdf/2103.03085), Theorem 4.3, Proposition 4.5
and Remark 4.6 for f(x,y)=y. The terminal measurement and swap
accounting are detailed in the linked proof. The beacon argument is a
new proposed application, not attributed to those authors.

**3. Hide one piece through the barrier.** Reserve the target context
before the challenge, including its complete canonical encoding.
Sample U and its manifest digest A independently uniformly. For a
context fixed independently of the piece table one could overwrite
just the designated point. A context chosen after prior oracle queries
requires more care. Instead sample an independent table A(c) for
**every** possible canonical context c at this dealer, subset and
target epoch. Overwrite the piece table at (c,dealer,subset,U) by A(c)
for all c. Conditional on U the resulting table is a uniform random
function, so sampling the designated word in advance this way is exact.
Only one designated round uses U. Other contexts receive no honest
challenge openings. Pre-lock setup queries, including those that chose
the context, are counted in J.

In both games bypass the designated internal digest computation and
checks on the authentic privately delivered copies, using A(C) and the
prescribed successful check. Only authenticated copies from the honest
dealer get this treatment. Any adversarial check or other input uses
the actual oracle. In the comparison game those other calls use the
unmodified table. Honest storage of U is inert until the final test:
no traffic, side channel, scheduling, random tape reuse, complaint,
auxiliary computation or other share depends on its contents. Thus
the active comparison state before each query is independent of U.
A query has mean squared mass at most 1/N on the overwritten set,
since a given input names at most one word. Telescope with comparison
prefix and programmed suffix. Each changed XOR query costs at most
twice the projected norm, giving 2J/sqrt(N) by Cauchy-Schwarz.
The final test may read U and the leader table, held identical on
both sides. The separate private tree extractor does not read U.

**4. Fresh leader row.** In the comparison game U is independent of
Z, the active lock state, the extracted list and even the full leader
table. Hence U XOR Z is uniform independent of them, including when
Z is adversarially chosen from that state. For invalid records use
a fixed Z and a losing test. Equivalently sample a fresh nonce after
the lock, since the remaining test reads U only through this XOR.
Switch the entire leader slice of that nonce to independent words at
cost 2q/sqrt(N) by the orthogonal-projector hybrid in
[the slice proof](https://github.com/Kshot3000/Tesseract/blob/b1c03c00f4e2f776304f347518c4f953e5ee13d6/docs/ivrf-proof-supplement.md).
Explicitly, the fresh slice has mean squared pre-query weight 1/N,
and replacing it throughout gives a table with the original law.
Telescope only pre-release calls, using the same replaced slice for
the test. Distinct addresses now use independent words. The pointwise
test bound p and addition of all charges give the result.

## Composition and residual obligations

**Conjectured — proof submitted for review.** For a fixed finite set of target epochs and observers,
repeat the proof from initial setup for each target using a new
independent honest word. Sum the event bounds by union bound. Count
all earlier work each time. Neither the same honest contributor nor
independent public histories are needed, but each target proof requires
its fixed protected dealer and subset under the stated corruption
model. A random roster or mobile corruption needs a new argument.
To conclude a consensus property, additionally prove that its failure
implies one of these schedule tests or a separately bounded exception.
No such implication for common prefix is assumed here.

**Gap.** No construction or measured budget here for authenticated
broadcast, private channels, membership selection, checkpoint agreement,
binding error, key compromise, distribution under partitions, or
deadline feasibility. Honest members know some shares before the lock.
A mobile adversary collecting their state can invalidate the hidden
word argument. A stalled round is a liveness loss, and conditioning
only on runs that finish can introduce selection bias. In particular
beta must not be set to zero merely because the simulator saw no fault.
