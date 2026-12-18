//! Strict wire decoding for the peer-message forms decoded so far
//! (SPEC §6a): headers, blocks, standalone registrations, votes, period
//! anchors, Telescope certificates, the justification headers shipped
//! with a descendant-support certificate, the full-collection and ALBA
//! lottery certificate envelopes, the Peras certificate envelopes,
//! Substrate headers, AURA seals, and GRANDPA justifications.
//!
//! The rest of the crate validates in-memory values. A real node first has
//! to turn untrusted bytes into those values, and that step is where
//! automated bug-hunting, increasingly AI-assisted, looks first: length
//! fields that trigger huge allocations, inputs that panic a parser, and
//! encodings that decode to the same value in two ways. So decoding here is:
//!
//! * **Total.** Every function returns `Result`; no input panics. The
//!   `tests/adversarial.rs` harness feeds random bytes, truncations and
//!   structure-aware mutations to check this.
//! * **Bounded.** A length prefix is compared with the length the protocol
//!   parameters require and checked against the bytes actually remaining
//!   before it drives an allocation; the one exception is a Telescope
//!   certificate's votes vector, sized from the distinct seats in the chain
//!   already received before the ballot bytes are shown to be present.
//!   Decoded allocation is linear in the message received, never driven by
//!   an unchecked length prefix; work is linear too, except for sorting a
//!   Telescope chain, which adds an `n log n` term in its length.
//! * **Canonical.** Each value has exactly one encoding: flag bytes must be
//!   0 or 1, tags must be known, path lengths must equal the protocol's
//!   depth, offsets and periods must be in range, seat lists must be in
//!   order, and trailing bytes are rejected. So `decode(b) == Ok(x)`
//!   implies `encode(x) == b`, and a header's hash, which is taken over its
//!   encoding, names exactly one header.
//!
//! Decoding says nothing about validity: a decoded header still goes
//! through `Ledger::apply`, a vote through `vote::verify_vote`.

use crate::block::{Block, Header, HeaderBody, OpCert, Registration, COLD_SIG_LEN};
use crate::grandpa::{
    Commit, DigestItem, GrandpaJustification, Precommit, SignedPrecommit, SubstrateHeader,
};
use crate::hash::Hash;
use crate::hashkes::{self, HashKesSignature, Node, PeriodAnchor, SlotSig, N};
use crate::ivrf::{self, IvrfProof};
use crate::justification::Justification;
use crate::kes::{self, KesSig, KesSignature};
use crate::merkle::depth;
use crate::params::Params;
use crate::peras::{PerasCert, PerasTelescopeCert, Point};
use crate::vote::{
    AlbaCert, AlbaParams, Ballot, Committee, FullCert, ShortVote, Support, TelescopeCert,
    TelescopeParams, Vote,
};

/// Largest header a node will try to decode. The biggest header any scheme
/// produces at mainnet-like parameters is 4,757 bytes (hybrid, ML-DSA-44
/// KES); Cardano's constitution caps `maxBlockHeaderSize` at 5,000 bytes
/// (guardrail MBHS-01). Deeper iVRF/KES trees grow an ML-DSA header past
/// the cap, so `genesis::params_sane` refuses a schedule whose canonical
/// headers do not fit (issue #321).
pub const MAX_HEADER_BYTES: usize = 5_000;

/// Largest block a node will try to decode (header plus body).
pub const MAX_BLOCK_BYTES: usize = 1 << 20;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WireError {
    /// Input ended before the value did.
    Truncated,
    /// Bytes left over after a complete value.
    TrailingBytes,
    /// Over the size cap for this kind of message.
    TooLarge,
    /// An unknown tag or flag byte.
    BadTag { what: &'static str, got: u8 },
    /// A length prefix that differs from what the parameters require.
    BadLength {
        what: &'static str,
        got: usize,
        want: usize,
    },
    /// A field outside its valid range (period, slot offset, seat).
    OutOfRange(&'static str),
    /// Items that must be in strictly increasing order are not.
    NotCanonical(&'static str),
}

impl std::fmt::Display for WireError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(self, f)
    }
}

impl std::error::Error for WireError {}

type R<T> = Result<T, WireError>;

/// A cursor over untrusted bytes. Never reads past the end and never
/// allocates more than it has already checked is present.
struct Reader<'a> {
    b: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn new(b: &'a [u8]) -> Self {
        Reader { b, pos: 0 }
    }

    fn remaining(&self) -> usize {
        self.b.len() - self.pos
    }

    fn take(&mut self, n: usize) -> R<&'a [u8]> {
        if n > self.remaining() {
            return Err(WireError::Truncated);
        }
        let s = &self.b[self.pos..self.pos + n];
        self.pos += n;
        Ok(s)
    }

    fn u8(&mut self) -> R<u8> {
        Ok(self.take(1)?[0])
    }

    fn u16(&mut self) -> R<u16> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().unwrap()))
    }

    fn u32(&mut self) -> R<u32> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }

    fn u64(&mut self) -> R<u64> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().unwrap()))
    }

    fn hash(&mut self) -> R<Hash> {
        Ok(self.take(32)?.try_into().unwrap())
    }

    fn node(&mut self) -> R<Node> {
        Ok(self.take(N)?.try_into().unwrap())
    }

    fn flag(&mut self, what: &'static str) -> R<bool> {
        match self.u8()? {
            0 => Ok(false),
            1 => Ok(true),
            got => Err(WireError::BadTag { what, got }),
        }
    }

    /// A one-byte count that must equal `want`, followed by `want` items of
    /// `size` bytes. The count is checked before the items are allocated.
    fn counted(&mut self, what: &'static str, want: usize, size: usize) -> R<&'a [u8]> {
        let got = self.u8()? as usize;
        if got != want {
            return Err(WireError::BadLength { what, got, want });
        }
        self.take(want * size)
    }

    fn hashes(&mut self, what: &'static str, want: usize) -> R<Vec<Hash>> {
        let raw = self.counted(what, want, 32)?;
        Ok(raw
            .chunks_exact(32)
            .map(|c| c.try_into().unwrap())
            .collect())
    }

    fn nodes(&mut self, what: &'static str, want: usize) -> R<Vec<Node>> {
        let raw = self.counted(what, want, N)?;
        Ok(raw.chunks_exact(N).map(|c| c.try_into().unwrap()).collect())
    }

    fn finish(&self) -> R<()> {
        if self.remaining() != 0 {
            return Err(WireError::TrailingBytes);
        }
        Ok(())
    }
}

// ------------------------------------------------------------ hash KES

fn hash_kes_sig(r: &mut Reader, max_periods: u32, slots_per_period: u64) -> R<HashKesSignature> {
    let period = r.u32()?;
    if period >= max_periods {
        return Err(WireError::OutOfRange("kes period"));
    }
    let offset = u64::from(r.u32()?);
    if offset >= slots_per_period {
        return Err(WireError::OutOfRange("kes slot offset"));
    }
    let pub_seed = r.node()?;
    let wots = r.nodes("wots signature", hashkes::LEN)?;
    let bottom_path = r.nodes("bottom path", depth(slots_per_period))?;
    let top_wots = r.nodes("top wots signature", hashkes::LEN)?;
    let top_path = r.nodes("top path", depth(u64::from(max_periods)))?;
    Ok(HashKesSignature {
        period,
        offset,
        pub_seed,
        wots,
        bottom_path,
        top_wots,
        top_path,
    })
}

