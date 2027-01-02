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
#elif defined(PECTIN_COMMAND_LIST_TEST)
#include "mfv3d.h"
#include "broadcom/common/v3d_device_info.h"
#include "broadcom/common/v3d_tiling.h"
#include "pipe/p_state.h"
#include "compiler/nir/nir_builder.h"
#include "texel_fetch.h"

/* The shader builders and instruction layouts are private to Mesa. */
_Static_assert(sizeof(nir_builder) == 40 && _Alignof(nir_builder) == 8, "NIR builder");
_Static_assert(sizeof(struct mf_cl_stats) == 152 && offsetof(struct mf_cl_stats, called) == 32 &&
               offsetof(struct mf_cl_stats, samplers) == 44 &&
               offsetof(struct mf_cl_stats, sampler_max_aniso) == 60 &&
               offsetof(struct mf_cl_stats, load_addr) == 84, "command decoder statistics");
_Static_assert(MF_LOAD_CLEAR == 2 && MF_COMPARE_LESS == 1 && MF_PRIM_LINES == 3 &&
               MF_PRIM_POINTS == 5 && MF_GS_PRIM_POINTS == 0 && MF_GS_PRIM_TRIANGLES == 2,
               "command-list inputs");
#define CL_ENTRY(name) __typeof__(&nir_##name) const pectin_cl_##name = nir_##name
CL_ENTRY(load_var);
CL_ENTRY(store_var);
CL_ENTRY(load_instance_id);
CL_ENTRY(load_local_invocation_index);
CL_ENTRY(imm_float);
CL_ENTRY(imm_int);
CL_ENTRY(imm_ivec2);
CL_ENTRY(channel);
CL_ENTRY(vec4);

const uint32_t pectin_cl_vertex = MESA_SHADER_VERTEX, pectin_cl_fragment = MESA_SHADER_FRAGMENT,
               pectin_cl_compute = MESA_SHADER_COMPUTE;
const uint32_t pectin_cl_pos = VERT_ATTRIB_GENERIC0, pectin_cl_uv = VERT_ATTRIB_GENERIC1,
               pectin_cl_position = VARYING_SLOT_POS, pectin_cl_varying = VARYING_SLOT_VAR0,
               pectin_cl_layer = VARYING_SLOT_LAYER, pectin_cl_size = VARYING_SLOT_PSIZ,
               pectin_cl_color = FRAG_RESULT_DATA0;
const uint32_t pectin_cl_flat = INTERP_MODE_FLAT, pectin_cl_smooth = INTERP_MODE_SMOOTH,
               pectin_cl_default = INTERP_MODE_NONE;

nir_shader *pectin_cl_builder(nir_builder *b, struct mf_device *dev, uint32_t stage, const char *name)
{
    *b = nir_builder_init_simple_shader(stage, mf_nir_options(dev), "%s", name);
    return b->shader;
}

void pectin_cl_append(nir_builder *b, nir_shader *shader)
{
    *b = nir_builder_at(nir_after_impl(nir_shader_get_entrypoint(shader)));
}

nir_variable *pectin_cl_variable(nir_shader *s, const char *name, bool input, uint32_t width,
                                 uint32_t slot, uint32_t interpolation)
{
    const struct glsl_type *type = width == 0 ? glsl_uint_type() :
                                   width == 1 ? glsl_float_type() : glsl_vec_type(width);
    nir_variable *v = nir_variable_create(s, input ? nir_var_shader_in : nir_var_shader_out, type, name);
    v->data.location = slot;
    v->data.interpolation = interpolation;
    return v;
}

nir_def *pectin_cl_sample(nir_builder *b, nir_def *uv)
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

bool pectin_cl_base(nir_tex_instr *tex, bool fetch, bool lod, nir_def *source)
{
    tex->op = fetch ? nir_texop_txf : nir_texop_txl;
    tex->src[0] = nir_tex_src_for_ssa(lod ? nir_tex_src_lod : nir_tex_src_coord, source);
    return fetches_base_level(tex);
}

float pectin_cl_granularity(const struct v3d_device_info *info) { return info->clipper_xy_granularity; }

