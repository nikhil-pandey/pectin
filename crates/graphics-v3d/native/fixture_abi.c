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

nir_variable *pectin_fixture_variable(nir_shader *s, const char *name, bool input, uint32_t width,
                                 uint32_t slot, uint32_t interpolation)
{
    const struct glsl_type *type = width == 0 ? glsl_uint_type() :
                                   width == 1 ? glsl_float_type() : glsl_vec_type(width);
    nir_variable *v = nir_variable_create(s, input ? nir_var_shader_in : nir_var_shader_out, type, name);
    v->data.location = slot;
    if (interpolation != UINT32_MAX)
        v->data.interpolation = interpolation;
    return v;
}
#endif

#if defined(PECTIN_COMMAND_LIST_TEST) || defined(PECTIN_PREPARED_TEST)
ENTRY(load_var);
ENTRY(store_var);
#endif

#if defined(PECTIN_GPU_TEST) || defined(PECTIN_COMMAND_LIST_TEST)
nir_def *pectin_fixture_sample(nir_builder *b, nir_def *uv)
{
    nir_tex_instr *tex = nir_tex_instr_create(b->shader, 1);
    tex->sampler_dim = GLSL_SAMPLER_DIM_2D;
    tex->op = nir_texop_tex;
    tex->dest_type = nir_type_float32;
    tex->coord_components = 2;
    tex->texture_index = tex->sampler_index = 0;
    tex->src[0] = nir_tex_src_for_ssa(nir_tex_src_coord, uv);
    nir_def_init(&tex->instr, &tex->def, 4, 32);
    nir_builder_instr_insert(b, &tex->instr);
    return &tex->def;
}
#endif

#if defined(PECTIN_GPU_TEST) || defined(PECTIN_BYTE_DOT_TEST)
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
#define CL_ENTRY(name) __typeof__(&nir_##name) const pectin_cl_##name = nir_##name
CL_ENTRY(load_instance_id);
CL_ENTRY(load_local_invocation_index);
CL_ENTRY(imm_float);
CL_ENTRY(imm_int);
CL_ENTRY(imm_ivec2);
CL_ENTRY(channel);
CL_ENTRY(vec4);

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
#define PREPARED_ENTRY(name) __typeof__(&nir_##name) const pectin_prepared_##name = nir_##name
PREPARED_ENTRY(fmul_imm);
PREPARED_ENTRY(fadd_imm);
PREPARED_ENTRY(fadd);

void pectin_prepared_validate(nir_shader *shader) { nir_validate_shader(shader, "prepared"); }
#elif defined(PECTIN_BYTE_DOT_TEST)
#include "broadcom/qpu/qpu_instr.h"
#include "pectin_packed_dot.h"

#define DOT_ENTRY(name) __typeof__(&nir_##name) const pectin_dot_##name = nir_##name
DOT_ENTRY(load_local_invocation_index);
DOT_ENTRY(load_subgroup_invocation);
DOT_ENTRY(imm_int);
DOT_ENTRY(iadd_imm);
DOT_ENTRY(ishl_imm);
DOT_ENTRY(ishr_imm);
DOT_ENTRY(ushr_imm);
DOT_ENTRY(iand_imm);
DOT_ENTRY(imul);
DOT_ENTRY(umul24);
DOT_ENTRY(iadd);
DOT_ENTRY(channel);
DOT_ENTRY(udot_4x8_uadd);
DOT_ENTRY(sdot_4x8_iadd);
DOT_ENTRY(sudot_4x8_iadd);
DOT_ENTRY(vec4);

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

nir_def *pectin_gpu_read(nir_builder *b, nir_variable *var) { return nir_load_var(b, var); }

void
pectin_gpu_write(nir_builder *b, nir_variable *var, nir_def *value)
{
   nir_store_var(b, var, value, nir_component_mask(value->num_components));
}

nir_def *pectin_gpu_vec2(nir_builder *b, float x, float y) { return nir_imm_vec2(b, x, y); }
nir_def *pectin_gpu_float(nir_builder *b, float x) { return nir_imm_float(b, x); }
nir_def *pectin_gpu_channel(nir_builder *b, nir_def *v, uint32_t i)
{
   return i < v->num_components ? nir_channel(b, v, i) : NULL;
}
nir_def *pectin_gpu_rgba(nir_builder *b, nir_def *r, nir_def *g, nir_def *blue, nir_def *a)
{
   return nir_vec4(b, r, g, blue, a);
}
nir_def *pectin_gpu_color(nir_builder *b, float r, float g, float blue, float a)
{
   return nir_imm_vec4(b, r, g, blue, a);
}

nir_def *pectin_gpu_gid(nir_builder *b) { return nir_channel(b, nir_load_global_invocation_id(b, 32), 0); }
nir_def *pectin_gpu_lid(nir_builder *b) { return nir_channel(b, nir_load_local_invocation_id(b), 0); }
nir_def *pectin_gpu_byte_offset(nir_builder *b, nir_def *index) { return nir_ishl_imm(b, index, 2); }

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

nir_variable *
pectin_gpu_shared(nir_builder *b, uint32_t size)
{
   return nir_variable_create(b->shader, nir_var_mem_shared, glsl_array_type(glsl_uint_type(), size, 4), "tile");
}

nir_deref_instr *pectin_gpu_base(nir_builder *b, nir_variable *var) { return nir_build_deref_var(b, var); }
nir_def *pectin_gpu_fmul(nir_builder *b, nir_def *x, nir_def *y) { return nir_fmul(b, x, y); }
nir_def *pectin_gpu_fadd(nir_builder *b, nir_def *x, nir_def *y) { return nir_fadd(b, x, y); }
nir_def *pectin_gpu_iadd(nir_builder *b, nir_def *x, nir_def *y) { return nir_iadd(b, x, y); }
nir_def *pectin_gpu_increment(nir_builder *b, nir_def *x) { return nir_iadd_imm(b, x, 1); }
nir_def *pectin_gpu_mask(nir_builder *b, nir_def *x, uint32_t mask) { return nir_iand_imm(b, x, mask); }
nir_def *pectin_gpu_subtract(nir_builder *b, uint32_t x, nir_def *y) { return nir_isub(b, nir_imm_int(b, x), y); }

void
pectin_gpu_store_shared(nir_builder *b, nir_deref_instr *base, nir_def *i, nir_def *v)
{
   nir_store_deref(b, nir_build_deref_array(b, base, i), v, 1);
}

nir_def *
pectin_gpu_load_shared(nir_builder *b, nir_deref_instr *base, nir_def *i)
{
   return nir_load_deref(b, nir_build_deref_array(b, base, i));
}

void
pectin_gpu_barrier(nir_builder *b)
{
   nir_barrier(b, .execution_scope = SCOPE_WORKGROUP, .memory_scope = SCOPE_WORKGROUP,
               .memory_semantics = NIR_MEMORY_ACQ_REL, .memory_modes = nir_var_mem_shared);
}
#endif
#endif