/// Decode one standalone hash-KES signature, the bytes
/// `HashKesSignature::encode` writes. Headers carry the same form, with a
/// tag in front. This is for callers that carry signatures on their own,
/// such as the C ABI in `ffi/`.
pub fn decode_hash_kes_signature(
    bytes: &[u8],
    max_periods: u32,
    slots_per_period: u64,
) -> R<HashKesSignature> {
    if bytes.len() > MAX_HEADER_BYTES {
        return Err(WireError::TooLarge);
    }
    let mut r = Reader::new(bytes);
    let s = hash_kes_sig(&mut r, max_periods, slots_per_period)?;
    r.finish()?;
    Ok(s)
}

fn slot_sig(r: &mut Reader, slots_per_period: u64) -> R<SlotSig> {
    // No offset is carried for a range check to catch, and
    // depth(0) == depth(1), so without this the genuine bytes of a
    // one-slot period decode under a zero-slot period no key can
    // have (issue #473).
    if slots_per_period == 0 {
        return Err(WireError::OutOfRange("kes slots per period"));
    }
    Ok(SlotSig {
        wots: r.nodes("wots signature", hashkes::LEN)?,
        bottom_path: r.nodes("bottom path", depth(slots_per_period))?,
    })
}

/// One iVRF proof, the form headers carry and standalone callers decode
/// on its own, so the two paths cannot drift apart.
fn ivrf_proof(r: &mut Reader, slots_per_epoch: u64) -> R<IvrfProof> {
    // No index is carried for a range check to catch, and
    // depth_for(0) == depth_for(1), so without this the genuine bytes
    // of a one-slot epoch decode under a zero-slot epoch no sane
    // parameters can have (issue #475).
    if slots_per_epoch == 0 {
        return Err(WireError::OutOfRange("ivrf slots per epoch"));
    }
    Ok(IvrfProof {
        value: r.hash()?,
        path: r.hashes("ivrf path", ivrf::depth_for(slots_per_epoch))?,
    })
}

// ------------------------------------------------------------ headers

fn header(r: &mut Reader, p: &Params) -> R<Header> {
    let scheme_id = r.u8()?;
    let block_no = r.u64()?;
    let slot = r.u64()?;
    let prev = r.hash()?;
    let body_hash = r.hash()?;
    let pool_id = r.hash()?;
    let leader_proof = ivrf_proof(r, p.slots_per_epoch)?;
    let opcert_counter = r.u64()?;
    let kes_sig = match r.u8()? {
        0xff => None,
        0 => {
            let period = r.u32()?;
            if period >= p.max_kes_periods {
                return Err(WireError::OutOfRange("kes period"));
            }
            let vk = r.take(kes::VK_LEN)?.to_vec();
            let sig = r.take(kes::SIG_LEN)?.to_vec();
            let path = r.hashes("kes path", depth(u64::from(p.max_kes_periods)))?;
            Some(KesSig::MlDsa(KesSignature {
                period,
                vk,
                sig,
                path,
            }))
        }
        1 => Some(KesSig::Hash(hash_kes_sig(
            r,
            p.max_kes_periods,
            p.slots_per_kes_period,
        )?)),
        2 => Some(KesSig::Slot(slot_sig(r, p.slots_per_kes_period)?)),
        got => {
            return Err(WireError::BadTag {
                what: "kes signature",
                got,
            })
        }
    };
    let classical_sig = if r.flag("classical signature")? {
        Some(r.take(64)?.try_into().unwrap())
    } else {
        None
    };
    Ok(Header {
        body: HeaderBody {
            scheme_id,
            block_no,
            slot,
            prev,
            body_hash,
            pool_id,
            leader_proof,
            opcert_counter,
        },
        kes_sig,
        classical_sig,
    })
}

/// Encoded length of the ordinary canonical header shape `scheme_id`
/// requires under `p`, or `None` for an unregistered id (issue #321)
/// or for structural parameters under which no canonical header exists
/// (issue #481): every header carries an iVRF proof, so a zero-slot
/// epoch has none under any scheme, and a scheme with a KES signature
/// needs a period a slot can fall in and a period the key covers. A
/// classical header carries no KES signature, so the KES parameters
/// do not change its length. Every field is fixed-size once the
/// parameters fix the Merkle depths, so this is exact for that shape.
/// It is not an upper bound over valid headers: an anchored scheme
/// (0x06/0x07) also has the longer self-anchoring full-signature form
/// while the parent branch carries no period anchor (SPEC §7b), which
/// [`largest_header_len`] accounts for.
pub fn canonical_header_len(p: &Params, scheme_id: u8) -> Option<usize> {
    use crate::kes::KesScheme;
    let def = crate::scheme::lookup(scheme_id)?;
    if p.slots_per_epoch == 0
        || (def.kes.is_some() && (p.slots_per_kes_period == 0 || p.max_kes_periods == 0))
    {
        return None;
    }
    // Scheme, block number, slot, prev/body/pool hashes, iVRF value,
    // path count and path, opcert counter.
    let body = 1 + 8 + 8 + 32 * 4 + 1 + 32 * ivrf::depth_for(p.slots_per_epoch) + 8;
    let periods = depth(u64::from(p.max_kes_periods));
    let slots = depth(p.slots_per_kes_period);
    let wots = 1 + hashkes::LEN * N;
    let kes = match def.kes {
        None => 1,
        Some(KesScheme::MlDsa44) => 1 + 4 + kes::VK_LEN + kes::SIG_LEN + 1 + 32 * periods,
        Some(KesScheme::HashWots) => {
            1 + 4 + 4 + N + wots + (1 + N * slots) + wots + (1 + N * periods)
        }
        Some(KesScheme::HashAnchored) => 1 + wots + (1 + N * slots),
    };
    Some(body + kes + 1 + if def.classical { 64 } else { 0 })
}

/// Encoded length of the largest header shape `scheme_id` can validly
/// carry under `p`: [`canonical_header_len`], except that an anchored
/// scheme's self-anchoring form carries the full hash-KES signature
/// (SPEC §7b), so it is exactly as long as the same era's unanchored
/// hash-WOTS+ header. `None` where `canonical_header_len` is, and also
/// (fail closed) if an anchored scheme has no same-era hash-WOTS+
/// registry entry, or that entry has no canonical length under `p`;
/// today's registry pairs 0x06/0x07 with 0x02/0x03, pinned by test.
/// This is what lets `genesis::params_sane` refuse parameters whose
/// headers the cap above would refuse unread, including a
/// self-anchoring header a pool needs precisely when its anchor is
/// missing, without a blanket epoch bound on schemes whose headers
/// fit. At today's sanity bounds the full form already fits the cap,
/// so no genesis changes verdict; the check no longer depends on that
/// arithmetic staying true.
pub fn largest_header_len(p: &Params, scheme_id: u8) -> Option<usize> {
    use crate::kes::KesScheme;
    let def = crate::scheme::lookup(scheme_id)?;
    let ordinary = canonical_header_len(p, scheme_id)?;
    if def.kes != Some(KesScheme::HashAnchored) {
        return Some(ordinary);
    }
    let unanchored = crate::scheme::REGISTRY
        .iter()
        .find(|d| d.era == def.era && d.kes == Some(KesScheme::HashWots))?;
    Some(ordinary.max(canonical_header_len(p, unanchored.id)?))
}

