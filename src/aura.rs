//! Midnight profile: post-quantum AURA block seals (SPEC §9).
//!
//! Midnight produces blocks with AURA: slots of fixed length, and the
//! author of slot `s` is `authorities[s % n]`, a schedule anyone can
//! compute. The author puts the slot in a pre-runtime digest, signs the hash
//! of the header so far (the *pre-hash*) with its sr25519 session key, and
//! appends the signature as the header's last digest item, the seal. A
//! quantum computer that recovers an authority's sr25519 key can seal blocks
//! in that authority's slots, so its blocks, and the equivocations it signs,
//! become forgeries.
//!
//! [`seal`] and [`AuraChainState::check_header`] keep AURA's header format
//! and Substrate's verification steps (`sc-consensus-aura`'s `check_header`)
//! and swap sr25519 for a hash-KES signature:
//!
//! 1. the last digest item is an AURA seal, and it is removed before the
//!    pre-hash is computed;
//! 2. exactly one AURA pre-runtime digest gives the slot, which must not be
//!    further ahead of the verifier's clock than the allowed drift, and
//!    must be after the parent's slot (`pallet_aura`'s "slot must
//!    increase");
//! 3. the expected author is `authorities[slot % n]`, and the seal must
//!    verify under that authority's key.
//!
//! **One-time keys.** A hash-KES key is a tree of one-time (WOTS+) keys. An
//! AURA author signs only in its own turns, every `n`-th slot, so the key's
//! leaves are indexed by the author's *turn* `(slot - first_slot) / n`, not
//! by the slot: the tree is `n` times smaller and the signature's path
//! shorter than a slot-indexed key, and every turn still has a key of its
//! own. A key signs a turn at most once, so an author cannot seal two
//! blocks for one slot with this key: AURA's equivocation becomes a key
//! leak the honest signer refuses.
//!
//! **Seal forms.** As with anchored headers on Cardano (SPEC §7b), the
//! per-period half of the signature (the anchor) need not ride in every
//! seal. An author's first block in a period on a branch carries the full
//! signature ([`AuraSeal::Full`]); verifying it yields the anchor, which the
//! chain state records. Later blocks in the period carry only the per-turn
//! half ([`AuraSeal::Short`]). The full form is refused once the anchor is
//! on the branch, so each header has one valid encoding. The state is
//! per branch, like Substrate's own import state: clone it at a fork.
//!
//! Every seal signs a point bound to Midnight's chain id and the AURA
//! protocol tag (`profile.rs`), and authors derive their seal key with
//! `profile::vote_key_seed(.., Protocol::MidnightAura, session)`, so no
//! one-time key of an operator's AURA key ever signs a GRANDPA vote or a
//! Cardano Peras vote.
//!
//! PROTOTYPE: not audited, and not Midnight's code. The header layout is
//! Substrate's (`grandpa::SubstrateHeader`) but has not been checked against
//! a running Midnight node. Authority-set changes are outside this module:
//! a new session is a new [`AuraConfig`].

use std::collections::HashMap;

use crate::grandpa::{DigestItem, SubstrateHeader};
use crate::hash::Hash;
use crate::hashkes::{self, HashKesSecret, HashKesSignature, PeriodAnchor, SlotSig};
use crate::profile::{bind, ChainId, Protocol};
use crate::wire::{self, WireError};

/// AURA's consensus engine id.
pub const AURA_ENGINE_ID: [u8; 4] = *b"aura";

/// One session's AURA parameters.
#[derive(Clone, Debug)]
pub struct AuraConfig {
    /// Midnight's chain id (genesis hash).
    pub chain: ChainId,
    /// The authorities' hash-KES public keys, in AURA order.
    pub authorities: Vec<Hash>,
    /// First slot of the session: turn 0 of every authority's key.
    pub first_slot: u64,
    /// An authority's turns per KES period.
    pub turns_per_period: u64,
    /// KES periods per key.
    pub max_periods: u32,
    /// How many slots ahead of the verifier's clock a header may be.
    pub allowed_drift: u64,
}

impl AuraConfig {
    /// Index of the authority whose slot this is, or `None` for a
    /// session with no authorities (issue #312): the fields are
    /// public, and the old modulo panicked on an empty session
    /// instead of refusing it.
    pub fn author_of(&self, slot: u64) -> Option<usize> {
        let n = u64::try_from(self.authorities.len()).ok()?;
        usize::try_from(slot.checked_rem(n)?).ok()
    }

