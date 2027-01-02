/* Native Mesa, pthread and Metal compiler adapters for the Rust renderer.
 * Adapted from graphics/compiler/mfcs.c at 9dd5442. The inclusion fixtures at
 * 0666e381 used a second copy. Keep their access to private records and hooks
 * under PECTIN_COMPILER_COMPARISON, sharing the actual locks and device. */
#include "mfcs.h"
#include "mfcs_dispatch.h"
#include "mfcs_pass.h"
#include "mfcs_render.h"
#include "tile_pass.h"

#include <pthread.h>
#include <pthread/qos.h>
#if defined(PECTIN_CONFIG_TEST) || (defined(PECTIN_COMPILER_COMPARISON) && defined(__APPLE__))
#include <mach/mach.h>
#endif
#include <fcntl.h>
#include <sys/resource.h>
#include <sys/stat.h>
#include <unistd.h>
#include <stdarg.h>
#include <time.h>
#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#include "air2nir.h"
#include "mfv3d.h"
#include "mfv3d_iokit.h"

#if defined(PECTIN_PIPELINE_TEST) && defined(PECTIN_COMPILER_COMPARISON)
#include "broadcom/compiler/v3d_compiler.h"
#endif
#include "compiler/nir/nir.h"
#include "compiler/nir/nir_serialize.h"
#include "compiler/nir/nir_builder.h"
#include "compiler/nir/nir_builtin_builder.h"
#include "compiler/nir/nir_control_flow.h"
#include "compiler/nir/nir_format_convert.h"
#include "util/blend.h"

#define MFCS_PARAM_UBO 31          /* NIR UBO index of mfcs' parameter block */
#define MFCS_TEX_SSBO_BASE 32      /* NIR SSBO index of texture slot 0's memory */
#define PARAM_GRID 0               /* uvec3 threads per grid, = MF_AIR_GRID_PARAM_OFF */
#define PARAM_TEX 16               /* per texture slot: width, height, pitch, max_level */
#define PARAM_BYTES (PARAM_TEX + 16 * MFCS_MAX_TEXTURES)
#define CS_PARAM_IB PARAM_BYTES    /* uvec2(imageblock_w, imageblock_h), = MF_AIR_IB_PARAM_OFF */
#define CS_PARAM_TEX_MIP (CS_PARAM_IB + 16) /* per slot t, level l: w, h, pitch, rel_off */
#define CS_PARAM_TEX_LAYERS (CS_PARAM_TEX_MIP + 16 * MFCS_MAX_TEXTURES * MFCS_MAX_LEVELS) /* per slot: images */
#define CS_PARAM_TG (CS_PARAM_TEX_LAYERS + 16 * MFCS_MAX_TEXTURES) /* per [[threadgroup(n)]]: offset */
#define CS_PARAM_BYTES (CS_PARAM_TG + 4 * MFCS_MAX_TG_BUFFERS + 4)
/* render stages: images per level in the 4th word of the PARAM_TEX slot (level 0 only) */
#define CS_ZERO_BYTES (4u << 10)    /* zeroes for declared buffers that are not bound */
#define SCRATCH_SIZE (64u << 10)   /* parameter block + setBytes data, per dispatch */
#define V3D_MAX_WG 256u
#define MFCS_MAX_COARSEN_WG 1024u

_Static_assert(CS_PARAM_TG == MF_AIR_TG_PARAM_OFF && MFCS_MAX_TG_BUFFERS == MF_AIR_MAX_TG_BUFFERS,
               "threadgroup buffer offsets: air2nir and mfcs disagree");
_Static_assert(MFCS_PARAM_UBO == MF_AIR_IB_PARAM_UBO && CS_PARAM_IB == MF_AIR_IB_PARAM_OFF,
               "imageblock param UBO layout must match air2nir.h");
_Static_assert(PARAM_GRID == MF_AIR_GRID_PARAM_OFF, "threads per grid: air2nir and mfcs disagree");

/* ---- state -------------------------------------------------------------- */

static pthread_mutex_t g_lock = PTHREAD_MUTEX_INITIALIZER;
/* AIR -> NIR translation (LLVM) of pipeline creation, kept out of g_lock so
 * running passes are not held up by it */
pthread_mutex_t pectin_render_frontend = PTHREAD_MUTEX_INITIALIZER;
static struct mf_iokit g_kio;
/* Read errors and timings from the active IOKit backend, which may be supplied by the caller. */
static struct mf_iokit *g_kio_used;
static const struct pectin_pending_ops rp_pending_ops;
static struct mf_device g_dev;
static const struct pectin_render_queue rp_queue = { .device = &g_dev, .client = &g_kio_used };
static bool g_inited, g_ok;
static struct mf_bo *g_scratch;
static FILE *g_log;

static void
logf_(const char *fmt, ...)
{
   if (!g_log)
      return;
   va_list ap;
   va_start(ap, fmt);
   vfprintf(g_log, fmt, ap);
   va_end(ap);
   fputc('\n', g_log);
   fflush(g_log);
}

const struct pectin_cs_state pectin_cs_state = {
   .lock = &g_lock, .device = &g_dev, .scratch = &g_scratch, .initialized = &g_inited, .ready = &g_ok,
   .stream = &g_log, .client = &g_kio_used, .iokit = &g_kio, .pending = &rp_pending_ops, .log = logf_,
};

/* ---- pipelines and variants ------------------------------------------------ */

#define SMP_LOD_ONE 256u
#define SMP_LOD_TOP 0xfffu
_Static_assert(sizeof(struct mfcs_arg_resource) == 8 && _Alignof(struct mfcs_arg_resource) == 4 &&
               offsetof(struct mfcs_arg_resource, offset) == 0 && offsetof(struct mfcs_arg_resource, buffer) == 4 &&
               offsetof(struct mfcs_arg_resource, slot) == 5 && offsetof(struct mfcs_arg_resource, sampler) == 6,
               "argument buffer resource");

_Static_assert(nir_instr_type_alu == 0 && nir_instr_type_deref == 1 && nir_instr_type_intrinsic == 4 &&
               nir_instr_type_load_const == 5 && nir_instr_type_jump == 6 && nir_instr_type_undef == 7 &&
               nir_instr_type_phi == 8, "Mesa workgroup instruction types");
_Static_assert(nir_cf_node_if == 1 && nir_cf_node_loop == 2 && nir_jump_return == 0 &&
               SCOPE_NONE == 0 && GLSL_SAMPLER_DIM_SUBPASS == 9, "Mesa workgroup control flow");
_Static_assert(offsetof(nir_variable, type) == 16 && offsetof(nir_deref_instr, instr) == 0 &&
               offsetof(nir_deref_instr, deref_type) == 56 && sizeof(nir_deref_type) == 4 &&
               nir_deref_type_var == 0 && offsetof(nir_deref_instr, var) == 72, "workgroup local variable");
_Static_assert(sizeof(enum glsl_base_type) == 4 && GLSL_TYPE_BOOL == 14 && GLSL_TYPE_UINT == 0 &&
               GLSL_TYPE_UINT8 == 8 && GLSL_TYPE_UINT16 == 10 && GLSL_TYPE_UINT64 == 12,
               "workgroup variable base types");
_Static_assert(offsetof(nir_phi_instr, instr) == 0 && offsetof(nir_phi_instr, srcs.head_sentinel.next) == 56 &&
               offsetof(nir_phi_instr, srcs.tail_sentinel) == 72 && sizeof(struct exec_node) == 16 &&
               offsetof(nir_phi_src, node.next) == 0 && offsetof(nir_phi_src, pred) == 16 &&
               offsetof(nir_phi_src, src.ssa) == 48, "workgroup phi sources");
__typeof__(&glsl_type_is_scalar) const pectin_glsl_is_scalar = glsl_type_is_scalar;
__typeof__(&glsl_vector_type) const pectin_glsl_vector_type = glsl_vector_type;
__typeof__(&glsl_get_vector_elements) const pectin_glsl_vector_elements = glsl_get_vector_elements;
__typeof__(&glsl_get_bit_size) const pectin_glsl_bit_size = glsl_get_bit_size;

