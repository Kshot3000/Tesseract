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

pub const N: usize = 16;
const W: u32 = 16;
const LEN1: usize = 32; // 128-bit digest in base 16
const LEN2: usize = 3; // checksum digits: max 32 * 15 = 480 < 16^3
pub const LEN: usize = LEN1 + LEN2;

pub type Node = [u8; N];

/// Tweakable hash: domain tag, public seed and a structured address, truncated to n bytes.
fn th(tag: &str, pub_seed: &Node, addr: &[u64], data: &[&[u8]]) -> Node {
    let mut a = Vec::with_capacity(addr.len() * 8);
    for x in addr {
        a.extend_from_slice(&x.to_le_bytes());
    }
    let mut parts: Vec<&[u8]> = vec![pub_seed, &a];
    parts.extend_from_slice(data);
    h(tag, &parts)[..N].try_into().unwrap()
}

// ---------------------------------------------------------------- WOTS+

// Address layout: [layer, period, key index, chain, step]. Layer 0 = top, 1 = bottom.

fn wots_sk(secret: &Hash, addr: &[u64; 3], i: usize) -> Node {
    let a = [addr[0], addr[1], addr[2], i as u64];
    let mut b = Vec::with_capacity(32);
    for x in a {
        b.extend_from_slice(&x.to_le_bytes());
    }
    h("tesseract/hkes/wots-sk", &[secret, &b])[..N]
        .try_into()
        .unwrap()
}

fn chain(x: Node, start: u32, steps: u32, ps: &Node, addr: &[u64; 3], i: usize) -> Node {
    let mut x = x;
    for j in start..start + steps {
        x = th(
            "tesseract/hkes/f",
            ps,
            &[addr[0], addr[1], addr[2], i as u64, j as u64],
            &[&x],
        );
    }
    x
}

fn digits(msg: &Node) -> [u32; LEN] {
    let mut d = [0u32; LEN];
    for (k, byte) in msg.iter().enumerate() {
        d[2 * k] = (byte >> 4) as u32;
        d[2 * k + 1] = (byte & 15) as u32;
    }
    let csum: u32 = d[..LEN1].iter().map(|x| W - 1 - x).sum();
    d[LEN1] = (csum >> 8) & 15;
    d[LEN1 + 1] = (csum >> 4) & 15;
    d[LEN1 + 2] = csum & 15;
    d
}

fn wots_compress(ends: &[Node; LEN], ps: &Node, addr: &[u64; 3]) -> Node {
    let flat: Vec<u8> = ends.iter().flatten().copied().collect();
    th("tesseract/hkes/wots-pk", ps, addr, &[&flat])
}

fn wots_pk(secret: &Hash, ps: &Node, addr: &[u64; 3]) -> Node {
    let ends: [Node; LEN] =
        std::array::from_fn(|i| chain(wots_sk(secret, addr, i), 0, W - 1, ps, addr, i));
    wots_compress(&ends, ps, addr)
}

fn wots_sign(secret: &Hash, ps: &Node, addr: &[u64; 3], msg: &Node) -> Vec<Node> {
    let d = digits(msg);
    (0..LEN)
        .map(|i| chain(wots_sk(secret, addr, i), 0, d[i], ps, addr, i))
        .collect()
}

fn wots_pk_from_sig(sig: &[Node], ps: &Node, addr: &[u64; 3], msg: &Node) -> Option<Node> {
    if sig.len() != LEN {
        return None;
    }
    let d = digits(msg);
    let ends: [Node; LEN] = std::array::from_fn(|i| chain(sig[i], d[i], W - 1 - d[i], ps, addr, i));
    Some(wots_compress(&ends, ps, addr))
}

// ---------------------------------------------------------------- Merkle (n-byte)

