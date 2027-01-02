#include "metadata.h"
#include "graphics/compiler/air_stitch.h"

#include <assert.h>
#include <string.h>

/* The Rust stitching workload supplies the same metadata as the C tree test. */
#define OFFSET(T, field, pos) _Static_assert(offsetof(struct T, field) == pos, #T "." #field)
_Static_assert(STRING == 0 && INTEGER == 1 && NODE == 2 && FUNCTION == 3, "metadata tags");
_Static_assert(sizeof(struct LLVMOpaqueValue) == 40 && _Alignof(struct LLVMOpaqueValue) == 8, "value");
OFFSET(LLVMOpaqueValue, kind, 0);
OFFSET(LLVMOpaqueValue, name, 8);
OFFSET(LLVMOpaqueValue, number, 16);
OFFSET(LLVMOpaqueValue, operands, 24);
OFFSET(LLVMOpaqueValue, count, 32);
_Static_assert(sizeof(struct LLVMOpaqueModule) == 48 && _Alignof(struct LLVMOpaqueModule) == 8, "module");
OFFSET(LLVMOpaqueModule, visible, 24);
OFFSET(LLVMOpaqueModule, constants, 32);
OFFSET(LLVMOpaqueModule, live, 40);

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
#undef OFFSET

struct LLVMOpaqueModule module;
static struct LLVMOpaqueContext { int live; } context;
static struct LLVMOpaqueMemoryBuffer { int live, readable; } buffer;

LLVMContextRef LLVMContextCreate(void) {
    assert(!context.live);
    context.live = 1;
    return &context;
}

LLVMMemoryBufferRef LLVMCreateMemoryBufferWithMemoryRangeCopy(const char *data, size_t size, const char *name) {
    assert(context.live && !buffer.live && !strcmp(name, "air"));
    buffer.live = 1;
    buffer.readable = size == 3 && !memcmp(data, "air", 3);
    return &buffer;
}

int LLVMParseBitcodeInContext2(LLVMContextRef ctx, LLVMMemoryBufferRef input, LLVMModuleRef *output) {
    assert(ctx == &context && input == &buffer && !module.live);
    if (!input->readable)
        return 1;
    module.live = 1;
    *output = &module;
    return 0;
}

void LLVMDisposeModule(LLVMModuleRef m) {
    assert(m == &module && module.live);
    module.live = 0;
}

void LLVMDisposeMemoryBuffer(LLVMMemoryBufferRef input) {
    assert(input == &buffer && buffer.live && !module.live);
    buffer.live = 0;
}

void LLVMContextDispose(LLVMContextRef ctx) {
    assert(ctx == &context && context.live && !buffer.live && !module.live);
    context.live = 0;
}

static LLVMValueRef stage(LLVMModuleRef m, const char *name) {
    assert(m == &module && m->live);
    if (!strcmp(name, "air.vertex"))
        return m->vertex;
    if (!strcmp(name, "air.fragment"))
        return m->fragment;
    if (!strcmp(name, "air.visible"))
        return m->visible;
    if (!strcmp(name, "air.function_constants"))
        return m->constants;
    assert(!strcmp(name, "air.kernel"));
    return m->kernel;
}

unsigned LLVMGetNamedMetadataNumOperands(LLVMModuleRef m, const char *name) {
    LLVMValueRef functions = stage(m, name);
    return functions ? functions->count : 0;
}

void LLVMGetNamedMetadataOperands(LLVMModuleRef m, const char *name, LLVMValueRef *dest) {
    LLVMGetMDNodeOperands(stage(m, name), dest);
}

LLVMValueRef LLVMIsAMDNode(LLVMValueRef value) { return value->kind == NODE ? value : NULL; }
LLVMValueRef LLVMIsAMDString(LLVMValueRef value) { return value->kind == STRING ? value : NULL; }
LLVMValueRef LLVMIsAConstantInt(LLVMValueRef value) { return value->kind == INTEGER ? value : NULL; }
LLVMValueRef LLVMIsAConstantExpr(LLVMValueRef value) { return value->kind == EXPR ? value : NULL; }
LLVMValueRef LLVMIsAFunction(LLVMValueRef value) { return value->kind == FUNCTION ? value : NULL; }

unsigned LLVMGetMDNodeNumOperands(LLVMValueRef node) {
    assert(LLVMIsAMDNode(node));
    return node->count;
}

void LLVMGetMDNodeOperands(LLVMValueRef node, LLVMValueRef *dest) {
    assert(LLVMIsAMDNode(node));
    if (node->count)
        memcpy(dest, node->operands, node->count * sizeof(*dest));
}

const char *LLVMGetMDString(LLVMValueRef value, unsigned *len) {
    assert(LLVMIsAMDString(value));
    *len = strlen(value->name);
    return value->name;
}

long long LLVMConstIntGetSExtValue(LLVMValueRef value) {
    assert(LLVMIsAConstantInt(value));
    return value->number;
}

LLVMValueRef LLVMGetOperand(LLVMValueRef value, unsigned index) {
    assert(LLVMIsAConstantExpr(value) && index == 0);
    return value->operands[index];
}

const char *LLVMGetValueName2(LLVMValueRef value, size_t *len) {
    assert(LLVMIsAFunction(value));
    *len = strlen(value->name);
    return value->name;
}

void check_cleanup(void) {
    assert(!module.live && !buffer.live && !context.live);
}