_Static_assert(sizeof(nir_intrinsic_info) == 136 && _Alignof(nir_intrinsic_info) == 8 &&
               offsetof(nir_intrinsic_info, name) == 0 && offsetof(nir_intrinsic_info, num_srcs) == 8 &&
               sizeof(((nir_intrinsic_info *)0)->num_srcs) == 1 && nir_num_intrinsics == 965,
               "Mesa intrinsic operand table");
_Static_assert(MESA_SHADER_COMPUTE == 5, "compute stage");

_Static_assert(MF_AIR_MAX_FUNCTION_CONSTANTS == 128 && MF_AIR_FC_BYTES == 16 &&
               sizeof(struct mf_air_constants) == 2064 && _Alignof(struct mf_air_constants) == 8 &&
               offsetof(struct mf_air_constants, set) == 0 && offsetof(struct mf_air_constants, value) == 16,
               "AIR function constants");

_Static_assert(V3D_MAX_WG == 256 && MFCS_MAX_COARSEN_WG == 1024, "Rust workgroup limits");
_Static_assert(sizeof(struct mfcs_properties) == 24 && _Alignof(struct mfcs_properties) == 8 &&
               offsetof(struct mfcs_properties, advertised) == 0 && offsetof(struct mfcs_properties, capacity) == 4 &&
               offsetof(struct mfcs_properties, reported) == 8 && offsetof(struct mfcs_properties, execution_width) == 12 &&
               offsetof(struct mfcs_properties, imageblock) == 16, "compute pipeline properties");

/* ---- texture lowering (raw memory) -------------------------------------- */

/* Render stages' mip table: after the parameter slots, per table slot 16
 * entries of 16 bytes - levels 0..14 as kernels have them (width, height, pitch, offset from
 * level 0; levels past the texture's last repeat it) and in entry 15 the last level. Filled by
 * mfrp_draw for the slots a variant uses. */
#define RP_MIP_TABLE 768
#define RP_MIP_SLOT_BYTES 256

/* Mesa 26.3.2 generated opcodes and addresses of static inline operations
 * for src/sampling_nir/primitives.rs. */
_Static_assert(sizeof(nir_op) == 4 && sizeof(nir_instr_type) == 1 && nir_instr_type_load_const == 5,
               "sampling operations");
_Static_assert(sizeof(nir_def) == 24 && _Alignof(nir_def) == 8 && offsetof(nir_def, num_components) == 20 &&
               offsetof(nir_def, bit_size) == 21 && offsetof(nir_instr, type) == 24 &&
               offsetof(nir_load_const_instr, instr) == 0 && offsetof(nir_load_const_instr, value) == 56 &&
               offsetof(nir_const_value, u32) == 0, "sample definitions");
#define SAMPLE_OP(name) const uint32_t pectin_sample_op_##name = nir_op_##name
SAMPLE_OP(fabs);
SAMPLE_OP(fneg);
SAMPLE_OP(flog2);
SAMPLE_OP(f2i32);
SAMPLE_OP(f2u32);
SAMPLE_OP(i2f32);
SAMPLE_OP(u2f32);
SAMPLE_OP(ffloor);
SAMPLE_OP(fceil);
SAMPLE_OP(fround_even);
SAMPLE_OP(b2f32);
SAMPLE_OP(inot);
SAMPLE_OP(mov);
SAMPLE_OP(pack_32_2x16_split);
SAMPLE_OP(unpack_32_2x16_split_x);
SAMPLE_OP(unpack_32_2x16_split_y);
SAMPLE_OP(unpack_unorm_4x8);
SAMPLE_OP(unpack_half_2x16);
SAMPLE_OP(unpack_unorm_2x16);
SAMPLE_OP(fsat);
SAMPLE_OP(pack_unorm_4x8);
SAMPLE_OP(pack_unorm_2x16);
SAMPLE_OP(frcp);
SAMPLE_OP(vec2);
SAMPLE_OP(iand);
SAMPLE_OP(ior);
SAMPLE_OP(fmin);
SAMPLE_OP(fmax);
SAMPLE_OP(fmul);
SAMPLE_OP(fdiv);
SAMPLE_OP(fadd);
SAMPLE_OP(fsub);
SAMPLE_OP(iadd);
SAMPLE_OP(isub);
SAMPLE_OP(imin);
SAMPLE_OP(imax);
SAMPLE_OP(umin);
SAMPLE_OP(umax);
SAMPLE_OP(irem);
SAMPLE_OP(flt);
SAMPLE_OP(feq);
SAMPLE_OP(fge);
SAMPLE_OP(fneu);
SAMPLE_OP(ige);
SAMPLE_OP(ilt);
SAMPLE_OP(imul);
SAMPLE_OP(ushr);
SAMPLE_OP(ixor);
const uint32_t pectin_sample_op_bit_and = nir_op_iand;
const uint32_t pectin_sample_op_bit_or = nir_op_ior;
SAMPLE_OP(ult);
SAMPLE_OP(pack_half_2x16_split);
SAMPLE_OP(ishr);
const uint32_t pectin_sample_op_unsigned_ge = nir_op_uge;
SAMPLE_OP(udiv);
SAMPLE_OP(vec3);
SAMPLE_OP(bcsel);
SAMPLE_OP(flrp);
SAMPLE_OP(vec4);
#undef SAMPLE_OP
#define SAMPLE_INLINE(name) __typeof__(&nir_##name) const pectin_sample_inline_##name = nir_##name
_Static_assert(sizeof(nir_scalar) == 16 && _Alignof(nir_scalar) == 8 &&
               offsetof(nir_scalar, def) == 0 && offsetof(nir_scalar, comp) == 8, "hoist scalar");
SAMPLE_INLINE(scalar_as_uint);
SAMPLE_INLINE(channel);
SAMPLE_INLINE(trim_vector);
SAMPLE_INLINE(u2u8);
SAMPLE_INLINE(u2u16);
SAMPLE_INLINE(imm_float);
SAMPLE_INLINE(imm_int);
SAMPLE_INLINE(imm_bool);
SAMPLE_INLINE(imm_ivec4);
SAMPLE_INLINE(imm_vec4);
SAMPLE_INLINE(imm_vec3);
SAMPLE_INLINE(ddx);
SAMPLE_INLINE(ddy);
SAMPLE_INLINE(fdot);
SAMPLE_INLINE(fadd_imm);
SAMPLE_INLINE(fmul_imm);
SAMPLE_INLINE(iadd_imm);
SAMPLE_INLINE(imul_imm);
SAMPLE_INLINE(udiv_imm);
SAMPLE_INLINE(ishl_imm);
SAMPLE_INLINE(ige_imm);
SAMPLE_INLINE(ilt_imm);
SAMPLE_INLINE(ieq_imm);
SAMPLE_INLINE(ult_imm);
SAMPLE_INLINE(fge_imm);
SAMPLE_INLINE(ushr_imm);
SAMPLE_INLINE(iand_imm);
SAMPLE_INLINE(umin_imm);
SAMPLE_INLINE(ubitfield_extract_imm);
SAMPLE_INLINE(ibitfield_extract_imm);
SAMPLE_INLINE(ishr_imm);
SAMPLE_INLINE(fsub_imm);
SAMPLE_INLINE(before_instr);
SAMPLE_INLINE(after_instr);
SAMPLE_INLINE(before_cf_node);
SAMPLE_INLINE(after_cf_node);
SAMPLE_INLINE(after_phis);
SAMPLE_INLINE(after_block_before_jump);
SAMPLE_INLINE(variable_is_global);
SAMPLE_INLINE(after_cf_node_and_phis);
SAMPLE_INLINE(cf_node_remove);
SAMPLE_INLINE(intrinsic_set_access);
SAMPLE_INLINE(ine_imm);
_Static_assert(offsetof(nir_instr, block) == 16 && offsetof(nir_block, cf_node) == 0 &&
               sizeof(nir_cf_node) == 32 && _Alignof(nir_cf_node) == 8 &&
               offsetof(nir_cf_node, type) == 16 && sizeof(nir_cf_node_type) == 4 &&
               offsetof(nir_cf_node, parent) == 24, "workgroup block and guard");

