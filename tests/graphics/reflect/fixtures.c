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
#include "pointer_reference.inc"
#include "flow_reference.inc"
#include "texture_parity.inc"
#include "simd_parity.inc"
#include "imageblock_parity.inc"
#include "call_parity.inc"
#include "specialize_parity.inc"

static bool lookup_pointer(void *data, LLVMValueRef v, bool resolve, struct mf_air_pointer *out) {
    struct ctx *c = data;
    struct hash_entry *he = _mesa_hash_table_search(c->vals, v);
    const struct mf_air_pointer *p = he ? he->data : resolve ? get(c, v) : NULL;
    if (!p)
        return false;
    *out = *p;
    return true;
}

static bool seen_pointer(void *data, LLVMValueRef v, bool record) {
    struct ctx *c = data;
    if (_mesa_hash_table_search(c->seen, v))
        return true;
    if (record)
        _mesa_hash_table_insert(c->seen, v, v);
    return false;
}

static bool query_pointer(struct ctx *c, LLVMValueRef v, enum mf_air_pointer_query query,
                          struct mf_air_pointer *out) {
    _mesa_hash_table_clear(c->seen, NULL);
    return mf_air_query_pointer(v, query, c, lookup_pointer, seen_pointer, out);
}

// Exercise the module's pointer graphs with bound, absent, nullable and
// multi-buffer arguments. Compare lazy resolutions as well as the results.
static unsigned pointer_walks;

void pectin_test_pointer(LLVMValueRef fn, LLVMValueRef value) {
    static const struct mf_air_pointer bindings[] = {
        { .kind = AV_PTR_SSBO }, { .kind = AV_NULL_PTR }, { .kind = AV_PTR_UBO },
        { .kind = AV_PTR_PRIV }, { .kind = AV_PTR_SHARED }, { .kind = AV_TEXTURE },
        { .kind = AV_PTR_SSBO, .res = 63, .nn = true },
        { .kind = AV_PTR_SSBO, .cand = 0xffffffffull },
        { .kind = AV_PTR_SSBO, .cand = 0x1ffffffffull },
    };
    for (unsigned mode = 0; mode < sizeof(bindings) / sizeof(bindings[0]); ++mode) {
        struct ctx c = { .vals = _mesa_pointer_hash_table_create(NULL) };
        struct ctx rust = { .vals = _mesa_pointer_hash_table_create(NULL) };
        rust.seen = _mesa_pointer_hash_table_create(rust.vals);
        unsigned slot = 0;
        for (unsigned i = 0; i < LLVMCountParams(fn); ++i) {
            LLVMValueRef arg = LLVMGetParam(fn, i);
            if (LLVMGetTypeKind(LLVMTypeOf(arg)) != LLVMPointerTypeKind)
                continue;
            struct mf_air_pointer *p = rzalloc(c.vals, struct mf_air_pointer);
            *p = bindings[mode];
            if (p->kind == AV_PTR_PRIV)
                p->priv = arg;
            if (p->kind == AV_PTR_SSBO)
                p->res += slot++;
            _mesa_hash_table_insert(c.vals, arg, p);
            _mesa_hash_table_insert(rust.vals, arg, p);
        }
        struct mf_air_pointer expected, actual;
        assert(ptr_root_all_null(&c, value) == query_pointer(&rust, value, MF_AIR_ALL_NULL, NULL));
        assert(c.resolved == rust.resolved);
        bool found = ptr_root_of(&c, value, &expected);
        assert(found == query_pointer(&rust, value, MF_AIR_POINTER_ROOT, &actual));
        if (found) {
            assert(expected.kind == actual.kind && expected.res == actual.res && expected.priv == actual.priv);
            assert(!actual.cand && !actual.nn);
        }
        assert(c.resolved == rust.resolved);
        uint64_t mask = ptr_cand_of(&c, value);
        assert((mask != 0) == query_pointer(&rust, value, MF_AIR_CANDIDATES, &actual));
        if (mask) {
            assert(actual.kind == AV_PTR_SSBO && actual.cand == mask && !actual.priv && !actual.nn);
            assert(actual.res == (unsigned)u_bit_scan64(&mask));
        }
        assert(c.resolved == rust.resolved);
        assert(ptr_may_null(&c, value) == query_pointer(&rust, value, MF_AIR_MAY_NULL, NULL));
        assert(c.resolved == rust.resolved);
        _mesa_hash_table_destroy(rust.vals, NULL);
        _mesa_hash_table_destroy(c.vals, NULL);
        pointer_walks += 4;
    }
}

static unsigned block_orders, uniformity_checks;

static bool visit_block(void *data, LLVMBasicBlockRef block) {
    struct hash_table *seen = data;
    if (_mesa_hash_table_search(seen, block))
        return false;
    _mesa_hash_table_insert(seen, block, block);
    return true;
}

void pectin_test_order(LLVMValueRef fn) {
    unsigned capacity = LLVMCountBasicBlocks(fn);
    struct hash_table *seen = _mesa_pointer_hash_table_create(NULL);
    LLVMBasicBlockRef *expected = ralloc_array(seen, LLVMBasicBlockRef, capacity);
    LLVMBasicBlockRef *actual = ralloc_array(seen, LLVMBasicBlockRef, capacity);
    unsigned count = llvm_rpo(fn, expected, capacity, seen);
    assert(count && count == mf_air_block_order(fn, actual, capacity, seen, visit_block));
    assert(_mesa_hash_table_num_entries(seen) == count);
    for (unsigned i = 0; i < count; ++i)
        assert(expected[i] == actual[i]);
    _mesa_hash_table_destroy(seen, NULL);
    ++block_orders;
}

void pectin_test_uniformity(LLVMBasicBlockRef block) {
    const uint64_t masks[] = { 0, 1, 0xaaaaaaaaaaaaaaaaull, UINT64_MAX };
    for (unsigned i = 0; i < sizeof(masks) / sizeof(masks[0]); ++i) {
        struct uniform_context c = { .s32_uniform_args = masks[i] };
        bool cycle, actual_cycle;
        bool expected = s32_block_uniform(&c, block, &cycle);
        bool actual = mf_air_block_uniform(block, masks[i], &actual_cycle);
        assert(expected == actual && cycle == actual_cycle);
        ++uniformity_checks;
    }
}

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

void pectin_test_totals(uint32_t counts[8]) {
    counts[0] = specialization_checks;
    counts[1] = simd_checks;
    counts[2] = imageblock_checks;
    counts[3] = call_checks;
    counts[4] = texture_checks;
    counts[5] = pointer_walks;
    counts[6] = block_orders;
    counts[7] = uniformity_checks;
}
