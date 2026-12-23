/* Written by ir2c. Helpers for the translated program; needs GCC. */
typedef unsigned char u8;
typedef unsigned short u16;
typedef unsigned int u32;
typedef unsigned long long u64;
typedef signed char i8;
typedef short i16;
typedef int i32;
typedef long long i64;
typedef _Bool u1;
typedef float f32;
typedef double f64;
typedef u8 *P;
typedef __UINTPTR_TYPE__ UP;
typedef __INTPTR_TYPE__ IP;
_Static_assert(sizeof(u16) == 2 && sizeof(u32) == 4 && sizeof(u64) == 8 && sizeof(f64) == 8, "sizes");

#define AL(T, n) typedef T T##_a##n __attribute__((may_alias, aligned(n)));
#define ALL(T) AL(T, 1) AL(T, 2) AL(T, 4) AL(T, 8)
ALL(u8) ALL(u16) ALL(u32) ALL(u64) ALL(f32) ALL(f64) ALL(P)
#undef ALL
#undef AL

#define INL static inline __attribute__((always_inline, unused))
#define BARRIER() __asm__ volatile("" ::: "memory")

typedef union { u32 i; f32 f; } pun32;
typedef union { u64 i; f64 f; } pun64;
INL u32 f32_bits(f32 x) { pun32 p; p.f = x; return p.i; }
INL f32 bits_f32(u32 x) { pun32 p; p.i = x; return p.f; }
INL u64 f64_bits(f64 x) { pun64 p; p.f = x; return p.i; }
INL f64 bits_f64(u64 x) { pun64 p; p.i = x; return p.f; }
/* Round every f32 result that may have more digits. C does so already; the memory is for processors that do not. */
#ifdef IR2C_F32_STORED
INL f32 single(f32 x) { __asm__("" : "+m"(x)); return x; }
#else
#define single(x) (x)
#endif

/* ---- products of 64 bits ---- */
#ifdef IR2C_UMUL32
/* The header gives the machine's instruction, because the compiler's own use of it is not to be trusted:
   IR2C_UMUL32(hi, lo, a, b) and IR2C_SMUL32(hi, lo, a, b). */
INL u64 join64(u32 hi, u32 lo) {
#if __BYTE_ORDER__ == __ORDER_BIG_ENDIAN__
    union { struct { u32 hi, lo; } h; u64 v; } x;
#else
    union { struct { u32 lo, hi; } h; u64 v; } x;
#endif
    x.h.hi = hi;
    x.h.lo = lo;
    return x.v;
}
INL u64 umul32(u32 a, u32 b) {
    if (__builtin_constant_p(a) && __builtin_constant_p(b)) return (u64)a * b;
    u32 hi, lo;
    IR2C_UMUL32(hi, lo, a, b);
    return join64(hi, lo);
}
INL u64 smul32(u32 a, u32 b) {
    if (__builtin_constant_p(a) && __builtin_constant_p(b)) return (u64)((i64)(i32)a * (i32)b);
    u32 hi, lo;
    IR2C_SMUL32(hi, lo, a, b);
    return join64(hi, lo);
}
INL u64 mul64(u64 a, u64 b) {
    return umul32((u32)a, (u32)b) + ((u64)((u32)(a >> 32) * (u32)b + (u32)a * (u32)(b >> 32)) << 32);
}
INL u1 umulo32(u32 a, u32 b, u32 *r) { u64 x = umul32(a, b); *r = (u32)x; return x >> 32 != 0; }
INL u1 smulo32(u32 a, u32 b, u32 *r) { u64 x = smul32(a, b); *r = (u32)x; return (i64)x != (i32)x; }
INL u1 umulo64(u64 a, u64 b, u64 *r) {
    u32 ah = (u32)(a >> 32), bh = (u32)(b >> 32);
    u64 mid = umul32(ah, (u32)b) + umul32((u32)a, bh), lo = umul32((u32)a, (u32)b);
    *r = lo + (mid << 32);
    return (ah && bh) || mid >> 32 || *r < lo;
}
INL u1 smulo64(u64 a, u64 b, u64 *r) {
    u1 na = a >> 63, nb = b >> 63, o = umulo64(na ? -a : a, nb ? -b : b, r);
    if (na != nb) {
        o |= *r > 1ULL << 63;
        *r = -*r;
    } else o |= *r >> 63;
    return o;
}
#else
#define umul32(a, b) ((u64)(u32)(a) * (u32)(b))
#define smul32(a, b) ((u64)((i64)(i32)(a) * (i32)(b)))
#define mul64(a, b) ((u64)(a) * (u64)(b))
#define umulo32(a, b, r) __builtin_mul_overflow((u32)(a), (u32)(b), (u32 *)(r))
#define smulo32(a, b, r) __builtin_mul_overflow((i32)(a), (i32)(b), (i32 *)(r))
#define umulo64(a, b, r) __builtin_mul_overflow((u64)(a), (u64)(b), (u64 *)(r))
#define smulo64(a, b, r) __builtin_mul_overflow((i64)(a), (i64)(b), (i64 *)(r))
#endif