_Static_assert(offsetof(nir_function_impl, locals.head_sentinel.next) == 88 &&
               offsetof(nir_function_impl, locals.tail_sentinel) == 104, "workgroup entry locals");
SAMPLE_INLINE(cf_node_next);
SAMPLE_INLINE(if_first_then_block);
SAMPLE_INLINE(if_first_else_block);
SAMPLE_INLINE(loop_first_block);
#ifdef PECTIN_COARSEN_TEST
SAMPLE_INLINE(if_last_then_block);
SAMPLE_INLINE(if_last_else_block);
SAMPLE_INLINE(block_ends_in_jump);
#endif
SAMPLE_INLINE(intrinsic_execution_scope);
_Static_assert(nir_cf_node_block == 0 && offsetof(nir_loop, cf_node) == 0 &&
               offsetof(nir_loop, divergent_break) == 111 &&
               offsetof(nir_jump_instr, instr) == 0 && offsetof(nir_jump_instr, type) == 32 &&
               sizeof(nir_jump_type) == 4 && sizeof(mesa_scope) == 4, "workgroup control fields");

_Static_assert(nir_instr_type_call == 2 && nir_instr_type_tex == 3 && nir_instr_type_cmat_call == 9 &&
               nir_jump_goto_if == 6 && offsetof(nir_jump_instr, condition) == 40 &&
               offsetof(nir_phi_src, src) == 24, "workgroup source selection");
_Static_assert(nir_deref_type_array == 1 && nir_deref_type_ptr_as_array == 3 &&
               offsetof(nir_deref_instr, parent) == 72 && offsetof(nir_deref_instr, arr.index) == 104,
               "workgroup dereference operands");
_Static_assert(offsetof(nir_call_instr, instr) == 0 && offsetof(nir_call_instr, indirect_callee) == 40 &&
               offsetof(nir_call_instr, num_params) == 72 && sizeof(((nir_call_instr *)0)->num_params) == 4 &&
               offsetof(nir_call_instr, params) == 80, "workgroup call operands");
_Static_assert(offsetof(nir_cmat_call_instr, instr) == 0 && offsetof(nir_cmat_call_instr, num_params) == 68 &&
               sizeof(((nir_cmat_call_instr *)0)->num_params) == 4 && offsetof(nir_cmat_call_instr, params) == 72,
               "workgroup cooperative matrix operands");
SAMPLE_INLINE(src_rewrite);
SAMPLE_INLINE(src_is_if);
SAMPLE_INLINE(src_use_if);
SAMPLE_INLINE(src_use_instr);
_Static_assert(offsetof(nir_instr, node.next) == 0 && offsetof(nir_instr, node.prev) == 8 &&
               offsetof(nir_def, uses) == 0 && sizeof(struct list_head) == 16 && _Alignof(struct list_head) == 8 &&
               offsetof(struct list_head, prev) == 0 && offsetof(struct list_head, next) == 8 &&
               offsetof(nir_src, use_link) == 8 && offsetof(nir_if, cf_node) == 0 &&
               offsetof(nir_if, condition) == 32, "workgroup SSA edges");
SAMPLE_INLINE(imm_zero);
SAMPLE_INLINE(resize_vector);
SAMPLE_INLINE(u2uN);
SAMPLE_INLINE(src_is_const);
SAMPLE_INLINE(src_as_uint);
SAMPLE_INLINE(intrinsic_image_dim);
SAMPLE_INLINE(intrinsic_image_array);
SAMPLE_INLINE(intrinsic_src_type);
SAMPLE_INLINE(alu_type_get_base_type);
SAMPLE_INLINE(imm_ivec2);
SAMPLE_INLINE(imm_ivec3);
SAMPLE_INLINE(build_imm);
SAMPLE_INLINE(imm_floatN_t);
SAMPLE_INLINE(imm_intN_t);
SAMPLE_INLINE(vec);
SAMPLE_INLINE(intrinsic_access);
SAMPLE_INLINE(intrinsic_range);
SAMPLE_INLINE(intrinsic_range_base);
const uint32_t pectin_nir_control_flow = nir_metadata_control_flow;
SAMPLE_INLINE(load_workgroup_id);
SAMPLE_INLINE(uge_imm);
SAMPLE_INLINE(umod_imm);
SAMPLE_INLINE(undef);
SAMPLE_INLINE(shader_get_entrypoint);
SAMPLE_INLINE(intrinsic_format);
SAMPLE_INLINE(load_local_invocation_id);
SAMPLE_INLINE(load_global_invocation_id);
SAMPLE_INLINE(before_impl);
SAMPLE_INLINE(after_impl);
SAMPLE_INLINE(builder_at);
_Static_assert(sizeof(nir_cf_list) == 40 && _Alignof(nir_cf_list) == 8 &&
               sizeof(nir_cursor) == 16 && _Alignof(nir_cursor) == 8 &&
               offsetof(nir_builder, cursor) == 0 && PARAM_GRID == 0, "compute grid guard");
SAMPLE_INLINE(intrinsic_base);
SAMPLE_INLINE(intrinsic_align_mul);
SAMPLE_INLINE(intrinsic_align_offset);
SAMPLE_INLINE(intrinsic_write_mask);
#ifdef PECTIN_TEXTURE_TEST
SAMPLE_INLINE(ieq);
SAMPLE_INLINE(i2i16);
SAMPLE_INLINE(i2i32);
#endif
#if defined(PECTIN_COARSEN_TEST) || defined(PECTIN_VARIANT_TEST)
SAMPLE_INLINE(load_workgroup_size);
SAMPLE_INLINE(load_num_workgroups);
SAMPLE_INLINE(load_subgroup_id);
SAMPLE_INLINE(load_num_subgroups);
SAMPLE_INLINE(load_array_var);
SAMPLE_INLINE(store_array_var);
#endif
SAMPLE_INLINE(validate_shader);
#ifdef PECTIN_PIPELINE_TEST
SAMPLE_INLINE(scalar_resolved);
SAMPLE_INLINE(scalar_is_alu);
SAMPLE_INLINE(scalar_alu_op);
SAMPLE_INLINE(scalar_chase_alu_src);
SAMPLE_INLINE(scalar_is_intrinsic);
SAMPLE_INLINE(scalar_as_intrinsic);
SAMPLE_INLINE(scalar_is_const);
SAMPLE_INLINE(scalar_as_float);
#endif
SAMPLE_INLINE(intrinsic_get_var);
SAMPLE_INLINE(intrinsic_component);
#ifdef PECTIN_ATTRIBUTE_TEST
SAMPLE_INLINE(load_vertex_id);
SAMPLE_INLINE(load_base_vertex);
SAMPLE_INLINE(f2f16);
#endif
#if defined(PECTIN_PIPELINE_TEST) && defined(PECTIN_COMPILER_COMPARISON)
SAMPLE_INLINE(intrinsic_has_base);
SAMPLE_INLINE(intrinsic_atomic_op);
#endif
#undef SAMPLE_INLINE

typedef struct _nir_load_tlb_color_brcm_indices sample_tile;
typedef struct _nir_load_ubo_indices sample_ubo;
typedef struct _nir_load_ssbo_indices sample_ssbo;
typedef struct _nir_store_ssbo_indices sample_store;
_Static_assert(sizeof(sample_tile) == 12 && _Alignof(sample_tile) == 4 && offsetof(sample_tile, _) == 0 &&
               offsetof(sample_tile, base) == 4 && offsetof(sample_tile, component) == 8, "tile indices");
_Static_assert(sizeof(sample_ubo) == 24 && _Alignof(sample_ubo) == 4 && offsetof(sample_ubo, _) == 0 &&
               offsetof(sample_ubo, access) == 4 && offsetof(sample_ubo, align_mul) == 8 &&
               offsetof(sample_ubo, align_offset) == 12 && offsetof(sample_ubo, range_base) == 16 &&
               offsetof(sample_ubo, range) == 20, "UBO indices");