void pectin_cl_tile(const struct mf_surface *dst, const struct mf_surface *src)
{
    struct pipe_box box = {.width = src->width, .height = src->height, .depth = 1};
    v3d_store_tiled_image(dst->bo->map, dst->stride, src->bo->map, src->stride,
                          dst->tiling == MF_TILING_UIF_XOR ? V3D_TILING_UIF_XOR : V3D_TILING_UIF_NO_XOR,
                          4, dst->padded_height_ub * 8, &box);
}
#elif defined(PECTIN_PREPARED_TEST)
#include "mfv3d.h"
#include "compiler/nir/nir_builder.h"

_Static_assert(sizeof(nir_builder) == 40 && _Alignof(nir_builder) == 8, "NIR builder");
#define PREPARED_ENTRY(name) __typeof__(&nir_##name) const pectin_prepared_##name = nir_##name
PREPARED_ENTRY(load_var);
PREPARED_ENTRY(store_var);
PREPARED_ENTRY(fmul_imm);
PREPARED_ENTRY(fadd_imm);
PREPARED_ENTRY(fadd);

nir_shader *pectin_prepared_builder(nir_builder *b, struct mf_device *dev, bool kernel)
{
    *b = nir_builder_init_simple_shader(kernel ? MESA_SHADER_COMPUTE : MESA_SHADER_FRAGMENT,
                                       mf_nir_options(dev), "%s", kernel ? "kernel" : "scaled");
    return b->shader;
}

nir_variable *pectin_prepared_variable(nir_shader *shader, bool input)
{
    nir_variable *var = nir_variable_create(shader, input ? nir_var_shader_in : nir_var_shader_out,
                                            glsl_vec4_type(), input ? "uv" : "color");
    var->data.location = input ? VARYING_SLOT_VAR0 : FRAG_RESULT_DATA0;
    return var;
}

void pectin_prepared_validate(nir_shader *shader) { nir_validate_shader(shader, "prepared"); }
#elif defined(PECTIN_BYTE_DOT_TEST)
#include "compiler/glsl_types.h"
#include "nir_options.h"
#include "broadcom/qpu/qpu_instr.h"
#include "pectin_packed_dot.h"

/* Keep the exact generated NIR builders and QPU enums in this fixture.
 * The variable-length instruction data stays in Mesa's allocation. */
_Static_assert(sizeof(nir_builder) == 40 && _Alignof(nir_builder) == 8, "NIR builder");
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

nir_shader *pectin_dot_builder(nir_builder *b, const char *name, unsigned width)
{
    *b = nir_builder_init_simple_shader(MESA_SHADER_COMPUTE, &pectin_v3d71_options, "%s", name);
    if (width) {
        b->shader->info.workgroup_size[0] = width;
        b->shader->info.workgroup_size[1] = b->shader->info.workgroup_size[2] = 1;
    }
    return b->shader;
}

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
#else
/* Keep the pinned Mesa probe, fragment key layout and native job sizing helpers. */
#include "mfv3d.h"
#include "common/v3d_device_info.c"
#include "tests/graphics/shader_formats.h"
#include "mesa_shader.h"
#include <stddef.h>
#include <time.h>

_Static_assert(sizeof(struct v3d_fs_key) == 296 && _Alignof(struct v3d_fs_key) == 4, "FS key");
_Static_assert(sizeof(struct mf_fs_ms) == 55, "sample state");
_Static_assert(sizeof(struct mf_shader) == 32 && sizeof(struct mf_render_pipeline) == 256, "render ABI");
_Static_assert(sizeof(struct mf_compute_pipeline) == 64 && sizeof(struct mf_fs_inputs) == 72, "compute and input ABI");