/* ---- 128-bit integers, which GCC lacks on 32-bit machines ---- */
#if __BYTE_ORDER__ == __ORDER_BIG_ENDIAN__
typedef struct { u64 hi, lo; } u128;
#else
typedef struct { u64 lo, hi; } u128;
#endif
INL u128 mk128(u64 hi, u64 lo) { u128 r; r.hi = hi; r.lo = lo; return r; }
INL u128 add128(u128 a, u128 b) { u64 lo = a.lo + b.lo; return mk128(a.hi + b.hi + (lo < a.lo), lo); }
INL u128 sub128(u128 a, u128 b) { return mk128(a.hi - b.hi - (a.lo < b.lo), a.lo - b.lo); }
INL u128 and128(u128 a, u128 b) { return mk128(a.hi & b.hi, a.lo & b.lo); }
INL u128 or128(u128 a, u128 b) { return mk128(a.hi | b.hi, a.lo | b.lo); }
INL u128 xor128(u128 a, u128 b) { return mk128(a.hi ^ b.hi, a.lo ^ b.lo); }
INL u128 shl128(u128 a, u128 s) {
    u32 n = (u32)s.lo;
    if (n >= 64) return mk128(a.lo << (n - 64), 0);
    return n ? mk128(a.hi << n | a.lo >> (64 - n), a.lo << n) : a;
}
INL u128 lshr128(u128 a, u128 s) {
    u32 n = (u32)s.lo;
    if (n >= 64) return mk128(0, a.hi >> (n - 64));
    return n ? mk128(a.hi >> n, a.lo >> n | a.hi << (64 - n)) : a;
}
INL u128 ashr128(u128 a, u128 s) {
    u32 n = (u32)s.lo;
    if (n >= 64) return mk128((u64)((i64)a.hi >> 63), (u64)((i64)a.hi >> (n - 64)));
    return n ? mk128((u64)((i64)a.hi >> n), a.lo >> n | a.hi << (64 - n)) : a;
}
INL u128 mul64x64(u64 a, u64 b) {
    u32 al = (u32)a, ah = (u32)(a >> 32), bl = (u32)b, bh = (u32)(b >> 32);
    u64 ll = umul32(al, bl), lh = umul32(al, bh), hl = umul32(ah, bl), hh = umul32(ah, bh);
    u64 mid = (ll >> 32) + (u32)lh + (u32)hl;
    return mk128(hh + (lh >> 32) + (hl >> 32) + (mid >> 32), mid << 32 | (u32)ll);
}
INL u128 mul128(u128 a, u128 b) {
    u128 r = mul64x64(a.lo, b.lo);
    r.hi += mul64(a.hi, b.lo) + mul64(a.lo, b.hi);
    return r;
}
INL u1 umulo128(u128 a, u128 b, u128 *r) {
    u128 x = mul64x64(a.hi, b.lo), y = mul64x64(a.lo, b.hi), z = mul64x64(a.lo, b.lo);
    u64 t = x.lo + y.lo, h = z.hi + t;
    u1 o = (a.hi && b.hi) || x.hi || y.hi || t < x.lo || h < t;
    *r = mk128(h, z.lo);
    return o;
}
INL u1 smulo128(u128 a, u128 b, u128 *r) {
    u1 na = a.hi >> 63, nb = b.hi >> 63, o;
    u128 zero = mk128(0, 0);
    o = umulo128(na ? sub128(zero, a) : a, nb ? sub128(zero, b) : b, r);
    if (na != nb) {
        o |= r->hi > 1ULL << 63 || (r->hi == 1ULL << 63 && r->lo);
        *r = sub128(zero, *r);
    } else o |= r->hi >> 63;
    return o;
}
/* Only what a product of two 128-bit numbers needs. */
typedef struct { u128 hi, lo; } u256;
INL u256 mk256(u128 hi, u128 lo) { u256 r; r.hi = hi; r.lo = lo; return r; }
INL u256 or256(u256 a, u256 b) { return mk256(or128(a.hi, b.hi), or128(a.lo, b.lo)); }
INL u1 ult128(u128 a, u128 b);
INL u256 add256(u256 a, u256 b) {
    u128 lo = add128(a.lo, b.lo);
    return mk256(add128(add128(a.hi, b.hi), mk128(0, ult128(lo, a.lo))), lo);
}
INL u256 shl256(u256 a, u256 s) {
    u32 n = (u32)s.lo.lo;
    if (n >= 128) return mk256(shl128(a.lo, mk128(0, n - 128)), mk128(0, 0));
    return n ? mk256(or128(shl128(a.hi, mk128(0, n)), lshr128(a.lo, mk128(0, 128 - n))), shl128(a.lo, mk128(0, n))) : a;
}
INL u256 lshr256(u256 a, u256 s) {
    u32 n = (u32)s.lo.lo;
    if (n >= 128) return mk256(mk128(0, 0), lshr128(a.hi, mk128(0, n - 128)));
    return n ? mk256(lshr128(a.hi, mk128(0, n)), or128(lshr128(a.lo, mk128(0, n)), shl128(a.hi, mk128(0, 128 - n)))) : a;
}
INL u256 mul256(u256 a, u256 b) {
    u128 x = mul64x64(a.lo.hi, b.lo.lo), y = mul64x64(a.lo.lo, b.lo.hi);
    u256 r = mk256(mul64x64(a.lo.hi, b.lo.hi), mul64x64(a.lo.lo, b.lo.lo));
    r = add256(r, mk256(mk128(0, x.hi), mk128(x.lo, 0)));
    r = add256(r, mk256(mk128(0, y.hi), mk128(y.lo, 0)));
    r.hi = add128(r.hi, add128(mul128(a.hi, b.lo), mul128(a.lo, b.hi)));
    return r;
}
INL u1 eq128(u128 a, u128 b) { return a.hi == b.hi && a.lo == b.lo; }
INL u1 ult128(u128 a, u128 b) { return a.hi < b.hi || (a.hi == b.hi && a.lo < b.lo); }
INL u1 slt128(u128 a, u128 b) { return (i64)a.hi < (i64)b.hi || (a.hi == b.hi && a.lo < b.lo); }