_Static_assert(sizeof(sample_ssbo) == 20 && _Alignof(sample_ssbo) == 4 && offsetof(sample_ssbo, _) == 0 &&
               offsetof(sample_ssbo, access) == 4 && offsetof(sample_ssbo, align_mul) == 8 &&
               offsetof(sample_ssbo, align_offset) == 12 && offsetof(sample_ssbo, offset_shift) == 16,
               "SSBO load indices");
_Static_assert(sizeof(sample_store) == 24 && _Alignof(sample_store) == 4 && offsetof(sample_store, _) == 0 &&
               offsetof(sample_store, write_mask) == 4 && offsetof(sample_store, access) == 8 &&
               offsetof(sample_store, align_mul) == 12 && offsetof(sample_store, align_offset) == 16 &&
               offsetof(sample_store, offset_shift) == 20, "SSBO store indices");
__typeof__(&_nir_build_load_tlb_color_brcm) const pectin_sample_tile = _nir_build_load_tlb_color_brcm;
__typeof__(&_nir_build_load_ubo) const pectin_sample_ubo = _nir_build_load_ubo;
__typeof__(&_nir_build_load_ssbo) const pectin_sample_ssbo = _nir_build_load_ssbo;
__typeof__(&_nir_build_store_ssbo) const pectin_sample_store = _nir_build_store_ssbo;

_Static_assert(MF_AIR_TEX_2D == 0 && MF_AIR_TEX_1D == 1 && MF_AIR_TEX_1D_ARRAY == 2 &&
               MF_AIR_TEX_CUBE == 3 && MF_AIR_TEX_2D_ARRAY == 4 && MF_AIR_TEX_3D == 5 &&
               MF_AIR_TEX_CUBE_ARRAY == 6 && MF_AIR_TEX_2D_DEPTH == 7 && MF_AIR_TEX_2D_ARRAY_DEPTH == 8 &&
               MF_AIR_TEX_CUBE_DEPTH == 9 && MF_AIR_TEX_2D_MS == 10 && MF_AIR_TEX_2D_MS_DEPTH == 11 &&
               MF_AIR_TEX_CUBE_ARRAY_DEPTH == 12, "AIR texture dimensions");
_Static_assert(MFCS_TEX_2D == 0 && MFCS_TEX_1D == 1 && MFCS_TEX_1D_ARRAY == 2 && MFCS_TEX_2D_ARRAY == 3 &&
               MFCS_TEX_3D == 4 && MFCS_TEX_CUBE == 5 && MFCS_TEX_2D_MS == 6 && MFCS_TEX_CUBE_ARRAY == 7,
               "Metal texture kinds");

_Static_assert(nir_tex_src_coord == 0 && nir_tex_src_comparator == 2 && nir_tex_src_offset == 3 &&
               nir_tex_src_bias == 4 && nir_tex_src_lod == 5 && nir_tex_src_min_lod == 6 &&
               nir_tex_src_ms_index == 9 && nir_tex_src_ddx == 11 && nir_tex_src_ddy == 12,
               "memory texture operands");
_Static_assert(MESA_SHADER_FRAGMENT == 4, "fragment shader stage");

_Static_assert(MFCS_TEX_SSBO_BASE == 32 && MFCS_MAX_LEVELS == 15 && PARAM_TEX == 16 &&
               CS_PARAM_TEX_MIP == 288 && CS_PARAM_TEX_LAYERS == 4128, "texture parameter layout");

/* Mirror Mesa's raw tags. Leave unrecognized operations intact for diagnostics. */
_Static_assert(GLSL_SAMPLER_DIM_1D == 0 && GLSL_SAMPLER_DIM_2D == 1 && GLSL_SAMPLER_DIM_3D == 2 &&
               GLSL_SAMPLER_DIM_CUBE == 3, "sampler dimensions");
_Static_assert(nir_texop_tex == 0 && nir_texop_txb == 1 && nir_texop_txl == 2 && nir_texop_txd == 3 &&
               nir_texop_txf == 4 && nir_texop_txf_ms == 5 && nir_texop_txs == 8 && nir_texop_lod == 9 &&
               nir_texop_tg4 == 10 && nir_texop_query_levels == 11, "texture operations");

_Static_assert(MFCS_ADDR_CLAMP_EDGE == 0 && MFCS_ADDR_MIRROR_CLAMP_EDGE == 1 && MFCS_ADDR_REPEAT == 2 &&
               MFCS_ADDR_MIRROR_REPEAT == 3 && MFCS_ADDR_CLAMP_ZERO == 4 && MFCS_ADDR_CLAMP_BORDER == 5,
               "sampler address modes");
_Static_assert(MFCS_BORDER_OPAQUE_BLACK == 1 && MFCS_BORDER_OPAQUE_WHITE == 2, "sampler border colours");
_Static_assert(SMP_LOD_ONE == 256 && SMP_LOD_TOP == 4095, "sampler LOD encoding");

_Static_assert(nir_type_float32 == 160 && nir_type_int32 == 34 && nir_type_uint32 == 36 &&
               nir_type_int == 2 && nir_type_uint == 4, "texel types");

_Static_assert(MFCS_MAX_TEXTURES == 16 && MFCS_MAX_SAMPLERS == 16 && MF_AIR_INLINE_SAMPLER_BASE == 16 &&
               MF_AIR_MAX_INLINE_SAMPLERS == 8 && MF_MAX_DRAW_TEXTURES == 24 && MF_CS_MAX_TEXTURES == 16,
               "texture and sampler slots");
_Static_assert(MFCS_PARAM_UBO == 31, "texture parameter UBO");
_Static_assert(GLSL_SAMPLER_DIM_RECT == 4 && GLSL_SAMPLER_DIM_SUBPASS == 9 && MESA_SHADER_COMPUTE == 5 &&
               nir_instr_type_tex == 3 && nir_instr_type_intrinsic == 4, "texture instruction tags");
_Static_assert(sizeof(nir_src) == 32 && _Alignof(nir_src) == 8 && offsetof(nir_src, ssa) == 24, "intrinsic source");
_Static_assert(sizeof(nir_intrinsic_instr) == 112 && _Alignof(nir_intrinsic_instr) == 8 &&
               offsetof(nir_intrinsic_instr, instr) == 0 && offsetof(nir_intrinsic_instr, def) == 32 &&
               offsetof(nir_intrinsic_instr, intrinsic) == 56 && sizeof(nir_intrinsic_op) == 4 &&
               offsetof(nir_intrinsic_instr, src) == 112, "texture intrinsic");
const uint32_t pectin_texture_load_ubo = nir_intrinsic_load_ubo;
const uint32_t pectin_load_shared = nir_intrinsic_load_shared;
const uint32_t pectin_store_shared_op = nir_intrinsic_store_shared;
const uint32_t pectin_texture_load_workgroup_size = nir_intrinsic_load_workgroup_size;
const uint32_t pectin_texture_image_store = nir_intrinsic_image_store;

#if defined(PECTIN_TEXTURE_TEST) || defined(PECTIN_COARSEN_TEST) || defined(PECTIN_VARIANT_TEST)
_Static_assert(sizeof(nir_metadata) == 4 && nir_metadata_none == 0, "fixture progress");
_Static_assert(GLSL_SAMPLER_DIM_MS == 8 && nir_type_float16 == 144 && nir_texop_texture_samples == 12,
               "TMU probe fields");
#endif

/* ---- Parallel workgroup imageblock slice flush ----------------------------
 * Apple QuartzCore AIR calls air.write_imageblock_slice_to_texture_2d inside a
 * single-thread `if (tid == 0)` guard (on Apple silicon that is a 1-instruction
 * tile DMA). Lowering it serially on thread 0 leaves 255/256 V3D threads idle
 * while 1 thread issues 1,024+ sequential shared-memory reads and DRAM writes.
 *
 * Instead:
 *   1. Hoisting runs before coarsening for unbounded workgroups
 *      to lift each deferred flush (image_store with GLSL_SAMPLER_DIM_SUBPASS)
 *      out of its workgroup-uniform `if (tid == 0)` guard (directly unwrapping
 *      pure thread-0 guards with zero shared-memory overhead, or falling back
 *      to a 48-byte shared mailbox for general guarded flushes) and brackets it
 *      with workgroup barriers whenever not already present.
 *   2. Coarsening treats marked flushes (ACCESS_COHERENT) as workgroup-
 *      collective operations outside any virtual-thread `k` loop.
 *   3. Flush lowering runs after coarsening with the exact
 *      physical hardware workgroup size (e.g. 256), emitting a flat parallel
 *      loop over `hw_tid = 0..phys_wg_size-1` (or zero-loop 1-pixel-per-thread
 *      when sx*sy <= phys_wg_size), hoisting mip parameters once, using zero-division
 *      bitops for power-of-2 widths, and raw 64/128-bit shared->SSBO copies when
 *      imageblock and texture formats match bit-for-bit. */

