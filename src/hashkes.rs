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

impl HashKesSignature {
    pub fn encode(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.period.to_le_bytes());
        out.extend_from_slice(&(self.offset as u32).to_le_bytes());
        out.extend_from_slice(&self.pub_seed);
        for part in [
            &self.wots,
            &self.bottom_path,
            &self.top_wots,
            &self.top_path,
        ] {
            out.push(part.len() as u8);
            for n in part.iter() {
                out.extend_from_slice(n);
            }
        }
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
    if s.period != period
        || s.offset != offset
        || offset >= slots_per_period
        || s.top_path.len() != depth(max_periods as u64)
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
    let rd = root_digest(ps, period, &bottom_root);
    let Some(top_leaf) = wots_pk_from_sig(&s.top_wots, ps, &[0, t, 0], &rd) else {
        return false;
    };
    let top_root = root_from_path(ps, 0, 0, top_leaf, period as usize, &s.top_path);
    &public_key(ps, &top_root) == pk
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
