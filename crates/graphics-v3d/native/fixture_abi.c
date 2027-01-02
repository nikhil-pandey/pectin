/* Native Mesa fixture operations. The Rust launchers own stage selection,
 * builder creation, every shader recipe and validation. Keep inline builders,
 * private allocator functions and instruction bitfields in this translation unit. */
#ifdef PECTIN_INTERVAL_TEST
/* The patched allocator has two file-local helpers and private graph fields.
 * Compile the exact sources in this workload only, outside the driver. */
#include "util/register_allocate.c"
#include "broadcom/compiler/vir_register_allocate.c"

__typeof__(&ra_test_adjacency_bit) const pectin_test_adjacent = ra_test_adjacency_bit;

bool pectin_test_dense(struct ra_graph *g) { return g->adjacency != NULL; }
unsigned pectin_test_neighbors(struct ra_graph *g, unsigned node) { return g->nodes[node].adjacency.size; }

void pectin_test_live_edges(struct ra_graph *g, unsigned count, int *start, int *end)
{
   struct v3d_device_info device = { .ver = 71 };
   struct v3d_compile compiler = {
      .devinfo = &device, .g = g, .num_temps = count,
      .temp_start = start, .temp_end = end,
   };
   add_live_edges(&compiler);
}
#else
#include "mfv3d.h"
#include "compiler/glsl_types.h"
#include "compiler/nir/nir_builder.h"
#include <stddef.h>

_Static_assert(sizeof(nir_builder) == 40 && _Alignof(nir_builder) == 8 &&
               offsetof(nir_builder, shader) == 24 && offsetof(nir_builder, impl) == 32, "NIR builder");
_Static_assert(sizeof(mesa_shader_stage) == 4 && MESA_SHADER_VERTEX == 0 &&
               MESA_SHADER_FRAGMENT == 4 && MESA_SHADER_COMPUTE == 5, "shader stages");
#define ENTRY(name) __typeof__(&nir_##name) const pectin_fixture_##name = nir_##name

#if defined(PECTIN_GPU_TEST) || defined(PECTIN_PREPARED_TEST) || defined(PECTIN_COMMAND_LIST_TEST) || \
    defined(PECTIN_AIR_SURVEY_TEST)
_Static_assert(VERT_ATTRIB_GENERIC0 == 15 && VERT_ATTRIB_GENERIC1 == 16 &&
               VARYING_SLOT_POS == 0 && VARYING_SLOT_VAR0 == 32 && FRAG_RESULT_DATA0 == 4 &&
               INTERP_MODE_NONE == 0 && INTERP_MODE_SMOOTH == 1, "shader variable locations");

_Static_assert(sizeof(nir_variable_mode) == 4 && nir_var_shader_in == (1 << 2) &&
               nir_var_shader_out == (1 << 3) && nir_var_mem_shared == (1 << 24), "variable modes");

ENTRY(store_var);
#endif

#if defined(PECTIN_GPU_TEST) || defined(PECTIN_AIR_SURVEY_TEST)
ENTRY(imm_vec4);
#endif

#if defined(PECTIN_GPU_TEST) || defined(PECTIN_PREPARED_TEST) || defined(PECTIN_COMMAND_LIST_TEST)
ENTRY(load_var);
#endif

#if defined(PECTIN_GPU_TEST) || defined(PECTIN_PREPARED_TEST)
ENTRY(fadd);
#endif

#if defined(PECTIN_COMMAND_LIST_TEST) || defined(PECTIN_BYTE_DOT_TEST)
ENTRY(load_local_invocation_index);
#endif

#if defined(PECTIN_GPU_TEST) || defined(PECTIN_COMMAND_LIST_TEST) || defined(PECTIN_BYTE_DOT_TEST)
ENTRY(channel);
ENTRY(imm_int);
ENTRY(vec4);
#endif

#if defined(PECTIN_GPU_TEST) || defined(PECTIN_COMMAND_LIST_TEST)
ENTRY(imm_float);
_Static_assert(offsetof(nir_tex_instr, instr) == 0, "texture instruction");

nir_def *pectin_fixture_sample(nir_tex_instr *tex, nir_def *uv)
{
    tex->sampler_dim = GLSL_SAMPLER_DIM_2D;
    tex->op = nir_texop_tex;
    tex->dest_type = nir_type_float32;
    tex->coord_components = 2;
    tex->texture_index = tex->sampler_index = 0;
    tex->src[0] = nir_tex_src_for_ssa(nir_tex_src_coord, uv);
    nir_def_init(&tex->instr, &tex->def, 4, 32);
    return &tex->def;
}
#endif

#if defined(PECTIN_GPU_TEST) || defined(PECTIN_BYTE_DOT_TEST)
ENTRY(iadd);
ENTRY(iadd_imm);
ENTRY(iand_imm);
ENTRY(ishl_imm);