/* ---- bits ---- */
INL u32 ctlz32(u32 x) { return x ? (u32)__builtin_clz(x) : 32; }
INL u32 cttz32(u32 x) { return x ? 31 - (u32)__builtin_clz(x & -x) : 32; }
INL u32 ctpop32(u32 x) {
    x -= x >> 1 & 0x55555555;
    x = (x & 0x33333333) + (x >> 2 & 0x33333333);
    x = (x + (x >> 4)) & 0x0f0f0f0f;
    return (x * 0x01010101) >> 24;
}
INL u32 rev32(u32 x) {
    x = (x >> 1 & 0x55555555) | (x & 0x55555555) << 1;
    x = (x >> 2 & 0x33333333) | (x & 0x33333333) << 2;
    x = (x >> 4 & 0x0f0f0f0f) | (x & 0x0f0f0f0f) << 4;
    return __builtin_bswap32(x);
}
INL u64 ctlz64(u64 x) { return x >> 32 ? ctlz32((u32)(x >> 32)) : 32 + ctlz32((u32)x); }
INL u64 cttz64(u64 x) { return (u32)x ? cttz32((u32)x) : 32 + cttz32((u32)(x >> 32)); }
INL u64 ctpop64(u64 x) { return ctpop32((u32)x) + ctpop32((u32)(x >> 32)); }
INL u64 rev64(u64 x) { return (u64)rev32((u32)x) << 32 | rev32((u32)(x >> 32)); }
INL u128 ctlz128(u128 x) { return mk128(0, x.hi ? ctlz64(x.hi) : 64 + ctlz64(x.lo)); }
INL u128 cttz128(u128 x) { return mk128(0, x.lo ? cttz64(x.lo) : 64 + cttz64(x.hi)); }
INL u128 ctpop128(u128 x) { return mk128(0, ctpop64(x.lo) + ctpop64(x.hi)); }
INL u128 rev128(u128 x) { return mk128(rev64(x.lo), rev64(x.hi)); }
INL u128 bswap128(u128 x) { return mk128(__builtin_bswap64(x.lo), __builtin_bswap64(x.hi)); }

