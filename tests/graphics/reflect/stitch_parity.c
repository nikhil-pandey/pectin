// Compare all five air_stitch.h entry points against the original reader.
#include "metadata.h"

#include <assert.h>
#include <stdio.h>
#include <string.h>

#define mf_air_stitching_reflection reference_stitch
#define mf_air_function_constant_decls reference_decls
#define mf_air_fc_type reference_type
#define mf_air_fc_dt_size reference_size
#define mf_air_resolve_constants reference_resolve
#include "graphics/compiler/air_stitch.c"
#undef mf_air_stitching_reflection
#undef mf_air_function_constant_decls
#undef mf_air_fc_type
#undef mf_air_fc_dt_size
#undef mf_air_resolve_constants

extern __typeof__(reference_stitch) mf_air_stitching_reflection;
extern __typeof__(reference_decls) mf_air_function_constant_decls;
extern __typeof__(reference_type) mf_air_fc_type;
extern __typeof__(reference_size) mf_air_fc_dt_size;
extern __typeof__(reference_resolve) mf_air_resolve_constants;

#define OFFSET(T, field, pos) _Static_assert(offsetof(struct T, field) == pos, #T "." #field)
_Static_assert(sizeof(struct mf_air_fc_decl) == 80 && _Alignof(struct mf_air_fc_decl) == 4, "mf_air_fc_decl");
OFFSET(mf_air_fc_decl, index, 64);
OFFSET(mf_air_fc_decl, data_type, 68);
OFFSET(mf_air_fc_decl, size, 72);
OFFSET(mf_air_fc_decl, required, 76);
_Static_assert(sizeof(struct mf_air_fc_value) == 32 && _Alignof(struct mf_air_fc_value) == 8, "mf_air_fc_value");
OFFSET(mf_air_fc_value, index, 8);
OFFSET(mf_air_fc_value, data_type, 12);
OFFSET(mf_air_fc_value, size, 16);
OFFSET(mf_air_fc_value, bytes, 24);

static int stitch(size_t size, const char *name, size_t capacity) {
    char expected[192], actual[192];
    assert(capacity <= sizeof(expected));
    memset(expected, 0x5a, sizeof(expected));
    memset(actual, 0x5a, sizeof(actual));
    void *a = expected, *b = actual;
    size_t na = 1, nb = 1;
    int rc = reference_stitch("air", size, name, &a, &na, expected, capacity);
    assert(rc == mf_air_stitching_reflection("air", size, name, &b, &nb, actual, capacity));
    assert(!memcmp(expected, actual, sizeof(actual)));
    assert(na == nb && (a == NULL) == (b == NULL));
    assert(rc ? !a && !na : a && na && !memcmp(a, b, na));
    free(a);
    free(b);
    return rc;
}

#define PARAM(ty, name) MD(TEXT("air.stitching_argument"), MD(TEXT("air.stitching_type"), ty), TEXT(name))

static void stitching(void) {
    assert(stitch(0, NULL, 192) == -1);
    assert(stitch(3, NULL, 192) == -1);

    LLVMValueRef scalar = MD(TEXT("air.float_type"), INT(4), INT(4));
    LLVMValueRef vector = MD(TEXT("air.vector_type"), INT(16), INT(16), NULL, scalar, INT(3));
    LLVMValueRef matrix = MD(TEXT("air.matrix_type"), INT(48), INT(16), NULL, scalar, INT(3), INT(4));
    LLVMValueRef texture = MD(TEXT("air.depth_2d_type"), NULL, NULL, NULL, scalar, TEXT("sample"));
    LLVMValueRef array = MD(TEXT("air.array_type"), INT(24), INT(8), NULL, texture, INT(3));
    LLVMValueRef field = MD(TEXT("air.record_field"), INT(0), NULL, matrix, TEXT("axes"));
    LLVMValueRef record = MD(TEXT("air.struct_type"), INT(48), INT(16), NULL, TEXT("Frame"), MD(field));
    LLVMValueRef outer = MD(TEXT("air.struct_type"), INT(64), INT(16), MD(MD(TEXT("air.address_space"), INT(2))),
                            TEXT("World"), MD(MD(TEXT("air.record_field"), INT(16), NULL, record, TEXT("frame"))));
    LLVMValueRef pointer = MD(TEXT("air.pointer_type"), INT(8), INT(8), NULL, outer);
    LLVMValueRef info = MD(TEXT("air.stitching_info"), MD(TEXT("air.stitching_type"), vector),
                           PARAM(pointer, "world"), PARAM(texture, "image"), PARAM(array, "images"),
                           PARAM(MD(TEXT("air.sampler_type")), "s"), PARAM(MD(TEXT("air.array_of_type")), "a"));
    LLVMValueRef call = MD(FUNC("shade"), NULL, info);
    module.visible = MD(call, MD(FUNC("other"), MD(TEXT("air.stitching_info"), NULL)));
    assert(stitch(3, NULL, 192) == -1);
    assert(stitch(3, "other", 192) == 0);
    assert(stitch(3, "shade", 192) == 0);
    module.visible = MD(call);
    assert(stitch(3, "missing", 192) == -1);
    assert(stitch(3, NULL, 192) == 0);
    for (unsigned i = 0; i < COUNT(kTextures); i++) {
        texture->operands[0]->name = kTextures[i].tag;
        const char *access[] = {"sample", "read", "read_write", "write", "bad"};
        for (unsigned j = 0; j < COUNT(access); j++) {
            texture->operands[5]->name = access[j];
            assert(stitch(3, NULL, 192) == (j == 4 ? -1 : 0));
        }
    }
    texture->operands[5]->name = "sample";
    array->operands[4] = record;
    vector->operands[0]->name = "air.packed_vector_type";
    pointer->operands[0]->name = "air.lvalue_reference_type";
    for (unsigned i = 0; i < COUNT(kScalars); i++) {
        scalar->operands[0]->name = kScalars[i].tag;
        assert(stitch(3, NULL, 192) == (i < 2 ? 0 : -1)); // Only half and float matrices.
    }
    scalar->operands[0]->name = "air.float_type";
    vector->operands[5]->number = -2;
    for (size_t cap = 0; cap <= 100; ++cap)
        assert(stitch(3, NULL, cap) == -1);
    vector->operands[5]->number = 4;
    field->operands[3] = outer;
    assert(stitch(3, NULL, 192) == -1); // Recursive struct hits the depth limit.
    field->operands[3] = matrix;
    LLVMValueRef members[65];
    for (unsigned i = 0; i < COUNT(members); i++)
        members[i] = field;
    record->operands[5] = LIST(members);
    assert(stitch(3, NULL, 192) == -1);
    record->operands[5]->count--;
    assert(stitch(3, NULL, 192) == 0); // Grows the C-owned blob several times.
    members[0] = info->operands[0];
    call->operands[2] = LIST(members);
    assert(stitch(3, NULL, 192) == -1);
    module.visible = NULL;
}

