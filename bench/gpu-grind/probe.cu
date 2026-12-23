// Research-only grinding-rate probe (docs/alien-gpu-plan.md, Stage 3c): how
// many candidate epoch nonces per second an attacker can score. Scoring one
// candidate is `slots` evaluations of Tesseract's iVRF leader output,
//   h("tesseract/ivrf/leader", [commitment, v_i, nonce, u64le(i)]),
// 161 framed bytes, 2 BLAKE2b compressions, each compared with the pool's
// stake boundary. Synthetic public inputs only; no keys, no consensus
// integration. The CPU path and the CUDA path share every function below,
// and run.py compares both, byte for byte, with the Rust oracle (which
// decides every output with leader::is_leader_exact) before printing a time.
//
//   probe cpu in.bin out.bin            -> prints elapsed seconds
//   probe gpu in.bin out.bin [reps]     -> prints init, e2e median, kernel median (s)
//
// in.bin: slots u64le | candidates u64le | commitment (32) |
//         3 boundaries, big-endian (96) | slots x v (32) | candidates x nonce (32).
// Output: per candidate, three u32le leader counts (one per boundary).
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <chrono>
#include <vector>
#include <fstream>
#include <iostream>
#include <stdexcept>
#include <string>
#include <algorithm>
#ifdef __CUDACC__
#include <cuda_runtime.h>
#define HD __host__ __device__
#else
#define HD
#endif
using u64 = uint64_t;
using u32 = uint32_t;
using u8 = uint8_t;

constexpr size_t HEAD = 144, H = 32, LEVELS = 3;
constexpr u64 MAX_SLOTS = u64(1) << 20, MAX_WORK = u64(1) << 28;

// ---------------------------------------------------------------- BLAKE2b-256
HD static u64 rotr(u64 a, unsigned n) { return (a >> n) | (a << (64 - n)); }
HD static void mix(u64 *v, int a, int b, int c, int d, u64 x, u64 y) {
    v[a] += v[b] + x; v[d] = rotr(v[d] ^ v[a], 32);
    v[c] += v[d]; v[b] = rotr(v[b] ^ v[c], 24);
    v[a] += v[b] + y; v[d] = rotr(v[d] ^ v[a], 16);
    v[c] += v[d]; v[b] = rotr(v[b] ^ v[c], 63);
}
HD static void compress(u64 *h, const u8 *block, u64 t, bool last) {
    const u64 iv[8] = {0x6a09e667f3bcc908ULL, 0xbb67ae8584caa73bULL, 0x3c6ef372fe94f82bULL,
                       0xa54ff53a5f1d36f1ULL, 0x510e527fade682d1ULL, 0x9b05688c2b3e6c1fULL,
                       0x1f83d9abfb41bd6bULL, 0x5be0cd19137e2179ULL};
    const u8 sigma[10][16] = {
        {0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15}, {14, 10, 4, 8, 9, 15, 13, 6, 1, 12, 0, 2, 11, 7, 5, 3},
        {11, 8, 12, 0, 5, 2, 15, 13, 10, 14, 3, 6, 7, 1, 9, 4}, {7, 9, 3, 1, 13, 12, 11, 14, 2, 6, 5, 10, 4, 0, 15, 8},
        {9, 0, 5, 7, 2, 4, 10, 15, 14, 1, 11, 12, 6, 8, 3, 13}, {2, 12, 6, 10, 0, 11, 8, 3, 4, 13, 7, 5, 15, 14, 1, 9},
        {12, 5, 1, 15, 14, 13, 4, 10, 0, 7, 6, 3, 9, 2, 8, 11}, {13, 11, 7, 14, 12, 1, 3, 9, 5, 0, 15, 4, 8, 6, 2, 10},
        {6, 15, 14, 9, 11, 3, 0, 8, 12, 2, 13, 7, 1, 4, 10, 5}, {10, 2, 8, 4, 7, 6, 1, 5, 15, 11, 9, 14, 3, 12, 13, 0}};
    u64 m[16], v[16];
    for (int k = 0; k < 16; k++) {
        u64 w = 0;
        for (int j = 0; j < 8; j++) w |= u64(block[k * 8 + j]) << (8 * j);
        m[k] = w;
    }
    for (int k = 0; k < 8; k++) { v[k] = h[k]; v[k + 8] = iv[k]; }
    v[12] ^= t;
    if (last) v[14] = ~v[14];
    for (int r = 0; r < 12; r++) {
        const u8 *s = sigma[r % 10];
        mix(v, 0, 4, 8, 12, m[s[0]], m[s[1]]); mix(v, 1, 5, 9, 13, m[s[2]], m[s[3]]);
        mix(v, 2, 6, 10, 14, m[s[4]], m[s[5]]); mix(v, 3, 7, 11, 15, m[s[6]], m[s[7]]);
        mix(v, 0, 5, 10, 15, m[s[8]], m[s[9]]); mix(v, 1, 6, 11, 12, m[s[10]], m[s[11]]);
        mix(v, 2, 7, 8, 13, m[s[12]], m[s[13]]); mix(v, 3, 4, 9, 14, m[s[14]], m[s[15]]);
    }
    for (int k = 0; k < 8; k++) h[k] ^= v[k] ^ v[k + 8];
}
// BLAKE2b-256 of buf[0..len), truncated to the first `out_len` bytes.
// `buf` must have room to zero-pad its last block to a multiple of 128.
HD static void b2b(u8 *buf, u32 len, u8 *out, int out_len) {
    u64 h[8] = {0x6a09e667f3bcc908ULL ^ 0x01010020ULL, 0xbb67ae8584caa73bULL, 0x3c6ef372fe94f82bULL,
                0xa54ff53a5f1d36f1ULL, 0x510e527fade682d1ULL, 0x9b05688c2b3e6c1fULL,
                0x1f83d9abfb41bd6bULL, 0x5be0cd19137e2179ULL};
    u32 off = 0;
    while (len - off > 128) { compress(h, buf + off, off + 128, false); off += 128; }
    for (u32 j = len; j < off + 128; j++) buf[j] = 0;
    compress(h, buf + off, len, true);
    for (int k = 0; k < out_len; k++) out[k] = u8(h[k / 8] >> (8 * (k % 8)));
}

