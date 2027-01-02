// Native comparisons called from graphics-air/src/llvm/ir/workload.rs.
#include <llvm-c/BitReader.h>
#include <llvm-c/Core.h>
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define PECTIN_AIR_POINTER_TEST
#include "graphics/compiler/air_analysis.h"
#include "analysis_reference.inc"
#include "util/hash_table.h"
#include "texture_parity.inc"
#include "simd_parity.inc"
#include "call_parity.inc"

void pectin_test_call(LLVMValueRef inst) {
    /* The shape comparisons preceding every call finish in the wide mode. */
    t_int64 = true;
    compare_texture(inst);
    compare_simd(inst);
}

void pectin_test_totals(uint32_t counts[3]) {
    counts[0] = simd_checks;
    counts[1] = call_checks;
    counts[2] = texture_checks;
}
