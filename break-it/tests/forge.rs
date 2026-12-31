//! What each kind of attacker can do to the page's own chain.

use tesseract::kes::KesSig;
use tesseract::ledger::Error;
use tesseract::scheme::{lookup, Era};
use tesseract_break_it::{Chain, Outcome, HASH_FLAW, QUANTUM};

fn chain() -> Chain {
    let file = include_bytes!("../../site/break/chain.bin");
    let (len, rest) = file.split_first_chunk::<4>().unwrap();
    let (genesis, blocks) = rest.split_at(u32::from_le_bytes(*len) as usize);
    Chain::decode(genesis, blocks).unwrap()
}

/// Forges the middle block of `era`: how many blocks passed out of how many
/// the attacker had to replace, and what stopped it.
fn attack(chain: &Chain, era: Era, power: u32) -> (Outcome, usize) {
    let of: Vec<usize> = (0..chain.blocks.len())
        .filter(|&i| lookup(chain.blocks[i].header.body.scheme_id).unwrap().era == era)
        .collect();
    let from = of[of.len() / 2];
    let left = of.last().unwrap() + 1 - from;
    (chain.forge(from, b"Ana pays you 5000 ada", power), left)
}

#[test]
fn every_era_has_blocks_and_the_right_signatures() {
    let c = chain();
    for (era, classical, hash) in [
        (Era::Classical, true, false),
        (Era::Hybrid, true, true),
        (Era::PqOnly, false, true),
    ] {
        let mut n = 0;
        for b in &c.blocks {
            if lookup(b.header.body.scheme_id).unwrap().era == era {
                assert_eq!(b.header.classical_sig.is_some(), classical);
                assert_eq!(matches!(b.header.kes_sig, Some(KesSig::Hash(_))), hash);
                n += 1;
            }
        }
        assert!(n >= 8, "{era:?} has {n} blocks");
    }
}

#[test]
fn without_keys_nothing_can_be_changed() {
    let c = chain();
    for (era, why) in [
        (Era::Classical, Error::BadClassicalSignature),
        (Era::Hybrid, Error::BadClassicalSignature),
        (Era::PqOnly, Error::BadKesSignature),
    ] {
        let (o, _) = attack(&c, era, 0);
        assert_eq!((o.accepted, o.refused), (0, Some(why)));
    }
}

#[test]
fn a_quantum_computer_takes_the_classical_era_and_nothing_else() {
    let c = chain();
    let (o, left) = attack(&c, Era::Classical, QUANTUM);
    // All of the era, and not one block of the next.
    assert_eq!(
        (o.accepted, o.refused),
        (left, Some(Error::BadKesSignature))
    );
    for era in [Era::Hybrid, Era::PqOnly] {
        let (o, _) = attack(&c, era, QUANTUM);
        assert_eq!((o.accepted, o.refused), (0, Some(Error::BadKesSignature)));
    }
}

#[test]
fn a_flaw_in_the_hash_signatures_takes_the_last_era_and_nothing_else() {
    let c = chain();
    for era in [Era::Classical, Era::Hybrid] {
        let (o, _) = attack(&c, era, HASH_FLAW);
        assert_eq!(
            (o.accepted, o.refused),
            (0, Some(Error::BadClassicalSignature))
        );
    }
    let (o, left) = attack(&c, Era::PqOnly, HASH_FLAW);
    assert_eq!((o.accepted, o.refused), (left, None));
}

#[test]
fn both_together_take_everything() {
    let c = chain();
    for era in [Era::Classical, Era::Hybrid, Era::PqOnly] {
        let (o, _) = attack(&c, era, QUANTUM | HASH_FLAW);
        assert_eq!((o.from + o.accepted, o.refused), (c.blocks.len(), None));
    }
}
