// Derive the Rust declarations from the original functions so that all eight
// calls exercise LLVM's native interface with the same arguments.
#include <assert.h>
#include <limits.h>
#include <stdint.h>
#include <string.h>

#define ZSTD_createCCtx reference_create
#define ZSTD_freeCCtx reference_free
#define ZSTD_CCtx_setParameter reference_parameter
#define ZSTD_compressBound reference_bound
#define ZSTD_compress2 reference_compress
#define ZSTD_decompress reference_decompress
#define ZSTD_isError reference_is_error
#define ZSTD_getErrorName reference_name
#include "../../graphics/compiler/mfcs_zstd_stubs.c"
#undef ZSTD_createCCtx
#undef ZSTD_freeCCtx
#undef ZSTD_CCtx_setParameter
#undef ZSTD_compressBound
#undef ZSTD_compress2
#undef ZSTD_decompress
#undef ZSTD_isError
#undef ZSTD_getErrorName

extern __typeof__(reference_create) ZSTD_createCCtx;
extern __typeof__(reference_free) ZSTD_freeCCtx;
extern __typeof__(reference_parameter) ZSTD_CCtx_setParameter;
extern __typeof__(reference_bound) ZSTD_compressBound;
extern __typeof__(reference_compress) ZSTD_compress2;
extern __typeof__(reference_decompress) ZSTD_decompress;
extern __typeof__(reference_is_error) ZSTD_isError;
extern __typeof__(reference_name) ZSTD_getErrorName;

static void compare(size_t n) {
    assert(ZSTD_compressBound(n) == reference_bound(n));
    assert(ZSTD_isError(n) == reference_is_error(n));
    assert(!strcmp(ZSTD_getErrorName(n), reference_name(n)));
}

int main(void) {
    assert(ZSTD_createCCtx() == reference_create());
    unsigned char value = 0x5a;
    void *context[] = {NULL, &value};
    for (unsigned i = 0; i < 2; ++i) {
        void *p = context[i];
        assert(ZSTD_freeCCtx(p) == reference_free(p));
        assert(ZSTD_CCtx_setParameter(p, INT_MAX, INT_MIN) == reference_parameter(p, INT_MAX, INT_MIN));
        assert(ZSTD_compress2(p, p, i, p, i) == reference_compress(p, p, i, p, i));
        assert(ZSTD_decompress(p, i, p, i) == reference_decompress(p, i, p, i));
        assert(value == 0x5a);
    }
    for (size_t i = 0; i < 1024; ++i) {
        compare(i);
        compare(SIZE_MAX - i);
    }
    return 0;
}