/// Decode a header received from a peer. The inverse of `Header::encode`.
pub fn decode_header(bytes: &[u8], p: &Params) -> R<Header> {
    if bytes.len() > MAX_HEADER_BYTES {
        return Err(WireError::TooLarge);
    }
    let mut r = Reader::new(bytes);
    let h = header(&mut r, p)?;
    r.finish()?;
    Ok(h)
}

/// Wire form of an iVRF proof, as headers carry it: the revealed value,
/// a one-byte path length, then the path.
pub fn encode_ivrf_proof(p: &IvrfProof) -> Option<Vec<u8>> {
    // `None` past the one-byte path count (issue #435). The count
    // inside `HeaderBody::encode` is a signed/hash input and stays
    // total there; that path is named open, not fixed here.
    let count = u8::try_from(p.path.len()).ok()?;
    let mut b = Vec::with_capacity(33 + 32 * p.path.len());
    b.extend_from_slice(&p.value);
    b.push(count);
    for n in &p.path {
        b.extend_from_slice(n);
    }
    Some(b)
}

/// Decode a standalone iVRF proof for an epoch of `slots_per_epoch` slots.
/// The path must have exactly the depth that epoch's tree has, so a proof
/// cannot pick its own tree shape.
pub fn decode_ivrf_proof(bytes: &[u8], slots_per_epoch: u64) -> R<IvrfProof> {
    let mut r = Reader::new(bytes);
    let proof = ivrf_proof(&mut r, slots_per_epoch)?;
    r.finish()?;
    Ok(proof)
}

// ------------------------------------------------------------ blocks

fn opcert(r: &mut Reader) -> R<OpCert> {
    let scheme_id = r.u8()?;
    let classical_vk = if r.flag("opcert classical key")? {
        Some(r.take(32)?.try_into().unwrap())
    } else {
        None
    };
    let kes_pk = r.hash()?;
    let counter = r.u64()?;
    let start_period = r.u32()?;
    let cold_sig = r.take(COLD_SIG_LEN)?.to_vec();
    Ok(OpCert {
        scheme_id,
        classical_vk,
        kes_pk,
        counter,
        start_period,
        cold_sig,
    })
}

/// Decode a standalone operational certificate, the bytes `OpCert::encode`
/// writes. Its cold signature is checked by `OpCert::verify`, not here.
pub fn decode_opcert(bytes: &[u8]) -> R<OpCert> {
    let mut r = Reader::new(bytes);
    let oc = opcert(&mut r)?;
    r.finish()?;
    Ok(oc)
}

/// Wire form of a block: the header, then the body bytes its `body_hash`
/// covers (payload length, payload, registrations).
pub fn encode_block(b: &Block) -> Vec<u8> {
    let mut out = b.header.encode();
    out.extend_from_slice(&b.body_bytes());
    out
}

/// Decode a block received from a peer. The inverse of `encode_block`.
pub fn decode_block(bytes: &[u8], p: &Params) -> R<Block> {
    if bytes.len() > MAX_BLOCK_BYTES {
        return Err(WireError::TooLarge);
    }
    let mut r = Reader::new(bytes);
    let start = r.pos;
    let header = header(&mut r, p)?;
    if r.pos - start > MAX_HEADER_BYTES {
        return Err(WireError::TooLarge);
    }
    let len = r.u64()?;
    // Compared with what is left before converting, so a huge length is a
    // clean error rather than an allocation or an overflow.
    if len > r.remaining() as u64 {
        return Err(WireError::Truncated);
    }
    let payload = r.take(len as usize)?.to_vec();
    let mut registrations = Vec::new();
    while r.remaining() > 0 {
        registrations.push(registration(&mut r, p)?);
    }
    Ok(Block {
        header,
        registrations,
        payload,
    })
}

/// One registration, in the form `Registration::encode` writes. The one
/// decoder behind both a block body and standalone gossip, so the two
/// paths cannot drift apart.
fn registration(r: &mut Reader, p: &Params) -> R<Registration> {
    Ok(match r.u8()? {
        0 => Registration::Commitment {
            pool: r.hash()?,
            epoch: r.u64()?,
            commitment: r.hash()?,
        },
        1 => Registration::OpCert {
            pool: r.hash()?,
            opcert: opcert(r)?,
        },
        2 => Registration::Anchor {
            pool: r.hash()?,
            anchor: anchor(r, p.max_kes_periods)?,
        },
        got => {
            return Err(WireError::BadTag {
                what: "registration",
                got,
            })
        }
    })
}

/// Decode one standalone registration received as gossip. The inverse of
/// `Registration::encode`, through the same decoder a block body uses.
///
/// No size cap of its own: the three forms are fixed-size under the
/// parameters (a commitment is 73 bytes; an opcert 7,935, or 7,967 with a
/// classical key, nearly all of it the SLH-DSA cold signature; an anchor
/// is fixed by the KES period-tree depth), no length prefix drives an
/// allocation, and trailing bytes are an error, so a longer input costs
/// no more work than a valid one. A transport-level message cap is future
/// work, as for votes and anchors.
///
/// Decoding is not validity and not authentication. An opcert still has
/// to verify under the pool's cold key and an anchor under a certificate
/// KES key before either counts, and a commitment carries no credential
/// at all: a decoded commitment is still unauthenticated, and the
/// first-wins rule it feeds is a Gap (SPEC §12), not something this
/// decoder closes.
pub fn decode_registration(bytes: &[u8], p: &Params) -> R<Registration> {
    let mut r = Reader::new(bytes);
    let reg = registration(&mut r, p)?;
    r.finish()?;
    Ok(reg)
}

// ------------------------------------------------------------ genesis

/// Largest genesis a node will try to decode. A pool's entry is about
/// 8 KB (one SLH-DSA opcert) plus its commitments and anchor, so this
/// holds several thousand pools.
pub const MAX_GENESIS_BYTES: usize = 64 << 20;