// ---------------------------------------------------------------- framing
// H(u32le(len tag) || tag || for each part: u64le(len) || part), as hash::h.
struct Frame {
    u8 *b; u32 n;
    HD void raw(const u8 *p, u32 len) { for (u32 j = 0; j < len; j++) b[n + j] = p[j]; n += len; }
    HD void le(u64 x, int bytes) { for (int j = 0; j < bytes; j++) b[n + j] = u8(x >> (8 * j)); n += bytes; }
    HD void tag(const char *t) { u32 l = 0; while (t[l]) l++; le(l, 4); raw(reinterpret_cast<const u8 *>(t), l); }
    HD void part(const u8 *p, u32 len) { le(len, 8); raw(p, len); }
    HD void addr(const u64 *a, int k) { le(u64(8 * k), 8); for (int j = 0; j < k; j++) le(a[j], 8); }
};

// The leader output of slot `i` under candidate nonce `eta`.
HD static void leader_output(const u8 *commitment, const u8 *v, const u8 *eta, u64 i, u8 *y) {
    u8 buf[256];
    Frame f{buf, 0};
    f.tag("tesseract/ivrf/leader");
    f.part(commitment, H); f.part(v, H); f.part(eta, H);
    f.le(8, 8); f.le(i, 8);
    b2b(buf, f.n, y, H);
}
// y < t, both 32-byte big-endian integers (leader::is_leader_exact reads
// the output big-endian; the Rust oracle derives and pins each boundary).
HD static bool below(const u8 *y, const u8 *t) {
    for (size_t k = 0; k < H; k++)
        if (y[k] != t[k]) return y[k] < t[k];
    return false;
}
// Which of the three boundaries slot `i` of candidate `eta` leads under, as bits.
HD static u32 leads(const u8 *in, const u8 *eta, u64 i) {
    u8 y[H];
    leader_output(in + 16, in + HEAD + H * i, eta, i, y);
    u32 m = 0;
    for (size_t t = 0; t < LEVELS; t++) m |= u32(below(y, in + 48 + H * t)) << t;
    return m;
}

#ifdef __CUDACC__
static void check(cudaError_t e) { if (e != cudaSuccess) throw std::runtime_error(cudaGetErrorString(e)); }
// One thread per (candidate, slot). A leader is rare (about 0.5% to 1.5% of
// slots), so each hit adds to its candidate's count with an atomic.
__global__ void score(const u8 *in, u32 *counts, u64 slots, u64 cands) {
    u64 t = u64(blockIdx.x) * blockDim.x + threadIdx.x;
    if (t >= slots * cands) return;
    u64 k = t / slots, i = t % slots;
    u32 m = leads(in, in + HEAD + H * (slots + k), i);
    for (size_t l = 0; l < LEVELS; l++)
        if (m >> l & 1) atomicAdd(counts + LEVELS * k + l, 1u);
}
static double median(std::vector<double> v) {
    std::sort(v.begin(), v.end());
    const size_t m = v.size() / 2;
    return v.size() % 2 ? v[m] : (v[m - 1] + v[m]) / 2;  // as statistics.median
}
struct DeviceBuffer {
    u8 *p = nullptr;
    explicit DeviceBuffer(size_t n) { check(cudaMalloc(reinterpret_cast<void **>(&p), n)); }
    ~DeviceBuffer() { if (p) cudaFree(p); }
    DeviceBuffer(const DeviceBuffer &) = delete;
    DeviceBuffer &operator=(const DeviceBuffer &) = delete;
};
#endif

static std::string secs(double x) { char b[32]; std::snprintf(b, sizeof b, "%.9f", x); return b; }
static u64 le64(const u8 *p) { u64 w = 0; for (int j = 0; j < 8; j++) w |= u64(p[j]) << (8 * j); return w; }

