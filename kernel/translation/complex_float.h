#pragma once
#include "x86_float.h"

// FEAT_FCMA and FEAT_FHM, which the Cortex-A76 lacks and Apple's libBLAS uses without a check.
// From Project Malum (Cam396).
//
//   FCMLA, vector                  0x2e00c400   bits 12:11 rotation
//   FCMLA, by element              0x2f001000   bits 14:13 rotation, bits 11 and 21 index
//   FCADD                          0x2e00e400   bit 12 rotation by 270 degrees instead of 90
//   FMLAL FMLSL, vector            0x0e20ec00   bit 23 subtract
//   FMLAL2 FMLSL2, vector          0x2e20cc00   bit 23 subtract
//   FMLAL FMLSL, by element        0x0f800000   bit 14 subtract, bits 11, 21 and 20 index
//   FMLAL2 FMLSL2, by element      0x2f808000   the same
//   All                            bit 30 Q. FCMLA and FCADD: bits 23:22 element size, 1 half to 3 double
//
// Integer code arranges the operands. One FADD or FMLA with the program's FPCR does the arithmetic, so NaN,
// rounding and flags need no code.

enum vector_operation { VectorMultiplyAdd, VectorAdd };

// d = d + n * m or d = n + m in all lanes. Returns the FPSR flags it raised (complex_float.S). size is 1 for
// half, 2 for single and 3 for double precision. Live FP registers, FPSR and FPCR come back unchanged.
uint32_t vector_run(enum vector_operation operation, uint32_t size, uint64_t d[2], const uint64_t n[2],
                    const uint64_t m[2], uint32_t fpcr);

#define FPCR_FZ16 (1u << 19)
#define FPCR_ARITHMETIC (0xfu << 22 | FPCR_FZ16)  // DN, FZ, RMode and FZ16, without the trap enable bits

enum complex_operation { ComplexNone, ComplexMultiply, ComplexMultiplyElement, ComplexAdd, WidenMultiply,
                         WidenMultiplyElement };

static inline enum complex_operation complex_operation(uint32_t w) {
    const uint32_t q = (w >> 30) & 1u, size = (w >> 22) & 3u;
    if ((w & 0xbf60fc00u) == 0x0e20ec00u || (w & 0xbf60fc00u) == 0x2e20cc00u) return WidenMultiply;
    if ((w & 0xbfc0b400u) == 0x0f800000u || (w & 0xbfc0b400u) == 0x2f808000u) return WidenMultiplyElement;
    if ((w & 0xbf20e400u) == 0x2e00c400u || (w & 0xbf20ec00u) == 0x2e00e400u) {
        if (size == 0u || (size == 3u && !q)) return ComplexNone;  // reserved
        return (w >> 13) & 1u ? ComplexAdd : ComplexMultiply;
    }
    if ((w & 0xbf009400u) == 0x2f001000u) {
        const uint32_t high = (w >> 11) & 1u, low = (w >> 21) & 1u;
        if (size == 1u ? high && !q : size != 2u || low || !q) return ComplexNone;  // reserved
        return ComplexMultiplyElement;
    }
    return ComplexNone;
}

// The register number of Vm. FMLAL by element uses bit 20 for the index.
static inline uint32_t complex_vm(uint32_t w) {
    return (w >> 16) & (complex_operation(w) == WidenMultiplyElement ? 15u : 31u);
}

static inline uint64_t get_lane(const uint64_t v[2], uint32_t size, uint32_t lane) {
    const uint32_t bits = 8u << size, at = lane * bits;
    return v[at / 64u] >> (at % 64u) & (~0ULL >> (64u - bits));
}

static inline void add_lane(uint64_t v[2], uint32_t size, uint32_t lane, uint64_t value) {
    const uint32_t at = lane * (8u << size);
    v[at / 64u] |= value << (at % 64u);
}

// Not FCVT: that would make a signaling NaN quiet before FMLA can report it.
static inline uint32_t widen_half(uint32_t half, uint32_t fpcr) {
    const uint32_t sign = (half & 0x8000u) << 16, exponent = (half >> 10) & 31u, fraction = half & 0x3ffu;
    if (exponent == 31u) return sign | 0x7f800000u | fraction << 13;
    if (exponent) return sign | (exponent + 112u) << 23 | fraction << 13;
    if (!fraction || (fpcr & FPCR_FZ16)) return sign;
    const uint32_t top = 31u - (uint32_t)__builtin_clz(fraction);
    return sign | (top + 103u) << 23 | ((fraction << (23u - top)) & 0x7fffffu);
}

// The result replaces vd. Returns a result of rounding.h.
static inline uint32_t complex_float(uint32_t w, struct float_operands *operands, uint32_t fpcr) {
    const enum complex_operation kind = complex_operation(w);
    if (kind == ComplexNone) return ROUNDED_NONE;
    const uint32_t q = (w >> 30) & 1u, high = (w >> 11) & 1u, low = (w >> 21) & 1u;
    const int widen = kind >= WidenMultiply;
    const uint32_t size = widen ? 2u : (w >> 22) & 3u, lanes = (8u << q) >> size;
    uint64_t n[2] = {0}, m[2] = {0};

    if (widen) {
        const int element = kind == WidenMultiplyElement;
        const uint32_t negate = (element ? w >> 14 : w >> 23) & 1u, first = (w >> 29 & 1u) * lanes;
        const uint32_t index = high << 2 | low << 1 | (w >> 20 & 1u);
        for (uint32_t i = 0; i < lanes; ++i) {
            const uint32_t half = (uint32_t)get_lane(operands->vn, 1, first + i) ^ negate << 15;
            add_lane(n, 2, i, widen_half(half, fpcr));
            add_lane(m, 2, i, widen_half((uint32_t)get_lane(operands->vm, 1, element ? index : first + i), fpcr));
        }
    } else {
        // Vm times 1, i, -1 or -i, and for a product the real or imaginary part of Vn for both lanes of a pair.
        const uint32_t rotation = kind == ComplexMultiply ? w >> 11 & 3u
                                : kind == ComplexMultiplyElement ? w >> 13 & 3u : (w >> 11 & 2u) | 1u;
        const uint32_t odd = rotation & 1u;
        const uint32_t pair = kind != ComplexMultiplyElement ? 0u : size == 1u ? high << 1 | low : high;
        for (uint32_t i = 0; i < lanes; ++i) {
            const uint32_t imaginary = i & 1u, base = kind == ComplexMultiplyElement ? 2u * pair : i - imaginary;
            const uint64_t negate = imaginary ? rotation >> 1 : odd ^ rotation >> 1;
            const uint32_t from = kind == ComplexAdd ? i : i - imaginary + odd;
            add_lane(n, size, i, get_lane(operands->vn, size, from));
            add_lane(m, size, i, get_lane(operands->vm, size, base + (imaginary ^ odd)) ^
                                 negate << ((8u << size) - 1u));
        }
    }
    // The 64-bit forms clear the upper half of Vd. 0 + 0 * 0 and 0 + 0 do that without flags.
    if (!q) operands->vd[1] = 0ULL;
    const uint32_t flags = vector_run(kind == ComplexAdd ? VectorAdd : VectorMultiplyAdd, size, operands->vd, n, m,
                                      fpcr & FPCR_ARITHMETIC);
    return ROUNDED_TO_VREG | flags << 8;
}
