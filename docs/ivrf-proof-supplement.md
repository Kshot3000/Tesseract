# iVRF proof supplement · §4.6 assumption 4

Scope **Gap**. Research game against ec9ac3f. No Praos transfer. See also
[the remaining obligations](ivrf-chain-obligations.md).

## Conjectured — proof submitted for review · fresh nonce slice, quantum queries

Let N = 2^256. Use an ideal random function on injective domain-separated
encodings, with coherent XOR access. Include all oracle-dependent setup
in q early calls, start with independent advice, and pad unused calls with
dummy calls outside the leader domain. At the cut, measure the public
commitments and integer thresholds in [0,N]. Sample a uniform independent
eta. Allow arbitrary quantum continuation, classical proofs and ordinary
verification. Compare real execution with replacing **all** leader cells
at eta by independent cells at the cut, consistently for everyone thereafter.
For any final binary test the probability difference is at most

    delta = min(1, 2q / sqrt(N)).

Proof. Draw eta secretly at start, a full table F and independent replacement
slice G. Write F' for the patched table. Real uses F' throughout (its law
given any eta is the same), switched uses F then F'. Purify early operations
including measurement records. Telescope the two early unitary products,
with F before the changed call and F' after it. For the t-th all-F prequery
state psi_t the difference term has norm at most 2 ||P_eta psi_t||,
since the oracles agree off that input subspace and are unitary. For fixed
F the state does not depend on eta. Slice projectors are orthogonal so
the mean squared projected norm is at most 1/N. Cauchy-Schwarz and the
triangle inequality give the stated mean norm bound. Pure-state trace
distance is bounded by vector distance. For fixed tables and eta the same
continuation channel cannot increase it. Average over the tables. This
argument never measures a query log. It does not give the distinguisher
the early table as auxiliary input.

## Conjectured — proof submitted for review · conditional one-sided domination

In switched execution suppose a reference list assigns one value or bottom
to each pool/index at the cut, independently of G jointly with F, early
state and eta (e.g. recorded witnesses). Require distinct non-bottom
leader addresses across pairs. Let epsilon be the switched probability
that any accepted opening uses a different value or opens bottom.
Given the cut and list, threshold the corresponding G cells, drawing
independent dummy coins for bottom. These coins have the product law
at the fixed thresholds. Every reported win is contained in its coin
except on the mismatch event. The public cut has exactly the same marginal in both games because
the entire early oracle has the same law. Hence couple the classical wins
(and eta) maximally conditional on that common cut. The average mismatch
is the joint total variation distance, at most delta by the binary-test
bound. Extend with switched coins conditional on switched outcomes.
Their product law given the cut is preserved. Thus failure is at most
min(1, epsilon + delta), averaged over cuts, without asserting this
bound for each rare transcript. This is domination, not independence of publication choices.

**Gap.** An enforceable recorded list with proofs at the cut would reduce
non-bottom mismatch to collision finding by comparing paths up to the
first equal digest of different inputs. Current roots carry no such
witness. Ordinary two-opening binding alone gives no algorithm to output a
second opening. The [terminal extraction reduction](ivrf-qrom-extraction.md)
handles arbitrary roots for the independent-nonce game by transporting
coin marginals instead of assuming an early reference in the real game.
Standard-model security and chain-level quantum composition remain open.

## Proven · two checks on the classical argument

* If two identities register the same valid root, use the same proof at
  one index and equal threshold pN, their joint eligibility probability
  for fresh cells is p, versus p² for independent coins. Any domination
  coupling fails with probability at least p(1-p). The set interpretation
  of Lemma 2 can exclude duplicates, the ledger's per-pool map does not.
  See src/ivrf.rs and Ledger::register_commitment.
* White paper §4.3 Late as written misses a target. Query a parent on
  arbitrary child digest d and sibling, commit the result, then obtain
  H(leaf,v)=d late. For taller trees compute the ancestors early too.
  Choose a transcript with distinct outputs, d distinct from all early
  outputs, and no early leader query. This positive-probability transcript
  has no Coll, Late or Pre yet opens bottom. Repeated queries must count
  as one table entry. This refutes the implication, not the numerical
  theorem for distinct roots.

**Proven · classical repair under explicit accounting.** Count Q distinct
calls including verification and m roots, fixed height and canonical paths.
Charge early collisions by Q(Q-1)/(2N), early leader guesses by Q/N.
Freeze targets consisting of m roots and both child fields of every early
node query. Each fresh late answer hits this fixed set with conditional
probability at most (m+2Q)/N. Any path with a late first evaluation has
a highest such node (possibly leaf), whose output is a root or feeds an
early parent. Otherwise the path was early and unique outside early
collisions. Assign coins from fresh leader cells after the cut before
late calls, using dummy coins for early guesses, ambiguous paths and
missing paths. For distinct roots these have product law given the early
transcript and eta. Union bound gives the sum of the first two charges
and Q(m+2Q)/N. No conditioning on late success. This does not certify
the draft's original constant.
