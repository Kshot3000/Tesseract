//! Hash-based key-evolving signatures: WOTS+ one-time keys, one per slot.
//!
//! This is the KES proposed in `docs/ouroboros-pq.md` (a two-layer profile of
//! XMSS^MT, NIST SP 800-208). Its only assumption is a hash function, and its
//! signatures are ~1.5 KB, against ~3.9 KB for the ML-DSA-44 KES in `kes.rs`.
//!
//! Layout for a key valid for `T` periods of `S` slots each:
//!
//! ```text
//!                    top root  (32-byte KES public key = H(pub_seed, top root))
//!                 /     |     \
//!   top WOTS+ key 0   ...   top WOTS+ key T-1      one per period
//!         |  signs
//!   bottom root for period t
//!      /    |    \
//!   WOTS+ key 0 ... WOTS+ key S-1                  one per slot of the period
//! ```
//!
//! * A block at slot offset `j` of period `t` is signed with bottom key `j`.
//!   Each WOTS+ key signs once: the forger refuses to sign twice for a slot.
//! * All secrets of period `t` (top key `t` and its bottom keys) derive from
//!   the chain seed `s_t`, and `s_{t+1} = H(s_t)`. Evolving erases `s_t`, so
//!   forward security holds at period granularity, the same as Cardano's KES.
//! * The bottom tree is built when a period starts (2^17 WOTS+ key pairs at
//!   mainnet parameters: ~15 s on one 2.3 GHz server core, ~65 s on a
//!   small shared VM; once every 36 hours, and parallelisable).
//!
//! Parameters: n = 16 bytes, Winternitz w = 16, so 35 hash chains per WOTS+
//! signature. This is the NIST category 1 setting SLH-DSA-128 uses.
//!
//! PROTOTYPE CRYPTOGRAPHY: written for this project, not reviewed. A
//! production version should use a vetted XMSS/LMS implementation.

use crate::hash::{h, Hash};
use crate::merkle::depth;
use zeroize::{Zeroize, ZeroizeOnDrop, Zeroizing};

// WOTS+ itself lives in `wots.rs`; hash KES uses its BLAKE2b instance.
use crate::wots::{self, Blake2b};
pub use crate::wots::{Node, LEN, N};

/// Tweakable hash: domain tag, public seed and a structured address, truncated to n bytes.
fn th(tag: &str, pub_seed: &Node, addr: &[u64], data: &[&[u8]]) -> Node {
    wots::th::<Blake2b>(tag, pub_seed, addr, data)
}

// ---------------------------------------------------------------- WOTS+

// Address layout: [layer, period, key index, chain, step]. Layer 0 = top, 1 = bottom.

fn wots_pk(secret: &Hash, ps: &Node, addr: &[u64; 3]) -> Node {
    wots::public_key::<Blake2b>(secret, ps, addr)
}

fn wots_sign(secret: &Hash, ps: &Node, addr: &[u64; 3], msg: &Node) -> Vec<Node> {
    wots::sign::<Blake2b>(secret, ps, addr, msg)
}

fn wots_pk_from_sig(sig: &[Node], ps: &Node, addr: &[u64; 3], msg: &Node) -> Option<Node> {
    wots::pk_from_sig::<Blake2b>(sig, ps, addr, msg)
}

// ---------------------------------------------------------------- Merkle (n-byte)

fn node(ps: &Node, layer: u64, period: u64, level: usize, index: u64, l: &Node, r: &Node) -> Node {
    th(
        "tesseract/hkes/node",
        ps,
        &[layer, period, level as u64, index],
        &[l, r],
    )
}

fn empty(ps: &Node) -> Node {
    th("tesseract/hkes/empty", ps, &[], &[])
}

struct Tree {
    levels: Vec<Vec<Node>>,
}

impl Tree {
    fn new(ps: &Node, layer: u64, period: u64, mut leaves: Vec<Node>) -> Self {
        leaves.resize(leaves.len().next_power_of_two(), empty(ps));
        let mut levels = vec![leaves];
        while levels.last().unwrap().len() > 1 {
            let lvl = levels.len() - 1;
            let prev = levels.last().unwrap();
            let next = (0..prev.len() / 2)
                .map(|k| {
                    node(
                        ps,
                        layer,
                        period,
                        lvl,
                        k as u64,
                        &prev[2 * k],
                        &prev[2 * k + 1],
                    )
                })
                .collect();
            levels.push(next);
        }
        Tree { levels }
    }

    fn root(&self) -> Node {
        self.levels.last().unwrap()[0]
    }

    fn path(&self, index: usize) -> Vec<Node> {
        let mut i = index;
        let mut p = Vec::new();
        for lvl in &self.levels[..self.levels.len() - 1] {
            p.push(lvl[i ^ 1]);
            i >>= 1;
        }
        p
    }
}

fn root_from_path(
    ps: &Node,
    layer: u64,
    period: u64,
    leaf: Node,
    index: u64,
    path: &[Node],
) -> Node {
    let mut acc = leaf;
    let mut i = index;
    for (lvl, sib) in path.iter().enumerate() {
        acc = if i & 1 == 0 {
            node(ps, layer, period, lvl, i >> 1, &acc, sib)
        } else {
            node(ps, layer, period, lvl, i >> 1, sib, &acc)
        };
        i >>= 1;
    }
    acc
}