/// Decode a genesis written by `Genesis::encode`. The parameters must pass
/// `genesis::params_sane` and `EraSchedule::new`; pool ids must be
/// distinct. Registrations are only decoded here: `Genesis::ledger`
/// verifies each one (opcerts under the cold key, anchors under a
/// certificate KES key) as it applies it.
pub fn decode_genesis(bytes: &[u8]) -> R<crate::genesis::Genesis> {
    use crate::genesis::{params_sane, Genesis, GenesisPool, GENESIS_MAGIC, GENESIS_VERSION};
    if bytes.len() > MAX_GENESIS_BYTES {
        return Err(WireError::TooLarge);
    }
    let mut r = Reader::new(bytes);
    if r.take(4)? != GENESIS_MAGIC {
        return Err(WireError::BadTag {
            what: "genesis magic",
            got: bytes[0],
        });
    }
    let v = r.u8()?;
    if v != GENESIS_VERSION {
        return Err(WireError::BadTag {
            what: "genesis version",
            got: v,
        });
    }
    let slots_per_epoch = r.u64()?;
    let active_slot_coeff = (r.u64()?, r.u64()?);
    let slots_per_kes_period = r.u64()?;
    let max_kes_periods = r.u32()?;
    let nonce_cutoff = r.u64()?;
    let security_param = r.u64()?;
    let stability_window = r.u64()?;
    let opcert_activation_delay = r.u64()?;
    let n_eras = r.u8()?;
    let mut eras = Vec::new();
    for _ in 0..n_eras {
        eras.push((r.u64()?, r.u8()?));
    }
    let era_schedule =
        crate::scheme::EraSchedule::new(eras).map_err(|_| WireError::OutOfRange("era schedule"))?;
    let checkpoint = if r.flag("checkpoint")? {
        Some((r.u64()?, r.hash()?))
    } else {
        None
    };
    let params = Params {
        slots_per_epoch,
        active_slot_coeff,
        slots_per_kes_period,
        max_kes_periods,
        nonce_cutoff,
        security_param,
        stability_window,
        opcert_activation_delay,
        era_schedule,
        checkpoint,
    };
    if !params_sane(&params) {
        return Err(WireError::OutOfRange("genesis parameters"));
    }
    let nonce = r.hash()?;
    let n_pools = r.u16()?;
    let mut pools = Vec::new();
    let mut ids = std::collections::BTreeSet::new();
    for _ in 0..n_pools {
        let cold_vk = r.take(crate::block::COLD_VK_LEN)?.to_vec();
        let stake = r.u64()?;
        let n_regs = r.u16()?;
        let mut registrations = Vec::new();
        for _ in 0..n_regs {
            registrations.push(registration(&mut r, &params)?);
        }
        let pool = GenesisPool {
            cold_vk,
            stake,
            registrations,
        };
        if !ids.insert(pool.pool_id()) {
            return Err(WireError::NotCanonical("genesis pools"));
        }
        pools.push(pool);
    }
    r.finish()?;
    Ok(Genesis {
        params,
        nonce,
        pools,
    })
}

// ------------------------------------------------------------ votes

fn seat(r: &mut Reader, c: &Committee) -> R<u32> {
    let s = r.u32()?;
    if s as usize >= c.seats() {
        return Err(WireError::OutOfRange("seat"));
    }
    Ok(s)
}

fn vote(r: &mut Reader, c: &Committee) -> R<Vote> {
    Ok(Vote {
        seat: seat(r, c)?,
        sig: hash_kes_sig(r, c.max_periods, c.rounds_per_period)?,
    })
}

fn short_vote(r: &mut Reader, c: &Committee) -> R<ShortVote> {
    Ok(ShortVote {
        seat: seat(r, c)?,
        sig: slot_sig(r, c.rounds_per_period)?,
    })
}

/// Decode a vote. The inverse of `Vote::encode`.
pub fn decode_vote(bytes: &[u8], c: &Committee) -> R<Vote> {
    let mut r = Reader::new(bytes);
    let v = vote(&mut r, c)?;
    r.finish()?;
    Ok(v)
}

/// Decode a short vote. The inverse of `ShortVote::encode`.
pub fn decode_short_vote(bytes: &[u8], c: &Committee) -> R<ShortVote> {
    let mut r = Reader::new(bytes);
    let v = short_vote(&mut r, c)?;
    r.finish()?;
    Ok(v)
}

fn anchor(r: &mut Reader, max_periods: u32) -> R<PeriodAnchor> {
    let period = r.u32()?;
    if period >= max_periods {
        return Err(WireError::OutOfRange("kes period"));
    }
    Ok(PeriodAnchor {
        period,
        pub_seed: r.node()?,
        bottom_root: r.node()?,
        top_wots: r.nodes("top wots signature", hashkes::LEN)?,
        top_path: r.nodes("top path", depth(u64::from(max_periods)))?,
    })
}

/// Decode a hash-KES period anchor for a key with `max_periods` periods.
/// The inverse of `PeriodAnchor::encode`. `decode_anchor` does the same for
/// a vote committee's key parameters.
pub fn decode_period_anchor(bytes: &[u8], max_periods: u32) -> R<PeriodAnchor> {
    let mut r = Reader::new(bytes);
    let a = anchor(&mut r, max_periods)?;
    r.finish()?;
    Ok(a)
}

/// Decode the per-slot half of a hash-KES signature, as `SlotSig::encode`
/// writes it, for periods of `slots_per_period` slots.
pub fn decode_slot_sig(bytes: &[u8], slots_per_period: u64) -> R<SlotSig> {
    let mut r = Reader::new(bytes);
    let s = slot_sig(&mut r, slots_per_period)?;
    r.finish()?;
    Ok(s)
}

/// Decode a vote-key period anchor. The inverse of `PeriodAnchor::encode`.
pub fn decode_anchor(bytes: &[u8], c: &Committee) -> R<PeriodAnchor> {
    let mut r = Reader::new(bytes);
    let a = anchor(&mut r, c.max_periods)?;
    r.finish()?;
    Ok(a)
}

// ------------------------------------------------------------ AURA seals

/// Decode a post-quantum AURA seal (`aura::AuraSeal::encode`): tag 1 and a
/// full hash-KES signature, or tag 2 and the per-turn half.
pub fn decode_aura_seal(
    bytes: &[u8],
    max_periods: u32,
    turns_per_period: u64,
) -> R<crate::aura::AuraSeal> {
    let mut r = Reader::new(bytes);
    let seal = match r.u8()? {
        1 => crate::aura::AuraSeal::Full(hash_kes_sig(&mut r, max_periods, turns_per_period)?),
        2 => crate::aura::AuraSeal::Short(slot_sig(&mut r, turns_per_period)?),
        got => {
            return Err(WireError::BadTag {
                what: "aura seal",
                got,
            })
        }
    };
    r.finish()?;
    Ok(seal)
}

// ------------------------------------------------------- Substrate headers

/// A SCALE compact integer in the one form `grandpa::scale_compact`
/// produces. A value carried in a wider mode than it needs, or in the
/// big-integer mode with a zero top byte, is a second encoding of that
/// value and is refused; so is a big integer wider than a `u64`.
fn scale_compact(r: &mut Reader) -> R<u64> {
    let first = r.u8()?;
    match first & 3 {
        0 => Ok(u64::from(first >> 2)),
        1 => {
            let v = u64::from(u16::from_le_bytes([first, r.u8()?]) >> 2);
            if v < 1 << 6 {
                return Err(WireError::NotCanonical("scale compact"));
            }
            Ok(v)
        }
        2 => {
            let mut b = [first, 0, 0, 0];
            b[1..].copy_from_slice(r.take(3)?);
            let v = u64::from(u32::from_le_bytes(b) >> 2);
            if v < 1 << 14 {
                return Err(WireError::NotCanonical("scale compact"));
            }
            Ok(v)
        }
        _ => {
            let len = usize::from(first >> 2) + 4;
            if len > 8 {
                return Err(WireError::OutOfRange("scale compact"));
            }
            let b = r.take(len)?;
            if b[len - 1] == 0 {
                return Err(WireError::NotCanonical("scale compact"));
            }
            let mut buf = [0u8; 8];
            buf[..len].copy_from_slice(b);
            let v = u64::from_le_bytes(buf);
            if v < 1 << 30 {
                return Err(WireError::NotCanonical("scale compact"));
            }
            Ok(v)
        }
    }
}

