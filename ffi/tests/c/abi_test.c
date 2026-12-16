/* C test of the Tesseract ABI: links libtesseract_ffi.a and exercises
 * every exported function, the refusals included. Run by ffi/run-tests.sh.
 * Small parameters keep it fast: 8 KES periods of 64 slots, and a 100-slot
 * iVRF epoch. Seeds are fixed test values, not secrets. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "tesseract.h"

static int checks = 0, failures = 0;
#define CHECK(cond)                                                        \
  do {                                                                     \
    checks++;                                                              \
    if (!(cond)) {                                                         \
      failures++;                                                          \
      fprintf(stderr, "FAIL %s:%d: %s\n", __FILE__, __LINE__, #cond);      \
    }                                                                      \
  } while (0)
#define EQ(call, want) CHECK((call) == (want))

#define MP 8u
#define SPP 64u

static void fill(uint8_t *b, size_t n, uint8_t v) { memset(b, v, n); }

static void test_hkes(void) {
  uint8_t seed[32], pk[32], state[TESS_HKES_STATE_LEN], st2[TESS_HKES_STATE_LEN];
  fill(seed, 32, 0x11);
  tess_hkes *k = NULL, *r = NULL;
  const size_t L = tess_hkes_sig_len(MP, SPP);
  EQ(tess_hkes_sig_len(0, SPP), 0);
  EQ(tess_hkes_sig_len(MP, 0), 0);
  EQ(tess_hkes_sig_len(MP, TESS_HKES_MAX_SLOTS_PER_PERIOD + 1), 0);
  CHECK(L > 0);
  uint8_t *sig = malloc(L), *sig2 = malloc(L);
  size_t n = 0;
  const uint8_t msg[] = "header body bytes";
  const uint8_t other[] = "header body bytez";

  EQ(tess_hkes_generate(NULL, MP, SPP, &k), TESS_ERR_NULL);
  EQ(tess_hkes_generate(seed, 0, SPP, &k), TESS_ERR_PARAM);
  EQ(tess_hkes_generate(seed, MP, SPP, &k), TESS_OK);
  CHECK(k != NULL);
  EQ(tess_hkes_public_key(k, pk), TESS_OK);
  EQ(tess_hkes_period(k), 0u);
  EQ(tess_hkes_period(NULL), UINT32_MAX);

  /* sign, then verify */
  EQ(tess_hkes_sign(k, 3, msg, sizeof msg, sig, L, &n, state), TESS_OK);
  EQ(n, L);
  EQ(tess_hkes_verify(pk, MP, SPP, 0, 3, msg, sizeof msg, sig, n), TESS_OK);
  EQ(tess_hkes_verify(pk, MP, SPP, 0, 3, other, sizeof other, sig, n), TESS_INVALID);
  EQ(tess_hkes_verify(pk, MP, SPP, 0, 4, msg, sizeof msg, sig, n), TESS_INVALID);
  EQ(tess_hkes_verify(pk, MP, SPP, 1, 3, msg, sizeof msg, sig, n), TESS_INVALID);
  EQ(tess_hkes_verify(pk, MP + 8, SPP, 0, 3, msg, sizeof msg, sig, n), TESS_ERR_DECODE);
  EQ(tess_hkes_verify(pk, MP, SPP, 0, 3, msg, sizeof msg, sig, n - 1), TESS_ERR_DECODE);
  EQ(tess_hkes_verify(pk, MP, SPP, 0, 3, msg, sizeof msg, sig, 0), TESS_ERR_DECODE);
  EQ(tess_hkes_verify(pk, MP, SPP, 0, 3, msg, sizeof msg, NULL, n), TESS_ERR_NULL);
  {
    uint8_t wrong[32];
    memcpy(wrong, pk, 32);
    wrong[0] ^= 1;
    EQ(tess_hkes_verify(wrong, MP, SPP, 0, 3, msg, sizeof msg, sig, n), TESS_INVALID);
  }
  /* every single-bit flip in the signature is refused */
  {
    int accepted = 0;
    for (size_t i = 0; i < n; i++) {
      for (int b = 0; b < 8; b++) {
        memcpy(sig2, sig, n);
        sig2[i] ^= (uint8_t)(1u << b);
        if (tess_hkes_verify(pk, MP, SPP, 0, 3, msg, sizeof msg, sig2, n) == TESS_OK) accepted++;
      }
    }
    EQ(accepted, 0);
  }

  /* one-time-key reuse is refused */
  EQ(tess_hkes_sign(k, 3, other, sizeof other, sig2, L, &n, st2), TESS_ERR_REUSE);
  EQ(tess_hkes_sign(k, 2, other, sizeof other, sig2, L, &n, st2), TESS_ERR_REUSE);
  EQ(tess_hkes_sign(k, SPP, msg, sizeof msg, sig2, L, &n, st2), TESS_ERR_PARAM);
  /* a short buffer does not use up the slot */
  EQ(tess_hkes_sign(k, 5, msg, sizeof msg, sig2, L - 1, &n, st2), TESS_ERR_BUFFER);
  EQ(tess_hkes_sign(k, 5, msg, sizeof msg, sig2, L, &n, st2), TESS_OK);
  EQ(tess_hkes_verify(pk, MP, SPP, 0, 5, msg, sizeof msg, sig2, n), TESS_OK);
  {
    uint8_t now[TESS_HKES_STATE_LEN];
    EQ(tess_hkes_checkpoint(k, now), TESS_OK);
    CHECK(memcmp(now, st2, TESS_HKES_STATE_LEN) == 0);
  }

  /* restore from the checkpoint written with the slot-3 signature: slots up
   * to 3 stay refused, later ones sign */
  EQ(tess_hkes_restore(seed, MP, SPP, state, TESS_HKES_STATE_LEN, &r), TESS_OK);
  {
    uint8_t pk2[32];
    EQ(tess_hkes_public_key(r, pk2), TESS_OK);
    CHECK(memcmp(pk, pk2, 32) == 0);
  }
  EQ(tess_hkes_sign(r, 3, msg, sizeof msg, sig2, L, &n, st2), TESS_ERR_REUSE);
  EQ(tess_hkes_sign(r, 6, msg, sizeof msg, sig2, L, &n, st2), TESS_OK);
  EQ(tess_hkes_verify(pk, MP, SPP, 0, 6, msg, sizeof msg, sig2, n), TESS_OK);
  tess_hkes_free(r);
  r = NULL;
  {
    uint8_t bad[TESS_HKES_STATE_LEN];
    memcpy(bad, state, sizeof bad);
    bad[4] = 7; /* unknown tag */
    EQ(tess_hkes_restore(seed, MP, SPP, bad, sizeof bad, &r), TESS_ERR_DECODE);
    EQ(tess_hkes_restore(seed, MP, SPP, state, TESS_HKES_STATE_LEN - 1, &r), TESS_ERR_DECODE);
    CHECK(r == NULL);
  }

  /* evolution: forward only, earlier signatures still verify */
  EQ(tess_hkes_evolve_to(k, 2), TESS_OK);
  EQ(tess_hkes_period(k), 2u);
  EQ(tess_hkes_evolve_to(k, 1), TESS_ERR_PARAM);
  EQ(tess_hkes_evolve_to(k, MP), TESS_ERR_PARAM);
  EQ(tess_hkes_period(k), 2u);
  EQ(tess_hkes_sign(k, 0, msg, sizeof msg, sig2, L, &n, st2), TESS_OK);
  EQ(tess_hkes_verify(pk, MP, SPP, 2, 0, msg, sizeof msg, sig2, n), TESS_OK);
  EQ(tess_hkes_verify(pk, MP, SPP, 0, 3, msg, sizeof msg, sig, L), TESS_OK);
  EQ(tess_hkes_evolve_to(k, MP - 1), TESS_OK);
  EQ(tess_hkes_sign(k, SPP - 1, msg, sizeof msg, sig2, L, &n, st2), TESS_OK);
  EQ(tess_hkes_verify(pk, MP, SPP, MP - 1, SPP - 1, msg, sizeof msg, sig2, n), TESS_OK);

  tess_hkes_free(k);
  tess_hkes_free(NULL);
  free(sig);
  free(sig2);
}

