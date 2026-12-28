#pragma once
#include "x86_float.h"

#ifdef PECTIN_RUST_EL1
_Static_assert(X86None == 27 && sizeof(enum x86_operation) == 4, "x86 table in float.rs");
uint32_t pectin_x86_operation(uint32_t);
uint32_t pectin_float_registers(uint32_t, struct float_operands *, uint32_t, int,
                               uint32_t (*)(enum x86_operation, uint32_t, uint64_t[2], uint32_t));
#define x86_operation(word) pectin_x86_operation(word)
#define float_registers(word, operands, fpcr, translated) \
    pectin_float_registers(word, operands, fpcr, translated, x86_run)
#endif
