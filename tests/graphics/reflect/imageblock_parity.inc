/* Exercise implicit render targets, explicit shared-memory slices and
 * absent arguments in both the C reference and the linked Rust library. */
#include "graphics/compiler/air_lower.h"
#include "graphics/compiler/air_math.h"
#include "compiler/nir/nir_serialize.h"
#include "util/blob.h"

struct imageblock_value {
    enum aval_kind kind;
    uint32_t res;
    nir_def *offset;
};

struct imageblock_context {
    nir_builder b;
    struct mf_air_info *info;
    LLVMValueRef call;
    struct blob graph;
    nir_load_const_instr *ib_base_const;
    nir_def *ib_size_def, *value;
    struct imageblock_value tex, slice, result;
    unsigned tile_members;
    uint32_t tile_member_off[MF_AIR_TILE_MAX_RTS], tile_member_rt[MF_AIR_TILE_MAX_RTS];
    uint32_t status, detail;
    bool failed;
};

static void imageblock_error(struct imageblock_context *c, uint32_t status, uint32_t detail) {
    c->failed = true;
    c->status = status;
    c->detail = detail;
}

static struct imageblock_value *imageblock_get(struct imageblock_context *c, LLVMValueRef value) {
    blob_write_bytes(&c->graph, &value, sizeof(value));
    return value == LLVMGetOperand(c->call, 0) ? &c->tex : &c->slice;
}

static struct imageblock_value *imageblock_get_tex(struct imageblock_context *c, LLVMValueRef value) {
    struct imageblock_value *a = imageblock_get(c, value);
    if (a->kind == AV_NULL_PTR) {
        a->kind = AV_TEXTURE;
        a->res = ~0u;
    }
    return a;
}

static nir_def *imageblock_getd(struct imageblock_context *c, LLVMValueRef value) {
    blob_write_bytes(&c->graph, &value, sizeof(value));
    unsigned width, bits;
    bool floating;
    assert(type_shape(LLVMTypeOf(value), &width, &bits, &floating));
    return nir_undef(&c->b, width, bits);
}

static void imageblock_set(struct imageblock_context *c, nir_def *value) {
    c->status = MF_IB_VALUE;
    c->value = value;
}

static struct imageblock_value *imageblock_new(struct imageblock_context *c, enum aval_kind kind) {
    c->status = kind == AV_PTR_SHARED ? MF_IB_SHARED : MF_IB_NULL;
    c->result.kind = kind;
    return &c->result;
}

#include "imageblock_reference.inc"

static struct mf_air_texture_operand lookup_imageblock(void *data, LLVMValueRef value, bool plain) {
    if (plain)
        return (struct mf_air_texture_operand){ .def = imageblock_getd(data, value) };
    struct imageblock_value *a = imageblock_get(data, value);
    return (struct mf_air_texture_operand){ a->offset, a->kind, a->res };
}

static struct blob imageblock_graph(LLVMValueRef inst, const char *name, unsigned mode, bool rust) {
    static const nir_shader_compiler_options options = {0};
    struct mf_air_info info = { .imageblock_pixel_bytes = mode == 1 ? 0 : 16,
                                .texture_mask = mode == 2 ? 0xff00 : 0 };
    memset(info.texture_dim, 0xff, sizeof(info.texture_dim));
    struct imageblock_context c = { .info = &info, .call = inst, .status = MF_IB_STORE,
                                    .tile_members = mode == 3 ? 0 : 2,
                                    .tile_member_off = {0, 8}, .tile_member_rt = {0, 7} };
    blob_init(&c.graph);
    c.b = nir_builder_init_simple_shader(MESA_SHADER_COMPUTE, &options, "imageblock");
    if (mode == 8)
        c.b.impl->structured = false;
    if (mode != 3) {
        c.ib_size_def = nir_undef(&c.b, 2, 32);
        c.ib_base_const = nir_load_const_instr_create(c.b.shader, 1, 32);
        c.ib_base_const->value[0].u32 = 12;
        nir_builder_instr_insert(&c.b, &c.ib_base_const->instr);
    }
    c.tex.kind = mode == 4 ? AV_NULL_PTR : mode == 5 ? AV_PTR_SSBO : AV_TEXTURE;
    c.tex.res = 3;
    c.slice.kind = mode == 6 ? AV_NULL_PTR : AV_PTR_SHARED;
    c.slice.offset = mode == 7 ? &c.ib_base_const->def : nir_undef(&c.b, 1, 32);
    unsigned count = LLVMGetNumArgOperands(inst);
    if (rust) {
        const struct mf_air_imageblock block = {
            .size = c.ib_size_def, .base = c.ib_base_const ? &c.ib_base_const->def : NULL,
            .offsets = c.tile_member_off, .targets = c.tile_member_rt, .members = c.tile_members,
            .pixel_bytes = info.imageblock_pixel_bytes, .texture_mask = info.texture_mask,
        };
        struct mf_air_imageblock_result result = mf_air_imageblock_call(&c.b, inst, count, t_int64, &block,
                                                                        (mf_air_texture_lookup){ &c, lookup_imageblock });
        c.status = result.status;
        c.detail = result.detail;
        c.value = result.value;
        info.imageblock_min_w = result.min_w;
        info.imageblock_min_h = result.min_h;
        if (result.slot < ARRAY_SIZE(info.texture_dim))
            info.texture_dim[result.slot] = MF_AIR_TEX_2D;
    } else {
        if (!reference_imageblock_call(&c, inst, name, count))
            c.status = MF_IB_OTHER;
        if (c.status == MF_IB_SHARED)
            c.value = c.result.offset;
    }
    if (c.value)
        nir_inot(&c.b, c.value);
    blob_write_uint32(&c.graph, c.status);
    blob_write_uint32(&c.graph, c.detail);
    blob_write_uint32(&c.graph, info.imageblock_min_w);
    blob_write_uint32(&c.graph, info.imageblock_min_h);
    blob_write_bytes(&c.graph, info.texture_dim, sizeof(info.texture_dim));
    nir_serialize(&c.graph, c.b.shader, false);
    ralloc_free(c.b.shader);
    return c.graph;
}

static unsigned imageblock_checks;

static void compare_imageblock(LLVMValueRef inst) {
    size_t length;
    const char *name = LLVMGetValueName2(LLVMGetCalledValue(inst), &length);
    if (!starts(name, "air.") || !strstr(name, "imageblock"))
        return;
    for (unsigned mode = 0; mode < 9; mode++) {
        struct blob old = imageblock_graph(inst, name, mode, false);
        struct blob rust = imageblock_graph(inst, name, mode, true);
        if (old.out_of_memory || rust.out_of_memory || old.size != rust.size ||
            memcmp(old.data, rust.data, old.size)) {
            char *text = LLVMPrintValueToString(inst);
            fprintf(stderr, "imageblock mismatch in mode %u, %s\n", mode, text);
            LLVMDisposeMessage(text);
            abort();
        }
        blob_finish(&old);
        blob_finish(&rust);
        ++imageblock_checks;
    }
}
