# Independent consensus review · ec9ac3f

## #285 · Gap, no repaired baseline on inspected main

**Proven from source.** Ledger::new starts at epoch 1. nonce_for
advances only while behind. apply_inner folds whenever index < cutoff.
Write F(a,X) for ordered nonce/acc folding, X and Y for pre-cutoff
outputs in epochs 0 and 1, and E for nonce/epoch. The actual eta2 is
E(eta1,F(F(0,X),Y)). The intended expression is E(eta1,F(0,Y)).
With Y empty the first still depends syntactically on X. Equal digests
are possible and X may be empty. No assertion that every printed value
changes. The defect also allows an epoch-2 commitment to follow an
input to its own beacon. preverify_run's e >= self.epoch guard skips
epoch 0 on a fresh batch, unlike sequential application. A batch begun
after sequential contamination can inherit it. Cache misses and fallback
must be checked separately from acceptance.

**Gap · acceptance plan for the implementer.** First demonstrate failure
with two histories differing only in X, empty Y and a direct expected
hash. Add nonempty identical Y, empty X control, cutoff-1 versus cutoff,
skipping epoch 1 and crossing multiple empty epochs. Check predicted
nonce, actual state, valid header acceptance and cache hits on fresh
and split batches. Ignore epoch-0 contributions everywhere including
lookahead. Do not simply reset on first epoch-1 block (skips fail).
Reject or reconstruct old contaminated persisted states if applicable.

**Cited · evidence quarantine, no reruns.** At this revision netsim
defaults to three epochs even with no epochs flag. Treat every historical
default or longer run using this path as pre-fix until provenance proves
otherwise. Include derived percentages, extrema, zero-failure rows and
qualitative comparisons. Review scope follows.

| Location | Invalid for a repaired baseline until replay |
|---|---|
| SPEC §8a including lines 1064–1380 | pruning, Peras, settlement, latency, rollback, common prefix, leader shares, seed sweeps, grinding and lookahead |
| SPEC §8b including line 1515 and §12 experiment summaries | finality, conflicting votes, network variants and downstream summaries |
| ouroboros-pq §4.6, threat model A7 where simulator-derived | withholding and grinding comparisons |
| White paper network simulator passage and dependent tables | paper owner to reconcile each run |
| README, scripts, archived reports, issues and PRs | trace implicit defaults and longer runs too, preserve dated history |

For each published cell require source location, old SHA and command,
effective parameters, seed set, implementation path, old raw output,
fixed SHA and same-input raw output, aggregation script and disposition
(changed, reproduced unchanged, or historical only). Missing provenance
means historical only. Recompute comparisons on matched runs. Even early
lookahead metrics may read candidate eta2. Purely epoch-0/1 observations
are exempt only after excluding that dependency. This is a scope audit,
not a completed cell inventory or numerical correction.

## #175 · decision for Kyle

**Proven from source.** First-wins by pool and target allows an unauthorized
first root to suppress a genuine one. Authenticating the enclosing producer
does not authorize a registration naming someone else.

| Proposed option | Trust and operational cost | Residual risk |
|---|---|---|
| Ledger transaction witness | Verify pool authority over exact action in ledger, reuse transaction replay protection if it covers the full context | No such transaction layer here. A generic payer witness is insufficient. Require PQ authorization end to end. |
| Direct cold SLH-DSA | Verify each registration against existing pool cold authority. No new online credential. Can pre-sign batches offline. | Recurring offline ceremony, signature bytes and verification per action, cold exposure if automated online, pre-signed stale actions |
| Delegated registration credential | Cold-certify a dedicated PQ key restricted by pool, purpose and epoch range, verify its action signature | Online compromise can preempt every authorized epoch. Requires serials, expiry, revocation ordering, rollback state and certificate availability. |

**Conjectured recommendation.** Prototype direct offline SLH-DSA first
if Kyle approves. It isolates authorization without inventing a transaction
system or revocation protocol. Benchmark worst-case bytes and verification
before choosing deployment. Prefer a ledger witness once a PQ pool mandate
exists. Revisit delegation if offline operations cannot meet deadlines.
No approval inferred.

**Gap · required contract.** Canonically bind domain/version, network and
genesis, pool, credential generation, target epoch, scheme and root.
Check size and timing before expensive verification, authority before
first-wins mutation, with identical rules in replay, sync and gossip.
Define invalid-action block handling, identical retransmission, key
rotation and old signatures, genesis trust and rollback. Test wrong
pool/network/epoch/root, unauthorized first, conflicting authorized
roots, revoked credentials and forks. Authentication neither prevents
censorship nor stops authorized pools copying roots (see proof supplement).

## Coordinating equivocation · Proven exact observed-state boundary

For each checked slot take the honest arrays returned by chain() in
src/bin/netsim.rs. Let L be their longest common prefix length and H
their maximum length. For a nonempty honest set the check fails exactly
when H-L > d, where d is settle_depth. Indeed every truncated array
must prefix every full array. This holds iff the longest truncated
length max(0,H-d) fits inside their shared prefix. Thus the smallest
passing depth on a **fixed trace** is max over slots of H-L. Changing
rollback policy may change the trace. A lagging strict prefix also
triggers this metric. It does not by itself certify conflicting blocks.

At depth 20 a suffix of 21 on one side suffices even if the other
suffix is short. With incompatible children and both suffixes longer
than k, switches respecting rollback <= k cannot remove either child
while heights never decrease. Induct on switches as in the snapshot
lemma. A weight boost constrained by that same guard cannot heal this
state. Earlier intervention may prevent it. This argument excludes
unrestricted recovery or switches lowering heights.

**Gap.** The boosted selection path can prefer a shorter chain.
The induction above does not cover that path without a proof of
height monotonicity or a replacement persistence invariant.

**Cited / Gap.** SPEC §8a's coordinate runs concern delayed twins and
ordinary honest gossip. The reported failures are historical under #285.
No universal stake or cross-delay threshold follows. For a deterministic
sufficient witness, keep incompatible children adopted and grow one
suffix by d further blocks before reconciliation. Conversely if every
observed divergent suffix and lag is at most d, no check fires. Delay
in slots does not determine block growth. For replay log L,H, both
suffixes, divergence hashes, missing ancestors, boost and rollback
refusals at first failure and first bilateral lock. Sweep matched seeds
and network schedules with and without boost. Do not binary-search
stake or delay assuming monotonicity.

**Gap · review scope.** No open PRs returned before this work. Closed
#387's distinct framing addresses structural aliases. Digest comparison
still assumes collision resistance and does not establish injectivity
of consensus body encoding. No new reproducible contradiction to that
PR's reported tests claimed.
