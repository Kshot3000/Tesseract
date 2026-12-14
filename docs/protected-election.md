# Protected entropy and identity-bound elections · research profile v2

**Conjectured — proof submitted for review.** Design against de37ab1.
No activation or implementation. [#392](https://github.com/Kshot3000/Tesseract/pull/392)
prices the adaptive bound. [#394](https://github.com/Kshot3000/Tesseract/pull/394)
uses exponentially many pieces. This alternative replaces that distribution
step with a symmetric polynomial and committed intersections. It does
not turn a count-based committee into a permissionless stake theorem.

## Proposed decision

Test the identity change independently. Use a recoverable, one-shot
round only as an experimental entropy source. Freeze the election map
before revealing any entropy. Never reroll on an empty window. Reject a
second lock for the same network and epoch. A system without a unique
lock, protected channels or an acceptable roster cannot use this profile.

**Cited.** Symmetric bivariate sharing is prior work (see [§6 of
2023/418](https://eprint.iacr.org/2023/418)). The salted intersections,
lock interface, accounting and proof sketch below require independent
review. No security theorem for another protocol is imported.

## Proposed election interface

Use src/hash.rs h with its exact length framing and BLAKE2b-256.
Write u for eight-byte unsigned little-endian. Reject wrong sizes,
unknown versions, noncanonical lists, duplicates and out-of-range
indices before hashing. Every digest, root, value and nonce is 32 bytes.
Let G be a fixed canonical genesis configuration digest excluding any
output of this round. Let net be a unique 32-byte chain identifier.

    D = h("tesseract/ivrf/v2/network", [net,G])
    P = pool_id(cold_vk) as in src/block.rs
    parts = [D,u(epoch),P,root,v,eta,u(index)]
    leader = h("tesseract/ivrf/v2/leader", parts)
    contribution = h("tesseract/ivrf/v2/nonce", parts)

Use the ledger's registered P and epoch from the checked slot, the
root from the locked map, the verified leaf v and the recovered eta.
Never trust caller-selected substitutes. Keep fixed-depth Merkle checks.
Apply the same context to generation with new epoch-seed and value
tags under tesseract/ivrf/v2, with fields [D,P,master,u(epoch)] and
[D,P,seed,u(epoch),u(index)] respectively. Existing roots cannot be
silently relabelled. Require independent new key material at activation.
The contribution is reserved for experiments, **not** a selectable
post-recovery mixer. The proposed election nonce is the recovered XOR.

**Proven encoding property.** Different P, epoch, D or role produces a
different encoded oracle input even for the same root, v, index and
eta. This proves input separation only. It assumes distinct registered
identities and network digests, and does not rule out output collisions.
Copying a root cannot clone a leader cell. It can still deny service
if unauthorized registrations are accepted.

**Gap · authorization gate.** Require a ledger authorization predicate
over the framed action digest
h("tesseract/ivrf/v2/register",[D,P,u(epoch),u(generation),root]).
Verify authority and active generation before any first-wins mutation,
including sync and replay. Same authenticated action is idempotent.
Conflicts follow agreed ledger order before freeze. Revoke stale
generations at the authoritative checkpoint. Selection of transaction
witness, cold signature or delegation remains Kyle's decision. No
default credential. Without the predicate, keep this profile disabled.

**Measured · output-only vectors.** For byte b repeated 32 times write
b*. Set D=01*, epoch=7, root=04*, v=05*, eta=06*, index=9. Python
hashlib.blake2b with digest_size=32 over u32le(tag length), tag bytes,
then u64le(length) and bytes per part gave the following synthetic
outputs. They test framing, not Merkle validity.

| P | role | digest |
|---|---|---|
| 02* | leader | aa409abc8fff4b2e9f66bf20592c77fb3eafc4b4bdfd359512341cc422d7301a |
| 02* | nonce | e0e81669f5a56975d757771567f90732cc2496027b4e40da995bb276ac5bbc15 |
| 03* | leader | 0a74666f062029d52d3d50ad730a7a16ff3c621009ea9c0266eed7869ccb77f9 |
| 03* | nonce | 1184d49dc88a42ce0831afcb0f6e7c4ad142e2abcd7d8df95d19162fcfb0055f |

## Proposed round, independent of block production

Assume n >= 3t+1, a common roster of distinct members, at most t
static corrupt members, independent private coins, fixed-shape
authenticated confidential delivery and synchronous reliable broadcast
with fixed deadlines. Require durable single-decision agreement and
all honest members online. These are new assumptions. Broadcast is
not ordinary block gossip. Define the field by binary polynomial
arithmetic modulo x^256+x^10+x^5+x^2+1. Bit i of the little-endian
word is coefficient i. Roster coordinates are distinct nonzero field
elements 1 through n in sorted member-ID order. No curve operations.

1. **Freeze.** For e >= 2 take the rule 7.0 stake log strictly before
   start(e-1), and rule 7.1 authorized roots through the earlier
   registration deadline. Require an immutable common checkpoint
   covering both, including explicit absences. No backfill or bootstrap
   bypass. The ordered map commits to all sorted (P, stake, generation,
   presence, root-or-zero) records, checked total, parameters, depth,
   thresholds and profile. Commit to roster, t and deadlines too.
   Use C = h("tesseract/beacon/v2/context",[D,u(e),checkpoint,mapDigest,
   rosterDigest,paramsDigest]). Validate complete data, not just digests.
   Pin one C before dealing. Epochs 0 and 1 need separately locked
   setup rounds, never a known deterministic seed for an open map.
2. **Deal.** Dealer d samples a uniform symmetric matrix of coefficients
   for F_d(X,Y) of degree at most t in each variable, drawing each
   upper-triangular coefficient once then mirroring. For each unordered
   pair i<=j including the diagonal sample an independent secret
   32-byte salt s_ij. Reliably broadcast a canonical triangular array

       h("tesseract/beacon/v2/cell",
         [C,d,u(i),u(j),s_ij,encode(F_d(i,j))])

   where d is the fixed 32-byte dealer ID. Privately send holder i
   the t+1 coefficients of F_d(i,Y) in ascending order and all n salts
   for pairs containing i. Both endpoints use the same salt and sorted
   indices. No public complaints containing rows or salts.
3. **Verify and lock.** Holder i evaluates the received row at every
   j and checks every corresponding digest. After durable storage
   broadcast one authenticated bitmap bound to C and the common ordered
   manifest vector. A bit attests to the complete row. Take common
   nulls on missing data per broadcast semantics. Select all dealers
   with >= n-t distinct yes votes. Require >= n-t selected. Freeze
   manifests, bitmap decisions and selection at a common barrier.
   No early release on a local certificate. Honest dealers qualify
   because every honest holder verifies their row.
4. **Open.** Every honest yes voter broadcasts its row and salts for
   each selected dealer only after the barrier. Accept only assigned,
   distinct yes voters with complete verifying rows. For each dealer
   take any t+1 such positions, interpolate the values F_d(i,0) at
   X=0 and recover F_d(0,0). XOR one recovered constant per selected
   dealer. No exclusion of a slow dealer, fallback hash or retry.
   A pair of inconsistent verifying openings is binding-failure
   evidence. Halt on conflicting locks or invalid recovery evidence.
5. **Activate.** Require the frozen map, lock and all verified recovery
   records before the first target header. Missing evidence means wait.
   An empty block window changes no round. Restart resumes the same
   durable context. Verify skipped epochs in order. Outside availability
   assumptions the system can stall. The map source for the next round
   must not need the very election being established.

**Gap · timing.** Budget checkpoint finalization, private delivery,
manifest broadcast, bitmap broadcast, lock agreement, recovery, sync
and validation inside the interval from snapshot to first target slot.
With separate worst-case phase bounds their sum plus clock uncertainty
must fit. No measurement here verifies that inequality. Until proved,
timeouts do not grant a right to draw again.

## Why the checks matter

**Proven · conditional deterministic recovery.** At least n-2t >= t+1
honest yes voters remain for every selected dealer. Any two verifying
rows R_i and R_j satisfy R_i(j)=R_j(i) under binding because each
checks the same intersection. Choose t+1 verifying rows indexed by I
and interpolate A(X,Y)=sum_i L_i(X) R_i(Y) with Lagrange basis L_i
on I. Its degree in each variable is <=t. A is symmetric since it
agrees with its transpose on the entire I by I grid, which determines
such a polynomial by two univariate interpolations. Any extra verifying
row k agrees with A(k,Y) at all t+1 indices in I by the intersection
checks, hence everywhere. Thus every allowed reconstruction returns
the same constant, even for a dealer that never sent a global polynomial.
Dropping the shared cell check permits a dealer to send inconsistent
constant rows. Checking only each row against a separate row hash
cannot establish this property.

**Proven · linear privacy lemma without public commitments.** For a
fixed set T of <=t corrupt coordinates define
g(X)=product over i in T of (X-i)/(-i). Then g(0)=1. Adding
a g(X)g(Y) for any field element a preserves all exposed rows and
shifts the constant by a. This translation is a bijection of symmetric
coefficient matrices. Thus the constant is exactly uniform conditional
on those rows alone. All salt openings involving a corrupt endpoint
reveal only values already in its rows.

**Conjectured — proof submitted for review.** Replace honest-honest
cell digests of one protected dealer with independent random labels
through the lock. Bypass its authentic internal checks only. Every
remaining changed input includes its pair index and a private uniform
salt, so a comparison query should have mean squared weight at most
2^-256 on programmed points. With J charged calls the proposed hybrid
cost is 2J/2^128. This requires fresh salts, no pre-lock row leakage,
and charging setup queries including guesses of C. For adaptive context
selection reserve independent programming per possible context, and
bypass no adversarial submissions. In the comparison game the exposed
rows and independent labels leave the protected constant uniform.
Malicious dealers' constants are fixed by their honest acknowledging
rows before release. Their XOR cannot cancel a hidden uniform constant
using only that view. Apply #394's terminal extraction before comparing
the lock states, never compare a published opening against a fake label.
Review is needed for the joint simulation with private state, selection,
and #392's disputed extraction. This is not a new numerical security
claim. Mobile corruptions, reused salts, exposed honest storage or
an alternate lock invalidate the argument.

## Cost and implementation checks

**Proven arithmetic.** For n dealers, public cells use 16 n²(n+1)
bytes. Private placements use 32 n²(t+1+n) bytes including local
copies. These are raw field and digest sizes. They omit authentication,
broadcast fanout, lock proofs and reconstruction. Releasing every row
repeats the placement volume before fanout.

| n | t | public bytes | private placement bytes |
|---:|---:|---:|---:|
| 10 | 3 | 17,600 | 44,800 |
| 31 | 10 | 492,032 | 1,291,584 |
| 100 | 33 | 16,160,000 | 42,880,000 |

**Gap · implementation gates.** Start with failing tests for identical
root and leaf under different pools, epochs, networks and roles. Reject
a substituted registration before mutation. Exercise a dealer sending
different polynomial rows, omitted diagonal checks, withheld release,
stale bitmap, double context, restart, empty epoch and mixed-version
sync. Pin map serialization and checkpoint authority before any wire
version. Require identical results from generation, verification,
preverification cache and replay. Replace local future-nonce prediction
with an explicit pending state. Never accept both v1 and v2 for a slot.
A separate corruption and resource budget, measured delivery and an
honest-chain reduction are still required. No inference from committee
fault counts to adversarial stake is valid.

**Measured · scratch arithmetic checks only.** For the stated binary
modulus f, repeated squaring gave x^(2^256) mod f = x and
gcd(x^(2^128) + x, f) = 1. The former permits only distinct factors
with degrees dividing 256, and the latter excludes all proper divisors
of 256, establishing irreducibility. Using Python Random(394) for test
data only, fill the lower triangle row-major with getrandbits(256),
mirror, and continue the same generator across (4,1), (7,2), (10,3).
One matrix per case recovered its original constant from all 6, 35
and 210 subsets respectively. Flipping bit zero of row 1's constant
broke its intersection with row 2 in each case. These checks cover
field arithmetic, not a distributed implementation or secrecy.