/* Mesa 26.3.2 src/compiler/nir/nir_builder_opcodes_h.py. */
#define BUILD(name) __typeof__(&_nir_build_##name) const pectin_fixture_build_##name = _nir_build_##name
#define RECORD(name, bytes) \
   (sizeof(struct _nir_##name##_indices) == (bytes) && _Alignof(struct _nir_##name##_indices) == 4 && \
    offsetof(struct _nir_##name##_indices, _) == 0)
#define FIELD(name, field, byte) (offsetof(struct _nir_##name##_indices, field) == (byte))
_Static_assert(sizeof(enum gl_access_qualifier) == 4 &&
               RECORD(load_ssbo, 20) && FIELD(load_ssbo, access, 4) && FIELD(load_ssbo, align_mul, 8) &&
               FIELD(load_ssbo, align_offset, 12) && FIELD(load_ssbo, offset_shift, 16) &&
               RECORD(store_ssbo, 24) && FIELD(store_ssbo, write_mask, 4) && FIELD(store_ssbo, access, 8) &&
               FIELD(store_ssbo, align_mul, 12) && FIELD(store_ssbo, align_offset, 16) &&
               FIELD(store_ssbo, offset_shift, 20), "SSBO load and store indices");
BUILD(load_ssbo);
BUILD(store_ssbo);
#endif

#if defined(PECTIN_COMMAND_LIST_TEST)
_Static_assert(MF_LOAD_CLEAR == 2 && MF_COMPARE_LESS == 1 && MF_PRIM_LINES == 3 &&
               MF_PRIM_POINTS == 5 && MF_GS_PRIM_POINTS == 0 && MF_GS_PRIM_TRIANGLES == 2,
               "command-list inputs");
ENTRY(load_instance_id);
ENTRY(imm_ivec2);

const uint32_t pectin_cl_pos = VERT_ATTRIB_GENERIC0, pectin_cl_uv = VERT_ATTRIB_GENERIC1,
               pectin_cl_position = VARYING_SLOT_POS, pectin_cl_varying = VARYING_SLOT_VAR0,
               pectin_cl_layer = VARYING_SLOT_LAYER, pectin_cl_size = VARYING_SLOT_PSIZ,
               pectin_cl_color = FRAG_RESULT_DATA0;
const uint32_t pectin_cl_flat = INTERP_MODE_FLAT, pectin_cl_smooth = INTERP_MODE_SMOOTH,
               pectin_cl_default = INTERP_MODE_NONE;

ENTRY(builder_at);
ENTRY(after_impl);

bool pectin_cl_source(nir_tex_instr *tex, bool fetch, bool lod, nir_def *source)
{
    tex->op = fetch ? nir_texop_txf : nir_texop_txl;
    tex->src[0] = nir_tex_src_for_ssa(lod ? nir_tex_src_lod : nir_tex_src_coord, source);
    return tex->op == nir_texop_txf;
}

const nir_src *pectin_cl_lod(const nir_tex_instr *tex, uint32_t shape[2])
{
    int i = nir_tex_instr_src_index(tex, nir_tex_src_lod);
    if (i < 0)
        return NULL;
    const nir_src *src = &tex->src[i].src;
    shape[0] = src->ssa->num_components;
    shape[1] = src->ssa->bit_size;
    return src;
}

bool pectin_cl_constant(const nir_src *src, uint32_t *value)
{
    if (!nir_src_is_const(*src))
        return false;
    *value = nir_src_as_uint(*src);
    return true;
}

#elif defined(PECTIN_PREPARED_TEST)
ENTRY(fmul_imm);
ENTRY(fadd_imm);

ENTRY(validate_shader);
#elif defined(PECTIN_BYTE_DOT_TEST)
#include "pectin_packed_dot.h"

ENTRY(load_subgroup_invocation);
ENTRY(ishr_imm);
ENTRY(ushr_imm);
ENTRY(imul);
ENTRY(umul24);
ENTRY(udot_4x8_uadd);
ENTRY(sdot_4x8_iadd);
ENTRY(sudot_4x8_iadd);

const uint32_t pectin_dot_unsigned = nir_op_udot_4x8_uadd;
const uint32_t pectin_dot_signed = nir_op_sdot_4x8_iadd;
const uint32_t pectin_dot_mixed = nir_op_sudot_4x8_iadd;

__typeof__(&pectin_fold_byte_dot) const pectin_dot_fold_alu = pectin_fold_byte_dot;

#elif defined(PECTIN_GPU_TEST)
ENTRY(imm_vec2);
ENTRY(component_mask);
ENTRY(load_global_invocation_id);
ENTRY(load_local_invocation_id);
ENTRY(build_deref_var);
ENTRY(build_deref_array);
ENTRY(load_deref);
ENTRY(store_deref);
ENTRY(fmul);
ENTRY(isub);

_Static_assert(sizeof(nir_def) == 24 && _Alignof(nir_def) == 8 &&
               offsetof(nir_def, num_components) == 20 && sizeof(((nir_def *)0)->num_components) == 1 &&
               sizeof(nir_component_mask_t) == 2, "SSA vector width and mask");

_Static_assert(RECORD(load_ubo, 24) && FIELD(load_ubo, access, 4) && FIELD(load_ubo, align_mul, 8) &&
               FIELD(load_ubo, align_offset, 12) && FIELD(load_ubo, range_base, 16) &&
               FIELD(load_ubo, range, 20), "UBO load indices");
_Static_assert(sizeof(mesa_scope) == 4 && sizeof(nir_memory_semantics) == 4 &&
               SCOPE_WORKGROUP == 4 && NIR_MEMORY_ACQ_REL == 3 &&
               RECORD(barrier, 20) && FIELD(barrier, execution_scope, 4) &&
               FIELD(barrier, memory_scope, 8) && FIELD(barrier, memory_semantics, 12) &&
               FIELD(barrier, memory_modes, 16), "workgroup barrier indices");
BUILD(load_ubo);
BUILD(barrier);
#endif
#endif