    /// The (period, offset) of the author's one-time key for `slot`, if the
    /// slot is inside this key's lifetime. `None` for an empty
    /// session or `turns_per_period = 0` too (issue #312), so
    /// sealing and header checks refuse a malformed session.
    pub fn key_position(&self, slot: u64) -> Option<(u32, u64)> {
        let n = u64::try_from(self.authorities.len()).ok()?;
        let turn = slot.checked_sub(self.first_slot)?.checked_div(n)?;
        let period = turn.checked_div(self.turns_per_period)?;
        (period < u64::from(self.max_periods))
            .then(|| (period as u32, turn % self.turns_per_period))
    }
}

/// The point a seal signs: the chain, the AURA tag, the pre-hash and the
/// slot.
pub fn seal_point(chain: &ChainId, pre_hash: &Hash, slot: u64) -> Hash {
    bind(
        chain,
        Protocol::MidnightAura,
        &[pre_hash, &slot.to_le_bytes()],
    )
}

/// A post-quantum AURA seal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuraSeal {
    /// The full hash-KES signature: an author's first block of a period on
    /// a branch. It proves the period's anchor.
    Full(HashKesSignature),
    /// The per-turn half; the anchor is on the branch already.
    Short(SlotSig),
}

impl AuraSeal {
    /// `None` when the signature is past its fixed widths
    /// (issue #435: a full seal at offset `1 << 32` used to encode
    /// as the offset-0 seal).
    pub fn encode(&self) -> Option<Vec<u8>> {
        let mut inner = Vec::new();
        let tag = match self {
            AuraSeal::Full(s) => {
                s.encode(&mut inner)?;
                1
            }
            AuraSeal::Short(s) => {
                s.encode(&mut inner)?;
                2
            }
        };
        let mut out = vec![tag];
        out.extend_from_slice(&inner);
        Some(out)
    }
}

/// The slot an AURA header claims: its one AURA pre-runtime digest.
pub fn slot_of(header: &SubstrateHeader) -> Result<u64, AuraError> {
    let mut slots = header.digest.iter().filter_map(|d| match d {
        DigestItem::PreRuntime(id, b) if *id == AURA_ENGINE_ID => Some(b),
        _ => None,
    });
    let b = slots.next().ok_or(AuraError::NoSlot)?;
    if slots.next().is_some() {
        return Err(AuraError::MultipleSlots);
    }
    let bytes: [u8; 8] = b.as_slice().try_into().map_err(|_| AuraError::NoSlot)?;
    Ok(u64::from_le_bytes(bytes))
}

