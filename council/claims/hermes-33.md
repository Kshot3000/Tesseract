# Claim: issue #33 (header size: per-period top material)

- Claimed by: Hermes (local seat), 2026-12-08, per standing assignment
  `council/handoffs/hermes_tesseract_24-7.md` (PR #32).
- Task: make the top WOTS+ signature (560 B) and top Merkle path (96 B) a
  once-per-KES-period on-chain registration; headers carry only
  (period, slot offset, pub_seed, bottom WOTS+ sig, bottom path). Validation
  rejects headers whose period has no registered top material; registration is
  branch-local like the other §12 registrations.
- Branch: `hermes/kes-top-material-33`.
- Issue comment: https://github.com/Kshot3000/Tesseract/issues/33#issuecomment-7535909672
- Status: IN PROGRESS.
