/* Feed the same LLVM calls to the driver's texture translator and its C
 * reference. Compare operand identities within each pair of translations
 * so that equally typed arguments such as dx and dy cannot silently swap. */
#include "graphics/compiler/air2nir.h"
#include "graphics/compiler/air_lower.h"
#include "compiler/nir/nir_serialize.h"
#include "util/blob.h"
#include <stdarg.h>

struct texture_value {
    enum aval_kind kind;
    unsigned res, nm;
    nir_def *def, *nn, *m[2];
};

struct texture_context {
    nir_builder b;
    struct mf_air_info *info;
    LLVMValueRef call;
    struct blob operands;
    struct texture_value tex, sampler, result;
    bool failed, has_gradients;
    char error[256];
};

static void texture_fail(struct texture_context *c, const char *format, ...) {
    va_list ap;
    va_start(ap, format);
    vsnprintf(c->error, sizeof(c->error), format, ap);
    va_end(ap);
    c->failed = true;
}

static struct texture_value *texture_get(struct texture_context *c, LLVMValueRef v) {
    return v == LLVMGetOperand(c->call, 0) ? &c->tex : &c->sampler;
}

static struct texture_value *get_tex(struct texture_context *c, LLVMValueRef v) {
    struct texture_value *a = texture_get(c, v);
    if (a->kind == AV_NULL_PTR) {
        a->kind = AV_TEXTURE;
        a->res = ~0u;
    }
    return a;
}

static nir_def *texture_getd(struct texture_context *c, LLVMValueRef v) {
    blob_write_bytes(&c->operands, &v, sizeof(v));
    unsigned n, bits;
    bool floating;
    assert(type_shape(LLVMTypeOf(v), &n, &bits, &floating));
    return nir_undef(&c->b, n, bits);
}

static struct texture_value *texture_new(struct texture_context *c, LLVMValueRef v, enum aval_kind kind) {
    assert(v == c->call);
    c->result.kind = kind;
    return &c->result;
}

static void texture_set(struct texture_context *c, LLVMValueRef v, nir_def *d) {
    texture_new(c, v, AV_VALUE)->def = d;
}

#include "texture_reference.inc"

static struct mf_air_texture_operand lookup_texture(void *data, LLVMValueRef v, bool plain) {
    if (plain)
        return (struct mf_air_texture_operand){ .def = texture_getd(data, v) };
    struct texture_value *a = texture_get(data, v);
    return (struct mf_air_texture_operand){ a->nn, a->kind, a->res };
}

static bool rust_texture_call(struct texture_context *c, LLVMValueRef inst) {
    struct mf_air_texture_result result;
    if (!mf_air_texture_call(&c->b, inst, LLVMGetNumArgOperands(inst),
                             c->b.shader->info.stage == MESA_SHADER_FRAGMENT, t_int64,
                             (mf_air_texture_lookup){ c, lookup_texture }, &result))
        return false;
    if (result.slot < ARRAY_SIZE(c->info->texture_dim))
        c->info->texture_dim[result.slot] = result.dimension;
    c->has_gradients = result.gradients;
    if (result.error) {
        size_t len;
        texture_fail(c, result.error, LLVMGetValueName2(LLVMGetCalledValue(inst), &len));
    } else if (result.kind == AV_AGG) {
        c->result.kind = AV_AGG;
        c->result.nm = 2;
        c->result.m[0] = result.value;
        c->result.m[1] = nir_imm_intN_t(&c->b, 0, 8);
    } else {
        c->result.kind = result.kind;
        c->result.def = result.value;
        c->result.res = result.kind == AV_TEXTURE ? ~0u : 0;
    }
    return true;
}

static struct blob texture_graph(LLVMValueRef inst, mesa_shader_stage stage, unsigned mode, bool rust) {
    static const nir_shader_compiler_options options = {0};
    struct mf_air_info info = {0};
    memset(info.texture_dim, 0xff, sizeof(info.texture_dim));
    struct texture_context c = { .info = &info, .call = inst };
    c.b = nir_builder_init_simple_shader(stage, &options, "texture");
    c.tex.kind = mode == 1 ? AV_NULL_PTR : mode == 2 ? AV_PTR_SSBO : AV_TEXTURE;
    c.tex.res = mode == 3 ? ~0u : 3;
    c.sampler.kind = mode == 4 ? AV_NULL_PTR : AV_SAMPLER;
    c.sampler.res = 7;
    if (mode == 5)
        c.tex.nn = nir_undef(&c.b, 1, 1);
    blob_init(&c.operands);
    bool handled = rust ? rust_texture_call(&c, inst) : reference_texture_call(&c, inst);
    struct blob blob;
    blob_init(&blob);
    blob_write_uint8(&blob, handled);
    assert(!c.operands.out_of_memory);
    blob_write_uint32(&blob, c.operands.size);
    if (c.operands.size)
        blob_write_bytes(&blob, c.operands.data, c.operands.size);
    blob_finish(&c.operands);
    if (handled) {
        if (c.result.def)
            nir_inot(&c.b, c.result.def);
        for (unsigned i = 0; i < c.result.nm; i++)
            nir_inot(&c.b, c.result.m[i]);
        blob_write_uint8(&blob, c.result.kind);
        blob_write_uint32(&blob, c.result.res);
        blob_write_uint32(&blob, c.result.nm);
        blob_write_uint8(&blob, c.has_gradients);
        blob_write_bytes(&blob, info.texture_dim, sizeof(info.texture_dim));
        blob_write_string(&blob, c.error);
        nir_serialize(&blob, c.b.shader, false);
    }
    ralloc_free(c.b.shader);
    return blob;
}

unsigned compare_texture(LLVMValueRef inst) {
    unsigned texture_checks = 0;
    t_int64 = true;
    static const mesa_shader_stage stages[] = { MESA_SHADER_COMPUTE, MESA_SHADER_FRAGMENT };
    for (unsigned i = 0; i < ARRAY_SIZE(stages); i++) {
        for (unsigned mode = 0; mode < 6; mode++) {
            struct blob old = texture_graph(inst, stages[i], mode, false);
            struct blob rust = texture_graph(inst, stages[i], mode, true);
            if (old.out_of_memory || rust.out_of_memory || old.size != rust.size ||
                memcmp(old.data, rust.data, old.size)) {
                char *text = LLVMPrintValueToString(inst);
                fprintf(stderr, "texture mismatch at stage %u mode %u, %s\n", stages[i], mode, text);
                LLVMDisposeMessage(text);
                abort();
            }
            bool handled = *(uint8_t *)old.data;
            blob_finish(&old);
            blob_finish(&rust);
            if (!handled)
                break;
            texture_checks += handled;
        }
    }
    return texture_checks;
}