fn period_secret(chain: &Hash, layer: &str) -> Hash {
    h("tesseract/hkes/period-secret", &[chain, layer.as_bytes()])
}

fn header_digest(ps: &Node, period: u32, offset: u64, msg: &[u8]) -> Node {
    wots::message_digest::<Blake2b>(ps, period, offset, msg)
}

fn root_digest(ps: &Node, period: u32, root: &Node) -> Node {
    th("tesseract/hkes/root-msg", ps, &[period as u64], &[root])
}

pub fn public_key(ps: &Node, top_root: &Node) -> Hash {
    wots::key_commitment::<Blake2b>(ps, top_root)
}

// ---------------------------------------------------------------- keys

struct Bottom {
    period: u32,
    tree: Tree,
    top_sig: Vec<Node>,
    /// Highest slot offset already signed in this period.
    last_signed: Option<u64>,
}

/// Secret state of a hash KES key. The only secret field is `chain`, the
/// current period's chain value; every one-time key of this period and later
/// derives from it. It is overwritten with zeros when the key evolves past
/// it and when the key is dropped (SPEC §12, `docs/side-channel-review.md`
/// F3), so a memory image taken later does not hold an earlier period's
/// secret. Copies that the compiler or allocator made earlier are outside
/// what this can reach.
pub struct HashKesSecret {
    pub_seed: Node,
    period: u32,
    max_periods: u32,
    slots_per_period: u64,
    chain: Hash,
    top: Tree,
    bottom: Option<Bottom>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HashKesSignature {
    pub period: u32,
    pub offset: u64,
    pub pub_seed: Node,
    pub wots: Vec<Node>,
    pub bottom_path: Vec<Node>,
    pub top_wots: Vec<Node>,
    pub top_path: Vec<Node>,
}

/// Whether every node count fits its one-byte field (issue #435).
fn counts_fit(parts: &[&Vec<Node>]) -> bool {
    parts.iter().all(|p| u8::try_from(p.len()).is_ok())
}

fn parts_len(parts: &[&Vec<Node>]) -> usize {
    parts.iter().map(|p| 1 + N * p.len()).sum()
}

impl HashKesSignature {
    /// Append the wire form. `None`, appending nothing, when the
    /// offset is past its 4-byte field or a node count past one byte
    /// (issue #435: offset `1 << 32` used to encode byte-identically
    /// to offset 0, and 256 nodes wrote a count byte of 0).
    pub fn encode(&self, out: &mut Vec<u8>) -> Option<()> {
        self.fits_fixed_widths().then(|| self.encode_unchecked(out))
    }

    /// Whether the offset and every node count fit the fixed fields
    /// the wire form writes (issues #435, #439). Params-independent:
    /// canonical depths and ranges stay the decoder's check.
    pub(crate) fn fits_fixed_widths(&self) -> bool {
        u32::try_from(self.offset).is_ok() && counts_fit(&self.parts())
    }

    fn parts(&self) -> [&Vec<Node>; 4] {
        [
            &self.wots,
            &self.bottom_path,
            &self.top_wots,
            &self.top_path,
        ]
    }

    pub(crate) fn encoded_len(&self) -> usize {
        4 + 4 + N + parts_len(&self.parts())
    }

    /// The total, truncating form, kept only for the paths whose
    /// bytes are hash inputs (`KesSig` through `Header::encode` and
    /// `Header::hash`, and blocks). Refusing there is a
    /// hash-semantics decision of its own (issue #435 names it
    /// open); this keeps those bytes identical. The justification
    /// envelope is not a hash input and refuses first (issue #439).
    pub(crate) fn encode_unchecked(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.period.to_le_bytes());
        out.extend_from_slice(&(self.offset as u32).to_le_bytes());
        out.extend_from_slice(&self.pub_seed);
        for part in self.parts() {
            out.push(part.len() as u8);
            for n in part.iter() {
                out.extend_from_slice(n);
            }
        }
    }
}

/// Persistent record of how far a [`HashKesSecret`] has signed: its current
/// period and the highest slot offset signed in that period.
///
/// The no-reuse guard (`last_signed`) otherwise lives only in memory, so a
/// forger that restarts and regenerates its key from the seed would happily
/// re-sign a slot it already signed — reusing a WOTS+ one-time key, which is
/// exactly what the guard exists to prevent. A caller that checkpoints after
/// every signature, persists the checkpoint *before* releasing the signature,
/// and restores from it on startup keeps the guard intact across restarts.
///
/// Write-ahead matters: a checkpoint taken after signing but lost in a crash
/// before it was persisted restores to the older state and re-opens the slots
/// signed since. Persist first, then publish the block.
///
/// The guard survives process restarts, not image rollbacks: a backup or
/// snapshot restore that returns this file to an older valid state re-opens
/// the offsets above the stale watermark (the encoding carries no key
/// identity or rollback-detecting field; the pinned test measures two
/// same-period slots, not a cross-period rollback). See `docs/SPEC.md` §12
/// and `docs/ouroboros-pq.md` §7 item 5.
///
/// The checkpoint covers the hash KES only. The ML-DSA KES in `kes.rs` uses
/// an independent key per period, so re-signing within a period is not a
/// one-time-key reuse there (its period still advances via `evolve_to`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HashKesState {
    pub period: u32,
    /// Highest slot offset signed in `period`; `None` if none yet.
    pub last_signed: Option<u64>,
}

