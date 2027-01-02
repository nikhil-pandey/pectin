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

#if defined(PECTIN_GPU_TEST) || defined(PECTIN_PREPARED_TEST) || defined(PECTIN_COMMAND_LIST_TEST)
_Static_assert(VERT_ATTRIB_GENERIC0 == 15 && VERT_ATTRIB_GENERIC1 == 16 &&
               VARYING_SLOT_POS == 0 && VARYING_SLOT_VAR0 == 32 && FRAG_RESULT_DATA0 == 4 &&
               INTERP_MODE_NONE == 0 && INTERP_MODE_SMOOTH == 1, "shader variable locations");

_Static_assert(sizeof(nir_variable_mode) == 4 && nir_var_shader_in == (1 << 2) &&
               nir_var_shader_out == (1 << 3) && nir_var_mem_shared == (1 << 24), "variable modes");

void pectin_fixture_location(nir_variable *v, uint32_t slot, uint32_t interpolation)
{
    v->data.location = slot;
    if (interpolation != UINT32_MAX)
        v->data.interpolation = interpolation;
}
#endif

#if defined(PECTIN_COMMAND_LIST_TEST) || defined(PECTIN_PREPARED_TEST)
ENTRY(store_var);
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

void
pectin_fixture_workgroup(nir_builder *b, const uint32_t size[3])
{
   b->shader->info.workgroup_size[0] = size[0];
   b->shader->info.workgroup_size[1] = size[1];
   b->shader->info.workgroup_size[2] = size[2];
}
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

void pectin_cl_append(nir_builder *b, nir_shader *shader)
{
    *b = nir_builder_at(nir_after_impl(nir_shader_get_entrypoint(shader)));
}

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

void pectin_prepared_validate(nir_shader *shader) { nir_validate_shader(shader, "prepared"); }
#elif defined(PECTIN_BYTE_DOT_TEST)
#include "broadcom/qpu/qpu_instr.h"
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
const uint32_t pectin_dot_uu = V3D_QPU_A_SETNNMODE_UU;
const uint32_t pectin_dot_ss = V3D_QPU_A_SETNNMODE_SS;
const uint32_t pectin_dot_su = V3D_QPU_A_SETNNMODE_SU;
const uint32_t pectin_dot_v8 = V3D_QPU_M_V8DOT;

bool pectin_dot_fold(nir_shader *s)
{
    return nir_shader_alu_pass(s, pectin_fold_byte_dot, nir_metadata_control_flow, NULL);
}

bool pectin_dot_sources(nir_def *use, uint32_t opcode, nir_def **left, nir_def **right)
{
    nir_scalar first = nir_scalar_chase_alu_src((nir_scalar){use, 0}, 0);
    if (!pectin_alu(first, (nir_op)opcode)) return false;
    *left = nir_scalar_chase_alu_src(first, 0).def;
    *right = nir_scalar_chase_alu_src(first, 1).def;
    return true;
}

nir_def *pectin_dot_load(nir_builder *b, nir_def *slot, nir_def *offset)
{
    return nir_load_ssbo(b, 2, 32, slot, offset, .align_mul = 8);
}

void pectin_dot_store(nir_builder *b, nir_def *value, nir_def *slot, nir_def *offset)
{
    nir_store_ssbo(b, value, slot, offset, .write_mask = 15, .align_mul = 16);
}

bool pectin_dot_unpack(const struct v3d_device_info *dev, uint64_t word, uint32_t *add, uint32_t *mul)
{
    struct v3d_qpu_instr op;
    if (!v3d_qpu_instr_unpack(dev, word, &op)) return false;
    if (op.type == V3D_QPU_INSTR_TYPE_ALU) {
        *add = op.alu.add.op;
        *mul = op.alu.mul.op;
    }
    return true;
}
#elif defined(PECTIN_GPU_TEST)
#include "util/blob.h"
_Static_assert(sizeof(struct blob_reader) == 32 && _Alignof(struct blob_reader) == 8, "NIR reader");

ENTRY(imm_vec2);
ENTRY(imm_vec4);
ENTRY(load_global_invocation_id);
ENTRY(load_local_invocation_id);
ENTRY(build_deref_var);
ENTRY(build_deref_array);
ENTRY(load_deref);
ENTRY(store_deref);
ENTRY(fmul);
ENTRY(isub);

unsigned pectin_gpu_channels(const nir_def *v) { return v->num_components; }

void
pectin_gpu_write(nir_builder *b, nir_variable *var, nir_def *value)
{
   nir_store_var(b, var, value, nir_component_mask(value->num_components));
}

nir_def *
pectin_gpu_load(nir_builder *b, uint32_t slot, nir_def *offset)
{
   return nir_load_ssbo(b, 1, 32, nir_imm_int(b, slot), offset, .align_mul = 4);
}

nir_def *
pectin_gpu_uniform(nir_builder *b, uint32_t slot)
{
   return nir_load_ubo(b, 1, 32, nir_imm_int(b, slot), nir_imm_int(b, 0), .align_mul = 4, .range = 16);
}

void
pectin_gpu_store(nir_builder *b, uint32_t slot, nir_def *offset, nir_def *value)
{
   nir_store_ssbo(b, value, nir_imm_int(b, slot), offset, .write_mask = 1, .align_mul = 4);
}

void
pectin_gpu_barrier(nir_builder *b)
{
   nir_barrier(b, .execution_scope = SCOPE_WORKGROUP, .memory_scope = SCOPE_WORKGROUP,
               .memory_semantics = NIR_MEMORY_ACQ_REL, .memory_modes = nir_var_mem_shared);
}
#endif
#endif
