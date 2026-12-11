// Research-only batch WOTS+ verification: the public half of a hash-KES
// check, exactly tesseract::wots::pk_from_sig::<Blake2b>. Synthetic public
// inputs; no keys, no consensus integration. The CPU path and the CUDA path
// share every hash function below, and run.py compares both, byte for byte,
// with the Rust oracle before printing any time.
//
//   probe cpu in.bin out.bin            -> prints elapsed seconds
//   probe gpu in.bin out.bin [reps]     -> prints init, e2e median, kernel median (s)
//
// Record: ps (16) | addr 3 x u64le (24) | digest (16) | 35 chain values (560).
// Output: the 16-byte public key each record implies.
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

constexpr int N = 16, LEN1 = 32, LEN = 35, W = 16;
constexpr size_t REC = N + 24 + N + LEN * N; // 616
constexpr size_t MAX_RECS = size_t(1) << 18;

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

// One chain step: th("tesseract/hkes/f", ps, [a0, a1, a2, i, j], [x]), 116 bytes.
HD static void step(u8 *x, const u8 *ps, const u64 *a3, u64 i, u64 j) {
    u8 buf[128];
    Frame f{buf, 0};
    const u64 a[5] = {a3[0], a3[1], a3[2], i, j};
    f.tag("tesseract/hkes/f"); f.part(ps, N); f.addr(a, 5); f.part(x, N);
    b2b(buf, f.n, x, N);
}
// Digit i of the 35 base-16 digits of a 16-byte digest (wots::digits).
HD static u32 digit(const u8 *msg, int i) {
    if (i < LEN1) return i % 2 ? msg[i / 2] & 15 : msg[i / 2] >> 4;
    u32 cs = 0;
    for (int k = 0; k < N; k++) cs += (W - 1 - (msg[k] >> 4)) + (W - 1 - (msg[k] & 15));
    return (cs >> (4 * (LEN - 1 - i))) & 15;
}
HD static void read_addr(const u8 *rec, u64 *a) {
    for (int k = 0; k < 3; k++) {
        u64 w = 0;
        for (int j = 0; j < 8; j++) w |= u64(rec[N + 8 * k + j]) << (8 * j);
        a[k] = w;
    }
}
// Chain i of record `rec`, from its digit to the end, into `end`.
HD static void chain_end(const u8 *rec, int i, u8 *end) {
    u64 a[3];
    read_addr(rec, a);
    const u8 *ps = rec, *msg = rec + N + 24, *sig = rec + 2 * N + 24;
    for (int k = 0; k < N; k++) end[k] = sig[i * N + k];
    for (u32 j = digit(msg, i); j < W - 1; j++) step(end, ps, a, u64(i), u64(j));
}
// th("tesseract/hkes/wots-pk", ps, addr, [35 ends]), 650 bytes.
HD static void wots_pk(const u8 *rec, const u8 *ends, u8 *out) {
    u8 buf[768];
    u64 a[3];
    read_addr(rec, a);
    Frame f{buf, 0};
    f.tag("tesseract/hkes/wots-pk"); f.part(rec, N); f.addr(a, 3); f.part(ends, LEN * N);
    b2b(buf, f.n, out, N);
}

#ifdef __CUDACC__
static void check(cudaError_t e) { if (e != cudaSuccess) throw std::runtime_error(cudaGetErrorString(e)); }
// One thread per (record, chain): the 35 chains of a signature are independent.
__global__ void chains(const u8 *in, u8 *ends, size_t n) {
    size_t t = size_t(blockIdx.x) * blockDim.x + threadIdx.x;
    if (t < n * LEN) chain_end(in + REC * (t / LEN), int(t % LEN), ends + N * t);
}
__global__ void keys(const u8 *in, const u8 *ends, u8 *out, size_t n) {
    size_t r = size_t(blockIdx.x) * blockDim.x + threadIdx.x;
    if (r < n) wots_pk(in + REC * r, ends + LEN * N * r, out + N * r);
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
    if (bytes <= 0 || bytes % REC || size_t(bytes) / REC > MAX_RECS)
        throw std::runtime_error("input must hold 1..262144 records of 616 bytes");
    const size_t n = size_t(bytes) / REC;
    std::vector<u8> in(n * REC), out(n * N);
    f.seekg(0);
    if (!f.read(reinterpret_cast<char *>(in.data()), bytes)) throw std::runtime_error("read failed");
    std::string report;
    if (mode == "cpu") {
        auto t0 = std::chrono::steady_clock::now();
        std::vector<u8> ends(LEN * N);
        for (size_t r = 0; r < n; r++) {
            for (int i = 0; i < LEN; i++) chain_end(in.data() + REC * r, i, ends.data() + N * i);
            wots_pk(in.data() + REC * r, ends.data(), out.data() + N * r);
        }
        report = secs(std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count());
    } else {
#ifdef __CUDACC__
        // Context creation, timed apart from the work so it is not hidden in it.
        auto t0 = std::chrono::steady_clock::now();
        check(cudaFree(nullptr));
        const double init = std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count();
        std::vector<double> e2e, kern;
        std::vector<u8> first;
        cudaEvent_t k0, k1;
        check(cudaEventCreate(&k0)); check(cudaEventCreate(&k1));
        // Rep 0 is an unreported warm-up: it pays the kernel module load
        // cudaFree(nullptr) does not, and its output is still checked
        // against every timed repetition. `reps` timed reps follow.
        for (int rep = 0; rep <= reps; rep++) {
            // End to end per batch: allocate, copy in, both kernels, copy out, free.
            auto s = std::chrono::steady_clock::now();
            {
                DeviceBuffer di(in.size()), de(n * LEN * N), dout(out.size());
                check(cudaMemcpy(di.p, in.data(), in.size(), cudaMemcpyHostToDevice));
                check(cudaEventRecord(k0));
                chains<<<unsigned((n * LEN + 127) / 128), 128>>>(di.p, de.p, n);
                check(cudaGetLastError());
                keys<<<unsigned((n + 127) / 128), 128>>>(di.p, de.p, dout.p, n);
                check(cudaGetLastError());
                check(cudaEventRecord(k1));
                check(cudaMemcpy(out.data(), dout.p, out.size(), cudaMemcpyDeviceToHost));
                check(cudaEventSynchronize(k1));
                float ms = 0;
                check(cudaEventElapsedTime(&ms, k0, k1));
                if (rep > 0) kern.push_back(ms / 1e3);
            }
            if (rep > 0)
                e2e.push_back(std::chrono::duration<double>(std::chrono::steady_clock::now() - s).count());
            if (rep == 0) first = out;
            else if (out != first) throw std::runtime_error("GPU output changed between repetitions");
        }
        cudaEventDestroy(k0); cudaEventDestroy(k1);
        // Medians are over the timed repetitions only, never the warm-up.
        report = secs(init) + " " + secs(median(e2e)) + " " + secs(median(kern));
#else
        throw std::runtime_error("CUDA not compiled; no GPU result");
#endif
    }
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