impl HashKesState {
    /// period (4) || tag (1: 0 = none, 1 = some) || offset (8, zero if none).
    pub const ENCODED_LEN: usize = 13;

    pub fn encode(&self) -> [u8; Self::ENCODED_LEN] {
        let mut out = [0u8; Self::ENCODED_LEN];
        out[..4].copy_from_slice(&self.period.to_le_bytes());
        if let Some(offset) = self.last_signed {
            out[4] = 1;
            out[5..].copy_from_slice(&offset.to_le_bytes());
        }
        out
    }

    /// Decode a checkpoint, rejecting anything that cannot describe a key
    /// with these parameters: parameters no key can have (zero periods or
    /// zero slots per period, issue #343 — with nothing signed there is no
    /// offset for the range check below to catch), wrong length, an unknown
    /// tag, a period the key does not have, an offset outside the period,
    /// or a `some` payload that disagrees with its tag. A corrupt
    /// checkpoint must fail loudly here rather than silently restore a
    /// too-early state.
    pub fn decode(bytes: &[u8], max_periods: u32, slots_per_period: u64) -> Option<Self> {
        if max_periods == 0 || slots_per_period == 0 || bytes.len() != Self::ENCODED_LEN {
            return None;
        }
        let period = u32::from_le_bytes(bytes[..4].try_into().unwrap());
        if period >= max_periods {
            return None;
        }
        let offset = u64::from_le_bytes(bytes[5..].try_into().unwrap());
        let last_signed = match bytes[4] {
            0 if offset == 0 => None,
            1 if offset < slots_per_period => Some(offset),
            _ => return None,
        };
        Some(HashKesState {
            period,
            last_signed,
        })
    }
}

impl Drop for HashKesSecret {
    fn drop(&mut self) {
        self.chain.zeroize();
    }
}

impl ZeroizeOnDrop for HashKesSecret {}

impl HashKesSecret {
    pub fn generate(seed: &Hash, max_periods: u32, slots_per_period: u64) -> Self {
        assert!(max_periods > 0 && slots_per_period > 0);
        // Derivation v2 (issue #277): both tree parameters are bound into
        // the public seed and the secret chain, so one seed under
        // different parameters is an independent key. Under v1 (seed
        // alone) changing `slots_per_period` kept the top tree and public
        // key while changing every bottom root, so a checkpointed restore
        // under drifted parameters had the same top WOTS+ one-time key
        // sign a second root, and public-key identity checks could not
        // see it. v2 keys differ from v1 keys derived from the same seed:
        // prototype research code, no deployed key to migrate (SPEC §4b).
        let mp = max_periods.to_le_bytes();
        let spp = slots_per_period.to_le_bytes();
        let pub_seed: Node = h("tesseract/hkes/v2/pub-seed", &[seed, &mp, &spp])[..N]
            .try_into()
            .unwrap();
        let start = h("tesseract/hkes/v2/chain0", &[seed, &mp, &spp]);
        let mut chain = Zeroizing::new(start);
        let mut leaves = Vec::with_capacity(max_periods as usize);
        for t in 0..max_periods {
            let sec = Zeroizing::new(period_secret(&chain, "top"));
            leaves.push(wots_pk(&sec, &pub_seed, &[0, t as u64, 0]));
            *chain = h("tesseract/hkes/next", &[&*chain]);
        }
        HashKesSecret {
            pub_seed,
            period: 0,
            max_periods,
            slots_per_period,
            chain: start,
            top: Tree::new(&pub_seed, 0, 0, leaves),
            bottom: None,
        }
    }

    pub fn public_key(&self) -> Hash {
        public_key(&self.pub_seed, &self.top.root())
    }

    pub fn period(&self) -> u32 {
        self.period
    }

    /// Whether this key can sign `offset` as the declared public key
    /// under declared tree parameters, checked without evolving it
    /// (issue #349). Depth, not exact equality: a same-depth
    /// truncated lifetime is what [`verify`] intentionally accepts
    /// in range (issue #317), while a different depth signs paths
    /// the verifier refuses on length, and an offset past this
    /// key's own slots would only be refused by `sign`, after the
    /// caller had already evolved the key.
    pub(crate) fn matches_declared(
        &self,
        pk: &Hash,
        max_periods: u32,
        slots_per_period: u64,
        offset: u64,
    ) -> bool {
        &self.public_key() == pk
            && depth(u64::from(self.max_periods)) == depth(u64::from(max_periods))
            && depth(self.slots_per_period) == depth(slots_per_period)
            && offset < self.slots_per_period
    }