typedef struct _nir_barrier_indices shared_barrier;
_Static_assert(sizeof(shared_barrier) == 20 && _Alignof(shared_barrier) == 4 &&
               offsetof(shared_barrier, _) == 0 && offsetof(shared_barrier, execution_scope) == 4 &&
               offsetof(shared_barrier, memory_scope) == 8 && offsetof(shared_barrier, memory_semantics) == 12 &&
               offsetof(shared_barrier, memory_modes) == 16, "workgroup barrier");
_Static_assert(SCOPE_NONE == 0 && SCOPE_WORKGROUP == 4 && NIR_MEMORY_ACQ_REL == 3 &&
               nir_var_mem_shared == (1u << 24), "shared-memory scope and semantics");
__typeof__(&_nir_build_barrier) const pectin_shared_barrier = _nir_build_barrier;

typedef struct _nir_store_shared_indices shared_store;
_Static_assert(sizeof(shared_store) == 24 && _Alignof(shared_store) == 4 &&
               offsetof(shared_store, _) == 0 && offsetof(shared_store, base) == 4 &&
               offsetof(shared_store, access) == 8 && offsetof(shared_store, write_mask) == 12 &&
               offsetof(shared_store, align_mul) == 16 && offsetof(shared_store, align_offset) == 20,
               "shared-memory store");
__typeof__(&_nir_build_store_shared) const pectin_store_shared = _nir_build_store_shared;

#ifdef PECTIN_TEXTURE_TEST
/* Native tags for the original render target and TMU comparisons. */
_Static_assert(MF_FORMAT_BGRA8_UNORM == 0 && MF_FORMAT_RGBA8_UNORM == 1 && MF_FORMAT_R32_UINT == 2,
               "texture format tags");
_Static_assert(MF_FORMAT_RGBA16F == 3 && MF_FORMAT_R8_UINT == 4 && MF_FORMAT_RG16F == 8,
               "texture format tags");
_Static_assert(MF_FORMAT_R16F == 9 && MF_FORMAT_RGBA32F == 10 && MF_FORMAT_RG32F == 11,
               "texture format tags");
_Static_assert(MF_FORMAT_R32F == 12 && MF_FORMAT_R8_UNORM == 13 && MF_FORMAT_RG8_UNORM == 14,
               "texture format tags");
_Static_assert(MF_FORMAT_RGB10A2_UNORM == 15 && MF_FORMAT_RGBA8_SRGB == 16 && MF_FORMAT_BGRA8_SRGB == 17,
               "texture format tags");
_Static_assert(MF_FORMAT_RG16_UINT == 18 && MF_FORMAT_BGR10_XR == 19 && MF_FORMAT_BGR10A2_UNORM == 20,
               "texture format tags");
_Static_assert(MF_FORMAT_RG11B10F == 22 && MF_FORMAT_RGB565 == 23 && MF_FORMAT_RGBA4 == 24,
               "texture format tags");
_Static_assert(MF_FORMAT_RGB5A1 == 25 && MF_FORMAT_BGR5A1 == 26 && MF_FORMAT_R8_SINT == 27,
               "texture format tags");
_Static_assert(MF_FORMAT_RG8_UINT == 28 && MF_FORMAT_RG8_SINT == 29 && MF_FORMAT_RGBA8_UINT == 30,
               "texture format tags");
_Static_assert(MF_FORMAT_RGBA8_SINT == 31 && MF_FORMAT_R16_UINT == 32 && MF_FORMAT_R16_SINT == 33,
               "texture format tags");
_Static_assert(MF_FORMAT_RG16_SINT == 34 && MF_FORMAT_RGBA16_UINT == 35 && MF_FORMAT_RGBA16_SINT == 36,
               "texture format tags");
_Static_assert(MF_FORMAT_R32_SINT == 37 && MF_FORMAT_RG32_UINT == 38 && MF_FORMAT_RG32_SINT == 39,
               "texture format tags");
_Static_assert(MF_FORMAT_RGBA32_UINT == 40 && MF_FORMAT_RGBA32_SINT == 41 && MF_FORMAT_RGB10A2_UINT == 42,
               "texture format tags");
_Static_assert(MF_FORMAT_R16_UNORM == 43 && MF_FORMAT_RG16_UNORM == 44 && MF_FORMAT_RGBA16_UNORM == 45,
               "texture format tags");
_Static_assert(MF_FORMAT_R16_SNORM == 46 && MF_FORMAT_RG16_SNORM == 47 && MF_FORMAT_RGBA16_SNORM == 48,
               "texture format tags");
_Static_assert(MF_FORMAT_R8_SNORM == 49 && MF_FORMAT_RG8_SNORM == 50 && MF_FORMAT_RGBA8_SNORM == 51,
               "texture format tags");
_Static_assert(MF_FORMAT_BC1 == 52 && MF_FORMAT_RGB9E5 == 58 && MF_FORMAT_ETC2_RGB8 == 59,
               "texture format tags");
_Static_assert(MF_FORMAT_ASTC_4X4 == 69 && MF_FORMAT_ASTC_4X4_SRGB == 83,
               "texture format tags");
_Static_assert(MFCS_SWIZZLE_IDENTITY == 0x05040302u && MFCS_ADDR_CLAMP_EDGE == 0 &&
               MFCS_ADDR_MIRROR_CLAMP_EDGE == 1 && MFCS_ADDR_REPEAT == 2 && MFCS_ADDR_MIRROR_REPEAT == 3 &&
               MFCS_ADDR_CLAMP_ZERO == 4 && MFCS_ADDR_CLAMP_BORDER == 5, "sampler and swizzle tags");

/* Let the fixture inspect the original predecessor vector independently
 * of the workgroup pass and its own source list traversal. */
__typeof__(&nir_first_phi_in_block) const pectin_first_phi = nir_first_phi_in_block;
__typeof__(&nir_block_num_preds) const pectin_num_preds = nir_block_num_preds;
__typeof__(&_nir_pred_iter_begin) const pectin_pred_begin = _nir_pred_iter_begin;
__typeof__(&nir_phi_get_src_from_block) const pectin_phi_src = nir_phi_get_src_from_block;
#endif

_Static_assert(ACCESS_COHERENT == 1 && sizeof(enum pipe_format) == 4, "deferred image store");

/* Mesa exposes these operations inline. The Rust flush builder owns the
 * widening decision, pixel loop and all control flow. */
typedef struct _nir_load_shared_indices ib_shared_indices;
_Static_assert(sizeof(ib_shared_indices) == 20 && _Alignof(ib_shared_indices) == 4 &&
               offsetof(ib_shared_indices, _) == 0 && offsetof(ib_shared_indices, base) == 4 &&
               offsetof(ib_shared_indices, access) == 8 && offsetof(ib_shared_indices, align_mul) == 12 &&
               offsetof(ib_shared_indices, align_offset) == 16, "shared load indices");
_Static_assert(sizeof(nir_builder) == 40 && _Alignof(nir_builder) == 8 && offsetof(nir_builder, impl) == 32,
               "imageblock builder");
_Static_assert(sizeof(nir_jump_type) == 4 && nir_jump_break == 3 && nir_jump_return == 0 && sizeof(nir_op) == 4,
               "imageblock operations");
