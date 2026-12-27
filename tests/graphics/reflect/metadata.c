// Supply the same borrowed LLVM values to the C and Rust readers without
// requiring the Apple toolchain or a host LLVM installation in Bazel.
#include <llvm-c/BitReader.h>
#include <assert.h>
#include <stdio.h>
#include <string.h>

extern int compare_reflection(const void *, size_t, const char *, size_t);

struct LLVMOpaqueValue {
    enum { STRING, INTEGER, NODE, FUNCTION, EXPR } kind;
    const char *name;
    long long number;
    LLVMValueRef *operands;
    unsigned count;
};

static struct LLVMOpaqueModule {
    LLVMValueRef vertex, fragment, kernel;
    int live;
} module;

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
    assert(ctx == &context && context.live && !buffer.live);
    context.live = 0;
}

static LLVMValueRef stage(LLVMModuleRef m, const char *name) {
    assert(m == &module && m->live);
    if (!strcmp(name, "air.vertex"))
        return m->vertex;
    if (!strcmp(name, "air.fragment"))
        return m->fragment;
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

#define COUNT(items) (sizeof(items) / sizeof((items)[0]))
#define TEXT(s) (&(struct LLVMOpaqueValue){.kind = STRING, .name = (s)})
#define INT(n) (&(struct LLVMOpaqueValue){.kind = INTEGER, .number = (n)})
#define FUNC(s) (&(struct LLVMOpaqueValue){.kind = FUNCTION, .name = (s)})
#define LIST(items) (&(struct LLVMOpaqueValue){.kind = NODE, .operands = (items), .count = COUNT(items)})
#define MD(...) LIST(((LLVMValueRef[]){__VA_ARGS__}))

int main(void) {
    for (size_t cap = 0; cap <= 64; ++cap) {
        assert(!compare_reflection("", 0, NULL, cap));
        assert(!compare_reflection("air", 3, "missing", cap));
    }

    LLVMValueRef texel = TEXT("array<depth2d_ms_array<float, sample>, 3>");
    LLVMValueRef texture = MD(INT(1), TEXT("air.texture"), TEXT("air.location_index"), INT(11), INT(3),
                              TEXT("air.write"), TEXT("air.arg_type_name"), texel);
    LLVMValueRef sampler = MD(INT(2), TEXT("air.sampler"), TEXT("air.location_index"), INT(14), INT(1),
                              TEXT("air.arg_unused"), TEXT("air.arg_name"), TEXT("air.write"));
    LLVMValueRef numeric = TEXT("packed_half4x3");
    LLVMValueRef small = MD(INT(0), INT(16), INT(3), numeric, TEXT("matrix"));
    LLVMValueRef pointer = MD(INT(3), TEXT("air.buffer"), TEXT("air.location_index"), INT(15), INT(1),
                              TEXT("air.address_space"), INT(2), TEXT("air.arg_type_size"), INT(48),
                              TEXT("air.struct_type_info"), small, TEXT("air.arg_type_name"), TEXT("Matrices"));
    LLVMValueRef fields = MD(TEXT("air.struct_type_info"), small, INT(0), INT(48), INT(2), TEXT("Set"), TEXT("sets"),
                             TEXT("air.indirect_argument"), INT(5),
                             INT(96), INT(8), INT(0), TEXT("texture"), TEXT("images"),
                             TEXT("air.indirect_argument"), texture,
                             INT(104), INT(8), INT(0), TEXT("sampler"), TEXT("filter"),
                             TEXT("air.indirect_argument"), sampler,
                             INT(112), INT(8), INT(0), TEXT("Matrices"), TEXT("ptr"),
                             TEXT("air.indirect_argument"), pointer);
    LLVMValueRef args = MD(INT(0), TEXT("air.indirect_buffer"), TEXT("air.struct_type_info"), fields,
                           TEXT("air.read_write"), TEXT("air.arg_name"), TEXT("args"),
                           TEXT("air.arg_type_name"), TEXT("Args"), TEXT("air.arg_type_align_size"), INT(16));
    LLVMValueRef group = MD(INT(4), TEXT("air.buffer"), TEXT("air.address_space"), INT(3));
    LLVMValueRef constant = MD(INT(5), TEXT("air.constant"), TEXT("air.arg_type_name"), numeric);
    LLVMValueRef attr = MD(INT(6), TEXT("air.vertex_input"), TEXT("air.location_index"), INT(31));
    LLVMValueRef invalid = MD(INT(7), TEXT("air.vertex_input"), TEXT("air.location_index"), INT(32));
    LLVMValueRef inputs = MD(args, group, texture, sampler, constant, attr, invalid, NULL);
    LLVMValueRef expression = &(struct LLVMOpaqueValue){.kind = EXPR, .operands = (LLVMValueRef[]){FUNC("draw")}};
    LLVMValueRef draw = MD(expression, NULL, inputs);
    module.vertex = MD(MD(FUNC("empty"), NULL, INT(0)), draw);
    module.fragment = MD(MD(INT(0), NULL, inputs), MD(FUNC("shade"), NULL, inputs));
    assert(compare_reflection("air", 3, NULL, 128));
    assert(compare_reflection("air", 3, "shade", 128));
    assert(!compare_reflection("air", 3, "draw2", 128));
    module.kernel = MD(draw);
    assert(compare_reflection("air", 3, "other", 128));

    const char *numbers[] = {"float", "half", "int", "uint", "short", "ushort", "char", "uchar", "bool",
                             "long", "ulong", "bfloat", "invalid"};
    const char *suffixes[] = {"", "2", "3", "4", "5", "2x2", "3x4", "4x2", "2x5", "4x3x2"};
    char name[64];
    for (unsigned i = 0; i < COUNT(numbers); ++i) {
        for (unsigned j = 0; j < COUNT(suffixes); ++j) {
            snprintf(name, sizeof(name), "%s%s", numbers[i], suffixes[j]);
            numeric->name = name;
            assert(compare_reflection("air", 3, "draw", 128));
        }
    }
    const char *textures[] = {"1d", "1d_array", "2d", "2d_array", "2d_ms", "cube", "cube_array", "3d",
                              "2d_ms_array", "_buffer", "unknown"};
    numeric->name = "packed_uint3";
    for (unsigned i = 0; i < COUNT(textures); ++i) {
        snprintf(name, sizeof(name), "texture%s<half, sample>", textures[i]);
        texel->name = name;
        assert(compare_reflection("air", 3, "draw", 128));
    }

    // The function and input records are capped at 64 operands, unlike
    // struct fields and input lists. Include a cycle at the struct depth limit.
    LLVMValueRef record[66] = {INT(0), TEXT("air.buffer"), [63] = TEXT("air.arg_unused"),
                               [64] = TEXT("air.arg_name"), [65] = TEXT("ignored")};
    LLVMValueRef many[70] = {LIST(record), args, [69] = constant};
    draw->operands[2] = LIST(many);
    fields->operands[1] = fields;
    assert(compare_reflection("air", 3, "draw", 128));
    fields->operands[1] = small;
    fields->count--;
    assert(compare_reflection("air", 3, "draw", 128));
    assert(!module.live && !buffer.live && !context.live);
    puts("PASS AIR reflection trees, metadata bounds, function selection and diagnostics");
    return 0;
}
