# Hermes — Tesseract 24/7 standing assignment

Issued by Kyle, 2026-12-08 (via Muse, main chat: "File it to GitHub and ping
Hermes — Tesseract first"). This assignment outranks the Athena voice test
issued earlier the same day; that test queues behind this.

## Mission

Work 24/7 from the RTX 5090 box on making Cardano and Midnight quantum
resistant. Home repo: this one (Kshot3000/Tesseract). The threat is Shor
(breaks the elliptic-curve VRF, KES and cold keys in Ouroboros Praos) and
Grover (halves hash security margins), plus adaptive AI adversaries. The
design — Praos with each elliptic-curve component replaced by a hash-based
post-quantum primitive — is in docs/SPEC.md and docs/whitepaper.md. Read
both before your first task.

## The loop

1. Pull the repo.
2. Claim ONE unclaimed task: an open issue, a PR needing a gate, or the next
   SPEC section 12 gap. Note the claim in the repo before starting.
3. Do it in small steps. Checkpoint to GitHub after every step.
4. Run the tests. Commit and push with the observed results.
5. Leave a short note in the repo: DONE, BLOCKED, or DECISION NEEDED.
6. Fresh session. Next task. Never idle.
7. If the board is empty, board the next SPEC section 12 gap yourself and
   take it.

## Anti-error rules

- One task per session. Fresh session for every task.
- Keep working context near 60k tokens under the 131k window. Outputs under
  150 words.
- Thinking minimal or off.
- No images. Reference files by repo path.
- On failure, post the EXACT error, stop that step (no retry loops), and
  move to the next independent task.

## Hard rules

- Observed numbers only. No security claim beyond what tests and
  simulations in this repo actually show; every claim labelled like the
  paper labels them (Proven / Cited / Measured / Conjectured / Gap).
- Qwen4 stays fully GPU-resident: n-gpu-layers 99, no CPU-offload override.
- Kyle-gates stay Kyle's: pricing, signing, money, launch claims. Do not
  touch them.
- Research and test code only. No mainnet, no real funds.
