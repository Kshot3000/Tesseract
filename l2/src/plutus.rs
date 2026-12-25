//! Plutus `Data` for the contract's record and actions, with the CBOR that
//! cardano-node and `serialiseData` produce, so transaction sizes can be
//! counted without a node.

use crate::hash::Hash;
use crate::settlement::{Action, Asked, Batch, BatchOpening, Notice, Settlement, StepOpening, Tip};
use crate::state::{Account, State, Witness};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Data {
    Constr(u64, Vec<Data>),
    List(Vec<Data>),
    Int(u64),
    Bytes(Vec<u8>),
}

use Data::{Constr, Int, List};

fn head(major: u8, n: u64, out: &mut Vec<u8>) {
    let m = major << 5;
    match n {
        0..=23 => out.push(m | n as u8),
        24..=0xff => out.extend_from_slice(&[m | 24, n as u8]),
        0x100..=0xffff => {
            out.push(m | 25);
            out.extend_from_slice(&(n as u16).to_be_bytes());
        }
        0x1_0000..=0xffff_ffff => {
            out.push(m | 26);
            out.extend_from_slice(&(n as u32).to_be_bytes());
        }
        _ => {
            out.push(m | 27);
            out.extend_from_slice(&n.to_be_bytes());
        }
    }
}

impl Data {
    pub fn cbor(&self) -> Vec<u8> {
        let mut out = Vec::new();
        self.write(&mut out);
        out
    }

    fn write(&self, out: &mut Vec<u8>) {
        match self {
            Constr(tag, fields) => {
                match tag {
                    0..=6 => head(6, 121 + tag, out),
                    _ => head(6, 1280 + tag - 7, out),
                }
                list(fields, out);
            }
            List(xs) => list(xs, out),
            Int(n) => head(0, *n, out),
            Data::Bytes(b) if b.len() <= 64 => {
                head(2, b.len() as u64, out);
                out.extend_from_slice(b);
            }
            // Longer strings go in chunks of 64.
            Data::Bytes(b) => {
                out.push(0x5f);
                for c in b.chunks(64) {
                    head(2, c.len() as u64, out);
                    out.extend_from_slice(c);
                }
                out.push(0xff);
            }
        }
    }

    /// The same value as an Aiken expression of type `Data`.
    pub fn aiken(&self) -> String {
        let all = |xs: &[Data]| xs.iter().map(Data::aiken).collect::<Vec<_>>().join(", ");
        match self {
            Constr(tag, f) => format!("c({tag}, [{}])", all(f)),
            List(xs) => format!("l([{}])", all(xs)),
            Int(n) => format!("i({n})"),
            Data::Bytes(b) => format!("b(#\"{}\")", crate::hash::hex(b)),
        }
    }
}

/// Non-empty lists are indefinite-length, empty ones are not.
fn list(xs: &[Data], out: &mut Vec<u8>) {
    if xs.is_empty() {
        return out.push(0x80);
    }
    out.push(0x9f);
    for x in xs {
        x.write(out);
    }
    out.push(0xff);
}

fn bytes(b: &[u8]) -> Data {
    Data::Bytes(b.to_vec())
}

fn path(p: &[Hash]) -> Data {
    List(p.iter().map(|h| bytes(h)).collect())
}

fn tip(t: &Tip) -> Data {
    Constr(
        0,
        vec![
            Int(t.number),
            bytes(&t.post_root),
            Int(t.inbox_done),
            Int(t.inbox_len),
        ],
    )
}

pub fn batch(b: &Batch) -> Data {
    Constr(
        0,
        vec![
            tip(&b.tip),
            bytes(&b.by),
            bytes(&b.pre_root),
            bytes(&b.steps_root),
            Int(b.steps),
            bytes(&b.wd_root),
            Int(b.to_midnight),
            bytes(&b.inbox_root),
            Int(b.committed_at),
            bytes(&b.demands_root),
            Int(b.open_demands),
        ],
    )
}

fn pending(o: &BatchOpening) -> Data {
    Constr(0, vec![batch(&o.batch), path(&o.path)])
}

fn option(o: Option<Data>) -> Data {
    match o {
        Some(x) => Constr(0, vec![x]),
        None => Constr(1, vec![]),
    }
}

fn before(o: &Option<Box<BatchOpening>>) -> Data {
    option(o.as_deref().map(pending))
}

pub fn asked(a: &Asked) -> Data {
    let noticed = Constr(a.noticed.into(), vec![]);
    Constr(0, vec![Int(a.deadline), bytes(&a.by), noticed])
}

/// What a notice hides.
pub fn noticed(owner: &[u8; 28], steps_root: &Hash, place: u64, salt: &Hash) -> Data {
    List(vec![
        bytes(owner),
        bytes(steps_root),
        Int(place),
        bytes(salt),
    ])
}