/// A SCALE byte string: a compact length, checked against the bytes
/// remaining before it drives the allocation, then that many bytes.
fn scale_bytes(r: &mut Reader) -> R<Vec<u8>> {
    let n = scale_compact(r)?;
    if n > r.remaining() as u64 {
        return Err(WireError::Truncated);
    }
    Ok(r.take(n as usize)?.to_vec())
}

fn digest_item(r: &mut Reader) -> R<DigestItem> {
    match r.u8()? {
        0 => Ok(DigestItem::Other(scale_bytes(r)?)),
        tag @ 4..=6 => {
            let id: [u8; 4] = r.take(4)?.try_into().unwrap();
            let b = scale_bytes(r)?;
            Ok(match tag {
                4 => DigestItem::Consensus(id, b),
                5 => DigestItem::Seal(id, b),
                _ => DigestItem::PreRuntime(id, b),
            })
        }
        got => Err(WireError::BadTag {
            what: "digest item",
            got,
        }),
    }
}

/// Decode the prototype's Substrate header (`grandpa::SubstrateHeader::encode`):
/// parent hash, compact block number, state and extrinsics roots, then a
/// compact count of digest items. Only the digest tags the prototype
/// models are accepted (0 other, 4 consensus, 5 seal, 6 pre-runtime); an
/// unmodelled tag is refused, not skipped. The block number must fit the
/// `u32` the struct carries, and the digest count is checked against the
/// bytes remaining (the smallest item is two bytes) before it sizes the
/// vector. `max_bytes` is the caller's cap, refused unread above it: no
/// Midnight limit is claimed, and the layout has not been checked against
/// a running Midnight node.
pub fn decode_substrate_header(bytes: &[u8], max_bytes: usize) -> R<SubstrateHeader> {
    if bytes.len() > max_bytes {
        return Err(WireError::TooLarge);
    }
    let mut r = Reader::new(bytes);
    let parent_hash = r.hash()?;
    let number =
        u32::try_from(scale_compact(&mut r)?).map_err(|_| WireError::OutOfRange("block number"))?;
    let state_root = r.hash()?;
    let extrinsics_root = r.hash()?;
    let count = scale_compact(&mut r)?;
    if count > (r.remaining() / 2) as u64 {
        return Err(WireError::Truncated);
    }
    let mut digest = Vec::with_capacity(count as usize);
    for _ in 0..count {
        digest.push(digest_item(&mut r)?);
    }
    r.finish()?;
    Ok(SubstrateHeader {
        parent_hash,
        number,
        state_root,
        extrinsics_root,
        digest,
    })
}

// ------------------------------------------------------------ certificates

/// Wire form of a Telescope certificate: start (4 bytes), the `u` chain
/// seat references (2 bytes each), then one vote per distinct seat in the
/// chain, in increasing seat order. Its length is `TelescopeCert::encoded_len`.
/// None when a chain seat does not fit its 2-byte reference (issue #310),
/// as [`encode_peras_cert`] refuses a count it cannot write: the old cast
/// wrote seat 65,536 as seat 0, byte-identical to the seat-0 certificate,
/// which the strict decoder then accepted as that other certificate.
/// None likewise when a ballot's fixed-width fields cannot be written
/// exactly (issue #433: a full vote's hash-KES offset past its 4-byte
/// field, or any node count past one byte).
pub fn encode_telescope<V: Ballot>(cert: &TelescopeCert<V>) -> Option<Vec<u8>> {
    let chain: Vec<u16> = cert
        .chain
        .iter()
        .map(|&s| u16::try_from(s).ok())
        .collect::<Option<_>>()?;
    let mut out = Vec::with_capacity(cert.encoded_len());
    out.extend_from_slice(&cert.start.to_le_bytes());
    for s in chain {
        out.extend_from_slice(&s.to_le_bytes());
    }
    for v in &cert.votes {
        v.encode_to(&mut out)?;
    }
    Some(out)
}

fn telescope<V>(
    bytes: &[u8],
    p: &TelescopeParams,
    c: &Committee,
    ballot: impl Fn(&mut Reader, &Committee) -> R<V>,
    seat_of: impl Fn(&V) -> u32,
) -> R<TelescopeCert<V>> {
    if !p.well_formed() {
        return Err(WireError::OutOfRange("telescope parameters"));
    }
    let mut r = Reader::new(bytes);
    let start = r.u32()?;
    if start >= p.starts {
        return Err(WireError::OutOfRange("telescope start"));
    }
    // u entries of 2 bytes: check they are present before allocating.
    if p.u.saturating_mul(2) > r.remaining() {
        return Err(WireError::Truncated);
    }
    let mut chain = Vec::with_capacity(p.u);
    for _ in 0..p.u {
        let s = u32::from(r.u16()?);
        if s as usize >= c.seats() {
            return Err(WireError::OutOfRange("seat"));
        }
        chain.push(s);
    }
    let mut distinct = chain.clone();
    distinct.sort_unstable();
    distinct.dedup();
    let mut votes = Vec::with_capacity(distinct.len());
    for &want in &distinct {
        let v = ballot(&mut r, c)?;
        if seat_of(&v) != want {
            return Err(WireError::NotCanonical("telescope votes"));
        }
        votes.push(v);
    }
    r.finish()?;
    Ok(TelescopeCert {
        start,
        chain,
        votes,
    })
}

/// Decode a Telescope certificate of full votes.
pub fn decode_telescope(bytes: &[u8], p: &TelescopeParams, c: &Committee) -> R<TelescopeCert> {
    telescope(bytes, p, c, vote, |v: &Vote| v.seat)
}

/// Decode a Telescope certificate of short votes.
pub fn decode_telescope_short(
    bytes: &[u8],
    p: &TelescopeParams,
    c: &Committee,
) -> R<TelescopeCert<ShortVote>> {
    telescope(bytes, p, c, short_vote, |v: &ShortVote| v.seat)
}

/// Decode a descendant-support Telescope certificate of full votes: each
/// ballot is the 32-byte block the vote signs, then the vote
/// (`vote::Support`). The chain rules are the plain certificate's.
pub fn decode_telescope_support(
    bytes: &[u8],
    p: &TelescopeParams,
    c: &Committee,
) -> R<TelescopeCert<Support>> {
    telescope(
        bytes,
        p,
        c,
        |r, c| {
            Ok(Support {
                block: r.hash()?,
                vote: vote(r, c)?,
            })
        },
        |s: &Support| s.vote.seat,
    )
}

