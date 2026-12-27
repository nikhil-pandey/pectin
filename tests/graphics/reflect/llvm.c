#include "metadata.h"

#include <assert.h>
#include <string.h>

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
    // The C stitcher releases the copied input immediately after parsing.
    assert(input == &buffer && buffer.live);
    assert(!module.live || module.eager_parse);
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