static void test_anchored(void) {
  uint8_t seed[32], pk[32], state[TESS_HKES_STATE_LEN];
  fill(seed, 32, 0x99);
  tess_hkes *k = NULL;
  EQ(tess_hkes_generate(seed, MP, SPP, &k), TESS_OK);
  EQ(tess_hkes_public_key(k, pk), TESS_OK);
  const size_t AL = tess_hkes_anchor_len(MP), SL = tess_hkes_slot_sig_len(SPP);
  const size_t L = tess_hkes_sig_len(MP, SPP);
  EQ(AL, (size_t)(4 + 16 + 16 + 1 + 35 * 16 + 1 + 3 * 16));
  EQ(SL, (size_t)(1 + 35 * 16 + 1 + 6 * 16));
  EQ(tess_hkes_anchor_len(0), 0);
  EQ(tess_hkes_slot_sig_len(0), 0);
  uint8_t *a0 = malloc(AL), *a3 = malloc(AL), *a3b = malloc(AL), *bad = malloc(L);
  uint8_t *sig = malloc(L), *slot = malloc(SL);
  size_t n = 0, sn = 0;
  uint32_t per = 99;
  const uint8_t msg[] = "anchored header";

  EQ(tess_hkes_anchor(k, a0, AL - 1, &n), TESS_ERR_BUFFER);
  EQ(tess_hkes_anchor(k, a0, AL, &n), TESS_OK);
  EQ(n, AL);
  EQ(tess_hkes_verify_anchor(pk, MP, a0, AL, &per), TESS_OK);
  EQ(per, 0u);
  EQ(tess_hkes_verify_anchor(pk, MP, a0, AL - 1, &per), TESS_ERR_DECODE);
  {
    int accepted = 0;
    for (size_t i = 0; i < AL; i++)
      for (int b = 0; b < 8; b++) {
        memcpy(bad, a0, AL);
        bad[i] ^= (uint8_t)(1u << b);
        if (tess_hkes_verify_anchor(pk, MP, bad, AL, NULL) == TESS_OK) accepted++;
      }
    EQ(accepted, 0);
  }

  EQ(tess_hkes_sign(k, 4, msg, sizeof msg, sig, L, &n, state), TESS_OK);
  EQ(tess_hkes_slot_part(MP, SPP, sig, n, slot, SL - 1, &sn), TESS_ERR_BUFFER);
  EQ(tess_hkes_slot_part(MP, SPP, sig, n, slot, SL, &sn), TESS_OK);
  EQ(sn, SL);
  EQ(tess_hkes_slot_part(MP, SPP, sig, n - 1, slot, SL, &sn), TESS_ERR_DECODE);
  EQ(tess_hkes_verify_slot(a0, AL, MP, SPP, 0, 4, msg, sizeof msg, slot, SL), TESS_OK);
  EQ(tess_hkes_verify_slot(a0, AL, MP, SPP, 0, 5, msg, sizeof msg, slot, SL), TESS_INVALID);
  EQ(tess_hkes_verify_slot(a0, AL, MP, SPP, 1, 4, msg, sizeof msg, slot, SL), TESS_INVALID);
  EQ(tess_hkes_verify_slot(a0, AL, MP, SPP, 0, 4, msg, sizeof msg - 1, slot, SL), TESS_INVALID);
  EQ(tess_hkes_verify_slot(a0, AL, MP, SPP, 0, 4, msg, sizeof msg, slot, SL - 1), TESS_ERR_DECODE);
  {
    int accepted = 0;
    for (size_t i = 0; i < SL; i++)
      for (int b = 0; b < 8; b++) {
        memcpy(bad, slot, SL);
        bad[i] ^= (uint8_t)(1u << b);
        if (tess_hkes_verify_slot(a0, AL, MP, SPP, 0, 4, msg, sizeof msg, bad, SL) == TESS_OK) accepted++;
      }
    EQ(accepted, 0);
  }

  /* next period's anchor ahead of time, then the same anchor once there */
  EQ(tess_hkes_anchor_at(k, 3, a3, AL, &n), TESS_OK);
  EQ(tess_hkes_verify_anchor(pk, MP, a3, AL, &per), TESS_OK);
  EQ(per, 3u);
  EQ(tess_hkes_anchor_at(k, MP, a3b, AL, &n), TESS_ERR_PARAM);
  EQ(tess_hkes_evolve_to(k, 3), TESS_OK);
  EQ(tess_hkes_anchor_at(k, 1, a3b, AL, &n), TESS_ERR_PARAM);
  EQ(tess_hkes_anchor(k, a3b, AL, &n), TESS_OK);
  CHECK(memcmp(a3, a3b, AL) == 0);
  EQ(tess_hkes_sign(k, 0, msg, sizeof msg, sig, L, &n, state), TESS_OK);
  EQ(tess_hkes_slot_part(MP, SPP, sig, n, slot, SL, &sn), TESS_OK);
  EQ(tess_hkes_verify_slot(a3, AL, MP, SPP, 3, 0, msg, sizeof msg, slot, SL), TESS_OK);
  EQ(tess_hkes_verify_slot(a0, AL, MP, SPP, 3, 0, msg, sizeof msg, slot, SL), TESS_INVALID);

  tess_hkes_free(k);
  free(a0); free(a3); free(a3b); free(bad); free(sig); free(slot);
}