/// The short-vote form of [`decode_telescope_support`].
pub fn decode_telescope_support_short(
    bytes: &[u8],
    p: &TelescopeParams,
    c: &Committee,
) -> R<TelescopeCert<Support<ShortVote>>> {
    telescope(
        bytes,
        p,
        c,
        |r, c| {
            Ok(Support {
                block: r.hash()?,
                vote: short_vote(r, c)?,
            })
        },
        |s: &Support<ShortVote>| s.vote.seat,
    )
}

/// One more vote of a certificate whose votes arrive once per seat in
/// increasing seat order, the order `verify_full` and `verify_alba`
/// require. The seat bound is the vote decoder's; a duplicate or a
/// reordering is refused here rather than decoded to a second encoding
/// of the same set.
fn ordered_vote(r: &mut Reader, c: &Committee, votes: &mut Vec<Vote>) -> R<()> {
    ordered_ballot(r, c, votes, vote)
}

/// [`ordered_vote`] for either ballot form, so the full- and short-vote
/// certificates share the one ordering rule.
fn ordered_ballot<V: Ballot>(
    r: &mut Reader,
    c: &Committee,
    votes: &mut Vec<V>,
    ballot: impl Fn(&mut Reader, &Committee) -> R<V>,
) -> R<()> {
    let v = ballot(r, c)?;
    if votes.last().is_some_and(|prev| prev.seat() >= v.seat()) {
        return Err(WireError::NotCanonical("certificate votes"));
    }
    votes.push(v);
    Ok(())
}

/// Wire form of a full-collection certificate, the layout
/// `FullCert::encoded_len` states: the votes back to back, with no count
/// prefix. No count is needed: a vote is fixed-size under the committee
/// (every hash-KES count byte must equal the length the parameters fix),
/// so the votes are self-delimiting and the count is the bytes present.
/// The votes are written in the order held; the decoder accepts only
/// increasing seat order. None when a vote's fixed-width fields
/// cannot be written exactly (issue #433: hash-KES offset past its
/// 4-byte field, or a node count past one byte), as the Telescope
/// and Peras encoders refuse what their layouts cannot carry.
pub fn encode_full_cert(cert: &FullCert) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(cert.encoded_len());
    for v in &cert.votes {
        v.encode_to(&mut out)?;
    }
    Some(out)
}

/// Decode a full-collection certificate. The inverse of
/// [`encode_full_cert`] for votes in increasing seat order.
///
/// The count-free layout has consequences, kept rather than papered
/// over: the empty input is the empty certificate, a prefix ending on a
/// vote boundary is a smaller certificate, and an extra in-order vote is
/// a larger one. Decoding is not validity — whether enough votes are
/// present is `verify_full`'s quorum, and the signatures are its check
/// too. No total cap of its own: no length prefix drives an allocation,
/// and strictly increasing seats below the committee size bound the
/// votes held by the committee's seats, work stopping at the first vote
/// past that.
/// A transport-level message cap is future work, as for justifications.
pub fn decode_full_cert(bytes: &[u8], c: &Committee) -> R<FullCert> {
    let mut r = Reader::new(bytes);
    let mut votes = Vec::new();
    while r.remaining() > 0 {
        ordered_vote(&mut r, c, &mut votes)?;
    }
    Ok(FullCert { votes })
}

/// Wire form of an ALBA lottery certificate, the layout
/// `AlbaCert::encoded_len` states: attempt (4 bytes), then the revealed
/// votes back to back, with no count prefix — the parameters fix the
/// count at `u`. The votes are written in the order held; the decoder
/// accepts only increasing seat order. None when a vote's
/// fixed-width fields cannot be written exactly (issue #433:
/// hash-KES offset past its 4-byte field, or a node count past one
/// byte).
pub fn encode_alba_cert(cert: &AlbaCert) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(cert.encoded_len());
    out.extend_from_slice(&cert.attempt.to_le_bytes());
    for v in &cert.votes {
        v.encode_to(&mut out)?;
    }
    Some(out)
}

/// Decode an ALBA lottery certificate. The inverse of
/// [`encode_alba_cert`] for an attempt in range and `u` votes in
/// increasing seat order: the attempt must be below `r_max` and exactly
/// `u` votes must be present, as a Telescope certificate's start and
/// chain are decoder rules, and trailing bytes are an error. No total
/// cap of its own: `u` fixed-size votes, and no length prefix drives an
/// allocation. Decoding is not validity — that the votes win the
/// lottery for the attempt, and that their signatures verify, stays
/// `verify_alba`'s check.
pub fn decode_alba_cert(bytes: &[u8], p: &AlbaParams, c: &Committee) -> R<AlbaCert> {
    if !p.well_formed() {
        return Err(WireError::OutOfRange("alba parameters"));
    }
    let mut r = Reader::new(bytes);
    let attempt = r.u32()?;
    if attempt >= p.r_max {
        return Err(WireError::OutOfRange("alba attempt"));
    }
    let mut votes = Vec::new();
    for _ in 0..p.u {
        ordered_vote(&mut r, c, &mut votes)?;
    }
    r.finish()?;
    Ok(AlbaCert { attempt, votes })
}

// ------------------------------------------------------- Peras certificates

/// The head both Peras envelopes carry: round (8 bytes), then the block
/// point, slot (8) and header hash (32). Unlike the plain certificates
/// above, a Peras envelope names its own round and certified block; it
/// still carries no tag for its form, so caller framing chooses the
/// decoder.
fn push_peras_head(out: &mut Vec<u8>, round: u64, point: &Point) {
    out.extend_from_slice(&round.to_le_bytes());
    out.extend_from_slice(&point.slot.to_le_bytes());
    out.extend_from_slice(&point.hash);
}

fn peras_head(r: &mut Reader) -> R<(u64, Point)> {
    Ok((
        r.u64()?,
        Point {
            slot: r.u64()?,
            hash: r.hash()?,
        },
    ))
}

/// Wire form of a Peras certificate, the layout `PerasCert::encoded_len`
/// states: round, slot, hash, a 2-byte vote count, then the votes back
/// to back, full or short. None when the votes cannot be carried in
/// that layout — more than the 2-byte count holds, as
/// [`encode_justification`] refuses a count it cannot write rather than
/// truncating it, or a ballot's fixed-width fields past their widths
/// (issue #433: a full vote's hash-KES offset past its 4-byte field,
/// or any node count past one byte). The votes are written in the
/// order held; the decoder
/// accepts only increasing seat order.
pub fn encode_peras_cert<V: Ballot>(cert: &PerasCert<V>) -> Option<Vec<u8>> {
    let count = u16::try_from(cert.votes.len()).ok()?;
    let mut out = Vec::with_capacity(cert.encoded_len());
    push_peras_head(&mut out, cert.round, &cert.point);
    out.extend_from_slice(&count.to_le_bytes());
    for v in &cert.votes {
        v.encode_to(&mut out)?;
    }
    Some(out)
}