/* The independent fragment key comparison writes these offsets directly. */
#define KEY_FIELD(field, offset) _Static_assert(offsetof(struct v3d_fs_key, field) == (offset), #field)
KEY_FIELD(base.sampler_is_32b, 0);
KEY_FIELD(base.is_last_geometry_stage, 4);
KEY_FIELD(is_points, 12);
KEY_FIELD(msaa, 16);
KEY_FIELD(sample_alpha_to_coverage, 17);
KEY_FIELD(sample_alpha_to_one, 18);
KEY_FIELD(software_blend, 20);
KEY_FIELD(cbufs, 22);
KEY_FIELD(swap_color_rb, 23);
KEY_FIELD(f32_color_rb, 24);
KEY_FIELD(norm_16, 25);
KEY_FIELD(snorm, 26);
KEY_FIELD(ucp_enables, 27);
KEY_FIELD(color_fmt[0].format, 28);
KEY_FIELD(color_fmt[0].swizzle, 32);
KEY_FIELD(blend[0].rgb_func, 92);
KEY_FIELD(blend[0].rgb_src_factor, 96);
KEY_FIELD(blend[0].rgb_dst_factor, 100);
KEY_FIELD(blend[0].alpha_func, 104);
KEY_FIELD(blend[0].alpha_src_factor, 108);
KEY_FIELD(blend[0].alpha_dst_factor, 112);
KEY_FIELD(logicop_func, 284);
#undef KEY_FIELD

_Static_assert(MF_FORMAT_ASTC_12X12_SRGB == 96 && MF_FORMAT_RGB10A2_UINT == 42 && MF_FORMAT_RGB9E5 == 58,
               "fragment format range");
/* The render fixture compares Metal and V3D draw records in Rust. Check
 * its numeric mappings against the native headers used for this key. */
_Static_assert(PIPE_BLENDFACTOR_ZERO == 17 && PIPE_BLENDFACTOR_ONE == 1 && PIPE_BLENDFACTOR_SRC_COLOR == 2 &&
               PIPE_BLENDFACTOR_INV_SRC_COLOR == 18 && PIPE_BLENDFACTOR_SRC_ALPHA == 3 &&
               PIPE_BLENDFACTOR_INV_SRC_ALPHA == 19 && PIPE_BLENDFACTOR_DST_COLOR == 5 &&
               PIPE_BLENDFACTOR_INV_DST_COLOR == 21 && PIPE_BLENDFACTOR_DST_ALPHA == 4 &&
               PIPE_BLENDFACTOR_INV_DST_ALPHA == 20 && PIPE_BLENDFACTOR_SRC_ALPHA_SATURATE == 6 &&
               PIPE_BLENDFACTOR_CONST_COLOR == 7 && PIPE_BLENDFACTOR_INV_CONST_COLOR == 23 &&
               PIPE_BLENDFACTOR_CONST_ALPHA == 8 && PIPE_BLENDFACTOR_INV_CONST_ALPHA == 24 &&
               PIPE_BLENDFACTOR_SRC1_COLOR == 9 && PIPE_BLENDFACTOR_INV_SRC1_COLOR == 25 &&
               PIPE_BLENDFACTOR_SRC1_ALPHA == 10 && PIPE_BLENDFACTOR_INV_SRC1_ALPHA == 26,
               "pipe blend factors");
_Static_assert(PIPE_BLEND_ADD == 0 && PIPE_BLEND_SUBTRACT == 1 && PIPE_BLEND_REVERSE_SUBTRACT == 2 &&
               PIPE_BLEND_MIN == 3 && PIPE_BLEND_MAX == 4, "pipe blend operations");
_Static_assert(MF_ATTR_FLOAT == 0 && MF_ATTR_HALF == 1 && MF_ATTR_UBYTE_NORM == 2 && MF_ATTR_BYTE_NORM == 3 &&
               MF_ATTR_USHORT_NORM == 4 && MF_ATTR_SHORT_NORM == 5 && MF_ATTR_UINT == 6 && MF_ATTR_INT == 7 &&
               MF_ATTR_USHORT == 8 && MF_ATTR_UBYTE == 9 && MF_ATTR_UBYTE_SCALED == 10 && MF_ATTR_BYTE == 11 &&
               MF_ATTR_BYTE_SCALED == 12 && MF_ATTR_USHORT_SCALED == 13 && MF_ATTR_SHORT == 14 &&
               MF_ATTR_SHORT_SCALED == 15 && MF_ATTR_UINT_SCALED == 16 && MF_ATTR_INT_SCALED == 17 &&
               MF_ATTR_UINT2101010_NORM == 18 && MF_ATTR_INT2101010_NORM == 19, "vertex attributes");
_Static_assert(MF_PRIM_TRIANGLES == 0 && MF_PRIM_TRIANGLE_STRIP == 1 && MF_PRIM_LINES == 3 &&
               MF_PRIM_LINE_STRIP == 4 && MF_PRIM_POINTS == 5, "draw primitives");
