//! Builds batches, and replays posted ones to find fraud.

use crate::hash::Hash;
use crate::ledger::{Inbox, Ledger};
use crate::mldsa;
use crate::settlement::{entry, Action, Batch, Batches, Notice, Rejected, Settlement, StepOpening};
use crate::state::{self, Context, Needs, Outcome, Record, Witness, GROUP};

/// A batch ready to post, and the signatures its author must be able to show:
/// `sigs[i][j]` belongs to record `j` of step `i`, empty for inbox messages.
#[derive(Clone, Debug, Default)]
pub struct Built {
    pub entries: Vec<Vec<u8>>,
    pub sigs: Vec<Vec<Vec<u8>>>,
    /// Records left out because they are not valid here.
    pub dropped: usize,
}

/// Does `sig` authorise `record` on `ledger` as it stands? An honest
/// sequencer asks before including anything, since it will have to answer
/// for it. Inbox messages carry their own proof.
pub fn authorised(
    ledger: &Ledger,
    ctx: &Context,
    inbox: &Inbox,
    record: &[u8],
    sig: &[u8],
) -> bool {
    let w = ledger.witness(ctx, record, inbox);
    Record::decode(record).is_some()
        && match state::needs(&ledger.state, ctx, record, 0, &w) {
            Ok(Needs::Nothing) => true,
            Ok(Needs::Signature { key, digest }) => mldsa::signer(&digest, sig) == Some(key),
            _ => false,
        }
}

/// Apply `records` (with their signatures) to `ledger` as one batch, leaving
/// out what is not valid or not signed. Records share a step while they may.
pub fn build(
    ledger: &mut Ledger,
    ctx: &Context,
    inbox: &Inbox,
    records: &[(Vec<u8>, Vec<u8>)],
) -> Built {
    let mut out = Built::default();
    // Accounts when the step being filled began: only they may send in it.
    let mut known = 0;
    for (record, sig) in records {
        let before = ledger.state.account_count;
        if !authorised(ledger, ctx, inbox, record, sig) {
            out.dropped += 1;
            continue;
        }
        let Outcome::Valid(s) = ledger.apply(ctx, record, inbox) else {
            out.dropped += 1;
            continue;
        };
        let sender = Record::decode(record).and_then(|r| r.sender());
        match (sender, out.entries.last_mut(), out.sigs.last_mut()) {
            (Some(i), Some(e), Some(sigs)) if (i as u64) < known && sigs.len() < GROUP => {
                *e = entry(&s.root(), &[&e[32..], record].concat());
                sigs.push(sig.clone());
            }
            _ => {
                out.entries.push(entry(&s.root(), record));
                out.sigs.push(vec![sig.clone()]);
                // Nothing joins an inbox message.
                known = if sender.is_some() { before } else { 0 };
            }
        }
    }
    out
}

/// The first wrong step of a batch, opened, and what shows it is wrong.
#[derive(Clone, Debug)]
pub struct Fault {
    pub step: u64,
    pub open: Box<StepOpening>,
    pub witnesses: Vec<Witness>,
}

impl Fault {
    /// The proof against pending batch `number`.
    pub fn proof(
        self,
        batches: &Batches,
        number: u64,
        notice: Option<Notice>,
    ) -> Result<Action, Rejected> {
        Ok(Action::Fraud {
            batch: batches.open(number)?,
            before: batches.before(number),
            step: self.step,
            open: self.open,
            witnesses: self.witnesses,
            notice,
        })
    }
}

/// Replay a posted batch on top of `ledger`, from what Cardano shows alone.
/// `Ok` leaves `ledger` after the batch; `Err` is the first wrong step,
/// whose pre-state is therefore the true one.
pub fn check(
    ledger: &mut Ledger,
    rollup: &[u8],
    b: &Batch,
    entries: &[Vec<u8>],
    inbox: &Inbox,
) -> Result<(), Fault> {
    let ctx = Settlement::context(b, rollup);
    let seen = inbox.truncated(b.tip.inbox_len);
    for (i, e) in entries.iter().enumerate() {
        let claimed: Hash = e[..32].try_into().unwrap();
        let pre = ledger.state.clone();
        let (out, witnesses) = ledger.apply_step(&ctx, &e[32..], &seen);
        if matches!(out, Outcome::Valid(s) if s.root() == claimed) {
            continue;
        }
        return Err(Fault {
            step: i as u64,
            open: Box::new(StepOpening::new(entries, i, pre)),
            witnesses,
        });
    }
    Ok(())
}