fn node(
    ps: &Node,
    layer: u64,
    period: u64,
    level: usize,
    index: usize,
    l: &Node,
    r: &Node,
) -> Node {
    th(
        "tesseract/hkes/node",
        ps,
        &[layer, period, level as u64, index as u64],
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
                .map(|k| node(ps, layer, period, lvl, k, &prev[2 * k], &prev[2 * k + 1]))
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
    index: usize,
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

fn depth(n: u64) -> usize {
    n.next_power_of_two().trailing_zeros() as usize
}

fn period_secret(chain: &Hash, layer: &str) -> Hash {
    h("tesseract/hkes/period-secret", &[chain, layer.as_bytes()])
}

fn header_digest(ps: &Node, period: u32, offset: u64, msg: &[u8]) -> Node {
    th("tesseract/hkes/msg", ps, &[period as u64, offset], &[msg])
}

fn root_digest(ps: &Node, period: u32, root: &Node) -> Node {
    th("tesseract/hkes/root-msg", ps, &[period as u64], &[root])
}

pub fn public_key(ps: &Node, top_root: &Node) -> Hash {
    h("tesseract/hkes/pk", &[ps, top_root])
}

// ---------------------------------------------------------------- keys

struct Bottom {
    period: u32,
    tree: Tree,
    top_sig: Vec<Node>,
    /// Highest slot offset already signed in this period.
    last_signed: Option<u64>,
}

pub struct HashKesSecret {
    pub_seed: Node,
    period: u32,
    max_periods: u32,
    slots_per_period: u64,
    chain: Hash,
    top: Tree,
    bottom: Option<Bottom>,
}

/// Per-header KES signature (SPEC §4b). Only the bottom part rides in the
/// header: the top WOTS+ signature over the bottom root and the top Merkle
/// path are constant for the whole period, so they are registered once per
/// period on chain as [`TopMaterial`] and looked up at validation time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HashKesSignature {
    pub period: u32,
    pub offset: u64,
    pub pub_seed: Node,
    pub wots: Vec<Node>,
    pub bottom_path: Vec<Node>,
}

impl HashKesSignature {
    pub fn encode(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.period.to_le_bytes());
        out.extend_from_slice(&(self.offset as u32).to_le_bytes());
        out.extend_from_slice(&self.pub_seed);
        for part in [&self.wots, &self.bottom_path] {
            out.push(part.len() as u8);
            for n in part.iter() {
                out.extend_from_slice(n);
            }
        }
    }
}

/// The part of the KES signature that is constant for a whole period: the top
/// WOTS+ signature over the period's bottom root, and the top Merkle path.
/// Registered once per period on chain (SPEC §12) so every header of the
/// period can omit it. `period` is relative to the KES key's start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TopMaterial {
    pub period: u32,
    pub pub_seed: Node,
    pub bottom_root: Node,
    pub top_wots: Vec<Node>,
    pub top_path: Vec<Node>,
}