    /// Snapshot the signing progress for persistence; see [`HashKesState`].
    pub fn checkpoint(&self) -> HashKesState {
        HashKesState {
            period: self.period,
            last_signed: self
                .bottom
                .as_ref()
                .filter(|b| b.period == self.period)
                .and_then(|b| b.last_signed),
        }
    }

    /// Regenerate a key from `seed` and fast-forward it to a previously
    /// checkpointed state, so a restarted forger cannot re-sign a slot.
    /// Returns None if the state cannot belong to a key with these
    /// parameters (period or offset out of range, or parameters no key
    /// can have). Checked through the checkpoint decoder itself, so this
    /// boundary can never drift from the read one (issue #343: the
    /// hand-written guard here let zero slots per period through when
    /// nothing was signed, and `generate`'s precondition assert panicked
    /// on a path that already carries a refusal channel).
    pub fn restore(
        seed: &Hash,
        max_periods: u32,
        slots_per_period: u64,
        state: &HashKesState,
    ) -> Option<Self> {
        HashKesState::decode(&state.encode(), max_periods, slots_per_period)?;
        let mut key = Self::generate(seed, max_periods, slots_per_period);
        if !key.evolve_to(state.period) {
            return None;
        }
        if let Some(offset) = state.last_signed {
            key.ensure_bottom();
            key.bottom.as_mut().unwrap().last_signed = Some(offset);
        }
        Some(key)
    }

    pub fn evolve(&mut self) -> bool {
        if self.period + 1 >= self.max_periods {
            return false;
        }
        let next = Zeroizing::new(h("tesseract/hkes/next", &[&self.chain]));
        self.chain.zeroize();
        self.chain = *next;
        self.period += 1;
        self.bottom = None;
        true
    }

    /// Evolve forward until `period`. A key can never go backwards, and
    /// a refusal — an earlier period, or one the key does not have —
    /// leaves the key as it was (issue #329: evolving first and
    /// discovering exhaustion afterwards erased every period up to the
    /// last before returning false).
    pub fn evolve_to(&mut self, period: u32) -> bool {
        if period < self.period || period >= self.max_periods {
            return false;
        }
        while self.period < period {
            if !self.evolve() {
                return false;
            }
        }
        self.period == period
    }

    /// Build this period's bottom tree and certify its root with the top key.
    fn ensure_bottom(&mut self) {
        if self
            .bottom
            .as_ref()
            .is_some_and(|b| b.period == self.period)
        {
            return;
        }
        let t = self.period as u64;
        let sec = Zeroizing::new(period_secret(&self.chain, "bottom"));
        let leaves = (0..self.slots_per_period)
            .map(|j| wots_pk(&sec, &self.pub_seed, &[1, t, j]))
            .collect();
        let tree = Tree::new(&self.pub_seed, 1, t, leaves);
        let top_sec = Zeroizing::new(period_secret(&self.chain, "top"));
        let msg = root_digest(&self.pub_seed, self.period, &tree.root());
        let top_sig = wots_sign(&top_sec, &self.pub_seed, &[0, t, 0], &msg);
        self.bottom = Some(Bottom {
            period: self.period,
            tree,
            top_sig,
            last_signed: None,
        });
    }

    /// Sign `msg` for slot `offset` within the current period. Returns None if
    /// that slot (or a later one) was already signed: a WOTS+ key must never
    /// sign twice.
    pub fn sign(&mut self, offset: u64, msg: &[u8]) -> Option<HashKesSignature> {
        if offset >= self.slots_per_period {
            return None;
        }
        // The bottom tree is in memory, so a signable offset fits
        // `usize`; refuse rather than truncate where it would not
        // (issue #327).
        let Ok(offset_idx) = usize::try_from(offset) else {
            return None;
        };
        self.ensure_bottom();
        let t = self.period as u64;
        let sec = Zeroizing::new(period_secret(&self.chain, "bottom"));
        let ps = self.pub_seed;
        let period = self.period;
        let b = self.bottom.as_mut().unwrap();
        if b.last_signed.is_some_and(|l| offset <= l) {
            return None;
        }
        b.last_signed = Some(offset);
        let d = header_digest(&ps, period, offset, msg);
        Some(HashKesSignature {
            period,
            offset,
            pub_seed: ps,
            wots: wots_sign(&sec, &ps, &[1, t, offset], &d),
            bottom_path: b.tree.path(offset_idx),
            top_wots: b.top_sig.clone(),
            top_path: self.top.path(period as usize),
        })
    }
}

pub fn verify(
    pk: &Hash,
    max_periods: u32,
    slots_per_period: u64,
    period: u32,
    offset: u64,
    msg: &[u8],
    s: &HashKesSignature,
) -> bool {
    verify_and_anchor(pk, max_periods, slots_per_period, period, offset, msg, s).is_some()
}