_Static_assert(MF_GS_PRIM_POINTS == 0 && MF_GS_PRIM_LINES == 1 && MF_GS_PRIM_TRIANGLES == 2 &&
               MF_GS_PRIM_TRIANGLE_STRIP == 3, "geometry primitives");
_Static_assert(MF_STENCIL_KEEP == 1 && MF_STENCIL_ZERO == 0 && MF_CULL_FRONT == 1 && MF_CULL_BACK == 2 &&
               MF_CULL_NONE == 0 && MF_INDEX_U32 == 1 && MF_INDEX_U16 == 0, "raster state");

_Static_assert(sizeof(struct mf_draw) == 1360 && _Alignof(struct mf_draw) == 8, "render draw");
#define DRAW_FIELD(field, offset) _Static_assert(offsetof(struct mf_draw, field) == (offset), #field)
DRAW_FIELD(vp_x, 964);
DRAW_FIELD(vp_y, 968);
DRAW_FIELD(vp_w, 972);
DRAW_FIELD(vp_h, 976);
DRAW_FIELD(has_scissor, 980);
DRAW_FIELD(sc_x0, 984);
DRAW_FIELD(sc_y0, 988);
DRAW_FIELD(sc_x1, 992);
DRAW_FIELD(sc_y1, 996);
DRAW_FIELD(depth_enable, 1008);
DRAW_FIELD(depth_write, 1009);
DRAW_FIELD(depth_func, 1010);
DRAW_FIELD(depth_clamp, 1011);
DRAW_FIELD(depth_bias_enable, 1012);
DRAW_FIELD(depth_bias_factor, 1016);
DRAW_FIELD(depth_bias_units, 1020);
DRAW_FIELD(depth_bias_limit, 1024);
DRAW_FIELD(depth_bounds_enable, 1028);
DRAW_FIELD(depth_bounds_min, 1032);
DRAW_FIELD(depth_bounds_max, 1036);
DRAW_FIELD(vp_zmin, 1040);
DRAW_FIELD(vp_zmax, 1044);
DRAW_FIELD(stencil_enable, 1048);
DRAW_FIELD(stencil_two_sided, 1049);
DRAW_FIELD(stencil_front, 1050);
DRAW_FIELD(stencil_back, 1057);
DRAW_FIELD(cull_mode, 1064);
DRAW_FIELD(front_ccw, 1065);
DRAW_FIELD(wireframe, 1076);
DRAW_FIELD(wirepoints, 1077);
DRAW_FIELD(index_type, 1104);
DRAW_FIELD(provoking_first, 1106);
#undef DRAW_FIELD

_Static_assert(PIPE_LOGICOP_CLEAR == 0 && PIPE_LOGICOP_NOR == 1 && PIPE_LOGICOP_AND_INVERTED == 2 &&
               PIPE_LOGICOP_COPY_INVERTED == 3 && PIPE_LOGICOP_AND_REVERSE == 4 && PIPE_LOGICOP_INVERT == 5 &&
               PIPE_LOGICOP_XOR == 6 && PIPE_LOGICOP_NAND == 7 && PIPE_LOGICOP_AND == 8 && PIPE_LOGICOP_EQUIV == 9 &&
               PIPE_LOGICOP_NOOP == 10 && PIPE_LOGICOP_OR_INVERTED == 11 && PIPE_LOGICOP_COPY == 12 &&
               PIPE_LOGICOP_OR_REVERSE == 13 && PIPE_LOGICOP_OR == 14 && PIPE_LOGICOP_SET == 15,
               "pipe logic operations");

_Static_assert(ENOTTY == 25, "unsupported device request");
#ifdef __APPLE__
_Static_assert(CLOCK_UPTIME_RAW == 8, "Darwin uptime clock");
#else
_Static_assert(CLOCK_MONOTONIC == 1 && sizeof(struct timespec) == 16, "Linux monotonic clock");
#endif

#define ARRAY_SIZE(values) (sizeof(values) / sizeof((values)[0]))
#define MIN2(a, b) ((a) < (b) ? (a) : (b))
#include "common/job_sizing.h"
#endif
