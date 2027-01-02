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