fn peras_cert<V: Ballot>(
    bytes: &[u8],
    c: &Committee,
    ballot: impl Fn(&mut Reader, &Committee) -> R<V> + Copy,
) -> R<PerasCert<V>> {
    let mut r = Reader::new(bytes);
    let (round, point) = peras_head(&mut r)?;
    let count = usize::from(r.u16()?);
    // Strictly increasing seats below the committee size cannot number
    // more than the seats, and every vote carries at least its 4-byte
    // seat: both checked before a vote is read, and the vector grows
    // only as votes actually arrive, so the count prefix drives no
    // allocation.
    if count > c.seats() {
        return Err(WireError::OutOfRange("peras vote count"));
    }
    if count.saturating_mul(4) > r.remaining() {
        return Err(WireError::Truncated);
    }
    let mut votes = Vec::new();
    for _ in 0..count {
        ordered_ballot(&mut r, c, &mut votes, ballot)?;
    }
    r.finish()?;
    Ok(PerasCert {
        round,
        point,
        votes,
    })
}

/// Decode a Peras certificate of full votes. The inverse of
/// [`encode_peras_cert`] for votes in increasing seat order.
///
/// The parameter is the committee alone, not the `PerasCommittee`:
/// decoding needs only the seat bound and the hash-KES parameters,
/// while the chain id the votes are bound to and the weights the 3/4
/// quorum counts are the verifier's. No total cap of its own: the
/// count is refused past the committee's seats and checked against the
/// bytes left, and a vote is fixed-size under the committee. Decoding
/// is not validity — the signatures and the quorum stay
/// `PerasCert::verify`'s check, and a certificate below quorum, the
/// empty one included, decodes.
pub fn decode_peras_cert(bytes: &[u8], c: &Committee) -> R<PerasCert> {
    peras_cert(bytes, c, vote)
}

/// The short-vote form of [`decode_peras_cert`]; the anchors the short
/// votes hang from are `PerasCert::verify_short`'s book, not the wire's.
pub fn decode_peras_cert_short(bytes: &[u8], c: &Committee) -> R<PerasCert<ShortVote>> {
    peras_cert(bytes, c, short_vote)
}

/// Wire form of a Peras Telescope certificate, the layout
/// `PerasTelescopeCert::encoded_len` states: round, slot, hash, then
/// the Telescope certificate in [`encode_telescope`]'s form, full or
/// short votes. None exactly when the inner certificate's is (#310).
pub fn encode_peras_telescope_cert<V: Ballot>(cert: &PerasTelescopeCert<V>) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(cert.encoded_len());
    push_peras_head(&mut out, cert.round, &cert.point);
    out.extend_from_slice(&encode_telescope(&cert.cert)?);
    Some(out)
}

fn peras_telescope_cert<V: Ballot>(
    bytes: &[u8],
    p: &TelescopeParams,
    c: &Committee,
    ballot: impl Fn(&mut Reader, &Committee) -> R<V>,
) -> R<PerasTelescopeCert<V>> {
    let mut r = Reader::new(bytes);
    let (round, point) = peras_head(&mut r)?;
    // The inner certificate goes through the plain Telescope decoder,
    // trailing bytes included, so the two paths cannot drift apart.
    let cert = telescope(&r.b[r.pos..], p, c, ballot, |v: &V| v.seat())?;
    Ok(PerasTelescopeCert { round, point, cert })
}

/// Decode a Peras Telescope certificate of full votes. The inverse of
/// [`encode_peras_telescope_cert`]: the head, then the plain Telescope
/// decoder's rules (start in range, `u` chain seats below the committee
/// size, one vote per distinct chain seat in increasing seat order, no
/// trailing bytes). The committee alone, as for [`decode_peras_cert`]:
/// that the seats carry equal weight, and that the proof shows more
/// than `n_f` of them voted for the named point, stays
/// `PerasTelescopeCert::verify`'s check.
pub fn decode_peras_telescope_cert(
    bytes: &[u8],
    p: &TelescopeParams,
    c: &Committee,
) -> R<PerasTelescopeCert> {
    peras_telescope_cert(bytes, p, c, vote)
}

/// The short-vote form of [`decode_peras_telescope_cert`].
pub fn decode_peras_telescope_cert_short(
    bytes: &[u8],
    p: &TelescopeParams,
    c: &Committee,
) -> R<PerasTelescopeCert<ShortVote>> {
    peras_telescope_cert(bytes, p, c, short_vote)
}

// ------------------------------------------------------------ justifications

/// Wire form of a justification, the layout `Justification::encoded_len`
/// states: a 2-byte header count, then each header behind a 2-byte length.
/// None when the value cannot be carried in that layout, or when the
/// decoder would refuse its framing anyway: more headers than the count
/// holds, a header over [`MAX_HEADER_BYTES`], headers not strictly
/// increasing in the canonical `(block_no, hash)` order (a reordering or
/// a duplicate), or a header whose params-independent fixed widths
/// cannot be written exactly (issue #439: a hash-KES offset past its
/// 4-byte field shipped byte-identically to a smaller offset, a
/// 256-node field wrote a count byte of 0, and the ML-DSA vk/sig carry
/// no lengths, so a byte moved across their boundary was the same
/// header bytes). This envelope is not a hash input, so refusing here
/// touches no hash semantics; `Header::encode` and the block path stay
/// total. This takes no `Params`, so it does not check canonical
/// depths, periods, scheme shape or validity: a header with, say, a
/// wrong-depth iVRF path or an out-of-range KES period can still
/// encode here and be refused by the decoder.
pub fn encode_justification(j: &Justification) -> Option<Vec<u8>> {
    let count = u16::try_from(j.headers.len()).ok()?;
    let mut encoded = Vec::new();
    let mut prev = None;
    for h in &j.headers {
        if u8::try_from(h.body.leader_proof.path.len()).is_err()
            || h.kes_sig.as_ref().is_some_and(|s| !s.fits_fixed_widths())
        {
            return None;
        }
        let bytes = h.encode();
        if bytes.len() > MAX_HEADER_BYTES {
            return None;
        }
        let key = (h.body.block_no, h.hash());
        if prev.is_some_and(|p| p >= key) {
            return None;
        }
        prev = Some(key);
        encoded.push(bytes);
    }
    let mut out = Vec::with_capacity(2 + encoded.iter().map(|b| 2 + b.len()).sum::<usize>());
    out.extend_from_slice(&count.to_le_bytes());
    for bytes in &encoded {
        out.extend_from_slice(&u16::try_from(bytes.len()).ok()?.to_le_bytes());
        out.extend_from_slice(bytes);
    }
    Some(out)
}

/// Decode the justification headers shipped with a descendant-support
/// certificate. The inverse of [`encode_justification`] only for canonical
/// values whose headers also decode under the supplied parameters: the
/// count is checked against the bytes left before anything is allocated,
/// each header must fit its length prefix exactly and be at most
/// [`MAX_HEADER_BYTES`], and headers must arrive in canonical
/// `(block_no, hash)` order `Justification::build` produces, strictly
/// increasing, so a duplicate or a reordering is refused rather than
/// decoded to a second encoding of the same set.
pub fn decode_justification(bytes: &[u8], p: &Params) -> R<Justification> {
    let mut r = Reader::new(bytes);
    let count = usize::from(r.u16()?);
    // Every entry carries at least its 2-byte length.
    if count.saturating_mul(2) > r.remaining() {
        return Err(WireError::Truncated);
    }
    let mut headers: Vec<Header> = Vec::new();
    for _ in 0..count {
        let len = usize::from(r.u16()?);
        if len > MAX_HEADER_BYTES {
            return Err(WireError::TooLarge);
        }
        let mut hr = Reader::new(r.take(len)?);
        let h = header(&mut hr, p)?;
        hr.finish()?;
        if let Some(prev) = headers.last() {
            if (prev.body.block_no, prev.hash()) >= (h.body.block_no, h.hash()) {
                return Err(WireError::NotCanonical("justification headers"));
            }
        }
        headers.push(h);
    }
    r.finish()?;
    Ok(Justification { headers })
}

