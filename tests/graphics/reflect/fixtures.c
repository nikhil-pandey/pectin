// Exercise the linked Rust reader and reference with each assembled AIR module
// and every function defined in it, including non-entry points.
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

extern int compare_reflection(const void *, size_t, const char *, size_t);

static void compare_shape(LLVMTypeRef type) {
    assert(raw_bits(type) == mf_air_raw_bits(type));
    for (unsigned mode = 0; mode < 2; ++mode) {
        t_int64 = mode;
        unsigned cn = 0, rn = 0, cbits = 123, rbits = 123;
        bool cf = mode, rf = mode;
        bool expected = type_shape(type, &cn, &cbits, &cf);
        bool actual = mf_air_type_shape(type, mode, &rn, &rbits, &rf);
        assert(expected == actual && cn == rn && cbits == rbits && cf == rf);
    }
}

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

static void compare_pointer(LLVMValueRef fn, LLVMValueRef value) {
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

static void compare_value(LLVMValueRef fn, LLVMValueRef value) {
    LLVMTypeRef type = LLVMTypeOf(value);
    compare_shape(type);
    assert(sqrt_feeds_compare(value) == mf_air_sqrt_feeds_compare(value));
    if (LLVMGetTypeKind(type) == LLVMPointerTypeKind) {
        compare_pointer(fn, value);
        const char *expected = opaque_use(value, 0);
        const char *actual = mf_air_opaque_use(value);
        assert((expected == NULL) == (actual == NULL));
        if (expected)
            assert(!strcmp(expected, actual));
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

static void compare_order(LLVMValueRef fn) {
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

static void compare_uniformity(LLVMBasicBlockRef block) {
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

static unsigned compare_function(LLVMValueRef fn) {
    size_t length;
    bool arithmetic = !strcmp(LLVMGetValueName2(fn, &length), "arithmetic_cases");
    compare_order(fn);
    assert(uses_int64(fn) == mf_air_uses_int64(fn));
    assert(stores_device_memory(fn) == mf_air_stores_device_memory(fn));
    for (unsigned i = 0; i < LLVMCountParams(fn); ++i)
        compare_value(fn, LLVMGetParam(fn, i));
    unsigned instructions = 0;
    for (LLVMBasicBlockRef bb = LLVMGetFirstBasicBlock(fn); bb; bb = LLVMGetNextBasicBlock(bb)) {
        compare_uniformity(bb);
        for (LLVMValueRef inst = LLVMGetFirstInstruction(bb); inst; inst = LLVMGetNextInstruction(inst)) {
            compare_value(fn, inst);
            if (LLVMGetInstructionOpcode(inst) == LLVMCall) {
                compare_texture(inst);
                compare_simd(inst);
                compare_imageblock(inst);
                if (arithmetic)
                    compare_arithmetic(inst);
            }
            for (int i = 0; i < LLVMGetNumOperands(inst); ++i)
                compare_shape(LLVMTypeOf(LLVMGetOperand(inst, i)));
            ++instructions;
        }
    }
    return instructions;
}

int main(int argc, char **argv) {
    unsigned lookups = 0, instructions = 0, globals = 0;
    assert(argc > 1);
    glsl_type_singleton_init_or_ref();
    for (int i = 1; i < argc; ++i) {
        LLVMMemoryBufferRef buffer = NULL;
        char *error = NULL;
        if (LLVMCreateMemoryBufferWithContentsOfFile(argv[i], &buffer, &error)) {
            fprintf(stderr, "%s: %s\n", argv[i], error);
            LLVMDisposeMessage(error);
            return 1;
        }
        LLVMContextRef context = LLVMContextCreate();
        LLVMModuleRef module = NULL;
        assert(!LLVMParseBitcodeInContext2(context, buffer, &module));
        const char *bytes = LLVMGetBufferStart(buffer);
        size_t length = LLVMGetBufferSize(buffer);
        compare_specialization(module);
        compare_reflection(bytes, length, NULL, 128);
        compare_reflection(bytes, length, "missing", 128);
        lookups += 2;
        for (LLVMValueRef g = LLVMGetFirstGlobal(module); g; g = LLVMGetNextGlobal(g)) {
            assert(global_is_fixed_table(g) == mf_air_global_is_fixed_table(g));
            ++globals;
        }
        for (LLVMValueRef f = LLVMGetFirstFunction(module); f; f = LLVMGetNextFunction(f)) {
            if (LLVMIsDeclaration(f))
                continue;
            instructions += compare_function(f);
            size_t size = 0;
            const char *name = LLVMGetValueName2(f, &size);
            char *copy = malloc(size + 1);
            assert(copy);
            memcpy(copy, name, size);
            copy[size] = 0;
            compare_reflection(bytes, length, copy, 128);
            free(copy);
            ++lookups;
        }
        LLVMDisposeModule(module);
        LLVMDisposeMemoryBuffer(buffer);
        LLVMContextDispose(context);
    }
    glsl_type_singleton_decref();
    printf("PASS AIR function constant specialization matched for %u cases\n", specialization_checks);
    printf("PASS AIR SIMD lowering matched for %u calls\n", simd_checks);
    printf("PASS AIR imageblock lowering matched for %u calls\n", imageblock_checks);
    printf("PASS AIR arithmetic dispatch matched for %u calls\n", call_checks);
    printf("PASS AIR texture lowering matched for %u calls\n", texture_checks);
    printf("PASS AIR reflection matched for %u lookups in %d modules\n", lookups, argc - 1);
    printf("PASS AIR analysis matched for %u instructions and %u globals\n", instructions, globals);
    printf("PASS AIR pointer analysis matched for %u walks\n", pointer_walks);
    printf("PASS AIR control flow matched for %u block orders and %u uniformity checks\n",
           block_orders, uniformity_checks);
    return 0;
}
