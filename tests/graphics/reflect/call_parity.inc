/* Dispatch the same calls with Metal and OpenCL math, native and tile
 * subgroups, and live, null or unsupported secondary-result pointers. */
#include <stdarg.h>
#include "graphics/compiler/air_lower.h"
#include "graphics/compiler/air_math.h"

static bool
is_mem_ptr(const struct mf_air_pointer *a)
{
   return a && (a->kind == AV_PTR_UBO || a->kind == AV_PTR_SSBO || a->kind == AV_PTR_SHARED ||
                a->kind == AV_PTR_PRIV || a->kind == AV_PTR_GLOBAL);
}

struct call_context {
    nir_builder b;
    struct blob graph;
    struct mf_air_tile_state tile;
    struct hash_table *blocks;
    struct mf_air_pointer pointer;
    LLVMValueRef destination;
    nir_def *result, *offset;
    bool opencl, simd32, has_subgroups, failed;
    char error[256];
};

static void call_fail(struct call_context *c, const char *fmt, ...) {
    c->failed = true;
    va_list args;
    va_start(args, fmt);
    vsnprintf(c->error, sizeof(c->error), fmt, args);
    va_end(args);
}

static nir_def *call_getd(struct call_context *c, LLVMValueRef value) {
    blob_write_bytes(&c->graph, &value, sizeof(value));
    unsigned width, bits;
    bool floating;
    assert(type_shape(LLVMTypeOf(value), &width, &bits, &floating));
    return nir_undef(&c->b, width, bits);
}

static struct mf_air_pointer *call_get(struct call_context *c, LLVMValueRef value) {
    assert(LLVMGetTypeKind(LLVMTypeOf(value)) == LLVMPointerTypeKind);
    blob_write_bytes(&c->graph, &value, sizeof(value));
    c->destination = value;
    if (c->pointer.kind == AV_PTR_SHARED)
        c->offset = nir_imm_int(&c->b, 0);
    return &c->pointer;
}

static bool lookup_call(void *data, LLVMValueRef value, struct mf_air_address *address, nir_def **def) {
    struct call_context *c = data;
    if (address) {
        address->root = *call_get(c, value);
        address->offset = c->offset;
        address->which = address->nn = NULL;
    } else {
        *def = call_getd(c, value);
    }
    return !c->failed;
}

static void call_store(void *data, LLVMValueRef destination, nir_def *value) {
    struct call_context *c = data;
    assert(c->destination == destination && is_mem_ptr(&c->pointer));
    blob_write_bytes(&c->graph, &destination, sizeof(destination));
    nir_store_shared(&c->b, value, c->offset,
                     .write_mask = nir_component_mask(value->num_components), .align_mul = 4);
}

#include "call_reference.inc"

static struct blob call_graph(LLVMValueRef inst, unsigned mode, bool rust) {
    static const nir_shader_compiler_options options = {0};
    struct call_context c = { .opencl = mode & 1, .simd32 = mode >= 2 };
    c.pointer.kind = mode < 2 ? AV_PTR_SHARED : mode < 4 ? AV_NULL_PTR : AV_TEXTURE;
    c.tile.scratch = mode == 5 ? 48 * 1024 : 0;
    c.b = nir_builder_init_simple_shader(MESA_SHADER_COMPUTE, &options, "arithmetic");
    c.blocks = _mesa_pointer_hash_table_create(c.b.shader);
    blob_init(&c.graph);
    if (rust) {
        struct mf_air_arithmetic_result result =
            mf_air_arithmetic_call(&c.b, inst, LLVMGetNumArgOperands(inst), c.opencl, t_int64,
                                   (mf_air_memory_lookup){ &c, lookup_call }, c.simd32 ? &c.tile : NULL,
                                   c.blocks, simd_same_block);
        c.result = result.value;
        c.has_subgroups = result.has_subgroups;
        assert(!result.store_error && !result.writes_addresses);
        /* Record the actual store through the resolved pointer, as call_store does. */
        if (c.offset) {
            nir_foreach_use(src, c.offset) {
                nir_intrinsic_instr *op = nir_instr_as_intrinsic(nir_src_use_instr(src));
                assert(op->intrinsic == nir_intrinsic_store_shared && src == &op->src[1]);
                blob_write_bytes(&c.graph, &c.destination, sizeof(c.destination));
            }
        }
        if (result.error) {
            size_t length;
            const char *name = LLVMGetValueName2(LLVMGetCalledValue(inst), &length);
            call_fail(&c, result.error, result.normalized[0] ? result.normalized : name);
        } else if (result.reverse_bits) {
            call_fail(&c, "air.reverse_bits unsupported bit size %u", result.reverse_bits);
        } else if (result.demote) {
            nir_demote(&c.b);
        }
    } else {
        reference_arithmetic_call(&c, inst);
    }
    if (c.result)
        nir_inot(&c.b, c.result);
    blob_write_string(&c.graph, c.error);
    blob_write_uint8(&c.graph, c.has_subgroups);
    blob_write_uint32(&c.graph, c.tile.scratch);
    nir_serialize(&c.graph, c.b.shader, false);
    ralloc_free(c.b.shader);
    return c.graph;
}

static unsigned call_checks;

static void compare_arithmetic(LLVMValueRef inst) {
    bool saved = t_int64;
    for (unsigned mode = 0; mode < 6; mode++) {
        t_int64 = mode == 1 || mode == 4;
        struct blob old = call_graph(inst, mode, false);
        struct blob rust = call_graph(inst, mode, true);
        if (old.out_of_memory || rust.out_of_memory || old.size != rust.size ||
            memcmp(old.data, rust.data, old.size)) {
            char *text = LLVMPrintValueToString(inst);
            fprintf(stderr, "Arithmetic call mismatch in mode %u, %s\n", mode, text);
            LLVMDisposeMessage(text);
            abort();
        }
        blob_finish(&old);
        blob_finish(&rust);
        ++call_checks;
    }
    t_int64 = saved;
}