// ------------------------------------------------- GRANDPA justifications

/// Wire form of a GRANDPA justification, the layout
/// `GrandpaJustification::encoded_len` states: round (8 bytes), set id
/// (8), the commit target (hash, then a 4-byte number), a 4-byte
/// precommit count and each precommit (target hash and 4-byte number,
/// then the ballot), a 4-byte ancestry count and each ancestry header
/// behind a 4-byte length. The set id is carried on the wire but is not
/// a field of the value — `verify_with` takes it as a parameter — so it
/// is an argument here and part of the decoder's return. None when the
/// value cannot be carried in that layout, or when the decoder would
/// refuse its framing anyway: a commit or precommit target number past
/// its 4-byte field, a count past 4 bytes, an ancestry header past
/// 4 bytes of length, a ballot whose fixed-width fields cannot be
/// written exactly (issue #433), one seat twice among the precommits,
/// or ancestry headers not strictly increasing in the `(number, hash)`
/// order `GrandpaJustification::build` emits.
pub fn encode_grandpa_justification<V: Ballot>(
    j: &GrandpaJustification<SubstrateHeader, V>,
    set_id: u64,
) -> Option<Vec<u8>> {
    let mut seen = std::collections::HashSet::new();
    for sp in &j.commit.precommits {
        if !seen.insert(sp.vote.seat()) {
            return None;
        }
    }
    let mut prev = None;
    for h in &j.votes_ancestries {
        let key = (h.number, h.hash());
        if prev.is_some_and(|p| p >= key) {
            return None;
        }
        prev = Some(key);
    }
    let mut out = Vec::with_capacity(j.encoded_len());
    out.extend_from_slice(&j.round.to_le_bytes());
    out.extend_from_slice(&set_id.to_le_bytes());
    out.extend_from_slice(&j.commit.target_hash);
    out.extend_from_slice(&u32::try_from(j.commit.target_number).ok()?.to_le_bytes());
    out.extend_from_slice(&u32::try_from(j.commit.precommits.len()).ok()?.to_le_bytes());
    for sp in &j.commit.precommits {
        out.extend_from_slice(&sp.precommit.target_hash);
        out.extend_from_slice(
            &u32::try_from(sp.precommit.target_number)
                .ok()?
                .to_le_bytes(),
        );
        sp.vote.encode_to(&mut out)?;
    }
    out.extend_from_slice(&u32::try_from(j.votes_ancestries.len()).ok()?.to_le_bytes());
    for h in &j.votes_ancestries {
        let bytes = h.encode();
        out.extend_from_slice(&u32::try_from(bytes.len()).ok()?.to_le_bytes());
        out.extend_from_slice(&bytes);
    }
    Some(out)
}

fn grandpa_justification<V: Ballot>(
    bytes: &[u8],
    c: &Committee,
    max_bytes: usize,
    ballot: impl Fn(&mut Reader, &Committee) -> R<V>,
) -> R<(u64, GrandpaJustification<SubstrateHeader, V>)> {
    if bytes.len() > max_bytes {
        return Err(WireError::TooLarge);
    }
    let mut r = Reader::new(bytes);
    let round = r.u64()?;
    let set_id = r.u64()?;
    let target_hash = r.hash()?;
    let target_number = u64::from(r.u32()?);
    let count = r.u32()? as usize;
    // A seat can appear at most once in anything that verifies
    // (`verify_with` refuses a second precommit from it), so more
    // precommits than seats can never verify; and each precommit
    // carries at least its 36-byte target prefix, checked against the
    // bytes left before the vector grows. The vector grows only as
    // precommits arrive.
    if count > c.seats() {
        return Err(WireError::OutOfRange("grandpa precommit count"));
    }
    if count.saturating_mul(36) > r.remaining() {
        return Err(WireError::Truncated);
    }
    let mut precommits = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for _ in 0..count {
        let precommit = Precommit {
            target_hash: r.hash()?,
            target_number: u64::from(r.u32()?),
        };
        let vote = ballot(&mut r, c)?;
        if !seen.insert(vote.seat()) {
            return Err(WireError::NotCanonical("grandpa precommit voters"));
        }
        precommits.push(SignedPrecommit { precommit, vote });
    }
    let n_headers = r.u32()? as usize;
    // Every entry carries at least its 4-byte length.
    if n_headers.saturating_mul(4) > r.remaining() {
        return Err(WireError::Truncated);
    }
    let mut votes_ancestries = Vec::new();
    let mut prev = None;
    for _ in 0..n_headers {
        let len = r.u32()? as usize;
        let h = decode_substrate_header(r.take(len)?, max_bytes)?;
        let key = (h.number, h.hash());
        if prev.is_some_and(|p| p >= key) {
            return Err(WireError::NotCanonical("grandpa ancestry headers"));
        }
        prev = Some(key);
        votes_ancestries.push(h);
    }
    r.finish()?;
    Ok((
        set_id,
        GrandpaJustification {
            round,
            commit: Commit {
                target_hash,
                target_number,
                precommits,
            },
            votes_ancestries,
        },
    ))
}

/// Decode a GRANDPA justification of full hash-KES precommits. The
/// inverse of [`encode_grandpa_justification`]: the set id the wire
/// carries is returned alongside the value, a precommit count past the
/// committee's seats and a repeated precommit seat are refused, and
/// the ancestry headers must arrive in the strictly increasing
/// `(number, hash)` order `GrandpaJustification::build` emits, each
/// decoded from exactly its length-prefixed bytes by the Substrate
/// header decoder. `max_bytes` is the caller's cap, refused unread
/// above it: no Midnight limit is claimed, and the layout has not been
/// checked against a running Midnight node. Decoding is not validity —
/// the set id, target, signatures, ancestry use and threshold stay
/// `GrandpaJustification::verify`'s checks, so a structurally sound
/// justification carrying a header no precommit uses decodes and is
/// refused there (`UnusedHeaders`).
pub fn decode_grandpa_justification(
    bytes: &[u8],
    c: &Committee,
    max_bytes: usize,
) -> R<(u64, GrandpaJustification<SubstrateHeader>)> {
    grandpa_justification(bytes, c, max_bytes, vote)
}

/// The short-vote form of [`decode_grandpa_justification`]; the
/// anchors the short votes hang from are `verify_short`'s book, not
/// the wire's.
pub fn decode_grandpa_justification_short(
    bytes: &[u8],
    c: &Committee,
    max_bytes: usize,
) -> R<(u64, GrandpaJustification<SubstrateHeader, ShortVote>)> {
    grandpa_justification(bytes, c, max_bytes, short_vote)
}