/* A monotonic anchor written in C: compare-and-advance on one key. */
typedef struct {
  uint8_t pk[32];
  int has, available, calls;
  uint32_t period;
  uint64_t offset;
} c_anchor;

static int32_t c_reserve(void *ctx, const uint8_t pk[32], uint32_t period, uint64_t offset) {
  c_anchor *a = ctx;
  a->calls++;
  if (!a->available) return 1;
  if (memcmp(a->pk, pk, 32) != 0) return 2;
  if (a->has && (period < a->period || (period == a->period && offset <= a->offset))) return 3;
  a->has = 1;
  a->period = period;
  a->offset = offset;
  return 0;
}

static void test_monotonic_anchor(void) {
  uint8_t seed[32], s3[TESS_HKES_STATE_LEN], st[TESS_HKES_STATE_LEN], res[TESS_HKES_STATE_LEN];
  fill(seed, 32, 0xab);
  const size_t L = tess_hkes_sig_len(MP, SPP);
  uint8_t *sig = malloc(L);
  size_t n = 0;
  const uint8_t m[] = "h";
  tess_hkes *k = NULL, *r = NULL;
  c_anchor a = {0};
  a.available = 1;
  EQ(tess_hkes_generate(seed, MP, SPP, &k), TESS_OK);
  EQ(tess_hkes_public_key(k, a.pk), TESS_OK);

  EQ(tess_hkes_sign_anchored(k, NULL, &a, 3, m, 1, sig, L, &n, st), TESS_ERR_NULL);
  EQ(tess_hkes_sign_anchored(k, c_reserve, &a, 3, m, 1, sig, L, &n, s3), TESS_OK);
  EQ(a.calls, 1);
  /* a slot the key knows is spent is refused before the anchor is asked */
  EQ(tess_hkes_sign_anchored(k, c_reserve, &a, 3, m, 1, sig, L, &n, st), TESS_ERR_REUSE);
  EQ(a.calls, 1);
  EQ(tess_hkes_sign_anchored(k, c_reserve, &a, 5, m, 1, sig, L, &n, st), TESS_OK);
  EQ(tess_hkes_verify(a.pk, MP, SPP, 0, 5, m, 1, sig, n), TESS_OK);
  /* unavailable: nothing signed, then the same slot works */
  a.available = 0;
  EQ(tess_hkes_sign_anchored(k, c_reserve, &a, 6, m, 1, sig, L, &n, st), TESS_ERR_ANCHOR);
  a.available = 1;
  EQ(tess_hkes_sign_anchored(k, c_reserve, &a, 6, m, 1, sig, L, &n, st), TESS_OK);
  tess_hkes_free(k);

  /* image rollback to the slot-3 checkpoint: plain restore would re-open
   * slots 4 to 6; anchored signing refuses them, and an anchored restore
   * resumes at the mark */
  EQ(tess_hkes_restore(seed, MP, SPP, s3, sizeof s3, &r), TESS_OK);
  EQ(tess_hkes_sign_anchored(r, c_reserve, &a, 4, m, 1, sig, L, &n, st), TESS_ERR_ANCHOR);
  tess_hkes_free(r);
  r = NULL;
  EQ(tess_hkes_restore_anchored(seed, MP, SPP, s3, sizeof s3, 1, a.period, a.offset, &r, res), TESS_OK);
  {
    uint8_t now[TESS_HKES_STATE_LEN];
    EQ(tess_hkes_checkpoint(r, now), TESS_OK);
    CHECK(memcmp(now, res, sizeof res) == 0);
    CHECK(res[4] == 1 && res[5] == 6); /* resumed at offset 6 */
  }
  EQ(tess_hkes_sign_anchored(r, c_reserve, &a, 6, m, 1, sig, L, &n, st), TESS_ERR_REUSE);
  EQ(tess_hkes_sign_anchored(r, c_reserve, &a, 7, m, 1, sig, L, &n, st), TESS_OK);
  tess_hkes_free(r);
  r = NULL;
  /* local ahead of the mark, and history with no mark: refused */
  EQ(tess_hkes_restore_anchored(seed, MP, SPP, st, sizeof st, 1, 0, 6, &r, res), TESS_ERR_ANCHOR);
  EQ(tess_hkes_restore_anchored(seed, MP, SPP, s3, sizeof s3, 0, 0, 0, &r, res), TESS_ERR_ANCHOR);
  CHECK(r == NULL);
  free(sig);
}