int main(int argc, char **argv) try {
    if (argc < 4 || argc > 5) throw std::runtime_error("usage: probe cpu|gpu in.bin out.bin [reps]");
    const std::string mode = argv[1];
    if (mode != "cpu" && mode != "gpu") throw std::runtime_error("unknown mode");
    int reps = 5;
    if (argc == 5) {
        if (mode != "gpu") throw std::runtime_error("reps is for gpu mode");
        size_t used = 0;
        reps = std::stoi(argv[4], &used);
        if (used != std::string(argv[4]).size() || reps < 2 || reps > 20) throw std::runtime_error("reps must be 2..20");
    }
    std::ifstream f(argv[2], std::ios::binary | std::ios::ate);
    const auto bytes = f.tellg();
    if (bytes < std::streamoff(HEAD)) throw std::runtime_error("input is shorter than its 144-byte header");
    u8 head[HEAD];
    f.seekg(0);
    if (!f.read(reinterpret_cast<char *>(head), HEAD)) throw std::runtime_error("read failed");
    const u64 slots = le64(head), cands = le64(head + 8);
    // Sizes are bounded before any multiplication or allocation.
    if (slots == 0 || slots > MAX_SLOTS || cands == 0 || cands > MAX_WORK / slots)
        throw std::runtime_error("slots must be 1..1048576 and candidates x slots 1..268435456");
    if (u64(bytes) != HEAD + H * (slots + cands)) throw std::runtime_error("input length does not match its header");
    std::vector<u8> in(size_t(bytes), 0);
    f.seekg(0);
    if (!f.read(reinterpret_cast<char *>(in.data()), bytes)) throw std::runtime_error("read failed");
    std::vector<u32> counts(size_t(cands) * LEVELS, 0);
    std::string report;
    if (mode == "cpu") {
        auto t0 = std::chrono::steady_clock::now();
        for (u64 k = 0; k < cands; k++)
            for (u64 i = 0; i < slots; i++) {
                u32 m = leads(in.data(), in.data() + HEAD + H * (slots + k), i);
                for (size_t l = 0; l < LEVELS; l++) counts[LEVELS * k + l] += m >> l & 1;
            }
        report = secs(std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count());
    } else {
#ifdef __CUDACC__
        // Context creation, timed apart from the work so it is not hidden in it.
        auto t0 = std::chrono::steady_clock::now();
        check(cudaFree(nullptr));
        const double init = std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count();
        std::vector<double> e2e, kern;
        std::vector<u32> first;
        cudaEvent_t k0, k1;
        check(cudaEventCreate(&k0)); check(cudaEventCreate(&k1));
        const size_t out_bytes = counts.size() * sizeof(u32);
        // Rep 0 is an unreported warm-up (it pays the kernel module load);
        // its output is still checked against every timed repetition.
        for (int rep = 0; rep <= reps; rep++) {
            // End to end per batch: allocate, copy in, kernel, copy out, free.
            auto s = std::chrono::steady_clock::now();
            {
                DeviceBuffer di(in.size()), dc(out_bytes);
                check(cudaMemcpy(di.p, in.data(), in.size(), cudaMemcpyHostToDevice));
                check(cudaMemset(dc.p, 0, out_bytes));
                check(cudaEventRecord(k0));
                score<<<unsigned((slots * cands + 127) / 128), 128>>>(di.p, reinterpret_cast<u32 *>(dc.p), slots, cands);
                check(cudaGetLastError());
                check(cudaEventRecord(k1));
                check(cudaMemcpy(counts.data(), dc.p, out_bytes, cudaMemcpyDeviceToHost));
                check(cudaEventSynchronize(k1));
                float ms = 0;
                check(cudaEventElapsedTime(&ms, k0, k1));
                if (rep > 0) kern.push_back(ms / 1e3);
            }
            if (rep > 0)
                e2e.push_back(std::chrono::duration<double>(std::chrono::steady_clock::now() - s).count());
            if (rep == 0) first = counts;
            else if (counts != first) throw std::runtime_error("GPU output changed between repetitions");
        }
        cudaEventDestroy(k0); cudaEventDestroy(k1);
        // Medians are over the timed repetitions only, never the warm-up.
        report = secs(init) + " " + secs(median(e2e)) + " " + secs(median(kern));
#else
        throw std::runtime_error("CUDA not compiled; no GPU result");
#endif
    }
    std::vector<u8> out(counts.size() * 4);
    for (size_t j = 0; j < counts.size(); j++)
        for (int b = 0; b < 4; b++) out[4 * j + b] = u8(counts[j] >> (8 * b));
    std::ofstream o(argv[3], std::ios::binary | std::ios::trunc);
    o.write(reinterpret_cast<const char *>(out.data()), std::streamsize(out.size()));
    o.close();
    if (!o) throw std::runtime_error("write failed");
    std::cout << report << "\n";
    return 0;
} catch (const std::exception &e) {
    std::cerr << e.what() << "\n";
    return 2;
}
