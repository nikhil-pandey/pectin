/* Compare the C and Rust subgroup graphs before V3D lowers them. Reuse
 * the same input definitions twice to exercise the tile publication cache. */
#include "graphics/compiler/air_lower.h"
#include "compiler/nir/nir_serialize.h"
#include "util/blob.h"

struct simd_block {
    nir_block *block;
};

struct simd_context {
    nir_builder b;
    struct hash_table *blocks;
    struct mf_air_tile_state tile;
    LLVMValueRef call;
    nir_def *args[4], *result;
    bool simd32, failed, has_subgroups;
    uint32_t status;
};

static void simd_fail(struct simd_context *c, uint32_t status) {
    c->failed = true;
    c->status = status;
}

static nir_def *simd_getd(struct simd_context *c, LLVMValueRef value) {
    for (unsigned i = 0; i < ARRAY_SIZE(c->args) && c->args[i]; i++)
        if (LLVMGetOperand(c->call, i) == value)
            return c->args[i];
    assert(!LLVMGetNumArgOperands(c->call) && value == LLVMGetCalledValue(c->call));
    simd_fail(c, MF_SIMD_MISSING);
    return NULL;
}

static void simd_set_def(struct simd_context *c, LLVMValueRef inst, nir_def *result) {
    assert(inst == c->call);
    c->result = result;
}

#include "simd_reference.inc"

static bool simd_same_block(void *blocks, LLVMBasicBlockRef block, nir_def *value) {
    const struct hash_entry *entry = _mesa_hash_table_search(blocks, block);
    const struct simd_block *translated = entry ? entry->data : NULL;
    return translated && translated->block == nir_def_instr(value)->block;
}

static struct blob simd_graph(LLVMValueRef inst, const char *name, unsigned mode, bool rust) {
    static const nir_shader_compiler_options options = {0};
    struct simd_context c = { .call = inst, .simd32 = mode >= 2 };
    c.b = nir_builder_init_simple_shader(MESA_SHADER_COMPUTE, &options, "simd");
    c.b.shader->info.shared_size = 35;
    c.tile.uniform_args = mode == 4 ? UINT64_MAX : 0;
    c.tile.scratch = mode == 5 ? 44 * 1024 : 0;
    c.blocks = _mesa_pointer_hash_table_create(c.b.shader);
    struct simd_block entry = { nir_start_block(c.b.impl) };
    unsigned count = LLVMGetNumArgOperands(inst);
    for (unsigned i = 0; i < count && i < ARRAY_SIZE(c.args); i++) {
        LLVMValueRef value = LLVMGetOperand(inst, i);
        unsigned width, bits;
        bool floating;
        assert(type_shape(LLVMTypeOf(value), &width, &bits, &floating));
        for (unsigned j = 0; j < i; j++)
            if (LLVMGetOperand(inst, j) == value)
                c.args[i] = c.args[j];
        if (!c.args[i])
            c.args[i] = nir_undef(&c.b, width, bits);
        // A different block prevents publishing the value at its definition.
        if (mode != 3 && LLVMIsAInstruction(value))
            _mesa_hash_table_insert(c.blocks, LLVMGetInstructionParent(value), &entry);
    }

    struct blob blob;
    blob_init(&blob);
    for (unsigned use = 0; use < 2; use++) {
        c.result = NULL;
        if (rust) {
            struct mf_air_simd_result result = mf_air_simd_call(&c.b, inst, name, c.args, count, t_int64,
                                                               c.simd32 ? &c.tile : NULL, c.blocks, simd_same_block);
            c.status = result.status;
            c.result = result.value;
            c.has_subgroups |= result.has_subgroups;
        } else {
            bool handled = emit_simd_call(&c, inst, name, count);
            if (!c.failed)
                c.status = handled ? MF_SIMD_HANDLED : MF_SIMD_OTHER;
        }
        blob_write_uint32(&blob, c.status);
        if (c.result)
            nir_inot(&c.b, c.result);
        if (c.status != MF_SIMD_HANDLED)
            break;
    }
    blob_write_uint8(&blob, c.has_subgroups);
    blob_write_uint32(&blob, c.tile.scratch);
    blob_write_uint32(&blob, c.tile.count);
    for (unsigned i = 0; i < c.tile.count; i++) {
        struct mf_air_publication *p = &c.tile.published[i];
        blob_write_uint32(&blob, p->offset);
        blob_write_uint8(&blob, p->is_float);
        for (unsigned j = 0; j < ARRAY_SIZE(c.args); j++)
            blob_write_uint8(&blob, p->def == c.args[j]);
    }
    nir_serialize(&blob, c.b.shader, false);
    ralloc_free(c.b.shader);
    return blob;
}

static unsigned simd_checks;

static void compare_simd(LLVMValueRef inst) {
    size_t length;
    const char *name = LLVMGetValueName2(LLVMGetCalledValue(inst), &length);
    if (!starts(name, "air.simd_") && !starts(name, "air.quad_") &&
        !starts(name, "air.get_simdgroup_size.") && !starts(name, "air.simdgroup.barrier"))
        return;
    bool saved = t_int64;
    for (unsigned mode = 0; mode < 6; mode++) {
        t_int64 = mode == 1 || mode == 4;
        struct blob old = simd_graph(inst, name, mode, false);
        struct blob rust = simd_graph(inst, name, mode, true);
        if (old.out_of_memory || rust.out_of_memory || old.size != rust.size ||
            memcmp(old.data, rust.data, old.size)) {
            char *text = LLVMPrintValueToString(inst);
            fprintf(stderr, "SIMD mismatch in mode %u, %s\n", mode, text);
            LLVMDisposeMessage(text);
            abort();
        }
        blob_finish(&old);
        blob_finish(&rust);
        ++simd_checks;
    }
    t_int64 = saved;
}