static void test_ivrf(void) {
  uint8_t seed[32], c[32], nonce[32], nonce2[32], lo[32], no[32], lv[32], nv[32];
  fill(seed, 32, 0x22);
  fill(nonce, 32, 0x33);
  fill(nonce2, 32, 0x34);
  const uint64_t S = 100;
  const size_t P = tess_ivrf_proof_len(S);
  EQ(P, (size_t)(32 + 1 + 32 * 7));
  EQ(tess_ivrf_proof_len(0), 0);
  uint8_t proof[512], bad[512];
  size_t n = 0;
  tess_ivrf *k = NULL;
  EQ(tess_ivrf_generate(seed, 5, 0, &k), TESS_ERR_PARAM);
  EQ(tess_ivrf_generate(seed, 5, S, &k), TESS_OK);
  EQ(tess_ivrf_commitment(k, c), TESS_OK);
  EQ(tess_ivrf_eval(k, S, nonce, lo, no, proof, sizeof proof, &n), TESS_ERR_PARAM);
  EQ(tess_ivrf_eval(k, 7, nonce, lo, no, proof, P - 1, &n), TESS_ERR_BUFFER);
  EQ(tess_ivrf_eval(k, 7, nonce, lo, no, proof, sizeof proof, &n), TESS_OK);
  EQ(n, P);
  EQ(tess_ivrf_verify(c, S, 7, nonce, proof, n, lv, nv), TESS_OK);
  CHECK(memcmp(lo, lv, 32) == 0 && memcmp(no, nv, 32) == 0);
  EQ(tess_ivrf_verify(c, S, 8, nonce, proof, n, lv, nv), TESS_INVALID);
  EQ(tess_ivrf_verify(c, S, S, nonce, proof, n, lv, nv), TESS_ERR_PARAM);
  EQ(tess_ivrf_verify(c, 2 * S, 7, nonce, proof, n, lv, nv), TESS_ERR_DECODE);
  EQ(tess_ivrf_verify(c, S, 7, nonce, proof, n - 1, lv, nv), TESS_ERR_DECODE);
  /* another nonce gives other outputs from the same proof */
  EQ(tess_ivrf_verify(c, S, 7, nonce2, proof, n, lv, nv), TESS_OK);
  CHECK(memcmp(lo, lv, 32) != 0 && memcmp(no, nv, 32) != 0);
  {
    int accepted = 0;
    for (size_t i = 0; i < n; i++) {
      for (int b = 0; b < 8; b++) {
        memcpy(bad, proof, n);
        bad[i] ^= (uint8_t)(1u << b);
        if (tess_ivrf_verify(c, S, 7, nonce, bad, n, lv, nv) == TESS_OK) accepted++;
      }
    }
    EQ(accepted, 0);
  }
  {
    uint8_t c2[32];
    memcpy(c2, c, 32);
    c2[31] ^= 0x80;
    EQ(tess_ivrf_verify(c2, S, 7, nonce, proof, n, lv, nv), TESS_INVALID);
  }
  tess_ivrf_free(k);
}