/// Verify a full hash-KES signature and return the period anchor it
/// proves: the bottom root its slot signature hangs from, certified by the
/// top one-time key under `pk`. A full signature carries everything an
/// anchor does (SPEC §7b), so a header that has no anchor on chain can bring
/// its own (`ledger.rs`, self-anchoring headers).
pub fn verify_and_anchor(
    pk: &Hash,
    max_periods: u32,
    slots_per_period: u64,
    period: u32,
    offset: u64,
    msg: &[u8],
    s: &HashKesSignature,
) -> Option<PeriodAnchor> {
    // Depth is not lifetime (issue #317): 5 and 8 periods share
    // depth 3, so without this bound an 8-period key's period-7
    // signature satisfied a 5-period verifier, while verify_anchor
    // refused the anchor it proved.
    if period >= max_periods
        || s.period != period
        || s.offset != offset
        || offset >= slots_per_period
        || s.top_path.len() != depth(max_periods as u64)
        || s.bottom_path.len() != depth(slots_per_period)
    {
        return None;
    }
    let ps = &s.pub_seed;
    let t = period as u64;
    let d = header_digest(ps, period, offset, msg);
    let leaf = wots_pk_from_sig(&s.wots, ps, &[1, t, offset], &d)?;
    let bottom_root = root_from_path(ps, 1, t, leaf, offset, &s.bottom_path);
    let rd = root_digest(ps, period, &bottom_root);
    let top_leaf = wots_pk_from_sig(&s.top_wots, ps, &[0, t, 0], &rd)?;
    let top_root = root_from_path(ps, 0, 0, top_leaf, u64::from(period), &s.top_path);
    (&public_key(ps, &top_root) == pk).then(|| PeriodAnchor {
        period,
        pub_seed: s.pub_seed,
        bottom_root,
        top_wots: s.top_wots.clone(),
        top_path: s.top_path.clone(),
    })
}

/// The per-signature verification primitive of a hash-KES header: the
/// header digest plus [`wots_pk_from_sig`] on the slot's WOTS+ signature.
///
/// Exposed for benchmarking (issue #57): [`verify`] calls this once for the
/// bottom WOTS+ key and once for the top one. Returns the recovered leaf
/// public key, or `None` on a malformed signature. Signing and verification
/// semantics are unchanged.
pub fn wots_pk_from_sig_for_msg(
    ps: &Node,
    period: u32,
    offset: u64,
    msg: &[u8],
    sig: &[Node],
) -> Option<Node> {
    let d = header_digest(ps, period, offset, msg);
    wots_pk_from_sig(sig, ps, &[1, period as u64, offset], &d)
}

// ------------------------------------------------------- period anchors

/// The per-period half of a hash-KES signature: the period's bottom root,
/// certified by the top WOTS+ key and its path to the public key.
///
/// It is identical in every signature a key makes within one period, so a
/// protocol that signs many times per period (committee votes) can publish
/// it once and send only the [`SlotSig`] half with each signature.
/// `verify_anchor` followed by `verify_slot` checks exactly what `verify`
/// checks for the full signature.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PeriodAnchor {
    pub period: u32,
    pub pub_seed: Node,
    pub bottom_root: Node,
    pub top_wots: Vec<Node>,
    pub top_path: Vec<Node>,
}

impl PeriodAnchor {
    /// Append the wire form. `None`, appending nothing, when a node
    /// count is past its one-byte field (issue #435).
    pub fn encode(&self, out: &mut Vec<u8>) -> Option<()> {
        self.fits_fixed_widths().then(|| self.encode_unchecked(out))
    }

    /// Whether both node counts fit their one-byte fields
    /// (issues #435, #447). Params-independent: the canonical
    /// depth and period stay the decoder's checks.
    pub(crate) fn fits_fixed_widths(&self) -> bool {
        counts_fit(&[&self.top_wots, &self.top_path])
    }

    /// The total, truncating form, kept only for an anchor inside
    /// `Registration::encode` / `encode_body`, whose bytes are a
    /// body-hash input. Issue #435 names that path open, with the
    /// standalone-registration path that reuses it; this keeps
    /// its bytes identical. The genesis envelope is not a hash
    /// input and refuses first (issue #447).
    pub(crate) fn encode_unchecked(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.period.to_le_bytes());
        out.extend_from_slice(&self.pub_seed);
        out.extend_from_slice(&self.bottom_root);
        for part in [&self.top_wots, &self.top_path] {
            out.push(part.len() as u8);
            for n in part.iter() {
                out.extend_from_slice(n);
            }
        }
    }

    pub fn encoded_len(&self) -> usize {
        4 + N + N + parts_len(&[&self.top_wots, &self.top_path])
    }
}

/// The per-slot half of a hash-KES signature: the slot's WOTS+ signature
/// and its path to the period's bottom root. The slot offset is not sent;
/// the verifier derives it from the slot or round being checked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotSig {
    pub wots: Vec<Node>,
    pub bottom_path: Vec<Node>,
}

impl SlotSig {
    /// Append the wire form. `None`, appending nothing, when a node
    /// count is past its one-byte field (issue #435).
    pub fn encode(&self, out: &mut Vec<u8>) -> Option<()> {
        self.fits_fixed_widths().then(|| self.encode_unchecked(out))
    }

