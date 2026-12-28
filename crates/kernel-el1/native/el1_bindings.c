// C linkage for the header-only operations shared with the host CPU suites.
// Keep the actual instruction and GIC policies in their existing headers.
#include "a76.h"
#include "complex_float.h"
#include "flag_sites.h"
#include "gic.h"
#include "kept_sites.h"
#include "lanes.h"
#include "scalar.h"
#include "x86_float.h"
#include <stddef.h>

_Static_assert(Spurious == 0 && Clock == 1 && Early == 2 && Redeliver == 3 && sizeof(enum irq_owner) == 4,
               "IRQ owners in hardware.rs");
_Static_assert(PriorityMask == 1 && Acknowledge == 3 && Complete == 4 && Peek == 6 &&
               Enable == 0x100 / 4 && IdMask == 1023 && VirtualTimer == 27, "GIC registers in hardware.rs");
_Static_assert(Unsupported == 0 && XorThree == 1 && BitClearXor == 2 && RotateXor == 3 && XorRotate == 4 &&
               HashFirst == 5 && ScheduleSecond == 8 && sizeof(enum lane_op) == 4, "lane operations in instructions.rs");
_Static_assert(sizeof(struct float_operands) == 48 && _Alignof(struct float_operands) == 8 &&
               offsetof(struct float_operands, vn) == 16 && offsetof(struct float_operands, vm) == 32 &&
               ROUNDED_NONE == 0 && ROUNDED_TO_WREG == 2, "float operands in fast_path.S and instructions.rs");

uint32_t el1_instruction(uint32_t word) {
    return a76_instruction(word, application);
}

unsigned el1_kept_slot(uint64_t pa) {
    return kept_slot(pa);
}

int el1_unused_flagm(const volatile uint32_t *page, uint32_t site) {
    return is_unused_flagm(page, 4096, site);
}

int el1_scalar_access(void *context, resolve_byte resolve, uint64_t address,
                      unsigned width, int store, uint64_t *value) {
    return scalar_access(context, resolve, address, width, store, value);
}

uint64_t el1_extend_load(uint64_t value, unsigned width, unsigned operation) {
    return extend_load(value, width, operation);
}

int el1_is_float(uint32_t word, int translated) {
    return is_rounding(word) || (translated && x86_operation(word) != X86None);
}

uint32_t el1_float(uint32_t word, struct float_operands *operands, uint32_t fpcr, int translated) {
    return float_registers(word, operands, fpcr, translated);
}

// Return a register number or a value outside the register file for an unrelated word.
uint32_t el1_complex_vm(uint32_t word) {
    return complex_operation(word) == ComplexNone ? 32u : complex_vm(word);
}

uint32_t el1_complex_float(uint32_t word, struct float_operands *operands, uint32_t fpcr) {
    return complex_float(word, operands, fpcr);
}

uint32_t el1_flags(uint32_t word, uint32_t nzcv, uint64_t reg, int translated) {
    return translated_flagm_result(word, nzcv, reg, translated);
}

enum lane_op el1_vector_op(uint32_t word) {
    return vector_op(word);
}

void el1_sha512_result(enum lane_op op, const uint64_t d[2], const uint64_t n[2],
                       const uint64_t m[2], uint64_t result[2]) {
    sha512_result(op, d, n, m, result);
}

uint64_t el1_lane_result(enum lane_op op, uint64_t n, uint64_t m, uint64_t a, unsigned rotate) {
    return lane_result(op, n, m, a, rotate);
}

void el1_gic_shared(RegisterBank distributor, unsigned lines) {
    gic_shared(distributor, lines);
}

void el1_gic_local(RegisterBank distributor, RegisterBank cpu) {
    gic_local(distributor, cpu);
}

int el1_claim_locally(int attached, uint32_t hint) {
    return claim_locally(attached, hint);
}

enum irq_owner el1_owner_of(int attached, uint32_t token) {
    return owner_of(attached, token);
}

void el1_redeliver(RegisterBank distributor, uint32_t token) {
    gic_redeliver(distributor, token);
}
