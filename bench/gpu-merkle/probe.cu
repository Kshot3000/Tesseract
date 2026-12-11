// Research-only batch of Tesseract Merkle parent hashes. No keys or consensus integration.
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <chrono>
#include <vector>
#include <fstream>
#include <iostream>
#include <stdexcept>
#include <limits>
#ifdef __CUDACC__
#include <cuda_runtime.h>
#define HD __host__ __device__
#else
#define HD
#endif
using u64 = uint64_t;
using u8 = uint8_t;
HD static u64 rotr(u64 a, unsigned n) { return (a >> n) | (a << (64-n)); }
HD static void mix(u64 *v, int a,int b,int c,int d,u64 x,u64 y) {
    v[a]+=v[b]+x; v[d]=rotr(v[d]^v[a],32);
    v[c]+=v[d]; v[b]=rotr(v[b]^v[c],24);
    v[a]+=v[b]+y; v[d]=rotr(v[d]^v[a],16);
    v[c]+=v[d]; v[b]=rotr(v[b]^v[c],63);
}
HD static void parent(const u8 *in,u8 *out) {
    const u64 iv[8]={0x6a09e667f3bcc908ULL,0xbb67ae8584caa73bULL,
      0x3c6ef372fe94f82bULL,0xa54ff53a5f1d36f1ULL,0x510e527fade682d1ULL,
      0x9b05688c2b3e6c1fULL,0x1f83d9abfb41bd6bULL,0x5be0cd19137e2179ULL};
    const u8 sigma[10][16]={
      {0,1,2,3,4,5,6,7,8,9,10,11,12,13,14,15},
      {14,10,4,8,9,15,13,6,1,12,0,2,11,7,5,3},
      {11,8,12,0,5,2,15,13,10,14,3,6,7,1,9,4},
      {7,9,3,1,13,12,11,14,2,6,5,10,4,0,15,8},
      {9,0,5,7,2,4,10,15,14,1,11,12,6,8,3,13},
      {2,12,6,10,0,11,8,3,4,13,7,5,15,14,1,9},
      {12,5,1,15,14,13,4,10,0,7,6,3,9,2,8,11},
      {13,11,7,14,12,1,3,9,5,0,15,4,8,6,2,10},
      {6,15,14,9,11,3,0,8,12,2,13,7,1,4,10,5},
      {10,2,8,4,7,6,1,5,15,11,9,14,3,12,13,0}};
    // Exactly hash::h("tesseract/merkle/node", &[left,right]).
    // u32le tag length + tag + u64le length + 32 bytes (twice).
    const char tag[]="tesseract/merkle/node";
    constexpr unsigned len=sizeof(tag)-1, total=4+len+2*(8+32);
    static_assert(total<=128,"single block only");
    u8 block[128]={};
    block[0]=len;
    for(unsigned j=0;j<len;j++) block[4+j]=tag[j];
    unsigned pos=4+len;
    for(int k=0;k<2;k++) {
        block[pos]=32; pos+=8;
        for(int j=0;j<32;j++) block[pos++]=in[k*32+j];
    }
    u64 m[16]={},h[8],v[16];
    for(int k=0;k<16;k++) for(int j=0;j<8;j++) m[k]|=u64(block[k*8+j])<<(8*j);
    for(int k=0;k<8;k++) { h[k]=iv[k]; v[k+8]=iv[k]; }
    h[0]^=0x01010020ULL;
    for(int k=0;k<8;k++) v[k]=h[k];
    v[12]^=total; v[14]=~v[14];
    for(int r=0;r<12;r++) {
        const u8 *s=sigma[r%10];
        mix(v,0,4,8,12,m[s[0]],m[s[1]]); mix(v,1,5,9,13,m[s[2]],m[s[3]]);
        mix(v,2,6,10,14,m[s[4]],m[s[5]]); mix(v,3,7,11,15,m[s[6]],m[s[7]]);
        mix(v,0,5,10,15,m[s[8]],m[s[9]]); mix(v,1,6,11,12,m[s[10]],m[s[11]]);
        mix(v,2,7,8,13,m[s[12]],m[s[13]]); mix(v,3,4,9,14,m[s[14]],m[s[15]]);
    }
    for(int k=0;k<4;k++) {
        u64 word=h[k]^v[k]^v[k+8];
        for(int j=0;j<8;j++) out[k*8+j]=u8(word>>(8*j));
    }
}
#ifdef __CUDACC__
static void check(cudaError_t e) { if(e!=cudaSuccess) throw std::runtime_error(cudaGetErrorString(e)); }
__global__ void batch(const u8 *in,u8 *out,size_t n) {
    size_t i=size_t(blockIdx.x)*blockDim.x+threadIdx.x;
    if(i<n) parent(in+64*i,out+32*i);
}
struct DeviceBuffer {
    u8 *p=nullptr;
    explicit DeviceBuffer(size_t n) { check(cudaMalloc(reinterpret_cast<void**>(&p),n)); }
    ~DeviceBuffer() { if(p) cudaFree(p); }
    DeviceBuffer(const DeviceBuffer&)=delete;
};
#endif
int main(int argc,char **argv) try {
    if(argc!=4) throw std::runtime_error("usage: probe cpu|gpu input.bin output.bin");
    const std::string mode=argv[1];
    if(mode!="cpu" && mode!="gpu") throw std::runtime_error("unknown mode");
    std::ifstream f(argv[2],std::ios::binary|std::ios::ate);
    auto bytes=f.tellg();
    if(bytes<=0 || bytes%64 || bytes>64LL*1048576) throw std::runtime_error("input must contain 1..1048576 pairs of 32-byte nodes");
    size_t n=static_cast<size_t>(bytes)/64;
    std::vector<u8> in(n*64),out(n*32);
    f.seekg(0); if(!f.read(reinterpret_cast<char*>(in.data()),bytes)) throw std::runtime_error("read failed");
    auto start=std::chrono::steady_clock::now();
    if(mode=="cpu") {
        for(size_t i=0;i<n;i++) parent(in.data()+64*i,out.data()+32*i);
    } else {
#ifdef __CUDACC__
        DeviceBuffer di(in.size()),dout(out.size());
        check(cudaMemcpy(di.p,in.data(),in.size(),cudaMemcpyHostToDevice));
        batch<<<(n+255)/256,256>>>(di.p,dout.p,n);
        check(cudaGetLastError()); check(cudaDeviceSynchronize());
        check(cudaMemcpy(out.data(),dout.p,out.size(),cudaMemcpyDeviceToHost));
#else
        throw std::runtime_error("CUDA not compiled; no GPU result");
#endif
    }
    auto elapsed=std::chrono::duration<double>(std::chrono::steady_clock::now()-start).count();
    std::ofstream o(argv[3],std::ios::binary|std::ios::trunc);
    o.write(reinterpret_cast<const char*>(out.data()),out.size()); o.close();
    if(!o) throw std::runtime_error("write failed");
    std::cout<<elapsed<<"\n";
    return 0;
} catch(const std::exception& e) { std::cerr<<e.what()<<"\n"; return 2; }