    /// Whether both node counts fit their one-byte fields
    /// (issues #435, #439).
    pub(crate) fn fits_fixed_widths(&self) -> bool {
        counts_fit(&[&self.wots, &self.bottom_path])
    }

    /// The total, truncating form for the header hash path; see
    /// [`HashKesSignature::encode_unchecked`].
    pub(crate) fn encode_unchecked(&self, out: &mut Vec<u8>) {
        for part in [&self.wots, &self.bottom_path] {
            out.push(part.len() as u8);
            for n in part.iter() {
                out.extend_from_slice(n);
            }
        }
    }

    pub fn encoded_len(&self) -> usize {
        parts_len(&[&self.wots, &self.bottom_path])
    }
}

impl HashKesSignature {
    /// The per-slot half of this signature.
    pub fn slot_part(&self) -> SlotSig {
        SlotSig {
            wots: self.wots.clone(),
            bottom_path: self.bottom_path.clone(),
        }
    }
}

impl HashKesSecret {
    /// The anchor for the current period. Building it signs nothing new:
    /// the top key certified this period's root once, when the bottom tree
    /// was built, and the anchor only republishes that certificate.
    pub fn anchor(&mut self) -> PeriodAnchor {
        self.ensure_bottom();
        let b = self.bottom.as_ref().unwrap();
        PeriodAnchor {
            period: self.period,
            pub_seed: self.pub_seed,
            bottom_root: b.tree.root(),
            top_wots: b.top_sig.clone(),
            top_path: self.top.path(self.period as usize),
        }
    }
}

impl HashKesSecret {
    /// The anchor for `period`, the current one or a later one, computed
    /// without evolving the key: a pool registers next period's anchor
    /// ahead of time, so its first header in the period can be checked.
    /// The top one-time key of `period` signs the same root it will sign
    /// when the key reaches that period (signing is deterministic), so this
    /// is not a second use of it. Costs one bottom-tree build.
    pub fn anchor_at(&self, period: u32) -> Option<PeriodAnchor> {
        if period < self.period || period >= self.max_periods {
            return None;
        }
        if period == self.period {
            if let Some(b) = self.bottom.as_ref().filter(|b| b.period == period) {
                return Some(PeriodAnchor {
                    period,
                    pub_seed: self.pub_seed,
                    bottom_root: b.tree.root(),
                    top_wots: b.top_sig.clone(),
                    top_path: self.top.path(period as usize),
                });
            }
        }
        let mut chain = Zeroizing::new(self.chain);
        for _ in self.period..period {
            *chain = h("tesseract/hkes/next", &[&*chain]);
        }
        let t = period as u64;
        let sec = Zeroizing::new(period_secret(&chain, "bottom"));
        let leaves = (0..self.slots_per_period)
            .map(|j| wots_pk(&sec, &self.pub_seed, &[1, t, j]))
            .collect();
        let root = Tree::new(&self.pub_seed, 1, t, leaves).root();
        let top_sec = Zeroizing::new(period_secret(&chain, "top"));
        let msg = root_digest(&self.pub_seed, period, &root);
        Some(PeriodAnchor {
            period,
            pub_seed: self.pub_seed,
            bottom_root: root,
            top_wots: wots_sign(&top_sec, &self.pub_seed, &[0, t, 0], &msg),
            top_path: self.top.path(period as usize),
        })
    }
}

/// Check that `a` certifies its bottom root under public key `pk`.
pub fn verify_anchor(pk: &Hash, max_periods: u32, a: &PeriodAnchor) -> bool {
    if a.period >= max_periods || a.top_path.len() != depth(max_periods as u64) {
        return false;
    }
    let ps = &a.pub_seed;
    let rd = root_digest(ps, a.period, &a.bottom_root);
    let Some(top_leaf) = wots_pk_from_sig(&a.top_wots, ps, &[0, a.period as u64, 0], &rd) else {
        return false;
    };
    let top_root = root_from_path(ps, 0, 0, top_leaf, u64::from(a.period), &a.top_path);
    &public_key(ps, &top_root) == pk
}

