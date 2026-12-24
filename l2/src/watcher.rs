//! Builds batches, and replays posted ones to find fraud.

use crate::hash::Hash;
use crate::ledger::{Inbox, Ledger};
use crate::settlement::{entry, Action, Batch, Settlement, StepOpening};
use crate::state::{self, Context, Outcome, Record, State};

/// A batch ready to post, and the signatures its author must be able to
/// show: `sigs[i]` belongs to step `i`, empty for inbox steps.
#[derive(Clone, Debug, Default)]
pub struct Built {
    pub entries: Vec<Vec<u8>>,
    pub sigs: Vec<Vec<u8>>,
    /// Records left out because they are not valid here.
    pub dropped: usize,
}

/// Does `sig` authorise `record` on `ledger` as it stands? An honest
/// sequencer asks before including anything, since it will have to answer
/// for it. Inbox steps carry their own proof.
pub fn authorised(
    ledger: &Ledger,
    ctx: &Context,
    inbox: &Inbox,
    record: &[u8],
    sig: &[u8],
) -> bool {
    match Record::decode(record) {
        None => false,
        Some(Record::Inbox) => true,
        Some(r) => {
            let w = ledger.witness(ctx, record, inbox);
            state::signature_ok(&ledger.state, ctx, &r, &w, sig) == Ok(true)
        }
    }
}

/// Apply `records` (with their signatures) to `ledger` as one batch, leaving
/// out what is not valid or not signed.
pub fn build(
    ledger: &mut Ledger,
    ctx: &Context,
    inbox: &Inbox,
    records: &[(Vec<u8>, Vec<u8>)],
) -> Built {
    let mut out = Built::default();
    for (record, sig) in records {
        if !authorised(ledger, ctx, inbox, record, sig) {
            out.dropped += 1;
            continue;
        }
        match ledger.apply(ctx, record, inbox) {
            Outcome::Valid(s) => {
                out.entries.push(entry(&s.root(), record));
                out.sigs.push(sig.clone());
            }
            Outcome::Invalid => out.dropped += 1,
        }
    }
    out
}

/// The commit action for a batch that ends in `post`.
pub fn commit(b: &Built, post: &State) -> Action {
    Action::Commit {
        entries: b.entries.clone(),
        post: post.clone(),
    }
}

/// Replay a posted batch on top of `ledger`, from what Cardano shows alone.
/// `Ok` leaves `ledger` after the batch; `Err` is the proof against the
/// first wrong step, whose pre-state is therefore the true one.
pub fn check(
    ledger: &mut Ledger,
    rollup: &[u8],
    b: &Batch,
    entries: &[Vec<u8>],
    inbox: &Inbox,
) -> Result<(), Box<Action>> {
    let ctx = Settlement::context(b, rollup);
    let seen = inbox.truncated(b.inbox_len);
    for (i, e) in entries.iter().enumerate() {
        let claimed: Hash = e[..32].try_into().unwrap();
        let record = &e[32..];
        let pre = ledger.state.clone();
        let witness = ledger.witness(&ctx, record, &seen);
        if matches!(ledger.apply(&ctx, record, &seen), Outcome::Valid(s) if s.root() == claimed) {
            continue;
        }
        return Err(Box::new(Action::Fraud {
            batch: b.number,
            step: i as u64,
            open: Box::new(StepOpening::new(entries, i, pre)),
            witness: Box::new(witness),
        }));
    }
    Ok(())
}

/// The answer to a challenge of step `i`, by whoever holds its signature.
/// `ledger` is the state before the batch.
pub fn answer(
    mut ledger: Ledger,
    rollup: &[u8],
    b: &Batch,
    entries: &[Vec<u8>],
    inbox: &Inbox,
    i: usize,
    sig: &[u8],
) -> Action {
    let ctx = Settlement::context(b, rollup);
    let seen = inbox.truncated(b.inbox_len);
    for e in &entries[..i] {
        ledger.apply(&ctx, &e[32..], &seen);
    }
    Action::Answer {
        batch: b.number,
        step: i as u64,
        witness: Box::new(ledger.witness(&ctx, &entries[i][32..], &seen)),
        open: Box::new(StepOpening::new(entries, i, ledger.state)),
        sig: sig.to_vec(),
    }
}