impl TopMaterial {
    /// period (4) || pub_seed (16) || bottom_root (16) || top_wots
    /// (1 + 35·16) || top_path (1 + d·16), d = depth(max_periods).
    pub fn encode(&self, out: &mut Vec<u8>) {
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

    /// Check this material binds `bottom_root` for `period` under KES public
    /// key `pk`: the top signature recomputes to the top tree's leaf for the
    /// period and the path climbs it to the key's root.
    pub fn verify(&self, pk: &Hash) -> bool {
        let t = self.period as u64;
        let rd = root_digest(&self.pub_seed, self.period, &self.bottom_root);
        let Some(top_leaf) = wots_pk_from_sig(&self.top_wots, &self.pub_seed, &[0, t, 0], &rd)
        else {
            return false;
        };
        let top_root = root_from_path(
            &self.pub_seed,
            0,
            0,
            top_leaf,
            self.period as usize,
            &self.top_path,
        );
        public_key(&self.pub_seed, &top_root) == *pk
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
    /// with these parameters: wrong length, an unknown tag, a period the key
    /// does not have, an offset outside the period, or a `some` payload that
    /// disagrees with its tag. A corrupt checkpoint must fail loudly here
    /// rather than silently restore a too-early state.
    pub fn decode(bytes: &[u8], max_periods: u32, slots_per_period: u64) -> Option<Self> {
        if bytes.len() != Self::ENCODED_LEN {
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

impl HashKesSecret {
    pub fn generate(seed: &Hash, max_periods: u32, slots_per_period: u64) -> Self {
        assert!(max_periods > 0 && slots_per_period > 0);
        let pub_seed: Node = h("tesseract/hkes/pub-seed", &[seed])[..N]
            .try_into()
            .unwrap();
        let start = h("tesseract/hkes/chain0", &[seed]);
        let mut chain = start;
        let mut leaves = Vec::with_capacity(max_periods as usize);
        for t in 0..max_periods {
            let sec = period_secret(&chain, "top");
            leaves.push(wots_pk(&sec, &pub_seed, &[0, t as u64, 0]));
            chain = h("tesseract/hkes/next", &[&chain]);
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
    /// parameters (period or offset out of range).
    pub fn restore(
        seed: &Hash,
        max_periods: u32,
        slots_per_period: u64,
        state: &HashKesState,
    ) -> Option<Self> {
        if state.period >= max_periods || state.last_signed.is_some_and(|o| o >= slots_per_period) {
            return None;
        }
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
        self.chain = h("tesseract/hkes/next", &[&self.chain]);
        self.period += 1;
        self.bottom = None;
        true
    }

    pub fn evolve_to(&mut self, period: u32) -> bool {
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
        let sec = period_secret(&self.chain, "bottom");
        let leaves = (0..self.slots_per_period)
            .map(|j| wots_pk(&sec, &self.pub_seed, &[1, t, j]))
            .collect();
        let tree = Tree::new(&self.pub_seed, 1, t, leaves);
        let top_sec = period_secret(&self.chain, "top");
        let msg = root_digest(&self.pub_seed, self.period, &tree.root());
        let top_sig = wots_sign(&top_sec, &self.pub_seed, &[0, t, 0], &msg);
        self.bottom = Some(Bottom {
            period: self.period,
            tree,
            top_sig,
            last_signed: None,
        });
    }

    /// The top material for period `period`: the bottom tree's root, the top
    /// WOTS+ signature over it, and the top Merkle path (SPEC §4b). This is
    /// what the pool registers on chain once per period; building it also
    /// builds the period's bottom tree, which is what makes the period
    /// signable. Returns None for a period the key does not have.
    pub fn top_material(&mut self, period: u32) -> Option<TopMaterial> {
        if period >= self.max_periods || !self.evolve_to(period) {
            return None;
        }
        self.ensure_bottom();
        let b = self.bottom.as_ref().unwrap();
        Some(TopMaterial {
            period: self.period,
            pub_seed: self.pub_seed,
            bottom_root: b.tree.root(),
            top_wots: b.top_sig.clone(),
            top_path: self.top.path(self.period as usize),
        })
    }

    /// Build the top material for `period` without advancing the signing
    /// state (SPEC §4b/§12).
    ///
    /// [`Self::top_material`] evolves the key to `period`, which is right
    /// when the pool is about to sign in that period — but a pool that must
    /// *pre-register* the next period's material while it is still signing
    /// the current one cannot evolve: the key cannot go backwards, so
    /// evolving to the next period would leave every current-period header
    /// unsigned. This derives the period's chain secret locally and builds
    /// its material, leaving the signing state untouched. The bottom tree
    /// is built fresh, not cached: it is deterministic, so the signing
    /// build later reproduces the same tree.
    ///
    /// Returns None for a period the key does not have — one before the
    /// key's current period or at/after `max_periods`.
    pub fn top_material_ahead(&self, period: u32) -> Option<TopMaterial> {
        if period >= self.max_periods || period < self.period {
            return None;
        }
        if period == self.period {
            if let Some(b) = self.bottom.as_ref() {
                return Some(TopMaterial {
                    period,
                    pub_seed: self.pub_seed,
                    bottom_root: b.tree.root(),
                    top_wots: b.top_sig.clone(),
                    top_path: self.top.path(period as usize),
                });
            }
        }
        let mut chain = self.chain;
        for _ in self.period..period {
            chain = h("tesseract/hkes/next", &[&chain]);
        }
        let t = period as u64;
        let sec = period_secret(&chain, "bottom");
        let leaves = (0..self.slots_per_period)
            .map(|j| wots_pk(&sec, &self.pub_seed, &[1, t, j]))
            .collect();
        let tree = Tree::new(&self.pub_seed, 1, t, leaves);
        let top_sec = period_secret(&chain, "top");
        let msg = root_digest(&self.pub_seed, period, &tree.root());
        let top_sig = wots_sign(&top_sec, &self.pub_seed, &[0, t, 0], &msg);
        Some(TopMaterial {
            period,
            pub_seed: self.pub_seed,
            bottom_root: tree.root(),
            top_wots: top_sig,
            top_path: self.top.path(period as usize),
        })
    }

    /// Sign `msg` for slot `offset` within the current period. Returns None if
    /// that slot (or a later one) was already signed: a WOTS+ key must never
    /// sign twice.
    pub fn sign(&mut self, offset: u64, msg: &[u8]) -> Option<HashKesSignature> {
        if offset >= self.slots_per_period {
            return None;
        }
        self.ensure_bottom();
        let t = self.period as u64;
        let sec = period_secret(&self.chain, "bottom");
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
            bottom_path: b.tree.path(offset as usize),
        })
    }
}

/// Verify a per-header KES signature (SPEC §4b) against the registered
/// [`TopMaterial`] for the header's period. `pk` is the pool's KES public key
/// from its opcert; `period`/`offset` are relative to the key's start, as in
/// the signature and the material.
#[allow(clippy::too_many_arguments)]
pub fn verify(
    pk: &Hash,
    max_periods: u32,
    slots_per_period: u64,
    period: u32,
    offset: u64,
    msg: &[u8],
    s: &HashKesSignature,
    top: &TopMaterial,
) -> bool {
    if s.period != period
        || s.offset != offset
        || offset >= slots_per_period
        || top.period != period
        || s.pub_seed != top.pub_seed
        || top.top_path.len() != depth(max_periods as u64)
        || s.bottom_path.len() != depth(slots_per_period)
    {
        return false;
    }
    let ps = &s.pub_seed;
    let t = period as u64;
    let d = header_digest(ps, period, offset, msg);
    let Some(leaf) = wots_pk_from_sig(&s.wots, ps, &[1, t, offset], &d) else {
        return false;
    };
    let bottom_root = root_from_path(ps, 1, t, leaf, offset as usize, &s.bottom_path);
    bottom_root == top.bottom_root && top.verify(pk)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sign_verify_across_slots_and_periods() {
        let mut k = HashKesSecret::generate(&[5; 32], 4, 10);
        let pk = k.public_key();
        for p in 0..4 {
            let top = k.top_material(p).unwrap();
            for j in [0u64, 3, 9] {
                let s = k.sign(j, b"header").unwrap();
                assert!(verify(&pk, 4, 10, p, j, b"header", &s, &top));
                assert!(!verify(&pk, 4, 10, p, j, b"other", &s, &top));
                assert!(!verify(&pk, 4, 10, p, (j + 1) % 10, b"header", &s, &top));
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
        let top = k.top_material(2).unwrap();
        let s = k.sign(1, b"h").unwrap();
        let mut forged = s.clone();
        forged.period = 1;
        assert!(!verify(&pk, 4, 8, 1, 1, b"h", &forged, &top));
        assert!(!k.evolve_to(1));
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
        let top = r.top_material(0).unwrap();
        assert!(verify(&pk, 4, 10, 0, 4, b"c", &s, &top));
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
        let top = k.top_material(0).unwrap();
        let s = k.sign(0, b"h").unwrap();
        for part in 0..2 {
            let mut f = s.clone();
            let v = match part {
                0 => &mut f.wots,
                _ => &mut f.bottom_path,
            };
            v[0][0] ^= 1;
            assert!(!verify(&pk, 2, 8, 0, 0, b"h", &f, &top));
        }
        // A tampered top material is rejected too.
        let mut bad_top = top.clone();
        bad_top.top_wots[0][0] ^= 1;
        assert!(!verify(&pk, 2, 8, 0, 0, b"h", &s, &bad_top));
        let mut bad_top2 = top.clone();
        bad_top2.bottom_root[0] ^= 1;
        assert!(!verify(&pk, 2, 8, 0, 0, b"h", &s, &bad_top2));
    }
}
