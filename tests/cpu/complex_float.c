// Runs every form of FCMLA, FCADD, FMLAL and FMLSL on this Mac and compares it with its emulation.
#include "complex_float.h"
#include <setjmp.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>

#ifdef PECTIN_RUST_EL1
_Static_assert(ComplexNone == 0 && ComplexMultiply == 1 && ComplexMultiplyElement == 2 && ComplexAdd == 3 &&
               WidenMultiply == 4 && WidenMultiplyElement == 5 && sizeof(enum complex_operation) == 4 &&
               VectorMultiplyAdd == 0 && VectorAdd == 1 && sizeof(enum vector_operation) == 4,
               "operation discriminants in complex.rs");
enum complex_operation pectin_complex_operation(uint32_t);
uint32_t pectin_complex_float(uint32_t, struct float_operands *, uint32_t,
                              uint32_t (*)(enum vector_operation, uint32_t, uint64_t[2],
                                           const uint64_t[2], const uint64_t[2], uint32_t));
#define complex_operation(word) pectin_complex_operation(word)
#define complex_float(word, operands, fpcr) pectin_complex_float(word, operands, fpcr, vector_run)
#endif

struct state { uint64_t v[6], fpsr, fpcr; };

// Each entry is one instruction on V0 (Vd), V1 (Vn) and V2 (Vm) and a return.
extern const uint32_t complex_entries[], complex_entries_end[];
void complex_execute(const uint32_t *entry, struct state *state);
#ifdef __APPLE__
#define SYMBOL "_"
#else
#define SYMBOL ""
#endif
__asm__(".text\n.balign 4\n"
    ".globl " SYMBOL "complex_entries, " SYMBOL "complex_entries_end, " SYMBOL "complex_execute\n"
    SYMBOL "complex_entries:\n"
    ".macro one word\n.inst (\\word) | 2 << 16 | 1 << 5\nret\n.endm\n"
    ".irp q, 0, 1\n"
    ".irp size, 0, 1, 2, 3\n"
    ".irp turn, 0, 1, 2, 3\n"
    "one 0x2e00c400 | \\q << 30 | \\size << 22 | \\turn << 11\n"
    ".irp index, 0, 1, 0x400, 0x401\n"  // bits 11 and 21
    "one 0x2f001000 | \\q << 30 | \\size << 22 | \\turn << 13 | \\index << 11\n"
    ".endr\n.endr\n"
    "one 0x2e00e400 | \\q << 30 | \\size << 22\n"
    "one 0x2e00f400 | \\q << 30 | \\size << 22\n"
    ".endr\n"
    ".irp subtract, 0, 1\n"
    "one 0x0e20ec00 | \\q << 30 | \\subtract << 23\n"
    "one 0x2e20cc00 | \\q << 30 | \\subtract << 23\n"
    ".irp index, 0, 1, 0x200, 0x201, 0x400, 0x401, 0x600, 0x601\n"  // bits 11, 20 and 21
    "one 0x0f800000 | \\q << 30 | \\subtract << 14 | \\index << 11\n"
    "one 0x2f808000 | \\q << 30 | \\subtract << 14 | \\index << 11\n"
    ".endr\n.endr\n.endr\n"
    SYMBOL "complex_entries_end:\n"
    SYMBOL "complex_execute:\n"
    "stp x29, x30, [sp, #-16]!\nmov x9, x0\nmov x10, x1\nmrs x11, fpcr\n"
    "ldp q0, q1, [x10]\nldr q2, [x10, #32]\nldp x13, x14, [x10, #48]\n"
    "msr fpcr, x14\nmsr fpsr, x13\n"
    "blr x9\n"
    "mrs x13, fpsr\nmsr fpcr, x11\n"
    "str q0, [x10]\nstr x13, [x10, #48]\n"
    "ldp x29, x30, [sp], #16\nret\n");

static uint64_t next(void) {
    static uint64_t state = 0x2545f4914f6cdd1dULL;
    state ^= state << 13;
    state ^= state >> 7;
    state ^= state << 17;
    return state;
}

