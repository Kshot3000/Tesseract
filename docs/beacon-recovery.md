# Recoverable beacon for an empty block window

**Conjectured design · research alternative, not a ledger rule.**
Against ec9ac3f and the no-rollback counterexample in
[PR #392 §6](https://github.com/Kshot3000/Tesseract/blob/b1c03c00f4e2f776304f347518c4f953e5ee13d6/docs/ivrf-composition.md).
Goal: fix one eligibility map and one recoverable source of randomness
before revealing the next nonce. The source operates even if no block
lands. This changes the trust model. No slashing, token, transaction,
registration credential, committee selection or deployment is authorized.

## Decision and limits

**Proven.** Given only a frozen public deterministic state and no new
hidden input, anyone able to run an empty transition can compute its
nonce. Additional deterministic hashes, slot waits or a deeper rollback
limit do not add hidden input. With optional reveal and a public default,
a last revealer able to compute both alternatives can choose between
them whenever they differ. For independent leader cells with equal
bias p that opportunity wins with probability 1-(1-p)^2. This is an
opportunity calculation, not a claim that a particular fork will win.

**Conjectured recommendation.** Use a small, separate recoverable round
as a reference experiment. Do not ship this committee as a production
default. Requiring a separate common lock, confidential channels and a
count-based honesty assumption is a material departure from permissionless
stake consensus. If those assumptions are unacceptable, retain the
exceptional-trace route in #392 and prove an ordinary honest-contribution
tail. Do not silently assume an external randomness service.

## Proposed state machine

**Gap · explicit assumptions.** Fix n >= 3t+1 distinct members including
at most t static Byzantine members, chosen independently of this round's
fresh coins. Count identities, not stake. No later compromise of honest
members through release. Require a common authenticated roster, private
authenticated point-to-point delivery with fixed traffic shape, secure
storage, independent private randomness, authenticated synchronous
broadcast and agreed phase boundaries with bounded delay. Honest members
are online throughout. Authentication must withstand the adversary and
bind roles and contexts. This is a hash-based sharing construction with
assumed channels, not a construction of those channels from hashes.

Assume one externally agreed prior checkpoint and a single authoritative
target election map per round. The map fixes chain context, registry,
pool IDs, stake, totals, thresholds, roots, depth, active set, and any
absence. The agreement source must not need the target election itself.
Reject conflicting maps, mutable snapshots, late registration and
cross-context replays. Binding the map is a new requirement on the
surrounding consensus. A root hash without data availability does not
suffice.

1. **Prepare.** Canonically encode protocol version, network and genesis,
   roster and round number, target epoch, prior checkpoint and map digest
   as context C. Only one context per epoch may progress. Agree the map
   before distribution. If genesis is to enjoy the same property, freeze
   its map and execute a separate setup round before slot zero. Do the
   same for epoch 1. Existing genesis constants do not acquire this proof.
2. **Distribute.** Each dealer d independently samples a 256-bit word
   X[d,S] for every t-subset S of the roster. Send it privately to
   exactly the holders outside S (self-delivery is local). Reliably
   broadcast a manifest in lexicographic subset order containing
   H("beacon/piece/v1", C, d, S, X[d,S]) for every S. Use injective
   framing and separate hash domains. One manifest or null per dealer.
   Each honest holder checks every assigned opening against that common
   manifest. Store one canonical verified opening per assigned position.
   No complaints containing shares, premature openings, or public
   recovery queries during this phase.
3. **Acknowledge.** Reliably broadcast one authenticated bitmap per
   member bound to the common manifest vector and C. A bit promises
   storage of **all** pieces assigned to that holder for that dealer.
   No bit for a null manifest. Invalid, missing or equivocating broadcasts
   resolve to a common null under the broadcast primitive. A malicious
   sender may send different messages privately, but only the common
   public bitmap counts. For a correct broadcast abstraction that
   delivers one common valid message despite some equivocation, use that
   common output. Never count identities twice.
4. **Lock.** At the agreed barrier select **all** non-null dealers with
   at least n-t distinct affirmative bits. Require at least n-t selected
   dealers. Freeze C, ordered manifests, bitmaps and selected dealer set.
   There is no proposer-chosen subset. Honest members release only when
   all honest nodes have an immutable decision, e.g. after the final
   synchronous delivery deadline. Store the lock durably. Neither a
   local quorum seen early nor a speculative fork permits release.
5. **Recover.** Every honest acknowledging holder sends its stored
   openings for each selected dealer to all verifiers over bounded
   authenticated delivery. Verify context, assignment and commitment.
   One valid opening per position suffices. Ignore invalid copies,
   duplicates and unsolicited values. Two distinct verifying openings
   are binding-failure evidence, outside the theorem. XOR every selected
   word once in canonical order. Use that 256-bit result directly as
   eta for the locked target, with network, epoch, pool ID and index
   explicitly bound in the proposed election domains. No block ordering,
   withheld signature bytes, recovery subset or post-lock accumulator
   enters the result. Do not feed this result back through a selectable
   chain-state mixer.
6. **Activate.** Validate one lock and its complete recovery per target.
   Retain the map and full verifiable transcript for sync. A node that
   lacks evidence waits for it. Skipping empty epochs requires checking
   every intervening authorized record in order. Restart reuses the same
   durable round and evidence. Never draw again, extend the dealer set,
   downgrade to a default, or accept an alternate branch's map. A failed
   round outside assumptions can stall progress indefinitely. A timeout
   that permits a new draw restores an abort option.

**Gap · integration.** The reference ledger currently derives future
nonces locally. This alternative needs a new versioned transition,
proof-carrying sync, authoritative lock verification and availability,
a schedule allowing all phases before the first target slot, and an
explicit rule for disconnected clients. No protocol change here.
An implementation must fail closed on unsupported versions. A private
committee's signatures alone are not a proof that it sampled honestly.

## Proven within the stated model

For any dealer and subset S, at least n-t-t-t = n-3t >= 1 affirmative
holders are both honest and outside S: remove the corrupt members and
the excluded subset from the affirmative set. Their stored values are
fixed before release. With binding, every valid reconstruction of that
position agrees. This covers a malicious dealer that stops immediately
after lock. A fully honest dealer has all n-t or more honest votes by
delivery and is selected. Thus every honest dealer is included and every
selected dealer recovers. Agreement follows from the common broadcast
outputs, the fixed map and one valid value per position. No block is
needed for this round, provided the checkpoint, map and channels exist
independently of the missing blocks.

**Proven boundary for this rule.** At n=3t with t>=1 the n-t affirmative
set can consist of all t corrupt members and all t honest members inside
one S. A malicious dealer can withhold that S piece from every honest
holder outside S. Those outside may decline, the others can vote, and
the corrupt holders can remain silent at recovery. This refutes recovery
for this rule at equality, not every other beacon.

**Cited.** Replicated sharing by excluding subsets is established
background ([replicated secret sharing, §2.1](https://pure.tue.nl/ws/files/3430368/735328.pdf#page=23)).
The bitmap threshold, specific freeze and election reduction here are
research arguments, not consequences attributed to that source.

## Proven cost, not measured throughput

Let K = binomial(n,t). Public raw commitments cost 32 n K bytes. Logical
private placements including local copies cost 32 n K (n-t) bytes.
Recovery repeats those placements before fanout if all members send.
These exclude signatures, channel overhead, consensus, retransmission
and framing. They are lower-level accounting, not header sizes.

| n | t | K | manifest bytes | placement bytes |
|---:|---:|---:|---:|---:|
| 4 | 1 | 4 | 512 | 1,536 |
| 7 | 2 | 21 | 4,704 | 23,520 |
| 10 | 3 | 120 | 38,400 | 268,800 |
| 16 | 5 | 4,368 | 2,236,416 | 24,600,576 |
| 31 | 10 | 44,352,165 | 43,997,347,680 | 923,944,301,280 |

**Gap.** This does not scale to a large roster. A smaller roster changes
the corruption assumption. Polynomial-cost verifiable sharing would
require its own post-quantum proof and engineering budget. No committee
size or stake threshold is proposed for adoption.

## Measured finite checks and next review

Run `python3 scripts/enumerate_beacon.py` from the repository root with
Python 3.10 or later. The script enumerates only the six small cases.
The regression rows live in `scripts/test_beacon_recovery.py`.

**Measured · exhaustive set enumeration, no network simulation.**
For each row enumerate all ordered triples (F,M,S) of t-subsets with
repetition. F is the corrupt set, M the missing votes and S the excluded
holders for one piece. Record n minus the cardinality of their union.
Larger affirmative sets or fewer corrupt members cannot lower this
count. These are configurations, not probabilities or observed attacks.

| n | t | triples | zero honest affirmative holders | minimum |
|---:|---:|---:|---:|---:|
| 3 | 1 | 27 | 6 | 0 |
| 4 | 1 | 64 | 0 | 1 |
| 6 | 2 | 3,375 | 90 | 0 |
| 7 | 2 | 9,261 | 0 | 1 |
| 9 | 3 | 592,704 | 1,680 | 0 |
| 10 | 3 | 1,728,000 | 0 | 1 |

**Gap · adversarial test plan before any implementation approval.**
Test a dealer withholding every message after lock, split private
deliveries, a bogus affirmative bitmap, two context encodings, restart
between lock and release, partial early disclosure, an empty window
and a skipped epoch. Require one identical recovered value or an
explicit stalled state. Test the boundary n=3t with the excluded voters
counterexample. Reject replay of prior-epoch pieces, conflicting locks,
a late root, and any recovery transcript missing even one selected
position. Separately test loss of synchrony and record liveness failure
without counting timeouts as successful recoveries.

See the [conditional election proof](beacon-election-proof.md) for the
pre-release privacy and adaptive commitment argument. These finite checks
exercise only the combinatorial availability lemma.