static void declarations(size_t size, int max) {
    struct mf_air_fc_decl a[4], b[4];
    char expected[192] = {0}, actual[192] = {0};
    memset(a, 0x5a, sizeof(a));
    memset(b, 0x5a, sizeof(b));
    assert(max <= (int)COUNT(a));
    int n = reference_decls("air", size, a, max, expected, sizeof(expected));
    assert(n == mf_air_function_constant_decls("air", size, b, max, actual, sizeof(actual)));
    assert(!memcmp(expected, actual, sizeof(actual)) && !memcmp(a, b, sizeof(a)));
}

static int resolve(const struct mf_air_fc_value *values, int count) {
    struct output {
        uint64_t set[2];
        unsigned char bytes[128][16];
        char error[192];
    } a, b;
    memset(&a, 0x5a, sizeof(a));
    memset(&b, 0x5a, sizeof(b));
    int rc = reference_resolve("air", 3, values, count, a.set, a.bytes, a.error, sizeof(a.error));
    assert(rc == mf_air_resolve_constants("air", 3, values, count, b.set, b.bytes, b.error, sizeof(b.error)));
    assert(!memcmp(&a, &b, sizeof(a)));
    return rc;
}

static void constants(void) {
    assert(mf_air_fc_type(NULL, NULL) == reference_type(NULL, NULL));
    for (unsigned dt = 0; dt < 140; dt++)
        assert(mf_air_fc_dt_size(dt) == reference_size(dt));
    for (unsigned i = 0; i < COUNT(kFcScalars); i++) {
        const char *suffixes[] = {"", "1", "2", "3", "4", "5", "2x2"};
        for (unsigned j = 0; j < COUNT(suffixes); j++) {
            char name[32];
            snprintf(name, sizeof(name), "%s%s", kFcScalars[i].name, suffixes[j]);
            unsigned a = 999, b = 999;
            assert(mf_air_fc_type(name, &a) == reference_type(name, &b) && a == b);
        }
    }

    declarations(0, 4);
    declarations(3, 4);
    LLVMValueRef tint = MD(NULL, TEXT("float3"), TEXT("tint"), INT(127), INT(-1));
    LLVMValueRef mode = MD(NULL, TEXT("uint"), TEXT("mode"), INT(2));
    module.constants = MD(tint, mode);
    for (int max = -1; max <= 4; ++max)
        declarations(3, max);
    uint32_t data[] = {1, 2, 3, 4};
    struct mf_air_fc_value values[] = {
        {"other", 127, 0, 0, NULL}, {"", 2, DT_UINT, 4, data}, {"tint", -1, DT_FLOAT + 2, 12, data},
        {NULL, 127, DT_FLOAT + 2, 12, data + 1},
    };
    assert(resolve(NULL, 0) == 0);
    assert(resolve(values, 2) == -1); // Missing required value after writing mode.
    assert(resolve(values, 3) == 0);
    assert(resolve(values, 4) == 0);
    values[3].size = 8;
    assert(resolve(values, 4) == -1);
    values[3].size = 12;
    values[3].bytes = NULL;
    assert(resolve(values, 4) == -1);
    tint->operands[3]->number = 128;
    assert(resolve(values, 3) == -1);
    mode->operands[3]->number = -1;
    declarations(3, 4);
    mode->operands[3]->number = 2;
    mode->operands[1]->name = "invalid";
    declarations(3, 4);
    mode->operands[1]->name = "int";
    mode->operands[2]->name = "abcdefghijklmnopqrstuvwxyz0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZabc";
    declarations(3, 4);

    LLVMValueRef many[129];
    for (unsigned i = 0; i < COUNT(many); ++i)
        many[i] = tint;
    module.constants = LIST(many);
    declarations(3, 4);
    assert(resolve(values, 1) == -1);
    module.constants = NULL;
}

int main(void) {
    module.eager_parse = 1; // air_stitch.c releases the bitcode buffer before the module.
    stitching();
    constants();
    check_cleanup();
    puts("PASS AIR stitching records, function constants and diagnostics");
    return 0;
}