// Mostly near 1, so that sums cancel and round, or infinite, NaN, zero, subnormal or near a limit.
static uint64_t number(uint32_t size) {
    const uint32_t fraction_bits = size == 1 ? 10 : size == 2 ? 23 : 52, bits = 8u << size;
    const uint64_t top = (1ULL << (bits - 1 - fraction_bits)) - 1, quiet = 1ULL << (fraction_bits - 1);
    uint64_t exponent = top / 2 - 8 + next() % 16, fraction = next() & (2 * quiet - 1);
    switch (next() % 12) {
    case 0: exponent = top; fraction = 0; break;
    case 1: exponent = top; fraction |= quiet; break;
    case 2: exponent = top; fraction = (fraction & ~quiet) | 1; break;
    case 3: exponent = fraction = 0; break;
    case 4: exponent = 0; break;
    case 5: exponent = top - 1; break;
    case 6: exponent = 1 + next() % 3; break;
    case 7: exponent = next() % top; break;
    }
    return (next() & 1) << (bits - 1) | exponent << fraction_bits | fraction;
}

static void fill(uint64_t v[2], uint32_t size) {
    v[0] = v[1] = 0;
    for (uint32_t i = 0; i < 16u >> size; ++i) add_lane(v, size, i, number(size));
}

static sigjmp_buf undefined;
static void on_undefined(int signal) { (void)signal; siglongjmp(undefined, 1); }

__attribute__((noinline)) static int runs(const uint32_t *entry) {
    struct state state = {0};
    if (sigsetjmp(undefined, 1)) return 0;
    complex_execute(entry, &state);
    return 1;
}

int main(void) {
    unsigned long checked = 0;
    unsigned forms = 0, reserved = 0;
    signal(SIGILL, on_undefined);
    for (const uint32_t *entry = complex_entries; entry != complex_entries_end; entry += 2) {
        const uint32_t w = *entry;
        const enum complex_operation kind = complex_operation(w);
        if (runs(entry) != (kind != ComplexNone)) {
            printf("%08x: only %s it\n", w, kind == ComplexNone ? "the Mac runs" : "the emulation accepts");
            return 1;
        }
        if (kind == ComplexNone) { ++reserved; continue; }
        ++forms;
        const uint32_t size = kind >= WidenMultiply ? 2 : (w >> 22) & 3, source = kind >= WidenMultiply ? 1 : size;
        // Every rounding mode, with FZ, DN and FZ16 on and off.
        for (uint32_t mode = 0; mode < 32; ++mode) {
            for (unsigned i = 0; i < 1000; ++i, ++checked) {
                struct state in = {.fpcr = (mode & 15) << 22 | (mode >> 4) << 19}, got;
                fill(in.v, size);
                fill(in.v + 2, source);
                fill(in.v + 4, source);
                struct float_operands want;
                memcpy(&want, in.v, sizeof want);
                const uint32_t result = complex_float(w, &want, (uint32_t)in.fpcr);
                got = in;
                complex_execute(entry, &got);
                if (result != (ROUNDED_TO_VREG | (uint32_t)got.fpsr << 8) || memcmp(got.v, want.vd, 16)) {
                    printf("%08x(%016llx%016llx, %016llx%016llx, %016llx%016llx, fpcr %llx): %016llx%016llx %llx, "
                           "emulated %016llx%016llx %x\n", w,
                           (unsigned long long)in.v[1], (unsigned long long)in.v[0],
                           (unsigned long long)in.v[3], (unsigned long long)in.v[2],
                           (unsigned long long)in.v[5], (unsigned long long)in.v[4], (unsigned long long)in.fpcr,
                           (unsigned long long)got.v[1], (unsigned long long)got.v[0], (unsigned long long)got.fpsr,
                           (unsigned long long)want.vd[1], (unsigned long long)want.vd[0], result >> 8);
                    return 1;
                }
            }
        }
    }
    printf("PASS %lu complex and widening results in %u forms match this Mac, %u reserved\n", checked, forms, reserved);
}