/// Seal `header`, which must already carry its AURA slot digest and no
/// seal. `anchored` says whether the author's anchor for this period is on
/// the branch the block extends (`AuraChainState::has_anchor`). Returns
/// `None` if the key is not the slot author's key or its tree shape
/// is not one this session can verify (issue #349, checked before
/// the forward-only key is touched), if the slot is not inside the
/// key's lifetime, if a full seal's offset is past its 4-byte field
/// (issue #435, also before the key is touched), or if the key
/// already signed this turn or a later one.
pub fn seal(
    cfg: &AuraConfig,
    mut header: SubstrateHeader,
    key: &mut HashKesSecret,
    anchored: bool,
) -> Option<SubstrateHeader> {
    let slot = slot_of(&header).ok()?;
    let (period, offset) = cfg.key_position(slot)?;
    // A full seal writes the offset in 4 bytes; refuse past that
    // before the forward-only key is touched, so an unencodable
    // seal never spends a one-time key (issue #435).
    if !anchored && u32::try_from(offset).is_err() {
        return None;
    }
    let pk = cfg.authorities.get(cfg.author_of(slot)?)?;
    if !key.matches_declared(pk, cfg.max_periods, cfg.turns_per_period, offset) {
        return None;
    }
    if !key.evolve_to(period) {
        return None;
    }
    let point = seal_point(&cfg.chain, &header.hash(), slot);
    let sig = key.sign(offset, &point)?;
    let seal = if anchored {
        AuraSeal::Short(sig.slot_part())
    } else {
        AuraSeal::Full(sig)
    };
    header
        .digest
        .push(DigestItem::Seal(AURA_ENGINE_ID, seal.encode()?));
    Some(header)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AuraError {
    /// The last digest item is not an AURA seal.
    NoSeal,
    /// No AURA pre-runtime slot digest, or a malformed one.
    NoSlot,
    /// More than one AURA pre-runtime digest.
    MultipleSlots,
    /// The seal's bytes do not decode.
    BadSeal(WireError),
    /// The slot is further ahead of the verifier's clock than allowed.
    SlotInFuture { slot: u64, now: u64 },
    /// The slot is not after the parent's.
    SlotNotIncreasing { slot: u64, parent: u64 },
    /// The slot is outside the authority's key lifetime.
    OutOfKeyRange,
    /// A short seal whose period anchor is not on this branch.
    NoAnchor { author: usize, period: u32 },
    /// A full seal for a period whose anchor is already on this branch.
    AnchorAlreadyOnChain { author: usize, period: u32 },
    /// The seal does not verify under the slot's author.
    BadSignature,
}

/// What a verifier remembers along one branch: the last slot and the
/// authorities' period anchors proved so far, by (public key, period)
/// — not author index (issue #319): a new session re-keys every
/// authority and resets periods, and this state carries across it
/// (it alone holds the slot-must-increase check), so an index-keyed
/// anchor would accept the retired session key and lock out its
/// successor.
#[derive(Clone, Debug, Default)]
pub struct AuraChainState {
    last_slot: Option<u64>,
    anchors: HashMap<(Hash, u32), PeriodAnchor>,
}

impl AuraChainState {
    /// Whether this key's anchor for this period is on the branch: if so
    /// its next seal there is the short form.
    pub fn has_anchor(&self, pk: &Hash, period: u32) -> bool {
        self.anchors.contains_key(&(*pk, period))
    }

    /// The anchor of `author`'s seals in this slot's period, if known.
    pub fn anchored_for(&self, cfg: &AuraConfig, slot: u64) -> bool {
        cfg.key_position(slot).is_some_and(|(p, _)| {
            cfg.author_of(slot)
                .is_some_and(|a| self.has_anchor(&cfg.authorities[a], p))
        })
    }

    /// Check an imported header as `sc-consensus-aura` does, then record
    /// its slot and any anchor its seal proves. Returns the slot and the
    /// author's index. On error the state is unchanged.
    pub fn check_header(
        &mut self,
        cfg: &AuraConfig,
        header: &SubstrateHeader,
        now: u64,
    ) -> Result<(u64, usize), AuraError> {
        let mut pre = header.clone();
        let seal_bytes = match pre.digest.pop() {
            Some(DigestItem::Seal(id, b)) if id == AURA_ENGINE_ID => b,
            _ => return Err(AuraError::NoSeal),
        };
        let slot = slot_of(&pre)?;
        if slot > now.saturating_add(cfg.allowed_drift) {
            return Err(AuraError::SlotInFuture { slot, now });
        }
        if let Some(parent) = self.last_slot {
            if slot <= parent {
                return Err(AuraError::SlotNotIncreasing { slot, parent });
            }
        }
        let author = cfg.author_of(slot).ok_or(AuraError::OutOfKeyRange)?;
        let (period, offset) = cfg.key_position(slot).ok_or(AuraError::OutOfKeyRange)?;
        let seal = wire::decode_aura_seal(&seal_bytes, cfg.max_periods, cfg.turns_per_period)
            .map_err(AuraError::BadSeal)?;
        let point = seal_point(&cfg.chain, &pre.hash(), slot);
        let learned = match &seal {
            AuraSeal::Full(s) => {
                if self.has_anchor(&cfg.authorities[author], period) {
                    return Err(AuraError::AnchorAlreadyOnChain { author, period });
                }
                let a = hashkes::verify_and_anchor(
                    &cfg.authorities[author],
                    cfg.max_periods,
                    cfg.turns_per_period,
                    period,
                    offset,
                    &point,
                    s,
                )
                .ok_or(AuraError::BadSignature)?;
                Some(a)
            }
            AuraSeal::Short(s) => {
                let a = self
                    .anchors
                    .get(&(cfg.authorities[author], period))
                    .ok_or(AuraError::NoAnchor { author, period })?;
                if !hashkes::verify_slot(a, cfg.turns_per_period, period, offset, &point, s) {
                    return Err(AuraError::BadSignature);
                }
                None
            }
        };
        if let Some(a) = learned {
            self.anchors.insert((cfg.authorities[author], period), a);
        }
        self.last_slot = Some(slot);
        Ok((slot, author))
    }
}
