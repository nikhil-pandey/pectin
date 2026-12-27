// Exercise the linked driver and reference with each assembled AIR module
// and every function defined in it, including non-entry points.
#include <llvm-c/BitReader.h>
#include <llvm-c/Core.h>
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

extern int compare_reflection(const void *, size_t, const char *, size_t);

int main(int argc, char **argv) {
    unsigned lookups = 0;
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
        for (LLVMValueRef f = LLVMGetFirstFunction(module); f; f = LLVMGetNextFunction(f)) {
            if (LLVMIsDeclaration(f))
                continue;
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
    return 0;
}
