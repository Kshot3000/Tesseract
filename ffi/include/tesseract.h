/*
 * tesseract.h: C ABI for Tesseract's post-quantum primitives.
 *
 * Hash KES, the iVRF, the leader check, and the SLH-DSA cold key with its
 * operational certificates. Link with libtesseract_ffi (static or shared).
 * The library's source is ffi/src/lib.rs, and its safety contract is at the
 * top of that file:
 *   - Fixed-size inputs and outputs are exactly the stated number of bytes.
 *   - A (ptr, len) pair may have ptr == NULL only when len == 0.
 *   - Outputs are written only on TESS_OK.
 *   - Each handle is freed exactly once with its _free function, and not
 *     while another thread is inside a call on it. Short of that a handle
 *     may be shared between threads: it carries its own lock and calls on
 *     it serialize. The anchor reserve callback must not call back into
 *     the same handle.
 *   - A panic never crosses the boundary; it is returned as TESS_ERR_PANIC.
 *
 * Research prototype. Not audited. Not for production.
 * Copyright 2026 The Tesseract authors. Licensed under Apache-2.0.
 */
#ifndef TESSERACT_H
#define TESSERACT_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* ---- results ---------------------------------------------------------- */
#define TESS_OK          0   /* success; for a verification: valid           */
#define TESS_INVALID     1   /* a verification ran and failed                 */
#define TESS_ERR_NULL   -1   /* a required pointer was NULL                   */
#define TESS_ERR_PARAM  -2   /* a parameter is out of range                   */
#define TESS_ERR_REUSE  -3   /* hash KES: slot already signed, reuse refused  */
#define TESS_ERR_BUFFER -4   /* output buffer too small; nothing was done     */
#define TESS_ERR_DECODE -5   /* malformed encoding for these parameters       */
#define TESS_ERR_ANCHOR -6   /* monotonic anchor refused; nothing was signed  */
#define TESS_ERR_PANIC  -99  /* internal error caught at the boundary         */

#define TESS_ABI_VERSION 1u

#define TESS_HASH_LEN        32
#define TESS_HKES_STATE_LEN  13
#define TESS_COLD_VK_LEN     32
#define TESS_COLD_SIG_LEN    7856

#define TESS_HKES_MAX_SLOTS_PER_PERIOD (1ull << 20)
#define TESS_HKES_MAX_PERIODS          (1u << 16)
#define TESS_IVRF_MAX_SLOTS            (1ull << 21)

typedef struct TessHkes tess_hkes;
typedef struct TessIvrf tess_ivrf;
typedef struct TessCold tess_cold;

uint32_t    tess_abi_version(void);
const char *tess_strerror(int32_t code);

/* ---- hash KES ----------------------------------------------------------
 * WOTS+ one-time keys under a two-level Merkle tree: one top leaf per
 * period, and one bottom leaf per slot of the current period. Signatures
 * have a fixed length per parameter set (tess_hkes_sig_len).
 */
size_t  tess_hkes_sig_len(uint32_t max_periods, uint64_t slots_per_period);
int32_t tess_hkes_generate(const uint8_t seed[32], uint32_t max_periods,
                           uint64_t slots_per_period, tess_hkes **out);
int32_t tess_hkes_restore(const uint8_t seed[32], uint32_t max_periods,
                          uint64_t slots_per_period, const uint8_t *state,
                          size_t state_len, tess_hkes **out);
void    tess_hkes_free(tess_hkes *key);
int32_t tess_hkes_public_key(const tess_hkes *key, uint8_t pk_out[32]);
uint32_t tess_hkes_period(const tess_hkes *key); /* UINT32_MAX if NULL */
int32_t tess_hkes_evolve_to(tess_hkes *key, uint32_t period);
int32_t tess_hkes_checkpoint(const tess_hkes *key,
                             uint8_t state_out[TESS_HKES_STATE_LEN]);
/* Signs slot `offset` of the current period. On TESS_OK, persist
 * state_out durably BEFORE releasing the signature (write-ahead). */
int32_t tess_hkes_sign(tess_hkes *key, uint64_t offset, const uint8_t *msg,
                       size_t msg_len, uint8_t *sig_out, size_t sig_cap,
                       size_t *sig_len, uint8_t state_out[TESS_HKES_STATE_LEN]);
/* External monotonic anchor (src/anchor.rs). The callback reserves
 * (period, offset) for the key `pk`; return 0 only once that is durable and
 * strictly above the high-water mark. It must not unwind or throw, and
 * must not call back into the same handle (the signing call holds its lock). */
typedef int32_t (*tess_anchor_reserve_fn)(void *ctx, const uint8_t pk[32],
                                          uint32_t period, uint64_t offset);
/* As tess_hkes_sign, but reserves on the anchor before signing. A refusal
 * returns TESS_ERR_ANCHOR and signs nothing. */
int32_t tess_hkes_sign_anchored(tess_hkes *key, tess_anchor_reserve_fn reserve,
                                void *ctx, uint64_t offset, const uint8_t *msg,
                                size_t msg_len, uint8_t *sig_out, size_t sig_cap,
                                size_t *sig_len,
                                uint8_t state_out[TESS_HKES_STATE_LEN]);
/* Restore under the anchor's high-water mark: resumes at the mark after an
 * image rollback, and refuses (TESS_ERR_ANCHOR) a local state ahead of it.
 * state_out: the state resumed from; persist it before signing. */
