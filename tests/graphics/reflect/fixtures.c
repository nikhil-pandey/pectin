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
#include "imageblock_parity.inc"
#include "call_parity.inc"
#include "specialize_parity.inc"

void pectin_test_specialization(LLVMModuleRef module) {
    compare_specialization(module);
}

void pectin_test_call(LLVMValueRef inst, bool arithmetic) {
    /* The shape comparisons preceding every call finish in the wide mode. */
    t_int64 = true;
    compare_texture(inst);
    compare_simd(inst);
    compare_imageblock(inst);
    if (arithmetic)
        compare_arithmetic(inst);
}

void pectin_test_totals(uint32_t counts[5]) {
    counts[0] = specialization_checks;
    counts[1] = simd_checks;
    counts[2] = imageblock_checks;
    counts[3] = call_checks;
    counts[4] = texture_checks;
}