__typeof__(&_nir_build_load_shared) const pectin_ib_load = _nir_build_load_shared;
#define IB_INLINE(name) __typeof__(&nir_##name) const pectin_ib_##name = nir_##name
IB_INLINE(load_local_invocation_index);
IB_INLINE(f2f32);
IB_INLINE(f2fN);
IB_INLINE(demote_if);
IB_INLINE(u2u32);
IB_INLINE(pad_vec4);
IB_INLINE(store_var);
IB_INLINE(load_var);
IB_INLINE(jump);
#undef IB_INLINE

_Static_assert(CS_PARAM_TG == 4384 && MFCS_PARAM_UBO == 31 && MFCS_MAX_TG_BUFFERS == 31,
               "threadgroup parameter layout");

#if defined(PECTIN_TEXTURE_TEST) || defined(PECTIN_COARSEN_TEST) || defined(PECTIN_VARIANT_TEST)
/* Independent Mesa names for the sixteen AIR tags and the unsupported format. */
const uint32_t pectin_fixture_slice_formats[] = {
   PIPE_FORMAT_R16_UINT, PIPE_FORMAT_R16G16_UINT, PIPE_FORMAT_R16G16B16_UINT, PIPE_FORMAT_R16G16B16A16_UINT,
   PIPE_FORMAT_R32_UINT, PIPE_FORMAT_R32G32_UINT, PIPE_FORMAT_R32G32B32_UINT, PIPE_FORMAT_R32G32B32A32_UINT,
   PIPE_FORMAT_R16_FLOAT, PIPE_FORMAT_R16G16_FLOAT, PIPE_FORMAT_R16G16B16_FLOAT, PIPE_FORMAT_R16G16B16A16_FLOAT,
   PIPE_FORMAT_R32_FLOAT, PIPE_FORMAT_R32G32_FLOAT, PIPE_FORMAT_R32G32B32_FLOAT, PIPE_FORMAT_R32G32B32A32_FLOAT,
   PIPE_FORMAT_R8G8B8A8_UNORM,
};
_Static_assert(sizeof(pectin_fixture_slice_formats) == 17 * sizeof(uint32_t), "imageblock fixture formats");
#endif

#if defined(PECTIN_COARSEN_TEST) || defined(PECTIN_VARIANT_TEST)
_Static_assert(V3D_MAX_WG == 256, "workgroup fixture size");
#endif

#ifdef PECTIN_VARIANT_TEST
_Static_assert(CS_PARAM_TG == 4384 && PIPE_FORMAT_R16G16_FLOAT == 54 && nir_type_float32 == 160,
               "threadgroup offsets and imageblock format");

#endif

void
mfcs_log_failure(const char *what)
{
   logf_("mfcs: FAILED: %s", what);
}

_Static_assert(CS_PARAM_BYTES == 4512 && CS_PARAM_IB == 272 && CS_PARAM_TEX_MIP == 288 &&
               CS_PARAM_TEX_LAYERS == 4128 && PARAM_TEX == 16, "Rust compute parameter layout");
_Static_assert(MFCS_MAX_BUFFERS == 31 && MFCS_MAX_TEXTURES == 16 && MFCS_TEX_SSBO_BASE == 32 &&
               SCRATCH_SIZE == 65536 && CS_ZERO_BYTES == 4096, "Rust compute buffer limits");
_Static_assert(MF_CS_MAX_TEXTURES == 16, "compute texture view capacity");
_Static_assert(MFCS_PARAM_UBO == 31 && MF_CS_MAX_UBOS == 32 && MF_CS_MAX_SSBOS == 64,
               "compute dispatch table lengths");
_Static_assert(sizeof(struct mf_compute_dispatch) == 2128 && _Alignof(struct mf_compute_dispatch) == 8 &&
               offsetof(struct mf_compute_dispatch, ubo_bo) == 32 && offsetof(struct mf_compute_dispatch, ubo_offset) == 288 &&
               offsetof(struct mf_compute_dispatch, ubo_size) == 416 && offsetof(struct mf_compute_dispatch, ssbo_bo) == 544 &&
               offsetof(struct mf_compute_dispatch, ssbo_offset) == 1056 && offsetof(struct mf_compute_dispatch, ssbo_size) == 1312 &&
               offsetof(struct mf_compute_dispatch, ssbo_readonly_mask) == 1568 &&
               offsetof(struct mf_compute_dispatch, textures) == 1576 && offsetof(struct mf_compute_dispatch, num_textures) == 2088 &&
               offsetof(struct mf_compute_dispatch, all_x) == 2092 && offsetof(struct mf_compute_dispatch, all_y) == 2096 &&
               offsetof(struct mf_compute_dispatch, all_z) == 2100 && offsetof(struct mf_compute_dispatch, used) == 2112 &&
               offsetof(struct mf_compute_dispatch, used_count) == 2120 && offsetof(struct mf_compute_dispatch, used_written) == 2124,
               "mf_compute_dispatch");
_Static_assert(MFCS_MAX_TG_BUFFERS == 31 && MFCS_MAX_THREADGROUP_MEMORY == 32768u, "compute memory limits");
_Static_assert(sizeof(struct mfcs_bindings) == 4904 && _Alignof(struct mfcs_bindings) == 8 &&
               offsetof(struct mfcs_bindings, buffers) == 0 && offsetof(struct mfcs_bindings, textures) == 1488 &&
               offsetof(struct mfcs_bindings, samplers) == 4432 && offsetof(struct mfcs_bindings, imageblock_width) == 4752 &&
               offsetof(struct mfcs_bindings, imageblock_height) == 4756 &&
               offsetof(struct mfcs_bindings, threadgroup_length) == 4760 &&
               offsetof(struct mfcs_bindings, used) == 4888 && offsetof(struct mfcs_bindings, used_count) == 4896,
               "mfcs_bindings");

/* ======================================================================== *
 * Render pipelines (mfrp). See mfcs.h.
 *
 * NIR UBO index layout of a render variant (both stages share the table the
 * draw binds; QUNIFORM_UBO_ADDR unit = index + 1):
 *    0..30  vertex function [[buffer(n)]]
 *    31     parameter block: texture sizes (vertex slot t, fragment 16 + t)
 *    32..47 vertex function texture memory
 *    48..78 fragment function [[buffer(n)]]
 *    80..95 fragment function texture memory
 * ======================================================================== */

#define RP_UBO_VS_TEX 32
#define RP_UBO_FS_TEX 80
#define RP_NUM_UBOS 96
#define RP_PARAM_BYTES (PARAM_TEX + 16 * 2 * MFCS_MAX_TEXTURES)
_Static_assert(RP_PARAM_BYTES <= RP_MIP_TABLE, "render mip table overlaps the parameter slots");
#define RP_PARAM_BASE_VERTEX PARAM_GRID   /* render stages have no grid: int baseVertex of the draw */

/* Rust drives the render visitors. Mesa owns the graph, variables and metadata. */
_Static_assert(RP_PARAM_BASE_VERTEX == 0, "render parameter offset");

_Static_assert(MF_AIR_MAX_INLINE_SAMPLERS == 8, "render stage inline samplers");
#define RP_ZERO_BYTES (16u << 10)

/* Opaque Rust render records embed these SDK and V3D types directly. */
_Static_assert(sizeof(struct blob) == 32 && _Alignof(struct blob) == 8, "Mesa blob storage");
_Static_assert(sizeof(struct mf_render_pipeline) == 256 && _Alignof(struct mf_render_pipeline) == 8,
               "compiled variant program");
_Static_assert(sizeof(struct mf_job) == 2160 && _Alignof(struct mf_job) == 8,
               "render recording job");
_Static_assert(sizeof(struct mf_draw) == 1360 && _Alignof(struct mf_draw) == 8,
               "render draw storage");

/* Pthreads owns both synchronization objects. Rust allocates the complete
 * pipeline once and passes these exact in-place slots to pthread APIs. */
#if defined(__linux__) && defined(__aarch64__) && defined(__GLIBC__)
_Static_assert(sizeof(pthread_mutex_t) == 48, "Linux AArch64 comparison mutex");
#else
_Static_assert(sizeof(pthread_mutex_t) == 64, "Darwin render pipeline mutex");
#endif
_Static_assert(_Alignof(pthread_mutex_t) == 8 &&
               sizeof(pthread_cond_t) == 48 && _Alignof(pthread_cond_t) == 8 &&
               sizeof(pthread_t) == 8, "render pipeline synchronization");