/// Check a slot signature against an anchor the caller has already checked
/// with [`verify_anchor`]. The anchor must be for `period`.
pub fn verify_slot(
    a: &PeriodAnchor,
    slots_per_period: u64,
    period: u32,
    offset: u64,
    msg: &[u8],
    s: &SlotSig,
) -> bool {
    if a.period != period
        || offset >= slots_per_period
        || s.bottom_path.len() != depth(slots_per_period)
    {
        return false;
    }
    let ps = &a.pub_seed;
    let d = header_digest(ps, period, offset, msg);
    let Some(leaf) = wots_pk_from_sig(&s.wots, ps, &[1, period as u64, offset], &d) else {
        return false;
    };
    root_from_path(ps, 1, period as u64, leaf, offset, &s.bottom_path) == a.bottom_root
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Exact bytes pinned for derivation v2 (issue #277, which bound the
    /// tree parameters into the key and so changed every key derived from
    /// a seed; the encoding and its length did not change). Originally
    /// pinned before WOTS+ moved to `wots.rs`.
    #[test]
    fn keys_and_signatures_are_pinned() {
        use crate::hash::hex;
        let mut k = HashKesSecret::generate(&[5; 32], 4, 10);
        assert_eq!(
            hex(&k.public_key()),
            "d68ecf7f681fbd29ac5e63ae03ca60f280569ad5a7f2688307a0d7f5fd77f2bc"
        );
        let digest = |s: HashKesSignature| {
            let mut v = Vec::new();
            s.encode(&mut v).unwrap();
            assert_eq!(v.len(), 1244);
            hex(&h("pin", &[&v]))
        };
        assert_eq!(
            digest(k.sign(3, b"pin").unwrap()),
            "71dbc0665919a52ad614ad5e097312cc7c607d5ee86e68e4b83b8ddc5ca27b91"
        );
        k.evolve_to(2);
        assert_eq!(
            digest(k.sign(9, b"pin2").unwrap()),
            "6d8090847639aa097c0c5b746185f3ef82070941728591ebd9863663f97dba5d"
        );
    }

    #[test]
    fn sign_verify_across_slots_and_periods() {
        let mut k = HashKesSecret::generate(&[5; 32], 4, 10);
        let pk = k.public_key();
        for p in 0..4 {
            for j in [0u64, 3, 9] {
                let s = k.sign(j, b"header").unwrap();
                assert!(verify(&pk, 4, 10, p, j, b"header", &s));
                assert!(!verify(&pk, 4, 10, p, j, b"other", &s));
                assert!(!verify(&pk, 4, 10, p, (j + 1) % 10, b"header", &s));
            }
            k.evolve();
        }
    }

    #[test]
    fn refuses_to_reuse_a_one_time_key() {
        let mut k = HashKesSecret::generate(&[5; 32], 2, 8);
        assert!(k.sign(3, b"a").is_some());
        assert!(k.sign(3, b"b").is_none());
        assert!(k.sign(2, b"b").is_none());
        assert!(k.sign(4, b"b").is_some());
    }

    #[test]
    fn evolved_key_cannot_go_back() {
        let mut k = HashKesSecret::generate(&[5; 32], 4, 8);
        let pk = k.public_key();
        assert!(k.evolve_to(2));
        let s = k.sign(1, b"h").unwrap();
        let mut forged = s.clone();
        forged.period = 1;
        assert!(!verify(&pk, 4, 8, 1, 1, b"h", &forged));
        assert!(!k.evolve_to(1));
    }

    /// Issue #277: key identity must bind both tree parameters. Before
    /// derivation v2, restoring this checkpoint with 16 slots per period
    /// kept the public key and pub_seed, and the same top WOTS+ one-time
    /// key signed a second, different bottom root (32 of 35 chains
    /// differed in the issue's probe).
    #[test]
    fn different_parameters_are_independent_keys() {
        let seed = [7; 32];
        let mut k = HashKesSecret::generate(&seed, 4, 8);
        let pk = k.public_key();
        let s8 = k.sign(1, b"a").unwrap();
        let state = k.checkpoint();
        // Same parameters: the same key, as restore requires.
        let same = HashKesSecret::restore(&seed, 4, 8, &state).unwrap();
        assert_eq!(same.public_key(), pk);
        // Different slots_per_period: an independent key, so every
        // public-key identity check (checkpoint, anchor, FFI) fails
        // closed instead of validating a reused top one-time key.
        let mut r = HashKesSecret::restore(&seed, 4, 16, &state).unwrap();
        assert_ne!(r.public_key(), pk);
        assert_ne!(r.pub_seed, k.pub_seed);
        let s16 = r.sign(2, b"b").unwrap();
        assert!(verify(&r.public_key(), 4, 16, 0, 2, b"b", &s16));
        assert!(!verify(&pk, 4, 16, 0, 2, b"b", &s16));
        assert!(verify(&pk, 4, 8, 0, 1, b"a", &s8));
        // Different max_periods is likewise a different key (the pub_seed
        // assertion pins the binding itself, not just the tree shape).
        assert_ne!(HashKesSecret::generate(&seed, 8, 8).public_key(), pk);
        assert_ne!(HashKesSecret::generate(&seed, 8, 8).pub_seed, k.pub_seed);
    }

    #[test]
    fn restored_key_refuses_slots_signed_before_the_restart() {
        let seed = [7; 32];
        let mut k = HashKesSecret::generate(&seed, 4, 10);
        let pk = k.public_key();
        assert!(k.sign(0, b"a").is_some());
        assert!(k.sign(3, b"b").is_some());
        let state = k.checkpoint();
        assert_eq!(
            state,
            HashKesState {
                period: 0,
                last_signed: Some(3)
            }
        );
        // Simulate a restart: a fresh key from the seed alone would re-sign
        // slot 3; the restored one must not.
        let mut r = HashKesSecret::restore(&seed, 4, 10, &state).unwrap();
        assert_eq!(r.public_key(), pk);
        assert!(r.sign(3, b"b").is_none());
        assert!(r.sign(2, b"b").is_none());
        let s = r.sign(4, b"c").unwrap();
        assert!(verify(&pk, 4, 10, 0, 4, b"c", &s));
    }

    #[test]
    fn checkpoint_survives_evolution_and_encoding() {
        let seed = [9; 32];
        let mut k = HashKesSecret::generate(&seed, 4, 10);
        assert!(k.sign(5, b"a").is_some());
        assert!(k.evolve_to(2));
        // Nothing signed in period 2 yet: the checkpoint must not carry
        // period 0's last_signed forward.
        let fresh = k.checkpoint();
        assert_eq!(
            fresh,
            HashKesState {
                period: 2,
                last_signed: None
            }
        );
        assert!(k.sign(1, b"b").is_some());
        let state = k.checkpoint();
        let bytes = state.encode();
        let decoded = HashKesState::decode(&bytes, 4, 10).unwrap();
        assert_eq!(decoded, state);
        let mut r = HashKesSecret::restore(&seed, 4, 10, &decoded).unwrap();
        assert_eq!(r.period(), 2);
        assert!(r.sign(1, b"b").is_none());
        assert!(r.sign(2, b"c").is_some());
    }

    #[test]
    fn corrupt_or_out_of_range_checkpoints_are_rejected() {
        let seed = [3; 32];
        let good = HashKesState {
            period: 1,
            last_signed: Some(4),
        };
        let bytes = good.encode();
        assert!(HashKesState::decode(&bytes[..12], 4, 10).is_none());
        let mut bad_tag = bytes;
        bad_tag[4] = 2;
        assert!(HashKesState::decode(&bad_tag, 4, 10).is_none());
        // Tag says none but the offset field is nonzero.
        let mut bad_none = bytes;
        bad_none[4] = 0;
        assert!(HashKesState::decode(&bad_none, 4, 10).is_none());
        // Period / offset outside the key's parameters, via decode and restore.
        let bad_period = HashKesState {
            period: 4,
            last_signed: None,
        };
        assert!(HashKesState::decode(&bad_period.encode(), 4, 10).is_none());
        assert!(HashKesSecret::restore(&seed, 4, 10, &bad_period).is_none());
        let bad_offset = HashKesState {
            period: 0,
            last_signed: Some(10),
        };
        assert!(HashKesState::decode(&bad_offset.encode(), 4, 10).is_none());
        assert!(HashKesSecret::restore(&seed, 4, 10, &bad_offset).is_none());
    }

    #[test]
    fn tampered_signature_rejected() {
        let mut k = HashKesSecret::generate(&[5; 32], 2, 8);
        let pk = k.public_key();
        let s = k.sign(0, b"h").unwrap();
        for part in 0..4 {
            let mut f = s.clone();
            let v = match part {
                0 => &mut f.wots,
                1 => &mut f.bottom_path,
                2 => &mut f.top_wots,
                _ => &mut f.top_path,
            };
            v[0][0] ^= 1;
            assert!(!verify(&pk, 2, 8, 0, 0, b"h", &f));
        }
    }

    #[test]
    fn anchor_plus_slot_equals_full_verification() {
        let mut k = HashKesSecret::generate(&[9; 32], 4, 8);
        let pk = k.public_key();
        let other = HashKesSecret::generate(&[8; 32], 4, 8).public_key();
        for p in 0..3u32 {
            assert!(k.evolve_to(p));
            let a = k.anchor();
            assert!(verify_anchor(&pk, 4, &a));
            assert!(!verify_anchor(&other, 4, &a), "anchor bound to its key");
            for j in [0u64, 5] {
                let s = k.sign(j, b"vote").unwrap();
                let slot = s.slot_part();
                assert!(verify(&pk, 4, 8, p, j, b"vote", &s));
                assert!(verify_slot(&a, 8, p, j, b"vote", &slot));
                assert!(!verify_slot(&a, 8, p, j, b"other", &slot), "message bound");
                assert!(
                    !verify_slot(&a, 8, p, j + 1, b"vote", &slot),
                    "offset bound"
                );
                assert!(
                    !verify_slot(&a, 8, p + 1, j, b"vote", &slot),
                    "period bound"
                );
            }
            // The anchor is the same no matter how many slots were signed.
            assert_eq!(k.anchor(), a);
        }
    }

    #[test]
    fn tampered_anchor_fails() {
        let mut k = HashKesSecret::generate(&[9; 32], 4, 8);
        let pk = k.public_key();
        let a = k.anchor();
        let mut t = a.clone();
        t.bottom_root[0] ^= 1;
        assert!(!verify_anchor(&pk, 4, &t), "root swapped");
        let mut t = a.clone();
        t.period = 1;
        assert!(!verify_anchor(&pk, 4, &t), "relabelled period");
        let mut t = a.clone();
        t.top_path.pop();
        assert!(!verify_anchor(&pk, 4, &t), "short path");
        // A slot signature checked against a forged root fails even if the
        // forged anchor were accepted.
        let s = k.sign(2, b"m").unwrap().slot_part();
        let mut fake = a.clone();
        fake.bottom_root = [0; N];
        assert!(!verify_slot(&fake, 8, 0, 2, b"m", &s));
    }
}
