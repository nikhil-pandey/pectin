// Exercise the linked driver and reference with each assembled AIR module
// and every function defined in it, including non-entry points.
#include <llvm-c/BitReader.h>
#include <llvm-c/Core.h>
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "graphics/compiler/air_analysis.h"
#include "analysis_reference.inc"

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

static void compare_value(LLVMValueRef value) {
    LLVMTypeRef type = LLVMTypeOf(value);
    compare_shape(type);
    assert(sqrt_feeds_compare(value) == mf_air_sqrt_feeds_compare(value));
    if (LLVMGetTypeKind(type) == LLVMPointerTypeKind) {
        const char *expected = opaque_use(value, 0);
        const char *actual = mf_air_opaque_use(value);
        assert((expected == NULL) == (actual == NULL));
        if (expected)
            assert(!strcmp(expected, actual));
    }
}

static unsigned compare_function(LLVMValueRef fn) {
    assert(uses_int64(fn) == mf_air_uses_int64(fn));
    assert(stores_device_memory(fn) == mf_air_stores_device_memory(fn));
    for (unsigned i = 0; i < LLVMCountParams(fn); ++i)
        compare_value(LLVMGetParam(fn, i));
    unsigned instructions = 0;
    for (LLVMBasicBlockRef bb = LLVMGetFirstBasicBlock(fn); bb; bb = LLVMGetNextBasicBlock(bb)) {
        for (LLVMValueRef inst = LLVMGetFirstInstruction(bb); inst; inst = LLVMGetNextInstruction(inst)) {
            compare_value(inst);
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
    printf("PASS AIR reflection matched for %u lookups in %d modules\n", lookups, argc - 1);
    printf("PASS AIR analysis matched for %u instructions and %u globals\n", instructions, globals);
    return 0;
}