_Static_assert(sizeof(struct mf_fs_ms) == 55 && _Alignof(struct mf_fs_ms) == 1 &&
               offsetof(struct mf_fs_ms, msaa) == 0 && offsetof(struct mf_fs_ms, alpha_to_coverage) == 1 &&
               offsetof(struct mf_fs_ms, alpha_to_one) == 2 && offsetof(struct mf_fs_ms, points) == 3 &&
               offsetof(struct mf_fs_ms, clip_distances) == 4 && offsetof(struct mf_fs_ms, logic_op) == 5 &&
               offsetof(struct mf_fs_ms, software_blend) == 6 && offsetof(struct mf_fs_ms, blend) == 7,
               "Rust pipeline samples");
_Static_assert(sizeof(struct mfrp_linked_function) == sizeof(struct mf_air_linked_function) &&
                  offsetof(struct mfrp_linked_function, bitcode) == offsetof(struct mf_air_linked_function, bitcode) &&
                  offsetof(struct mfrp_linked_function, size) == offsetof(struct mf_air_linked_function, size),
               "mfrp_linked_function mirrors mf_air_linked_function");

/* deferred pipelines with the same description (mfrp_pipeline_desc.defer_translation) */
static pthread_mutex_t g_rp_share_lock = PTHREAD_MUTEX_INITIALIZER;
static struct mfrp_pipeline *g_rp_share;
/* Store the translated stage pair without pointers or descriptor addresses. */
struct rp_disk_pair {
   struct pectin_template_header header;
   struct mf_air_info vs, fs;
};
_Static_assert(sizeof(struct rp_disk_pair) == 1424 && _Alignof(struct rp_disk_pair) == 8 &&
               offsetof(struct rp_disk_pair, header) == 0 && offsetof(struct rp_disk_pair, vs.stage) == 16 &&
               offsetof(struct rp_disk_pair, fs.stage) == 720 && sizeof(((struct mf_air_info *)0)->stage) == 4,
               "AIR cache header");

_Static_assert(MESA_SHADER_VERTEX == 0 && MESA_SHADER_FRAGMENT == 4 && MF_AIR_MAX_VARYINGS == 32,
               "template stage identifiers and varying limit");

_Static_assert(sizeof(struct mf_air_varyings) == 4100 && _Alignof(struct mf_air_varyings) == 4 &&
               offsetof(struct mf_air_varyings, count) == 0 && offsetof(struct mf_air_varyings, names) == 4 &&
               sizeof(struct mf_air_constants) == 2064 && _Alignof(struct mf_air_constants) == 8 &&
               offsetof(struct mf_air_constants, set) == 0 && offsetof(struct mf_air_constants, value) == 16,
               "AIR translation inputs");
/* Mesa 26.3.2 inline builders and bitfields used by the Rust translator.
 * Adapted from graphics/compiler/mfcs.c at 9dd5442. */
_Static_assert(sizeof(nir_cursor) == 16 && _Alignof(nir_cursor) == 8 &&
               sizeof(nir_builder) == 40 && _Alignof(nir_builder) == 8 &&
               nir_var_shader_in == 4 && nir_var_shader_out == 8 && VERT_ATTRIB_GENERIC0 == 15 &&
               VARYING_SLOT_POS == 0 && VARYING_BIT_POS == 1 && nir_metadata_control_flow == 0x83,
               "render translation builder, locations and metadata");

_Static_assert(GLSL_TYPE_FLOAT == 2 && sizeof(struct glsl_type) == 48 && _Alignof(struct glsl_type) == 8 &&
               offsetof(struct glsl_type, gl_type) == 0 && sizeof(((struct glsl_type *)0)->gl_type) == 4 &&
               offsetof(struct glsl_type, cmat_desc) == 8, "render input type");

_Static_assert(NIR_MAX_VEC_COMPONENTS == 16 && sizeof(nir_const_value) == 8 &&
               _Alignof(nir_const_value) == 8 && sizeof(enum gl_access_qualifier) == 4 &&
               sizeof(nir_metadata) == 4, "fragment load and metadata");

/* The SDK defines the pthread attribute storage and QoS class values. */
_Static_assert(sizeof(pthread_attr_t) <= 64 && _Alignof(pthread_attr_t) <= 8 &&
               sizeof(qos_class_t) == 4 && sizeof(pthread_override_t) == 8, "compiler thread attributes");
const qos_class_t pectin_compile_utility = QOS_CLASS_UTILITY;
const qos_class_t pectin_compile_unspecified = QOS_CLASS_UNSPECIFIED;
const qos_class_t pectin_compile_interactive = QOS_CLASS_USER_INTERACTIVE;
const int pectin_compile_detached = PTHREAD_CREATE_DETACHED;

_Static_assert(nir_var_shader_in == 4 && nir_var_shader_out == 8 && VARYING_SLOT_PNTC == 25 &&
               FRAG_RESULT_DATA0 == 4 && GLSL_TYPE_FLOAT == 2, "Mesa render intrinsic fields");

_Static_assert(VARYING_SLOT_POS == 0 && VARYING_SLOT_PSIZ == 12 && FRAG_RESULT_STENCIL == 1 &&
               FRAG_RESULT_SAMPLE_MASK == 3, "Mesa output locations");

/* ---- background compiles ---------------------------------------------------- */

static pthread_mutex_t g_rpq_lock = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t g_rpq_cond = PTHREAD_COND_INITIALIZER;

static const struct pectin_pipeline_jobs rp_pipeline_jobs = {
   .mutex = &g_rpq_lock, .condition = &g_rpq_cond,
   .log = logf_,
};

const struct pectin_lifetime_ops pectin_render_lifetime = {
   .jobs = &rp_pipeline_jobs, .registry_lock = &g_rp_share_lock, .registry = &g_rp_share,
};

#ifdef PECTIN_COMPILER_COMPARISON
#ifdef __APPLE__
_Static_assert(TASK_VM_INFO == 22 && TASK_VM_INFO_COUNT == 93 && sizeof(task_vm_info_data_t) == 372 &&
               _Alignof(task_vm_info_data_t) == 4 && offsetof(task_vm_info_data_t, phys_footprint) == 144 &&
               offsetof(task_vm_info_data_t, ledger_phys_footprint_peak) == 168, "WindowServer footprint");
#endif
#endif


#ifdef PECTIN_ATTRIBUTE_TEST
/* Vertex and fragment declarations used by the offline attribute shaders. */
_Static_assert(MESA_SHADER_VERTEX == 0 && MESA_SHADER_FRAGMENT == 4, "attribute stages");
_Static_assert(GLSL_TYPE_UINT == 0 && GLSL_TYPE_INT == 1 && GLSL_TYPE_FLOAT == 2 && GLSL_TYPE_FLOAT16 == 3,
               "attribute value types");
_Static_assert(VARYING_SLOT_VAR0 == 32 && FRAG_RESULT_DATA1 == 5 && FRAG_RESULT_DEPTH == 0,
               "attribute locations");

#endif

#ifdef PECTIN_PIPELINE_TEST
/* Access to private compiler storage and Mesa's inline NIR operations.
 * Keep the same production shader compilation and queue hooks. */
_Static_assert(MFCS_PARAM_UBO == 31 && PARAM_GRID == 0, "grid parameter layout");
_Static_assert(MF_FORMAT_RG11B10F == 22 && MF_FORMAT_RGBA16F == 3, "blend formats");
_Static_assert(sizeof(nir_variable) == 176 && _Alignof(nir_variable) == 8 &&
               offsetof(nir_variable, data.location) == 68 && sizeof(((nir_variable *)0)->data.location) == 4 &&
               VARYING_SLOT_POS == 0, "vertex position");