/* ---- floats ---- */
/* class bits as in LLVM: snan qnan -inf -norm -sub -0 +0 +sub +norm +inf */
INL u1 fpclass32(u32 b, u32 m) {
    u32 e = b >> 23 & 255, f = b & 0x7fffff, s = b >> 31, c;
    if (e == 255 && f) c = f >> 22 ? 1 : 0;
    else { u32 k = e == 255 ? 0 : e ? 1 : f ? 2 : 3; c = s ? 2 + k : 9 - k; }
    return m >> c & 1;
}
INL u1 fpclass64(u64 b, u32 m) {
    u32 h = (u32)(b >> 32), e = h >> 20 & 2047, s = h >> 31, c;
    u1 f = (h & 0xfffff) || (u32)b;
    if (e == 2047 && f) c = h >> 19 & 1;
    else { u32 k = e == 2047 ? 0 : e ? 1 : f ? 2 : 3; c = s ? 2 + k : 9 - k; }
    return m >> c & 1;
}
#define FMINMAX(T, S) \
INL T fminnum##S(T a, T b) { return a != a ? b : b != b ? a : a < b ? a : b < a ? b : __builtin_signbit(a) ? a : b; } \
INL T fmaxnum##S(T a, T b) { return a != a ? b : b != b ? a : a > b ? a : b > a ? b : __builtin_signbit(a) ? b : a; } \
INL T fminimum##S(T a, T b) { return a != a ? a : b != b ? b : fminnum##S(a, b); } \
INL T fmaximum##S(T a, T b) { return a != a ? a : b != b ? b : fmaxnum##S(a, b); }
FMINMAX(f32, 32)
FMINMAX(f64, 64)
INL f32 copysign32(f32 a, f32 b) { return bits_f32((f32_bits(a) & 0x7fffffff) | (f32_bits(b) & 0x80000000)); }
INL f64 copysign64(f64 a, f64 b) {
    return bits_f64((f64_bits(a) & 0x7fffffffffffffffULL) | (f64_bits(b) & 0x8000000000000000ULL));
}
/* A target's own header may define IR2C_NEAREST(i, x): the i32 i becomes one of the two whole numbers next to x, which
   lies between -2^23 and 2^23. Then these need no call. From 2^23 on every f32 is a whole number. */
#ifdef IR2C_NEAREST
#define WHOLE(F, OFF, FIX) \
INL f32 whole_##F(f32 x) { \
    if (!(__builtin_fabsf(x) < 0x1p23f)) return x; \
    i32 i; \
    IR2C_NEAREST(i, x); \
    f32 f = (f32)i; \
    if (OFF) f = f FIX; \
    return f == 0 ? __builtin_copysignf(0, x) : f; \
}
WHOLE(floorf, f > x, - 1)
WHOLE(ceilf, f < x, + 1)
#undef WHOLE
INL f32 whole_truncf(f32 x) { return x < 0 ? whole_ceilf(x) : whole_floorf(x); }
#define WHOLE(F, LIB, x) whole_##F(x)
#else
#define WHOLE(F, LIB, x) LIB(x)
#endif
/* As compiler-rt does it, step by step in the type itself: other ways give other last bits. */
#define POWI(T, S, ROUND) \
INL T powi##S(T x, i32 n) { \
    u32 e = n < 0 ? 0u - (u32)n : (u32)n; \
    T r = 1; \
    _Pragma("GCC unroll 32") \
    while (e) { \
        if (e & 1) r = ROUND(r * x); \
        if (e >>= 1) x = ROUND(x * x); \
    } \
    return n < 0 ? ROUND(1 / r) : r; \
}
POWI(f32, 32, single)
POWI(f64, 64, )
#undef POWI

/* ---- atomics ----
   A target's own header may define IR2C_LOCK/IR2C_UNLOCK (keep every other thread away) and
   IR2C_CAS(T, p, old, new) for 8, 16 and 32 bits, which gives back what it found. */
#ifndef IR2C_LOCK
#define IR2C_LOCK() BARRIER()
#define IR2C_UNLOCK() BARRIER()
#endif
#ifdef IR2C_CAS
#define RMW(T, p, NEW) ({ T old_, new_; do { old_ = *(volatile T##_a1 *)(p); new_ = (T)(NEW); } \
    while (IR2C_CAS(T, (p), old_, new_) != old_); old_; })
#define CAS(T, p, c, n) ((T)IR2C_CAS(T, (p), (T)(c), (T)(n)))
#else
#define RMW(T, p, NEW) LRMW(T, p, NEW)
#define CAS(T, p, c, n) LCAS(T, p, c, n)
#endif
#define LRMW(T, p, NEW) ({ T old_; IR2C_LOCK(); old_ = *(volatile T##_a1 *)(p); \
    *(volatile T##_a1 *)(p) = (T)(NEW); IR2C_UNLOCK(); old_; })
#define LCAS(T, p, c, n) ({ T old_; IR2C_LOCK(); old_ = *(volatile T##_a1 *)(p); \
    if (old_ == (T)(c)) *(volatile T##_a1 *)(p) = (T)(n); IR2C_UNLOCK(); old_; })
INL u64 aload64(P p) { u64 v; IR2C_LOCK(); v = *(volatile u64_a1 *)p; IR2C_UNLOCK(); return v; }
INL void astore64(P p, u64 v) { IR2C_LOCK(); *(volatile u64_a1 *)p = v; IR2C_UNLOCK(); }
/* ---- end of the helpers ---- */
