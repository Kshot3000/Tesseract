// Research-only batch WOTS+ verification: the public half of a hash-KES
// check, exactly tesseract::wots::pk_from_sig::<Blake2b>. Synthetic public
// inputs; no keys, no consensus integration. The CPU path and the CUDA path
// share every hash function below, and run.py compares both, byte for byte,
// with the Rust oracle before printing any time.
//
//   probe cpu [--sha256] in.bin out.bin            -> prints elapsed seconds
//   probe gpu [--sha256] in.bin out.bin [reps]     -> prints init, e2e median, kernel median (s)
//   probe gpu-capture [--sha256] in.bin out.bin reps trace.tsv [--no-poller]
//        issue #562: same per-rep work as gpu, plus an in-process NVML poller
//        thread (dynamically loaded, Linux or Windows) timestamping SM/memory
//        clocks, power, temperature and utilization; trace samples inside a
//        rep's kernel bracket are marked in_kernel. Prints the same 3 numbers
//        as gpu. Run on the Windows host: WSL's libnvidia-ml is a stub.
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
#include <atomic>
#include <mutex>
#include <thread>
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

// ---------------------------------------------------------------- SHA-256
// SHA-256 of buf[0..len), truncated to the first `out_len` bytes, with
// the same framing as b2b(): `buf` must have room to zero-pad its last
// block (the caller zeroes the tail before calling). Issue #546: the
// SHA-256 WOTS+ instance (src/wots.rs Sha256), same framing/tags as
// BLAKE2b-256, only the hash differs.
HD static u32 rotr32(u32 a, unsigned n) { return (a >> n) | (a << (32 - n)); }
HD static void sha256(u8 *buf, u32 len, u8 *out, int out_len) {
    const u32 k[64] = {
        0x428a2f98U, 0x71374491U, 0xb5c0fbcfU, 0xe9b5dba5U, 0x3956c25bU, 0x59f111f1U, 0x923f82a4U, 0xab1c5ed5U,
        0xd807aa98U, 0x12835b01U, 0x243185beU, 0x550c7dc3U, 0x72be5d74U, 0x80deb1feU, 0x9bdc06a7U, 0xc19bf174U,
        0xe49b69c1U, 0xefbe4786U, 0x0fc19dc6U, 0x240ca1ccU, 0x2de92c6fU, 0x4a7484aaU, 0x5cb0a9dcU, 0x76f988daU,
        0x983e5152U, 0xa831c66dU, 0xb00327c8U, 0xbf597fc7U, 0xc6e00bf3U, 0xd5a79147U, 0x06ca6351U, 0x14292967U,
        0x27b70a85U, 0x2e1b2138U, 0x4d2c6dfcU, 0x53380d13U, 0x650a7354U, 0x766a0abbU, 0x81c2c92eU, 0x92722c85U,
        0xa2bfe8a1U, 0xa81a664bU, 0xc24b8b70U, 0xc76c51a3U, 0xd192e819U, 0xd6990624U, 0xf40e3585U, 0x106aa070U,
        0x19a4c116U, 0x1e376c08U, 0x2748774cU, 0x34b0bcb5U, 0x391c0cb3U, 0x4ed8aa4aU, 0x5b9cca4fU, 0x682e6ff3U,
        0x748f82eeU, 0x78a5636fU, 0x84c87814U, 0x8cc70208U, 0x90befffaU, 0xa4506cebU, 0xbef9a3f7U, 0xc67178f2U};
    u32 h[8] = {0x6a09e667U, 0xbb67ae85U, 0x3c6ef372U, 0xa54ff53aU,
                0x510e527fU, 0x9b05688cU, 0x1f83d9abU, 0x5be0cd19U};
    const u32 nblocks = (len + 9 + 63) / 64;
    for (u32 j = len; j < nblocks * 64; j++) buf[j] = 0;
    buf[len] = 0x80;
    const u64 bits = u64(len) * 8;
    for (int j = 0; j < 8; j++) buf[nblocks * 64 - 1 - j] = u8(bits >> (8 * j));
    for (u32 blk = 0; blk < nblocks; blk++) {
        u32 w[64];
        for (int t = 0; t < 16; t++) {
            const u8 *p = buf + blk * 64 + t * 4;
            w[t] = (u32(p[0]) << 24) | (u32(p[1]) << 16) | (u32(p[2]) << 8) | u32(p[3]);
        }
        for (int t = 16; t < 64; t++) {
            const u32 s0 = rotr32(w[t - 15], 7) ^ rotr32(w[t - 15], 18) ^ (w[t - 15] >> 3);
            const u32 s1 = rotr32(w[t - 2], 17) ^ rotr32(w[t - 2], 19) ^ (w[t - 2] >> 10);
            w[t] = w[t - 16] + s0 + w[t - 7] + s1;
        }
        u32 a = h[0], b = h[1], c = h[2], d = h[3], e = h[4], f = h[5], g = h[6], hh = h[7];
        for (int t = 0; t < 64; t++) {
            const u32 S1 = rotr32(e, 6) ^ rotr32(e, 11) ^ rotr32(e, 25);
            const u32 ch = (e & f) ^ (~e & g);
            const u32 t1 = hh + S1 + ch + k[t] + w[t];
            const u32 S0 = rotr32(a, 2) ^ rotr32(a, 13) ^ rotr32(a, 22);
            const u32 maj = (a & b) ^ (a & c) ^ (b & c);
            const u32 t2 = S0 + maj;
            hh = g; g = f; f = e; e = d + t1; d = c; c = b; b = a; a = t1 + t2;
        }
        h[0] += a; h[1] += b; h[2] += c; h[3] += d; h[4] += e; h[5] += f; h[6] += g; h[7] += hh;
    }
    for (int j = 0; j < out_len; j++) out[j] = u8(h[j / 4] >> (8 * (3 - (j % 4))));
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
// `sha256` selects SHA-256 (issue #546) instead of BLAKE2b-256; the
// framing, tags and address layout are identical either way.
HD static void step(u8 *x, const u8 *ps, const u64 *a3, u64 i, u64 j, bool use_sha256) {
    u8 buf[128];
    Frame f{buf, 0};
    const u64 a[5] = {a3[0], a3[1], a3[2], i, j};
    f.tag("tesseract/hkes/f"); f.part(ps, N); f.addr(a, 5); f.part(x, N);
    if (use_sha256) sha256(buf, f.n, x, N); else b2b(buf, f.n, x, N);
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
HD static void chain_end(const u8 *rec, int i, u8 *end, bool use_sha256) {
    u64 a[3];
    read_addr(rec, a);
    const u8 *ps = rec, *msg = rec + N + 24, *sig = rec + 2 * N + 24;
    for (int k = 0; k < N; k++) end[k] = sig[i * N + k];
    for (u32 j = digit(msg, i); j < W - 1; j++) step(end, ps, a, u64(i), u64(j), use_sha256);
}
// th("tesseract/hkes/wots-pk", ps, addr, [35 ends]), 650 bytes.
HD static void wots_pk(const u8 *rec, const u8 *ends, u8 *out, bool use_sha256) {
    u8 buf[768];
    u64 a[3];
    read_addr(rec, a);
    Frame f{buf, 0};
    f.tag("tesseract/hkes/wots-pk"); f.part(rec, N); f.addr(a, 3); f.part(ends, LEN * N);
    if (use_sha256) sha256(buf, f.n, out, N); else b2b(buf, f.n, out, N);
}

#ifdef __CUDACC__
static void check(cudaError_t e) { if (e != cudaSuccess) throw std::runtime_error(cudaGetErrorString(e)); }
// One thread per (record, chain): the 35 chains of a signature are independent.
__global__ void chains(const u8 *in, u8 *ends, size_t n, bool use_sha256) {
    size_t t = size_t(blockIdx.x) * blockDim.x + threadIdx.x;
    if (t < n * LEN) chain_end(in + REC * (t / LEN), int(t % LEN), ends + N * t, use_sha256);
}
__global__ void keys(const u8 *in, const u8 *ends, u8 *out, size_t n, bool use_sha256) {
    size_t r = size_t(blockIdx.x) * blockDim.x + threadIdx.x;
    if (r < n) wots_pk(in + REC * r, ends + LEN * N * r, out + N * r, use_sha256);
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
    #if defined(__linux__) || defined(_WIN32)
    #if defined(__linux__)
    #include <dlfcn.h>
    #else
    #include <windows.h>
    #endif
    // Issue #562 capture: NVML is loaded dynamically (dlopen / LoadLibrary)
    // so the CI nvcc build needs no NVML link. The driver is always run
    // with CUDA_VISIBLE_DEVICES set to exactly one physical card, so NVML
    // handle 0 is that card. The poller thread only queries NVML; it never
    // touches the CUDA context, and its polling is concurrent with (not
    // serialized into) the timed reps. Note: WSL's libnvidia-ml.so.1 is a
    // stub (device lookup fails), so capture runs on the Windows host.
    struct CaptureSample {
        double t;
        uint32_t sm_mhz, mem_mhz, power_mw, temp_c, util_pct;
    };
    struct Capture {
        std::vector<CaptureSample> samples;
        std::vector<std::pair<double, double>> windows;  // host brackets around kernel launches + sync
        std::atomic<bool> stop{false};
        std::thread poller;
        void *lib = nullptr;
        void *dev = nullptr;  // nvmlDevice_t is a void* handle
        using FnInit = int (*)();
        using FnClock = int (*)(void *, int, unsigned *);
        using FnPower = int (*)(void *, unsigned *);
        using FnTemp = int (*)(void *, int, unsigned *);
        using FnUtil = int (*)(void *, void *);
        using FnByPci = int (*)(const char *, void **);
        using FnUInt = int (*)(void *, unsigned *);
        FnInit p_init = nullptr;
        FnClock p_clock = nullptr;
        FnPower p_power = nullptr;
        FnTemp p_temp = nullptr;
        FnUtil p_util = nullptr;
        FnByPci p_by_pci = nullptr;
        // Issue #569: PCIe link width/generation, same dynamic-load pattern.
        FnUInt p_max_width = nullptr;
        FnUInt p_curr_width = nullptr;
        FnUInt p_max_gen = nullptr;
        FnUInt p_curr_gen = nullptr;
        std::string pci_line;  // filled by load_for_pci(); one '# pci' header line
        struct UtilRates { uint32_t gpu; uint32_t mem; };
        void load() {
        #if defined(__linux__)
            lib = dlopen("libnvidia-ml.so.1", RTLD_NOW);
            if (!lib) throw std::runtime_error("gpu-capture: cannot dlopen libnvidia-ml.so.1");
            auto sym = [&](const char *n) -> void * {
                void *p = dlsym(lib, n);
                if (!p) throw std::runtime_error(std::string("gpu-capture: missing NVML symbol ") + n);
                return p;
            };
        #else
            lib = LoadLibraryA("nvml.dll");
            if (!lib) throw std::runtime_error("gpu-capture: cannot LoadLibrary nvml.dll");
            auto sym = [&](const char *n) -> void * {
                void *p = reinterpret_cast<void *>(GetProcAddress(static_cast<HMODULE>(lib), n));
                if (!p) throw std::runtime_error(std::string("gpu-capture: missing NVML symbol ") + n);
                return p;
            };
        #endif
            p_init = reinterpret_cast<FnInit>(sym("nvmlInit"));
            p_clock = reinterpret_cast<FnClock>(sym("nvmlDeviceGetClockInfo"));
            p_power = reinterpret_cast<FnPower>(sym("nvmlDeviceGetPowerUsage"));
            p_temp = reinterpret_cast<FnTemp>(sym("nvmlDeviceGetTemperature"));
            p_util = reinterpret_cast<FnUtil>(sym("nvmlDeviceGetUtilizationRates"));
            p_by_pci = reinterpret_cast<FnByPci>(sym("nvmlDeviceGetHandleByPciBusId_v2"));
            p_max_width = reinterpret_cast<FnUInt>(sym("nvmlDeviceGetMaxPcieLinkWidth"));
            p_curr_width = reinterpret_cast<FnUInt>(sym("nvmlDeviceGetCurrPcieLinkWidth"));
            p_max_gen = reinterpret_cast<FnUInt>(sym("nvmlDeviceGetMaxPcieLinkGeneration"));
            p_curr_gen = reinterpret_cast<FnUInt>(sym("nvmlDeviceGetCurrPcieLinkGeneration"));
        if (p_init() != 0) throw std::runtime_error("gpu-capture: nvmlInit failed");
    }
    // Resolve the NVML handle from the CUDA device's PCI bus id. On this
    // driver nvmlDeviceGetHandleByIndex returns Invalid Argument, while
    // the by-bus-id lookup works; the bus id also names the physical card
    // unambiguously under CUDA_VISIBLE_DEVICES remapping.
    void load_for_pci(const char *pci_bus_id) {
        if (p_by_pci(pci_bus_id, &dev) != 0)
            throw std::runtime_error(std::string("gpu-capture: nvmlDeviceGetHandleByPciBusId_v2 failed for ") + pci_bus_id);
        // Issue #569: record each PCIe query's RC; a failed query reports
        // its RC and no value, never a guessed width/generation.
        auto query = [&](FnUInt fn, const char *name) {
            unsigned v = 0;
            int rc = fn ? fn(dev, &v) : -1;
            return std::string(name) + "=" + (rc == 0 ? std::to_string(v) : "rc" + std::to_string(rc));
        };
        pci_line = "# pci bus_id=" + std::string(pci_bus_id) + " " + query(p_max_width, "max_width")
                   + " " + query(p_curr_width, "curr_width") + " " + query(p_max_gen, "max_gen")
                   + " " + query(p_curr_gen, "curr_gen");
    }
        void poll_loop(std::chrono::steady_clock::time_point t0) {
            while (!stop.load()) {
                CaptureSample s{};
                s.t = std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count();
                s.sm_mhz = s.mem_mhz = s.power_mw = s.temp_c = s.util_pct = 0;
                p_clock(dev, 0, &s.sm_mhz);   // NVML_CLOCK_SM
                // NVML_CLOCK_MEM (1) returns the SM clock on this driver build
                // (verified against nvidia-smi clocks.mem); type 2 reports the
                // memory clock there, so mem_mhz is read from type 2.
                p_clock(dev, 2, &s.mem_mhz);
                p_power(dev, &s.power_mw);
                p_temp(dev, 0, &s.temp_c);    // NVML_TEMPERATURE_GPU
                UtilRates u{};
                if (p_util(dev, &u) == 0) s.util_pct = u.gpu;
                std::lock_guard<std::mutex> lock(mutex);
                samples.push_back(s);
                std::this_thread::sleep_for(std::chrono::milliseconds(1));
            }
        }
        std::mutex mutex;
        // Issue #576: latest poller temperature, for the between-rep
        // cooldown wait. Returns false until the first sample lands.
        bool latest_temp(unsigned &temp) {
            std::lock_guard<std::mutex> lock(mutex);
            if (samples.empty()) return false;
            temp = samples.back().temp_c;
            return true;
        }
        void start(std::chrono::steady_clock::time_point t0) {
            poller = std::thread([this, t0] { poll_loop(t0); });
        }
        void finish() {
            stop.store(true);
            if (poller.joinable()) poller.join();
        }
    };
    #endif
    #endif

static std::string secs(double x) { char b[32]; std::snprintf(b, sizeof b, "%.9f", x); return b; }

int main(int argc, char **argv) try {
    if (argc < 4) throw std::runtime_error("usage: probe cpu|gpu|gpu-capture [--sha256] in.bin out.bin [reps|reps trace.tsv [--no-poller]]");
    const std::string mode = argv[1];
    const bool capture = mode == "gpu-capture";
    if (mode != "cpu" && mode != "gpu" && !capture) throw std::runtime_error("unknown mode");
    // --sha256 (issue #546) and --no-poller (issue #562) may appear anywhere
    // after the mode; the remaining positionals are in.bin, out.bin, reps
    // and, for gpu-capture, the trace path.
    bool use_sha256 = false, no_poller = false;
    int cooldown_temp = -1;  // issue #576: between-rep cooldown threshold (C), poller only
    std::vector<std::string> pos;
    for (int k = 2; k < argc; k++) {
        if (std::string(argv[k]) == "--sha256") use_sha256 = true;
        else if (std::string(argv[k]) == "--no-poller") no_poller = true;
        else if (std::string(argv[k]) == "--cooldown") {
            if (k + 1 >= argc) throw std::runtime_error("--cooldown needs a temperature");
            cooldown_temp = std::stoi(argv[++k]);
            if (cooldown_temp < 40 || cooldown_temp > 90)
                throw std::runtime_error("--cooldown temperature must be 40..90");
        }
        else pos.push_back(argv[k]);
    }
    if (capture) {
        if (pos.size() != 4) throw std::runtime_error("usage: probe gpu-capture [--sha256] in.bin out.bin reps trace.tsv [--no-poller]");
    } else if (pos.size() < 2 || pos.size() > 3) {
        throw std::runtime_error("usage: probe cpu|gpu [--sha256] in.bin out.bin [reps]");
    }
    int reps = 5;
    if (pos.size() >= 3) {
        if (mode != "gpu" && !capture) throw std::runtime_error("reps is for gpu mode");
        const std::string &rs = pos[2];
        size_t used = 0;
        reps = std::stoi(rs, &used);
        const int hi = capture ? 200 : 20;
        if (used != rs.size() || reps < 2 || reps > hi) throw std::runtime_error("reps out of range");
    }
    std::ifstream f(pos[0], std::ios::binary | std::ios::ate);
    (void)no_poller;  // only consulted by the CUDA capture path below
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
            for (int i = 0; i < LEN; i++) chain_end(in.data() + REC * r, i, ends.data() + N * i, use_sha256);
            wots_pk(in.data() + REC * r, ends.data(), out.data() + N * r, use_sha256);
        }
        report = secs(std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count());
    } else {
#ifdef __CUDACC__
#if defined(__linux__) || defined(_WIN32)
        Capture cap;
        const auto cap_t0 = std::chrono::steady_clock::now();
        if (capture && !no_poller) cap.load();
#endif
#if !defined(__linux__) && !defined(_WIN32)
        if (capture) throw std::runtime_error("gpu-capture requires Linux or Windows NVML");
#endif
        // Context creation, timed apart from the work so it is not hidden in it.
        auto t0 = std::chrono::steady_clock::now();
        check(cudaFree(nullptr));
        const double init = std::chrono::duration<double>(std::chrono::steady_clock::now() - t0).count();
#if defined(__linux__) || defined(_WIN32)
        if (capture && !no_poller) {
            char pci_bus_id[16];
            check(cudaDeviceGetPCIBusId(pci_bus_id, sizeof pci_bus_id, 0));
            cap.load_for_pci(pci_bus_id);
            cap.start(cap_t0);
        }
#endif
        std::vector<double> e2e, kern;
        std::vector<double> cool_waits;  // issue #576: seconds waited before each timed rep (0 for rep 1)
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
#if defined(__linux__) || defined(_WIN32)
                const auto bracket_start = capture ? std::chrono::steady_clock::now() : s;
#endif
                chains<<<unsigned((n * LEN + 127) / 128), 128>>>(di.p, de.p, n, use_sha256);
                check(cudaGetLastError());
                keys<<<unsigned((n + 127) / 128), 128>>>(di.p, de.p, dout.p, n, use_sha256);
                check(cudaGetLastError());
                check(cudaEventRecord(k1));
                check(cudaMemcpy(out.data(), dout.p, out.size(), cudaMemcpyDeviceToHost));
                check(cudaEventSynchronize(k1));
#if defined(__linux__) || defined(_WIN32)
                if (capture)
                    cap.windows.emplace_back(std::chrono::duration<double>(bracket_start - cap_t0).count(),
                                             std::chrono::duration<double>(std::chrono::steady_clock::now() - cap_t0).count());
#endif
                float ms = 0;
                check(cudaEventElapsedTime(&ms, k0, k1));
                if (rep > 0) kern.push_back(ms / 1e3);
            }
            if (rep > 0)
                e2e.push_back(std::chrono::duration<double>(std::chrono::steady_clock::now() - s).count());
            if (rep == 0) first = out;
            else if (out != first) throw std::runtime_error("GPU output changed between repetitions");
            // Issue #576 cooldown: before the next timed rep, if the
            // poller has seen the card at or above the threshold, wait
            // (200 ms checks, 20 s cap) until it falls below. Rep 1
            // waits 0. Poller-only; the no-poller control is unchanged.
#if defined(__linux__) || defined(_WIN32)
            if (capture && !no_poller && cooldown_temp >= 0 && rep >= 1 && rep < reps) {
                auto w0 = std::chrono::steady_clock::now();
                unsigned temp = 0;
                while (std::chrono::duration<double>(std::chrono::steady_clock::now() - w0).count() < 20.0
                       && cap.latest_temp(temp) && static_cast<int>(temp) >= cooldown_temp) {
                    std::this_thread::sleep_for(std::chrono::milliseconds(200));
                }
                cool_waits.push_back(std::chrono::duration<double>(std::chrono::steady_clock::now() - w0).count());
            } else if (capture && !no_poller && cooldown_temp >= 0 && rep >= 1) {
                cool_waits.push_back(0.0);  // last rep: no next rep to cool for
            }
#endif
        }
        cudaEventDestroy(k0); cudaEventDestroy(k1);
#if defined(__linux__) || defined(_WIN32)
        if (capture && !no_poller) cap.finish();
        if (capture) {
            std::ofstream tr(pos[3], std::ios::trunc);
            if (!tr) throw std::runtime_error("cannot open trace file");
            tr << "# issue #562 gpu-capture; t seconds since capture start; power in W; "
                  "in_kernel=1 iff t inside a rep host bracket (kernel launches + sync)\n"
               << "# mem_mhz read from nvmlDeviceGetClockInfo type 2: on this driver build type 1 (MEM) returns the SM clock\n";
            if (!no_poller && !cap.pci_line.empty()) tr << cap.pci_line << '\n';
            tr << "t\tsm_mhz\tmem_mhz\tpower_w\ttemp_c\tutil_pct\tin_kernel\n";
            for (const auto &sm : cap.samples) {
                int inside = 0;
                for (const auto &w : cap.windows) if (sm.t >= w.first && sm.t <= w.second) { inside = 1; break; }
                tr << secs(sm.t) << '\t' << sm.sm_mhz << '\t' << sm.mem_mhz << '\t'
                   << (sm.power_mw / 1000.0) << '\t' << sm.temp_c << '\t' << sm.util_pct << '\t' << inside << '\n';
            }
            // Issue #569: one summary line per timed rep (rep 1..reps;
            // windows[0] is the warm-up). kern/e2e are seconds here.
            for (size_t i = 0; i < kern.size() && i + 1 < cap.windows.size(); i++) {
            // Issue #576: rep-start state from the last poller sample at
            // or before the bracket start (pre-kernel, no new NVML call).
            const auto wstart = cap.windows[i + 1].first;
            const CaptureSample *pre = nullptr;
            for (const auto &sm : cap.samples) if (sm.t <= wstart) pre = &sm; else break;
            tr << "# rep " << (i + 1) << " kern_ms=" << secs(kern[i] * 1e3)
               << " e2e_s=" << secs(e2e[i]) << " win_start=" << secs(cap.windows[i + 1].first)
               << " win_end=" << secs(cap.windows[i + 1].second);
            if (pre) tr << " start_sm_mhz=" << pre->sm_mhz << " start_temp_c=" << pre->temp_c;
            // Issue #576 per-rep cooldown wait before this rep (cool_waits[j]
            // is the wait after timed rep j+1; rep 1 waited 0). 0 when
            // --cooldown was not used, so old traces stay comparable.
            double cool = (cooldown_temp >= 0 && !no_poller && i > 0 && i - 1 < cool_waits.size())
                              ? cool_waits[i - 1] : 0.0;
            tr << " cool_s=" << secs(cool);
            tr << '\n';
            }
            if (!no_poller) tr << "# samples=" << cap.samples.size() << " windows=" << cap.windows.size() << '\n';
            else tr << "# no-poller control; samples=0 windows=" << cap.windows.size() << '\n';
        }
#endif
        // Medians are over the timed repetitions only, never the warm-up.
        report = secs(init) + " " + secs(median(e2e)) + " " + secs(median(kern));
#else
        throw std::runtime_error("CUDA not compiled; no GPU result");
#endif
    }
    std::ofstream o(pos[1], std::ios::binary | std::ios::trunc);
    o.write(reinterpret_cast<const char *>(out.data()), std::streamsize(out.size()));
    o.close();
    if (!o) throw std::runtime_error("write failed");
    std::cout << report << "\n";
    return 0;
} catch (const std::exception &e) {
    std::cerr << e.what() << "\n";
    return 2;
}
