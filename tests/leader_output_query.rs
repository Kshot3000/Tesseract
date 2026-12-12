//! `Ledger::leader_output` is a tie-break query over an unauthenticated
//! header body (issue #331): it must change nothing, whatever epoch the
//! body names and whether or not its proof verifies, and the output it
//! returns must be the one the mutating `nonce_for` finalisation would
//! have given the same state.

use tesseract::block::HeaderBody;
use tesseract::forge::Forger;
use tesseract::hash::Hash;
use tesseract::ivrf::IvrfKey;
use tesseract::ledger::Ledger;
use tesseract::params::Params;

/// A ledger two epochs in, with a live nonce accumulator: an epoch-0
/// block (whose output the held #285 behaviour folds into `eta_2`,
/// unchanged here) and an epoch-2 block before the cutoff. Beside the
/// forging pool sits a zero-stake pool whose iVRF keys the test holds,
/// committed for epochs 0..=7, so a body can name any of those epochs —
/// `leader_output` checks only that the pool and commitment exist.
fn state() -> (Ledger, Forger, Hash, Vec<IvrfKey>) {
    let params = Params::small();
    let spe = params.slots_per_epoch;
    let mut ledger = Ledger::new(params.clone(), [42; 32]);
    let mut forger = Forger::new(&[50; 32], &params);
    forger.register(&mut ledger, 100).unwrap();
    forger.commit(&mut ledger, 0, None).unwrap();
    forger.commit(&mut ledger, 1, None).unwrap();
    forger.commit(&mut ledger, 2, Some(0)).unwrap();

    let pool = ledger.register_pool(vec![9; 32], 0, None).unwrap();
    let keys: Vec<IvrfKey> = (0..=7)
        .map(|e| IvrfKey::generate(&[7; 32], e, spe))
        .collect();
    for (e, key) in keys.iter().enumerate() {
        let e = e as u64;
        // Each registration slot is on time for its target and inside
        // the commitment horizon (rule 7.1).
        let now = match e {
            0 | 1 => None,
            2..=4 => Some(0),
            _ => Some((e - 4) * spe),
        };
        ledger
            .register_commitment(&pool, e, key.commitment(), now)
            .unwrap();
    }

    for epoch in [0, 2] {
        let from = epoch * spe;
        let hd = forge_before_cutoff(&ledger, &mut forger, from);
        ledger.apply(&hd).unwrap();
    }
    (ledger, forger, pool, keys)
}

/// The forger's first leader header at or after `from`, still before its
/// epoch's nonce cutoff, forged on a throwaway view of `state`.
fn forge_before_cutoff(state: &Ledger, forger: &mut Forger, from: u64) -> tesseract::block::Header {
    let mut view = state.clone();
    let spe = state.params.slots_per_epoch;
    let cutoff = state.params.epoch_of(from) * spe + state.params.nonce_cutoff;
    let s = (from..cutoff)
        .find(|&s| forger.check_leader(&mut view, s).is_some())
        .unwrap();
    forger.forge(&mut view, s, b"txs").unwrap()
}

/// A body naming `pool` at `slot`, carrying `proof` and nothing else a
/// validator would accept: `leader_output` authenticates none of it.
fn body(pool: Hash, slot: u64, proof: tesseract::ivrf::IvrfProof) -> HeaderBody {
    HeaderBody {
        scheme_id: 0,
        block_no: 0,
        slot,
        prev: [0; 32],
        body_hash: [0; 32],
        pool_id: pool,
        leader_proof: proof,
        opcert_counter: 0,
    }
}

#[test]
fn a_bad_proof_future_header_leaves_the_ledger_untouched() {
    let (mut ledger, mut forger, pool, keys) = state();
    let spe = ledger.params.slots_per_epoch;
    let mut control = ledger.clone();

    // Epoch 5, three past the ledger's epoch 2 and inside the horizon,
    // with a proof that does not verify. Resolving its nonce the mutating
    // way would finalise epochs 3..=5 from the accumulator as it stands
    // now and clear it, before the proof is even read.
    let (_, mut proof) = keys[5].eval(5, &[0; 32]);
    proof.value[0] ^= 1;
    assert_eq!(ledger.leader_output(&body(pool, 5 * spe + 5, proof)), None);
    assert_eq!(ledger.tip(), control.tip());
    assert_eq!(
        ledger.preview_next_nonce(None),
        control.preview_next_nonce(None)
    );

    // The accumulator is still live: the next honest epoch-2 block feeds
    // it exactly as it does on the ledger that never saw the crafted
    // header, so both finalise the same epoch-3 nonce.
    let next = forge_before_cutoff(&control, &mut forger, control.tip().unwrap().2 + 1);
    ledger.apply(&next).unwrap();
    control.apply(&next).unwrap();
    assert_eq!(ledger.tip(), control.tip());
    assert_eq!(
        ledger.preview_next_nonce(None),
        control.preview_next_nonce(None)
    );
    assert_eq!(ledger.nonce_for(3), control.nonce_for(3));
}

#[test]
fn valid_outputs_match_the_mutating_finalisation_at_every_epoch() {
    let (ledger, _forger, pool, keys) = state();
    let spe = ledger.params.slots_per_epoch;
    let before = ledger.clone();

    // Past (0, 1), current (2), next (3, the live accumulator folded)
    // and several ahead (4..=6, the accumulator cleared after the first
    // step): the oracle is `nonce_for` itself, on a clone, so the output
    // equality pins the resolved nonce to the current semantics exactly,
    // #285's epoch-0 fold included.
    for epoch in 0..=6 {
        let index = 5 + epoch;
        let nonce = before.clone().nonce_for(epoch);
        let (out, proof) = keys[epoch as usize].eval(index, &nonce);
        assert_eq!(
            ledger.leader_output(&body(pool, epoch * spe + index, proof)),
            Some(out.leader),
            "epoch {epoch}"
        );
        assert_eq!(ledger.tip(), before.tip(), "epoch {epoch}");
        assert_eq!(
            ledger.preview_next_nonce(None),
            before.preview_next_nonce(None),
            "epoch {epoch}"
        );
    }
}

#[test]
fn beyond_the_horizon_and_unknown_pools_stay_none() {
    let (ledger, _forger, pool, keys) = state();
    let spe = ledger.params.slots_per_epoch;
    let before = ledger.clone();

    // Epoch 7 has a commitment but sits past epoch 2 + the horizon, so
    // even a proof under the nonce `nonce_for` would finalise is refused
    // before any nonce work.
    let nonce = before.clone().nonce_for(7);
    let (_, proof) = keys[7].eval(5, &nonce);
    assert_eq!(ledger.leader_output(&body(pool, 7 * spe + 5, proof)), None);

    let (_, proof) = keys[5].eval(5, &[0; 32]);
    assert_eq!(
        ledger.leader_output(&body([99; 32], 5 * spe + 5, proof)),
        None
    );
    assert_eq!(ledger.tip(), before.tip());
    assert_eq!(
        ledger.preview_next_nonce(None),
        before.preview_next_nonce(None)
    );
}