const uint32_t pectin_fixture_narrow = nir_op_u2u16;
_Static_assert(sizeof(nir_scalar) == 16 && offsetof(nir_scalar, def) == 0 &&
               offsetof(nir_scalar, comp) == 8 && sizeof(((nir_scalar *)0)->comp) == 4, "NIR scalar");

#ifdef PECTIN_COMPILER_COMPARISON
_Static_assert(MF_MAX_JOB_BOS == 64, "argument buffer job limit");
_Static_assert(MF_ATTR_USHORT == 8 && MF_ATTR_UBYTE == 9 && MF_ATTR_UBYTE_SCALED == 10, "vertex formats");
#ifdef PECTIN_CONFIG_TEST
_Static_assert(THREAD_EXTENDED_INFO == 5 && THREAD_EXTENDED_INFO_COUNT == 28 &&
               sizeof(thread_extended_info_data_t) == 112 &&
               offsetof(thread_extended_info_data_t, pth_curpri) == 36, "compiler priority");

#endif

/* The Rust interpreter reads the indexed, private shader clone. */
_Static_assert(sizeof(nir_const_value) == 8 && _Alignof(nir_const_value) == 8 &&
               NIR_ALU_MAX_INPUTS == 16 && NIR_MAX_VEC_COMPONENTS == 16 && sizeof(nir_op) == 4 &&
               offsetof(nir_load_const_instr, value) == 56, "partial-group NIR constants");
_Static_assert(offsetof(nir_function_impl, ssa_alloc) == 120 && sizeof(((nir_function_impl *)0)->ssa_alloc) == 4 &&
               offsetof(nir_def, index) == 16 && sizeof(((nir_def *)0)->index) == 4,
               "partial-group SSA indices");
_Static_assert(nir_jump_break == 3 && nir_jump_continue == 4 && nir_atomic_op_iadd == 0 &&
               sizeof(nir_atomic_op) == 4 && SCOPE_WORKGROUP == 4, "partial-group operations");

_Static_assert(VARYING_SLOT_CLIP_DIST0 == 17 && VARYING_SLOT_CLIP_DIST1 == 18 &&
               sizeof(struct v3d_varying_slot) == 1 && _Alignof(struct v3d_varying_slot) == 1 &&
               offsetof(struct v3d_varying_slot, slot_and_component) == 0, "clip slots");
__typeof__(&v3d_slot_from_slot_and_component) const pectin_fixture_clip_slot = v3d_slot_from_slot_and_component;

#endif
#endif

/* Render passes still embed the native mip tree in each sampled view. */
_Static_assert(MFCS_MAX_LEVELS == 15 && MF_MAX_LEVELS == 15 &&
               sizeof(struct mf_miptree) == 368 && offsetof(struct mf_miptree, levels) == 0 &&
               offsetof(struct mf_miptree, size) == 4 && offsetof(struct mf_miptree, slice) == 8 &&
               offsetof(struct mf_miptree, slice[0].width) == 12 &&
               offsetof(struct mf_miptree, slice[0].height) == 16 &&
               sizeof(((struct mf_miptree *)0)->slice[0]) == 24, "shadow mip tree");

/* The recorder and file session live in graphics-v3d. The native compiler
 * build selects diagnostics independently of the shared Rust archive. */
_Static_assert(sizeof(struct mfcs_perf_frame) == 168 && _Alignof(struct mfcs_perf_frame) == 8 &&
               offsetof(struct mfcs_perf_frame, csd_top_us) == 16 && offsetof(struct mfcs_perf_frame, csd_top_name) == 24 &&
               offsetof(struct mfcs_perf_frame, shadow_tfu_us) == 88 && offsetof(struct mfcs_perf_frame, shadow_hits) == 96 &&
               offsetof(struct mfcs_perf_frame, shadow_misses) == 100 && offsetof(struct mfcs_perf_frame, mfrp_us) == 104 &&
               offsetof(struct mfcs_perf_frame, mfws_us) == 120 && offsetof(struct mfcs_perf_frame, sync_us) == 136 &&
               offsetof(struct mfcs_perf_frame, sync_skipped) == 164, "mfcs_perf_frame");

struct pectin_frame_paths {
   const char *flag, *log;
   int flags;
};
_Static_assert(sizeof(struct pectin_frame_paths) == 24 &&
               offsetof(struct pectin_frame_paths, flags) == 16, "frame paths");
#if PECTIN_GRAPHICS_DIAGNOSTICS
static const struct pectin_frame_paths frame_paths = {
   "/private/tmp/pectin_perf_frames", "/private/tmp/pectin_perf_frames.log",
   O_WRONLY | O_CREAT | O_TRUNC | O_APPEND | O_CLOEXEC,
};
const struct pectin_frame_paths *const pectin_frame_paths = &frame_paths;
#else
const struct pectin_frame_paths *const pectin_frame_paths = NULL;
#endif

_Static_assert(sizeof(struct stat) <= 144 && _Alignof(struct stat) == 8 &&
               sizeof(pthread_t) == 8 && RUSAGE_SELF == 0, "frame sample");
_Static_assert(sizeof(struct rusage) == 144 && _Alignof(struct rusage) == 8 &&
               offsetof(struct rusage, ru_utime.tv_sec) == 0 && offsetof(struct rusage, ru_utime.tv_usec) == 8 &&
               offsetof(struct rusage, ru_stime.tv_sec) == 16 && offsetof(struct rusage, ru_stime.tv_usec) == 24 &&
               sizeof(((struct rusage *)0)->ru_utime.tv_sec) == 8, "process CPU times");
#ifdef __APPLE__
_Static_assert(CLOCK_THREAD_CPUTIME_ID == 16 && sizeof(((struct rusage *)0)->ru_utime.tv_usec) == 4,
               "Darwin thread clock and microseconds");
#else
_Static_assert(CLOCK_THREAD_CPUTIME_ID == 3 && sizeof(((struct rusage *)0)->ru_utime.tv_usec) == 8,
               "Linux thread clock and microseconds");
#endif

_Static_assert(MF_PART_FAILED == UINT64_MAX && PECTIN_FAULT_NONE == 0 && PECTIN_FAULT_OTHER == 4,
               "Rust render retirement status");

static const struct pectin_pending_ops rp_pending_ops = {
   .queue = &rp_queue,
#if PECTIN_GRAPHICS_DIAGNOSTICS
   .diagnostics = true,
#endif
};

_Static_assert(PECTIN_FAULT_TIMEOUT == 1 && PECTIN_FAULT_PAGE == 2 && PECTIN_FAULT_MEMORY == 3,
               "Rust mfrp_metal_error fault values");

#ifdef PECTIN_DEPTH_STENCIL_TEST
_Static_assert(MF_FORMAT_D16 == 7 && MF_TILING_UIF_NO_XOR == 1 && MFCS_TEX_2D_ARRAY == 3,
               "depth and stencil formats");
#endif

/* Metal draw inputs and the V3D command encoder share these dimensions. */
_Static_assert(MFCS_MAX_TEXTURES == 16 && RP_PARAM_BYTES == 528 && RP_MIP_TABLE == 768 && RP_MIP_SLOT_BYTES == 256,
               "Rust render parameter layout");
_Static_assert(MFCS_PARAM_UBO == 31 && RP_UBO_VS_TEX == 32 && RP_UBO_FS_TEX == 80 && RP_NUM_UBOS == 96 &&
               RP_ZERO_BYTES == (16u << 10), "Rust stage UBO layout");
_Static_assert(ARRAY_SIZE(((struct mf_draw *)0)->extra_vbs) == 4 &&
               ARRAY_SIZE(((struct mf_draw *)0)->attr_vb) == MFRP_MAX_ATTRS &&
               ARRAY_SIZE(((struct mf_draw *)0)->attr_divisor) == MFRP_MAX_ATTRS &&
               ARRAY_SIZE(((struct mf_draw *)0)->attr_offsets) == MFRP_MAX_ATTRS &&
               ARRAY_SIZE(((struct mf_draw *)0)->attr_type) == MFRP_MAX_ATTRS, "Rust vertex slots");
_Static_assert(MF_MAX_JOB_BOS == 64 && MF_MAX_DRAW_TEXTURES <= 32, "draw capacity");