int32_t tess_hkes_restore_anchored(const uint8_t seed[32], uint32_t max_periods,
                                   uint64_t slots_per_period,
                                   const uint8_t *state, size_t state_len,
                                   uint8_t has_high_water, uint32_t hw_period,
                                   uint64_t hw_offset, tess_hkes **out,
                                   uint8_t state_out[TESS_HKES_STATE_LEN]);
int32_t tess_hkes_verify(const uint8_t pk[32], uint32_t max_periods,
                         uint64_t slots_per_period, uint32_t period,
                         uint64_t offset, const uint8_t *msg, size_t msg_len,
                         const uint8_t *sig, size_t sig_len);

/* ---- anchored hash KES ---------------------------------------------------
 * A period anchor certifies one period's bottom root under the public key,
 * and is published once per period. Each header then carries only the slot
 * half: 834 bytes at Cardano's parameters. Verify an anchor once, keep it,
 * and check slot halves against it.
 */
size_t  tess_hkes_anchor_len(uint32_t max_periods);
size_t  tess_hkes_slot_sig_len(uint64_t slots_per_period);
/* Builds the current period's bottom tree if needed: call it at the start
 * of a period, off the path of any leader slot. */
int32_t tess_hkes_anchor(tess_hkes *key, uint8_t *out, size_t out_cap,
                         size_t *out_len);
int32_t tess_hkes_anchor_at(const tess_hkes *key, uint32_t period,
                            uint8_t *out, size_t out_cap, size_t *out_len);
int32_t tess_hkes_slot_part(uint32_t max_periods, uint64_t slots_per_period,
                            const uint8_t *sig, size_t sig_len, uint8_t *out,
                            size_t out_cap, size_t *out_len);
int32_t tess_hkes_verify_anchor(const uint8_t pk[32], uint32_t max_periods,
                                const uint8_t *anchor, size_t anchor_len,
                                uint32_t *period_out);
/* The anchor must already have passed tess_hkes_verify_anchor. */
int32_t tess_hkes_verify_slot(const uint8_t *anchor, size_t anchor_len,
                              uint32_t max_periods, uint64_t slots_per_period,
                              uint32_t period, uint64_t offset,
                              const uint8_t *msg, size_t msg_len,
                              const uint8_t *slot_sig, size_t slot_sig_len);

/* ---- iVRF ---------------------------------------------------------------
 * Hash-based indexed VRF (ePrint 2022/993): one committed value per slot.
 */
size_t  tess_ivrf_proof_len(uint64_t slots);
int32_t tess_ivrf_generate(const uint8_t master_seed[32], uint64_t epoch,
                           uint64_t slots, tess_ivrf **out);
void    tess_ivrf_free(tess_ivrf *key);
int32_t tess_ivrf_commitment(const tess_ivrf *key, uint8_t out[32]);
int32_t tess_ivrf_eval(const tess_ivrf *key, uint64_t index,
                       const uint8_t nonce[32], uint8_t leader_out[32],
                       uint8_t nonce_out[32], uint8_t *proof_out,
                       size_t proof_cap, size_t *proof_len);
int32_t tess_ivrf_verify(const uint8_t commitment[32], uint64_t slots,
                         uint64_t index, const uint8_t nonce[32],
                         const uint8_t *proof, size_t proof_len,
                         uint8_t leader_out[32], uint8_t nonce_out[32]);

/* ---- leader check -------------------------------------------------------
 * f = f_num / f_den in (0, 1/2]; stake <= total. Writes 1 or 0.
 */
int32_t tess_leader_check(const uint8_t output[32], uint64_t f_num,
                          uint64_t f_den, uint64_t stake, uint64_t total,
                          uint8_t *is_leader);

/* ---- cold key (SLH-DSA-SHA2-128s) and operational certificates ---------- */
size_t  tess_opcert_len(uint8_t has_classical);
int32_t tess_cold_generate(const uint8_t seed[32], tess_cold **out);
void    tess_cold_free(tess_cold *key);
int32_t tess_cold_vk(const tess_cold *key, uint8_t vk_out[TESS_COLD_VK_LEN]);
int32_t tess_pool_id(const uint8_t cold_vk[TESS_COLD_VK_LEN], uint8_t id_out[32]);
/* scheme_id must be registered; classical_vk is the 32-byte Ed25519 hot
 * key, required for 0x01/0x02/0x04/0x06 and NULL for 0x03/0x05/0x07.
 * Any other pair, or a present key that does not decompress as a
 * non-weak Ed25519 point, returns TESS_ERR_PARAM before signing. */
int32_t tess_opcert_issue(const tess_cold *key, uint8_t scheme_id,
                          const uint8_t *classical_vk, const uint8_t kes_pk[32],
                          uint64_t counter, uint32_t start_period,
                          uint8_t *out, size_t out_cap, size_t *out_len);
int32_t tess_opcert_verify(const uint8_t cold_vk[TESS_COLD_VK_LEN],
                           const uint8_t *opcert, size_t opcert_len);
int32_t tess_opcert_fields(const uint8_t *opcert, size_t opcert_len,
                           uint8_t *scheme_id, uint8_t kes_pk_out[32],
                           uint64_t *counter, uint32_t *start_period,
                           uint8_t *has_classical, uint8_t *classical_out);

#ifdef __cplusplus
}
#endif
#endif /* TESSERACT_H */
