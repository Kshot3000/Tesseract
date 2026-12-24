//! Fixed-depth Merkle trees with an empty-leaf default, stored sparsely.
//!
//! A path always has exactly `depth` siblings, so a verifier that checks the
//! path length also fixes the tree's shape.

use std::collections::HashMap;

use crate::hash::{h, Hash};

pub fn empty_leaf() -> Hash {
    h("tesseract/l2/empty", &[])
}

pub fn node(l: &Hash, r: &Hash) -> Hash {
    h("tesseract/l2/node", &[l, r])
}

/// Root of an all-empty tree of `depth`.
pub fn empty_root(depth: usize) -> Hash {
    (0..depth).fold(empty_leaf(), |e, _| node(&e, &e))
}

/// The root that `leaf` at `index` implies with sibling path `path`, or
/// `None` if the path is not `depth` long or the index is out of range.
pub fn fold(leaf: &Hash, index: u64, path: &[Hash], depth: usize) -> Option<Hash> {
    if path.len() != depth || index >> depth != 0 {
        return None;
    }
    let mut acc = *leaf;
    for (l, sib) in path.iter().enumerate() {
        acc = if index >> l & 1 == 0 {
            node(&acc, sib)
        } else {
            node(sib, &acc)
        };
    }
    Some(acc)
}

#[derive(Clone, Debug)]
pub struct Smt {
    /// `levels[l]` holds the non-default nodes of level `l` (0 = leaves).
    levels: Vec<HashMap<u64, Hash>>,
    /// Default node of each level.
    empty: Vec<Hash>,
}

impl Smt {
    pub fn new(depth: usize) -> Self {
        assert!(depth < 64);
        let mut empty = vec![empty_leaf()];
        for l in 0..depth {
            empty.push(node(&empty[l], &empty[l]));
        }
        Smt {
            levels: vec![HashMap::new(); depth + 1],
            empty,
        }
    }

    pub fn depth(&self) -> usize {
        self.levels.len() - 1
    }

    fn get(&self, level: usize, i: u64) -> Hash {
        *self.levels[level].get(&i).unwrap_or(&self.empty[level])
    }

    pub fn root(&self) -> Hash {
        self.get(self.depth(), 0)
    }

    pub fn is_unset(&self, index: u64) -> bool {
        !self.levels[0].contains_key(&index)
    }

    pub fn set(&mut self, index: u64, leaf: Hash) {
        assert_eq!(index >> self.depth(), 0, "leaf index out of range");
        self.levels[0].insert(index, leaf);
        let mut i = index;
        for l in 0..self.depth() {
            i >>= 1;
            let n = node(&self.get(l, 2 * i), &self.get(l, 2 * i + 1));
            self.levels[l + 1].insert(i, n);
        }
    }

    /// This tree with `leaf` at `index`.
    pub fn with_leaf(&self, index: u64, leaf: Hash) -> Overlay<'_> {
        let mut nodes = vec![leaf];
        for (l, sib) in self.path(index).iter().enumerate() {
            nodes.push(if index >> l & 1 == 0 {
                node(&nodes[l], sib)
            } else {
                node(sib, &nodes[l])
            });
        }
        Overlay {
            base: self,
            index,
            nodes,
        }
    }

    pub fn path(&self, index: u64) -> Vec<Hash> {
        assert_eq!(index >> self.depth(), 0, "leaf index out of range");
        (0..self.depth())
            .map(|l| self.get(l, (index >> l) ^ 1))
            .collect()
    }
}

/// A tree with one leaf replaced, for paths only: no copy of the tree.
pub struct Overlay<'a> {
    base: &'a Smt,
    index: u64,
    /// The changed node on each level.
    nodes: Vec<Hash>,
}

impl Overlay<'_> {
    pub fn path(&self, index: u64) -> Vec<Hash> {
        (0..self.base.depth())
            .map(|l| {
                let sib = (index >> l) ^ 1;
                if sib == self.index >> l {
                    self.nodes[l]
                } else {
                    self.base.get(l, sib)
                }
            })
            .collect()
    }
}

/// Depth of the tree over `n >= 1` steps.
pub fn depth_for(n: u64) -> usize {
    tesseract::merkle::depth(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_open_what_was_set_and_nothing_else() {
        let mut t = Smt::new(5);
        assert_eq!(t.root(), empty_root(5));
        for i in [0u64, 3, 17, 31] {
            t.set(i, h("t", &[&i.to_le_bytes()]));
        }
        for i in 0..32u64 {
            let leaf = if [0, 3, 17, 31].contains(&i) {
                h("t", &[&i.to_le_bytes()])
            } else {
                empty_leaf()
            };
            let p = t.path(i);
            assert_eq!(fold(&leaf, i, &p, 5), Some(t.root()));
            assert_ne!(fold(&[9; 32], i, &p, 5), Some(t.root()));
            assert_eq!(fold(&leaf, i + 32, &p, 5), None);
            assert_eq!(fold(&leaf, i, &p[1..], 5), None);
            let mut u = t.clone();
            u.set(17, [7; 32]);
            assert_eq!(t.with_leaf(17, [7; 32]).path(i), u.path(i));
        }
    }
}