static void test_leader(void) {
  uint8_t lo[32], hi[32], is = 9;
  fill(lo, 32, 0x00);
  fill(hi, 32, 0xff);
  EQ(tess_leader_check(lo, 1, 20, 1, 10, &is), TESS_OK);
  EQ(is, 1);
  EQ(tess_leader_check(hi, 1, 20, 10, 10, &is), TESS_OK);
  EQ(is, 0);
  EQ(tess_leader_check(lo, 1, 20, 0, 10, &is), TESS_OK);
  EQ(is, 0);
  EQ(tess_leader_check(lo, 0, 20, 1, 10, &is), TESS_ERR_PARAM);
  EQ(tess_leader_check(lo, 11, 20, 1, 10, &is), TESS_ERR_PARAM);
  EQ(tess_leader_check(lo, 1, 20, 11, 10, &is), TESS_ERR_PARAM);
  EQ(tess_leader_check(lo, UINT64_MAX, UINT64_MAX, 1, 10, &is), TESS_ERR_PARAM);
  EQ(tess_leader_check(NULL, 1, 20, 1, 10, &is), TESS_ERR_NULL);
  /* Over many outputs, a pool with all the stake at f = 1/20 leads about
   * 5% of slots. The outputs come from iVRF evaluations. */
  {
    uint8_t seed[32], nonce[32], l[32], nn[32], pf[512];
    size_t n;
    fill(seed, 32, 0x44);
    fill(nonce, 32, 0x55);
    tess_ivrf *k = NULL;
    EQ(tess_ivrf_generate(seed, 0, 4000, &k), TESS_OK);
    int leads = 0;
    for (uint64_t i = 0; i < 4000; i++) {
      tess_ivrf_eval(k, i, nonce, l, nn, pf, sizeof pf, &n);
      tess_leader_check(l, 1, 20, 1, 1, &is);
      leads += is;
    }
    tess_ivrf_free(k);
    printf("leader check: %d of 4000 slots led at f = 1/20 with all the stake\n", leads);
    CHECK(leads > 140 && leads < 260);
  }
}