fn notice(n: &Option<Notice>) -> Data {
    option(
        n.as_ref()
            .map(|n| Constr(0, vec![bytes(&n.owner), Int(n.at), bytes(&n.salt)])),
    )
}

pub fn settlement(s: &Settlement) -> Data {
    let p = &s.params;
    Constr(
        0,
        vec![
            Constr(
                0,
                vec![
                    bytes(&p.sequencer),
                    List(p.attestors.iter().map(|k| bytes(k)).collect()),
                    Int(p.quorum),
                    Int(p.window),
                    Int(p.response),
                    Int(p.stale),
                    Int(p.bond),
                    Int(p.demand),
                    Int(p.notice),
                ],
            ),
            Int(s.inbox_len),
            bytes(&s.inbox_root),
            bytes(&s.claimed_root),
            Int(s.returns),
            Int(s.returned),
            Int(s.bond),
            Int(s.progress_at),
            Constr(
                0,
                vec![
                    tip(&s.finalized.tip),
                    bytes(&s.finalized.wd_root),
                    Int(s.finalized.to_midnight),
                ],
            ),
            tip(&s.tip),
            bytes(&s.batches_root),
        ],
    )
}

fn state(s: &State) -> Data {
    Constr(
        0,
        vec![
            bytes(&s.accounts_root),
            Int(s.account_count),
            bytes(&s.wd_root),
            Int(s.wd_count),
            Int(s.inbox_count),
            Int(s.to_midnight),
        ],
    )
}

fn account(a: &Account) -> Data {
    Constr(
        0,
        vec![
            bytes(&a.key),
            Int(a.balance),
            Int(a.nonce),
            Int(a.key_start),
            Int(a.window),
            Int(a.used),
        ],
    )
}

fn witness(w: &Witness) -> Data {
    Constr(
        0,
        vec![
            bytes(&w.msg),
            path(&w.msg_path),
            account(&w.from),
            path(&w.from_path),
            account(&w.to),
            path(&w.to_path),
        ],
    )
}

fn opening(o: &StepOpening) -> Data {
    Constr(
        0,
        vec![
            bytes(&o.entry),
            path(&o.path),
            bytes(&o.prev_entry),
            path(&o.prev_path),
            state(&o.pre),
        ],
    )
}

pub fn action(a: &Action) -> Data {
    match a {
        Action::Deposit {
            key,
            amount,
            path: p,
        } => Constr(0, vec![bytes(key), Int(*amount), path(p)]),
        Action::Force { msg, path: p } => Constr(1, vec![bytes(msg), path(p)]),
        Action::Commit {
            entries,
            post,
            old,
            path: p,
        } => Constr(
            2,
            vec![
                List(entries.iter().map(|e| bytes(e)).collect()),
                state(post),
                bytes(old),
                path(p),
            ],
        ),
        Action::Demand {
            batch,
            step,
            record,
            notice: n,
            path: p,
        } => Constr(
            3,
            vec![pending(batch), Int(*step), Int(*record), notice(n), path(p)],
        ),
        Action::Answer {
            batch,
            step,
            record,
            open,
            witness: w,
            sig,
            asked: a,
            path: p,
        } => Constr(
            4,
            vec![
                pending(batch),
                Int(*step),
                Int(*record),
                opening(open),
                witness(w),
                bytes(sig),
                asked(a),
                path(p),
            ],
        ),
        Action::Fraud {
            batch,
            before: b,
            step,
            open,
            witnesses,
            notice: n,
        } => Constr(
            5,
            vec![
                pending(batch),
                before(b),
                Int(*step),
                opening(open),
                List(witnesses.iter().map(witness).collect()),
                notice(n),
            ],
        ),
        Action::Timeout {
            batch,
            before: b,
            step,
            record,
            asked: a,
            path: p,
        } => Constr(
            6,
            vec![
                pending(batch),
                before(b),
                Int(*step),
                Int(*record),
                asked(a),
                path(p),
            ],
        ),
        Action::Finalize { batch } => Constr(7, vec![pending(batch)]),
        Action::Claim {
            index,
            dest,
            amount,
            path: p,
            claimed_path,
        } => Constr(
            8,
            vec![
                Int(*index),
                bytes(dest),
                Int(*amount),
                path(p),
                path(claimed_path),
            ],
        ),
        Action::Return {
            key,
            amount,
            path: p,
            sigs,
        } => Constr(
            9,
            vec![
                bytes(key),
                Int(*amount),
                path(p),
                List(sigs.iter().map(|s| bytes(s)).collect()),
            ],
        ),
        Action::Bond { amount } => Constr(10, vec![Int(*amount)]),
        Action::Unbond => Constr(11, vec![]),
    }
}
