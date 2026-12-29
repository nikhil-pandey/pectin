/* Specialization edits IR. Keep the original module for the other fixture
 * checks and compare independent clones before LLVM optimizes either one. */
#include "graphics/compiler/air2nir.h"
#include <stdarg.h>

struct fc_context {
    LLVMModuleRef mod;
    struct mf_air_info *info;
    char error[256];
};

static void fc_fail(struct fc_context *c, const char *format, ...) {
    va_list args;
    va_start(args, format);
    vsnprintf(c->error, sizeof(c->error), format, args);
    va_end(args);
}

#include "specialize_reference.inc"

static void compare_predicates(LLVMModuleRef module) {
    unsigned n = LLVMGetNamedMetadataNumOperands(module, "test.predicates");
    LLVMValueRef nodes[8];
    assert(n <= ARRAY_SIZE(nodes));
    LLVMGetNamedMetadataOperands(module, "test.predicates", nodes);
    for (unsigned i = 0; i < n; i++) {
        LLVMValueRef ops[16];
        unsigned operands = md_ops(nodes[i], ops, ARRAY_SIZE(ops));
        for (unsigned j = 0; j < operands; j++) {
            int64_t expected = 41, actual = 41;
            assert(md_int_expr(ops[j], &expected) == mf_air_integer_expression(ops[j], &actual));
            assert(expected == actual);
        }
        for (unsigned at = 0; at < 2; at++) {
            LLVMValueRef expected[16], actual[16];
            unsigned count = operands, size = operands;
            memcpy(expected, ops, count * sizeof(*expected));
            memcpy(actual, ops, count * sizeof(*actual));
            struct fc_context c = {0};
            int present = fc_predicate(&c, expected, &count, at);
            assert(present == mf_air_fc_predicate(actual, &size, at));
            assert(count == size && !memcmp(actual, expected, count * sizeof(*actual)));
        }
    }
}

static unsigned specialization_checks;

static void compare_constants(LLVMModuleRef source, const struct mf_air_constants *fc) {
    struct mf_air_info info = {0};
    struct fc_context c = { .mod = LLVMCloneModule(source), .info = &info };
    struct fc_context rust = { .mod = LLVMCloneModule(source) };
    bool ok = specialize(&c, fc);
    uint64_t declared[2] = {0};
#if 0 /* Previous comparison reconstructed the message from a status code. */
    struct mf_air_specialization r = mf_air_specialize(rust.mod, fc, declared);
    assert(ok == (r.status == MF_AIR_FC_DONE));
    assert(!memcmp(info.function_constants, declared, sizeof(declared)));
    switch (r.status) {
    case MF_AIR_FC_DONE:
        compare_predicates(rust.mod);
        break;
    case MF_AIR_FC_LIMIT:
        fc_fail(&rust, "%u function constants (max %u)", (unsigned)r.detail, MF_AIR_MAX_FUNCTION_CONSTANTS);
        break;
    case MF_AIR_FC_MALFORMED:
        fc_fail(&rust, "malformed !air.function_constants entry");
        break;
    case MF_AIR_FC_INDEX:
        fc_fail(&rust, "function constant index %lld out of range", (long long)r.detail);
        break;
    case MF_AIR_FC_UNSUPPORTED: {
        const char *name = md_str(r.name);
        char *type = LLVMPrintTypeToString(r.type);
        fc_fail(&rust, "function constant %s of type %.40s not supported yet", name ? name : "?", type);
        LLVMDisposeMessage(type);
        break;
    }
    }
#endif
    bool result = mf_air_specialize(rust.mod, fc, declared, rust.error, sizeof(rust.error));
    assert(ok == result);
    assert(!memcmp(info.function_constants, declared, sizeof(declared)));
    if (result)
        compare_predicates(rust.mod);
    assert(!strcmp(c.error, rust.error));
    assert(static_init_evaluated(&c) == mf_air_static_init_evaluated(rust.mod));
    char *expected = LLVMPrintModuleToString(c.mod);
    char *actual = LLVMPrintModuleToString(rust.mod);
    assert(!strcmp(expected, actual));
    LLVMDisposeMessage(actual);
    LLVMDisposeMessage(expected);
    LLVMDisposeModule(rust.mod);
    LLVMDisposeModule(c.mod);
    ++specialization_checks;
}

static void compare_specialization(LLVMModuleRef module) {
    compare_constants(module, NULL);
    if (!LLVMGetNamedMetadataNumOperands(module, "air.function_constants"))
        return;
    struct mf_air_constants values = {0};
    // Signed zero, subnormal, infinities and NaNs in packed half precision.
    const uint16_t halves[] = { 0x8000, 0x0001, 0x83ff, 0x3c00, 0x7c00, 0xfc00, 0x7c01, 0xfe12 };
    for (unsigned i = 0; i < MF_AIR_MAX_FUNCTION_CONSTANTS; i += 2)
        mf_air_constant_set(&values, i, halves, sizeof(halves));
    compare_constants(module, &values);
    memset(&values, 0xff, sizeof(values));
    compare_constants(module, &values);

    unsigned n = LLVMGetNamedMetadataNumOperands(module, "test.invalid");
    LLVMValueRef nodes[8];
    assert(n <= ARRAY_SIZE(nodes));
    for (unsigned i = 0; i < n; i++) {
        LLVMModuleRef invalid = LLVMCloneModule(module);
        LLVMGetNamedMetadataOperands(invalid, "test.invalid", nodes);
        LLVMAddNamedMetadataOperand(invalid, "air.function_constants", nodes[i]);
        compare_constants(invalid, &values);
        LLVMDisposeModule(invalid);
    }
}