static void test_cold(void) {
  uint8_t seed[32], vk[TESS_COLD_VK_LEN], id[32], kes[32], hot[32], got[32], other_vk[TESS_COLD_VK_LEN];
  fill(seed, 32, 0x66);
  fill(kes, 32, 0x77);
  fill(hot, 32, 0x03); /* decompresses as a non-weak Ed25519 point */
  tess_cold *k = NULL, *k2 = NULL;
  EQ(tess_cold_generate(seed, &k), TESS_OK);
  EQ(tess_cold_vk(k, vk), TESS_OK);
  EQ(tess_pool_id(vk, id), TESS_OK);
  const size_t L0 = tess_opcert_len(0), L1 = tess_opcert_len(1);
  EQ(L0, (size_t)(1 + 1 + 32 + 8 + 4 + TESS_COLD_SIG_LEN));
  EQ(L1, L0 + 32);
  uint8_t *oc = malloc(L1), *bad = malloc(L1);
  size_t n = 0;
  EQ(tess_opcert_issue(k, 3, NULL, kes, 9, 4, oc, L0 - 1, &n), TESS_ERR_BUFFER);
  EQ(tess_opcert_issue(k, 3, NULL, kes, 9, 4, oc, L1, &n), TESS_OK);
  EQ(n, L0);
  EQ(tess_opcert_verify(vk, oc, n), TESS_OK);
  {
    uint8_t sid = 0, hc = 9;
    uint64_t ctr = 0;
    uint32_t sp = 0;
    EQ(tess_opcert_fields(oc, n, &sid, got, &ctr, &sp, &hc, NULL), TESS_OK);
    CHECK(sid == 3 && ctr == 9 && sp == 4 && hc == 0 && memcmp(got, kes, 32) == 0);
  }
  memcpy(bad, oc, n);
  bad[2] ^= 1; /* inside kes_pk */
  EQ(tess_opcert_verify(vk, bad, n), TESS_INVALID);
  memcpy(bad, oc, n);
  bad[n - 1] ^= 1; /* inside the SLH-DSA signature */
  EQ(tess_opcert_verify(vk, bad, n), TESS_INVALID);
  EQ(tess_opcert_verify(vk, oc, n - 1), TESS_ERR_DECODE);
  EQ(tess_opcert_verify(vk, oc, 0), TESS_ERR_DECODE);
  seed[0] ^= 1;
  EQ(tess_cold_generate(seed, &k2), TESS_OK);
  EQ(tess_cold_vk(k2, other_vk), TESS_OK);
  CHECK(memcmp(vk, other_vk, TESS_COLD_VK_LEN) != 0);
  EQ(tess_opcert_verify(other_vk, oc, n), TESS_INVALID);
  /* hybrid era: with a classical hot key */
  EQ(tess_opcert_issue(k, 2, hot, kes, 10, 5, oc, L1, &n), TESS_OK);
  EQ(n, L1);
  EQ(tess_opcert_verify(vk, oc, n), TESS_OK);
  {
    uint8_t sid = 0, hc = 0;
    uint64_t ctr = 0;
    uint32_t sp = 0;
    EQ(tess_opcert_fields(oc, n, &sid, got, &ctr, &sp, &hc, bad), TESS_OK);
    CHECK(sid == 2 && ctr == 10 && sp == 5 && hc == 1 && memcmp(bad, hot, 32) == 0);
  }
  tess_cold_free(k);
  tess_cold_free(k2);
  free(oc);
  free(bad);
}

int main(void) {
  EQ(tess_abi_version(), TESS_ABI_VERSION);
  CHECK(strcmp(tess_strerror(TESS_ERR_REUSE), "slot already signed: one-time key reuse refused") == 0);
  CHECK(strcmp(tess_strerror(12345), "unknown result code") == 0);
  test_hkes();
  test_anchored();
  test_monotonic_anchor();
  test_ivrf();
  test_leader();
  test_cold();
  printf("C ABI test: %d checks, %d failures\n", checks, failures);
  return failures ? 1 : 0;
}
